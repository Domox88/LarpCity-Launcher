use crate::github::{http_client, ReleaseInfo};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use zip::ZipArchive;

const CREATE_NO_WINDOW: u32 = 0x08000000;

pub type ProgressFn<'a> = &'a dyn Fn(u8, &str);

fn download_with_progress(
    url: &str,
    dest: &Path,
    label: &str,
    on_progress: ProgressFn<'_>,
) -> Result<String, String> {
    let client = http_client()?;
    on_progress(2, &format!("Connecting for {label}..."));
    let mut resp = client
        .get(url)
        .send()
        .map_err(|e| format!("Download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Download HTTP error {}", resp.status()));
    }
    let total = resp.content_length().unwrap_or(0);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut file = File::create(dest).map_err(|e| format!("Cannot create temp file: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    let mut downloaded: u64 = 0;
    let mut last_pct: u8 = 0;

    loop {
        let n = resp.read(&mut buf).map_err(|e| format!("Read error: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])
            .map_err(|e| format!("Write error: {e}"))?;
        hasher.update(&buf[..n]);
        downloaded += n as u64;
        if total > 0 {
            let pct = ((downloaded * 80) / total).min(80) as u8;
            if pct != last_pct {
                last_pct = pct;
                let dl_mb = downloaded as f64 / 1_048_576.0;
                let tot_mb = total as f64 / 1_048_576.0;
                on_progress(
                    pct.max(3),
                    &format!("Downloading {label}: {dl_mb:.1} / {tot_mb:.1} MB"),
                );
            }
        }
    }
    let hash_hex = hasher
        .finalize()
        .iter()
        .map(|b| format!("{:02X}", b))
        .collect::<String>();
    Ok(hash_hex)
}

fn temp_zip(name: &str) -> PathBuf {
    std::env::temp_dir().join("LarpCityLauncher").join(name)
}

pub fn install_or_update_larp(
    larp_dir: &str,
    release: &ReleaseInfo,
    on_progress: ProgressFn<'_>,
) -> Result<String, String> {
    let dir = Path::new(larp_dir);
    fs::create_dir_all(dir).map_err(|e| format!("Cannot create Larp dir: {e}"))?;

    let has_runtime = dir.join("bin").join("dlss").exists()
        && dir.join("bin").join("fsr").exists()
        && dir.join("bin").join("D3D12").join("D3D12Core.dll").exists();

    let (url, expected_sha, is_full) = if has_runtime && release.update_url.is_some() {
        (
            release.update_url.as_ref().unwrap().clone(),
            release.update_sha256.clone(),
            false,
        )
    } else if let Some(u) = release.full_url.as_ref() {
        (u.clone(), release.full_sha256.clone(), true)
    } else if let Some(u) = release.update_url.as_ref() {
        (u.clone(), release.update_sha256.clone(), false)
    } else {
        return Err("Release has no Windows NVIDIA ZIP asset".into());
    };

    let mode = if is_full { "FULL" } else { "UPDATE" };
    let zip_path = temp_zip(&format!("larp-{}-{}.zip", release.tag, mode));
    let got_sha = download_with_progress(
        &url,
        &zip_path,
        &format!("LarpCity {} ({mode})", release.tag),
        on_progress,
    )?;

    if let Some(exp) = expected_sha {
        on_progress(82, "Verifying SHA-256 checksum...");
        if got_sha != exp {
            let _ = fs::remove_file(&zip_path);
            return Err(format!(
                "SHA-256 mismatch!\nExpected: {exp}\nGot:      {got_sha}"
            ));
        }
    }

    on_progress(85, "Backing up existing binary & cleaning old shader-replace...");
    let exe_path = dir.join("bin").join("larp.exe");
    if exe_path.exists() {
        let _ = fs::copy(&exe_path, dir.join("bin").join("larp.exe.bak"));
    }
    let sr_dir = dir.join("bin").join("shader-replace");
    if sr_dir.exists() {
        let _ = fs::remove_dir_all(&sr_dir);
    }

    on_progress(88, &format!("Extracting LarpCity {}...", release.tag));
    let file = File::open(&zip_path).map_err(|e| format!("Cannot open zip: {e}"))?;
    let mut archive = ZipArchive::new(file).map_err(|e| format!("Invalid zip: {e}"))?;

    let mut extracted = 0usize;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let raw_name = entry.name().replace('\\', "/");
        let rel = if let Some(stripped) = raw_name.strip_prefix("Larp/") {
            stripped
        } else if raw_name == "Larp" || raw_name == "Larp/" || raw_name.starts_with("INSTALL-UPDATE")
        {
            continue;
        } else {
            raw_name.as_str()
        };
        if rel.is_empty() || rel.contains("..") {
            continue;
        }
        let rel_lower = rel.to_lowercase();
        let target = dir.join(rel);
        // Never overwrite existing user files (saves, settings, options, game-dir)
        if target.exists()
            && (rel_lower == "options.ini"
                || rel_lower == "game-dir.txt"
                || rel_lower == "controls.ini"
                || rel_lower.starts_with("data/")
                || rel_lower.starts_with("cache/"))
        {
            continue;
        }

        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
        } else {
            if let Some(p) = target.parent() {
                fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            let mut out = File::create(&target).map_err(|e| {
                format!(
                    "Cannot write {} (is larp.exe still running?): {e}",
                    target.display()
                )
            })?;
            std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
            extracted += 1;
        }
    }

    let _ = fs::remove_file(&zip_path);
    on_progress(
        100,
        &format!("Installed LarpCity {} ({extracted} files)", release.tag),
    );
    Ok(format!(
        "Successfully installed LarpCity {} ({mode}, {extracted} files)",
        release.tag
    ))
}

/// Extracts only redistributable runtime folders (bin/D3D12, bin/dlss, bin/fsr, locales)
/// from the latest FULL release — used by Build from Source when setting up a fresh folder.
pub fn bootstrap_runtime_sdk(larp_dir: &str, on_progress: ProgressFn<'_>) -> Result<usize, String> {
    let dir = Path::new(larp_dir);
    fs::create_dir_all(dir.join("bin")).map_err(|e| e.to_string())?;

    on_progress(5, "Fetching latest FULL package for runtime SDKs (D3D12, DLSS, FSR)...");
    let check = crate::github::check_updates("experimental", "nvidia", "v0.0.0")?;
    let rel = check
        .all_releases
        .iter()
        .find(|r| r.full_url.is_some())
        .ok_or_else(|| "No LarpCity FULL release found on GitHub".to_string())?;
    let url = rel.full_url.as_ref().unwrap();

    let zip_path = temp_zip("larp-runtime-bootstrap.zip");
    download_with_progress(
        url,
        &zip_path,
        &format!("Runtime SDKs ({})", rel.tag),
        &|pct, txt| on_progress(5 + (pct / 4), txt),
    )?;

    let file = File::open(&zip_path).map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut count = 0usize;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().replace('\\', "/");
        let rel_path = name.strip_prefix("Larp/").unwrap_or(&name);
        let lower = rel_path.to_lowercase();
        let want = lower.starts_with("bin/d3d12/")
            || lower.starts_with("bin/dlss/")
            || lower.starts_with("bin/fsr/")
            || lower.starts_with("locales/");
        if !want {
            continue;
        }
        let target = dir.join(rel_path);
        if let Some(p) = target.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut out = File::create(&target).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        count += 1;
    }

    mirror_nvngx_to_streamline(dir);
    let _ = fs::remove_file(&zip_path);
    Ok(count)
}

pub fn install_dlss_or_fsr(
    larp_dir: &str,
    which: &str, // "dlss" | "fsr" | "both"
    on_progress: ProgressFn<'_>,
) -> Result<String, String> {
    let dir = Path::new(larp_dir);
    fs::create_dir_all(dir.join("bin")).map_err(|e| e.to_string())?;

    on_progress(2, "Fetching latest LarpCity FULL package metadata...");
    let check = crate::github::check_updates("experimental", "nvidia", "v0.0.0")?;
    let rel = check
        .all_releases
        .iter()
        .find(|r| r.full_url.is_some())
        .ok_or_else(|| "No LarpCity FULL release found on GitHub".to_string())?;
    let url = rel.full_url.as_ref().unwrap();

    let zip_path = temp_zip("larp-dlls-full.zip");
    download_with_progress(
        url,
        &zip_path,
        &format!("DLSS/FSR bundle ({})", rel.tag),
        on_progress,
    )?;

    on_progress(86, "Extracting DLLs...");
    let file = File::open(&zip_path).map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut count = 0usize;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().replace('\\', "/");
        let rel_path = name.strip_prefix("Larp/").unwrap_or(&name);
        let lower = rel_path.to_lowercase();
        let want = match which {
            "dlss" => lower.starts_with("bin/dlss/"),
            "fsr" => lower.starts_with("bin/fsr/"),
            _ => lower.starts_with("bin/dlss/") || lower.starts_with("bin/fsr/"),
        };
        if !want {
            continue;
        }
        let target = dir.join(rel_path);
        if let Some(p) = target.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut out = File::create(&target)
            .map_err(|e| format!("Write failed for {}: {e}", target.display()))?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        count += 1;
    }

    mirror_nvngx_to_streamline(dir);

    let _ = fs::remove_file(&zip_path);
    on_progress(100, &format!("Installed {count} DLL file(s) ({which})"));
    Ok(format!(
        "Installed {count} {which} DLL file(s) from {}",
        rel.tag
    ))
}

