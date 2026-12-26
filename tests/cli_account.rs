//! Accounts on the command line: the real program in its own folder, with a
//! stand-in for the account server on this PC.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use cs2_clipper::fetch::{Account, AccountStore, Mode, Session};
use serde_json::{Value, json};

const NEEDS_ACCOUNT: &str =
    r#"Steam details are only kept with an account. Run "cs2clip account login" first."#;
const UNDECIDED: &str =
    r#"Open CS Clipper or run "cs2clip account login" to choose how your details are kept."#;

#[derive(Clone)]
struct Server {
    url: String,
    /// The revision and the settings the account has.
    has: Arc<Mutex<(u64, Value)>>,
    asked: Arc<Mutex<Vec<String>>>,
    news: Arc<Mutex<Value>>,
}

impl Server {
    fn start(revision: u64, settings: Value) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = Server {
            url: format!("http://{}", listener.local_addr().unwrap()),
            has: Arc::new(Mutex::new((revision, settings))),
            asked: Arc::default(),
            news: Arc::new(Mutex::new(json!(false))),
        };
        let s = server.clone();
        std::thread::spawn(move || {
            for c in listener.incoming() {
                s.answer(c.unwrap());
            }
        });
        server
    }

    fn answer(&self, mut c: TcpStream) {
        let mut r = BufReader::new(c.try_clone().unwrap());
        let (mut first, mut len) = (String::new(), 0);
        r.read_line(&mut first).unwrap();
        loop {
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            let line = line.trim_end().to_ascii_lowercase();
            if let Some(n) = line.strip_prefix("content-length: ") {
                len = n.parse().unwrap();
            }
            if line.is_empty() {
                break;
            }
        }
        let mut body = vec![0; len];
        r.read_exact(&mut body).unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let request = first.rsplit_once(' ').unwrap().0.to_string();
        self.asked.lock().unwrap().push(request.clone());
        let mut has = self.has.lock().unwrap();
        let mut news = self.news.lock().unwrap();
        if request == "POST /v1/login" {
            *news = body["news"].clone();
        }
        let (status, answer) = match request.as_str() {
            "POST /v1/login" if body["code"] != "123456" => (401, json!({"error": "wrong_code"})),
            "POST /v1/login" => (
                200,
                json!({"token": "TOKEN", "email": body["email"], "news": body["news"],
                    "revision": has.0, "settings": has.1}),
            ),
            "PUT /v1/settings" => {
                *has = (has.0 + 1, body["settings"].clone());
                (200, json!({"revision": has.0}))
            }
            "GET /v1/settings" => (
                200,
                json!({"revision": has.0, "settings": has.1, "news": *news}),
            ),
            _ => (200, json!({"ok": true})),
        };
        let text = answer.to_string();
        let _ = write!(
            c,
            "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
            text.len()
        );
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

struct Ran {
    code: i32,
    out: String,
    err: String,
}

/// Run `cs2clip` on the folder `home`, with `typed` on its input.
fn run(home: &Path, server: &str, typed: &str, args: &[&str]) -> Ran {
    let mut p = Command::new(env!("CARGO_BIN_EXE_cs2clip"))
        .args(["--home", home.to_str().unwrap()])
        .args(args)
        .env("CS2CLIP_ACCOUNT_SERVER", server)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // It may end without reading everything.
    let _ = p.stdin.take().unwrap().write_all(typed.as_bytes());
    let o = p.wait_with_output().unwrap();
    Ran {
        code: o.status.code().unwrap(),
        out: String::from_utf8(o.stdout).unwrap(),
        err: String::from_utf8(o.stderr).unwrap(),
    }
}

/// A server that hangs up on everybody.
fn offline() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || listener.incoming().for_each(drop));
    url
}

/// For runs that must not ask the server anything.
const NOWHERE: &str = "http://127.0.0.1:9";

fn details() -> Account {
    Account {
        steamid: "76561198000000001".into(),
        hud: "full".into(),
        ..Default::default()
    }
}

fn signed_in(home: &Path) {
    let session = Session {
        token: "TOKEN".into(),
        email: "a@example.com".into(),
        revision: 1,
        ..Default::default()
    };
    let store = AccountStore::open(home);
    store.sign_in(session, &details()).unwrap();
}

#[test]
fn without_an_account_only_folders_are_kept() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    for args in [
        &[
            "account",
            "set",
            "--steamid",
            "76561198000000001",
            "--no-prompt",
        ][..],
        &["account", "set", "--demos", "d"],
        &["account", "set"],
        &["account", "signin"],
        &["fetch", "--gc-file", "none"],
        &["watch", "--steam-every", "5", "--once"],
    ] {
        let r = run(home, NOWHERE, "", args);
        assert_eq!(r.code, 1, "{args:?}: {}", r.out);
        assert!(r.err.contains(NEEDS_ACCOUNT), "{args:?}: {}", r.err);
        assert_eq!(std::fs::read_dir(home).unwrap().count(), 0, "{args:?}");
    }
    let r = run(
        home,
        NOWHERE,
        "",
        &[
            "account",
            "set",
            "--demos",
            "d",
            "--watch",
            "w",
            "--no-prompt",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.err);
    let a = Account::load(home).unwrap();
    assert_eq!((a.demos_dir.as_str(), a.watch_dir.as_str()), ("d", "w"));
    let r = run(home, NOWHERE, "", &["account"]);
    assert!(r.out.contains("CS Clipper account none"), "{}", r.out);
}

