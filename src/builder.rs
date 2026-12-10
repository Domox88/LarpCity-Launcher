use crate::installer::{bootstrap_runtime_sdk, ProgressFn};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;

const CREATE_NO_WINDOW: u32 = 0x08000000;
const REPO_URL: &str = "https://git.larpcity.xyz/larpcity/larp.git";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildToolsStatus {
    pub git_ok: bool,
    pub git_version: String,
    pub cargo_ok: bool,
    pub cargo_version: String,
    pub dxc_ok: bool,
    pub dxc_path: String,
    pub msvc_ok: bool,
    pub msvc_note: String,
    pub all_ready: bool,
    pub source_dir: String,
    pub repo_cloned: bool,
}

pub fn source_repo_dir() -> PathBuf {
    let base = dirs::data_local_dir().unwrap_or_else(std::env::temp_dir);
    base.join("LarpCityLauncher").join("source").join("larp")
}

fn run_version_cmd(bin: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(bin)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(s.lines().next().unwrap_or("").to_string());
        }
    }
    None
}

fn find_dxc() -> Option<String> {
    if let Ok(out) = Command::new("where")
        .arg("dxc.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        if out.status.success() {
            if let Some(line) = String::from_utf8_lossy(&out.stdout).lines().next() {
                let t = line.trim();
                if !t.is_empty() && Path::new(t).exists() {
                    return Some(t.to_string());
                }
            }
        }
    }
    // Check standard Windows 10/11 SDK locations
    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = fs::read_dir(kits_bin) {
        let mut versions: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        versions.sort();
        for dir in versions.into_iter().rev() {
            let candidate = dir.join("x64").join("dxc.exe");
            if candidate.exists() {
                return Some(candidate.to_string_lossy().to_string());
            }
        }
    }
    None
}

fn find_msvc() -> (bool, String) {
    let vswhere = Path::new(r"C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe");
    if vswhere.exists() {
        if let Ok(out) = Command::new(vswhere)
            .args([
                "-latest",
                "-products",
                "*",
                "-requires",
                "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                "-property",
                "displayName",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            if out.status.success() {
                let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !name.is_empty() {
                    return (true, name);
                }
            }
        }
    }
    if run_version_cmd("where", &["cl.exe"]).is_some() {
        return (true, "cl.exe in PATH".into());
    }
    (false, "Install VS 2022 C++ Build Tools".into())
}

pub fn check_build_tools() -> BuildToolsStatus {
    let git_ver = run_version_cmd("git", &["--version"]);
    let cargo_ver = run_version_cmd("cargo", &["--version"]);
    let dxc = find_dxc();
    let (msvc_ok, msvc_note) = find_msvc();
    let repo_dir = source_repo_dir();

    let git_ok = git_ver.is_some();
    let cargo_ok = cargo_ver.is_some();
    let dxc_ok = dxc.is_some();

    BuildToolsStatus {
        git_ok,
        git_version: git_ver.unwrap_or_else(|| "Missing".into()),
        cargo_ok,
        cargo_version: cargo_ver.unwrap_or_else(|| "Missing".into()),
        dxc_ok,
        dxc_path: dxc.unwrap_or_else(|| "Windows 10/11 SDK (dxc.exe) missing".into()),
        msvc_ok,
        msvc_note,
        all_ready: git_ok && cargo_ok && dxc_ok && msvc_ok,
        source_dir: repo_dir.to_string_lossy().to_string(),
        repo_cloned: repo_dir.join(".git").exists(),
    }
}

fn run_streaming<F>(
    cmd: &mut Command,
    on_log: &Arc<F>,
    on_line_progress: &dyn Fn(&str),
) -> Result<(), String>
where
    F: Fn(String) + Send + Sync + 'static,
{
    cmd.creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed starting process: {e}"))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let log_out = on_log.clone();
    let t_out = stdout.map(|s| {
        thread::spawn(move || {
            let reader = BufReader::new(s);
            for line in reader.lines().map_while(Result::ok) {
                log_out(format!("[Build] {line}"));
            }
        })
    });

    if let Some(s) = stderr {
        let reader = BufReader::new(s);
        for line in reader.lines().map_while(Result::ok) {
            on_line_progress(&line);
            on_log(format!("[Build] {line}"));
        }
    }

    if let Some(h) = t_out {
        let _ = h.join();
    }

    let status = child
        .wait()
        .map_err(|e| format!("Failed waiting for process: {e}"))?;
    if !status.success() {
        return Err(format!(
            "Command failed with exit code {}",
            status.code().unwrap_or(-1)
        ));
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<usize, String> {
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    let mut count = 0usize;
    for entry in fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let ty = entry.file_type().map_err(|e| e.to_string())?;
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            count += copy_dir_recursive(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), &to).map_err(|e| e.to_string())?;
            count += 1;
        }
    }
    Ok(count)
}

