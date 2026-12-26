//! UI tests driven through the accessibility tree (no GPU needed).

use std::path::Path;

pub use eframe::egui::accesskit::Role;
pub use egui_kittest::Harness;
pub use egui_kittest::kittest::{NodeT, Queryable};

use super::*;

pub fn harness(app: ClipperApp) -> Harness<'static, ClipperApp> {
    Harness::builder()
        .with_size(egui::vec2(1360.0, 860.0))
        .with_context_setup(crate::gui::theme::apply)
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
    h.get_by(|n| n.label().is_some_and(|l| l.ends_with("Open demo…")));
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
    h.get_by_label("Multikills").click();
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

pub fn matches_app(home: &Path) -> ClipperApp {
    ClipperApp {
        matches: MatchesView::new(home.to_path_buf()),
        ..Default::default()
    }
}

#[test]
fn matches_screen_asks_for_steam_details() {
    let home = tempfile::tempdir().unwrap();
    let mut h = harness(matches_app(home.path()));
    h.run();
    h.get_by_label("Get my matches from Steam").click();
    h.run();
    assert_eq!(h.state().view, View::Matches);
    h.get_by_label("No matches yet");
    // The CS Clipper server holds the API key, so only the auth code is asked.
    assert!(h.query_by_label("Steam Web API key").is_none());
    h.get_by_label("Match history auth code");
    // Nothing filled in: the check cannot run.
    assert!(
        h.get_by_label("Check for new matches")
            .accesskit_node()
            .is_disabled()
    );

    // Text boxes in form order: SteamID64, auth code, ...
    fn steamid<'a>(h: &'a Harness<'static, ClipperApp>) -> egui_kittest::Node<'a> {
        h.get_all_by(|n| n.role() == Role::TextInput || n.role() == Role::PasswordInput)
            .next()
            .unwrap()
    }
    steamid(&h).focus();
    h.run();
    steamid(&h).type_text("76561198000000001");
    h.run();
    assert_eq!(h.state().matches.account.steamid, "76561198000000001");
    h.get_by_label("Save").scroll_to_me();
    h.run();
    h.get_by_label("Save").click();
    h.run();
    let saved = h.state().matches.store.load().unwrap();
    assert_eq!(saved.steamid, "76561198000000001");
    assert_eq!(h.state().matches.account.steamid, "76561198000000001");
    // Without an account nothing of it is written down.
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
}

#[test]
fn matches_screen_lists_the_library_and_opens_a_demo() {
    use cs2_clipper::fetch::{
        Entry, Library, Outcome, Scoreboard, Source, Status, Step, Summary, when,
    };
    let home = tempfile::tempdir().unwrap();
    let demo = home.path().join("valve-1.dem");
    std::fs::write(&demo, b"not parsed in this test").unwrap();
    let mut lib = Library::default();
    let mut e = Entry::new("CSGO-x".into(), Source::Valve, 1_766_275_200);
    e.map = Some("de_inferno".into());
    e.status = Status::Analyzed;
    e.demo = Some(demo.clone());
    e.summary = Some(Summary {
        moments: 7,
        clutches: 1,
        best_score: Some(88.0),
        best_title: Some("1v2 clutch".into()),
        ..Default::default()
    });
    lib.add(e);
    let mut waiting = Entry::new("CSGO-y".into(), Source::Valve, 1_766_275_100);
    waiting.note = "Valve has no demo link for this match yet".into();
    lib.add(waiting);
    let mut listed = Entry::new("CSGO-z".into(), Source::Valve, 1_766_275_000);
    listed.map = Some("de_ancient".into());
    listed.played_at = Some(1_766_188_800);
    listed.status = Status::Listed;
    listed.result = Some(Scoreboard {
        rounds: Some((13, 10)),
        outcome: Some(Outcome::Win),
        kda: Some((25, 16, 5)),
    });
    lib.add(listed);
    lib.save(home.path()).unwrap();

    let mut app = matches_app(home.path());
    app.view = View::Matches;
    let mut h = harness(app);
    h.run();
    h.get_by_label("Inferno");
    h.get_by_label("Valve has no demo link for this match yet");
    // A match is listed with how it went; its demo comes on request.
    h.get_by_label("Ancient");
    h.get_by_label("13 : 10");
    h.get_by_label("Win");
    h.get_by_label(&format!(
        "{}  ·  25 kills, 16 deaths, 5 assists",
        when(1_766_188_800)
    ));
    assert_eq!(h.get_all_by_label("not downloaded").count(), 2);
    assert_eq!(h.get_all_by_label("Download demo").count(), 2);
    h.get_by_label("Missing a match?");

    // While one demo downloads the list stays, and others can queue.
    h.state_mut().matches.getting = Some((
        "CSGO-y".into(),
        Step::Downloading {
            done: 50,
            total: Some(200),
        },
    ));
    h.run_steps(2);
    h.get_by_label("downloading");
    h.get_by_label("Download demo");
    h.get_by_label("Inferno");
    h.state_mut().matches.getting = None;
    h.run();
    h.get_by_label("Open").click();
    h.run();
    let s = h.state();
    assert_eq!(s.view, View::Highlights);
    assert!(s.loading.is_some() || s.status.is_some());
}

