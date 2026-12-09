use crate::hardware::HardwareInfo;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedProfile {
    pub name: String,
    pub console_profile: String,
    pub skip_intro: bool,
    pub frame_rate: String,
    pub stream_budget: String,
    pub env_flags: BTreeMap<String, String>,
    pub extra_env: String,
    pub graphics: BTreeMap<String, String>,
}

impl Default for SavedProfile {
    fn default() -> Self {
        Self {
            name: "Main".into(),
            console_profile: "series-s".into(),
            skip_intro: true,
            frame_rate: "60".into(),
            stream_budget: "3000".into(),
            env_flags: BTreeMap::new(),
            extra_env: String::new(),
            graphics: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherConfig {
    pub larp_dir: String,
    pub game_dir: String,
    pub console_profile: String, // "series-s" | "series-x"
    pub release_channel: String, // "stable" | "experimental"
    pub gpu_track: String,       // "auto" | "nvidia" | "amd" | "arc"
    pub auto_check_updates: bool,
    pub auto_tuned: bool, // true once first-run hardware defaults have been applied
    pub skip_intro: bool,
    pub frame_rate: String,      // "default" | "30" | "40" | "60"
    pub stream_budget: String,   // "default" | "1500" | "2000" | ...
    pub env_flags: BTreeMap<String, String>,
    pub extra_env: String,
    pub active_profile: String,
    pub profiles: Vec<SavedProfile>,
    pub total_playtime_secs: u64,
    pub last_session_secs: u64,
    pub playtime_imported: bool,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        let mut env_flags = BTreeMap::new();
        env_flags.insert("LARP_CONTROLS".into(), "auto".into());
        env_flags.insert("LARP_PROMPTS".into(), "auto".into());
        env_flags.insert("LARP_MOUSE_CAMERA".into(), "direct".into());
        env_flags.insert("LARP_MAP_MOUSE".into(), "on".into());
        env_flags.insert("LARP_DS_TRIGGERS".into(), "1".into());
        env_flags.insert("LARP_TRAINER".into(), "1".into());
        // Public-safe defaults: MFG Unlocker off until installed by user
        env_flags.insert("LARP_MFG_UNLOCKER".into(), "0".into());
        env_flags.insert("LARP_FG_BACKEND".into(), "auto".into());
        env_flags.insert("LARP_AUDIO_LOCK".into(), "1".into());
        env_flags.insert("LARP_SETTLE_AT_PRESENT".into(), "1".into());
        env_flags.insert("LARP_GPU_TIMING".into(), "0".into());
        env_flags.insert("LARP_SUBRENDER_WORKERS".into(), "default".into());
        env_flags.insert("LARP_KEEP_DRAWN_PIPELINES".into(), "default".into());
        env_flags.insert("LARP_DLSS_PRESET".into(), "default".into());
        env_flags.insert("LARP_HDR".into(), "0".into());
        env_flags.insert("LARP_SKIP_BINK".into(), "0".into());

        let larp_dir = detect_default_larp_dir();
        let game_dir = detect_game_dir(&larp_dir);

        Self {
            larp_dir,
            game_dir,
            console_profile: "series-s".into(),
            release_channel: "stable".into(), // Public default: Stable
            gpu_track: "auto".into(),         // Auto-detect NVIDIA / AMD / Intel Arc
            auto_check_updates: true,
            auto_tuned: false,
            skip_intro: true,
            frame_rate: "60".into(),
            stream_budget: "3000".into(),
            env_flags,
            extra_env: String::new(),
            active_profile: String::new(),
            profiles: Vec::new(),
            total_playtime_secs: 0,
            last_session_secs: 0,
            playtime_imported: false,
        }
    }
}

/// Portable mode: if `portable.txt` or `config.json` exists next to the `.exe`,
/// stores config beside the `.exe`. Otherwise uses `%APPDATA%\LarpCityLauncher\config.json`.
pub fn config_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("portable.txt").exists() || dir.join("config.json").exists() {
                return dir.join("config.json");
            }
        }
    }
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("LarpCityLauncher").join("config.json")
}

