//! Our own updates: asks GitHub for the latest release, compares versions and, where the app can
//! install itself (Windows), downloads the installer and checks its SHA-256 against the checksum
//! published with the release. Nothing that fails the check is ever run. Blocking calls: run them
//! off the UI thread (`app/updates.rs`).

use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

use sha2::{Digest, Sha256};

const API: &str = "https://api.github.com/repos/petro-pixel/glassgram/releases/latest";
/// Release pages and assets must come from our own repository, whatever the API answered.
const PAGES: &str = "https://github.com/petro-pixel/glassgram/releases/";
const ASSETS: &str = "https://github.com/petro-pixel/glassgram/releases/download/";
/// The API answer with long release notes stays well under this.
const MAX_JSON: u64 = 2 << 20;
const MAX_SUMS: u64 = 64 << 10;
const MAX_INSTALLER: u64 = 512 << 20;

/// This build's version, as Telegram's Active Sessions shows it too.
pub fn current() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// A file attached to a release.
#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// Lowercase hex from the API's `digest` ("sha256:…"), when GitHub computed one.
    pub sha256: Option<String>,
}

/// The latest published release.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// Without the leading `v`: `0.9.0`.
    pub version: String,
    /// The release notes as written (Markdown).
    pub notes: String,
    pub page: String,
    /// The Windows installer (`Glassgram-<version>-setup.exe`).
    pub installer: Option<Asset>,
    /// A `SHA256SUMS` file, for assets without a `digest`.
    pub sums: Option<Asset>,
}

/// Why an update could not be installed.
#[derive(Debug, PartialEq)]
pub enum Fail {
    /// The release has no checksum for the installer: it is not run, the page opens instead.
    NoChecksum,
    Other(String),
}

/// The only hosts we talk to: the API, release pages and the storage GitHub redirects assets to.
const HOSTS: [&str; 4] = ["api.github.com", "github.com", "objects.githubusercontent.com", "release-assets.githubusercontent.com"];
const MAX_HOPS: usize = 5;

/// Redirects are followed by hand (`get`), so every hop is checked against `HOSTS`.
fn agent(timeout: u64) -> ureq::Agent {
    let config = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(timeout))).https_only(true).max_redirects(0).build();
    ureq::Agent::new_with_config(config)
}

/// A generic client name: nothing about the user goes to GitHub, only the IP it sees anyway.
fn user_agent() -> String {
    format!("Glassgram/{}", current())
}

/// https and one of `HOSTS`, nothing else (no user info, no other port).
fn allowed(url: &str) -> bool {
    let Ok(uri) = url.parse::<ureq::http::Uri>() else { return false };
    let plain = uri.authority().is_some_and(|a| !a.as_str().contains('@') && a.port().is_none());
    plain && uri.scheme_str() == Some("https") && uri.host().is_some_and(|h| HOSTS.contains(&h.to_ascii_lowercase().as_str()))
}

fn get(agent: &ureq::Agent, url: &str) -> Result<ureq::http::Response<ureq::Body>, String> {
    let mut url = url.to_owned();
    for _ in 0..=MAX_HOPS {
        if !allowed(&url) {
            return Err("refused: not a GitHub address".to_owned());
        }
        let accept = if url == API { "application/vnd.github+json" } else { "application/octet-stream" };
        let resp = agent.get(&url).header("User-Agent", user_agent()).header("Accept", accept).call().map_err(|e| e.to_string())?;
        if !resp.status().is_redirection() {
            return Ok(resp);
        }
        // GitHub sends absolute locations; a relative one is refused by `allowed`.
        url = resp.headers().get("location").and_then(|l| l.to_str().ok()).ok_or("redirect without a location")?.to_owned();
    }
    Err("too many redirects".to_owned())
}

/// The latest release if it is newer than this build, `None` when we are up to date.
pub fn check() -> Result<Option<Release>, String> {
    let agent = agent(30);
    let text = get(&agent, API)?.into_body().with_config().limit(MAX_JSON).read_to_string().map_err(|e| e.to_string())?;
    let rel = parse(&text)?;
    Ok(newer(&rel.version, current()).then_some(rel))
}

