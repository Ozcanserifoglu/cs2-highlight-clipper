//! Opening CS2 for a recording and closing it after.
//!
//! The app starts its own CS2 through Steam with `-insecure`, which turns
//! VAC off for that session (playing demos does not need it), and with
//! `-netconport` so it can send console commands. Nothing is added to the
//! player's own launch options, and when the recording is done the app sends
//! `quit`. To play, the player starts CS2 the normal way.
//!
//! On Windows the app never sends anything to a CS2 it did not open. A CS2
//! that is already running may have VAC on, even when its console port is
//! open, so recording waits until the player closes it.

use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::{JoinHandle, sleep};
use std::time::{Duration, Instant};

use anyhow::{Result, bail};

use crate::record::{Console, Netcon, still_there};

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
    // Tests must not depend on who is signed in to Steam on this PC.
    if !cfg!(windows) || cfg!(test) {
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

/// The process id of CS2 in a `tasklist` listing made with `/FO CSV`.
pub fn cs2_pid(tasklist: &str) -> Option<u32> {
    tasklist.lines().find_map(|l| {
        let mut cells = l.trim().split("\",\"");
        let name = cells.next()?.trim_start_matches('"');
        name.eq_ignore_ascii_case("cs2.exe")
            .then(|| cells.next()?.parse().ok())?
    })
}

/// The process id of the CS2 on this PC. After [`connect_or_launch`] opened
/// one that is the app's own, since it refuses to start next to another.
pub fn process_id() -> Option<u32> {
    if !cfg!(windows) {
        return None;
    }
    let out = crate::tools::command("tasklist")
        .args(["/FI", "IMAGENAME eq cs2.exe", "/NH", "/FO", "CSV"])
        .output()
        .ok()?;
    cs2_pid(&String::from_utf8_lossy(&out.stdout))
}

/// The handle of the game window of process `pid`: its largest visible one.
/// `None` off Windows, or when it has no window worth filming.
#[cfg(windows)]
pub fn window_of(pid: u32) -> Option<u64> {
    use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClientRect, GetWindowThreadProcessId, IsWindowVisible,
    };
    struct Search {
        pid: u32,
        best: Option<(i64, u64)>,
    }
    unsafe extern "system" fn look(window: HWND, search: LPARAM) -> i32 {
        // SAFETY: `search` is the pointer to the `Search` below, which lives
        // until EnumWindows returns, and nothing else uses it meanwhile.
        let search = unsafe { &mut *(search as *mut Search) };
        let (mut pid, mut r) = (0, RECT::default());
        // SAFETY: the calls only read the window and write to the two locals.
        let seen = unsafe {
            GetWindowThreadProcessId(window, &mut pid);
            pid == search.pid && IsWindowVisible(window) != 0 && GetClientRect(window, &mut r) != 0
        };
        let area = i64::from(r.right) * i64::from(r.bottom);
        if seen && area >= 320 * 240 && search.best.is_none_or(|(a, _)| area > a) {
            search.best = Some((area, window as usize as u64));
        }
        1
    }
    let mut search = Search { pid, best: None };
    // SAFETY: `look` matches the signature Windows calls and gets a pointer
    // that stays valid for the whole call.
    unsafe { EnumWindows(Some(look), &mut search as *mut Search as LPARAM) };
    search.best.map(|(_, window)| window)
}

#[cfg(not(windows))]
pub fn window_of(_pid: u32) -> Option<u64> {
    None
}

/// Whether the command line of an overlay process says that it belongs to the
/// game with process id `pid`, as in `gameoverlayui64.exe -pid 123 -gameid 730`.
#[cfg(any(windows, test))]
fn is_overlay_of(command_line: &str, pid: u32) -> bool {
    let mut words = command_line.split_whitespace();
    let pid = pid.to_string();
    words.any(|w| w == "-pid") && words.next() == Some(pid.as_str())
}

