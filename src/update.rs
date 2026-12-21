//! Updating the program from GitHub Releases.
//!
//! The release workflow attaches `cs2clip-<tag>-windows-x64.exe` and a
//! `.sha256` file next to it. We read the latest release through the public
//! REST API (no sign in), compare versions, download the program, check its
//! SHA-256 and swap it in. A running `.exe` cannot be overwritten on Windows
//! but it can be renamed, so the old one moves aside as `*.old.exe` and is
//! deleted on the next start.

use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::fetch::net::{Http, read_text};

/// `owner/name` of the GitHub repository, from Cargo.toml.
pub fn repo_slug() -> &'static str {
    env!("CARGO_PKG_REPOSITORY")
        .trim_start_matches("https://github.com/")
        .trim_end_matches('/')
}

pub fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("crate version parses")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u64, pub u64, pub u64);

impl Version {
    /// `v1.2.3`, `1.2.3` or `1.2`. Anything after a `-` or `+` is ignored.
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim().trim_start_matches(['v', 'V']);
        let core = s.split(['-', '+']).next()?;
        let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
        let major = parts.next()??;
        let minor = parts.next().unwrap_or(Some(0))?;
        let patch = parts.next().unwrap_or(Some(0))?;
        if parts.next().is_some() {
            return None;
        }
        Some(Version(major, minor, patch))
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// The parts of a release we use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub tag: String,
    /// Release page, for "what's new".
    pub page: String,
    pub notes: String,
    /// The Windows program and its checksum file, when attached.
    pub exe_url: Option<String>,
    pub sha256_url: Option<String>,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
}

/// Read a `releases/latest` reply. `None` when it is a draft, a pre-release
/// or its tag is not a version.
pub fn parse_release(json: &str) -> Result<Option<Release>> {
    let r: ApiRelease = serde_json::from_str(json).context("unexpected release reply")?;
    if r.draft || r.prerelease {
        return Ok(None);
    }
    let Some(version) = Version::parse(&r.tag_name) else {
        return Ok(None);
    };
    let find = |suffix: &str| {
        r.assets
            .iter()
            .find(|a| a.name.to_lowercase().ends_with(suffix))
            .map(|a| a.browser_download_url.clone())
    };
    Ok(Some(Release {
        version,
        tag: r.tag_name.clone(),
        page: r.html_url.clone(),
        notes: r.body.clone().unwrap_or_default(),
        exe_url: find("-windows-x64.exe"),
        sha256_url: find("-windows-x64.exe.sha256"),
    }))
}

/// Why a check found nothing to offer. None of these is worth an error box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    /// A newer release is out.
    Newer(Release),
    UpToDate,
    /// The repository is private or has no release yet (404).
    NoReleases,
    /// GitHub's limit of 60 checks an hour per address (403 / 429).
    RateLimited,
    Failed(String),
}

/// Ask GitHub for the latest release of `repo` and compare it with `current`.
pub fn check(http: &dyn Http, repo: &str, current: Version) -> Check {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let (status, body) = match http.get(&url) {
        Ok(r) => r,
        Err(e) => return Check::Failed(format!("{e:#}")),
    };
    let text = read_text(body);
    match status {
        200 => match parse_release(&text) {
            Ok(Some(r)) if r.version > current => Check::Newer(r),
            Ok(_) => Check::UpToDate,
            Err(e) => Check::Failed(format!("{e:#}")),
        },
        404 => Check::NoReleases,
        403 | 429 => Check::RateLimited,
        s => Check::Failed(format!("GitHub answered with HTTP {s}")),
    }
}

fn get_bytes(http: &dyn Http, url: &str, what: &str) -> Result<Vec<u8>> {
    let (status, mut body) = http
        .get(url)
        .with_context(|| format!("downloading {what}"))?;
    if status != 200 {
        bail!("downloading {what} failed with HTTP {status}");
    }
    let mut out = Vec::new();
    body.read_to_end(&mut out)
        .with_context(|| format!("downloading {what}"))?;
    Ok(out)
}

