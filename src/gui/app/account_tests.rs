//! Signing in, and what the app says about where details are kept. The
//! account server is a stand-in: no test goes online.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Result, bail};
use cs2_clipper::fetch::net::{Body, Http};
use cs2_clipper::fetch::{Account, AccountStore, Mode, Session};
use serde_json::{Value, json};

use super::tests::*;
use super::*;
use crate::gui::account::AccountView;

#[derive(Default)]
struct Server {
    /// "POST /v1/login" and the body.
    calls: Mutex<Vec<(String, Value)>>,
    /// The revision and the settings the account has.
    has: Mutex<(u64, Value)>,
    offline: AtomicBool,
    wrong_code: AtomicBool,
    session_over: AtomicBool,
}

impl Server {
    fn with(revision: u64, settings: Value) -> Arc<Server> {
        Arc::new(Server {
            has: Mutex::new((revision, settings)),
            ..Default::default()
        })
    }

    fn asked(&self) -> Vec<String> {
        let calls = self.calls.lock().unwrap();
        calls.iter().map(|c| c.0.clone()).collect()
    }

    fn body(&self, request: &str) -> Value {
        let calls = self.calls.lock().unwrap();
        calls.iter().rfind(|c| c.0 == request).unwrap().1.clone()
    }
}

impl Http for Server {
    fn get(&self, _: &str) -> Result<(u16, Body)> {
        bail!("not for this server")
    }

    fn send_json(
        &self,
        method: &str,
        url: &str,
        _token: Option<&str>,
        body: Option<&str>,
    ) -> Result<(u16, Body)> {
        let path = &url[url.find("/v1/").unwrap()..];
        let body: Value = body.map_or(Value::Null, |b| serde_json::from_str(b).unwrap());
        let request = format!("{method} {path}");
        self.calls
            .lock()
            .unwrap()
            .push((request.clone(), body.clone()));
        if self.offline.load(Ordering::Relaxed) {
            bail!("offline");
        }
        let mut has = self.has.lock().unwrap();
        let (status, answer) = match request.as_str() {
            "POST /v1/login" if self.wrong_code.load(Ordering::Relaxed) => {
                (401, json!({"error": "wrong_code"}))
            }
            "POST /v1/login" => (
                200,
                json!({"token": "TOKEN", "email": body["email"], "news": body["news"],
                    "revision": has.0, "settings": has.1}),
            ),
            "POST /v1/code" => (200, json!({"ok": true})),
            _ if self.session_over.load(Ordering::Relaxed) => (401, json!({"error": "signed_out"})),
            "GET /v1/settings" => (
                200,
                json!({"revision": has.0, "settings": has.1, "news": false}),
            ),
            "PUT /v1/settings" => {
                *has = (has.0 + 1, body["settings"].clone());
                (200, json!({"revision": has.0}))
            }
            "PUT /v1/news" => (200, body),
            _ => (200, json!({"ok": true})),
        };
        let text = answer.to_string();
        Ok((status, Box::new(std::io::Cursor::new(text))))
    }
}

fn details() -> Account {
    Account {
        steamid: "76561198000000001".into(),
        auth_code: "AAAA-BBBBB-CCCC".into(),
        hud: "kill_feed".into(),
        ..Default::default()
    }
}

fn app_with(home: &Path, server: &Arc<Server>) -> ClipperApp {
    let mut app = matches_app(home);
    app.view = View::Matches;
    app.account_view = AccountView::with_http(server.clone());
    app
}

/// The app without an account, with details typed in and saved.
fn signed_out(home: &Path, server: &Arc<Server>) -> H {
    let mut app = app_with(home, server);
    app.matches.store.save(&details()).unwrap();
    app.matches.refresh_account(false);
    let mut h = harness(app);
    h.run_steps(3);
    h
}

fn sign_in_on_disk(home: &Path, revision: u64) {
    let session = Session {
        token: "TOKEN".into(),
        email: "a@example.com".into(),
        revision,
        ..Default::default()
    };
    let store = AccountStore::open(home);
    store.sign_in(session, &details()).unwrap();
}