#[test]
fn old_details_work_and_a_choice_is_asked_for() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    details().save(home).unwrap();
    let r = run(
        home,
        NOWHERE,
        "",
        &[
            "account",
            "set",
            "--steamid",
            "76561198000000002",
            "--no-prompt",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(r.err.contains(UNDECIDED), "{}", r.err);
    assert_eq!(Account::load(home).unwrap().steamid, "76561198000000002");
    // It gets as far as asking for the auth code, which is not there.
    let r = run(home, NOWHERE, "", &["fetch", "--gc-file", "none"]);
    assert!(r.err.contains(UNDECIDED) && !r.err.contains(NEEDS_ACCOUNT));
}

#[test]
fn login_and_logout() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let there = json!({"steamid": "76561198000000001", "hud": "full"});
    let server = Server::start(3, there.clone());
    let typed = "a@example.com\n\n000000\n123456\n";
    let r = run(home, &server.url, typed, &["account", "login"]);
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(r.out.contains("E-mail me about new versions? [y/N]"));
    assert!(r.out.contains("That code is wrong or has expired."));
    assert!(r.out.contains("signed in as a@example.com"));
    let store = AccountStore::open(home);
    assert_eq!(store.load().unwrap().steamid, "76561198000000001");
    let s = store.session().unwrap();
    assert_eq!((s.news, s.pending), (false, false));

    let r = run(home, &server.url, "", &["account"]);
    assert!(
        r.out.contains("CS Clipper account a@example.com"),
        "{}",
        r.out
    );
    let r = run(home, &server.url, "", &["account", "login"]);
    assert!(r.out.contains("already signed in as a@example.com"));

    // What is set goes to the account.
    let r = run(
        home,
        &server.url,
        "",
        &[
            "account",
            "set",
            "--steamid",
            "76561198000000002",
            "--no-prompt",
        ],
    );
    assert_eq!((r.code, r.err.as_str()), (0, ""));
    assert_eq!(server.has.lock().unwrap().1["steamid"], "76561198000000002");

    let r = run(home, &server.url, "", &["account", "logout"]);
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(server.asked().contains(&"POST /v1/logout".to_string()));
    let store = AccountStore::open(home);
    assert_eq!(store.mode(), Mode::SignedOut);
    assert_eq!(store.load().unwrap(), Account::default());
    let r = run(home, &server.url, "", &["account", "logout"]);
    assert!(r.out.contains("not signed in"), "{}", r.out);
}

#[test]
fn login_asks_which_settings_to_keep() {
    for (answer, steamid) in [
        ("pc", Some("76561198000000001")),
        ("what\naccount", Some("76561198000000002")),
        ("", None),
    ] {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        details().save(home).unwrap();
        let server = Server::start(3, json!({"steamid": "76561198000000002"}));
        let typed = format!("a@example.com\ny\n123456\n{answer}\n");
        let r = run(home, &server.url, &typed, &["account", "login"]);
        assert!(
            r.out
                .contains("Keep the settings on this PC or in your account? [pc/account]")
        );
        let store = AccountStore::open(home);
        if let Some(steamid) = steamid {
            assert_eq!(r.code, 0, "{}", r.err);
            assert_eq!(store.load().unwrap().steamid, steamid);
            assert_eq!(server.has.lock().unwrap().1["steamid"], *steamid);
            assert!(store.session().unwrap().news);
        } else {
            assert_eq!(r.code, 1);
            assert_eq!(store.mode(), Mode::Undecided);
            assert_eq!(store.load().unwrap(), details());
            assert_eq!(server.asked().last().unwrap(), "POST /v1/logout");
        }
    }
}

#[test]
fn setting_something_after_deleting_the_file_loses_nothing() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    signed_in(home);
    std::fs::remove_file(Account::path(home)).unwrap();
    let server = Server::start(1, serde_json::to_value(details().synced()).unwrap());
    let set = [
        "account",
        "set",
        "--steamid",
        "76561198000000002",
        "--no-prompt",
    ];
    let r = run(home, &server.url, "", &set);
    assert_eq!(r.code, 0, "{}", r.err);
    let has = server.has.lock().unwrap().1.clone();
    assert_eq!(
        (&has["steamid"], &has["hud"]),
        (&json!("76561198000000002"), &json!("full"))
    );
}

#[test]
fn offline_is_a_warning_and_logout_asks() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    signed_in(home);
    let server = offline();
    let set = [
        "account",
        "set",
        "--steamid",
        "76561198000000002",
        "--no-prompt",
    ];
    let r = run(home, &server, "", &set);
    assert_eq!(r.code, 0);
    assert!(r.err.contains("Could not reach the account server"));
    let store = AccountStore::open(home);
    assert!(store.session().unwrap().pending);

    let r = run(home, &server, "\n", &["account", "logout"]);
    assert_eq!(r.code, 1);
    assert!(
        r.out
            .contains("Your last changes are not in your account yet.")
    );
    assert_eq!(store.load().unwrap().steamid, "76561198000000002");
    let r = run(home, &server, "y\n", &["account", "logout"]);
    assert_eq!(r.code, 0, "{}", r.err);
    assert_eq!(store.mode(), Mode::SignedOut);
}
