//! Walking the match history with the Steam Web API.

use std::time::Duration;

use anyhow::{Result, anyhow};

use crate::download::{NextCode, next_code_url, parse_next_code, relay_next_code_url};
use crate::fetch::net::{Http, read_text};
use crate::fetch::redact;

/// Why a scan stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanStop {
    /// No newer match.
    UpToDate,
    /// Hit the most codes asked for in one go; run again for the rest.
    Limit,
    /// 403: the auth code is wrong or was revoked.
    BadAuth,
    /// The CS Clipper server's own Steam key was turned down.
    RelayKey,
    /// 412: Steam does not accept the known share code for this player.
    BadKnownCode,
    /// 429 / 503: Steam asks us to slow down.
    RetryLater,
    /// Any other HTTP status.
    Other(u16),
}

impl ScanStop {
    /// A sentence for the user, or `None` when nothing went wrong.
    pub fn problem(&self) -> Option<String> {
        match self {
            ScanStop::UpToDate | ScanStop::Limit => None,
            ScanStop::BadAuth => Some(
                "Steam turned down the match history auth code: it does not belong to this \
                 SteamID64. Copy it again from Steam Support (Counter-Strike 2, match history), \
                 signed in to the same Steam account."
                    .into(),
            ),
            ScanStop::RelayKey => Some(
                "The CS Clipper server could not ask Steam right now. Your codes are fine; \
                 try again later."
                    .into(),
            ),
            ScanStop::BadKnownCode => Some(
                "Steam does not accept the last share code for this player. Paste the share \
                 code of one of your recent matches."
                    .into(),
            ),
            ScanStop::RetryLater => Some(
                "Steam or the CS Clipper server asked to wait. Try again in a few minutes.".into(),
            ),
            ScanStop::Other(s) => Some(format!("The Steam Web API answered with HTTP {s}.")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    /// New share codes, oldest first.
    pub codes: Vec<String>,
    pub stop: ScanStop,
}

pub struct ScanRequest<'a> {
    /// Empty: go through `relay`.
    pub api_key: &'a str,
    /// The CS Clipper relay, used when there is no API key.
    pub relay: Option<&'a str>,
    pub steamid: u64,
    pub auth_code: &'a str,
    pub known_code: &'a str,
    /// Most codes to fetch in one run.
    pub max: usize,
    /// Wait between calls; the API's rate limit is shared by every app.
    pub pause: Duration,
}

/// Ask Steam for every match after `known_code`, one call per match.
pub fn scan_new_codes(http: &dyn Http, req: &ScanRequest) -> Result<Scan> {
    let secrets = [req.api_key, req.auth_code];
    let mut known = req.known_code.trim().to_string();
    let mut codes = Vec::new();
    loop {
        if codes.len() >= req.max {
            return Ok(Scan {
                codes,
                stop: ScanStop::Limit,
            });
        }
        if !codes.is_empty() && !req.pause.is_zero() {
            std::thread::sleep(req.pause);
        }
        let url = match req.relay.filter(|_| req.api_key.trim().is_empty()) {
            Some(relay) => relay_next_code_url(relay, req.steamid, req.auth_code, &known),
            None => next_code_url(req.api_key, req.steamid, req.auth_code, &known),
        };
        let (status, body) = http.get(&url).map_err(|e| {
            anyhow!(
                "could not reach the Steam Web API: {}",
                redact(&format!("{e:#}"), &secrets)
            )
        })?;
        let text = read_text(body);
        let stop = match parse_next_code(status, &text) {
            NextCode::Next(code) => {
                if code == known || codes.contains(&code) {
                    // Should not happen; do not loop forever if it does.
                    ScanStop::UpToDate
                } else {
                    known = code.clone();
                    codes.push(code);
                    continue;
                }
            }
            NextCode::UpToDate => ScanStop::UpToDate,
            NextCode::BadAuth => ScanStop::BadAuth,
            NextCode::RelayKey => ScanStop::RelayKey,
            NextCode::BadKnownCode => ScanStop::BadKnownCode,
            NextCode::RetryLater => ScanStop::RetryLater,
            NextCode::Other(s) => ScanStop::Other(s),
        };
        return Ok(Scan { codes, stop });
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use super::*;
    use crate::fetch::net::Body;

    /// Serves canned replies in order and remembers the URLs asked for.
    #[derive(Default)]
    pub struct FakeHttp {
        pub replies: Mutex<VecDeque<(u16, Vec<u8>)>>,
        pub urls: Mutex<Vec<String>>,
    }

    impl FakeHttp {
        pub fn new(replies: Vec<(u16, Vec<u8>)>) -> Self {
            FakeHttp {
                replies: Mutex::new(replies.into()),
                urls: Mutex::default(),
            }
        }
    }

    impl Http for FakeHttp {
        fn get(&self, url: &str) -> Result<(u16, Body)> {
            self.urls.lock().unwrap().push(url.to_string());
            let (s, b) = self
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .ok_or_else(|| anyhow!("no reply left for {url}"))?;
            Ok((s, Box::new(std::io::Cursor::new(b))))
        }
    }

    pub fn next(code: &str) -> (u16, Vec<u8>) {
        (
            200,
            format!(r#"{{"result":{{"nextcode":"{code}"}}}}"#).into_bytes(),
        )
    }

    pub fn latest() -> (u16, Vec<u8>) {
        (202, br#"{"result":{"nextcode":"n/a"}}"#.to_vec())
    }

    fn req(max: usize) -> ScanRequest<'static> {
        ScanRequest {
            api_key: "SECRETKEY123",
            relay: None,
            steamid: 76561198000000001,
            auth_code: "AAAA-BBBBB-CCCC",
            known_code: "CSGO-aaaaa-aaaaa-aaaaa-aaaaa-aaaaa",
            max,
            pause: Duration::ZERO,
        }
    }

    const B: &str = "CSGO-bbbbb-bbbbb-bbbbb-bbbbb-bbbbb";
    const C: &str = "CSGO-ccccc-ccccc-ccccc-ccccc-ccccc";

    #[test]
    fn follows_the_chain_until_up_to_date() {
        let http = FakeHttp::new(vec![next(B), next(C), latest()]);
        let scan = scan_new_codes(&http, &req(10)).unwrap();
        assert_eq!(scan.codes, vec![B.to_string(), C.to_string()]);
        assert_eq!(scan.stop, ScanStop::UpToDate);
        let urls = http.urls.lock().unwrap();
        assert_eq!(urls.len(), 3);
        assert!(urls[1].contains(&format!("knowncode={B}")));
        assert!(urls[2].contains(&format!("knowncode={C}")));
    }

    #[test]
    fn stops_at_the_limit() {
        let http = FakeHttp::new(vec![next(B), next(C), latest()]);
        let scan = scan_new_codes(&http, &req(1)).unwrap();
        assert_eq!(scan.codes, vec![B.to_string()]);
        assert_eq!(scan.stop, ScanStop::Limit);
    }

    #[test]
    fn keeps_codes_found_before_an_error() {
        let http = FakeHttp::new(vec![next(B), (429, vec![])]);
        let scan = scan_new_codes(&http, &req(10)).unwrap();
        assert_eq!(scan.codes, vec![B.to_string()]);
        assert_eq!(scan.stop, ScanStop::RetryLater);
        assert!(scan.stop.problem().is_some());
    }

    #[test]
    fn bad_auth_and_bad_code() {
        let http = FakeHttp::new(vec![(403, vec![])]);
        assert_eq!(
            scan_new_codes(&http, &req(10)).unwrap().stop,
            ScanStop::BadAuth
        );
        let http = FakeHttp::new(vec![(412, vec![])]);
        assert_eq!(
            scan_new_codes(&http, &req(10)).unwrap().stop,
            ScanStop::BadKnownCode
        );
    }

    #[test]
    fn network_errors_hide_the_secrets() {
        struct Broken;
        impl Http for Broken {
            fn get(&self, url: &str) -> Result<(u16, Body)> {
                Err(anyhow!("connection reset while fetching {url}"))
            }
        }
        let err = format!("{:#}", scan_new_codes(&Broken, &req(10)).unwrap_err());
        assert!(!err.contains("SECRETKEY123"), "{err}");
        assert!(!err.contains("AAAA-BBBBB-CCCC"), "{err}");
    }
}
