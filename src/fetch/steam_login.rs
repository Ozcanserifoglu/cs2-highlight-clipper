//! "Sign in through Steam": learn the player's SteamID64 without asking them
//! to look it up.
//!
//! This is Steam's OpenID 2.0 sign in, the same one websites use. The app
//! opens Steam's sign in page in the browser, catches the answer on a
//! one-shot local server, and asks Steam to confirm it
//! (`check_authentication`). The app never sees the password; Steam only
//! tells it which account signed in.
//!
//! Steam shows players the address they sign in to. So that it reads
//! csclipper.com and not 127.0.0.1, Steam sends the browser to a small page
//! there (`site/public/steam/index.html`), which passes it on to this PC.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};

use super::net::{Http, read_text};

pub const OPENID_URL: &str = "https://steamcommunity.com/openid/login";
/// The site Steam names on its page.
const SITE: &str = "https://csclipper.com";
const NS: &str = "http://specs.openid.net/auth/2.0";
const SELECT: &str = "http://specs.openid.net/auth/2.0/identifier_select";
const ID_PREFIX: &str = "https://steamcommunity.com/openid/id/";

/// Where Steam sends the browser after the sign in.
fn return_address(port: u16) -> String {
    format!("{SITE}/steam/?port={port}")
}

/// The Steam page to open, sending the browser back to `return_to`.
pub fn login_url(return_to: &str) -> String {
    let q: String = form_urlencoded::Serializer::new(String::new())
        .append_pair("openid.ns", NS)
        .append_pair("openid.mode", "checkid_setup")
        .append_pair("openid.return_to", return_to)
        .append_pair("openid.realm", SITE)
        .append_pair("openid.identity", SELECT)
        .append_pair("openid.claimed_id", SELECT)
        .finish();
    format!("{OPENID_URL}?{q}")
}

/// Check the parameters Steam sent back and return the SteamID64 they
/// claim. Steam still has to confirm them (see [`verify`]).
pub fn claimed_steamid(params: &[(String, String)], return_to: &str) -> Result<u64> {
    let get = |k: &str| params.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    match get("openid.mode") {
        Some("id_res") => {}
        Some("cancel") => bail!("the Steam sign in was cancelled"),
        other => bail!(
            "Steam sent back an unexpected answer ({})",
            other.unwrap_or("none")
        ),
    }
    if get("openid.op_endpoint") != Some(OPENID_URL) {
        bail!("the sign in answer did not come from Steam");
    }
    if get("openid.return_to") != Some(return_to) {
        bail!("the sign in answer was meant for another address");
    }
    let signed: Vec<&str> = get("openid.signed")
        .unwrap_or_default()
        .split(',')
        .collect();
    for field in [
        "op_endpoint",
        "claimed_id",
        "identity",
        "return_to",
        "response_nonce",
    ] {
        if !signed.contains(&field) {
            bail!("Steam did not sign the {field} of its answer");
        }
    }
    let claimed = get("openid.claimed_id").unwrap_or_default();
    if get("openid.identity") != Some(claimed) {
        bail!("the sign in answer names two different accounts");
    }
    claimed
        .strip_prefix(ID_PREFIX)
        .filter(|id| id.len() == 17 && id.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|id| id.parse().ok())
        .ok_or_else(|| anyhow!("the sign in answer has no SteamID"))
}

/// Ask Steam whether it really sent these parameters.
pub fn verify(http: &dyn Http, params: &[(String, String)]) -> Result<()> {
    let mut form: Vec<(String, String)> = params
        .iter()
        .filter(|(k, _)| k.starts_with("openid.") && k != "openid.mode")
        .cloned()
        .collect();
    form.push(("openid.mode".into(), "check_authentication".into()));
    let (status, body) = http.post_form(OPENID_URL, &form)?;
    let text = read_text(body);
    if status != 200 || !text.lines().any(|l| l.trim() == "is_valid:true") {
        bail!("Steam did not confirm the sign in");
    }
    Ok(())
}

