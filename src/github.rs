use serde::{Deserialize, Serialize};

const LARP_RELEASES_API: &str = "https://api.github.com/repos/larpcity/larp/releases?per_page=25";
const LAUNCHER_LATEST_API: &str = "https://api.github.com/repos/Domox88/LarpCity-Launcher/releases/latest";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LauncherUpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub exe_url: Option<String>,
    pub sha256_url: Option<String>,
    pub html_url: String,
    pub notes: String,
}

pub fn check_launcher_update() -> Result<LauncherUpdateInfo, String> {
    let current_version = format!("v{}", env!("CARGO_PKG_VERSION"));
    let client = http_client()?;
    let resp = client
        .get(LAUNCHER_LATEST_API)
        .send()
        .map_err(|e| format!("Launcher update check failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub API returned HTTP {}", resp.status()));
    }

    let rel: GhRelease = resp
        .json()
        .map_err(|e| format!("Failed parsing launcher release JSON: {e}"))?;

    let latest_version = rel.tag_name.clone();
    let exe_url = rel
        .assets
        .iter()
        .find(|a| a.name.to_lowercase().ends_with(".exe"))
        .map(|a| a.browser_download_url.clone());
    let sha256_url = rel
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
        .map(|a| a.browser_download_url.clone());

    let update_available =
        exe_url.is_some() && parse_semver(&latest_version) > parse_semver(&current_version);

    Ok(LauncherUpdateInfo {
        current_version,
        latest_version,
        update_available,
        exe_url,
        sha256_url,
        html_url: rel.html_url,
        notes: rel.body.unwrap_or_default(),
    })
}

#[derive(Debug, Clone, Deserialize)]
struct GhAsset {
    name: String,
    size: u64,
    browser_download_url: String,
}

#[derive(Debug, Clone, Deserialize)]
struct GhRelease {
    tag_name: String,
    name: Option<String>,
    published_at: Option<String>,
    prerelease: bool,
    draft: bool,
    body: Option<String>,
    html_url: String,
    assets: Vec<GhAsset>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseInfo {
    pub tag: String,
    pub title: String,
    pub published_at: String,
    pub prerelease: bool,
    pub cache_impact: String, // "NONE" | "FULL" | "PARTIAL" | "UNKNOWN"
    pub body: String,
    pub html_url: String,
    pub update_url: Option<String>,
    pub update_size: u64,
    pub update_sha256: Option<String>,
    pub full_url: Option<String>,
    pub full_size: u64,
    pub full_sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    pub channel: String,
    pub installed_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub pending_count: usize,
    pub latest_release: Option<ReleaseInfo>,
    pub pending_releases: Vec<ReleaseInfo>,
    pub all_releases: Vec<ReleaseInfo>,
}

pub fn http_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .user_agent("LarpCity-Launcher-Public/1.0")
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))
}

