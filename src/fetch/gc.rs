//! Asking Valve's Game Coordinator for a match's demo link.
//!
//! The Web API only hands out share codes. The demo link comes from the Game
//! Coordinator, which only talks to a running, signed in Steam client. The
//! talking happens in [`crate::fetch::steamgc`]; this module reads the
//! `CMsgGCCStrike15_v2_MatchList` reply and runs the child process.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use source2_demo::proto::{CDataGccStrike15V2MatchInfo, CMsgGccStrike15V2MatchList, Message};

use crate::download::MatchInfo;

/// Something that returns the raw `CMsgGCCStrike15_v2_MatchList` bytes
/// for one match.
pub trait MatchLookup: Send + Sync {
    fn lookup(&self, m: &MatchInfo) -> Result<Vec<u8>>;

    /// The raw `MatchList` of the player's recent matches.
    fn recent(&self, accountid: u32) -> Result<Vec<u8>> {
        let _ = accountid;
        bail!("this Steam connection cannot list recent matches")
    }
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

fn replay_of(m: &CDataGccStrike15V2MatchInfo) -> Replay {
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
    Replay {
        match_id: m.matchid.unwrap_or(0),
        url,
        played_at: m.matchtime.map(u64::from),
        map,
    }
}

/// Read a `CMsgGCCStrike15_v2_MatchList`. `None` when it holds no match.
pub fn parse_match_list(bytes: &[u8]) -> Result<Option<Replay>> {
    if bytes.is_empty() {
        bail!("the Steam lookup wrote an empty file");
    }
    let list = CMsgGccStrike15V2MatchList::decode(bytes)
        .context("the Steam lookup did not return a match list")?;
    Ok(list.matches.first().map(replay_of))
}

/// One of the player's recent matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recent {
    pub share_code: String,
    pub replay: Replay,
}

/// The matches in a recent matches reply, newest first. Steam lists the last
/// 8 at most.
///
/// The reply has no share codes, so they are built from the three numbers a
/// share code holds: the match id, the reservation id of the last round and
/// the TV port. A match without them is left out, because its demo could not
/// be asked for later.
pub fn recent_matches(bytes: &[u8]) -> Result<Vec<Recent>> {
    let list =
        CMsgGccStrike15V2MatchList::decode(bytes).context("Steam did not return a match list")?;
    let mut out: Vec<Recent> = list
        .matches
        .iter()
        .filter_map(|m| {
            let outcome_id = m
                .roundstatsall
                .iter()
                .rev()
                .find_map(|r| r.reservationid)
                .or_else(|| m.roundstats_legacy.as_ref().and_then(|r| r.reservationid))?;
            let token = m.watchablematchinfo.as_ref().and_then(|w| w.tv_port)?;
            Some(Recent {
                share_code: crate::download::encode_share_code(&MatchInfo {
                    match_id: m.matchid?,
                    outcome_id,
                    token: token as u16,
                }),
                replay: replay_of(m),
            })
        })
        .collect();
    out.sort_by_key(|r| std::cmp::Reverse((r.replay.played_at, r.replay.match_id)));
    Ok(out)
}