/// Read one HTTP request line from the browser and answer it with a page.
/// Returns the query parameters of a `/callback` request, or None for any
/// other path (a favicon request, say).
fn take_request(stream: &mut TcpStream) -> Result<Option<Vec<(String, String)>>> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut line = String::new();
    BufReader::new(&mut *stream).read_line(&mut line)?;
    let target = line.split_whitespace().nth(1).unwrap_or("/");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let params = (path == "/callback").then(|| {
        form_urlencoded::parse(query.as_bytes())
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect::<Vec<_>>()
    });
    let page = if params.is_some() {
        "<!doctype html><meta charset=utf-8><title>CS Clipper</title>\
         <body style=\"font:16px system-ui;background:#0f1115;color:#eceef1;padding:40px\">\
         <h2>Signed in</h2><p>You can close this tab and go back to CS Clipper.</p>"
    } else {
        "<!doctype html><title>CS Clipper</title>"
    };
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    Ok(params)
}

/// Open `url` in the default browser.
pub fn open_browser(url: &str) -> Result<()> {
    let mut cmd = if cfg!(windows) {
        let mut c = crate::tools::command("rundll32");
        c.args(["url.dll,FileProtocolHandler", url]);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        c.arg(url);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(url);
        c
    };
    cmd.spawn().context("opening the browser")?;
    Ok(())
}

