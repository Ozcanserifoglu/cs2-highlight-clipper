//! Asking Valve's Game Coordinator for a match's demo link.
//!
//! The Web API only hands out share codes. The demo link comes from the Game
//! Coordinator, which only talks to a running, signed in Steam client. We
//! use boiler-writter (github.com/akiver/boiler-writter, MIT) for that: it
//! talks to the local Steam client through the Steamworks SDK and writes the
//! `CMsgGCCStrike15_v2_MatchList` reply to a file. The user installs it
//! themselves; we only run it.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use source2_demo::proto::{CMsgGccStrike15V2MatchList, Message};

use crate::download::{MatchInfo, boiler_writter_args};

/// Something that returns the raw `CMsgGCCStrike15_v2_MatchList` bytes
/// for one match.
pub trait MatchLookup: Send + Sync {
    fn lookup(&self, m: &MatchInfo) -> Result<Vec<u8>>;
}

/// What the Game Coordinator told us about one match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replay {
    pub match_id: u64,
    /// Demo link (`.dem.bz2`). Missing while Valve has not stored the demo
    /// yet, or after it expired.
    pub url: Option<String>,
    /// Unix time the match was played.
    pub played_at: Option<u64>,
    pub map: Option<String>,
}

/// Read a `CMsgGCCStrike15_v2_MatchList`. `None` when it holds no match.
pub fn parse_match_list(bytes: &[u8]) -> Result<Option<Replay>> {
    if bytes.is_empty() {
        bail!("boiler-writter wrote an empty file");
    }
    let list = CMsgGccStrike15V2MatchList::decode(bytes)
        .context("boiler-writter's file is not a match list")?;
    let Some(m) = list.matches.first() else {
        return Ok(None);
    };
    // The link is on the last round's stats (as CS Demo Manager and
    // cs-demo-downloader read it).
    let url = m
        .roundstatsall
        .iter()
        .rev()
        .find_map(|r| r.map.clone())
        .or_else(|| m.roundstats_legacy.as_ref().and_then(|r| r.map.clone()))
        .filter(|u| u.starts_with("http://") || u.starts_with("https://"));
    let map = m
        .watchablematchinfo
        .as_ref()
        .and_then(|w| w.game_map.clone())
        .filter(|s| !s.is_empty());
    Ok(Some(Replay {
        match_id: m.matchid.unwrap_or(0),
        url,
        played_at: m.matchtime.map(u64::from),
        map,
    }))
}

/// Runs the boiler-writter program the user installed.
pub struct BoilerWritter {
    pub exe: PathBuf,
    pub timeout: Duration,
}

impl BoilerWritter {
    pub fn new(exe: impl Into<PathBuf>) -> Self {
        BoilerWritter {
            exe: exe.into(),
            timeout: Duration::from_secs(90),
        }
    }

    pub fn check(&self) -> Result<()> {
        if !self.exe.is_file() {
            bail!(
                "boiler-writter not found at {}. Download it from \
                 github.com/akiver/boiler-writter/releases and set its path.",
                self.exe.display()
            );
        }
        Ok(())
    }
}