pub fn install_streamline(larp_dir: &str, on_progress: ProgressFn<'_>) -> Result<String, String> {
    let dir = Path::new(larp_dir);
    let sl_dir = dir.join("bin").join("streamline");
    fs::create_dir_all(&sl_dir).map_err(|e| e.to_string())?;

    on_progress(2, "Querying NVIDIAGameWorks/Streamline latest release...");
    let client = http_client()?;
    let rel: serde_json::Value = client
        .get("https://api.github.com/repos/NVIDIAGameWorks/Streamline/releases/latest")
        .send()
        .map_err(|e| format!("Streamline API error: {e}"))?
        .json()
        .map_err(|e| format!("Streamline JSON error: {e}"))?;

    let tag = rel["tag_name"].as_str().unwrap_or("latest");
    let assets = rel["assets"].as_array().ok_or("No Streamline assets found")?;
    let asset = assets
        .iter()
        .find(|a| {
            let n = a["name"].as_str().unwrap_or("").to_lowercase();
            n.ends_with(".zip") && !n.contains("arm") && !n.contains("aarch64")
        })
        .ok_or("No x64 Streamline SDK zip found")?;
    let url = asset["browser_download_url"]
        .as_str()
        .ok_or("Missing URL")?;

    let zip_path = temp_zip("streamline-sdk.zip");
    download_with_progress(
        url,
        &zip_path,
        &format!("NVIDIA Streamline {tag}"),
        on_progress,
    )?;

    on_progress(86, "Extracting Streamline x64 DLLs...");
    let needed = [
        "sl.interposer.dll",
        "sl.common.dll",
        "sl.dlss.dll",
        "sl.dlss_g.dll",
        "sl.pcl.dll",
        "sl.reflex.dll",
    ];
    let file = File::open(&zip_path).map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut count = 0usize;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let norm = entry.name().replace('\\', "/");
        let lower = norm.to_lowercase();
        if !lower.contains("bin/x64/")
            || lower.contains("/development/")
            || lower.contains("/debug/")
        {
            continue;
        }
        let fname = Path::new(&norm)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        if !lower.ends_with(&format!("bin/x64/{}", fname.to_lowercase())) {
            continue;
        }
        if needed.iter().any(|k| k.eq_ignore_ascii_case(fname)) {
            let target = sl_dir.join(fname);
            let mut out = File::create(&target).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
            count += 1;
        }
    }

    mirror_nvngx_to_streamline(dir);
    let _ = fs::remove_file(&zip_path);
    on_progress(100, &format!("Installed Streamline {tag} ({count} DLLs)"));
    Ok(format!(
        "Installed NVIDIA Streamline {tag} ({count} core DLLs + NVNGX mirror)"
    ))
}

