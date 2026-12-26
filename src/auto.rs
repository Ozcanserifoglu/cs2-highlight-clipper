//! Making clips on its own while the player is away from the PC.
//!
//! When the switch is on, the app waits until nobody has touched the mouse
//! or keyboard for a while and CS2 is not running, then makes the clips of
//! new analysed matches: their best moments, in every format, joined into one
//! video per match. If the player comes back, it stops before the next view
//! and closes CS2; the match is tried again next time.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::best::{self, Candidate};
use crate::config::Settings;
use crate::fetch::{AccountStore, Library, Status, now_secs};
use crate::record::{CANCELLED, record_and_finish};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoSettings {
    /// Minutes without mouse or keyboard input before clips are made.
    pub idle_minutes: u32,
    /// Most moments per match.
    pub per_match: usize,
    /// Only moments scoring at least this.
    pub min_score: f32,
    /// Most matches per idle stretch, so CS2 does not stay open for hours.
    pub matches_per_run: usize,
}

impl Default for AutoSettings {
    fn default() -> Self {
        AutoSettings {
            idle_minutes: 10,
            per_match: 3,
            min_score: 65.0,
            matches_per_run: 3,
        }
    }
}

/// Seconds since the last mouse or keyboard input on this PC. None where
/// the system cannot tell (anything but Windows for now).
pub fn idle_seconds() -> Option<u64> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::GetTickCount;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
        let mut info = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        // SAFETY: `info` is a valid LASTINPUTINFO with cbSize set.
        if unsafe { GetLastInputInfo(&mut info) } == 0 {
            return None;
        }
        // SAFETY: no arguments.
        let now = unsafe { GetTickCount() };
        Some(u64::from(now.wrapping_sub(info.dwTime)) / 1000)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Whether now is a good time to make clips.
pub fn should_start(idle_s: Option<u64>, cs2_running: bool, s: &AutoSettings) -> bool {
    !cs2_running && idle_s.is_some_and(|i| i >= u64::from(s.idle_minutes) * 60)
}

/// Whether the player is back and a running render should stop.
pub fn player_is_back(idle_s: Option<u64>) -> bool {
    idle_s.is_some_and(|i| i < 5)
}

/// Analysed matches whose clips were not made yet, newest first, with the
/// moments worth making. Matches with nothing worth it come with an empty
/// list, so the caller can mark them done.
pub fn pending(lib: &Library, s: &AutoSettings) -> Vec<(String, Vec<Candidate>)> {
    let (all, _) = best::collect(lib);
    lib.newest_first()
        .into_iter()
        .filter(|e| e.status == Status::Analyzed && e.rendered_at.is_none() && !e.earlier)
        .filter(|e| e.demo.as_ref().is_some_and(|d| d.is_file()))
        .take(s.matches_per_run)
        .map(|e| {
            let demo = e.demo.clone().unwrap_or_default();
            let mine: Vec<Candidate> = all
                .iter()
                .filter(|c| c.demo == demo && c.moment.score >= s.min_score)
                .cloned()
                .collect();
            (e.key.clone(), best::pick(&mine, s.per_match, None, &[]))
        })
        .collect()
}

/// Folder for one match's clips, named after its demo.
pub fn match_dir(clips: &Path, demo: &Path) -> PathBuf {
    let name = demo
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "match".into());
    let stem = name.split('.').next().unwrap_or("match").to_string();
    clips.join(stem)
}

