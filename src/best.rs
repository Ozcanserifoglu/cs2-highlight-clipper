//! Your best moments across every match in the library, measured against
//! your own usual level, and a montage plan for them.
//!
//! Each analysed demo has a `<name>.moments.json` next to it. This module
//! reads those files, ranks every moment by score, and marks the ones above
//! your usual: the 75th percentile of all your scores. The plan for a
//! montage parses only the demos it needs.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::config::Settings;
use crate::detect::{HighlightKind, find_moments};
use crate::fetch::{Library, Status};
use crate::plan::{RecordingPlan, build_plan};

/// The parts of a saved moment that ranking needs.
#[derive(Debug, Clone, Deserialize)]
pub struct SavedMoment {
    pub score: f32,
    pub title: String,
    pub attacker_name: String,
    #[serde(default)]
    pub round: Option<u32>,
    #[serde(default)]
    pub kinds: Vec<HighlightKind>,
    pub start_tick: u32,
}

#[derive(Debug, Clone)]
pub struct Candidate {
    pub demo: PathBuf,
    /// Whose moments the demo's analysis kept, as a name.
    pub player: Option<String>,
    pub map: String,
    /// Unix time the match was played or first seen.
    pub when: u64,
    pub moment: SavedMoment,
}

/// Every saved moment of every analysed match whose demo is still on disk.
/// Matches whose file cannot be read are skipped and named in `skipped`.
pub fn collect(lib: &Library) -> (Vec<Candidate>, Vec<String>) {
    let mut out = Vec::new();
    let mut skipped = Vec::new();
    for e in &lib.entries {
        if e.status != Status::Analyzed {
            continue;
        }
        let (Some(demo), Some(summary)) = (&e.demo, &e.summary) else {
            continue;
        };
        let Some(file) = &summary.moments_file else {
            continue;
        };
        let read = std::fs::read_to_string(file)
            .ok()
            .and_then(|t| serde_json::from_str::<Vec<SavedMoment>>(&t).ok());
        let Some(moments) = read else {
            skipped.push(e.title());
            continue;
        };
        for m in moments {
            out.push(Candidate {
                demo: demo.clone(),
                player: summary.player.clone(),
                map: e.map.clone().unwrap_or_default(),
                when: e.played_at.unwrap_or(e.added_at),
                moment: m,
            });
        }
    }
    (out, skipped)
}

/// The score above which a moment beats your usual: the 75th percentile.
/// None with fewer than 8 moments, which is too few to say what usual is.
pub fn usual_level(scores: &[f32]) -> Option<f32> {
    if scores.len() < 8 {
        return None;
    }
    let mut s = scores.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    let pos = 0.75 * (s.len() - 1) as f32;
    let (lo, hi) = (pos.floor() as usize, pos.ceil() as usize);
    Some(s[lo] + (s[hi] - s[lo]) * (pos - lo as f32))
}

/// The `n` best, newest match first on equal score. `since`: only matches
/// at or after this Unix time. `kinds`: only these kinds (empty: all).
pub fn pick(
    cands: &[Candidate],
    n: usize,
    since: Option<u64>,
    kinds: &[HighlightKind],
) -> Vec<Candidate> {
    let mut v: Vec<Candidate> = cands
        .iter()
        .filter(|c| since.is_none_or(|t| c.when >= t))
        .filter(|c| kinds.is_empty() || c.moment.kinds.iter().any(|k| kinds.contains(k)))
        .cloned()
        .collect();
    v.sort_by(|a, b| {
        b.moment
            .score
            .total_cmp(&a.moment.score)
            .then(b.when.cmp(&a.when))
    });
    v.truncate(n);
    v
}

/// Several plans, one per demo, recorded in one go and joined into one video.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Montage {
    pub plans: Vec<RecordingPlan>,
}

/// Read a file written by `cs2clip plan` or `cs2clip best`.
pub fn load_plans(path: &Path) -> Result<(Vec<RecordingPlan>, bool)> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let v: serde_json::Value =
        serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
    if v.get("plans").is_some() {
        let m: Montage = serde_json::from_value(v)?;
        Ok((m.plans, true))
    } else {
        Ok((vec![serde_json::from_value(v)?], false))
    }
}