pub fn install_mfg_unlocker(larp_dir: &str, on_progress: ProgressFn<'_>) -> Result<String, String> {
    let dir = Path::new(larp_dir);
    let mfg_dir = dir.join("mfg");
    let bin_dir = dir.join("bin");
    fs::create_dir_all(&mfg_dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(&bin_dir).map_err(|e| e.to_string())?;

    on_progress(2, "Querying dashdogy/MFG-Unlocker latest release...");
    let client = http_client()?;
    let rel: serde_json::Value = client
        .get("https://api.github.com/repos/dashdogy/MFG-Unlocker/releases/latest")
        .send()
        .map_err(|e| format!("MFG-Unlocker API error: {e}"))?
        .json()
        .map_err(|e| format!("MFG-Unlocker JSON error: {e}"))?;

    let tag = rel["tag_name"].as_str().unwrap_or("latest");
    let assets = rel["assets"]
        .as_array()
        .ok_or("No MFG-Unlocker assets found")?;
    let asset = assets
        .iter()
        .find(|a| a["name"].as_str().unwrap_or("").to_lowercase().ends_with(".zip"))
        .ok_or("No MFG-Unlocker zip found")?;
    let url = asset["browser_download_url"]
        .as_str()
        .ok_or("Missing URL")?;

    let zip_path = temp_zip("mfg-unlocker.zip");
    download_with_progress(url, &zip_path, &format!("MFG Unlocker {tag}"), on_progress)?;

    on_progress(86, "Installing MFGUnlocker as mfg\\winmm.dll...");
    let file = File::open(&zip_path).map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut installed = false;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let norm = entry.name().replace('\\', "/");
        let fname = Path::new(&norm)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        if fname == "mfgunlocker.dll" || fname == "winmm.dll" {
            let target = mfg_dir.join("winmm.dll");
            let mut out = File::create(&target).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
            installed = true;
            break;
        }
    }

    if !installed {
        let _ = fs::remove_file(&zip_path);
        return Err("MFGUnlocker.dll / winmm.dll not found inside archive".into());
    }

    let ui_ini = bin_dir.join("RTX40MFG-UI.ini");
    if !ui_ini.exists() {
        let _ = fs::write(&ui_ini, "[UI]\r\nFirstLaunchMenuShown=1\r\nPinnedFps=0\r\n");
    }
    let uni_json = bin_dir.join("RTXMFG-Universal.json");
    if !uni_json.exists() {
        let _ = fs::write(
            &uni_json,
            r#"{"followGame":true,"forceFrameGen":0,"forceReflex":0,"forceMultiplier":0}"#,
        );
    }

    let _ = fs::remove_file(&zip_path);
    on_progress(100, &format!("Installed MFG Unlocker {tag} -> mfg\\winmm.dll"));
    Ok(format!(
        "Installed MFG Unlocker {tag} to mfg\\winmm.dll (safe config created)"
    ))
}

