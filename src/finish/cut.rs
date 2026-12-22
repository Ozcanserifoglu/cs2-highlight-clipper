//! Which parts of the recorded views go into a finished video. A clutch can
//! take most of a minute with seconds of action in it, so the quiet time
//! between kills is left out, and every victim shows beside their own kill.

use std::ops::Range;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::{Format, RecordedClip};
use crate::detect::clutch::Clutch;
use crate::plan::{Beat, beats, moment_id};

/// Frames a second in every finished video.
pub const FPS: u32 = 60;

/// Seconds shown before a kill, and before the first one.
const BEFORE_S: f32 = 4.0;
const BEFORE_FIRST_S: f32 = 5.0;
/// Seconds shown after a kill, and after the last one.
const AFTER_S: f32 = 2.0;
const AFTER_LAST_S: f32 = 2.5;
/// A gap shorter than this stays in: a jump would show more than it saves.
const SHORTEST_CUT_S: f32 = 2.0;
/// Seconds a view has been recorded when its demo starts to play. Measured on
/// a recording from CS2: the kill feed showed the kill this much later than
/// its tick says.
const LEAD_S: f32 = 0.6;
/// Seconds a victim stays beside the killer after dying when the next victim
/// is about to show.
const DEAD_S: f32 = 0.9;

/// A stretch of one view, alone or with another one beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Piece {
    pub view: usize,
    /// Its first frame, and how many there are.
    pub from: u32,
    pub frames: u32,
    /// The view beside it, and which of its frames goes with the first one
    /// here. Below zero when it starts later; it stands still until then.
    pub beside: Option<(usize, i64)>,
}

/// What one finished video is made of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Take {
    pub pieces: Vec<Piece>,
    /// The same stretches for the sound, without the changes beside them.
    pub sound: Vec<Piece>,
}

impl Take {
    pub fn frames(&self) -> u32 {
        self.pieces.iter().map(|p| p.frames).sum()
    }
}

fn frame(seconds: f32) -> i64 {
    (seconds * FPS as f32).round() as i64
}

/// Seconds into the view that starts at `goto` when `tick` shows.
fn shows_at(clip: &RecordedClip, goto: u32, tick: u32) -> f32 {
    (tick as f32 - goto as f32) / clip.tick_rate.max(1.0) + LEAD_S
}

/// The stretches of the killer's view worth keeping, in seconds.
fn stretches(clip: &RecordedClip, length: f32, cut: bool) -> Vec<Range<f32>> {
    let start = clip.povs[0].goto_tick;
    let times = clip.beats.iter().map(|b| shows_at(clip, start, b.tick));
    let times: Vec<f32> = times.filter(|t| (0.0..length).contains(t)).collect();
    if !cut || times.is_empty() {
        return std::iter::once(0.0..length).collect();
    }
    let mut keep: Vec<Range<f32>> = Vec::new();
    for (i, t) in times.iter().enumerate() {
        let before = if i == 0 { BEFORE_FIRST_S } else { BEFORE_S };
        let after = if i + 1 == times.len() {
            AFTER_LAST_S
        } else {
            AFTER_S
        };
        let (from, to) = ((t - before).max(0.0), (t + after).min(length));
        match keep.last_mut() {
            Some(k) if from - k.end < SHORTEST_CUT_S => k.end = k.end.max(to),
            _ => keep.push(from..to),
        }
    }
    if keep[0].start < SHORTEST_CUT_S {
        keep[0].start = 0.0;
    }
    let last = keep.len() - 1;
    if length - keep[last].end < SHORTEST_CUT_S {
        keep[last].end = length;
    }
    keep
}

/// A victim's view next to the killer's: which one, when it starts and when
/// its kill shows, in seconds of the killer's view.
#[derive(Clone, Copy)]
struct Victim {
    view: usize,
    starts: f32,
    dies: f32,
}

fn victims(clip: &RecordedClip, lengths: &[f32]) -> Vec<Victim> {
    let start = clip.povs[0].goto_tick;
    let mut v: Vec<Victim> = clip
        .povs
        .iter()
        .enumerate()
        .skip(1)
        .map(|(view, p)| {
            let starts = p.goto_tick.saturating_sub(start) as f32 / clip.tick_rate.max(1.0);
            let kill = clip
                .beats
                .iter()
                .find(|b| b.victim.as_ref() == Some(&p.name) && b.tick >= p.goto_tick);
            let dies = match kill {
                Some(b) => shows_at(clip, start, b.tick),
                // Their view stops about a second after they die.
                None => starts + (lengths[view] - 1.0).max(0.0),
            };
            Victim { view, starts, dies }
        })
        .collect();
    v.sort_by(|a, b| a.dies.total_cmp(&b.dies));
    v
}