/// Keeps the Steam overlay of one CS2 closed until this is dropped. Steam
/// draws friends' messages into the game's own picture, where no recorder can
/// leave them out. The overlay is a program of its own next to CS2, so nothing
/// in the game is touched.
///
/// Closing it once is not enough: Steam starts it again within seconds, and
/// the new one greets the player with "Access Steam features from the overlay
/// while playing" in the corner. In a recording from CS2 that box came up
/// about three seconds after each closing. So this looks for a new one several
/// times a second and closes it before it has anything to show.
pub struct NoOverlay {
    shared: Arc<Watch>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct Watch {
    stop: AtomicBool,
    closed: AtomicU32,
    /// Whether one could not be closed.
    stuck: AtomicBool,
}

/// How often to look for a new overlay.
const OVERLAY_LOOK: Duration = Duration::from_millis(200);

impl NoOverlay {
    /// Close the overlay of the CS2 with process id `pid`, and every one that
    /// Steam starts for it later.
    pub fn of(pid: u32) -> NoOverlay {
        let shared = Arc::new(Watch::default());
        let watch = shared.clone();
        // Overlays that were there on the last look. One that Steam is still
        // starting is left until the next look, so that Steam gets it started.
        let mut known = None;
        let mut look = move || {
            let (closed, stuck) = close_overlays(pid, &mut known);
            watch.closed.fetch_add(closed, Ordering::Relaxed);
            watch.stuck.fetch_or(stuck, Ordering::Relaxed);
            closed
        };
        if look() > 0 {
            // For what it drew last to go.
            sleep(Duration::from_millis(300));
        }
        let watch = shared.clone();
        let thread = cfg!(windows).then(|| {
            std::thread::spawn(move || {
                while !watch.stop.load(Ordering::Relaxed) {
                    look();
                    sleep(OVERLAY_LOOK);
                }
            })
        });
        NoOverlay { shared, thread }
    }

    /// How many it has closed.
    pub fn closed(&self) -> u32 {
        self.shared.closed.load(Ordering::Relaxed)
    }

    /// Whether Windows did not let the app close one.
    pub fn stuck(&self) -> bool {
        self.shared.stuck.load(Ordering::Relaxed)
    }
}

impl Drop for NoOverlay {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// End the overlay processes of the game with process id `pid`, and of no
/// other game. Leaves those not in `known`, unless that is `None`, and then
/// puts all it saw there. Returns how many it ended, and whether one would
/// not end.
#[cfg(windows)]
fn close_overlays(pid: u32, known: &mut Option<Vec<u32>>) -> (u32, bool) {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, TerminateProcess,
    };
    let mut found = Vec::new();
    // SAFETY: the snapshot is closed below, and `entry` has its size set, as
    // these calls want.
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if all == INVALID_HANDLE_VALUE {
            return (0, false);
        }
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(all, &mut entry) != 0;
        while more {
            let end = entry.szExeFile.iter().position(|c| *c == 0);
            let name = String::from_utf16_lossy(&entry.szExeFile[..end.unwrap_or(0)]);
            if name.to_ascii_lowercase().starts_with("gameoverlayui") {
                found.push((entry.th32ProcessID, entry.th32ParentProcessID));
            }
            more = Process32NextW(all, &mut entry) != 0;
        }
        CloseHandle(all);
    }
    let ids = found.iter().map(|f| f.0).collect();
    let before = known.replace(ids);
    let (mut closed, mut stuck) = (0, false);
    for (id, parent) in found {
        if before.as_ref().is_some_and(|b| !b.contains(&id)) {
            continue;
        }
        // SAFETY: the handle is checked, used for this process only and closed.
        unsafe {
            let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE;
            let process = OpenProcess(access, 0, id);
            if process.is_null() {
                // Gone since the list was made, or not the app's to end.
                stuck |= parent == pid;
                continue;
            }
            let ours = parent == pid
                || command_line(process).is_some_and(|line| is_overlay_of(&line, pid));
            if ours {
                if TerminateProcess(process, 0) != 0 {
                    closed += 1;
                } else {
                    stuck = true;
                }
            }
            CloseHandle(process);
        }
    }
    (closed, stuck)
}

#[cfg(not(windows))]
fn close_overlays(_pid: u32, _known: &mut Option<Vec<u32>>) -> (u32, bool) {
    (0, false)
}