fn detect_default_larp_dir() -> String {
    if let Some(dl) = dirs::download_dir() {
        // Prefer an existing folder containing bin\larp.exe
        if let Ok(entries) = fs::read_dir(&dl) {
            let mut found: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir() && p.join("bin").join("larp.exe").exists())
                .collect();
            found.sort();
            if let Some(last) = found.last() {
                return last.to_string_lossy().to_string();
            }
        }
        // Clean default target for fresh 1-click installation
        return dl.join("LarpCity").to_string_lossy().to_string();
    }
    String::from("LarpCity")
}

fn detect_game_dir(larp_dir: &str) -> String {
    let gd_file = Path::new(larp_dir).join("game-dir.txt");
    if let Ok(text) = fs::read_to_string(&gd_file) {
        if let Some(line) = text.lines().next() {
            let t = line.trim();
            if !t.is_empty() && Path::new(t).join("game_scarlett_master.exe").exists() {
                return t.to_string();
            }
        }
    }
    // Generic scan of direct subdirectories in Downloads for game_scarlett_master.exe
    if let Some(dl) = dirs::download_dir() {
        if let Ok(entries) = fs::read_dir(&dl) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() && p.join("game_scarlett_master.exe").exists() {
                    return p.to_string_lossy().to_string();
                }
            }
        }
    }
    String::new()
}

/// Scans common user folders & top-level drive directories for `game_scarlett_master.exe`.
pub fn auto_find_game_dir() -> Option<String> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(dl) = dirs::download_dir() {
        roots.push(dl);
    }
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join("Desktop"));
        roots.push(home.join("Games"));
    }
    for drive in ["C:\\", "D:\\", "E:\\", "F:\\"] {
        let p = PathBuf::from(drive);
        if p.exists() {
            roots.push(p.clone());
            roots.push(p.join("Games"));
        }
    }
    for root in roots {
        if root.join("game_scarlett_master.exe").exists() {
            return Some(root.to_string_lossy().to_string());
        }
        if let Ok(entries) = fs::read_dir(&root) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() && p.join("game_scarlett_master.exe").exists() {
                    return Some(p.to_string_lossy().to_string());
                }
            }
        }
    }
    None
}

pub fn load_config() -> LauncherConfig {
    let path = config_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(mut cfg) = serde_json::from_str::<LauncherConfig>(&raw) {
            let defaults = LauncherConfig::default();
            for (k, v) in defaults.env_flags {
                cfg.env_flags.entry(k).or_insert(v);
            }
            if cfg.game_dir.is_empty() {
                cfg.game_dir = detect_game_dir(&cfg.larp_dir);
            }
            return cfg;
        }
    }
    let cfg = LauncherConfig::default();
    let _ = save_config(&cfg);
    cfg
}

/// Applies safe hardware-tailored defaults once on first launch (never overwrites manual changes).
pub fn apply_first_run_hardware_defaults(cfg: &mut LauncherConfig, hw: &HardwareInfo) -> bool {
    if cfg.auto_tuned {
        return false;
    }
    cfg.console_profile = hw.recommended_profile.clone();
    cfg.stream_budget = hw.recommended_budget.clone();
    // Enable MFG Unlocker flag only if mfg\winmm.dll is actually present
    let mfg_present = Path::new(&cfg.larp_dir).join("mfg").join("winmm.dll").exists();
    cfg.env_flags
        .insert("LARP_MFG_UNLOCKER".into(), if mfg_present { "1" } else { "0" }.into());
    cfg.auto_tuned = true;
    let _ = save_config(cfg);
    true
}

pub fn save_config(cfg: &LauncherConfig) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating config dir: {e}"))?;
    }
    let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(&path, json).map_err(|e| format!("Failed writing config: {e}"))?;

    let larp_path = Path::new(&cfg.larp_dir);
    if larp_path.exists() {
        if !cfg.game_dir.trim().is_empty() {
            let _ = fs::write(
                larp_path.join("game-dir.txt"),
                format!("{}\r\n", cfg.game_dir.trim()),
            );
        }
        let _ = sync_options_ini(larp_path, &cfg.frame_rate, &cfg.stream_budget);
    }
    Ok(())
}

