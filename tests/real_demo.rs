//! End-to-end test on a real demo. Run `scripts/fetch-test-demo.sh` first;
//! the test is skipped when the demo is missing.

use std::path::Path;

use cs2_clipper::config::Config;
use cs2_clipper::detect::{HighlightKind, PovRole, find_moments};
use cs2_clipper::parse::{parse_file, parse_without_round_end};
use cs2_clipper::plan::{RecordTemplates, build_plan};

const DEMO: &str = "demos/test_demo.dem";

#[test]
fn mirage_test_demo() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(DEMO);
    if !path.exists() {
        assert!(
            std::env::var_os("CS2CLIP_REQUIRE_DEMO").is_none(),
            "{DEMO} is missing and CS2CLIP_REQUIRE_DEMO is set"
        );
        eprintln!("skipping: {DEMO} not found (run scripts/fetch-test-demo.sh)");
        return;
    }
    let tl = parse_file(&path).unwrap();
    assert_eq!(tl.map, "de_mirage");
    assert_eq!(tl.tick_rate, 64.0);
    assert_eq!(tl.players.len(), 10);
    assert_eq!(tl.rounds.len(), 9);
    assert_eq!(tl.kills.len(), 64);
    assert_eq!(tl.shots.len(), 1590);
    // Values cross-checked with demoparser2 (scripts/validate_against_demoparser2.py).
    let s = tl.sample_at(3, 5000, 0).unwrap();
    assert!((s.pos[0] - -728.695).abs() < 0.01 && (s.pos[1] - -1138.457).abs() < 0.01);
    assert!((s.pitch - 1.0897).abs() < 0.01 && (s.yaw - -67.446).abs() < 0.01);

    // Without the events, the game's own state gives the same rounds.
    let same = parse_without_round_end(&std::fs::read(&path).unwrap()).unwrap();
    let ends = |tl: &cs2_clipper::model::Timeline| -> Vec<_> {
        let rounds = tl.rounds.iter();
        rounds.map(|r| (r.number, r.end_tick, r.winner)).collect()
    };
    assert!(tl.rounds.iter().all(|r| r.end_tick.is_some()));
    assert_eq!(ends(&tl), ends(&same));

    // The last kill of the last round is close to the end of the demo.
    let last_kill = tl.kills.iter().map(|k| k.tick).max().unwrap();
    eprintln!("last kill {last_kill}, last tick {}", tl.last_tick);
    assert!(tl.last_tick > last_kill && tl.last_tick < last_kill + 64 * 60);

    let moments = find_moments(&tl, &Config::default(), None);
    assert!(moments.len() >= 10, "found {}", moments.len());
    let best = &moments[0];
    assert!(best.score > 80.0);
    assert!(best.kills.iter().any(|k| k.is_peek));
    assert_eq!(best.povs[0].role, PovRole::Killer);
    assert!(best.povs.iter().any(|p| p.role == PovRole::Victim));
    assert!(moments.windows(2).all(|w| w[0].score >= w[1].score));

    // Round-by-round checks of this demo: Dog wins a 1v1 in round 5, two
    // lost clutches have two kills each, and three quick 2Ks.
    let clutches: Vec<_> = moments.iter().filter_map(|m| m.clutch.as_ref()).collect();
    assert_eq!(clutches.len(), 3, "{clutches:#?}");
    let won: Vec<_> = clutches.iter().filter(|c| c.won).collect();
    assert_eq!(won.len(), 1);
    assert_eq!((won[0].opponents, won[0].kills), (1, 1));
    assert_eq!(tl.player(won[0].player).unwrap().name, "Dog");
    let multi = moments
        .iter()
        .filter(|m| m.has_kind(HighlightKind::MultiKill))
        .count();
    assert_eq!(multi, 3);
    // Victim POVs only for good shots and kills more than 6 s from all of
    // those, and never longer than the killer's.
    for m in &moments {
        let killer = &m.povs[0];
        for v in m.povs.iter().filter(|p| p.role == PovRole::Victim) {
            let k = m.kills.iter().find(|k| k.victim == v.slot).unwrap();
            let mut good = m.kills.iter().filter(|g| g.good_shot);
            let alone = good.all(|g| g.tick.abs_diff(k.tick) > tl.ticks(6.0));
            assert!(k.good_shot || alone);
            assert!(v.start_tick >= killer.start_tick && v.end_tick <= killer.end_tick);
        }
    }

    let plan = build_plan(
        &tl,
        &moments[..3],
        "C:\\demos\\mirage.dem",
        &RecordTemplates::default(),
    );
    assert_eq!(plan.clips.len(), 3);
    assert!(
        plan.clips[0].povs[0]
            .console
            .iter()
            .any(|c| c.starts_with("demo_gototick"))
    );
}

/// From an analysed library to a montage plan, on two copies of the demo.
#[test]
fn best_across_matches() {
    use cs2_clipper::best;
    use cs2_clipper::config::Settings;
    use cs2_clipper::fetch::sync::analyze_demo;
    use cs2_clipper::fetch::{Entry, Library, Source, Status};

    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join(DEMO);
    if !src.exists() {
        eprintln!("skipping: {DEMO} not found (run scripts/fetch-test-demo.sh)");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let settings = Settings::default();
    let mut lib = Library::default();
    for (i, name) in ["one.dem", "two.dem"].iter().enumerate() {
        let demo = dir.path().join(name);
        std::fs::copy(&src, &demo).unwrap();
        let a = analyze_demo(&demo, Some("NIGHTSOUL"), &settings).unwrap();
        let mut e = Entry::new(name.to_string(), Source::Folder, 100 + i as u64);
        e.status = Status::Analyzed;
        e.demo = Some(demo);
        e.summary = Some(a.summary);
        lib.add(e);
    }
    let (all, skipped) = best::collect(&lib);
    assert!(skipped.is_empty());
    assert!(all.iter().all(|c| c.moment.attacker_name == "NIGHTSOUL"));
    let picks = best::pick(&all, 4, None, &[]);
    assert_eq!(picks.len(), 4);
    let m = best::montage(&picks, &settings).unwrap();
    assert_eq!(m.plans.len(), 2);
    let ids: Vec<&str> = m
        .plans
        .iter()
        .flat_map(|p| p.clips.iter().map(|c| c.id.as_str()))
        .collect();
    assert_eq!(ids.len(), 4);
    let mut unique = ids.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), 4, "{ids:?}");
}