/// The app with an account whose settings are `details()` here and there.
fn signed_in(home: &Path) -> (H, Arc<Server>) {
    sign_in_on_disk(home, 2);
    let there = serde_json::to_value(details().synced()).unwrap();
    let server = Server::with(2, there);
    let mut h = harness(app_with(home, &server));
    until(&mut h, "the first sync", |_| !server.asked().is_empty());
    h.run_steps(3);
    (h, server)
}

type H = Harness<'static, ClipperApp>;

fn sees(h: &H, label: &str) -> bool {
    h.query_by_label(label).is_some()
}

/// Draw until `ok`: answers come from another thread.
fn until(h: &mut H, what: &str, ok: impl Fn(&H) -> bool) {
    for _ in 0..500 {
        h.step();
        if ok(h) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("never saw {what}");
}

fn wait_for(h: &mut H, label: &str) {
    until(h, label, |h| sees(h, label));
}

fn click(h: &mut H, label: &str) {
    h.get_all_by_label(label).last().unwrap().click_accesskit();
    h.run_steps(3);
}

fn type_in(h: &mut H, label: &str, text: &str) {
    let field = |h: &H| {
        h.get_by(|n| n.role() == Role::TextInput && n.label().is_some_and(|l| l == label))
            .focus()
    };
    field(h);
    h.run_steps(2);
    h.event(egui::Event::Text(text.into()));
    h.run_steps(2);
}

/// Through the sign in window up to its last button.
fn sign_in(h: &mut H) {
    type_in(h, "E-mail", "a@example.com");
    click(h, "Send code");
    wait_for(h, "Sent to a@example.com.");
    type_in(h, "Code", "123456");
    click(h, "Sign in");
}

const KEPT: &str = "Saved to your account, a@example.com.";
const NOT_SAVED: &str =
    "Not saved. Your Steam details and settings are cleared when you close CS Clipper.";

#[test]
fn without_an_account_the_app_says_details_are_not_saved() {
    let home = tempfile::tempdir().unwrap();
    let server = Server::with(0, Value::Null);
    let h = signed_out(home.path(), &server);
    h.get_by_label(NOT_SAVED);
    h.get_by_label("Keep them with your e-mail");
    assert!(server.asked().is_empty());
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
}

#[test]
fn a_player_with_an_account_finds_the_sign_in_on_a_new_pc() {
    let home = tempfile::tempdir().unwrap();
    let server = Server::with(3, serde_json::to_value(details().synced()).unwrap());
    let mut h = harness(app_with(home.path(), &server));
    let top = h.get_by_label("Sign in with your e-mail").rect().top();
    assert!(top < h.get_by_label("Keep them with your e-mail").rect().top());
    click(&mut h, "Sign in with your e-mail");
    sign_in(&mut h);
    wait_for(&mut h, KEPT);
    assert_eq!(h.state().matches.account.steamid, details().steamid);
    assert!(!sees(&h, "Sign in with your e-mail"));
}

#[test]
fn signing_in_keeps_the_details() {
    let home = tempfile::tempdir().unwrap();
    let server = Server::with(0, Value::Null);
    let mut h = signed_out(home.path(), &server);
    // Typed but not saved yet: those are meant too.
    h.state_mut().matches.account.last_share_code = "CSGO-typed".into();
    click(&mut h, "Keep them with your e-mail");
    h.get_by_label("Privacy");
    sign_in(&mut h);
    wait_for(&mut h, KEPT);
    assert_eq!(
        server.body("POST /v1/login"),
        json!({"email": "a@example.com", "code": "123456", "news": false})
    );
    assert_eq!(
        server.has.lock().unwrap().1["last_share_code"],
        "CSGO-typed"
    );
    let s = h.state();
    assert_eq!(s.matches.store.mode(), Mode::SignedIn);
    assert_eq!(s.matches.account.steamid, details().steamid);
    let saved = Account::load(home.path()).unwrap();
    assert_eq!(saved.last_share_code, "CSGO-typed");
    assert!(!sees(&h, NOT_SAVED));
}

#[test]
fn a_wrong_code_can_be_typed_again() {
    let home = tempfile::tempdir().unwrap();
    let server = Server::with(0, Value::Null);
    server.wrong_code.store(true, Ordering::Relaxed);
    let mut h = signed_out(home.path(), &server);
    click(&mut h, "Keep them with your e-mail");
    sign_in(&mut h);
    wait_for(&mut h, "That code is wrong or has expired.");
    h.get_by_label("Sent to a@example.com.");
    assert_eq!(h.state().matches.store.mode(), Mode::SignedOut);
    server.wrong_code.store(false, Ordering::Relaxed);
    click(&mut h, "Sign in");
    wait_for(&mut h, KEPT);
}

#[test]
fn a_closed_sign_in_signs_nobody_in() {
    let home = tempfile::tempdir().unwrap();
    let server = Server::with(0, Value::Null);
    let mut h = signed_out(home.path(), &server);
    click(&mut h, "Keep them with your e-mail");
    type_in(&mut h, "E-mail", "a@example.com");
    click(&mut h, "Send code");
    wait_for(&mut h, "Sent to a@example.com.");
    type_in(&mut h, "Code", "123456");
    {
        // The answer waits until the window is closed.
        let _slow = server.has.lock().unwrap();
        click(&mut h, "Sign in");
        click(&mut h, "Cancel");
        assert!(!sees(&h, "Sent to a@example.com."));
    }
    until(&mut h, "the unused session ending", |_| {
        server.asked().contains(&"POST /v1/logout".to_string())
    });
    assert_eq!(h.state().matches.store.mode(), Mode::SignedOut);
    assert_eq!(h.state().matches.account, details());
}

#[test]
fn different_settings_ask_which_to_keep() {
    for (button, steamid, hud) in [
        ("The ones on this PC", details().steamid, details().hud),
        (
            "The ones in my account",
            "76561198000000002".into(),
            "full".into(),
        ),
    ] {
        let home = tempfile::tempdir().unwrap();
        let there = json!({"steamid": "76561198000000002", "hud": "full"});
        let server = Server::with(7, there);
        let mut h = signed_out(home.path(), &server);
        click(&mut h, "Keep them with your e-mail");
        sign_in(&mut h);
        wait_for(&mut h, "Which settings do you want to keep?");
        assert_eq!(h.state().matches.store.mode(), Mode::SignedOut);
        click(&mut h, button);
        wait_for(&mut h, KEPT);
        let a = h.state().matches.account.clone();
        assert_eq!((&a.steamid, &a.hud), (&steamid, &hud), "{button}");
        assert_eq!(server.has.lock().unwrap().1["steamid"], *steamid);
    }
}

#[test]
fn received_settings_do_not_wipe_unsaved_typing() {
    let home = tempfile::tempdir().unwrap();
    sign_in_on_disk(home.path(), 2);
    let mut there = details().synced();
    there.hud = "full".into();
    there.steamid = "76561198000000002".into();
    let server = Server::with(3, serde_json::to_value(there).unwrap());
    let mut app = app_with(home.path(), &server);
    app.matches.account.auth_code = "TYPED-TYPED-TYPE".into();
    let mut h = harness(app);
    until(&mut h, "the other PC's settings", |h| {
        h.state().matches.account.hud == "full"
    });
    let a = &h.state().matches.account;
    assert_eq!(a.steamid, "76561198000000002");
    assert_eq!(a.auth_code, "TYPED-TYPED-TYPE");
    let saved = h.state().matches.store.load().unwrap();
    assert_eq!(saved.auth_code, details().auth_code);
    click(&mut h, "Save");
    let saved = h.state().matches.store.load().unwrap();
    assert_eq!(
        (saved.hud.as_str(), saved.auth_code.as_str()),
        ("full", "TYPED-TYPED-TYPE")
    );
}

#[test]
fn changes_made_offline_are_said_to_wait() {
    let home = tempfile::tempdir().unwrap();
    let (mut h, server) = signed_in(home.path());
    h.get_by_label(KEPT);
    server.offline.store(true, Ordering::Relaxed);
    h.state_mut().matches.account.hud = "full".into();
    h.run_steps(2);
    click(&mut h, "Save");
    wait_for(
        &mut h,
        "Saved on this PC. Your account gets it when you are back online.",
    );
    // Not tried again on every frame.
    let tries = server.asked().len();
    h.run_steps(20);
    assert_eq!(server.asked().len(), tries);

    click(&mut h, "Sign out");
    wait_for(&mut h, "Your last changes are not in your account yet.");
    click(&mut h, "Stay signed in");
    assert_eq!(h.state().matches.store.mode(), Mode::SignedIn);
    assert_eq!(h.state().matches.account.hud, "full");
    click(&mut h, "Sign out");
    wait_for(&mut h, "Your last changes are not in your account yet.");
    click(&mut h, "Sign out anyway");
    wait_for(&mut h, NOT_SAVED);
    assert_eq!(h.state().matches.account, Account::default());
}

#[test]
fn signing_out_empties_the_form() {
    let home = tempfile::tempdir().unwrap();
    let (mut h, server) = signed_in(home.path());
    {
        // Not only when the server has answered: that can take a minute.
        let _slow = server.has.lock().unwrap();
        click(&mut h, "Sign out");
        wait_for(&mut h, NOT_SAVED);
        assert_eq!(h.state().matches.account, Account::default());
    }
    until(&mut h, "the session ending", |_| {
        server.asked().contains(&"POST /v1/logout".to_string())
    });
}

#[test]
fn an_ended_session_offers_to_sign_in_again() {
    let home = tempfile::tempdir().unwrap();
    sign_in_on_disk(home.path(), 2);
    let server = Server::with(2, Value::Null);
    server.session_over.store(true, Ordering::Relaxed);
    let mut h = harness(app_with(home.path(), &server));
    wait_for(
        &mut h,
        "You are signed out of your account. Your details are still on this PC.",
    );
    assert_eq!(h.state().matches.account, details());
    server.session_over.store(false, Ordering::Relaxed);
    click(&mut h, "Sign in again");
    // The address is known already.
    click(&mut h, "Send code");
    wait_for(&mut h, "Sent to a@example.com.");
    type_in(&mut h, "Code", "123456");
    click(&mut h, "Sign in");
    wait_for(&mut h, KEPT);
}

#[test]
fn news_can_be_turned_on_later() {
    let home = tempfile::tempdir().unwrap();
    let (mut h, server) = signed_in(home.path());
    click(&mut h, "E-mail me about new versions");
    until(&mut h, "the answer", |h| {
        h.state().matches.store.session().unwrap().news
    });
    assert_eq!(server.body("PUT /v1/news"), json!({"news": true}));
}

#[test]
fn deleting_asks_first() {
    let home = tempfile::tempdir().unwrap();
    let (mut h, server) = signed_in(home.path());
    let question = |h: &H| h.query_by_label_contains("Delete your account?").is_some();
    click(&mut h, "Delete account");
    assert!(question(&h));
    click(&mut h, "Cancel");
    assert!(!question(&h));
    assert_eq!(h.state().matches.store.mode(), Mode::SignedIn);
    let delete = "DELETE /v1/account".to_string();
    assert!(!server.asked().contains(&delete));

    click(&mut h, "Delete account");
    click(&mut h, "Delete account");
    wait_for(&mut h, NOT_SAVED);
    assert!(server.asked().contains(&delete));
    // The details go when the app closes, not before.
    assert_eq!(h.state().matches.account, details());
    assert!(!home.path().join("session.toml").exists());
}

/// Press the X of the window. What the app answered.
fn press_close(h: &mut H) -> Vec<egui::ViewportCommand> {
    let window = |h: &mut H, on: bool| {
        let w = h.input_mut().viewports.entry(egui::ViewportId::ROOT);
        let events = &mut w.or_default().events;
        events.clear();
        if on {
            events.push(egui::ViewportEvent::Close);
        }
    };
    window(h, true);
    h.step();
    let answer = commands(h);
    window(h, false);
    h.run_steps(2);
    answer
}

fn commands(h: &H) -> Vec<egui::ViewportCommand> {
    let windows = &h.output().viewport_output;
    windows
        .get(&egui::ViewportId::ROOT)
        .map(|w| w.commands.clone())
        .unwrap_or_default()
}

const ASKS: &str = "CS Clipper now keeps your details only with an account";
const WARNS: &str = "Close and clear your details?";

#[test]
fn an_old_file_asks_once() {
    let home = tempfile::tempdir().unwrap();
    details().save(home.path()).unwrap();
    let server = Server::with(0, Value::Null);
    let mut h = harness(app_with(home.path(), &server));
    h.run_steps(3);
    h.get_by_label(ASKS);
    click(&mut h, "Continue without");
    assert!(!sees(&h, ASKS));
    h.get_by_label(NOT_SAVED);
    assert_eq!(h.state().matches.account, details());
    let left = Account::load(home.path()).unwrap();
    assert_eq!(left, details().local_only());
    assert!(server.asked().is_empty());

    let mut h = harness(app_with(home.path(), &server));
    h.run_steps(3);
    assert!(!sees(&h, ASKS));
    assert_eq!(h.state().matches.account, details().local_only());
}

#[test]
fn no_choice_changes_nothing() {
    let home = tempfile::tempdir().unwrap();
    details().save(home.path()).unwrap();
    let file = Account::path(home.path());
    let before = std::fs::read_to_string(&file).unwrap();
    let server = Server::with(0, Value::Null);
    for _ in 0..2 {
        let mut h = harness(app_with(home.path(), &server));
        h.run_steps(3);
        h.get_by_label(ASKS);
        // Whoever cannot or will not choose now goes on as before.
        click(&mut h, "Ask me later");
        assert!(!sees(&h, ASKS));
        h.state_mut().view = View::Highlights;
        h.run_steps(2);
        h.get_by_label("My matches").click();
        h.run_steps(3);
        assert_eq!(h.state().view, View::Matches);
        assert_eq!(h.state().matches.account, details());
        assert!(press_close(&mut h).is_empty());
        drop(h);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    }
}

#[test]
fn a_file_that_cannot_be_read_asks_nothing() {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(Account::path(home.path()), "steamid = [broken").unwrap();
    let mut h = harness(app_with(home.path(), &Server::with(0, Value::Null)));
    h.run_steps(3);
    assert!(!sees(&h, ASKS));
    h.get_by_label_contains("line 1 cannot be read");
}

#[test]
fn closing_the_sign_in_brings_the_question_back() {
    let home = tempfile::tempdir().unwrap();
    details().save(home.path()).unwrap();
    let server = Server::with(0, Value::Null);
    let mut h = harness(app_with(home.path(), &server));
    h.run_steps(3);
    click(&mut h, "Keep them with your e-mail");
    assert!(!sees(&h, ASKS));
    h.get_by_label("Send code");
    click(&mut h, "Cancel");
    h.get_by_label(ASKS);
    click(&mut h, "Keep them with your e-mail");
    sign_in(&mut h);
    wait_for(&mut h, KEPT);
    assert!(!sees(&h, ASKS));
    assert_eq!(Account::load(home.path()).unwrap(), details());
}

#[test]
fn the_first_close_warns_and_the_next_does_not() {
    use egui::ViewportCommand::{CancelClose, Close};
    let home = tempfile::tempdir().unwrap();
    let server = Server::with(0, Value::Null);
    let mut h = signed_out(home.path(), &server);
    assert!(press_close(&mut h).contains(&CancelClose));
    h.get_by_label(WARNS);
    // Changing one's mind is fine, and it asks again.
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(!sees(&h, WARNS));
    assert!(press_close(&mut h).contains(&CancelClose));
    h.get_by_label("Close").click_accesskit();
    let mut closes = false;
    for _ in 0..4 {
        h.step();
        closes |= commands(&h).contains(&Close);
    }
    assert!(closes);
    assert!(press_close(&mut h).is_empty());
    let left = Account::load(home.path()).unwrap();
    assert!(left.close_told);
    assert!(!left.has_details());

    let mut h = signed_out(home.path(), &server);
    h.state_mut().matches.remember(|a| a.close_told = true);
    assert!(press_close(&mut h).is_empty());
}

#[test]
fn the_close_warning_leads_to_the_sign_in() {
    let home = tempfile::tempdir().unwrap();
    let server = Server::with(0, Value::Null);
    let mut h = harness(app_with(home.path(), &server));
    h.run_steps(3);
    // Typed, and not even saved: closing clears it too.
    h.state_mut().matches.account = details();
    press_close(&mut h);
    h.get_by_label(WARNS);
    click(&mut h, "Keep them with your e-mail");
    assert!(!sees(&h, WARNS));
    sign_in(&mut h);
    wait_for(&mut h, KEPT);
    assert_eq!(
        Account::load(home.path()).unwrap().steamid,
        details().steamid
    );
}

#[test]
fn nothing_to_lose_closes_right_away() {
    let server = Server::with(0, Value::Null);
    let home = tempfile::tempdir().unwrap();
    let mut empty = harness(app_with(home.path(), &server));
    empty.run_steps(3);
    assert!(press_close(&mut empty).is_empty());

    let home = tempfile::tempdir().unwrap();
    let (mut kept, _) = signed_in(home.path());
    assert!(press_close(&mut kept).is_empty());

    let home = tempfile::tempdir().unwrap();
    let mut restarting = signed_out(home.path(), &server);
    restarting.state_mut().closing_for_restart = true;
    assert!(press_close(&mut restarting).is_empty());
    assert!(!sees(&restarting, WARNS));
}

#[test]
fn an_ended_session_can_be_signed_out() {
    let home = tempfile::tempdir().unwrap();
    sign_in_on_disk(home.path(), 2);
    let server = Server::with(2, Value::Null);
    server.session_over.store(true, Ordering::Relaxed);
    let mut h = harness(app_with(home.path(), &server));
    wait_for(&mut h, "Sign in again");
    click(&mut h, "Sign out");
    wait_for(&mut h, NOT_SAVED);
    assert_eq!(h.state().matches.account, Account::default());
    assert_eq!(Account::load(home.path()).unwrap(), Account::default());
}

#[test]
fn saving_leaves_alone_what_came_in_elsewhere() {
    // The command line took over newer settings while the app was open.
    let home = tempfile::tempdir().unwrap();
    let (mut h, _) = signed_in(home.path());
    let mut there = details().synced();
    there.hud = "full".into();
    let other = AccountStore::open(home.path());
    assert!(other.received("TOKEN", 3, &there).unwrap());
    h.state_mut().matches.account.auth_code = "TYPED-TYPED-TYPE".into();
    h.run_steps(2);
    click(&mut h, "Save");
    let a = other.load().unwrap();
    assert_eq!(
        (a.hud.as_str(), a.auth_code.as_str()),
        ("full", "TYPED-TYPED-TYPE")
    );
    assert_eq!(h.state().matches.account, a);
}

#[test]
fn signing_in_elsewhere_keeps_what_is_in_the_app() {
    let home = tempfile::tempdir().unwrap();
    let server = Server::with(0, Value::Null);
    let mut h = signed_out(home.path(), &server);
    h.state_mut()
        .matches
        .remember(|a| a.steam_api_key = "KEY".into());
    let session = Session {
        token: "TOKEN".into(),
        email: "a@example.com".into(),
        ..Default::default()
    };
    // The account knows the player, but this PC's key is only in the app.
    let there = Account {
        steamid: "76561198000000002".into(),
        ..Default::default()
    };
    AccountStore::open(home.path())
        .sign_in(session, &there)
        .unwrap();
    until(&mut h, "the settings being sent", |_| {
        server.asked().contains(&"PUT /v1/settings".to_string())
    });
    let a = Account::load(home.path()).unwrap();
    assert_eq!(a.steamid, "76561198000000002");
    assert_eq!(
        (a.auth_code, a.steam_api_key),
        (details().auth_code, "KEY".into())
    );
}

#[test]
fn a_deleted_file_comes_back_while_the_app_is_open() {
    let home = tempfile::tempdir().unwrap();
    let (mut h, server) = signed_in(home.path());
    std::fs::remove_file(Account::path(home.path())).unwrap();
    until(&mut h, "the file", |_| Account::path(home.path()).exists());
    h.run_steps(3);
    assert_eq!(h.state().matches.account, details());
    assert!(!server.asked().contains(&"PUT /v1/settings".to_string()));
}

#[test]
fn a_running_delete_cannot_be_cancelled() {
    let home = tempfile::tempdir().unwrap();
    let (mut h, server) = signed_in(home.path());
    click(&mut h, "Delete account");
    {
        let _slow = server.has.lock().unwrap();
        click(&mut h, "Delete account");
        assert!(h.get_by_label("Cancel").accesskit_node().is_disabled());
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        assert!(h.query_by_label_contains("Delete your account?").is_some());
    }
    wait_for(&mut h, NOT_SAVED);
}
