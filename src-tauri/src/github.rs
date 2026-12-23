use serde::{Deserialize, Serialize};
use std::time::Duration;

const REPO_CONTRIBUTORS: &str =
    "https://api.github.com/repos/JiveTurkey80/pc-care/contributors?per_page=100";
const REPO_LATEST_RELEASE: &str = "https://api.github.com/repos/JiveTurkey80/pc-care/releases/latest";
const RELEASES_PAGE: &str = "https://github.com/JiveTurkey80/pc-care/releases";

#[derive(Debug, Deserialize)]
struct GhContributor {
    login: String,
    avatar_url: String,
    html_url: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Debug, Deserialize)]
struct GhUser {
    name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AboutContributor {
    pub login: String,
    pub name: String,
    pub url: String,
    pub avatar: String,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    draft: bool,
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ReleaseAsset {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub struct LatestRelease {
    pub latest_version: String,
    pub release_url: String,
    pub setup: Option<ReleaseAsset>,
    pub portable: Option<ReleaseAsset>,
    pub setup_hash_url: Option<String>,
    pub portable_hash_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AppReleaseCheck {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub can_install: bool,
}

fn github_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("PC-Care")
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|e| format!("Could not start the GitHub request: {e}"))
}

fn safe_login(login: &str) -> bool {
    !login.is_empty()
        && login.len() <= 39
        && login
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    let mut i = 0;
    while i < data.len() {
        let b0 = data[i];
        let b1 = if i + 1 < data.len() { data[i + 1] } else { 0 };
        let b2 = if i + 2 < data.len() { data[i + 2] } else { 0 };
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if i + 1 < data.len() {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < data.len() {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

async fn fetch_avatar_data_url(client: &reqwest::Client, url: &str) -> String {
    if !url.starts_with("https://avatars.githubusercontent.com/") {
        return String::new();
    }
    let Ok(resp) = client.get(url).send().await else {
        return String::new();
    };
    if !resp.status().is_success() {
        return String::new();
    }
    let mime = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/png")
        .split(';')
        .next()
        .unwrap_or("image/png")
        .trim()
        .to_string();
    if !mime.starts_with("image/") {
        return String::new();
    }
    let Ok(bytes) = resp.bytes().await else {
        return String::new();
    };
    if bytes.is_empty() || bytes.len() > 300_000 {
        return String::new();
    }
    format!("data:{mime};base64,{}", base64_encode(&bytes))
}

async fn fetch_display_name(client: &reqwest::Client, login: &str) -> String {
    let url = format!("https://api.github.com/users/{login}");
    let Ok(resp) = client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
    else {
        return login.to_string();
    };
    if !resp.status().is_success() {
        return login.to_string();
    }
    match resp.json::<GhUser>().await {
        Ok(user) => user
            .name
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| login.to_string()),
        Err(_) => login.to_string(),
    }
}

pub async fn list_contributors() -> Result<Vec<AboutContributor>, String> {
    let client = github_client()?;
    let resp = client
        .get(REPO_CONTRIBUTORS)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Could not reach GitHub: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub returned {}.", resp.status()));
    }
    let rows: Vec<GhContributor> = resp
        .json()
        .await
        .map_err(|e| format!("GitHub sent a contributor list PC Care could not read: {e}"))?;

    let mut people = Vec::new();
    for row in rows {
        if row.kind != "User" || !safe_login(&row.login) {
            continue;
        }
        if !row.html_url.starts_with("https://github.com/") {
            continue;
        }
        let name = fetch_display_name(&client, &row.login).await;
        let avatar = fetch_avatar_data_url(&client, &row.avatar_url).await;
        people.push(AboutContributor {
            login: row.login,
            name,
            url: row.html_url,
            avatar,
        });
    }
    people.sort_by_key(|person| {
        if person.login.eq_ignore_ascii_case("JiveTurkey80") {
            0
        } else {
            1
        }
    });
    Ok(people)
}

fn version_parts(value: &str) -> Vec<u64> {
    value
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse().ok())
        .collect()
}

fn is_newer_version(latest: &str, current: &str) -> bool {
    let mut latest_parts = version_parts(latest);
    let mut current_parts = version_parts(current);
    if latest_parts.is_empty() || current_parts.is_empty() {
        return false;
    }
    let width = latest_parts.len().max(current_parts.len());
    latest_parts.resize(width, 0);
    current_parts.resize(width, 0);
    latest_parts > current_parts
}

fn clean_version(value: &str) -> String {
    value.trim().trim_start_matches(['v', 'V']).to_string()
}

fn safe_release_url(url: &str) -> String {
    let url = url.trim();
    if url.starts_with("https://github.com/JiveTurkey80/pc-care/releases")
        && url.len() <= 180
        && !url.chars().any(|c| c.is_whitespace() || c == '"' || c == '\'')
    {
        url.to_string()
    } else {
        RELEASES_PAGE.to_string()
    }
}

pub fn safe_download_url(url: &str) -> bool {
    let url = url.trim();
    url.starts_with("https://github.com/JiveTurkey80/pc-care/releases/download/")
        && url.len() <= 240
        && !url.contains("..")
        && !url.chars().any(|c| c.is_whitespace() || c == '"' || c == '\'')
}

fn safe_asset_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 120
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ' '))
}