/// Make the clips of pending matches. Returns a line for the user.
pub fn run(
    home: &Path,
    store: &AccountStore,
    settings: &Settings,
    cancel: Arc<AtomicBool>,
    log: &mut dyn FnMut(&str),
) -> Result<String> {
    let account = store.load()?;
    let settings = &account.recording_settings(settings);
    let mut lib = Library::load(home)?;
    let work = pending(&lib, &settings.auto);
    let clips_dir = account.clips_dir(home);
    let mut made = 0;
    let mut matches = 0;
    for (key, picks) in work {
        if !picks.is_empty() {
            let out = match_dir(&clips_dir, &picks[0].demo);
            log(&format!(
                "Making clips of {} moments from {}",
                picks.len(),
                picks[0].map
            ));
            let plan = best::montage(&picks, settings)?;
            let files = match record_and_finish(
                &plan.plans,
                picks.len() > 1,
                &out,
                account.cs2_console_addr(),
                settings,
                home,
                Some(cancel.clone()),
                log,
            ) {
                Ok(f) => f,
                Err(e) if e.to_string() == CANCELLED => {
                    return Ok("Stopped making clips because you came back. The rest \
                               waits for the next time you are away"
                        .to_string());
                }
                Err(e) => return Err(e),
            };
            made += files.files.len();
            matches += 1;
        }
        if let Some(e) = lib.get_mut(&key) {
            e.rendered_at = Some(now_secs());
        }
        lib.save(home)?;
    }
    Ok(match matches {
        0 => "No new moments to make clips of".to_string(),
        n => format!(
            "Made {made} videos from {n} match{} while you were away, in {}",
            if n == 1 { "" } else { "es" },
            clips_dir.display()
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fetch::{Entry, Source, Summary};

    #[test]
    fn starts_only_when_away_and_cs2_is_closed() {
        let s = AutoSettings::default();
        assert!(should_start(Some(600), false, &s));
        assert!(!should_start(Some(599), false, &s));
        assert!(!should_start(Some(3600), true, &s));
        assert!(!should_start(None, false, &s));
        assert!(player_is_back(Some(1)));
        assert!(!player_is_back(Some(60)));
        assert!(!player_is_back(None));
    }

    #[test]
    fn picks_new_matches_and_their_best_moments() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::default();
        for (i, scores) in [[90.0, 50.0, 70.0, 80.0], [40.0, 30.0, 20.0, 10.0]]
            .iter()
            .enumerate()
        {
            let demo = dir.path().join(format!("m{i}.dem"));
            std::fs::write(&demo, b"x").unwrap();
            let json = dir.path().join(format!("m{i}.moments.json"));
            let moments: Vec<String> = scores
                .iter()
                .enumerate()
                .map(|(j, s)| {
                    format!(
                        r#"{{"score":{s},"title":"t{j}","attacker_name":"me","kinds":["peek"],"start_tick":{j}}}"#
                    )
                })
                .collect();
            std::fs::write(&json, format!("[{}]", moments.join(","))).unwrap();
            let mut e = Entry::new(format!("k{i}"), Source::Folder, 100 + i as u64);
            e.status = Status::Analyzed;
            e.demo = Some(demo);
            e.summary = Some(Summary {
                moments_file: Some(json),
                ..Default::default()
            });
            lib.add(e);
        }
        let mut done = Entry::new("old".into(), Source::Folder, 1);
        done.status = Status::Analyzed;
        done.rendered_at = Some(5);
        lib.add(done);
        let mut earlier = lib.entries[0].clone();
        earlier.key = "earlier".into();
        earlier.demo = Some(dir.path().join("earlier.dem"));
        earlier.summary = None;
        std::fs::write(dir.path().join("earlier.dem"), b"x").unwrap();
        earlier.earlier = true;
        lib.add(earlier);

        let p = pending(&lib, &AutoSettings::default());
        assert_eq!(p.len(), 2);
        // Newest first; the weak match has nothing worth a clip.
        assert_eq!(p[0].0, "k1");
        assert!(p[0].1.is_empty());
        let scores: Vec<f32> = p[1].1.iter().map(|c| c.moment.score).collect();
        assert_eq!(scores, [90.0, 80.0, 70.0]);
    }

    #[test]
    fn nothing_pending_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let line = run(
            dir.path(),
            &AccountStore::open(dir.path()),
            &Settings::default(),
            Arc::new(AtomicBool::new(false)),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(line, "No new moments to make clips of");
        assert_eq!(
            match_dir(Path::new("/c"), Path::new("/d/valve-99.dem")),
            Path::new("/c/valve-99")
        );
    }
}