fn sync_options_ini(larp_path: &Path, frame_rate: &str, stream_budget: &str) -> Result<(), String> {
    let ini_path = larp_path.join("options.ini");
    // Keep options.ini compatible with bin\launch.ps1 (which validates 30/40/60)
    let fr = match frame_rate {
        "30" => "30",
        "40" => "40",
        _ => "60",
    };
    let sb = if stream_budget.trim().is_empty() {
        "default"
    } else {
        stream_budget.trim()
    };
    if let Ok(existing) = fs::read_to_string(&ini_path) {
        let mut out = Vec::new();
        let mut saw_fr = false;
        let mut saw_sb = false;
        for line in existing.lines() {
            let trimmed = line.trim();
            if !trimmed.starts_with(';') && !trimmed.starts_with('#') {
                if trimmed.to_lowercase().starts_with("frame_rate") && trimmed.contains('=') {
                    out.push(format!("frame_rate = {fr}"));
                    saw_fr = true;
                    continue;
                }
                if trimmed.to_lowercase().starts_with("stream_budget") && trimmed.contains('=') {
                    out.push(format!("stream_budget = {sb}"));
                    saw_sb = true;
                    continue;
                }
            }
            out.push(line.to_string());
        }
        if !saw_fr {
            out.push(format!("frame_rate = {fr}"));
        }
        if !saw_sb {
            out.push(format!("stream_budget = {sb}"));
        }
        fs::write(&ini_path, out.join("\r\n")).map_err(|e| e.to_string())?;
    } else {
        let content = format!(
            "; Managed by LarpCity Launcher\r\nframe_rate = {fr}\r\nstream_budget = {sb}\r\n"
        );
        fs::write(&ini_path, content).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildStatus {
    pub larp_exe_exists: bool,
    pub game_exe_exists: bool,
    pub has_agility_sdk: bool,
    pub has_shader_replace: bool,
    pub vc_redist_ok: bool,
    pub installed_version: String,
    pub installed_commit: String,
    pub has_settle_at_present: bool,
    pub cache_pipelines_count: usize,
    pub has_drawn_pipelines: bool,
    pub dlss_files: Vec<String>,
    pub fsr_files: Vec<String>,
    pub streamline_files: Vec<String>,
    pub mfg_installed: bool,
    pub mfg_path: String,
    pub optiscaler_installed: bool,
    pub optiscaler_files: Vec<String>,
    pub last_avg_fps: Option<f64>,
    pub last_vram_mb: Option<u32>,
    pub detected_larp_folders: Vec<String>,
}

pub fn inspect_build(cfg: &LauncherConfig) -> BuildStatus {
    let larp_dir = Path::new(&cfg.larp_dir);
    let larp_exe = larp_dir.join("bin").join("larp.exe");
    let game_exe = Path::new(&cfg.game_dir).join("game_scarlett_master.exe");
    let has_agility_sdk = larp_dir.join("bin").join("D3D12").join("D3D12Core.dll").exists();
    let has_shader_replace = larp_dir.join("bin").join("shader-replace").exists();
    let vc_redist_ok = Path::new(r"C:\Windows\System32\vcruntime140.dll").exists()
        && Path::new(r"C:\Windows\System32\msvcp140.dll").exists();

    let (installed_version, installed_commit) = parse_build_txt(larp_dir);

    let has_settle_at_present = if larp_exe.exists() {
        fs::read(&larp_exe)
            .map(|b| b.windows(22).any(|w| w == b"LARP_SETTLE_AT_PRESENT"))
            .unwrap_or(false)
    } else {
        false
    };

    let pipelines_dir = larp_dir.join("cache").join("pipelines");
    let mut cache_pipelines_count = 0usize;
    if let Ok(entries) = fs::read_dir(&pipelines_dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .starts_with("blobs-")
            {
                if let Ok(sub) = fs::read_dir(&p) {
                    cache_pipelines_count += sub.count();
                }
            }
        }
    }
    let has_drawn_pipelines = pipelines_dir.join("drawn-pipelines.txt").exists();

    let dlss_files = list_dlls(&larp_dir.join("bin").join("dlss"));
    let fsr_files = list_dlls(&larp_dir.join("bin").join("fsr"));
    let streamline_files = list_dlls(&larp_dir.join("bin").join("streamline"));

    let mfg_candidates = [
        larp_dir.join("mfg").join("winmm.dll"),
        larp_dir.join("mfg").join("MFGUnlocker.dll"),
        larp_dir.join("bin").join("mfg").join("winmm.dll"),
    ];
    let mut mfg_installed = false;
    let mut mfg_path = String::new();
    for c in &mfg_candidates {
        if c.exists() {
            mfg_installed = true;
            mfg_path = c.to_string_lossy().to_string();
            break;
        }
    }

    let mut optiscaler_files = Vec::new();
    let bin_dir = larp_dir.join("bin");
    for fname in [
        "dxgi.dll",
        "OptiScaler.ini",
        "libxess_fg.dll",
        "libxell.dll",
        "libxess.dll",
    ] {
        if bin_dir.join(fname).exists() {
            optiscaler_files.push(fname.to_string());
        }
    }
    let optiscaler_installed =
        bin_dir.join("dxgi.dll").exists() && bin_dir.join("OptiScaler.ini").exists();

    let (last_avg_fps, last_vram_mb) =
        parse_last_play_stats(&larp_dir.join("logs").join("play.log"));

    let mut detected_larp_folders = Vec::new();
    if let Some(dl) = dirs::download_dir() {
        if let Ok(entries) = fs::read_dir(&dl) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() && p.join("bin").join("larp.exe").exists() {
                    detected_larp_folders.push(p.to_string_lossy().to_string());
                }
            }
        }
    }
    detected_larp_folders.sort();

    BuildStatus {
        larp_exe_exists: larp_exe.exists(),
        game_exe_exists: game_exe.exists(),
        has_agility_sdk,
        has_shader_replace,
        vc_redist_ok,
        installed_version,
        installed_commit,
        has_settle_at_present,
        cache_pipelines_count,
        has_drawn_pipelines,
        dlss_files,
        fsr_files,
        streamline_files,
        mfg_installed,
        mfg_path,
        optiscaler_installed,
        optiscaler_files,
        last_avg_fps,
        last_vram_mb,
        detected_larp_folders,
    }
}

