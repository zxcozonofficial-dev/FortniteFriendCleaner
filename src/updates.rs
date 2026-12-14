//! Startup update check against GitHub Releases (one anonymous GET, fails silently).

use std::time::Duration;

use serde::Deserialize;

/// `owner/repo` the releases are published to.
pub const GITHUB_REPO: &str = "zxcozonofficial-dev/FortniteFriendCleaner";

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

/// Returns the latest release if it is newer than the running build.
pub fn check_latest() -> Option<UpdateInfo> {
    let http = reqwest::blocking::Client::builder()
        .user_agent(concat!("FortniteFriendCleaner/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(8))
        .build()
        .ok()?;
    let url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest");
    let resp = http
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let rel: Release = resp.json().ok()?;
    if rel.draft || rel.prerelease {
        return None;
    }
    let latest = rel.tag_name.trim_start_matches(['v', 'V']).to_string();
    is_newer(&latest, env!("CARGO_PKG_VERSION")).then_some(UpdateInfo {
        version: latest,
        url: rel.html_url,
    })
}

/// Numeric dotted-version comparison ("1.10.0" > "1.9.3"); pre-release suffixes ignored.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> {
        v.split(['.', '-', '+'])
            .take(3)
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect()
    };
    let (a, b) = (parse(candidate), parse(current));
    for i in 0..3 {
        let (x, y) = (
            a.get(i).copied().unwrap_or(0),
            b.get(i).copied().unwrap_or(0),
        );
        if x != y {
            return x > y;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn version_compare() {
        assert!(is_newer("1.1.0", "1.0.0"));
        assert!(is_newer("1.10.0", "1.9.9"));
        assert!(is_newer("2.0", "1.99.99"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("1.0.0", "1.1.0"));
        assert!(!is_newer("garbage", "1.0.0"));
    }
}