#[test]
fn update_banner_shows_and_hides() {
    let mut app = ClipperApp::default();
    app.updater.set_available(cs2_clipper::update::Release {
        version: cs2_clipper::update::Version(9, 9, 9),
        tag: "v9.9.9".into(),
        page: "https://github.com/o/r/releases/tag/v9.9.9".into(),
        notes: String::new(),
        exe_url: None,
        sha256_url: None,
    });
    let mut h = harness(app);
    h.run();
    h.get_by_label("Version 9.9.9 is out");
    h.get_by_label("What's new");
    h.get_by(|n| {
        n.label().is_some_and(|l| l == "Hide") || n.description().is_some_and(|d| d == "Hide")
    })
    .click();
    h.run();
    assert!(h.state().updater.dismissed);
}

#[test]
fn matches_screen_shows_best_and_recording() {
    use cs2_clipper::fetch::{Entry, Library, Source, Status, Summary};
    let home = tempfile::tempdir().unwrap();
    let json = home.path().join("a.moments.json");
    let moments: Vec<String> = (0..9)
        .map(|i| {
            format!(
                r#"{{"score":{},"title":"peek {i}","attacker_name":"me","round":{i},"kinds":["peek"],"start_tick":{}}}"#,
                50 + i * 5,
                1000 * i
            )
        })
        .collect();
    std::fs::write(&json, format!("[{}]", moments.join(","))).unwrap();
    let mut lib = Library::default();
    let mut e = Entry::new("a".into(), Source::Folder, 1_766_275_200);
    e.map = Some("de_nuke".into());
    e.status = Status::Analyzed;
    e.demo = Some(home.path().join("a.dem"));
    e.summary = Some(Summary {
        player: Some("me".into()),
        moments: 9,
        moments_file: Some(json),
        ..Default::default()
    });
    lib.add(e);
    lib.save(home.path()).unwrap();

    let mut app = matches_app(home.path());
    app.view = View::Matches;
    let mut h = harness(app);
    h.run();
    h.get_by_label("Your best");
    h.get_by_label("peek 8");
    h.get_by_label("Record a montage of 5");
    // Usual level of 50..90 in steps of 5 is 80: only 85 and 90 beat it.
    assert_eq!(h.state().matches.best.usual, Some(80.0));
    assert_eq!(h.get_all_by_label("+").count(), 2);
    h.get_by_label("Recording");
    h.get_by_label("Check recording setup");
    h.get_by_label("CS2 console");
}