/// The command line of a process, for a handle that may ask about it.
#[cfg(windows)]
fn command_line(process: windows_sys::Win32::Foundation::HANDLE) -> Option<String> {
    use windows_sys::Wdk::System::Threading::{
        NtQueryInformationProcess, ProcessCommandLineInformation,
    };
    use windows_sys::Win32::Foundation::UNICODE_STRING;
    // The answer is a UNICODE_STRING with its letters behind it. A command
    // line has at most 32767 of them. u64 for the pointer's alignment.
    let mut buffer = vec![0u64; 8 * 1024 + 16];
    let size = (buffer.len() * 8) as u32;
    let mut used = 0;
    // SAFETY: Windows writes at most `size` bytes into the buffer.
    let status = unsafe {
        NtQueryInformationProcess(
            process,
            ProcessCommandLineInformation,
            buffer.as_mut_ptr().cast(),
            size,
            &mut used,
        )
    };
    if status != 0 {
        return None;
    }
    // SAFETY: on success the buffer starts with this struct, whose pointer
    // goes to `Length` bytes inside the same buffer.
    let letters = unsafe {
        let s = &*buffer.as_ptr().cast::<UNICODE_STRING>();
        if s.Buffer.is_null() {
            return None;
        }
        std::slice::from_raw_parts(s.Buffer, usize::from(s.Length) / 2)
    };
    Some(String::from_utf16_lossy(letters))
}

/// A console connection to CS2, and whether the app opened that CS2.
pub struct Session {
    pub con: Netcon,
    pub launched: bool,
    /// The process id of the CS2 the app opened.
    pub pid: Option<u32>,
}

impl Session {
    /// Quit CS2 if the app opened it, and wait until it is gone. A CS2 that
    /// hangs or shows an error window does not react to `quit`; that one is
    /// ended from outside.
    pub fn close(mut self, log: &mut dyn FnMut(&str)) {
        if !self.launched {
            return;
        }
        log("Closing CS2");
        let _ = self.con.send("quit");
        let start = Instant::now();
        let mut ended = false;
        while is_running() {
            if start.elapsed() > CLOSE_WAIT {
                // Never another CS2 than the one the app opened.
                if !ended && self.pid.is_some() && process_id() == self.pid {
                    log("CS2 did not close by itself; ending it");
                    end_process(self.pid.unwrap_or_default());
                    ended = true;
                    sleep(Duration::from_secs(3));
                    continue;
                }
                log("CS2 is still open in insecure mode. Close it before you play.");
                return;
            }
            sleep(Duration::from_millis(500));
        }
    }
}

/// End the process `pid`, without asking it.
fn end_process(pid: u32) {
    let _ = crate::tools::command("taskkill")
        .args(["/F", "/PID", &pid.to_string()])
        .output();
}

/// How long CS2 gets to close after `quit`.
const CLOSE_WAIT: Duration = Duration::from_secs(30);

/// Why the app must not open its own CS2 now, or `None` when it can.
/// `running`: a CS2 is open on this PC. `answering`: something already
/// listens on the console port.
pub fn blocked(running: bool, answering: bool, port: u16) -> Option<String> {
    if running {
        Some(
            "CS2 is open. Close it and press Record again: CS Clipper only records in a CS2 \
             it opened itself, with VAC off, and closes it when the clips are done."
                .into(),
        )
    } else if answering {
        Some(format!(
            "Another program is using port {port}. Close it, or set a different port under \
             CS2 console, and press Record again."
        ))
    } else {
        None
    }
}