/// Reads the API's answer, keeping only what points into our own repository.
fn parse(text: &str) -> Result<Release, String> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().ok_or("no tag_name")?;
    let version = tag.trim_start_matches(['v', 'V']).to_owned();
    if parse_version(&version).is_none() {
        return Err(format!("not a version: {tag}"));
    }
    let page = v["html_url"].as_str().filter(|u| u.starts_with(PAGES)).unwrap_or(crate::RELEASES_URL).to_owned();
    let notes = v["body"].as_str().unwrap_or_default().to_owned();
    let assets: Vec<Asset> = v["assets"]
        .as_array()
        .map(|a| a.iter().filter_map(asset).collect())
        .unwrap_or_default();
    // Exactly the name release.yml gives it, nothing that merely looks like it.
    let name = format!("Glassgram-{version}-setup.exe");
    let installer = assets.iter().find(|a| a.name == name).cloned();
    let sums = assets.iter().find(|a| a.name == "SHA256SUMS").cloned();
    Ok(Release { version, notes, page, installer, sums })
}

fn asset(v: &serde_json::Value) -> Option<Asset> {
    let url = v["browser_download_url"].as_str().filter(|u| u.starts_with(ASSETS))?.to_owned();
    let sha256 = v["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).filter(|h| is_hex64(h)).map(str::to_ascii_lowercase);
    Some(Asset { name: v["name"].as_str()?.to_owned(), url, size: v["size"].as_u64().unwrap_or(0), sha256 })
}

fn is_hex64(h: &str) -> bool {
    h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())
}

/// `1.2.3` or `1.2.3-alpha.1` as numbers and the pre-release part.
fn parse_version(v: &str) -> Option<([u64; 3], Option<&str>)> {
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (v.split('+').next().unwrap_or(v), None),
    };
    let pre = pre.map(|p| p.split('+').next().unwrap_or(p));
    let mut it = core.split('.').map(|n| n.parse::<u64>().ok());
    let n = [it.next()??, it.next()??, it.next()??];
    if it.next().is_some() {
        return None;
    }
    Some((n, pre))
}

/// Semver order: `0.9.0-alpha` < `0.9.0` < `0.9.1`; numeric pre-release parts compare as numbers.
pub fn newer(remote: &str, local: &str) -> bool {
    let (Some((rn, rp)), Some((ln, lp))) = (parse_version(remote), parse_version(local)) else { return false };
    if rn != ln {
        return rn > ln;
    }
    match (rp, lp) {
        (None, None) | (Some(_), None) => false,
        (None, Some(_)) => true,
        (Some(r), Some(l)) => {
            let (mut r, mut l) = (r.split('.'), l.split('.'));
            loop {
                match (r.next(), l.next()) {
                    (None, None) => return false,
                    (Some(_), None) => return true,
                    (None, Some(_)) => return false,
                    (Some(a), Some(b)) if a == b => {}
                    (Some(a), Some(b)) => {
                        return match (a.parse::<u64>(), b.parse::<u64>()) {
                            (Ok(x), Ok(y)) => x > y,
                            (Ok(_), Err(_)) => false,
                            (Err(_), Ok(_)) => true,
                            _ => a > b,
                        };
                    }
                }
            }
        }
    }
}

/// The installer's line in a `SHA256SUMS` file (`<hex>  <name>` or `<hex> *<name>`).
fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.trim().split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name && is_hex64(hash)).then(|| hash.to_ascii_lowercase())
    })
}

/// The checksum the installer must have: GitHub's own digest, otherwise our `SHA256SUMS`.
fn expected(rel: &Release, installer: &Asset, agent: &ureq::Agent) -> Result<String, Fail> {
    if let Some(h) = &installer.sha256 {
        return Ok(h.clone());
    }
    let sums = rel.sums.as_ref().ok_or(Fail::NoChecksum)?;
    let text = get(agent, &sums.url).and_then(|r| r.into_body().with_config().limit(MAX_SUMS).read_to_string().map_err(|e| e.to_string())).map_err(Fail::Other)?;
    sum_for(&text, &installer.name).ok_or(Fail::NoChecksum)
}

