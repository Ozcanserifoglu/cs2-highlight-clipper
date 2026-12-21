//! Opening CS2 for a recording and closing it after.
//!
//! The app starts its own CS2 through Steam with `-insecure`, which turns
//! VAC off for that session (playing demos does not need it), and with
//! `-netconport` so it can send console commands. Nothing is added to the
//! player's own launch options, and when the recording is done the app sends
//! `quit`. To play, the player starts CS2 the normal way.

use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};

use crate::record::{Console, Netcon};

/// Launch options for the recording session, before `-netconport <port>`.
pub const LAUNCH_ARGS: [&str; 3] = ["-insecure", "-novid", "-nojoy"];

/// The port part of `host:port`, or 2121.
pub fn port_of(addr: &str) -> u16 {
    addr.rsplit(':')
        .next()
        .and_then(|p| p.parse().ok())
        .unwrap_or(2121)
}

/// Every argument Steam gets for the recording session.
pub fn launch_args(port: u16) -> Vec<String> {
    let mut a = vec!["-applaunch".to_string(), "730".to_string()];
    a.extend(LAUNCH_ARGS.iter().map(|s| s.to_string()));
    a.extend(["-netconport".to_string(), port.to_string()]);
    a
}

/// The value of `SteamExe` in the output of `reg query`.
pub fn parse_reg_value(out: &str, name: &str) -> Option<String> {
    out.lines().find_map(|l| {
        let mut parts = l.split_whitespace();
        (parts.next()? == name).then_some(())?;
        let _kind = parts.next()?;
        let rest: Vec<&str> = parts.collect();
        (!rest.is_empty()).then(|| rest.join(" "))
    })
}

/// The account Steam on this PC is signed in to (the low 32 bits of the
/// SteamID64), from the registry. `None` off Windows or when nobody is.
pub fn steam_account() -> Option<u32> {
    if !cfg!(windows) {
        return None;
    }
    let out = crate::tools::command("reg")
        .args([
            "query",
            r"HKCU\Software\Valve\Steam\ActiveProcess",
            "/v",
            "ActiveUser",
        ])
        .output()
        .ok()?;
    parse_dword(&parse_reg_value(
        &String::from_utf8_lossy(&out.stdout),
        "ActiveUser",
    )?)
    .filter(|&id| id != 0)
}

/// A `REG_DWORD` as `reg query` prints it (`0x1a2b3c`).
pub fn parse_dword(v: &str) -> Option<u32> {
    let v = v.trim();
    match v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
        Some(hex) => u32::from_str_radix(hex, 16).ok(),
        None => v.parse().ok(),
    }
}

/// Whether a `tasklist` listing shows CS2.
pub fn lists_cs2(tasklist: &str) -> bool {
    tasklist
        .lines()
        .any(|l| l.trim_start().to_ascii_lowercase().starts_with("cs2.exe"))
}

/// Where Steam is: the registry first, then the usual folder.
pub fn steam_exe() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let from_reg = crate::tools::command("reg")
        .args(["query", r"HKCU\Software\Valve\Steam", "/v", "SteamExe"])
        .output()
        .ok()
        .and_then(|o| parse_reg_value(&String::from_utf8_lossy(&o.stdout), "SteamExe"))
        .map(|p| PathBuf::from(p.replace('/', "\\")));
    from_reg
        .into_iter()
        .chain([PathBuf::from(r"C:\Program Files (x86)\Steam\steam.exe")])
        .find(|p| p.is_file())
}

/// Whether CS2 is running on this PC. Always false off Windows.
pub fn is_running() -> bool {
    if !cfg!(windows) {
        return false;
    }
    crate::tools::command("tasklist")
        .args(["/FI", "IMAGENAME eq cs2.exe", "/NH"])
        .output()
        .is_ok_and(|o| lists_cs2(&String::from_utf8_lossy(&o.stdout)))
}