/// What goes into `fmt` of this clip. `lengths` are its views' lengths in
/// seconds. None when the clip has too few views for the format.
pub fn take(clip: &RecordedClip, fmt: Format, lengths: &[f32], cut: bool) -> Option<Take> {
    if clip.povs.is_empty() || (fmt == Format::SideBySide && clip.povs.len() < 2) {
        return None;
    }
    let piece = |view: usize, r: &Range<f32>, beside: Option<Victim>| {
        let from = frame(r.start).max(0);
        Piece {
            view,
            from: from as u32,
            frames: (frame(r.end) - from).max(1) as u32,
            beside: beside.map(|v| {
                let last = frame(lengths[v.view]) - 6;
                (v.view, (from - frame(v.starts)).min(last.max(0)))
            }),
        }
    };
    let keep = stretches(clip, lengths[0], cut);
    let mut sound: Vec<Piece> = keep.iter().map(|r| piece(0, r, None)).collect();
    if fmt == Format::Sequence {
        sound.extend((1..clip.povs.len()).map(|i| piece(i, &(0.0..lengths[i]), None)));
        return Some(Take {
            pieces: sound.clone(),
            sound,
        });
    }
    let all = victims(clip, lengths);
    let mut pieces = Vec::new();
    for r in &keep {
        let here = |v: &&Victim| r.contains(&v.dies);
        let whole = keep.len() == 1;
        let here: Vec<Victim> = all.iter().filter(|v| whole || here(v)).copied().collect();
        let mut from = r.start;
        for pair in here.windows(2) {
            // From one victim to the next: once the first is dead and the
            // other's view has started, and in time for that kill.
            let (a, b) = (pair[0], pair[1]);
            let latest = (b.dies - 0.5).max((a.dies + b.dies) / 2.0);
            let to = (a.dies + DEAD_S).max(b.starts).min(latest).min(r.end);
            if to - from > 0.1 {
                pieces.push(piece(0, &(from..to), Some(a)));
                from = to;
            }
        }
        pieces.push(piece(0, &(from..r.end), here.last().copied()));
    }
    Some(Take { pieces, sound })
}

/// The parts of a `<demo>.moments.json` that beats come from.
#[derive(Deserialize)]
struct Saved {
    round: Option<u32>,
    attacker_name: String,
    start_tick: u32,
    end_tick: u32,
    clutch: Option<Clutch>,
    kills: Vec<SavedKill>,
    povs: Vec<SavedPov>,
}

#[derive(Deserialize)]
struct SavedKill {
    tick: u32,
    victim: u8,
}

#[derive(Deserialize)]
struct SavedPov {
    slot: u8,
    name: String,
}

