//! Safe auto-updater for Crosshair Overlay.
//!
//! [`check`] reads the latest GitHub release, [`download`] fetches and verifies
//! the installer, [`launch`] starts it. The app must exit after `launch`.
//!
//! The SHA-256 comes from the same GitHub API as the download link, so it guards
//! against corrupted or swapped downloads, not against a compromised GitHub
//! account.

use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use sha2::{Digest, Sha256};
use ureq::http::Uri;

const API_URL: &str = "https://api.github.com/repos/B1progame/ccrosshair/releases/latest";
const API_HOSTS: &[&str] = &["api.github.com"];
const DOWNLOAD_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];
const USER_AGENT: &str = "CrosshairOverlay";
const ASSET_PREFIX: &str = "CrosshairOverlay-Setup-";
const ASSET_SUFFIX: &str = ".exe";
const MAX_SIZE: u64 = 200 * 1024 * 1024;
const MAX_API_BYTES: u64 = 2 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;

/// A newer release whose installer can be downloaded and verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub version: String,
    pub notes: String,
    pub url: String,
    pub size: u64,
    /// Lowercase hex, without the `sha256:` prefix.
    pub sha256: String,
}

#[derive(Debug)]
pub enum Error {
    /// The request failed or GitHub returned an error status.
    Network(String),
    /// The release data or a URL broke one of the safety rules.
    Rejected(String),
    /// The downloaded bytes do not match the published size or hash.
    Integrity(String),
    Io(std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Network(m) => write!(f, "update request failed: {m}"),
            Error::Rejected(m) => write!(f, "update rejected: {m}"),
            Error::Integrity(m) => write!(f, "update verification failed: {m}"),
            Error::Io(e) => write!(f, "update file error: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

fn rejected(message: impl Into<String>) -> Error {
    Error::Rejected(message.into())
}

/// Returns the latest release if it is newer than `current_version`.
pub fn check(current_version: &str) -> Result<Option<Update>> {
    let response = get(
        API_URL,
        API_HOSTS,
        "application/vnd.github+json",
        Duration::from_secs(15),
    )?;
    let mut body = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(MAX_API_BYTES + 1)
        .read_to_end(&mut body)?;
    if body.len() as u64 > MAX_API_BYTES {
        return Err(rejected("release response is too large"));
    }
    parse_release(&body, current_version)
}

/// Downloads the installer into a new random directory and verifies it.
/// `progress` receives `(bytes_done, bytes_total)`. Nothing is left on disk
/// when this fails.
pub fn download(update: &Update, mut progress: impl FnMut(u64, u64)) -> Result<PathBuf> {
    // `Update` has public fields, so validate again before using them.
    let name = asset_name(&update.version)?;
    validate_size(update.size)?;
    validate_hash(&update.sha256)?;
    let response = get(
        &update.url,
        DOWNLOAD_HOSTS,
        "application/octet-stream",
        Duration::from_secs(30 * 60),
    )?;
    save_verified(
        response.into_body().into_reader(),
        &name,
        update.size,
        &update.sha256,
        &mut progress,
    )
}

/// Starts a downloaded installer with `/SILENT`. Exit the app afterwards.
pub fn launch(installer: &Path) -> Result<()> {
    let version = installer
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_prefix(ASSET_PREFIX))
        .and_then(|n| n.strip_suffix(ASSET_SUFFIX));
    let valid = version.is_some_and(|v| parse_version(v).is_some());
    if !valid || !installer.is_absolute() || !installer.is_file() {
        return Err(rejected("not a downloaded installer"));
    }
    let mut command = Command::new(installer);
    command.args(["/SILENT", "/RELAUNCH"]);
    // Update the copy that is running, wherever it was installed.
    if let Some(dir) = std::env::current_exe().ok().as_deref().and_then(Path::parent) {
        command.arg(format!("/DIR={}", dir.display()));
    }
    if let Some(dir) = installer.parent() {
        command.current_dir(dir);
    }
    command.spawn()?;
    Ok(())
}

/// GET with redirects followed by hand, so every hop is checked first.
fn get(
    url: &str,
    hosts: &[&str],
    accept: &str,
    timeout: Duration,
) -> Result<ureq::http::Response<ureq::Body>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(timeout))
        .build()
        .into();

    let mut url = url.to_string();
    for _ in 0..=MAX_REDIRECTS {
        check_url(&url, hosts)?;
        let response = agent
            .get(url.as_str())
            .header("User-Agent", USER_AGENT)
            .header("Accept", accept)
            .call()
            .map_err(|e| Error::Network(e.to_string()))?;
        match response.status().as_u16() {
            200 => return Ok(response),
            301 | 302 | 303 | 307 | 308 => {
                url = response
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| rejected("redirect without a location"))?
                    .to_string();
            }
            status => return Err(Error::Network(format!("HTTP {status}"))),
        }
    }
    Err(rejected("too many redirects"))
}

