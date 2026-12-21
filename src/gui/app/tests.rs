//! UI tests driven through the accessibility tree (no GPU needed).

use std::path::Path;

use eframe::egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use super::*;

fn harness(app: ClipperApp) -> Harness<'static, ClipperApp> {
    Harness::builder()
        .with_size(egui::vec2(1360.0, 860.0))
        .with_context_setup(crate::theme::apply)
        .build_ui_state(|ui, app: &mut ClipperApp| app.show(ui), app)
}

/// The public Mirage demo, if scripts/fetch-test-demo.sh has been run.
fn test_demo() -> Option<PathBuf> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("demos/test_demo.dem");
    if p.exists() {
        return Some(p);
    }
    assert!(
        std::env::var_os("CS2CLIP_REQUIRE_DEMO").is_none(),
        "test demo missing"
    );
    eprintln!("skipping: demos/test_demo.dem not found");
    None
}

/// Player rows are buttons labelled "<name> <kills>".
fn click_player(h: &Harness<'static, ClipperApp>, name: &str) {
    let prefix = format!("{name} ");
    h.get_by(move |n| {
        n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with(&prefix))
    })
    .click();
}

#[test]
fn empty_window_asks_for_a_demo() {
    let mut h = harness(ClipperApp::default());
    h.run();
    h.get_by_label("Open a CS2 demo");
    h.get_by_label("Choose a demo file");
    h.get_by_label("Open demo…");
}

#[test]
fn demo_lists_moments_and_shows_details() {
    let Some(path) = test_demo() else { return };
    let mut app = ClipperApp::default();
    app.open_blocking(&path).unwrap();
    assert!(app.moments.len() >= 10);
    let best = app.moments[0].attacker_name.clone();
    let mut h = harness(app);
    h.run();

    h.get_by_label("Moment 1");
    h.get_by_label("RECORDING PLAN");
    h.get_by_label(&format!("#1  {best}"));

    // Pick the second moment: the detail panel follows.
    h.get_by_label("#2").click();
    h.run();
    assert_eq!(h.state().selected, Some(1));
    let second = h.state().moments[1].attacker_name.clone();
    h.get_by_label(&format!("#2  {second}"));

    // Copy puts the commands on the clipboard and says so. The plan sits
    // below the kills, so scroll to it first.
    h.get_all_by_label("Copy").next().unwrap().scroll_to_me();
    h.run();
    h.get_all_by_label("Copy").next().unwrap().click();
    h.run();
    let (msg, err) = h.state().status.clone().unwrap();
    assert!(!err && msg.starts_with("Copied"), "{msg}");
}

#[test]
fn player_filter_and_marking() {
    let Some(path) = test_demo() else { return };
    let mut app = ClipperApp::default();
    app.open_blocking(&path).unwrap();
    let (top_player, _) = app.demo.as_ref().unwrap().players[0].clone();
    let mut h = harness(app);
    h.run();

    click_player(&h, &top_player.name);
    h.run();
    let s = h.state();
    assert_eq!(s.player, Some(top_player.slot));
    assert!(!s.moments.is_empty());
    assert!(s.moments.iter().all(|m| m.attacker == top_player.slot));

    h.get_by_label("Tick top 5").click();
    h.run();
    let n = h.state().moments.len().min(5);
    assert_eq!(h.state().marked.len(), n);
    h.get_by_label(&format!("Save plan ({n})"));

    click_player(&h, "Everyone");
    h.run();
    assert_eq!(h.state().player, None);
    assert!(h.state().marked.is_empty());
}

#[test]
fn kind_filter_shows_only_clutches() {
    let Some(path) = test_demo() else { return };
    let mut app = ClipperApp::default();
    app.open_blocking(&path).unwrap();
    let clutches = app
        .all_moments
        .iter()
        .filter(|m| m.has_kind(HighlightKind::Clutch))
        .count();
    assert!(clutches > 0);
    let mut h = harness(app);
    h.run();

    h.get_by_label("Peeks").click();
    h.run();
    h.get_by_label("Multi-kills").click();
    h.run();
    let s = h.state();
    assert_eq!(s.moments.len(), clutches);
    assert!(s.moments.iter().all(|m| m.has_kind(HighlightKind::Clutch)));
    // Ranks stay those of the full list.
    assert!(s.moments.iter().any(|m| m.rank > clutches));

    h.get_by_label("Peeks").click();
    h.run();
    assert!(h.state().moments.len() > clutches);
}