/// The beats of a clip recorded before the app wrote them down: from the
/// analysis next to its demo, which the recording's log names. Empty when
/// that is gone; the clip then keeps its whole length.
pub fn recall(dir: &Path, clip: &RecordedClip) -> Vec<Beat> {
    let log = std::fs::read(dir.join("cs2-console.log")).unwrap_or_default();
    let log = String::from_utf8_lossy(&log);
    let mut demos: Vec<PathBuf> = log
        .lines()
        .filter_map(|l| l.strip_prefix("> playdemo ")?.trim().strip_prefix('"'))
        .map(|d| PathBuf::from(d.trim_end_matches('"')))
        .collect();
    demos.dedup();
    demos
        .iter()
        .filter_map(|d| std::fs::read_to_string(crate::fetch::sync::moments_file(d)).ok())
        .filter_map(|t| serde_json::from_str::<Vec<Saved>>(&t).ok())
        .flatten()
        .find(|m| {
            let first = m.kills.first().map_or(m.start_tick, |k| k.tick);
            let id = moment_id(m.round, &m.attacker_name, first);
            clip.id.ends_with(&id)
        })
        .map(|m| {
            let name = |slot| m.povs.iter().find(|p| p.slot == slot);
            let kills = m.kills.iter().map(|k| Beat {
                tick: k.tick,
                victim: name(k.victim).map(|p| p.name.clone()),
            });
            beats(kills.collect(), m.clutch.as_ref(), m.end_tick)
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::PovRole;
    use crate::finish::RecordedPov;

    /// A clip that starts at tick 1000, with victims' views and kills given
    /// in seconds after that.
    fn clip(victims: &[(&str, u32)], beats: &[(u32, Option<&str>)]) -> RecordedClip {
        let pov = |role, name: &str, starts: u32| RecordedPov {
            role,
            name: name.into(),
            file: format!("{name}.mkv"),
            goto_tick: 1000 + starts * 64,
            has_audio: true,
        };
        let mut povs = vec![pov(PovRole::Killer, "ann", 0)];
        povs.extend(victims.iter().map(|v| pov(PovRole::Victim, v.0, v.1)));
        RecordedClip {
            id: "01_r2_ann_1640".into(),
            score: 90.0,
            attacker: "ann".into(),
            title: "3K".into(),
            tick_rate: 64.0,
            povs,
            beats: beats
                .iter()
                .map(|(s, victim)| Beat {
                    tick: 1000 + s * 64,
                    victim: victim.map(String::from),
                })
                .collect(),
        }
    }

    /// Each piece as start, end and the view beside it.
    fn shape(t: &Take) -> Vec<(f32, f32, Option<usize>)> {
        let s = |f: u32| (f as f32 / 6.0).round() / 10.0;
        t.pieces
            .iter()
            .map(|p| (s(p.from), s(p.from + p.frames), p.beside.map(|b| b.0)))
            .collect()
    }

    #[test]
    fn keeps_what_is_around_each_kill() {
        // A clutch with 26 s between its two kills.
        let c = clip(&[("bob", 6)], &[(11, Some("bob")), (37, None)]);
        let t = take(&c, Format::SideBySide, &[46.6, 6.9], true).unwrap();
        assert_eq!(shape(&t), [(6.6, 13.6, Some(1)), (33.6, 40.1, None)]);
        assert_eq!(t.sound.len(), 2);
        assert_eq!(t.frames(), t.sound.iter().map(|p| p.frames).sum::<u32>());
        // The victim's view is in step: it starts 6 s after the killer's.
        assert_eq!(t.pieces[0].beside, Some((1, 36)));
        // One after another, the victim's whole view comes last.
        let t = take(&c, Format::Sequence, &[46.6, 6.9], true).unwrap();
        assert_eq!(t.pieces.len(), 3);
        assert_eq!((t.pieces[2].view, t.pieces[2].frames), (1, 414));
    }

    #[test]
    fn leaves_short_gaps_and_short_clips_alone() {
        let whole = |c: &RecordedClip, cut| {
            let t = take(c, Format::Vertical, &[20.0, 5.0], cut).unwrap();
            t.pieces.len() == 1 && t.frames() == 1200
        };
        // Nothing much before, between or after the kills.
        assert!(whole(
            &clip(&[], &[(5, None), (12, None), (16, None)]),
            true
        ));
        // Turned off, or nothing is known about the clip.
        assert!(whole(&clip(&[], &[(3, None), (17, None)]), false));
        assert!(whole(&clip(&[], &[]), true));
        // Ticks from another part of the demo say nothing.
        assert!(whole(&clip(&[], &[(400, None)]), true));
        assert!(!whole(&clip(&[], &[(3, None), (17, None)]), true));
    }

    #[test]
    fn every_victim_shows_beside_their_own_kill() {
        let c = clip(
            &[("bob", 2), ("cem", 4), ("dan", 25)],
            &[(6, Some("bob")), (9, Some("cem")), (30, Some("dan"))],
        );
        let lengths = [40.0, 5.6, 6.6, 6.6];
        let t = take(&c, Format::Vertical, &lengths, true).unwrap();
        let views: Vec<_> = t.pieces.iter().map(|p| p.beside.unwrap().0).collect();
        assert_eq!(views, [1, 2, 3]);
        // The picture changes between two kills; the sound runs on.
        assert_eq!(t.sound.len(), 2);
        assert_eq!(shape(&t)[0].1, 7.5);
        // In the whole recording too.
        let t = take(&c, Format::Vertical, &lengths, false).unwrap();
        assert_eq!((t.pieces.len(), t.sound.len()), (3, 1));
        assert_eq!(t.frames(), 2400);
        // Two at once: the first makes room in time for the second.
        let c = clip(
            &[("bob", 2), ("cem", 2)],
            &[(6, Some("bob")), (6, Some("cem"))],
        );
        let t = take(&c, Format::Vertical, &[9.0, 5.6, 5.6], true).unwrap();
        assert_eq!(t.pieces.len(), 2);
        assert_eq!(t.frames(), 540);
    }

    #[test]
    fn remembers_older_recordings_from_their_demo() {
        let dir = tempfile::tempdir().unwrap();
        let demo = dir.path().join("valve-1.dem");
        std::fs::write(
            dir.path().join("cs2-console.log"),
            format!("< hello\n> playdemo \"{}\"\n", demo.display()),
        )
        .unwrap();
        let mut c = clip(&[("bob", 6)], &[]);
        assert!(recall(dir.path(), &c).is_empty(), "no analysis");
        let moment = |round: u32, won: bool| {
            serde_json::json!({
                "rank": 4, "round": round, "attacker": 3, "attacker_name": "ann",
                "start_tick": 1000, "end_tick": 4000,
                "clutch": {
                    "player": 3, "team": "Ct", "opponents": 2, "won": won,
                    "start_tick": 1000, "end_tick": 3900, "kills": 2,
                },
                "kills": [{"tick": 1640, "victim": 7}, {"tick": 3368, "victim": 8}],
                "povs": [{"slot": 3, "name": "ann"}, {"slot": 7, "name": "bob"}],
            })
        };
        let file = dir.path().join("valve-1.moments.json");
        let save = |m: &[serde_json::Value]| {
            std::fs::write(&file, serde_json::to_string(m).unwrap()).unwrap()
        };
        save(&[moment(5, true), moment(2, true)]);
        let ticks = |c: &RecordedClip| -> Vec<u32> {
            recall(dir.path(), c).iter().map(|b| b.tick).collect()
        };
        // Everyone was killed, so waiting for the round to end is quiet time.
        assert_eq!(ticks(&c), [1640, 3368]);
        assert_eq!(recall(dir.path(), &c)[0].victim.as_deref(), Some("bob"));
        save(&[moment(2, false)]);
        assert_eq!(ticks(&c), [1640, 3368, 3900]);
        c.id = "01_r9_ann_1640".into();
        assert!(ticks(&c).is_empty(), "another round");
    }
}