/// Downloads the official OptiScaler release from `optiscaler/OptiScaler`, extracts it to `Larp\bin\`,
/// renames `OptiScaler.dll` -> `dxgi.dll`, and applies the recommended LarpCity RTX 20/30 XeFG settings
/// in `OptiScaler.ini` (leaving `[DLSS] RenderPresetOverride` at `auto`).
pub fn install_optiscaler(larp_dir: &str, on_progress: ProgressFn<'_>) -> Result<String, String> {
    let dir = Path::new(larp_dir);
    let bin_dir = dir.join("bin");
    fs::create_dir_all(&bin_dir).map_err(|e| e.to_string())?;

    on_progress(2, "Querying optiscaler/OptiScaler latest release...");
    let client = http_client()?;
    let rel: serde_json::Value = client
        .get("https://api.github.com/repos/optiscaler/OptiScaler/releases/latest")
        .send()
        .map_err(|e| format!("OptiScaler API error: {e}"))?
        .json()
        .map_err(|e| format!("OptiScaler JSON error: {e}"))?;

    let tag = rel["tag_name"].as_str().unwrap_or("latest");
    let assets = rel["assets"]
        .as_array()
        .ok_or("No OptiScaler release assets found")?;
    let asset = assets
        .iter()
        .find(|a| {
            let n = a["name"].as_str().unwrap_or("").to_lowercase();
            n.ends_with(".7z") || n.ends_with(".zip")
        })
        .ok_or("No OptiScaler .7z or .zip archive found in latest release")?;
    let asset_name = asset["name"].as_str().unwrap_or("optiscaler.7z");
    let url = asset["browser_download_url"]
        .as_str()
        .ok_or("Missing OptiScaler download URL")?;

    let is_7z = asset_name.to_lowercase().ends_with(".7z");
    let archive_path = temp_zip(if is_7z { "optiscaler.7z" } else { "optiscaler.zip" });
    download_with_progress(url, &archive_path, &format!("OptiScaler {tag}"), on_progress)?;

    let extract_dir = std::env::temp_dir().join("larp-optiscaler-extract");
    let _ = fs::remove_dir_all(&extract_dir);
    fs::create_dir_all(&extract_dir).map_err(|e| e.to_string())?;

    on_progress(86, "Extracting OptiScaler archive...");
    if is_7z {
        if let Err(err_7z) = sevenz_rust::decompress_file(&archive_path, &extract_dir) {
            // Fallback to Windows 11 built-in bsdtar if a future archive uses an unsupported filter
            let status = Command::new("tar.exe")
                .args([
                    "-xf",
                    &archive_path.to_string_lossy(),
                    "-C",
                    &extract_dir.to_string_lossy(),
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .status();
            match status {
                Ok(s) if s.success() => {}
                _ => {
                    let _ = fs::remove_file(&archive_path);
                    let _ = fs::remove_dir_all(&extract_dir);
                    return Err(format!("Failed extracting OptiScaler .7z: {err_7z}"));
                }
            }
        }
    } else {
        let file = File::open(&archive_path).map_err(|e| e.to_string())?;
        let mut archive = ZipArchive::new(file).map_err(|e| e.to_string())?;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
            let Some(rel_path) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                continue;
            };
            let out_path = extract_dir.join(rel_path);
            if entry.is_dir() {
                fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
            } else {
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                let mut out = File::create(&out_path).map_err(|e| e.to_string())?;
                std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
            }
        }
    }

    on_progress(92, "Installing OptiScaler files to bin\\ (dxgi.dll + XeFG)...");
    let mut copied = 0usize;
    let mut found_dll = false;
    copy_optiscaler_tree(&extract_dir, &bin_dir, &mut copied, &mut found_dll)?;

    if !found_dll {
        let _ = fs::remove_file(&archive_path);
        let _ = fs::remove_dir_all(&extract_dir);
        return Err("OptiScaler.dll not found inside archive".into());
    }

    // Copy nvngx_dlss.dll beside larp.exe if available in bin\dlss\ (recommended fallback in FRAME-GENERATION.md)
    let dlss_src = bin_dir.join("dlss").join("nvngx_dlss.dll");
    let dlss_dst = bin_dir.join("nvngx_dlss.dll");
    if dlss_src.exists() && !dlss_dst.exists() {
        let _ = fs::copy(&dlss_src, &dlss_dst);
    }

    on_progress(97, "Configuring OptiScaler.ini for LarpCity (DLSS + XeFG 2x)...");
    let ini_path = bin_dir.join("OptiScaler.ini");
    configure_optiscaler_ini(&ini_path)?;

    let _ = fs::remove_file(&archive_path);
    let _ = fs::remove_dir_all(&extract_dir);

    on_progress(100, &format!("Installed OptiScaler {tag} -> bin\\dxgi.dll"));
    Ok(format!(
        "Installed OptiScaler {tag} ({copied} files -> bin\\dxgi.dll, configured for DLSS + XeFG 2x)"
    ))
}