fn list_dlls(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.to_lowercase().ends_with(".dll") {
                out.push(name);
            }
        }
    }
    out.sort();
    out
}

fn parse_build_txt(larp_dir: &Path) -> (String, String) {
    let path = larp_dir.join("BUILD.txt");
    let mut ver = "Unknown".to_string();
    let mut commit = String::new();
    if let Ok(text) = fs::read_to_string(&path) {
        for line in text.lines() {
            let l = line.trim();
            if ver == "Unknown" {
                if let Some(rest) = l.strip_prefix("Source:") {
                    ver = format!("Source ({})", rest.trim());
                } else {
                    for tok in l.split_whitespace() {
                        let clean = tok.trim_matches(|c: char| !c.is_alphanumeric() && c != '.' && c != '-');
                        if clean.starts_with('v')
                            && clean.len() >= 4
                            && clean.chars().nth(1).map(|c| c.is_ascii_digit()).unwrap_or(false)
                        {
                            ver = clean.to_string();
                            break;
                        }
                    }
                }
            }
            if let Some(rest) = l.strip_prefix("Commit:") {
                commit = rest.trim().chars().take(10).collect();
            }
        }
    }
    (ver, commit)
}

fn parse_last_play_stats(log_path: &Path) -> (Option<f64>, Option<u32>) {
    let text = match fs::read_to_string(log_path) {
        Ok(t) => t,
        Err(_) => return (None, None),
    };
    let mut fps_samples = Vec::new();
    let mut last_vram = None;
    for line in text.lines().rev().take(400) {
        if let Some(idx) = line.find(" fps, ") {
            let before = &line[..idx];
            if let Some(tok) = before.split_whitespace().last() {
                if let Ok(v) = tok.parse::<f64>() {
                    if v > 5.0 && v < 240.0 && line.contains("draws/frame") {
                        fps_samples.push(v);
                    }
                }
            }
        }
        if last_vram.is_none() {
            if let Some(idx) = line.find("the card's own in use ") {
                let after = &line[idx + 22..];
                if let Some(mb_str) = after.split_whitespace().next() {
                    if let Ok(mb) = mb_str.parse::<u32>() {
                        last_vram = Some(mb);
                    }
                }
            }
        }
    }
    let avg_fps = if fps_samples.is_empty() {
        None
    } else {
        fps_samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        Some((fps_samples[fps_samples.len() / 2] * 10.0).round() / 10.0)
    };
    (avg_fps, last_vram)
}