/// Open a CS2 for the recording and connect to its console. On Windows a CS2
/// that is already open is refused, with or without the console port. Elsewhere
/// the app cannot open CS2, so it uses the one listening at `addr`.
pub fn connect_or_launch(addr: &str, wait: Duration, log: &mut dyn FnMut(&str)) -> Result<Session> {
    // The app's own CS2 is always on this PC, whatever host is in the settings.
    let local = format!("127.0.0.1:{}", port_of(addr));
    let addr = if cfg!(windows) { local.as_str() } else { addr };
    if cfg!(windows) {
        let answering = TcpStream::connect(addr).is_ok();
        if let Some(why) = blocked(is_running(), answering, port_of(addr)) {
            bail!(why);
        }
    } else if let Ok(con) = Netcon::connect(addr) {
        return Ok(Session {
            con,
            launched: false,
            pid: None,
        });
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
        if let Ok(mut con) = Netcon::connect(addr) {
            wait_for_menu(&mut con, log)?;
            log("CS2 is open");
            return Ok(Session {
                con,
                launched: true,
                pid: process_id(),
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

/// What CS2 prints when its main menu is up.
pub(crate) const MENU_UP: &str = "Host activate: Idle";

/// The console port answers a second or so after CS2 starts, long before the
/// main menu is there. A demo sent that early can be lost or crash CS2, so
/// wait until CS2 says the menu is up.
pub fn wait_for_menu(con: &mut dyn Console, log: &mut dyn FnMut(&str)) -> Result<()> {
    let start = Instant::now();
    loop {
        let lines = con.since(0);
        still_there(con, &lines)?;
        if lines.iter().any(|l| l.contains(MENU_UP)) {
            sleep(Duration::from_secs(2));
            return Ok(());
        }
        let limit = if con.heard_back() { 120 } else { 30 };
        if start.elapsed() > Duration::from_secs(limit) {
            log("CS2 never said its menu is up; going on anyway");
            return Ok(());
        }
        sleep(Duration::from_millis(200));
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
    fn finds_the_process_id_of_cs2() {
        assert_eq!(
            cs2_pid("\r\n\"cs2.exe\",\"12345\",\"Console\",\"1\",\"2,000,000 K\"\r\n"),
            Some(12345)
        );
        assert_eq!(cs2_pid("INFO: No tasks are running.\r\n"), None);
    }

    #[test]
    fn knows_the_overlay_of_this_cs2() {
        let line = r#""C:\Steam\gameoverlayui64.exe" -pid 123 -steampid 77 -gameid 730"#;
        assert!(is_overlay_of(line, 123));
        for other in [12, 1234, 77, 730] {
            assert!(!is_overlay_of(line, other), "{other}");
        }
        assert!(!is_overlay_of("gameoverlayui64.exe -steampid 123", 123));
    }

    /// Programs that only wait, named and started like Steam's overlay.
    #[cfg(windows)]
    #[test]
    fn keeps_the_overlay_of_this_cs2_closed() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("gameoverlayui64.exe");
        let cmd = std::env::var("ComSpec").unwrap();
        std::fs::copy(cmd, &exe).unwrap();
        let start = |pid: &str| {
            crate::tools::command(&exe)
                .args(["/k", "rem", "-pid", pid, "-gameid", "730"])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
        };
        let ended = |c: &mut std::process::Child| {
            let end = Instant::now() + Duration::from_secs(3);
            while c.try_wait().unwrap().is_none() && Instant::now() < end {
                sleep(Duration::from_millis(20));
            }
            c.try_wait().unwrap().is_some()
        };
        // Process ids that Windows never gives out.
        let (mut ours, mut other) = (start("4000000001"), start("4000000002"));
        let guard = NoOverlay::of(4_000_000_001);
        assert!(ended(&mut ours));
        assert_eq!((guard.closed(), guard.stuck()), (1, false));
        // Steam starts it again.
        let again = Instant::now();
        let mut ours = start("4000000001");
        assert!(ended(&mut ours));
        assert!(again.elapsed() < Duration::from_millis(1500));
        assert_eq!(guard.closed(), 2);
        drop(guard);
        let mut later = start("4000000001");
        sleep(Duration::from_millis(600));
        assert!(later.try_wait().unwrap().is_none(), "left alone after");
        assert!(other.try_wait().unwrap().is_none(), "another game's");
        for c in [&mut later, &mut other] {
            c.kill().unwrap();
            c.wait().unwrap();
        }
    }

    #[test]
    fn refuses_a_cs2_the_app_did_not_open() {
        // An open console port does not make a running CS2 safe to use.
        for answering in [false, true] {
            let why = blocked(true, answering, 2121).unwrap();
            assert!(why.starts_with("CS2 is open"), "{why}");
        }
        assert!(blocked(false, true, 2222).unwrap().contains("port 2222"));
        assert_eq!(blocked(false, false, 2121), None);
    }

    #[cfg(windows)]
    #[test]
    fn never_uses_a_console_that_was_already_open() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        assert!(connect_or_launch(&addr, Duration::from_secs(1), &mut |_| {}).is_err());
    }

    #[cfg(not(windows))]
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