/// `sha256sum` style line: the first word is the hex digest.
pub fn parse_sha256(text: &str) -> Option<[u8; 32]> {
    let hex = text.split_whitespace().next()?;
    if hex.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// Download the release's Windows program and check it against its
/// `.sha256`. A release without a checksum is refused.
pub fn download(http: &dyn Http, r: &Release) -> Result<Vec<u8>> {
    let (Some(exe_url), Some(sha_url)) = (&r.exe_url, &r.sha256_url) else {
        bail!("release {} has no Windows program with a checksum", r.tag);
    };
    let sums = get_bytes(http, sha_url, "the checksum")?;
    let want = parse_sha256(&String::from_utf8_lossy(&sums))
        .context("the checksum file is not a SHA-256")?;
    let exe = get_bytes(http, exe_url, "the update")?;
    let got: [u8; 32] = Sha256::digest(&exe).into();
    if got != want {
        bail!("the download does not match its checksum; nothing was changed");
    }
    if !exe.starts_with(b"MZ") {
        bail!("the download is not a Windows program; nothing was changed");
    }
    Ok(exe)
}

pub fn old_path(p: &Path) -> PathBuf {
    let name = p.file_name().unwrap_or_default().to_string_lossy();
    let stem = name.strip_suffix(".exe").unwrap_or(&name);
    p.with_file_name(format!("{stem}.old.exe"))
}

/// Put `bytes` at `target` (the running program). The current file is
/// renamed to `*.old.exe` first, which Windows allows for a running exe,
/// and put back if the new one cannot take its place.
pub fn install(bytes: &[u8], target: &Path) -> Result<()> {
    let new = target.with_extension("new");
    std::fs::write(&new, bytes).with_context(|| format!("writing {}", new.display()))?;
    let old = old_path(target);
    let _ = std::fs::remove_file(&old);
    if target.exists()
        && let Err(e) = std::fs::rename(target, &old)
    {
        let _ = std::fs::remove_file(&new);
        return Err(e).with_context(|| format!("moving {} aside", target.display()));
    }
    if let Err(e) = std::fs::rename(&new, target) {
        let _ = std::fs::rename(&old, target);
        let _ = std::fs::remove_file(&new);
        return Err(e).with_context(|| format!("writing {}", target.display()));
    }
    Ok(())
}

/// Delete the `*.old.exe` an earlier update left next to `exe`. Errors are
/// ignored: the old file may still be in use for a moment after a restart.
pub fn clean_up(exe: &Path) {
    let _ = std::fs::remove_file(old_path(exe));
}

/// Whether this build should check for updates: release builds only, unless
/// `CS2CLIP_NO_UPDATE` is set.
pub fn checks_enabled() -> bool {
    !cfg!(debug_assertions) && std::env::var_os("CS2CLIP_NO_UPDATE").is_none()
}

/// Whether this build can install an update itself (only the Windows
/// program is published).
pub fn can_install() -> bool {
    cfg!(windows)
}

/// Download, verify and install `r` next to the running program.
pub fn update_running_program(http: &dyn Http, r: &Release) -> Result<PathBuf> {
    let exe = std::env::current_exe().context("finding the running program")?;
    let bytes = download(http, r)?;
    install(&bytes, &exe)?;
    Ok(exe)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fetch::steam::tests::FakeHttp;

    const EXE_URL: &str =
        "https://github.com/o/r/releases/download/v0.3.0/cs2clip-v0.3.0-windows-x64.exe";
    const SHA_URL: &str =
        "https://github.com/o/r/releases/download/v0.3.0/cs2clip-v0.3.0-windows-x64.exe.sha256";

    fn release_json(tag: &str) -> String {
        format!(
            r#"{{"tag_name":"{tag}","html_url":"https://github.com/o/r/releases/tag/{tag}",
               "draft":false,"prerelease":false,"body":"notes",
               "assets":[{{"name":"cs2clip-{tag}-windows-x64.exe","browser_download_url":"{EXE_URL}"}},
                         {{"name":"cs2clip-{tag}-windows-x64.exe.sha256","browser_download_url":"{SHA_URL}"}}]}}"#
        )
    }

    fn sha_line(data: &[u8]) -> Vec<u8> {
        let d: [u8; 32] = Sha256::digest(data).into();
        let hex: String = d.iter().map(|b| format!("{b:02x}")).collect();
        format!("{hex}  cs2clip.exe\n").into_bytes()
    }

    #[test]
    fn versions() {
        assert_eq!(Version::parse("v0.2.0"), Some(Version(0, 2, 0)));
        assert_eq!(Version::parse("1.10"), Some(Version(1, 10, 0)));
        assert_eq!(Version::parse("v2.0.1-rc1"), Some(Version(2, 0, 1)));
        assert_eq!(Version::parse("nightly"), None);
        assert_eq!(Version::parse("1.2.3.4"), None);
        assert!(Version(0, 10, 0) > Version(0, 9, 9));
        assert_eq!(repo_slug(), "Ozcanserifoglu/cs2-highlight-clipper");
        assert_eq!(current_version().to_string(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn finds_a_newer_release() {
        let http = FakeHttp::new(vec![(200, release_json("v0.3.0").into_bytes())]);
        let Check::Newer(r) = check(&http, "o/r", Version(0, 2, 0)) else {
            panic!("expected a newer release");
        };
        assert_eq!(r.version, Version(0, 3, 0));
        assert_eq!(r.exe_url.as_deref(), Some(EXE_URL));
        assert_eq!(r.sha256_url.as_deref(), Some(SHA_URL));
        assert_eq!(
            http.urls.lock().unwrap()[0],
            "https://api.github.com/repos/o/r/releases/latest"
        );
    }

    #[test]
    fn quiet_outcomes() {
        let same = FakeHttp::new(vec![(200, release_json("v0.2.0").into_bytes())]);
        assert_eq!(check(&same, "o/r", Version(0, 2, 0)), Check::UpToDate);
        let private = FakeHttp::new(vec![(404, br#"{"message":"Not Found"}"#.to_vec())]);
        assert_eq!(check(&private, "o/r", Version(0, 2, 0)), Check::NoReleases);
        let limited = FakeHttp::new(vec![(403, b"rate limit".to_vec())]);
        assert_eq!(check(&limited, "o/r", Version(0, 2, 0)), Check::RateLimited);
        let offline = FakeHttp::new(vec![]);
        assert!(matches!(
            check(&offline, "o/r", Version(0, 2, 0)),
            Check::Failed(_)
        ));
        let draft = release_json("v9.0.0").replace(r#""draft":false"#, r#""draft":true"#);
        let draft = FakeHttp::new(vec![(200, draft.into_bytes())]);
        assert_eq!(check(&draft, "o/r", Version(0, 2, 0)), Check::UpToDate);
    }

    #[test]
    fn downloads_and_checks_the_sum() {
        let exe = b"MZ fake program".to_vec();
        let r = parse_release(&release_json("v0.3.0")).unwrap().unwrap();
        let http = FakeHttp::new(vec![(200, sha_line(&exe)), (200, exe.clone())]);
        assert_eq!(download(&http, &r).unwrap(), exe);

        let mut bad = exe.clone();
        bad[4] ^= 1;
        let http = FakeHttp::new(vec![(200, sha_line(&exe)), (200, bad)]);
        assert!(download(&http, &r).is_err());

        let page = b"<html>".to_vec();
        let http = FakeHttp::new(vec![(200, sha_line(&page)), (200, page)]);
        assert!(download(&http, &r).is_err(), "not a program");

        let mut no_sum = r.clone();
        no_sum.sha256_url = None;
        assert!(download(&FakeHttp::new(vec![]), &no_sum).is_err());
    }

    #[test]
    fn installs_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("cs2clip.exe");
        std::fs::write(&exe, b"MZ v1").unwrap();
        install(b"MZ v3", &exe).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZ v3");
        let old = dir.path().join("cs2clip.old.exe");
        assert_eq!(std::fs::read(&old).unwrap(), b"MZ v1");
        assert!(!dir.path().join("cs2clip.new").exists());
        clean_up(&exe);
        assert!(!old.exists());
    }

    #[test]
    fn reads_a_real_reply_if_given() {
        let Some(p) = std::env::var_os("CS2CLIP_RELEASE_JSON") else {
            return;
        };
        let r = parse_release(&std::fs::read_to_string(p).unwrap())
            .unwrap()
            .unwrap();
        eprintln!("{r:?}");
        assert!(r.exe_url.is_some() && r.sha256_url.is_some());
    }

    #[test]
    fn sha_lines() {
        assert!(parse_sha256(&"ab".repeat(32)).is_some());
        assert!(parse_sha256(&format!("{}  file.zip", "AB".repeat(32))).is_some());
        assert!(parse_sha256("xyz").is_none());
    }
}