#[test]
fn recording_errors_stay_in_the_recording_box() {
    let home = tempfile::tempdir().unwrap();
    let mut app = matches_app(home.path());
    app.view = View::Matches;
    let mut h = harness(app);
    h.run();
    // Opening the screen starts nothing.
    assert!(!h.state().matches.rec_busy());
    assert!(h.state().matches.message.is_none());
    h.get_by_label("Check recording setup");
    let ctx = h.ctx.clone();
    // Not a real recording: that would download ffmpeg and open CS2.
    h.state_mut()
        .matches
        .start_rec(&ctx, true, |_, _| Err("CS2 did not start".into()));
    for _ in 0..400 {
        h.step();
        if !h.state().matches.rec_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    h.run();
    let (text, err) = h.state().matches.rec_message.clone().unwrap();
    assert!(err && text == "CS2 did not start", "{text}");
    // The library stays quiet; the status bar carries the result.
    assert!(h.state().matches.message.is_none());
    assert_eq!(h.state().status.as_ref().map(|s| s.1), Some(true));
    assert_eq!(h.state().view, View::Matches);
}

#[test]
fn clips_page_lists_and_deletes_clips() {
    use cs2_clipper::detect::PovRole;
    use cs2_clipper::finish::{Recorded, RecordedClip, RecordedPov};
    let home = tempfile::tempdir().unwrap();
    let run = home.path().join("clips").join("match_2026-12-21_20-00");
    std::fs::create_dir_all(&run).unwrap();
    Recorded {
        clips: vec![RecordedClip {
            id: "01_r3_ann_900".into(),
            score: 88.0,
            attacker: "ann".into(),
            title: "3K · peek".into(),
            tick_rate: 64.0,
            povs: vec![RecordedPov {
                role: PovRole::Killer,
                name: "ann".into(),
                file: "01_r3_ann_900_ann.mkv".into(),
                goto_tick: 800,
                has_audio: false,
            }],
            beats: vec![],
        }],
        montage: false,
    }
    .save(&run)
    .unwrap();
    for f in [
        "01_r3_ann_900.mp4",
        "01_r3_ann_900_vertical.mp4",
        "01_r3_ann_900_ann.mkv",
    ] {
        std::fs::write(run.join(f), b"x").unwrap();
    }
    let mut h = harness(matches_app(home.path()));
    h.run_steps(6);
    h.get_by_label("My clips").click();
    h.run_steps(6);
    assert_eq!(h.state().view, View::Clips);
    h.get_by_label("2 videos");
    h.get_by_label("ann · 3K · peek");
    h.get_by_label_contains("Vertical");
    h.get_by_label_contains("Delete clip").click();
    h.run_steps(6);
    // Nothing is gone until the second press.
    assert!(run.join("01_r3_ann_900.mp4").exists());
    h.get_by_label("Delete").click();
    h.run_steps(6);
    assert!(!run.join("01_r3_ann_900.mp4").exists());
    assert!(!run.join("01_r3_ann_900_ann.mkv").exists());
    h.get_by_label("No clips yet");
}

#[test]
fn editor_plays_and_saves_a_cut() {
    let on_path = |n: &str| {
        std::env::var_os("PATH").and_then(|p| {
            std::env::split_paths(&p)
                .map(|d| d.join(format!("{n}{}", std::env::consts::EXE_SUFFIX)))
                .find(|p| p.is_file())
        })
    };
    if on_path("ffmpeg").is_none() || on_path("ffprobe").is_none() {
        eprintln!("skipping: no ffmpeg");
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let run = home.path().join("clips").join("match_2026-12-21_20-00");
    std::fs::create_dir_all(&run).unwrap();
    let video = run.join("montage.mp4");
    assert!(
        std::process::Command::new("ffmpeg")
            .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
            .arg("testsrc2=s=640x360:d=3:r=30")
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&video)
            .status()
            .unwrap()
            .success()
    );
    let mut h = harness(matches_app(home.path()));
    h.run();
    h.get_by_label("My clips").click();
    h.run();
    h.get_by_label_contains("Watch and cut").click();
    h.step();
    assert!(h.state().clips.editing.is_some());
    h.step();
    h.get_by_label_contains("Back to my clips");
    // The first frame arrives from ffmpeg in the background.
    let wait = |h: &mut Harness<'static, ClipperApp>, done: &dyn Fn(&ClipperApp) -> bool| {
        for _ in 0..200 {
            if done(h.state()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
            h.step();
        }
        panic!("timed out");
    };
    h.get_by_label_contains("Play").click();
    h.step();
    assert!(h.state().clips.editing.as_ref().unwrap().is_playing());
    wait(&mut h, &|a| a.clips.editing.as_ref().unwrap().pos > 0.5);
    h.get_by_label_contains("Pause").click();
    h.step();
    let ed = h.state_mut().clips.editing.as_mut().unwrap();
    assert!(!ed.is_playing());
    ed.cut_from = 1.0;
    ed.cut_to = 2.0;
    h.step();
    h.get_by_label_contains("Save the cut").click();
    h.step();
    let cut = run.join("montage_trim.mp4");
    wait(&mut h, &|_| cut.is_file());
    wait(&mut h, &|a| {
        a.clips
            .folders
            .iter()
            .any(|f| f.other.iter().any(|v| v.kind == "Cut"))
    });
    // Text: add a layer, type into it and save a copy with it.
    h.get_by_label_contains("Add text").click();
    h.step();
    h.step();
    assert_eq!(h.state().clips.editing.as_ref().unwrap().layers.len(), 1);
    h.get_by_label("Words").focus();
    h.step();
    h.get_by_label("Words").type_text("Şahane ACE");
    h.step();
    assert_eq!(
        h.state().clips.editing.as_ref().unwrap().layers[0].text,
        "Şahane ACE"
    );
    h.get_by_label("Bottom").click();
    h.step();
    h.get_by_label_contains("Save with text").click();
    h.step();
    let edit = run.join("montage_edit.mp4");
    wait(&mut h, &|_| edit.is_file());
    wait(&mut h, &|a| {
        a.clips
            .folders
            .iter()
            .any(|f| f.other.iter().any(|v| v.kind == "Edited"))
    });
    // An animation for the text, and a watermark, on the next copy.
    h.get_all_by_label("Glitch").next().unwrap().click();
    h.step();
    h.get_by_label("CS Clipper logo").scroll_to_me();
    h.run_steps(4);
    h.get_by_label("CS Clipper logo").click();
    h.step();
    let ed = h.state().clips.editing.as_ref().unwrap();
    assert_eq!(ed.layers[0].enter, cs2_clipper::overlay::Motion::Glitch);
    assert!(ed.mark.is_on());
    h.get_by_label_contains("Save with text").click();
    h.step();
    let edit = run.join("montage_edit2.mp4");
    wait(&mut h, &|_| edit.is_file());
    wait(&mut h, &|a| {
        a.clips
            .folders
            .iter()
            .any(|f| f.other.iter().filter(|v| v.kind == "Edited").count() == 2)
    });
    h.get_by_label_contains("Back to my clips").click();
    h.step();
    assert!(h.state().clips.editing.is_none());
}

#[test]
fn overlay_page_keeps_what_is_picked() {
    use cs2_clipper::overlay::{CaptionLook, Motion, Picture};
    let home = tempfile::tempdir().unwrap();
    let mut h = harness(matches_app(home.path()));
    h.run_steps(3);
    h.get_by_label("Overlay").click();
    h.run_steps(3);
    assert_eq!(h.state().view, View::Overlay);
    h.get_by_label("Overlay preview");
    // Looking at the page changes nothing.
    assert!(h.state().matches.store.load().unwrap().overlay.is_none());
    h.get_by_label("Punch").click();
    h.run_steps(3);
    h.get_by_label("Glitch").click();
    h.run_steps(3);
    h.get_by_label("Vertical").click();
    h.run_steps(3);
    h.get_by_label("Text").click();
    h.run_steps(3);
    let o = h.state().matches.store.load().unwrap().overlay.unwrap();
    assert_eq!(o.look, CaptionLook::Punch);
    assert_eq!(o.motion, Motion::Glitch);
    assert_eq!(o.watermark.picture, Picture::Text);
    // Recordings use it.
    let s = h.state().settings.clone();
    let used = h.state().matches.account.recording_settings(&s);
    assert_eq!(used.finish.overlay, o);
    // One Off for the caption, one for the watermark.
    h.get_all_by_label("Off").last().unwrap().click();
    h.run_steps(3);
    h.get_by_label_contains("Put your name");
    let o = &h.state().overlay.overlay;
    assert_eq!(o.watermark.picture, Picture::Off);
    assert_eq!(o.look, CaptionLook::Punch);
    assert!(o.outro);
    h.get_by_label("End with the CS Clipper logo").click();
    h.run_steps(3);
    assert!(
        !h.state()
            .matches
            .store
            .load()
            .unwrap()
            .overlay
            .unwrap()
            .outro
    );
}

#[test]
fn whole_clips_can_be_chosen() {
    let home = tempfile::tempdir().unwrap();
    let mut app = matches_app(home.path());
    app.view = View::Matches;
    let mut h = harness(app);
    h.run_steps(3);
    let used = |h: &Harness<ClipperApp>| {
        let s = h.state().settings.clone();
        h.state().matches.account.recording_settings(&s).finish.cut
    };
    assert!(used(&h));
    h.get_by_label("Cut the quiet time between kills")
        .click_accesskit();
    h.run_steps(3);
    assert!(!used(&h));
    assert_eq!(h.state().matches.store.load().unwrap().cut, Some(false));
}

/// Everything on the page is inside the window, and `right`, the side panel's
/// heading, starts after the picture ends.
fn assert_fits(h: &Harness<'static, ClipperApp>, picture: &str, heading: &str, what: &str) {
    let panel = h.get_by_label(heading).rect().left();
    let picture = h.get_by_label(picture).rect();
    assert!(picture.right() <= panel, "{what}: {picture:?} {panel}");
    let window = h.ctx.content_rect();
    for n in h.get_all_by(|n| n.label().is_some() || n.role() == Role::TextInput) {
        let r = n.rect();
        assert!(
            r.left() >= window.left() && r.right() <= window.right() - 8.0,
            "{what}: {:?} at {r:?}",
            n.accesskit_node().label()
        );
    }
    // The side panel's rows start where its heading does.
    for l in ["Text", "Font", "Colour", "Position", "Opacity", "Then"] {
        for n in h
            .query_all_by_label(l)
            .filter(|n| n.rect().left() > picture.right())
        {
            assert!(n.rect().left() >= panel - 0.5, "{what}: {l} {:?}", n.rect());
        }
    }
}

fn sized(home: &Path, size: egui::Vec2) -> Harness<'static, ClipperApp> {
    Harness::builder()
        .with_size(size)
        .with_context_setup(crate::gui::theme::apply)
        .build_ui_state(|ui, app: &mut ClipperApp| app.show(ui), matches_app(home))
}

