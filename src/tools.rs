//! Finding ffmpeg, and on Windows fetching it the first time the app records,
//! so there is nothing to install by hand.
//!
//! The Windows download is the static GPL build from BtbN/FFmpeg-Builds on
//! GitHub (it has libx264 and the ddagrab screen grabber). It is checked
//! against the checksum file published next to it, and only `ffmpeg.exe` and
//! `ffprobe.exe` are kept, in `<app dir>/ffmpeg`.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use sha2::{Digest, Sha256};

use crate::fetch::net::{Http, read_text};

pub const ZIP_NAME: &str = "ffmpeg-master-latest-win64-gpl.zip";
const BASE: &str = "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest";

#[derive(Debug, Clone, PartialEq)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

/// A command that opens no console window when the app starts it on Windows.
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// Run `command` and collect what it prints, for `limit` at most. After that
/// it is ended. For programs that print a few lines only.
pub fn output_within(mut command: Command, limit: Duration) -> Result<Output> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let end = Instant::now() + limit;
    while child.try_wait()?.is_none() {
        if Instant::now() >= end {
            let _ = child.kill();
            let _ = child.wait();
            bail!("it took longer than {} s", limit.as_secs());
        }
        sleep(Duration::from_millis(20));
    }
    Ok(child.wait_with_output()?)
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// Where the app keeps its own copy.
pub fn own_dir(app_dir: &Path) -> PathBuf {
    app_dir.join("ffmpeg")
}