/// Run `exe args` in `cwd` with extra `envs`, wait up to `timeout`, and
/// return the bytes it wrote to `out_file`. On failure the error carries the
/// last line it printed.
pub fn run_child(
    exe: &Path,
    args: &[String],
    cwd: &Path,
    envs: &[(&str, &str)],
    timeout: Duration,
    out_file: &Path,
) -> Result<Vec<u8>> {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd
        .spawn()
        .with_context(|| format!("starting {}", exe.display()))?;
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
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            bail!(
                "Steam gave no answer in {} s. Is Steam open and signed in?",
                timeout.as_secs()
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
        if text.is_empty() {
            bail!("asking Steam for the demo link failed ({status})");
        }
        bail!("{}", last_line(text).trim_start_matches("Error: "));
    }
    std::fs::read(out_file).with_context(|| {
        format!(
            "the Steam lookup finished but wrote no file{}{}",
            if text.is_empty() { "" } else { ": " },
            last_line(text)
        )
    })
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
/// a saved Game Coordinator reply.
pub struct SavedReply(pub PathBuf);

impl MatchLookup for SavedReply {
    fn lookup(&self, _m: &MatchInfo) -> Result<Vec<u8>> {
        std::fs::read(&self.0).with_context(|| format!("reading {}", self.0.display()))
    }

    fn recent(&self, _accountid: u32) -> Result<Vec<u8>> {
        std::fs::read(&self.0).with_context(|| format!("reading {}", self.0.display()))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use source2_demo::proto::{CMsgGccStrike15V2MatchmakingServerRoundStats, WatchableMatchInfo};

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

    /// A recent matches reply: share code and hours since each was played.
    pub fn recent_list(matches: &[(&str, u64)]) -> Vec<u8> {
        let mut list = CMsgGccStrike15V2MatchList::decode(&match_list(1, None, 3)[..]).unwrap();
        let one = list.matches.remove(0);
        for (code, hours) in matches {
            let info = crate::download::decode_share_code(code).unwrap();
            let mut m = one.clone();
            m.matchid = Some(info.match_id);
            m.matchtime = Some((crate::fetch::now_secs() - hours * 3600) as u32);
            m.roundstatsall.last_mut().unwrap().reservationid = Some(info.outcome_id);
            m.watchablematchinfo.as_mut().unwrap().tv_port = Some(u32::from(info.token));
            list.matches.push(m);
        }
        list.encode_to_vec()
    }

    pub struct FakeGc(pub Vec<u8>);
    impl MatchLookup for FakeGc {
        fn lookup(&self, _m: &MatchInfo) -> Result<Vec<u8>> {
            Ok(self.0.clone())
        }
        fn recent(&self, _accountid: u32) -> Result<Vec<u8>> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn recent_matches_get_their_share_codes() {
        let old = "CSGO-GADqf-jjyJ8-cSP2r-smZRo-TO2xK";
        let new = "CSGO-sSwJV-DwH6k-ZTp5e-xQV89-m9ROG";
        let got = recent_matches(&recent_list(&[(old, 48), (new, 24)])).unwrap();
        let codes: Vec<&str> = got.iter().map(|r| r.share_code.as_str()).collect();
        assert_eq!(codes, [new, old]);
        assert_eq!(got[0].replay.map.as_deref(), Some("de_mirage"));
        // Without a TV port there is no code to build.
        assert_eq!(recent_matches(&match_list(1, None, 3)).unwrap(), []);
        let empty = CMsgGccStrike15V2MatchList::default().encode_to_vec();
        assert_eq!(recent_matches(&empty).unwrap(), []);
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

    #[cfg(unix)]
    fn script(dir: &Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join("child.sh");
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[cfg(unix)]
    #[test]
    fn runs_a_child_and_reads_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let reply = dir.path().join("reply.bin");
        std::fs::write(&reply, match_list(7, Some(URL), 3)).unwrap();
        std::fs::write(dir.path().join("steam_appid.txt"), "730").unwrap();
        let exe = script(
            dir.path(),
            &format!(
                "[ -f steam_appid.txt ] && [ \"$SteamAppId\" = 730 ] || exit 9\ncp '{}' \"$2\"",
                reply.display()
            ),
        );
        let out = dir.path().join("out.bin");
        let args = vec!["gc-lookup".to_string(), out.display().to_string()];
        let bytes = run_child(
            &exe,
            &args,
            dir.path(),
            &[("SteamAppId", "730")],
            Duration::from_secs(10),
            &out,
        )
        .unwrap();
        let r = parse_match_list(&bytes).unwrap().unwrap();
        assert_eq!(r.url.as_deref(), Some(URL));
    }

    #[cfg(unix)]
    #[test]
    fn reports_a_failing_child() {
        let dir = tempfile::tempdir().unwrap();
        let exe = script(dir.path(), "echo 'Error: Steam is not running' >&2\nexit 3");
        let out = dir.path().join("out.bin");
        let err = run_child(&exe, &[], dir.path(), &[], Duration::from_secs(10), &out)
            .unwrap_err()
            .to_string();
        assert_eq!(err, "Steam is not running");
    }
}