/// The size the window opens with, and the smallest it can be made.
const WINDOWS: [egui::Vec2; 2] = [egui::vec2(1360.0, 860.0), egui::vec2(980.0, 600.0)];

#[test]
fn overlay_page_fits_the_window() {
    use cs2_clipper::overlay::Picture;
    let home = tempfile::tempdir().unwrap();
    for size in WINDOWS {
        let mut h = sized(home.path(), size);
        h.run_steps(3);
        h.get_by_label("Overlay").click();
        for p in Picture::ALL {
            h.run_steps(3);
            h.state_mut().overlay.overlay.watermark.picture = p;
            h.run_steps(4);
            assert_fits(
                &h,
                "Overlay preview",
                "Watermark",
                &format!("{p:?} {size:?}"),
            );
        }
    }
}

#[test]
fn editor_fits_the_window() {
    use cs2_clipper::overlay::Picture;
    let Some(video) = test_video() else { return };
    for size in WINDOWS {
        let mut h = sized(video.path(), size);
        h.run_steps(3);
        h.get_by_label("My clips").click();
        h.run_steps(3);
        let file = video
            .path()
            .join("a_rather_long_name_for_a_video_of_a_player_with_a_long_name.mp4");
        let tool = |n: &str| PathBuf::from(n);
        let ed = crate::gui::editor::Editor::open(
            &tool("ffmpeg"),
            &tool("ffprobe"),
            &file,
            &Default::default(),
            &h.ctx,
        )
        .unwrap();
        h.state_mut().clips.editing = Some(ed);
        // The controls are in their place from the first frame on.
        h.step();
        let play = |h: &Harness<'static, ClipperApp>| h.get_by_label_contains("  Play").rect();
        let first = play(&h);
        h.run_steps(3);
        assert_eq!(first, play(&h), "{size:?}");
        h.get_by_label_contains("Add text").click();
        for p in Picture::ALL {
            h.run_steps(3);
            h.state_mut().clips.editing.as_mut().unwrap().mark.picture = p;
            h.run_steps(4);
            let what = format!("{p:?} {size:?}");
            assert_fits(&h, "Video preview", "Watermark", &what);
            // Saving is in view, over the status bar.
            let save = h
                .get_by(|n| {
                    n.role() == Role::Button && n.label().is_some_and(|l| l.contains("  Save "))
                })
                .rect();
            assert!(save.bottom() < size.y - 40.0, "{what}: {save:?}");
            assert!(h.get_by_label("Video preview").rect().height() > 100.0);
        }
    }
}

/// A folder with a short video, or None without ffmpeg.
fn test_video() -> Option<tempfile::TempDir> {
    let dir = tempfile::tempdir().unwrap();
    let made = std::process::Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=640x360:d=1:r=30")
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(
            dir.path()
                .join("a_rather_long_name_for_a_video_of_a_player_with_a_long_name.mp4"),
        )
        .status();
    if !made.is_ok_and(|s| s.success()) {
        eprintln!("skipping: no ffmpeg");
        return None;
    }
    Some(dir)
}