fn runs(p: &Path) -> bool {
    command(p)
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Whether this ffmpeg has the filter (e.g. `ddagrab`, which old builds lack).
pub fn has_filter(ffmpeg: &Path, filter: &str) -> bool {
    command(ffmpeg)
        .args(["-hide_banner", "-filters"])
        .output()
        .is_ok_and(|o| {
            String::from_utf8_lossy(&o.stdout)
                .split_whitespace()
                .any(|w| w == filter)
        })
}

/// What this ffmpeg says about a filter and its options.
pub fn filter_help(ffmpeg: &Path, filter: &str) -> String {
    command(ffmpeg)
        .args(["-hide_banner", "-h", &format!("filter={filter}")])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// ffmpeg without downloading: the path from the settings, the app's own
/// copy, then the one on PATH. `need`: a filter it must have.
pub fn find(app_dir: &Path, configured: &str, need: Option<&str>) -> Option<Tools> {
    let ok = |t: &Tools| runs(&t.ffmpeg) && need.is_none_or(|f| has_filter(&t.ffmpeg, f));
    let configured = configured.trim();
    if !configured.is_empty() && configured != "ffmpeg" {
        let ffmpeg = PathBuf::from(configured);
        let ffprobe = ffmpeg.with_file_name(exe("ffprobe"));
        return Some(Tools { ffmpeg, ffprobe }).filter(ok);
    }
    let own = own_dir(app_dir);
    let mine = Tools {
        ffmpeg: own.join(exe("ffmpeg")),
        ffprobe: own.join(exe("ffprobe")),
    };
    if mine.ffmpeg.is_file() && ok(&mine) {
        return Some(mine);
    }
    let path = Tools {
        ffmpeg: PathBuf::from("ffmpeg"),
        ffprobe: PathBuf::from("ffprobe"),
    };
    Some(path).filter(ok)
}

/// ffmpeg, fetched into the app folder when this PC has none that fits.
/// Only Windows downloads; elsewhere ffmpeg comes from the package manager.
pub fn find_or_fetch(
    app_dir: &Path,
    configured: &str,
    need: Option<&str>,
    http: &dyn Http,
    log: &mut dyn FnMut(&str),
) -> Result<Tools> {
    if let Some(t) = find(app_dir, configured, need) {
        return Ok(t);
    }
    if !cfg!(windows) {
        bail!(
            "ffmpeg was not found{}. Install it with your package manager",
            need.map(|f| format!(" with the {f} filter"))
                .unwrap_or_default()
        );
    }
    fetch(http, &own_dir(app_dir), log)
}

/// The checksum for `name` in a `sha256sum` style file.
pub fn parse_sums(text: &str, name: &str) -> Option<[u8; 32]> {
    text.lines().find_map(|l| {
        let mut parts = l.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?.trim_start_matches('*');
        (file == name).then(|| crate::update::parse_sha256(hash))?
    })
}

/// Download, check and unpack ffmpeg into `dir`.
pub fn fetch(http: &dyn Http, dir: &Path, log: &mut dyn FnMut(&str)) -> Result<Tools> {
    log("Getting ffmpeg (about 200 MB, only this once)");
    let (status, body) = http.get(&format!("{BASE}/checksums.sha256"))?;
    if status != 200 {
        bail!("GitHub answered {status} for the ffmpeg checksums");
    }
    let want = parse_sums(&read_text(body), ZIP_NAME)
        .ok_or_else(|| anyhow!("the ffmpeg checksum file has no line for {ZIP_NAME}"))?;
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let zip_path = dir.join("download.zip.part");
    let (status, mut body) = http.get(&format!("{BASE}/{ZIP_NAME}"))?;
    if status != 200 {
        bail!("GitHub answered {status} for the ffmpeg download");
    }
    let mut file = std::fs::File::create(&zip_path)
        .with_context(|| format!("writing {}", zip_path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    let (mut got, mut next_note) = (0u64, 20u64 << 20);
    loop {
        let n = body.read(&mut buf).context("downloading ffmpeg")?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n])?;
        got += n as u64;
        if got >= next_note {
            log(&format!("Getting ffmpeg: {} MB", got >> 20));
            next_note += 20 << 20;
        }
    }
    drop(file);
    let result = (|| {
        if hasher.finalize().as_slice() != want {
            bail!("the ffmpeg download does not match its checksum; try again later");
        }
        log("Unpacking ffmpeg");
        unpack(&zip_path, dir)
    })();
    let _ = std::fs::remove_file(&zip_path);
    result
}

/// Take `bin/ffmpeg.exe` and `bin/ffprobe.exe` out of the zip into `dir`.
pub fn unpack(zip_path: &Path, dir: &Path) -> Result<Tools> {
    let f = std::fs::File::open(zip_path)?;
    let mut zip = zip::ZipArchive::new(f).context("reading the ffmpeg zip")?;
    let mut found = Vec::new();
    for name in ["ffmpeg.exe", "ffprobe.exe"] {
        let entry = zip
            .file_names()
            .filter_map(|n| n.ok())
            .find(|n| n.ends_with(&format!("/bin/{name}")))
            .map(|n| n.into_owned())
            .ok_or_else(|| anyhow!("the ffmpeg zip has no {name}"))?;
        let mut src = zip.by_name(&entry)?;
        let dest = dir.join(name);
        let tmp = dir.join(format!("{name}.part"));
        let mut out = std::fs::File::create(&tmp)?;
        std::io::copy(&mut src, &mut out)?;
        drop(out);
        std::fs::rename(&tmp, &dest)?;
        found.push(dest);
    }
    Ok(Tools {
        ffmpeg: found[0].clone(),
        ffprobe: found[1].clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fetch::net::Body;
    use std::io::Cursor;

    #[cfg(not(windows))]
    #[test]
    fn a_program_that_hangs_is_ended() {
        let mut echo = command("echo");
        echo.arg("0");
        let out = output_within(echo, Duration::from_secs(5)).unwrap();
        assert_eq!(out.stdout, b"0\n");
        let mut hang = command("sleep");
        hang.arg("30");
        let t = Instant::now();
        assert!(output_within(hang, Duration::from_millis(200)).is_err());
        assert!(t.elapsed() < Duration::from_secs(5));
    }

    fn fake_zip() -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default();
        for (name, data) in [
            ("ffmpeg-master-latest-win64-gpl/bin/ffmpeg.exe", "ffmpeg!"),
            ("ffmpeg-master-latest-win64-gpl/bin/ffprobe.exe", "ffprobe!"),
            ("ffmpeg-master-latest-win64-gpl/bin/ffplay.exe", "ffplay!"),
            ("ffmpeg-master-latest-win64-gpl/LICENSE.txt", "GPL"),
        ] {
            z.start_file(name, opts).unwrap();
            z.write_all(data.as_bytes()).unwrap();
        }
        z.finish().unwrap();
        buf.into_inner()
    }

    struct Canned {
        zip: Vec<u8>,
        sums: String,
    }

    impl Http for Canned {
        fn get(&self, url: &str) -> Result<(u16, Body)> {
            let body: Vec<u8> = if url.ends_with("checksums.sha256") {
                self.sums.clone().into_bytes()
            } else if url.ends_with(ZIP_NAME) {
                self.zip.clone()
            } else {
                return Ok((404, Box::new(Cursor::new(Vec::new()))));
            };
            Ok((200, Box::new(Cursor::new(body))))
        }
    }

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn reads_the_checksum_line() {
        let text = "a92ec177c7762dd42adf2bdd1c4baa515cdbdd21c43aa0edaa6c1092ad367fea  ffmpeg-master-latest-win64-gpl.zip\n\
                    d735db3df9b4ced18fe1be88b497f45e710edc25e4958c9abe128fa7296f5c19  ffmpeg-n8.1-latest-win64-gpl-8.1.zip\n";
        assert_eq!(hex(&parse_sums(text, ZIP_NAME).unwrap())[..8], *"a92ec177");
        assert!(parse_sums(text, "other.zip").is_none());
    }

    #[test]
    fn fetches_checks_and_keeps_two_programs() {
        let zip = fake_zip();
        let sums = format!("{}  {ZIP_NAME}\n", hex(&Sha256::digest(&zip)));
        let dir = tempfile::tempdir().unwrap();
        let mut lines = Vec::new();
        let t = fetch(&Canned { zip, sums }, dir.path(), &mut |l| {
            lines.push(l.to_string())
        })
        .unwrap();
        assert_eq!(std::fs::read_to_string(&t.ffmpeg).unwrap(), "ffmpeg!");
        assert_eq!(std::fs::read_to_string(&t.ffprobe).unwrap(), "ffprobe!");
        let mut left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["ffmpeg.exe", "ffprobe.exe"]);
        assert!(lines[0].contains("only this once"));
    }

    #[test]
    fn refuses_a_download_that_does_not_match() {
        let zip = fake_zip();
        let sums = format!("{}  {ZIP_NAME}\n", "00".repeat(32));
        let dir = tempfile::tempdir().unwrap();
        let err = fetch(&Canned { zip, sums }, dir.path(), &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("checksum"), "{err}");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn finds_ffmpeg_on_path_when_installed() {
        let dir = tempfile::tempdir().unwrap();
        if let Some(t) = find(dir.path(), "ffmpeg", None) {
            assert_eq!(t.ffmpeg, PathBuf::from("ffmpeg"));
        }
        // A configured path that does not exist is not used.
        assert!(find(dir.path(), "/no/such/ffmpeg", None).is_none());
    }
}