pub fn check_updates(channel: &str, installed_version: &str) -> Result<UpdateCheckResult, String> {
    let client = http_client()?;
    let resp = client
        .get(LARP_RELEASES_API)
        .send()
        .map_err(|e| format!("GitHub API request failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub API returned HTTP {}", resp.status()));
    }

    let raw: Vec<GhRelease> = resp
        .json()
        .map_err(|e| format!("Failed parsing GitHub releases JSON: {e}"))?;

    let mut filtered = Vec::new();
    for r in raw {
        if r.draft {
            continue;
        }
        let tl = r.tag_name.to_lowercase();
        // Focus on Windows NVIDIA releases
        if tl.contains("-amd") || tl.contains("-linux") {
            continue;
        }
        if channel == "stable" && r.prerelease {
            continue;
        }

        let update_asset = r.assets.iter().find(|a| {
            let n = a.name.to_lowercase();
            n.contains("windows") && !n.contains("amd") && n.ends_with("update.zip")
        });
        let full_asset = r.assets.iter().find(|a| {
            let n = a.name.to_lowercase();
            n.contains("windows") && !n.contains("amd") && n.ends_with("full.zip")
        });
        if update_asset.is_none() && full_asset.is_none() {
            continue;
        }

        let body = r.body.unwrap_or_default();
        let cache_impact = detect_cache_impact(&body);
        let update_sha256 = update_asset.and_then(|a| extract_sha256(&body, &a.name));
        let full_sha256 = full_asset.and_then(|a| extract_sha256(&body, &a.name));

        filtered.push(ReleaseInfo {
            tag: r.tag_name.clone(),
            title: r.name.unwrap_or_else(|| r.tag_name.clone()),
            published_at: r.published_at.unwrap_or_default(),
            prerelease: r.prerelease,
            cache_impact,
            body,
            html_url: r.html_url,
            update_url: update_asset.map(|a| a.browser_download_url.clone()),
            update_size: update_asset.map(|a| a.size).unwrap_or(0),
            update_sha256,
            full_url: full_asset.map(|a| a.browser_download_url.clone()),
            full_size: full_asset.map(|a| a.size).unwrap_or(0),
            full_sha256,
        });
    }

    filtered.sort_by(|a, b| {
        parse_semver(&b.tag)
            .cmp(&parse_semver(&a.tag))
            .then_with(|| b.published_at.cmp(&a.published_at))
    });

    let is_uninstalled_or_dev = installed_version == "Unknown"
        || installed_version.is_empty()
        || installed_version.starts_with("Source");

    let installed_sem = parse_semver(installed_version);
    let mut pending = Vec::new();
    for rel in &filtered {
        let rel_sem = parse_semver(&rel.tag);
        if is_uninstalled_or_dev {
            pending.push(rel.clone());
            break;
        }
        if rel_sem > installed_sem {
            pending.push(rel.clone());
        }
    }

    let latest_release = filtered.first().cloned();
    let latest_version = latest_release
        .as_ref()
        .map(|r| r.tag.clone())
        .unwrap_or_else(|| "None".into());
    let update_available = !pending.is_empty()
        && !installed_version.starts_with("Source")
        && latest_release
            .as_ref()
            .map(|r| r.tag != installed_version)
            .unwrap_or(false);

    Ok(UpdateCheckResult {
        channel: channel.to_string(),
        installed_version: installed_version.to_string(),
        latest_version,
        update_available,
        pending_count: pending.len(),
        latest_release,
        pending_releases: pending,
        all_releases: filtered,
    })
}

fn parse_semver(tag: &str) -> (u32, u32, u32, u8, u32) {
    let t = tag.trim().trim_start_matches('v');
    let (main_part, pre_part) = match t.split_once('-') {
        Some((m, p)) => (m, Some(p)),
        None => (t, None),
    };
    let mut nums = main_part.split('.').filter_map(|s| s.parse::<u32>().ok());
    let major = nums.next().unwrap_or(0);
    let minor = nums.next().unwrap_or(0);
    let patch = nums.next().unwrap_or(0);
    let (is_stable, rc_num) = match pre_part {
        None => (1u8, 0u32),
        Some(p) => {
            let num = p
                .split(|c: char| !c.is_ascii_digit())
                .filter(|s| !s.is_empty())
                .last()
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(0);
            (0u8, num)
        }
    };
    (major, minor, patch, is_stable, rc_num)
}

fn detect_cache_impact(body: &str) -> String {
    let lower = body.to_lowercase();
    if lower.contains("shader cache impact: none")
        || (lower.contains("cache impact vs") && lower.contains(": none"))
        || lower.contains("no rebuild, no long first start")
        || lower.contains("zero recompile")
    {
        "NONE".into()
    } else if lower.contains("shader cache impact: full")
        || lower.contains("rebuilds the whole shader cache")
        || lower.contains("cache: full")
    {
        "FULL".into()
    } else if lower.contains("rebuilds some pipelines") || lower.contains("static samplers") {
        "PARTIAL".into()
    } else {
        "UNKNOWN".into()
    }
}

fn extract_sha256(body: &str, filename: &str) -> Option<String> {
    for line in body.lines() {
        if line.contains(filename) {
            for tok in line.split(|c: char| !c.is_ascii_hexdigit()) {
                if tok.len() == 64 {
                    return Some(tok.to_uppercase());
                }
            }
        }
    }
    None
}