pub fn settings_ini_path(larp_dir: &str) -> PathBuf {
    Path::new(larp_dir)
        .join("data")
        .join("7952987A")
        .join("settings.ini")
}

pub fn read_graphics_settings(larp_dir: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let path = settings_ini_path(larp_dir);
    if let Ok(text) = fs::read_to_string(&path) {
        for line in text.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with(';') || t.starts_with('#') || t.starts_with('[') {
                continue;
            }
            if let Some((k, v)) = t.split_once('=') {
                map.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    map
}

pub fn write_graphics_settings(
    larp_dir: &str,
    updates: &BTreeMap<String, String>,
) -> Result<(), String> {
    let path = settings_ini_path(larp_dir);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let existing = fs::read_to_string(&path).unwrap_or_default();
    let mut out = Vec::new();
    let mut written = std::collections::HashSet::new();

    for line in existing.lines() {
        let t = line.trim();
        if !t.is_empty() && !t.starts_with(';') && !t.starts_with('#') && !t.starts_with('[') {
            if let Some((k, _)) = t.split_once('=') {
                let key = k.trim();
                if let Some(new_val) = updates.get(key) {
                    out.push(format!("{key} = {new_val}"));
                    written.insert(key.to_string());
                    continue;
                }
            }
        }
        out.push(line.to_string());
    }

    if existing.trim().is_empty() {
        out.push("[picture]".to_string());
    }
    for (k, v) in updates {
        if !written.contains(k) {
            out.push(format!("{k} = {v}"));
        }
    }

    fs::write(&path, out.join("\r\n")).map_err(|e| format!("Failed writing settings.ini: {e}"))
}

pub fn reset_untested_graphics(larp_dir: &str) -> Result<usize, String> {
    let path = settings_ini_path(larp_dir);
    let existing =
        fs::read_to_string(&path).map_err(|e| format!("Cannot read settings.ini: {e}"))?;
    let mut out = Vec::new();
    let mut in_untested = false;
    let mut reset_count = 0usize;

    for line in existing.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            in_untested = t.eq_ignore_ascii_case("[untested]");
            out.push(line.to_string());
            continue;
        }
        if in_untested && !t.is_empty() && !t.starts_with(';') && !t.starts_with('#') {
            if let Some((k, v)) = t.split_once('=') {
                if v.trim() != "default" {
                    out.push(format!("{} = default", k.trim()));
                    reset_count += 1;
                    continue;
                }
            }
        }
        out.push(line.to_string());
    }
    fs::write(&path, out.join("\r\n")).map_err(|e| e.to_string())?;
    Ok(reset_count)
}

pub fn save_profile_snapshot(
    cfg: &mut LauncherConfig,
    name: &str,
) -> Result<SavedProfile, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Profile name cannot be empty.".into());
    }
    let graphics = read_graphics_settings(&cfg.larp_dir);
    let profile = SavedProfile {
        name: trimmed.to_string(),
        console_profile: cfg.console_profile.clone(),
        skip_intro: cfg.skip_intro,
        frame_rate: cfg.frame_rate.clone(),
        stream_budget: cfg.stream_budget.clone(),
        env_flags: cfg.env_flags.clone(),
        extra_env: cfg.extra_env.clone(),
        graphics,
    };
    if let Some(existing) = cfg
        .profiles
        .iter_mut()
        .find(|p| p.name.eq_ignore_ascii_case(trimmed))
    {
        *existing = profile.clone();
    } else {
        cfg.profiles.push(profile.clone());
    }
    cfg.active_profile = trimmed.to_string();
    save_config(cfg)?;
    Ok(profile)
}

