//! Share codes and Steam Web API replies. The download flow that uses them
//! is in [`crate::fetch`].

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use serde::Serialize;

const DICTIONARY: &str = "ABCDEFGHJKLMNOPQRSTUVWXYZabcdefhijkmnopqrstuvwxyz23456789";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct MatchInfo {
    pub match_id: u64,
    /// Called `reservationId` / `outcomeId` in different tools.
    pub outcome_id: u64,
    /// Called `tvPort` / `token` in different tools.
    pub token: u16,
}

/// Decode a `CSGO-xxxxx-xxxxx-xxxxx-xxxxx-xxxxx` match share code.
pub fn decode_share_code(code: &str) -> Result<MatchInfo> {
    let chars: String = code
        .trim()
        .strip_prefix("CSGO-")
        .unwrap_or(code.trim())
        .chars()
        .filter(|c| *c != '-')
        .collect();
    if chars.chars().count() != 25 {
        bail!(
            "share code should have 25 characters after CSGO-, got {}",
            chars.chars().count()
        );
    }
    // Base-57 number, least significant character first, into 18 bytes.
    let mut big = [0u8; 18];
    for c in chars.chars().rev() {
        let Some(digit) = DICTIONARY.find(c) else {
            bail!("invalid share code character {c:?}")
        };
        // big = big * 57 + digit (big-endian byte array)
        let mut carry = digit as u32;
        for b in big.iter_mut().rev() {
            let v = *b as u32 * 57 + carry;
            *b = (v & 0xff) as u8;
            carry = v >> 8;
        }
        if carry != 0 {
            bail!("share code overflows 18 bytes");
        }
    }
    let le_u64 = |s: &[u8]| u64::from_le_bytes(s.try_into().expect("8 bytes"));
    Ok(MatchInfo {
        match_id: le_u64(&big[0..8]),
        outcome_id: le_u64(&big[8..16]),
        token: u16::from_le_bytes([big[16], big[17]]),
    })
}

/// Build the share code for a match (the reverse of [`decode_share_code`]).
pub fn encode_share_code(m: &MatchInfo) -> String {
    let mut big = [0u8; 18];
    big[0..8].copy_from_slice(&m.match_id.to_le_bytes());
    big[8..16].copy_from_slice(&m.outcome_id.to_le_bytes());
    big[16..18].copy_from_slice(&m.token.to_le_bytes());
    let dict: Vec<char> = DICTIONARY.chars().collect();
    let mut chars = String::with_capacity(25);
    for _ in 0..25 {
        // big, rem = big / 57, big % 57 (big-endian byte array)
        let mut rem = 0u32;
        for b in big.iter_mut() {
            let v = (rem << 8) | *b as u32;
            *b = (v / 57) as u8;
            rem = v % 57;
        }
        chars.push(dict[rem as usize]);
    }
    let parts: Vec<&str> = (0..5).map(|i| &chars[i * 5..i * 5 + 5]).collect();
    format!("CSGO-{}", parts.join("-"))
}

/// Arguments for one match lookup: `<output file> <match id> <outcome id> <token>`.
pub fn match_args(out_file: &Path, m: &MatchInfo) -> Vec<String> {
    vec![
        out_file.display().to_string(),
        m.match_id.to_string(),
        m.outcome_id.to_string(),
        m.token.to_string(),
    ]
}

/// URL for Steam Web API `GetNextMatchSharingCode`. The API key and auth
/// code are secrets: keep them in a local config file, never in the repo.
pub fn next_code_url(api_key: &str, steamid: u64, auth_code: &str, known_code: &str) -> String {
    format!(
        "https://api.steampowered.com/ICSGOPlayers_730/GetNextMatchSharingCode/v1?key={}&steamid={}&steamidkey={}&knowncode={}",
        enc(api_key),
        steamid,
        enc(&auth_code.trim().to_ascii_uppercase()),
        enc(known_code)
    )
}

