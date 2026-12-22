use serde::{Deserialize, Serialize};
use std::time::Duration;

const REPO_CONTRIBUTORS: &str =
    "https://api.github.com/repos/JiveTurkey80/pc-care/contributors?per_page=100";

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
