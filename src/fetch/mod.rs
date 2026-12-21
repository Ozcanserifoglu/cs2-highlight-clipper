//! Getting new demos without opening a browser.
//!
//! Valve matchmaking and Premier:
//!
//! 1. The Steam Web API (`GetNextMatchSharingCode`) lists the share codes of
//!    matches played after the last code we know.
//! 2. Each code decodes to `match_id / outcome_id / token`.
//! 3. The app asks the Game Coordinator for the match through the Steam
//!    client on this PC (see [`steamgc`]). The answer holds the `.dem.bz2` link.
//! 4. We download the demo, unpack it and analyse it.
//!
//! FACEIT has no open download API, so for FACEIT (or any other site) we
//! watch a folder, usually Downloads, and pick up demos that land there.
//!
//! The Steam key and the match history auth code live in `account.toml` in
//! the app folder (see [`app_dir`]). They never go into the repo, the logs
//! or error messages.

pub mod account;
pub mod gc;
pub mod library;
pub mod net;
pub mod steam;
pub mod steam_login;
pub mod steamgc;
pub mod sync;
pub mod unpack;
pub mod watch;

pub use account::{Account, app_dir};
pub use library::{Entry, Library, Source, Status, Summary};
pub use sync::{Ctx, Report};

/// Seconds since 1970, as stored in the library.
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Replace every secret in `text` with `***`. Used on error messages that
/// might carry a request URL.
pub fn redact(text: &str, secrets: &[&str]) -> String {
    let mut out = text.to_string();
    for s in secrets {
        if s.len() >= 4 {
            out = out.replace(s, "***");
        }
    }
    out
}

/// `YYYY-MM-DD` for a unix time (UTC).
pub fn date(secs: u64) -> String {
    // Days to civil date, from Howard Hinnant's algorithm.
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_secrets() {
        let t = "GET https://x/?key=ABCDEF123&steamidkey=AAAA-BBBBB-CCCC failed";
        let r = redact(t, &["ABCDEF123", "AAAA-BBBBB-CCCC", ""]);
        assert_eq!(r, "GET https://x/?key=***&steamidkey=*** failed");
    }

    #[test]
    fn formats_dates() {
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(1_766_275_200), "2025-12-21");
        assert_eq!(date(951_782_400), "2000-02-29");
    }
}
