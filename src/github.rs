use serde::{Deserialize, Serialize};

// Primary official LarpCity release home (Forgejo/Gitea API — no GitHub rate limit)
const LARP_PRIMARY_RELEASES_API: &str =
    "https://git.larpcity.xyz/api/v1/repos/larpcity/larp/releases?limit=40";
// Automatic fallback to GitHub mirror if git.larpcity.xyz is unreachable
const LARP_RELEASES_API: &str = "https://api.github.com/repos/larpcity/larp/releases?per_page=40";
const LARP_TAGS_API: &str = "https://api.github.com/repos/larpcity/larp/tags?per_page=40";
const LARP_RELEASE_BY_TAG_API: &str = "https://api.github.com/repos/larpcity/larp/releases/tags/";
const LARP_RELEASE_LATEST_API: &str = "https://api.github.com/repos/larpcity/larp/releases/latest";
const LAUNCHER_LATEST_API: &str =
    "https://api.github.com/repos/Domox88/LarpCity-Launcher/releases/latest";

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

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct GhAsset {
    name: String,
    size: u64,
    browser_download_url: String,
}

impl Default for GhAsset {
    fn default() -> Self {
        Self {
            name: String::new(),
            size: 0,
            browser_download_url: String::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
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

impl Default for GhRelease {
    fn default() -> Self {
        Self {
            tag_name: String::new(),
            name: None,
            published_at: None,
            prerelease: false,
            draft: false,
            body: None,
            html_url: String::new(),
            assets: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseInfo {
    pub tag: String,
    pub title: String,
    pub published_at: String,
    pub prerelease: bool,
    pub gpu_track: String,    // "nvidia" | "amd" | "arc"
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
    pub gpu_track: String, // resolved: "nvidia" | "amd" | "arc"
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
        .user_agent("LarpCity-Launcher-Public/1.1")
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))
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

pub fn check_updates(
    channel: &str,
    gpu_track: &str, // "nvidia" | "amd" | "arc"
    installed_version: &str,
) -> Result<UpdateCheckResult, String> {
    let resolved_track = match gpu_track.to_lowercase().as_str() {
        "amd" => "amd",
        "arc" | "intel" => "arc",
        _ => "nvidia",
    };

    let client = http_client()?;

    // 1) Fetch from BOTH GitHub and git.larpcity.xyz and merge by tag_name so we never miss
    //    a release regardless of which host receives it first.
    let mut raw: Vec<GhRelease> = Vec::new();
    let mut seen_tags: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut gh_err: Option<String> = None;
    let mut forgejo_err: Option<String> = None;

    match client.get(LARP_RELEASES_API).send() {
        Ok(resp) if resp.status().is_success() => match resp.json::<Vec<GhRelease>>() {
            Ok(list) => {
                for r in list {
                    let key = r.tag_name.to_lowercase();
                    if seen_tags.insert(key) {
                        raw.push(r);
                    }
                }
            }
            Err(e) => gh_err = Some(format!("GitHub JSON error: {e}")),
        },
        Ok(resp) => gh_err = Some(format!("GitHub returned HTTP {}", resp.status())),
        Err(e) => gh_err = Some(format!("GitHub request failed: {e}")),
    }

    match client.get(LARP_PRIMARY_RELEASES_API).send() {
        Ok(resp) if resp.status().is_success() => match resp.json::<Vec<GhRelease>>() {
            Ok(list) => {
                for r in list {
                    let key = r.tag_name.to_lowercase();
                    if seen_tags.insert(key) {
                        raw.push(r);
                    }
                }
            }
            Err(e) => forgejo_err = Some(format!("git.larpcity.xyz JSON error: {e}")),
        },
        Ok(resp) => {
            forgejo_err = Some(format!("git.larpcity.xyz returned HTTP {}", resp.status()));
        }
        Err(e) => {
            forgejo_err = Some(format!("git.larpcity.xyz request failed: {e}"));
        }
    }

    // 2) Final fallback: if both returned empty (e.g. GitHub hides /releases), enumerate /tags
    if raw.is_empty() {
        raw = fetch_releases_via_tags_fallback(&client, channel, resolved_track);
    }

    if raw.is_empty() {
        if let (Some(fe), Some(ge)) = (forgejo_err, gh_err) {
            return Err(format!("{fe}; {ge}"));
        }
    }

    let mut filtered = Vec::new();
    for r in raw {
        if r.draft {
            continue;
        }
        let tl = r.tag_name.to_lowercase();
        if tl.contains("-linux") {
            continue;
        }

        let is_rc_tag = tl.contains("-rc")
            || tl.contains("-beta")
            || tl.contains("-alpha")
            || tl.contains("-test");

        let (update_asset, full_asset) = if resolved_track == "amd" {
            // AMD track: strictly match *-windows-amd-FULL/UPDATE.zip
            // Note: larpcity marks non-RC -amd releases as GitHub prerelease so they don't replace NVIDIA 'Latest'.
            if channel == "stable" && is_rc_tag {
                continue;
            }
            let upd = r.assets.iter().find(|a| {
                a.name.to_lowercase().ends_with("-windows-amd-update.zip")
            });
            let full = r.assets.iter().find(|a| {
                a.name.to_lowercase().ends_with("-windows-amd-full.zip")
            });
            (upd, full)
        } else if resolved_track == "arc" {
            // Intel Arc track: strictly match *-windows-arc-FULL/UPDATE.zip
            if channel == "stable" && is_rc_tag {
                continue;
            }
            let upd = r.assets.iter().find(|a| {
                a.name.to_lowercase().ends_with("-windows-arc-update.zip")
            });
            let full = r.assets.iter().find(|a| {
                a.name.to_lowercase().ends_with("-windows-arc-full.zip")
            });
            (upd, full)
        } else {
            // NVIDIA track: exclude vendor-specific tags (-amd, -arc) and strictly match *-windows-FULL/UPDATE.zip
            if tl.contains("-amd") || tl.contains("-arc") {
                continue;
            }
            if channel == "stable" && (r.prerelease || is_rc_tag) {
                continue;
            }
            let upd = r.assets.iter().find(|a| {
                a.name.to_lowercase().ends_with("-windows-update.zip")
            });
            let full = r.assets.iter().find(|a| {
                a.name.to_lowercase().ends_with("-windows-full.zip")
            });
            (upd, full)
        };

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
            prerelease: is_rc_tag || (resolved_track == "nvidia" && r.prerelease),
            gpu_track: resolved_track.to_string(),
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

    // Also treat switching between NVIDIA / AMD / Intel Arc tracks as an available switch/install
    let installed_lower = installed_version.to_lowercase();
    let installed_is_amd = installed_lower.contains("-amd");
    let installed_is_arc = installed_lower.contains("-arc");
    let track_mismatch = !is_uninstalled_or_dev
        && ((resolved_track == "amd"
            && !installed_is_amd
            && !filtered.iter().any(|r| r.tag == installed_version))
            || (resolved_track == "arc"
                && !installed_is_arc
                && !filtered.iter().any(|r| r.tag == installed_version))
            || (resolved_track == "nvidia" && (installed_is_amd || installed_is_arc)));

    let installed_sem = parse_semver(installed_version);
    let mut pending = Vec::new();
    for rel in &filtered {
        let rel_sem = parse_semver(&rel.tag);
        if is_uninstalled_or_dev || track_mismatch {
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
        gpu_track: resolved_track.to_string(),
        installed_version: installed_version.to_string(),
        latest_version,
        update_available,
        pending_count: pending.len(),
        latest_release,
        pending_releases: pending,
        all_releases: filtered,
    })
}

/// Fallback release loader when GitHub's `/releases` list endpoint returns `[]`
/// (e.g., if the release author's personal account was hidden/suspended while the repo and
/// release assets remain accessible via `/tags` and `/releases/tags/{tag}`).
fn fetch_releases_via_tags_fallback(
    client: &reqwest::blocking::Client,
    channel: &str,
    resolved_track: &str,
) -> Vec<GhRelease> {
    #[derive(Deserialize)]
    struct GhTag {
        name: String,
    }

    let mut out = Vec::new();
    let mut candidate_tags: Vec<String> = Vec::new();

    if let Ok(resp) = client.get(LARP_TAGS_API).send() {
        if resp.status().is_success() {
            if let Ok(tags) = resp.json::<Vec<GhTag>>() {
                for t in tags {
                    let tl = t.name.to_lowercase();
                    // Skip legacy date-versioned tags (v2026.*), linux tags, and ad-hoc -test builds
                    if tl.starts_with("v202") || tl.contains("-linux") || tl.contains("-test") {
                        continue;
                    }
                    let is_rc =
                        tl.contains("-rc") || tl.contains("-beta") || tl.contains("-alpha");
                    if channel == "stable" && is_rc {
                        continue;
                    }
                    let matches_track = match resolved_track {
                        "amd" => tl.contains("-amd") || !tl.contains('-'),
                        "arc" => tl.contains("-arc") || !tl.contains('-'),
                        _ => !tl.contains("-amd") && !tl.contains("-arc"),
                    };
                    if matches_track {
                        candidate_tags.push(t.name);
                    }
                }
            }
        }
    }

    candidate_tags.sort_by(|a, b| parse_semver(b).cmp(&parse_semver(a)));
    candidate_tags.dedup();

    // Limit direct tag lookups to 6 newest matching tags to stay well within GitHub rate limits
    for tag in candidate_tags.into_iter().take(6) {
        let url = format!("{LARP_RELEASE_BY_TAG_API}{tag}");
        if let Ok(resp) = client.get(&url).send() {
            if resp.status().is_success() {
                if let Ok(rel) = resp.json::<GhRelease>() {
                    out.push(rel);
                }
            }
        }
    }

    if out.is_empty() {
        if let Ok(resp) = client.get(LARP_RELEASE_LATEST_API).send() {
            if resp.status().is_success() {
                if let Ok(rel) = resp.json::<GhRelease>() {
                    out.push(rel);
                }
            }
        }
    }

    out
}

/// Parses version tags like `v1.2.6-rc.2`, `v1.2.4-amd`, `v1.2.3-amd.2`, `v1.2.4`.
/// Returns `(major, minor, patch, is_not_rc, sub_num)`.
fn parse_semver(tag: &str) -> (u32, u32, u32, u8, u32) {
    let t = tag.trim().trim_start_matches('v').to_lowercase();
    let (main_part, pre_part) = match t.split_once('-') {
        Some((m, p)) => (m, Some(p)),
        None => (t.as_str(), None),
    };
    let mut nums = main_part.split('.').filter_map(|s| s.parse::<u32>().ok());
    let major = nums.next().unwrap_or(0);
    let minor = nums.next().unwrap_or(0);
    let patch = nums.next().unwrap_or(0);
    let (is_not_rc, sub_num) = match pre_part {
        None => (1u8, 0u32),
        Some(p) => {
            let is_rc = p.contains("rc") || p.contains("beta") || p.contains("alpha");
            let num = p
                .split(|c: char| !c.is_ascii_digit())
                .filter(|s| !s.is_empty())
                .last()
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(0);
            (if is_rc { 0u8 } else { 1u8 }, num)
        }
    };
    (major, minor, patch, is_not_rc, sub_num)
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