fn copy_optiscaler_tree(
    src_dir: &Path,
    dst_dir: &Path,
    copied: &mut usize,
    found_dll: &mut bool,
) -> Result<(), String> {
    let entries = fs::read_dir(src_dir).map_err(|e| e.to_string())?;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_lowercase();

        if path.is_dir() {
            let sub_dst = dst_dir.join(&name);
            fs::create_dir_all(&sub_dst).map_err(|e| e.to_string())?;
            copy_optiscaler_tree(&path, &sub_dst, copied, found_dll)?;
            continue;
        }

        // Skip interactive setup scripts and extraction README
        if lower == "setup_windows.bat"
            || lower == "setup_linux.sh"
            || lower.contains("readme_extract")
        {
            continue;
        }

        let target = if lower == "optiscaler.dll" {
            *found_dll = true;
            dst_dir.join("dxgi.dll")
        } else {
            dst_dir.join(&name)
        };

        fs::copy(&path, &target).map_err(|e| format!("Failed copying {name}: {e}"))?;
        *copied += 1;
    }
    Ok(())
}

/// Applies the official LarpCity `FRAME-GENERATION.md` RTX 20/30 settings to `OptiScaler.ini`:
/// `[Upscalers] Dx12Upscaler=dlss`
/// `[FrameGen] Enabled=true, FGInput=dlssg, FGOutput=xefg`
/// `[XeFG] InterpolationCount=1`
/// Leaves `[DLSS] RenderPresetOverride` untouched (`auto`) to prevent surface shimmering.
fn configure_optiscaler_ini(ini_path: &Path) -> Result<(), String> {
    let content = if ini_path.exists() {
        fs::read_to_string(ini_path).map_err(|e| e.to_string())?
    } else {
        "[Upscalers]\r\nDx12Upscaler=dlss\r\n\r\n[FrameGen]\r\nEnabled=true\r\nFGInput=dlssg\r\nFGOutput=xefg\r\n\r\n[XeFG]\r\nInterpolationCount=1\r\n"
            .to_string()
    };

    let mut current_section = String::new();
    let mut out_lines: Vec<String> = Vec::new();
    let mut seen_upscaler = false;
    let mut seen_fg_enabled = false;
    let mut seen_fg_input = false;
    let mut seen_fg_output = false;
    let mut seen_xefg_count = false;

    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            current_section = trimmed[1..trimmed.len() - 1].trim().to_lowercase();
            out_lines.push(raw_line.to_string());
            continue;
        }

        if !trimmed.starts_with(';') && !trimmed.starts_with('#') {
            if let Some((k, _)) = trimmed.split_once('=') {
                let kl = k.trim().to_lowercase();
                match (current_section.as_str(), kl.as_str()) {
                    ("upscalers", "dx12upscaler") => {
                        out_lines.push("Dx12Upscaler=dlss".to_string());
                        seen_upscaler = true;
                        continue;
                    }
                    ("framegen", "enabled") => {
                        out_lines.push("Enabled=true".to_string());
                        seen_fg_enabled = true;
                        continue;
                    }
                    ("framegen", "fginput") => {
                        out_lines.push("FGInput=dlssg".to_string());
                        seen_fg_input = true;
                        continue;
                    }
                    ("framegen", "fgoutput") => {
                        out_lines.push("FGOutput=xefg".to_string());
                        seen_fg_output = true;
                        continue;
                    }
                    ("xefg", "interpolationcount") => {
                        out_lines.push("InterpolationCount=1".to_string());
                        seen_xefg_count = true;
                        continue;
                    }
                    _ => {}
                }
            }
        }
        out_lines.push(raw_line.to_string());
    }

    // Append any missing keys cleanly if a future OptiScaler version omitted them
    if !seen_upscaler {
        out_lines.push("\r\n[Upscalers]\r\nDx12Upscaler=dlss".to_string());
    }
    if !(seen_fg_enabled && seen_fg_input && seen_fg_output) {
        out_lines.push("\r\n[FrameGen]".to_string());
        if !seen_fg_enabled {
            out_lines.push("Enabled=true".to_string());
        }
        if !seen_fg_input {
            out_lines.push("FGInput=dlssg".to_string());
        }
        if !seen_fg_output {
            out_lines.push("FGOutput=xefg".to_string());
        }
    }
    if !seen_xefg_count {
        out_lines.push("\r\n[XeFG]\r\nInterpolationCount=1".to_string());
    }

    fs::write(ini_path, out_lines.join("\r\n") + "\r\n").map_err(|e| e.to_string())?;
    Ok(())
}