/// The whole sign in: listen on a free local port, have `open` show the
/// Steam page, wait for the browser to come back, verify, return the ID.
pub fn sign_in(
    http: &dyn Http,
    open: &mut dyn FnMut(&str) -> Result<()>,
    timeout: Duration,
) -> Result<u64> {
    let listener = TcpListener::bind("127.0.0.1:0").context("opening a local port")?;
    listener.set_nonblocking(true)?;
    let return_to = return_address(listener.local_addr()?.port());
    open(&login_url(&return_to))?;
    let start = Instant::now();
    loop {
        match listener.accept() {
            Ok((mut stream, _)) => {
                stream.set_nonblocking(false)?;
                if let Some(params) = take_request(&mut stream)? {
                    let id = claimed_steamid(&params, &return_to)?;
                    verify(http, &params)?;
                    return Ok(id);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if start.elapsed() > timeout {
                    bail!("no answer from the Steam sign in page; try again");
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(e.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fetch::net::Body;
    use std::io::{Cursor, Read};
    use std::sync::Mutex;

    struct Steam {
        valid: bool,
        posted: Mutex<Vec<(String, String)>>,
    }

    impl Http for Steam {
        fn get(&self, _: &str) -> Result<(u16, Body)> {
            bail!("no GET expected")
        }
        fn post_form(&self, url: &str, form: &[(String, String)]) -> Result<(u16, Body)> {
            assert_eq!(url, OPENID_URL);
            *self.posted.lock().unwrap() = form.to_vec();
            let body = format!("ns:{NS}\nis_valid:{}\n", self.valid);
            Ok((200, Box::new(Cursor::new(body.into_bytes()))))
        }
    }

    fn answer(return_to: &str, id: &str) -> Vec<(String, String)> {
        let claimed = format!("{ID_PREFIX}{id}");
        [
            ("openid.ns", NS),
            ("openid.mode", "id_res"),
            ("openid.op_endpoint", OPENID_URL),
            ("openid.claimed_id", &claimed),
            ("openid.identity", &claimed),
            ("openid.return_to", return_to),
            ("openid.response_nonce", "2026-12-21T21:00:00Zabc"),
            ("openid.assoc_handle", "1234567890"),
            (
                "openid.signed",
                "signed,op_endpoint,claimed_id,identity,return_to,response_nonce,assoc_handle",
            ),
            ("openid.sig", "c2lnbmF0dXJl"),
        ]
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .to_vec()
    }

    #[test]
    fn login_url_asks_steam_to_pick_the_account() {
        let u = login_url(&return_address(5000));
        assert!(u.starts_with(OPENID_URL));
        assert!(u.contains("openid.mode=checkid_setup"));
        // Steam shows the realm: "Sign into csclipper.com".
        assert!(u.contains("openid.realm=https%3A%2F%2Fcsclipper.com&"));
        assert!(
            u.contains("openid.return_to=https%3A%2F%2Fcsclipper.com%2Fsteam%2F%3Fport%3D5000&")
        );
        assert!(u.contains("identifier_select"));
    }

    #[test]
    fn reads_and_checks_the_answer() {
        let rt = "http://127.0.0.1:5000/callback";
        assert_eq!(
            claimed_steamid(&answer(rt, "76561198000000001"), rt).unwrap(),
            76561198000000001
        );
        // Another return address, a fake endpoint, a bad ID, a cancel.
        assert!(
            claimed_steamid(
                &answer(rt, "76561198000000001"),
                "http://127.0.0.1:6000/callback"
            )
            .is_err()
        );
        let mut fake = answer(rt, "76561198000000001");
        fake[2].1 = "https://evil.example/openid/login".into();
        assert!(claimed_steamid(&fake, rt).is_err());
        assert!(claimed_steamid(&answer(rt, "123"), rt).is_err());
        let mut unsigned = answer(rt, "76561198000000001");
        unsigned[8].1 = "signed,op_endpoint,claimed_id,identity".into();
        assert!(claimed_steamid(&unsigned, rt).is_err());
        let cancel = vec![("openid.mode".to_string(), "cancel".to_string())];
        assert!(
            claimed_steamid(&cancel, rt)
                .unwrap_err()
                .to_string()
                .contains("cancelled")
        );
    }

    #[test]
    fn verify_posts_back_with_check_authentication() {
        let steam = Steam {
            valid: true,
            posted: Mutex::new(Vec::new()),
        };
        let a = answer("http://127.0.0.1:1/callback", "76561198000000001");
        verify(&steam, &a).unwrap();
        let posted = steam.posted.lock().unwrap().clone();
        assert!(posted.contains(&("openid.mode".into(), "check_authentication".into())));
        assert_eq!(posted.iter().filter(|(k, _)| k == "openid.mode").count(), 1);
        let bad = Steam {
            valid: false,
            posted: Mutex::new(Vec::new()),
        };
        assert!(verify(&bad, &a).is_err());
    }

    /// The browser part, played by a thread that follows the redirect.
    #[test]
    fn sign_in_end_to_end() {
        let steam = Steam {
            valid: true,
            posted: Mutex::new(Vec::new()),
        };
        let mut open = |url: &str| -> Result<()> {
            let return_to = form_urlencoded::parse(url.split_once('?').unwrap().1.as_bytes())
                .find(|(k, _)| k == "openid.return_to")
                .unwrap()
                .1
                .into_owned();
            let query: String = form_urlencoded::Serializer::new(String::new())
                .extend_pairs(answer(&return_to, "76561198000000042"))
                .finish();
            // The page there sends the whole query on to this port.
            let port = return_to
                .strip_prefix("https://csclipper.com/steam/?port=")
                .unwrap()
                .to_string();
            std::thread::spawn(move || {
                // A stray request first, as browsers ask for an icon.
                let mut s = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
                s.write_all(b"GET /favicon.ico HTTP/1.1\r\n\r\n").unwrap();
                let mut s = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
                write!(
                    s,
                    "GET /callback?port={port}&{query} HTTP/1.1\r\nHost: x\r\n\r\n"
                )
                .unwrap();
                let mut page = String::new();
                s.read_to_string(&mut page).unwrap();
                assert!(page.contains("Signed in"));
            });
            Ok(())
        };
        let id = sign_in(&steam, &mut open, Duration::from_secs(10)).unwrap();
        assert_eq!(id, 76561198000000042);
    }
}