/// A console connection to CS2, and whether the app opened that CS2.
pub struct Session {
    pub con: Netcon,
    pub launched: bool,
}

impl Session {
    /// Quit CS2 if the app opened it.
    pub fn close(mut self, log: &mut dyn FnMut(&str)) {
        if self.launched {
            log("Closing CS2");
            let _ = self.con.send("quit");
        }
    }
}

/// Connect to a CS2 that already listens at `addr`, or open one for the
/// recording. Refuses when a CS2 without the console is open, since a second
/// one cannot start.
pub fn connect_or_launch(addr: &str, wait: Duration, log: &mut dyn FnMut(&str)) -> Result<Session> {
    if let Ok(con) = Netcon::connect(addr) {
        return Ok(Session {
            con,
            launched: false,
        });
    }
    if is_running() {
        bail!(
            "CS2 is open. Close it and press Record again: CS Clipper opens its own CS2 for \
             recording, with VAC off, and closes it when the clips are done."
        );
    }
    let Some(steam) = steam_exe() else {
        if cfg!(windows) {
            bail!("Steam was not found on this PC. Install Steam and CS2, then try again.");
        }
        bail!(
            "CS2 is not answering at {addr}. Start it with the launch options \
             -insecure -netconport {}",
            port_of(addr)
        );
    };
    log("Opening CS2 for recording (insecure mode, VAC off)");
    crate::tools::command(&steam)
        .args(launch_args(port_of(addr)))
        .spawn()?;
    let start = Instant::now();
    loop {
        sleep(Duration::from_secs(2));
        if let Ok(con) = Netcon::connect(addr) {
            log("CS2 is open");
            return Ok(Session {
                con,
                launched: true,
            });
        }
        if start.elapsed() > wait {
            bail!(
                "CS2 did not open within {} s. Is Steam signed in? If CS2 shows a window, \
                 close it and press Record again.",
                wait.as_secs()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_registry_dwords() {
        let out = "\r\nHKEY_CURRENT_USER\\Software\\Valve\\Steam\\ActiveProcess\r\n    ActiveUser    REG_DWORD    0x1b0f2a3f\r\n";
        let v = parse_reg_value(out, "ActiveUser").unwrap();
        assert_eq!(parse_dword(&v), Some(0x1b0f2a3f));
        assert_eq!(parse_dword("12"), Some(12));
        assert_eq!(parse_dword("0xzz"), None);
    }

    #[test]
    fn steam_gets_insecure_and_the_console_port() {
        assert_eq!(port_of("127.0.0.1:2222"), 2222);
        assert_eq!(port_of("nonsense"), 2121);
        assert_eq!(
            launch_args(2121),
            [
                "-applaunch",
                "730",
                "-insecure",
                "-novid",
                "-nojoy",
                "-netconport",
                "2121"
            ]
        );
    }

    #[test]
    fn reads_reg_and_tasklist_output() {
        let reg = "\r\nHKEY_CURRENT_USER\\Software\\Valve\\Steam\r\n    SteamExe    REG_SZ    c:/program files (x86)/steam/steam.exe\r\n\r\n";
        assert_eq!(
            parse_reg_value(reg, "SteamExe").as_deref(),
            Some("c:/program files (x86)/steam/steam.exe")
        );
        assert_eq!(parse_reg_value(reg, "SteamPath"), None);
        assert!(lists_cs2(
            "\r\ncs2.exe                      12345 Console    1  2,000,000 K\r\n"
        ));
        assert!(!lists_cs2(
            "INFO: No tasks are running which match the specified criteria.\r\n"
        ));
    }

    #[test]
    fn uses_a_cs2_that_already_listens() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        let s = connect_or_launch(&addr, Duration::from_secs(1), &mut |_| {}).unwrap();
        assert!(!s.launched);
        let mut lines = Vec::new();
        s.close(&mut |l| lines.push(l.to_string()));
        assert!(lines.is_empty());
    }
}