/// Cleanly removes OptiScaler files from `Larp\bin\` without touching `bin\dlss\`, `bin\fsr\`,
/// `bin\streamline\`, or `mfg\winmm.dll`.
pub fn remove_optiscaler(larp_dir: &str) -> Result<String, String> {
    let bin_dir = Path::new(larp_dir).join("bin");
    if !bin_dir.exists() {
        return Err("Larp bin\\ folder not found".into());
    }

    let files = [
        "dxgi.dll",
        "OptiScaler.ini",
        "OptiScaler.log",
        "OptiScaler.dll",
        "libxess_fg.dll",
        "libxell.dll",
        "libxess.dll",
        "libxess_dx11.dll",
        "fakenvapi.dll",
        "fakenvapi.ini",
        "dlssg_to_fsr3_amd_is_better.dll",
        "amd_fidelityfx_dx12.dll",
        "amd_fidelityfx_framegeneration_dx12.dll",
        "amd_fidelityfx_framegeneration_vk.dll",
        "amd_fidelityfx_upscaler_dx12.dll",
        "amd_fidelityfx_upscaler_vk.dll",
        "amd_fidelityfx_vk.dll",
        "nvngx_dlss.dll",
    ];

    let mut removed = 0usize;
    for f in files {
        let p = bin_dir.join(f);
        if p.exists() {
            fs::remove_file(&p).map_err(|e| format!("Could not remove {f} (is the game running?): {e}"))?;
            removed += 1;
        }
    }

    for d in ["D3D12_Optiscaler", "Licenses"] {
        let p = bin_dir.join(d);
        if p.is_dir() {
            fs::remove_dir_all(&p).map_err(|e| format!("Could not remove {d}\\: {e}"))?;
            removed += 1;
        }
    }

    Ok(format!("Removed OptiScaler ({removed} items cleaned from bin\\)"))
}

