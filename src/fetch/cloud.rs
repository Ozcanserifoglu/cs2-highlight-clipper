//! The account server (see `account/README.md`): signing in with a code sent
//! by e-mail, and a copy of the player's settings.
//!
//! Nothing here is called for a player without an account, except to sign in.
//! Addresses, codes and tokens never go into errors, logs or `Debug`.

use std::fmt;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::account::Synced;
use super::net::{Http, read_text};

pub const DEFAULT_ACCOUNT_SERVER: &str = "https://account.csclipper.com";

/// Where accounts are. `CS2CLIP_ACCOUNT_SERVER` can point to another server.
pub fn account_server() -> String {
    server_from(std::env::var("CS2CLIP_ACCOUNT_SERVER").ok().as_deref())
}

fn server_from(set: Option<&str>) -> String {
    let set = set.unwrap_or_default().trim().trim_end_matches('/');
    let local = set.strip_prefix("http://127.0.0.1").is_some_and(|port| {
        port.is_empty()
            || port
                .strip_prefix(':')
                .is_some_and(|p| p.parse::<u16>().is_ok())
    });
    if set.starts_with("https://") || local {
        set.to_string()
    } else {
        DEFAULT_ACCOUNT_SERVER.to_string()
    }
}

/// What the account has.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Remote {
    /// Goes up with every save.
    pub revision: u64,
    /// None when nothing was saved yet.
    #[serde(deserialize_with = "settings")]
    pub settings: Option<Synced>,
    pub news: bool,
}

fn settings<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Synced>, D::Error> {
    Option::<Value>::deserialize(d)?
        .map(Synced::from_json)
        .transpose()
        .map_err(serde::de::Error::custom)
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct Login {
    pub token: String,
    pub email: String,
    #[serde(flatten)]
    pub remote: Remote,
}

impl fmt::Debug for Login {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Login")
            .field("remote", &self.remote)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloudError {
    BadEmail,
    TooSoon,
    TooMany,
    NetworkFull,
    MailFull,
    WrongCode,
    SignedOut,
    Offline,
    Server(u16),
    /// A file on this PC could not be read or written.
    Here(String),
}

impl fmt::Display for CloudError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            CloudError::BadEmail => "That does not look like an e-mail address.",
            CloudError::TooSoon => "Wait a minute before asking for another code.",
            CloudError::TooMany => "Too many tries. Try again in an hour.",
            CloudError::NetworkFull => {
                "Too many codes were sent to your network today. Try again tomorrow; the app works without an account."
            }
            CloudError::MailFull => {
                "No more codes can be sent today. Try again tomorrow; the app works without an account."
            }
            CloudError::WrongCode => "That code is wrong or has expired.",
            CloudError::SignedOut => "You are signed out. Sign in again.",
            CloudError::Offline => {
                "Could not reach the account server. Check your connection."
            }
            CloudError::Here(problem) => problem,
            CloudError::Server(status) => {
                return write!(
                    f,
                    "The account server had a problem (HTTP {status}). Try again later."
                );
            }
        })
    }
}

impl std::error::Error for CloudError {}

type Result<T> = std::result::Result<T, CloudError>;

pub struct Cloud<'a> {
    pub http: &'a dyn Http,
    pub base: String,
}

impl Cloud<'_> {
    /// Send a sign in code to `email`.
    pub fn send_code(&self, email: &str) -> Result<()> {
        self.done(
            "POST",
            "/v1/code",
            None,
            Some(json!({"email": email.trim()})),
        )
    }

    /// Sign in with the code from the mail. `news` agrees to mail about new
    /// versions; false does not take back an earlier yes.
    pub fn login(&self, email: &str, code: &str, news: bool) -> Result<Login> {
        let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        let body = json!({"email": email.trim(), "code": code, "news": news});
        self.ask("POST", "/v1/login", None, Some(body))
    }

    pub fn settings(&self, token: &str) -> Result<Remote> {
        self.ask("GET", "/v1/settings", Some(token), None)
    }

    /// Save the settings, and give back their revision.
    pub fn put_settings(&self, token: &str, settings: &Synced) -> Result<u64> {
        #[derive(Deserialize)]
        struct Saved {
            revision: u64,
        }
        let body = json!({"settings": settings});
        self.ask("PUT", "/v1/settings", Some(token), Some(body))
            .map(|s: Saved| s.revision)
    }

    pub fn set_news(&self, token: &str, news: bool) -> Result<bool> {
        #[derive(Deserialize)]
        struct News {
            news: bool,
        }
        self.ask("PUT", "/v1/news", Some(token), Some(json!({"news": news})))
            .map(|n: News| n.news)
    }

    pub fn logout(&self, token: &str) -> Result<()> {
        self.done("POST", "/v1/logout", Some(token), None)
    }

    pub fn delete_account(&self, token: &str) -> Result<()> {
        self.done("DELETE", "/v1/account", Some(token), None)
    }

    /// For answers that only say it worked.
    fn done(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> Result<()> {
        #[derive(Deserialize)]
        struct Done {
            ok: bool,
        }
        match self.ask(method, path, token, body)? {
            Done { ok: true } => Ok(()),
            Done { ok: false } => Err(CloudError::Server(200)),
        }
    }

    fn ask<T: DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> Result<T> {
        let body = body.map(|b| b.to_string());
        let (status, answer) = self
            .http
            .send_json(
                method,
                &format!("{}{path}", self.base),
                token,
                body.as_deref(),
            )
            // The error can hold the address or more, so it is not kept.
            .map_err(|_| CloudError::Offline)?;
        let text = read_text(answer);
        if status == 200 {
            return serde_json::from_str(&text).map_err(|_| CloudError::Server(status));
        }
        Err(error_of(status, &text))
    }
}