impl MatchLookup for BoilerWritter {
    fn lookup(&self, m: &MatchInfo) -> Result<Vec<u8>> {
        self.check()?;
        let out_dir = tempfile::tempdir().context("making a temp folder")?;
        let out_file = out_dir.path().join("matchlist.bin");
        let mut cmd = Command::new(&self.exe);
        cmd.args(boiler_writter_args(&out_file, m))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // The Steamworks SDK looks for steam_appid.txt in the working folder,
        // and the boiler-writter download ships one next to the program.
        if let Some(dir) = self.exe.parent().filter(|d| !d.as_os_str().is_empty()) {
            cmd.current_dir(dir);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd
            .spawn()
            .with_context(|| format!("starting {}", self.exe.display()))?;
        let read_pipe = |p: Option<Box<dyn Read + Send>>| {
            std::thread::spawn(move || {
                let mut s = String::new();
                if let Some(mut p) = p {
                    let _ = p.read_to_string(&mut s);
                }
                s
            })
        };
        let out = read_pipe(child.stdout.take().map(|p| Box::new(p) as _));
        let err = read_pipe(child.stderr.take().map(|p| Box::new(p) as _));

        let start = Instant::now();
        let status = loop {
            if let Some(s) = child.try_wait()? {
                break s;
            }
            if start.elapsed() > self.timeout {
                let _ = child.kill();
                let _ = child.wait();
                bail!(
                    "boiler-writter gave no answer in {} s. Is Steam open and signed in?",
                    self.timeout.as_secs()
                );
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        let text = format!(
            "{} {}",
            out.join().unwrap_or_default(),
            err.join().unwrap_or_default()
        );
        let text = text.trim();
        if !status.success() {
            bail!(
                "boiler-writter failed ({status}){}{}. Steam has to be open and signed in.",
                if text.is_empty() { "" } else { ": " },
                last_line(text)
            );
        }
        std::fs::read(&out_file).with_context(|| {
            format!(
                "boiler-writter finished but wrote no file{}{}",
                if text.is_empty() { "" } else { ": " },
                last_line(text)
            )
        })
    }
}

fn last_line(s: &str) -> &str {
    s.lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim()
}

/// Turns a share code into a demo link with any [`MatchLookup`].
pub fn find_replay(gc: &dyn MatchLookup, m: &MatchInfo) -> Result<Option<Replay>> {
    let bytes = gc.lookup(m)?;
    parse_match_list(&bytes)
}

/// Default demo file name for a Valve match.
pub fn demo_file_name(match_id: u64) -> String {
    format!("valve-{match_id}.dem")
}

/// For tests and the CLI's `--gc-file` debugging aid: a lookup that reads
/// a saved boiler-writter file.
pub struct SavedReply(pub PathBuf);

impl MatchLookup for SavedReply {
    fn lookup(&self, _m: &MatchInfo) -> Result<Vec<u8>> {
        std::fs::read(&self.0).with_context(|| format!("reading {}", self.0.display()))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use source2_demo::proto::{
        CDataGccStrike15V2MatchInfo, CMsgGccStrike15V2MatchmakingServerRoundStats,
        WatchableMatchInfo,
    };

    use super::*;

    /// A match list as the Game Coordinator sends it, with `rounds` round
    /// stats and the demo link on the last one.
    pub fn match_list(match_id: u64, url: Option<&str>, rounds: usize) -> Vec<u8> {
        let mut stats: Vec<CMsgGccStrike15V2MatchmakingServerRoundStats> = (0..rounds)
            .map(|i| CMsgGccStrike15V2MatchmakingServerRoundStats {
                reservationid: Some(42),
                round: Some(i as i32 + 1),
                ..Default::default()
            })
            .collect();
        if let Some(last) = stats.last_mut() {
            last.map = url.map(str::to_string);
        }
        CMsgGccStrike15V2MatchList {
            msgrequestid: Some(9139),
            accountid: Some(39_734_273),
            servertime: Some(1_766_300_000),
            matches: vec![CDataGccStrike15V2MatchInfo {
                matchid: Some(match_id),
                matchtime: Some((crate::fetch::now_secs() - 3600) as u32),
                watchablematchinfo: Some(WatchableMatchInfo {
                    game_map: Some("de_mirage".into()),
                    ..Default::default()
                }),
                roundstats_legacy: None,
                roundstatsall: stats,
            }],
            ..Default::default()
        }
        .encode_to_vec()
    }

    pub struct FakeGc(pub Vec<u8>);
    impl MatchLookup for FakeGc {
        fn lookup(&self, _m: &MatchInfo) -> Result<Vec<u8>> {
            Ok(self.0.clone())
        }
    }

    const URL: &str = "http://replay183.valve.net/730/003746219548212478145_1283946410.dem.bz2";

    #[test]
    fn reads_the_link_from_the_last_round() {
        let r = parse_match_list(&match_list(3746219548212478145, Some(URL), 24))
            .unwrap()
            .unwrap();
        assert_eq!(r.match_id, 3746219548212478145);
        assert_eq!(r.url.as_deref(), Some(URL));
        assert!(r.played_at.unwrap() > crate::fetch::now_secs() - 7200);
        assert_eq!(r.map.as_deref(), Some("de_mirage"));
    }

    #[test]
    fn no_link_yet() {
        let r = parse_match_list(&match_list(1, None, 24)).unwrap().unwrap();
        assert_eq!(r.url, None);
    }

    #[test]
    fn empty_list_and_junk() {
        let empty = CMsgGccStrike15V2MatchList::default().encode_to_vec();
        // An empty message encodes to zero bytes, which we treat as a failure.
        assert!(parse_match_list(&empty).is_err());
        let only_header = CMsgGccStrike15V2MatchList {
            msgrequestid: Some(9139),
            ..Default::default()
        }
        .encode_to_vec();
        assert_eq!(parse_match_list(&only_header).unwrap(), None);
        assert!(parse_match_list(&[0xff, 0xff, 0xff, 0xff]).is_err());
    }

    #[test]
    fn ignores_links_that_are_not_http() {
        let r = parse_match_list(&match_list(1, Some("file:///etc/passwd"), 2))
            .unwrap()
            .unwrap();
        assert_eq!(r.url, None);
    }

    #[test]
    fn missing_program_is_a_clear_error() {
        let bw = BoilerWritter::new("/nowhere/boiler-writter");
        let m = crate::download::decode_share_code("CSGO-GADqf-jjyJ8-cSP2r-smZRo-TO2xK").unwrap();
        let err = format!("{:#}", bw.lookup(&m).unwrap_err());
        assert!(err.contains("not found"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn runs_the_program_and_reads_its_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let reply = dir.path().join("reply.bin");
        std::fs::write(&reply, match_list(7, Some(URL), 3)).unwrap();
        let script = dir.path().join("boiler-writter");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\n[ -f steam_appid.txt ] || exit 9\ncp '{}' \"$1\"\n",
                reply.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(dir.path().join("steam_appid.txt"), "730").unwrap();
        let bw = BoilerWritter::new(&script);
        let m = crate::download::decode_share_code("CSGO-GADqf-jjyJ8-cSP2r-smZRo-TO2xK").unwrap();
        let r = find_replay(&bw, &m).unwrap().unwrap();
        assert_eq!(r.url.as_deref(), Some(URL));
    }

    #[cfg(unix)]
    #[test]
    fn reports_a_failing_program() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("boiler-writter");
        std::fs::write(
            &script,
            "#!/bin/sh\necho 'Steam is not running' >&2\nexit 3\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let m = crate::download::decode_share_code("CSGO-GADqf-jjyJ8-cSP2r-smZRo-TO2xK").unwrap();
        let err = format!("{:#}", BoilerWritter::new(&script).lookup(&m).unwrap_err());
        assert!(err.contains("Steam is not running"), "{err}");
    }
}