/// The same call through the CS Clipper relay, which adds its own API key.
pub fn relay_next_code_url(relay: &str, steamid: u64, auth_code: &str, known_code: &str) -> String {
    format!(
        "{}/v1/next-code?steamid={}&steamidkey={}&knowncode={}",
        relay.trim_end_matches('/'),
        steamid,
        enc(&auth_code.trim().to_ascii_uppercase()),
        enc(known_code)
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NextCode {
    /// A newer match exists.
    Next(String),
    /// `known_code` is already the latest match.
    UpToDate,
    /// 403: the auth code is wrong or was revoked.
    BadAuth,
    /// 412: the known code is not valid for this player; ask for a new one.
    BadKnownCode,
    /// 429 / 503: slow down and retry later.
    RetryLater,
    /// 502 from the CS Clipper relay: Steam turned down the relay's own key.
    RelayKey,
    Other(u16),
}

/// Interpret a `GetNextMatchSharingCode` response.
pub fn parse_next_code(status: u16, body: &str) -> NextCode {
    match status {
        200 => {
            let code = serde_json::from_str::<serde_json::Value>(body)
                .ok()
                .and_then(|v| v["result"]["nextcode"].as_str().map(str::to_string));
            match code {
                Some(c) if c != "n/a" => NextCode::Next(c),
                _ => NextCode::UpToDate,
            }
        }
        202 => NextCode::UpToDate,
        403 => NextCode::BadAuth,
        412 => NextCode::BadKnownCode,
        429 | 503 => NextCode::RetryLater,
        502 if body.contains("relay_key") => NextCode::RelayKey,
        s => NextCode::Other(s),
    }
}

/// Demo files in `dir` (e.g. Downloads, for FACEIT "Watch Demo" downloads).
pub fn demos_in(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| is_demo_file(p))
        .collect();
    out.sort();
    Ok(out)
}

pub fn is_demo_file(p: &Path) -> bool {
    let name = p
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_lowercase();
    [".dem", ".dem.gz", ".dem.bz2", ".dem.zst"]
        .iter()
        .any(|ext| name.ends_with(ext))
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_known_share_code() {
        // Test vector from akiver/csgo-sharecode.
        let m = decode_share_code("CSGO-GADqf-jjyJ8-cSP2r-smZRo-TO2xK").unwrap();
        assert_eq!(m.match_id, 3230642215713767580);
        assert_eq!(m.outcome_id, 3230647599455273103);
        assert_eq!(m.token, 55788);
    }

    #[test]
    fn encodes_back() {
        let code = "CSGO-GADqf-jjyJ8-cSP2r-smZRo-TO2xK";
        assert_eq!(encode_share_code(&decode_share_code(code).unwrap()), code);
        let m = MatchInfo {
            match_id: 99,
            outcome_id: 12345,
            token: 7,
        };
        assert_eq!(decode_share_code(&encode_share_code(&m)).unwrap(), m);
    }

    #[test]
    fn rejects_bad_codes() {
        assert!(decode_share_code("CSGO-GADqf-jjyJ8").is_err());
        assert!(decode_share_code("CSGO-GADqf-jjyJ8-cSP2r-smZRo-TO2xI").is_err()); // 'I' not in dictionary
    }

    #[test]
    fn next_code_responses() {
        assert_eq!(
            parse_next_code(
                200,
                r#"{"result":{"nextcode":"CSGO-aaaaa-bbbbb-ccccc-ddddd-eeeee"}}"#
            ),
            NextCode::Next("CSGO-aaaaa-bbbbb-ccccc-ddddd-eeeee".into())
        );
        assert_eq!(
            parse_next_code(200, r#"{"result":{"nextcode":"n/a"}}"#),
            NextCode::UpToDate
        );
        assert_eq!(parse_next_code(202, ""), NextCode::UpToDate);
        assert_eq!(parse_next_code(403, ""), NextCode::BadAuth);
        assert_eq!(
            parse_next_code(502, r#"{"error":"relay_key"}"#),
            NextCode::RelayKey
        );
        assert_eq!(parse_next_code(502, "bad gateway"), NextCode::Other(502));
        assert_eq!(parse_next_code(412, ""), NextCode::BadKnownCode);
        assert_eq!(parse_next_code(429, ""), NextCode::RetryLater);
    }

    #[test]
    fn url_escapes_values() {
        let u = next_code_url("KEY", 7, "AB-CD", "CSGO-a b");
        assert!(u.contains("steamidkey=AB-CD"));
        assert!(u.contains("knowncode=CSGO-a%20b"));
    }

    #[test]
    fn demo_file_names() {
        assert!(is_demo_file(Path::new("x/1-abc.dem.gz")));
        assert!(is_demo_file(Path::new("match.DEM")));
        assert!(is_demo_file(Path::new("003.dem.bz2")));
        assert!(!is_demo_file(Path::new("notes.txt")));
    }
}