pub fn apply_profile_by_name(cfg: &mut LauncherConfig, name: &str) -> Result<(), String> {
    let found = cfg
        .profiles
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(name.trim()))
        .cloned()
        .ok_or_else(|| format!("Profile '{}' not found.", name))?;

    cfg.console_profile = found.console_profile;
    cfg.skip_intro = found.skip_intro;
    cfg.frame_rate = found.frame_rate;
    cfg.stream_budget = found.stream_budget;
    cfg.env_flags = found.env_flags;
    cfg.extra_env = found.extra_env;
    cfg.active_profile = found.name;
    cfg.auto_tuned = true;

    save_config(cfg)?;
    if !found.graphics.is_empty() && Path::new(&cfg.larp_dir).exists() {
        write_graphics_settings(&cfg.larp_dir, &found.graphics)?;
    }
    Ok(())
}

pub fn delete_profile_by_name(cfg: &mut LauncherConfig, name: &str) -> Result<(), String> {
    let before = cfg.profiles.len();
    cfg.profiles
        .retain(|p| !p.name.eq_ignore_ascii_case(name.trim()));
    if cfg.profiles.len() == before {
        return Err(format!("Profile '{}' not found.", name));
    }
    if cfg.active_profile.eq_ignore_ascii_case(name.trim()) {
        cfg.active_profile.clear();
    }
    save_config(cfg)?;
    Ok(())
}

/// One-time retroactive playtime import from existing `bin\RTXMFG-*.log` and `logs\play.log`
/// files inside `cfg.larp_dir`. Deduplicates overlapping log files by modification time.
pub fn import_retroactive_playtime(cfg: &mut LauncherConfig) -> bool {
    if cfg.playtime_imported || cfg.total_playtime_secs > 0 {
        return false;
    }
    cfg.playtime_imported = true;

    let larp_dir = Path::new(&cfg.larp_dir);
    if !larp_dir.exists() {
        return false;
    }

    // (end_unix_secs, duration_secs)
    let mut sessions: Vec<(u64, u64)> = Vec::new();

    // 1) Parse RTXMFG-*.log files in bin\ (each stores a distinct past run)
    let bin_dir = larp_dir.join("bin");
    if let Ok(entries) = fs::read_dir(&bin_dir) {
        for e in entries.flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if !name.starts_with("RTXMFG-") || !name.ends_with(".log") {
                continue;
            }
            if let Some((end_ts, dur)) = parse_rtxmfg_session(&path) {
                if dur >= 10 && dur <= 86400 {
                    sessions.push((end_ts, dur));
                }
            }
        }
    }

    // 2) Parse logs\play.log (if not already represented by an RTXMFG log within +/- 180s)
    let play_log = larp_dir.join("logs").join("play.log");
    if let Some((end_ts, dur)) = parse_play_log_session(&play_log) {
        let overlaps = sessions
            .iter()
            .any(|(ets, _)| ets.abs_diff(end_ts) <= 180);
        if !overlaps && dur >= 10 && dur <= 86400 {
            sessions.push((end_ts, dur));
        }
    }

    if sessions.is_empty() {
        return false;
    }

    sessions.sort_by_key(|(end_ts, _)| *end_ts);
    let total: u64 = sessions.iter().map(|(_, d)| *d).sum();
    let last = sessions.last().map(|(_, d)| *d).unwrap_or(0);

    cfg.total_playtime_secs = total;
    cfg.last_session_secs = last;
    let _ = save_config(cfg);
    true
}