/// Clones/updates larpcity/larp, checks out main / branch / PR #, compiles `larp.exe` + shaders,
/// optionally bootstraps D3D12/DLSS/FSR runtime DLLs, and installs into `larp_dir`.
pub fn build_from_source<F>(
    larp_dir: &str,
    mode: &str,       // "main" | "branch" | "pr"
    target_ref: &str, // e.g. "main", "v1.2.6-rc.1", or "2665"
    bootstrap_runtime: bool,
    on_progress: ProgressFn<'_>,
    on_log: F,
) -> Result<String, String>
where
    F: Fn(String) + Send + Sync + 'static,
{
    let tools = check_build_tools();
    if !tools.git_ok {
        return Err("git is not installed or not in PATH.".into());
    }
    if !tools.cargo_ok {
        return Err("Rust / cargo is not installed or not in PATH (install via rustup.rs).".into());
    }
    if !tools.dxc_ok {
        return Err("Windows 10/11 SDK (dxc.exe) not found — required to compile replacement shaders.".into());
    }
    if !tools.msvc_ok {
        return Err("Visual Studio 2022 C++ Build Tools (MSVC) not found.".into());
    }

    let on_log = Arc::new(on_log);
    let repo_dir = source_repo_dir();
    if let Some(parent) = repo_dir.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    // 1) Clone or fetch repository (automatically migrates existing GitHub clones to git.larpcity.xyz)
    if !repo_dir.join(".git").exists() {
        on_progress(6, "Cloning git.larpcity.xyz/larpcity/larp (first time only)...");
        on_log("[Build] Cloning https://git.larpcity.xyz/larpcity/larp.git ...".into());
        let mut cmd = Command::new("git");
        cmd.args([
            "clone",
            "--progress",
            REPO_URL,
            &repo_dir.to_string_lossy(),
        ]);
        run_streaming(&mut cmd, &on_log, &|_| {})?;
    } else {
        let _ = Command::new("git")
            .current_dir(&repo_dir)
            .args(["remote", "set-url", "origin", REPO_URL])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        on_progress(8, "Fetching latest commits from git.larpcity.xyz/larpcity/larp...");
        on_log("[Build] Fetching latest origin refs from git.larpcity.xyz...".into());
        let mut cmd = Command::new("git");
        cmd.current_dir(&repo_dir)
            .args(["fetch", "origin", "--tags", "--prune"]);
        run_streaming(&mut cmd, &on_log, &|_| {})?;
    }

    // 2) Checkout target ref or PR
    let clean_ref = target_ref.trim().trim_start_matches('#');
    let label = match mode {
        "pr" => {
            if clean_ref.is_empty() || !clean_ref.chars().all(|c| c.is_ascii_digit()) {
                return Err("Enter a valid numeric GitHub PR number (e.g. 2665).".into());
            }
            on_progress(14, &format!("Fetching & checking out PR #{clean_ref}..."));
            on_log(format!("[Build] Fetching pull/{clean_ref}/head ..."));
            let local_branch = format!("pr-{clean_ref}");
            let mut fetch = Command::new("git");
            fetch.current_dir(&repo_dir).args([
                "fetch",
                "origin",
                &format!("pull/{clean_ref}/head:{local_branch}"),
                "--force",
            ]);
            run_streaming(&mut fetch, &on_log, &|_| {})?;

            let mut co = Command::new("git");
            co.current_dir(&repo_dir)
                .args(["checkout", "--force", &local_branch]);
            run_streaming(&mut co, &on_log, &|_| {})?;
            format!("PR #{clean_ref}")
        }
        "branch" => {
            let r = if clean_ref.is_empty() { "main" } else { clean_ref };
            on_progress(14, &format!("Checking out ref '{r}'..."));
            on_log(format!("[Build] Checking out {r} ..."));
            let mut co = Command::new("git");
            co.current_dir(&repo_dir).args(["checkout", "--force", r]);
            if run_streaming(&mut co, &on_log, &|_| {}).is_err() {
                let mut co2 = Command::new("git");
                co2.current_dir(&repo_dir)
                    .args(["checkout", "--force", &format!("origin/{r}")]);
                run_streaming(&mut co2, &on_log, &|_| {})?;
            }
            r.to_string()
        }
        _ => {
            on_progress(14, "Checking out origin/main...");
            on_log("[Build] Checking out origin/main ...".into());
            let mut co = Command::new("git");
            co.current_dir(&repo_dir)
                .args(["checkout", "--force", "origin/main"]);
            run_streaming(&mut co, &on_log, &|_| {})?;
            "main".to_string()
        }
    };

    let commit_hash = Command::new("git")
        .current_dir(&repo_dir)
        .args(["rev-parse", "--short=10", "HEAD"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "dev".into());

    // 3) Optionally bootstrap runtime SDKs (D3D12, DLSS, FSR) if missing
    let dest = Path::new(larp_dir);
    let missing_runtime = !dest.join("bin").join("D3D12").join("D3D12Core.dll").exists()
        || !dest.join("bin").join("dlss").exists();
    if bootstrap_runtime && missing_runtime {
        on_log("[Build] Runtime SDKs missing in target folder — bootstrapping D3D12/DLSS/FSR from latest FULL release...".into());
        let n = bootstrap_runtime_sdk(larp_dir, on_progress)?;
        on_log(format!("[Build] Bootstrapped {n} runtime SDK files."));
    }

    // 4) Run `cargo build --release -p larp`
    on_progress(
        30,
        &format!("Compiling LarpCity ({label} @ {commit_hash}) — this takes a few minutes on first build..."),
    );
    on_log(format!(
        "[Build] Running: cargo build --release -p larp ({label} @ {commit_hash})"
    ));

    let mut build = Command::new("cargo");
    build
        .current_dir(&repo_dir)
        .env("RUSTUP_TOOLCHAIN", "stable")
        .args(["build", "--release", "-p", "larp"]);

    let compiled_crates = std::cell::Cell::new(0u32);
    run_streaming(&mut build, &on_log, &|line| {
        if line.trim_start().starts_with("Compiling ") {
            let n = compiled_crates.get() + 1;
            compiled_crates.set(n);
            let pct = (32 + (n / 3).min(54)) as u8;
            let name = line.trim_start().trim_start_matches("Compiling ").trim();
            on_progress(pct, &format!("Compiling {name}"));
        } else if line.contains("Finished ") {
            on_progress(90, "Compilation finished — installing binary & shaders...");
        }
    })?;

    // 5) Install target\release\larp.exe and target\shader-replace into larp_dir\bin\
    let built_exe = repo_dir.join("target").join("release").join("larp.exe");
    if !built_exe.exists() {
        return Err("Build succeeded but target\\release\\larp.exe was not found.".into());
    }

    let bin_dir = dest.join("bin");
    fs::create_dir_all(&bin_dir).map_err(|e| e.to_string())?;

    let target_exe = bin_dir.join("larp.exe");
    if target_exe.exists() {
        let _ = fs::copy(&target_exe, bin_dir.join("larp.exe.bak"));
    }
    fs::copy(&built_exe, &target_exe).map_err(|e| {
        format!("Cannot overwrite bin\\larp.exe (is the game still running?): {e}")
    })?;

    let built_shaders = repo_dir.join("target").join("shader-replace");
    let mut shader_count = 0usize;
    if built_shaders.exists() {
        let target_shaders = bin_dir.join("shader-replace");
        if target_shaders.exists() {
            let _ = fs::remove_dir_all(&target_shaders);
        }
        shader_count = copy_dir_recursive(&built_shaders, &target_shaders)?;
    }

    let build_txt = format!(
        "LarpCity Source Build\r\nSource: {label}\r\nCommit: {commit_hash}\r\nBuilt by: LarpCity Launcher\r\n"
    );
    let _ = fs::write(dest.join("BUILD.txt"), build_txt);

    on_progress(
        100,
        &format!("Built & installed {label} @ {commit_hash} ({shader_count} shaders)"),
    );
    Ok(format!(
        "Built and installed LarpCity from source ({label} @ {commit_hash}, {shader_count} compiled shaders)"
    ))
}
