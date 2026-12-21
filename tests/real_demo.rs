//! End-to-end test on a real demo. Run `scripts/fetch-test-demo.sh` first;
//! the test is skipped when the demo is missing.

use std::path::Path;

use cs2_clipper::config::Config;
use cs2_clipper::detect::{PovRole, find_moments};
use cs2_clipper::parse::parse_file;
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

    let moments = find_moments(&tl, &Config::default(), None);
    assert!(moments.len() >= 10, "found {}", moments.len());
    let best = &moments[0];
    assert!(best.score > 80.0);
    assert!(best.kills.iter().any(|k| k.is_peek));
    assert_eq!(best.povs[0].role, PovRole::Killer);
    assert!(best.povs.iter().any(|p| p.role == PovRole::Victim));
    assert!(moments.windows(2).all(|w| w[0].score >= w[1].score));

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