fn file_modified_unix(path: &Path) -> u64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn parse_hms_secs(s: &str) -> Option<u64> {
    let mut parts = s.split(':');
    let h: u64 = parts.next()?.parse().ok()?;
    let m: u64 = parts.next()?.parse().ok()?;
    let sec_str = parts.next()?.split('.').next()?;
    let sec: u64 = sec_str.parse().ok()?;
    if h < 24 && m < 60 && sec < 60 {
        Some(h * 3600 + m * 60 + sec)
    } else {
        None
    }
}

fn parse_iso_utc_secs(line: &str) -> Option<u64> {
    // Matches YYYY-MM-DDTHH:MM:SS anywhere near start of line
    let bytes = line.as_bytes();
    if bytes.len() < 19 {
        return None;
    }
    let prefix = &line[..19];
    if &prefix[4..5] != "-" || &prefix[7..8] != "-" || &prefix[10..11] != "T" {
        return None;
    }
    let y: i64 = prefix[0..4].parse().ok()?;
    let mo: i64 = prefix[5..7].parse().ok()?;
    let d: i64 = prefix[8..10].parse().ok()?;
    let hms = parse_hms_secs(&prefix[11..19])?;
    let days = days_from_civil(y, mo, d);
    if days < 0 {
        return None;
    }
    Some((days as u64) * 86400 + hms)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn parse_rtxmfg_session(path: &Path) -> Option<(u64, u64)> {
    use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
    let mut file = fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if len < 64 {
        return None;
    }
    // Read start time from first 16 lines: "Session: process ... started YYYY-MM-DD HH:MM:SS"
    let reader = BufReader::new(&file);
    let mut start_hms: Option<u64> = None;
    for line in reader.lines().take(16).map_while(Result::ok) {
        if let Some(idx) = line.find(" started ") {
            let rest = &line[idx + 9..];
            // Expect "YYYY-MM-DD HH:MM:SS"
            if rest.len() >= 19 {
                start_hms = parse_hms_secs(&rest[11..19]);
                break;
            }
        }
    }
    let start_tod = start_hms?;

    // Read tail bytes for last "[HH:MM:SS." line
    let tail_size = len.min(8192);
    file.seek(SeekFrom::End(-(tail_size as i64))).ok()?;
    let mut buf = Vec::with_capacity(tail_size as usize);
    file.read_to_end(&mut buf).ok()?;
    let tail_text = String::from_utf8_lossy(&buf);

    let mut end_tod: Option<u64> = None;
    for line in tail_text.lines().rev() {
        let t = line.trim();
        if t.starts_with('[') && t.len() >= 10 {
            if let Some(hms) = parse_hms_secs(&t[1..9]) {
                end_tod = Some(hms);
                break;
            }
        }
    }
    let end_tod = end_tod?;
    let dur = if end_tod >= start_tod {
        end_tod - start_tod
    } else {
        (end_tod + 86400) - start_tod
    };
    Some((file_modified_unix(path), dur))
}

fn parse_play_log_session(path: &Path) -> Option<(u64, u64)> {
    use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
    let mut file = fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if len < 64 {
        return None;
    }

    let reader = BufReader::new(&file);
    let mut first_ts: Option<u64> = None;
    for line in reader.lines().take(120).map_while(Result::ok) {
        if let Some(ts) = parse_iso_utc_secs(&line) {
            first_ts = Some(ts);
            break;
        }
    }
    let first_ts = first_ts?;

    let tail_size = len.min(16384);
    file.seek(SeekFrom::End(-(tail_size as i64))).ok()?;
    let mut buf = Vec::with_capacity(tail_size as usize);
    file.read_to_end(&mut buf).ok()?;
    let tail_text = String::from_utf8_lossy(&buf);

    let mut last_ts: Option<u64> = None;
    for line in tail_text.lines().rev() {
        if let Some(ts) = parse_iso_utc_secs(line) {
            last_ts = Some(ts);
            break;
        }
    }
    let last_ts = last_ts?;
    if last_ts <= first_ts {
        return None;
    }
    Some((file_modified_unix(path), last_ts - first_ts))
}