/// HTTPS and an exact host match: no user info, port or look-alike domain.
fn check_url(url: &str, hosts: &[&str]) -> Result<()> {
    let uri: Uri = url.parse().map_err(|_| rejected("malformed URL"))?;
    let authority = uri.authority().map(|a| a.as_str()).unwrap_or("");
    if uri.scheme_str() != Some("https") || !hosts.iter().any(|h| authority.eq_ignore_ascii_case(h))
    {
        return Err(rejected(format!(
            "URL is not HTTPS on an allowed host: {authority}"
        )));
    }
    Ok(())
}

/// Dot-separated numbers only, e.g. `2.0.1`. Trailing zeros are dropped so that
/// `2.0` equals `2.0.0`.
fn parse_version(text: &str) -> Option<Vec<u64>> {
    let mut parts = text
        .split('.')
        .map(|p| {
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            p.parse().ok()
        })
        .collect::<Option<Vec<u64>>>()?;
    while parts.last() == Some(&0) {
        parts.pop();
    }
    Some(parts)
}

fn strip_v(text: &str) -> &str {
    let text = text.trim();
    text.strip_prefix(['v', 'V']).unwrap_or(text)
}

/// Whether release `latest` is newer than the running `current`. A `current`
/// with a pre-release suffix (`2.0.0-beta`) is older than plain `2.0.0`.
fn is_newer(latest: &str, current: &str) -> Result<bool> {
    let latest = parse_version(latest).ok_or_else(|| rejected("unreadable release version"))?;
    let current = strip_v(current);
    let current = current.split('+').next().unwrap_or(current);
    let (core, prerelease) = match current.split_once('-') {
        Some((core, _)) => (core, true),
        None => (current, false),
    };
    let current = parse_version(core).ok_or_else(|| rejected("unreadable current version"))?;
    Ok(latest > current || (prerelease && latest == current))
}

fn asset_name(version: &str) -> Result<String> {
    if parse_version(version).is_none() {
        return Err(rejected("unreadable release version"));
    }
    Ok(format!("{ASSET_PREFIX}{version}{ASSET_SUFFIX}"))
}

fn validate_size(size: u64) -> Result<()> {
    if size == 0 || size > MAX_SIZE {
        return Err(rejected("installer size is missing or over 200 MB"));
    }
    Ok(())
}

fn validate_hash(hex: &str) -> Result<()> {
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(rejected("installer SHA-256 is malformed"));
    }
    Ok(())
}

fn parse_release(body: &[u8], current_version: &str) -> Result<Option<Update>> {
    let release: serde_json::Value =
        serde_json::from_slice(body).map_err(|_| rejected("unreadable release response"))?;
    if release["draft"] == true || release["prerelease"] == true {
        return Ok(None);
    }
    let tag = release["tag_name"]
        .as_str()
        .ok_or_else(|| rejected("release has no tag"))?;
    let version = strip_v(tag);
    if !is_newer(version, current_version)? {
        return Ok(None);
    }

    let name = asset_name(version)?;
    let asset = release["assets"]
        .as_array()
        .and_then(|assets| assets.iter().find(|a| a["name"] == name.as_str()))
        .ok_or_else(|| rejected(format!("release has no asset named {name}")))?;
    let url = asset["browser_download_url"]
        .as_str()
        .ok_or_else(|| rejected("installer has no download URL"))?;
    check_url(url, DOWNLOAD_HOSTS)?;
    let size = asset["size"].as_u64().unwrap_or(0);
    validate_size(size)?;
    let sha256 = asset["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .ok_or_else(|| rejected("installer has no SHA-256 digest"))?;
    validate_hash(sha256)?;

    Ok(Some(Update {
        version: version.to_string(),
        notes: release["body"].as_str().unwrap_or("").trim().to_string(),
        url: url.to_string(),
        size,
        sha256: sha256.to_ascii_lowercase(),
    }))
}

fn save_verified(
    mut source: impl Read,
    name: &str,
    size: u64,
    sha256: &str,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<PathBuf> {
    // Deleted on drop, so every early return cleans up.
    let dir = tempfile::Builder::new()
        .prefix("crosshair-update-")
        .rand_bytes(16)
        .tempdir()?;
    let partial = dir.path().join("download.part");
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&partial)?;

    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    loop {
        let read = match source.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(Error::Network(e.to_string())),
        };
        done += read as u64;
        if done > size {
            return Err(Error::Integrity("download is larger than announced".into()));
        }
        hasher.update(&buffer[..read]);
        file.write_all(&buffer[..read])?;
        progress(done, size);
    }
    if done != size {
        return Err(Error::Integrity("download is incomplete".into()));
    }
    let actual: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if !actual.eq_ignore_ascii_case(sha256) {
        return Err(Error::Integrity("SHA-256 does not match".into()));
    }
    file.sync_all()?;
    drop(file);

    let installer = dir.path().join(name);
    fs::rename(&partial, &installer)?;
    let _ = dir.keep();
    Ok(installer)
}

#[cfg(test)]
mod tests;