/// Downloads the installer into a private temp folder and checks its SHA-256; a file that doesn't
/// match is deleted. `progress` gets bytes received and the total (0 while unknown).
pub fn download(rel: &Release, mut progress: impl FnMut(u64, u64)) -> Result<PathBuf, Fail> {
    let installer = rel.installer.as_ref().ok_or(Fail::NoChecksum)?;
    let agent = agent(900);
    let want = expected(rel, installer, &agent)?;
    let resp = get(&agent, &installer.url).map_err(Fail::Other)?;
    let path = crate::platform::temp_file(&crate::platform::safe_file_name(&installer.name));
    let res = (|| -> Result<(), String> {
        let mut file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
        let mut body = resp.into_body();
        let mut reader = body.with_config().limit(MAX_INSTALLER).reader();
        let mut hasher = Sha256::new();
        let mut chunk = vec![0u8; 256 << 10];
        let mut got = 0u64;
        loop {
            let n = reader.read(&mut chunk).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            hasher.update(&chunk[..n]);
            std::io::Write::write_all(&mut file, &chunk[..n]).map_err(|e| e.to_string())?;
            got += n as u64;
            progress(got, installer.size.max(got));
        }
        let hex: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if hex != want {
            return Err("checksum mismatch".to_owned());
        }
        Ok(())
    })();
    match res {
        Ok(()) => Ok(path),
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            Err(Fail::Other(e))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(newer("0.9.0", "0.9.0-alpha"));
        assert!(newer("0.9.1", "0.9.0"));
        assert!(newer("1.0.0", "0.99.99"));
        assert!(newer("0.9.0-beta", "0.9.0-alpha"));
        assert!(newer("0.9.0-alpha.10", "0.9.0-alpha.2"));
        assert!(newer("0.9.0-alpha.1", "0.9.0-alpha"));
        assert!(!newer("0.9.0-alpha", "0.9.0"));
        assert!(!newer("0.9.0", "0.9.0"));
        assert!(!newer("0.8.1", "0.9.0-alpha"));
        assert!(!newer("junk", "0.9.0"));
        assert!(!newer("1.2", "0.9.0"));
    }

    #[test]
    fn hosts() {
        assert!(allowed("https://github.com/petro-pixel/glassgram/releases/download/v1/a.exe"));
        assert!(allowed("https://objects.githubusercontent.com/x?sig=1"));
        assert!(allowed("https://release-assets.githubusercontent.com/x"));
        assert!(!allowed("http://github.com/x"));
        assert!(!allowed("https://github.com.evil.example/x"));
        assert!(!allowed("https://evil.example/github.com"));
        assert!(!allowed("https://user@github.com/x"));
        assert!(!allowed("https://github.com:8443/x"));
        assert!(!allowed("/relative"));
    }

    #[test]
    fn sums() {
        let h = "a".repeat(64);
        let text = format!("{h}  Glassgram.flatpak\n{}  *Glassgram-0.9.0-setup.exe\n", "B".repeat(64));
        assert_eq!(sum_for(&text, "Glassgram-0.9.0-setup.exe"), Some("b".repeat(64)));
        assert_eq!(sum_for(&text, "Glassgram.flatpak"), Some(h));
        assert_eq!(sum_for(&text, "other.exe"), None);
        assert_eq!(sum_for("xyz  Glassgram.flatpak", "Glassgram.flatpak"), None);
    }

    #[test]
    fn release_json() {
        let h = "c".repeat(64);
        let json = format!(
            r#"{{"tag_name":"v0.9.0","html_url":"https://github.com/petro-pixel/glassgram/releases/tag/v0.9.0","body":"notes",
            "assets":[{{"name":"Glassgram-0.9.0-setup.exe","browser_download_url":"https://github.com/petro-pixel/glassgram/releases/download/v0.9.0/Glassgram-0.9.0-setup.exe","size":10,"digest":"sha256:{h}"}},
            {{"name":"SHA256SUMS","browser_download_url":"https://evil.example/SHA256SUMS","size":1}}]}}"#
        );
        let r = parse(&json).expect("parses");
        assert_eq!(r.version, "0.9.0");
        assert_eq!(r.installer.as_ref().and_then(|a| a.sha256.clone()), Some(h));
        // An asset outside our repository is dropped.
        assert!(r.sums.is_none());
        let other = json.replace("Glassgram-0.9.0-setup.exe", "Glassgram-0.9.0-setup-x.exe");
        assert!(parse(&other).expect("parses").installer.is_none());
        let bad = r#"{"tag_name":"v1.0.0","html_url":"https://evil.example/","assets":[]}"#;
        assert_eq!(parse(bad).map(|r| r.page), Ok(crate::RELEASES_URL.to_owned()));
    }
}