fn mirror_nvngx_to_streamline(larp_dir: &Path) {
    let dlss_dir = larp_dir.join("bin").join("dlss");
    let sl_dir = larp_dir.join("bin").join("streamline");
    if !sl_dir.exists() {
        return;
    }
    for fname in ["nvngx_dlss.dll", "nvngx_dlssg.dll"] {
        let src = dlss_dir.join(fname);
        let dst = sl_dir.join(fname);
        if src.exists() {
            let _ = fs::copy(&src, &dst);
        }
    }
}

pub fn apply_nv_profile(larp_dir: &str, mb: u32) -> Result<String, String> {
    let larp_exe = Path::new(larp_dir).join("bin").join("larp.exe");
    if !larp_exe.exists() {
        return Err("bin\\larp.exe not found in selected Larp directory".into());
    }
    let exe_str = larp_exe.to_string_lossy().replace('\'', "''");
    let ps = format!(
        "Start-Process -FilePath '{exe_str}' -ArgumentList 'nv-profile','--mb','{mb}' -Verb RunAs -Wait"
    );
    let status = Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("Failed launching elevated nv-profile: {e}"))?;

    if !status.success() {
        return Err("UAC prompt cancelled or nv-profile failed".into());
    }
    Ok(format!("Applied NVIDIA shader heap: {mb} MiB"))
}

/// Cleans up leftover `*.exe.old` file from a previous self-update.
pub fn cleanup_old_launcher_exe() {
    if let Ok(cur) = std::env::current_exe() {
        let old = cur.with_extension("exe.old");
        if old.exists() {
            let _ = fs::remove_file(old);
        }
    }
}

/// Downloads the latest LarpCityLauncher.exe, verifies SHA-256 if available,
/// swaps the running binary via atomic rename, and launches the new executable.
pub fn self_update_launcher(
    exe_url: &str,
    sha256_url: Option<&str>,
    latest_version: &str,
    on_progress: ProgressFn<'_>,
) -> Result<PathBuf, String> {
    let current_exe =
        std::env::current_exe().map_err(|e| format!("Cannot locate current exe: {e}"))?;
    let exe_dir = current_exe
        .parent()
        .ok_or_else(|| "Cannot determine executable directory".to_string())?;

    let new_exe = exe_dir.join("LarpCityLauncher.exe.new");
    let old_exe = current_exe.with_extension("exe.old");

    let got_sha = download_with_progress(
        exe_url,
        &new_exe,
        &format!("LarpCityLauncher {latest_version}"),
        on_progress,
    )?;

    if let Some(s_url) = sha256_url {
        on_progress(86, "Verifying SHA-256 checksum...");
        let client = http_client()?;
        if let Ok(resp) = client.get(s_url).send() {
            if resp.status().is_success() {
                if let Ok(text) = resp.text() {
                    if let Some(expected) = text
                        .split(|c: char| !c.is_ascii_hexdigit())
                        .find(|tok| tok.len() == 64)
                    {
                        if !got_sha.eq_ignore_ascii_case(expected) {
                            let _ = fs::remove_file(&new_exe);
                            return Err(format!(
                                "Launcher SHA-256 mismatch!\nExpected: {}\nGot:      {}",
                                expected.to_uppercase(),
                                got_sha
                            ));
                        }
                    }
                }
            }
        }
    }

    on_progress(94, "Replacing executable and restarting...");
    if old_exe.exists() {
        let _ = fs::remove_file(&old_exe);
    }

    // Windows allows renaming a currently running .exe, then placing the new .exe in its path
    fs::rename(&current_exe, &old_exe).map_err(|e| {
        let _ = fs::remove_file(&new_exe);
        format!("Cannot replace running exe (check folder permissions): {e}")
    })?;

    if let Err(e) = fs::rename(&new_exe, &current_exe) {
        // Rollback so user is never left without their exe
        let _ = fs::rename(&old_exe, &current_exe);
        let _ = fs::remove_file(&new_exe);
        return Err(format!("Failed moving updated exe into place: {e}"));
    }

    on_progress(100, &format!("Restarting into {latest_version}..."));
    Command::new(&current_exe)
        .spawn()
        .map_err(|e| format!("Updated successfully, but failed to auto-restart: {e}"))?;

    Ok(current_exe)
}