/// A network in between can answer too (a hotel's login page), so a session
/// only counts as over when the server says so itself.
fn error_of(status: u16, text: &str) -> CloudError {
    #[derive(Deserialize)]
    struct Problem {
        error: String,
    }
    let code = serde_json::from_str(text).map_or(String::new(), |p: Problem| p.error);
    match (status, code.as_str()) {
        (400, "bad_email") => CloudError::BadEmail,
        (429, "too_soon") => CloudError::TooSoon,
        (429, "too_many") => CloudError::TooMany,
        (429, "network_full") => CloudError::NetworkFull,
        (503, "mail_full") => CloudError::MailFull,
        (401, "wrong_code") => CloudError::WrongCode,
        (401, "signed_out") => CloudError::SignedOut,
        _ => CloudError::Server(status),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Mutex;

    use anyhow::{Result, bail};

    use super::*;
    use crate::fetch::account::tests::full;
    use crate::fetch::net::Body;

    pub(crate) const TOKEN: &str = "TOKEN-TOKEN-TOKEN";

    #[derive(Debug, Clone, PartialEq)]
    pub(crate) struct Call {
        pub method: String,
        pub path: String,
        pub token: Option<String>,
        pub body: Option<serde_json::Value>,
    }

    type Answer = Box<dyn FnMut(&Call) -> Option<(u16, String)> + Send>;

    /// An account server in memory. `None` is a network error.
    pub(crate) struct FakeServer {
        pub calls: Mutex<Vec<Call>>,
        answer: Mutex<Answer>,
    }

    impl FakeServer {
        pub(crate) fn new(f: impl FnMut(&Call) -> Option<(u16, String)> + Send + 'static) -> Self {
            FakeServer {
                calls: Mutex::default(),
                answer: Mutex::new(Box::new(f)),
            }
        }

        pub(crate) fn always(status: u16, body: &str) -> Self {
            let body = body.to_string();
            FakeServer::new(move |_| Some((status, body.clone())))
        }

        pub(crate) fn offline() -> Self {
            FakeServer::new(|_| None)
        }

        pub(crate) fn cloud(&self) -> Cloud<'_> {
            Cloud {
                http: self,
                base: "https://account.test".into(),
            }
        }

        /// What was asked for, as "PUT /v1/settings".
        pub(crate) fn asked(&self) -> Vec<String> {
            let calls = self.calls.lock().unwrap();
            calls
                .iter()
                .map(|c| format!("{} {}", c.method, c.path))
                .collect()
        }
    }

    impl Http for FakeServer {
        fn get(&self, _: &str) -> Result<(u16, Body)> {
            bail!("the account server is only asked with send_json")
        }

        fn send_json(
            &self,
            method: &str,
            url: &str,
            token: Option<&str>,
            body: Option<&str>,
        ) -> Result<(u16, Body)> {
            let call = Call {
                method: method.into(),
                path: url.strip_prefix("https://account.test").unwrap().into(),
                token: token.map(Into::into),
                body: body.map(|b| serde_json::from_str(b).unwrap()),
            };
            self.calls.lock().unwrap().push(call.clone());
            match (self.answer.lock().unwrap())(&call) {
                Some((status, text)) => Ok((status, Box::new(std::io::Cursor::new(text)))),
                None => bail!("no network for a@example.com 123456 {TOKEN}"),
            }
        }
    }

    fn call(method: &str, path: &str, token: bool, body: Option<serde_json::Value>) -> Call {
        Call {
            method: method.into(),
            path: path.into(),
            token: token.then(|| TOKEN.into()),
            body,
        }
    }

    #[test]
    fn requests_are_what_the_server_expects() {
        use serde_json::json;
        let settings = serde_json::to_value(full().synced()).unwrap();
        let answer = settings.clone();
        let server = FakeServer::new(move |c| {
            let body = match (c.method.as_str(), c.path.as_str()) {
                ("POST", "/v1/login") => json!({"token": TOKEN, "email": "a@example.com",
                    "news": true, "revision": 4, "settings": answer}),
                ("GET", "/v1/settings") => json!({"revision": 0, "settings": null, "news": false}),
                ("PUT", "/v1/settings") => json!({"revision": 5}),
                ("PUT", "/v1/news") => json!({"news": true}),
                _ => json!({"ok": true}),
            };
            Some((200, body.to_string()))
        });
        let c = server.cloud();
        c.send_code(" a@example.com ").unwrap();
        let login = c.login(" a@example.com ", " 123 456 ", true).unwrap();
        assert_eq!(login.token, TOKEN);
        assert_eq!(login.email, "a@example.com");
        assert_eq!((login.remote.revision, login.remote.news), (4, true));
        assert_eq!(login.remote.settings, Some(full().synced()));
        let remote = c.settings(TOKEN).unwrap();
        assert_eq!((remote.revision, remote.news), (0, false));
        assert_eq!(remote.settings, None);
        assert_eq!(c.put_settings(TOKEN, &full().synced()).unwrap(), 5);
        assert!(c.set_news(TOKEN, true).unwrap());
        c.logout(TOKEN).unwrap();
        c.delete_account(TOKEN).unwrap();

        assert_eq!(
            *server.calls.lock().unwrap(),
            [
                call(
                    "POST",
                    "/v1/code",
                    false,
                    Some(json!({"email": "a@example.com"}))
                ),
                call(
                    "POST",
                    "/v1/login",
                    false,
                    Some(json!({"email": "a@example.com", "code": "123456", "news": true}))
                ),
                call("GET", "/v1/settings", true, None),
                call(
                    "PUT",
                    "/v1/settings",
                    true,
                    Some(json!({"settings": settings}))
                ),
                call("PUT", "/v1/news", true, Some(json!({"news": true}))),
                call("POST", "/v1/logout", true, None),
                call("DELETE", "/v1/account", true, None),
            ]
        );
    }

    #[test]
    fn answers_become_the_right_errors() {
        use CloudError::*;
        for (status, code, want) in [
            (400, "bad_email", BadEmail),
            (429, "too_soon", TooSoon),
            (429, "too_many", TooMany),
            (429, "network_full", NetworkFull),
            (503, "mail_full", MailFull),
            (401, "wrong_code", WrongCode),
            (401, "signed_out", SignedOut),
            (502, "mail_failed", Server(502)),
            (500, "settings_unreadable", Server(500)),
            (413, "too_large", Server(413)),
            // Only the server itself can end a session.
            (200, "signed_out", Server(200)),
        ] {
            let server = FakeServer::always(status, &format!(r#"{{"error":"{code}"}}"#));
            assert_eq!(server.cloud().settings(TOKEN).unwrap_err(), want, "{code}");
        }
        // A login page of a hotel network, for example.
        for status in [200, 401, 429] {
            let server = FakeServer::always(status, "<html>");
            let c = server.cloud();
            assert_eq!(c.settings(TOKEN).unwrap_err(), Server(status));
            assert_eq!(c.send_code("a@example.com").unwrap_err(), Server(status));
            assert_eq!(c.delete_account(TOKEN).unwrap_err(), Server(status));
        }
        let c = FakeServer::always(200, r#"{"ok":false}"#);
        assert_eq!(c.cloud().delete_account(TOKEN).unwrap_err(), Server(200));
    }

    #[test]
    fn nothing_private_is_printed() {
        let server = FakeServer::offline();
        let e = server
            .cloud()
            .login("a@example.com", "123456", false)
            .unwrap_err();
        assert_eq!(e, CloudError::Offline);
        let login = Login {
            token: TOKEN.into(),
            email: "a@example.com".into(),
            remote: Remote {
                revision: 1,
                settings: Some(full().synced()),
                news: false,
            },
        };
        let text = format!("{e} {e:?} {login:?}");
        for private in [TOKEN, "a@example.com", "123456", "ABCD-EFGHI", "7656119"] {
            assert!(!text.contains(private), "{private}: {text}");
        }
    }

    #[test]
    fn only_a_safe_address_replaces_the_server() {
        assert_eq!(server_from(None), DEFAULT_ACCOUNT_SERVER);
        assert_eq!(server_from(Some("  ")), DEFAULT_ACCOUNT_SERVER);
        for ok in ["https://account.example/", "http://127.0.0.1:8787"] {
            assert_eq!(server_from(Some(ok)), ok.trim_end_matches('/'));
        }
        for bad in [
            "http://example.com",
            "http://127.0.0.1.example.com",
            "http://127.0.0.1:80@example.com",
        ] {
            assert_eq!(server_from(Some(bad)), DEFAULT_ACCOUNT_SERVER, "{bad}");
        }
    }
}