/// Build the montage plan for the picked moments. Clips are numbered by
/// their place in the pick, so the file names stay unique across demos.
pub fn montage(picks: &[Candidate], settings: &Settings) -> Result<Montage> {
    let mut demos: Vec<&Path> = Vec::new();
    for c in picks {
        if !demos.contains(&c.demo.as_path()) {
            demos.push(&c.demo);
        }
    }
    let mut plans = Vec::new();
    for demo in demos {
        let tl = crate::parse::parse_file(demo)?;
        let mine: Vec<(usize, &Candidate)> = picks
            .iter()
            .enumerate()
            .filter(|(_, c)| c.demo == demo)
            .collect();
        let who = mine[0]
            .1
            .player
            .as_deref()
            .and_then(|q| tl.find_player(q))
            .map(|p| p.slot);
        let mut cfg = settings.detect.clone();
        cfg.include_non_peeks = true;
        let found = find_moments(&tl, &cfg, who);
        let mut moments = Vec::new();
        for (place, c) in mine {
            let Some(m) = found.iter().find(|m| {
                m.start_tick == c.moment.start_tick && m.attacker_name == c.moment.attacker_name
            }) else {
                bail!(
                    "{} no longer has the moment \"{}\" at tick {}. Analyse it again (settings may have changed)",
                    demo.display(),
                    c.moment.title,
                    c.moment.start_tick
                );
            };
            let mut m = m.clone();
            m.rank = place + 1;
            moments.push(m);
        }
        plans.push(build_plan(
            &tl,
            &moments,
            &demo.display().to_string(),
            &settings.record,
        ));
    }
    Ok(Montage { plans })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fetch::library::{Entry, Source, Summary};

    fn cand(score: f32, when: u64, kind: HighlightKind) -> Candidate {
        Candidate {
            demo: PathBuf::from(format!("/d/{when}.dem")),
            player: Some("me".into()),
            map: "de_inferno".into(),
            when,
            moment: SavedMoment {
                score,
                title: format!("{score}"),
                attacker_name: "me".into(),
                round: Some(1),
                kinds: vec![kind],
                start_tick: when as u32,
            },
        }
    }

    #[test]
    fn usual_needs_enough_moments() {
        assert_eq!(usual_level(&[90.0; 7]), None);
        let s: Vec<f32> = (1..=9).map(|i| i as f32 * 10.0).collect();
        assert_eq!(usual_level(&s), Some(70.0));
    }

    #[test]
    fn picks_best_and_filters() {
        let c = vec![
            cand(50.0, 100, HighlightKind::Peek),
            cand(90.0, 200, HighlightKind::Clutch),
            cand(70.0, 300, HighlightKind::Peek),
            cand(90.0, 400, HighlightKind::Peek),
        ];
        let p = pick(&c, 2, None, &[]);
        assert_eq!(p.iter().map(|c| c.when).collect::<Vec<_>>(), [400, 200]);
        let p = pick(&c, 5, Some(250), &[HighlightKind::Peek]);
        assert_eq!(p.iter().map(|c| c.when).collect::<Vec<_>>(), [400, 300]);
    }

    #[test]
    fn reads_moments_from_the_library() {
        let dir = tempfile::tempdir().unwrap();
        let json = dir.path().join("a.moments.json");
        std::fs::write(
            &json,
            r#"[{"rank":1,"score":81.5,"title":"3K","attacker_name":"me","round":4,
                "kinds":["multi_kill"],"start_tick":900,"end_tick":1500,"kills":[]}]"#,
        )
        .unwrap();
        let mut lib = Library::default();
        let mut e = Entry::new("a".into(), Source::Folder, 5);
        e.status = Status::Analyzed;
        e.demo = Some(dir.path().join("a.dem"));
        e.summary = Some(Summary {
            player: Some("me".into()),
            moments_file: Some(json),
            ..Default::default()
        });
        lib.add(e);
        let mut broken = Entry::new("b".into(), Source::Folder, 6);
        broken.status = Status::Analyzed;
        broken.demo = Some(dir.path().join("b.dem"));
        broken.summary = Some(Summary {
            moments_file: Some(dir.path().join("gone.json")),
            ..Default::default()
        });
        lib.add(broken);
        let (c, skipped) = collect(&lib);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].moment.kinds, [HighlightKind::MultiKill]);
        assert_eq!(skipped.len(), 1);
    }

    #[test]
    fn tells_a_montage_from_a_plan() {
        let dir = tempfile::tempdir().unwrap();
        let plan = RecordingPlan {
            demo: "a.dem".into(),
            map: "de_dust2".into(),
            tick_rate: 64.0,
            load_console: vec![],
            clips: vec![],
        };
        let one = dir.path().join("plan.json");
        std::fs::write(&one, serde_json::to_string(&plan).unwrap()).unwrap();
        assert!(!load_plans(&one).unwrap().1);
        let many = dir.path().join("montage.json");
        let m = Montage {
            plans: vec![plan.clone(), plan],
        };
        std::fs::write(&many, serde_json::to_string(&m).unwrap()).unwrap();
        let (plans, is_montage) = load_plans(&many).unwrap();
        assert!(is_montage);
        assert_eq!(plans.len(), 2);
    }
}