fn parse_sha256_digest(digest: &str) -> Option<String> {
    let digest = digest.trim();
    let hex = digest
        .strip_prefix("sha256:")
        .or_else(|| digest.strip_prefix("SHA256:"))
        .unwrap_or(digest)
        .trim();
    if hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(hex.to_ascii_lowercase())
    } else {
        None
    }
}

fn asset_from_gh(asset: &GhAsset) -> Option<ReleaseAsset> {
    if !safe_asset_name(&asset.name) || !safe_download_url(&asset.browser_download_url) {
        return None;
    }
    Some(ReleaseAsset {
        name: asset.name.clone(),
        url: asset.browser_download_url.clone(),
        size: asset.size,
        sha256: asset
            .digest
            .as_deref()
            .and_then(parse_sha256_digest)
            .unwrap_or_default(),
    })
}

fn pick_assets(assets: &[GhAsset]) -> (Option<ReleaseAsset>, Option<ReleaseAsset>, Option<String>, Option<String>) {
    let mut setup = None;
    let mut portable = None;
    let mut setup_hash_url = None;
    let mut portable_hash_url = None;
    for asset in assets {
        let lower = asset.name.to_ascii_lowercase();
        if lower.ends_with(".exe") && lower.contains("setup") {
            setup = asset_from_gh(asset);
        } else if lower.ends_with(".zip") && lower.contains("portable") {
            portable = asset_from_gh(asset);
        } else if lower.ends_with(".exe.sha256") && lower.contains("setup") {
            if safe_download_url(&asset.browser_download_url) {
                setup_hash_url = Some(asset.browser_download_url.clone());
            }
        } else if lower.ends_with(".zip.sha256") && lower.contains("portable") {
            if safe_download_url(&asset.browser_download_url) {
                portable_hash_url = Some(asset.browser_download_url.clone());
            }
        }
    }
    (setup, portable, setup_hash_url, portable_hash_url)
}

pub async fn fetch_latest_release() -> Result<LatestRelease, String> {
    let client = github_client()?;
    let resp = client
        .get(REPO_LATEST_RELEASE)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Could not reach GitHub: {e}"))?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Err("GitHub does not have a PC Care release yet.".to_string());
    }
    if !resp.status().is_success() {
        return Err(format!("GitHub returned {}.", resp.status()));
    }
    let release: GhRelease = resp
        .json()
        .await
        .map_err(|e| format!("GitHub sent a release PC Care could not read: {e}"))?;
    if release.draft || release.prerelease {
        return Err("GitHub's latest PC Care release is not a public stable build.".to_string());
    }
    let latest_version = clean_version(&release.tag_name);
    if latest_version.is_empty() {
        return Err("GitHub's latest release did not include a version number.".to_string());
    }
    let (setup, portable, setup_hash_url, portable_hash_url) = pick_assets(&release.assets);
    Ok(LatestRelease {
        latest_version,
        release_url: safe_release_url(&release.html_url),
        setup,
        portable,
        setup_hash_url,
        portable_hash_url,
    })
}

pub async fn check_latest_release(current_version: &str) -> Result<AppReleaseCheck, String> {
    let release = fetch_latest_release().await?;
    let current_version = clean_version(current_version);
    let update_available = is_newer_version(&release.latest_version, &current_version);
    Ok(AppReleaseCheck {
        update_available,
        current_version,
        latest_version: release.latest_version,
        release_url: release.release_url,
        can_install: update_available && (release.setup.is_some() || release.portable.is_some()),
    })
}

pub fn version_is_newer(latest: &str, current: &str) -> bool {
    is_newer_version(latest, current)
}
