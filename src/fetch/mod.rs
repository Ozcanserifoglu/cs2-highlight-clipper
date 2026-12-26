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
pub mod cloud;
pub mod cloud_sync;
pub mod gc;
pub mod library;
pub mod net;
pub mod steam;
pub mod steam_login;
pub mod steamgc;
pub mod store;
pub mod sync;
pub mod unpack;
pub mod watch;

pub use account::Synced;
pub use account::{Account, app_dir};
pub use cloud::{Cloud, CloudError, Login, Remote};
pub use library::{Entry, Library, Outcome, Scoreboard, Source, Status, Summary};
pub use store::{AccountStore, Mode, Session};
pub use sync::{Ctx, Event, Report, Step};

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
    let (y, m, d) = civil(secs);
    format!("{y:04}-{m:02}-{d:02}")
}

/// `Mon 21 Dec, 22:14` for a unix time, on this PC's clock.
pub fn when(secs: u64) -> String {
    clock_text(local(secs))
}

fn clock_text(secs: u64) -> String {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (_, m, d) = civil(secs);
    format!(
        "{} {d} {}, {:02}:{:02}",
        DAYS[(secs / 86_400 % 7) as usize],
        MONTHS[m as usize - 1],
        secs / 3600 % 24,
        secs / 60 % 60
    )
}

/// `secs` moved by this PC's time zone, as it was on that day. Only Windows
/// for now; elsewhere the time stays in UTC.
fn local(secs: u64) -> u64 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
        use windows_sys::Win32::System::Time::{
            FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
        };
        // FILETIME counts 100 ns steps since 1601.
        const TO_1601: u64 = 11_644_473_600;
        let t = (secs + TO_1601) * 10_000_000;
        let ft = FILETIME {
            dwLowDateTime: t as u32,
            dwHighDateTime: (t >> 32) as u32,
        };
        // SAFETY: plain structs of numbers, for which all zeros is a value.
        let (mut utc, mut here): (SYSTEMTIME, SYSTEMTIME) = unsafe { std::mem::zeroed() };
        let mut out = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        // SAFETY: every pointer is to a live local; null means this PC's zone.
        let ok = unsafe {
            FileTimeToSystemTime(&ft, &mut utc) != 0
                && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut here) != 0
                && SystemTimeToFileTime(&here, &mut out) != 0
        };
        if ok {
            let t = (u64::from(out.dwHighDateTime) << 32) | u64::from(out.dwLowDateTime);
            return (t / 10_000_000).saturating_sub(TO_1601);
        }
    }
    secs
}

fn civil(secs: u64) -> (i64, i64, i64) {
    // Days to civil date, from Howard Hinnant's algorithm.
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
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
        assert_eq!(
            clock_text(1_766_275_200 + 22 * 3600 + 14 * 60),
            "Sun 21 Dec, 22:14"
        );
        // Whatever the zone, it is less than a day away.
        assert!(local(1_766_275_200).abs_diff(1_766_275_200) <= 14 * 3600);
    }
}
