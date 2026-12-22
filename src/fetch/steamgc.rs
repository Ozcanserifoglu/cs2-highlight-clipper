//! Talking to Valve's Game Coordinator through the Steam client on this PC,
//! so no separate program is needed for demo links.
//!
//! The Steamworks library (`steam_api64.dll`, from Valve's SDK) is built
//! into the program and written to the app folder on first use. A child
//! copy of cs2clip (`cs2clip gc-lookup ...`) loads it with app id 730, asks
//! the CS2 Game Coordinator for one match and writes the
//! `CMsgGCCStrike15_v2_MatchList` reply to a file, and what happened on the
//! way to `lookup.log` or `recent.log` next to the library. Running it in a child
//! keeps Steam's "playing CS2" status to those few seconds, and a stuck
//! Steam cannot hang the app. The player's password is never involved: the
//! Steam client that is already signed in does the talking.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use source2_demo::proto::{
    CMsgGccStrike15V2ClientLogonFatalError, CMsgGccStrike15V2MatchListRequestFullGameInfo,
    CMsgGccStrike15V2MatchListRequestRecentUserGames, Message,
};

use crate::download::MatchInfo;
use crate::fetch::gc::MatchLookup;

pub const CS2_APP_ID: u32 = 730;
/// `k_EMsgGCClientWelcome`, `k_EMsgGCClientHello` (gcsystemmsgs.proto).
pub const MSG_CLIENT_WELCOME: u32 = 4004;
pub const MSG_CLIENT_HELLO: u32 = 4006;
/// `k_EMsgGCCStrike15_v2_MatchList` and `..._MatchListRequestFullGameInfo`.
pub const MSG_MATCH_LIST: u32 = 9139;
pub const MSG_MATCH_LIST_REQUEST: u32 = 9147;
/// `k_EMsgGCCStrike15_v2_MatchListRequestRecentUserGames`: the player's
/// latest matches, as the game's Your Matches tab shows them.
pub const MSG_RECENT_REQUEST: u32 = 9141;
/// `k_EMsgGCCStrike15_v2_ClientLogonFatalError`: the Game Coordinator
/// turned our hello down, for a version it does not take, say.
pub const MSG_LOGON_FATAL_ERROR: u32 = 9187;
const PROTOBUF_FLAG: u32 = 0x8000_0000;

/// The CS2 version of October 2026 (`ClientVersion` in its `steam.inf`), for
/// a PC where the game's own file cannot be read.
pub const KNOWN_CS2_VERSION: u32 = 2_000_935;

/// How long the child process keeps trying, and how long we wait for it.
pub const CHILD_TIMEOUT: Duration = Duration::from_secs(35);
const PARENT_TIMEOUT: Duration = Duration::from_secs(45);

/// A GC message as `ISteamGameCoordinator` takes it: the message type with
/// the protobuf flag, a header length (0, no header), then the body.
pub fn frame(msg: u32, body: &[u8]) -> (u32, Vec<u8>) {
    let ty = msg | PROTOBUF_FLAG;
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&ty.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(body);
    (ty, out)
}

/// Undo [`frame`]: the message id and the body, skipping any header.
pub fn unframe(ty: u32, data: &[u8]) -> Option<(u32, &[u8])> {
    let id = ty & !PROTOBUF_FLAG;
    if ty & PROTOBUF_FLAG == 0 {
        return Some((id, data));
    }
    if data.len() < 8 {
        return None;
    }
    let header = u32::from_le_bytes(data[4..8].try_into().ok()?) as usize;
    let body = data.get(8 + header..)?;
    Some((id, body))
}

/// `CMsgClientHello` with the game's version. A hello without one got no
/// welcome from the CS2 Game Coordinator, here and in node-globaloffensive
/// before its 3.0.1. The other fields (`client_session_need`,
/// `client_launcher`, `steam_launcher`) are 0, as it sends them.
pub fn hello_body(version: u32) -> Vec<u8> {
    let mut out = vec![0x08];
    let mut v = version;
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
    out.extend_from_slice(&[0x18, 0, 0x20, 0, 0x48, 0]);
    out
}

/// `ClientVersion` from CS2's `steam.inf`.
pub fn client_version(steam_inf: &str) -> Option<u32> {
    steam_inf
        .lines()
        .find_map(|l| l.trim().strip_prefix("ClientVersion="))
        .and_then(|v| v.trim().parse().ok())
}

pub fn match_request_body(m: &MatchInfo) -> Vec<u8> {
    CMsgGccStrike15V2MatchListRequestFullGameInfo {
        matchid: Some(m.match_id),
        outcomeid: Some(m.outcome_id),
        token: Some(u32::from(m.token)),
    }
    .encode_to_vec()
}

/// Ask for the recent matches of `accountid` (the low 32 bits of the
/// SteamID64).
pub fn recent_request_body(accountid: u32) -> Vec<u8> {
    CMsgGccStrike15V2MatchListRequestRecentUserGames {
        accountid: Some(accountid),
    }
    .encode_to_vec()
}

/// The two calls we need from `ISteamGameCoordinator`.
pub trait Transport {
    fn send(&mut self, ty: u32, data: &[u8]) -> Result<()>;
    /// One waiting message (type, data), if any.
    fn poll(&mut self) -> Result<Option<(u32, Vec<u8>)>>;
}

/// When [`request`] does what.
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    /// Wait before the first question; one asked right away can get lost.
    pub settle: Duration,
    /// How long to wait for an answer before saying hello.
    pub direct: Duration,
    /// Time between repeats after that.
    pub repeat: Duration,
    /// When to give up, counted from the start.
    pub timeout: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Pace {
            settle: Duration::from_secs(1),
            direct: Duration::from_secs(10),
            repeat: Duration::from_secs(3),
            timeout: CHILD_TIMEOUT,
        }
    }
}

/// Send `msg` with `body` and return the body of the `MatchList` reply.
///
/// The question goes out without a hello first: that is how boiler-writter
/// (the tool behind CS Demo Manager) does it. If nothing comes back, we say
/// hello with the game's `version`, which starts a session of our own, and
/// ask again. `log` gets one line per step, never anything about the player.
pub fn request(
    t: &mut dyn Transport,
    msg: u32,
    body: &[u8],
    version: u32,
    pace: Pace,
    log: &mut dyn FnMut(&str),
) -> Result<Vec<u8>> {
    let start = Instant::now();
    let mut welcomed = false;
    let mut hellos = 0;
    let mut asked: Option<Instant> = None;
    let mut refused: Option<String> = None;
    // A question sent before the welcome may be lost, so ask again after it.
    let mut again = false;
    loop {
        let now = start.elapsed();
        let hello_time = now >= pace.settle + pace.direct;
        let ask = match asked {
            None => now >= pace.settle,
            Some(at) => again || (hello_time && at.elapsed() >= pace.repeat),
        };
        if ask {
            again = false;
            if hello_time && !welcomed {
                let (ty, data) = frame(MSG_CLIENT_HELLO, &hello_body(version));
                t.send(ty, &data)?;
                hellos += 1;
                log(&format!("said hello with version {version}"));
            }
            let (ty, data) = frame(msg, body);
            t.send(ty, &data)?;
            asked = Some(Instant::now());
            log(&format!("asked with message {msg}"));
        }
        while let Some((ty, data)) = t.poll()? {
            let Some((id, body)) = unframe(ty, &data) else {
                log("got a message that could not be read");
                continue;
            };
            log(&format!("got message {id}, {} bytes", body.len()));
            match id {
                MSG_CLIENT_WELCOME if !welcomed => {
                    welcomed = true;
                    again = true;
                }
                MSG_MATCH_LIST => return Ok(body.to_vec()),
                MSG_LOGON_FATAL_ERROR => {
                    let why = refusal(body);
                    log(&format!("turned down: {why}"));
                    refused = Some(why);
                }
                _ => {}
            }
        }
        if hellos > 0
            && let Some(why) = &refused
        {
            bail!("Valve's match service turned the app down ({why})");
        }
        if now > pace.timeout {
            log(if welcomed {
                "no answer"
            } else {
                "no answer, no welcome"
            });
            bail!(
                "Steam is open, but Valve's match service did not answer. If CS2 is running on \
                 your account, here or on another PC, close it and try again"
            );
        }
        std::thread::sleep(Duration::from_millis(50).min(pace.repeat));
    }
}

/// What a `ClientLogonFatalError` says.
fn refusal(body: &[u8]) -> String {
    match CMsgGccStrike15V2ClientLogonFatalError::decode(body) {
        Ok(e) => match (e.message.filter(|m| !m.trim().is_empty()), e.errorcode) {
            (Some(m), Some(c)) => format!("{}, code {c}", m.trim()),
            (Some(m), None) => m.trim().to_string(),
            (None, Some(c)) => format!("code {c}"),
            (None, None) => "no reason given".into(),
        },
        Err(_) => "no reason given".into(),
    }
}

/// Runs `cs2clip gc-lookup` as a child process and reads its file.
pub struct InAppGc {
    pub exe: PathBuf,
    pub timeout: Duration,
}

impl InAppGc {
    /// Uses the running program.
    pub fn new() -> Result<Self> {
        Ok(InAppGc {
            exe: std::env::current_exe().context("finding the running program")?,
            timeout: PARENT_TIMEOUT,
        })
    }

    /// Run `cs2clip <command> <output file> <args>` in the Steam folder and
    /// return the reply it wrote. An error names the step log.
    fn ask(&self, command: &str, log: &str, args: Vec<String>) -> Result<Vec<u8>> {
        if !cfg!(windows) {
            bail!("asking Steam about matches works on Windows only for now");
        }
        let dir = crate::fetch::app_dir().join("steam");
        prepare_dir(&dir)?;
        let out = tempfile::tempdir().context("making a temp folder")?;
        let out_file = out.path().join("matchlist.bin");
        let mut all = vec![command.to_string(), out_file.display().to_string()];
        all.extend(args);
        let log = dir.join(log);
        let _ = std::fs::remove_file(&log);
        crate::fetch::gc::run_child(
            &self.exe,
            &all,
            &dir,
            &[("SteamAppId", "730"), ("SteamGameId", "730")],
            self.timeout,
            &out_file,
        )
        .map_err(|e| {
            if log.is_file() {
                let text = format!("{e:#}");
                anyhow!(
                    "{}. The steps are in {}",
                    text.trim_end_matches('.'),
                    log.display()
                )
            } else {
                e
            }
        })
    }
}

impl MatchLookup for InAppGc {
    fn recent(&self, accountid: u32) -> Result<Vec<u8>> {
        self.ask("gc-recent", RECENT_LOG, vec![accountid.to_string()])
    }

    fn lookup(&self, m: &MatchInfo) -> Result<Vec<u8>> {
        self.ask("gc-lookup", LOOKUP_LOG, crate::download::match_args(m))
    }
}

/// Step logs in the Steam folder, rewritten on every question.
const RECENT_LOG: &str = "recent.log";
const LOOKUP_LOG: &str = "lookup.log";

/// The child's side of [`InAppGc`]: load Steamworks, send `msg`, write the
/// reply to `out`. Expects to run in the folder [`prepare_dir`] filled.
#[cfg(windows)]
fn ask_steam(msg: u32, body: &[u8], out: &Path, log_name: &str) -> Result<()> {
    use std::io::Write;
    let start = Instant::now();
    let mut file = std::fs::File::create(log_name).ok();
    let mut log = |line: &str| {
        if let Some(f) = &mut file {
            let _ = writeln!(f, "{:6.1} s  {line}", start.elapsed().as_secs_f32());
        }
    };
    log(&format!("CS Clipper {}", env!("CARGO_PKG_VERSION")));
    let run = |log: &mut dyn FnMut(&str)| -> Result<()> {
        let mut client = native::SteamGc::open(Path::new(native::DLL_NAME))?;
        log("Steam let the app in");
        let found = client
            .cs2_folder()
            .and_then(|d| std::fs::read_to_string(d.join("game/csgo/steam.inf")).ok())
            .and_then(|t| client_version(&t));
        log(match found {
            Some(_) => "read the CS2 version from the game's files",
            None => "could not read the CS2 version, using a known one",
        });
        let version = found.unwrap_or(KNOWN_CS2_VERSION);
        let reply = request(&mut client, msg, body, version, Pace::default(), log)?;
        std::fs::write(out, reply).with_context(|| format!("writing {}", out.display()))
    };
    let r = run(&mut log);
    match &r {
        Ok(()) => log("done"),
        Err(e) => log(&format!("stopped: {e:#}")),
    }
    r
}

#[cfg(not(windows))]
fn ask_steam(_msg: u32, _body: &[u8], _out: &Path, _log_name: &str) -> Result<()> {
    bail!("asking Steam about matches works on Windows only for now")
}

/// The child's side of [`InAppGc::recent`].
pub fn recent_in_this_process(accountid: u32, out: &Path) -> Result<()> {
    ask_steam(
        MSG_RECENT_REQUEST,
        &recent_request_body(accountid),
        out,
        RECENT_LOG,
    )
}

/// The child's side of [`InAppGc::lookup`].
pub fn lookup_in_this_process(m: &MatchInfo, out: &Path) -> Result<()> {
    ask_steam(
        MSG_MATCH_LIST_REQUEST,
        &match_request_body(m),
        out,
        LOOKUP_LOG,
    )
}

/// Write the built in Steamworks library and `steam_appid.txt` to `dir`.
pub fn prepare_dir(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    std::fs::write(dir.join("steam_appid.txt"), CS2_APP_ID.to_string())
        .with_context(|| format!("writing to {}", dir.display()))?;
    #[cfg(windows)]
    {
        let dll = dir.join(native::DLL_NAME);
        let same = std::fs::read(&dll).is_ok_and(|b| b == native::DLL_BYTES);
        if !same {
            std::fs::write(&dll, native::DLL_BYTES)
                .with_context(|| format!("writing {}", dll.display()))?;
        }
    }
    Ok(())
}

#[cfg(windows)]
mod native {
    use std::ffi::{CStr, c_char, c_void};
    use std::path::{Path, PathBuf};

    use anyhow::{Context, Result, bail};
    use libloading::Library;

    use super::Transport;

    pub const DLL_NAME: &str = "steam_api64.dll";
    /// Steamworks SDK redistributable, see vendor/steam/README.md.
    pub static DLL_BYTES: &[u8] = include_bytes!("../../vendor/steam/steam_api64.dll");

    type InitFlat = unsafe extern "C" fn(*mut c_char) -> i32;
    type Void = unsafe extern "C" fn();
    type GetHandle = unsafe extern "C" fn() -> i32;
    type SteamClientFn = unsafe extern "C" fn() -> *mut c_void;
    type GetGeneric = unsafe extern "C" fn(*mut c_void, i32, i32, *const c_char) -> *mut c_void;
    type SendMessage = unsafe extern "C" fn(*mut c_void, u32, *const c_void, u32) -> i32;
    type IsMessageAvailable = unsafe extern "C" fn(*mut c_void, *mut u32) -> bool;
    type RetrieveMessage =
        unsafe extern "C" fn(*mut c_void, *mut u32, *mut c_void, u32, *mut u32) -> i32;

    pub struct SteamGc {
        lib: Library,
        gc: *mut c_void,
    }

    impl SteamGc {
        pub fn open(dll: &Path) -> Result<Self> {
            // SAFETY: the library is Valve's steam_api64.dll that we ship, and
            // every symbol is called with the signature from its SDK headers.
            unsafe {
                let lib =
                    Library::new(dll).with_context(|| format!("loading {}", dll.display()))?;
                let running: libloading::Symbol<unsafe extern "C" fn() -> bool> =
                    lib.get(b"SteamAPI_IsSteamRunning\0")?;
                if !running() {
                    bail!("Steam is not running. Open Steam, sign in and try again.");
                }
                let init: libloading::Symbol<InitFlat> = lib.get(b"SteamAPI_InitFlat\0")?;
                let mut err = [0 as c_char; 1024];
                let r = init(err.as_mut_ptr());
                if r != 0 {
                    let msg = CStr::from_ptr(err.as_ptr()).to_string_lossy().into_owned();
                    bail!("Steam did not let us in (code {r}): {msg}");
                }
                let user: libloading::Symbol<GetHandle> = lib.get(b"SteamAPI_GetHSteamUser\0")?;
                let pipe: libloading::Symbol<GetHandle> = lib.get(b"SteamAPI_GetHSteamPipe\0")?;
                let client: libloading::Symbol<SteamClientFn> = lib.get(b"SteamClient\0")?;
                let generic: libloading::Symbol<GetGeneric> =
                    lib.get(b"SteamAPI_ISteamClient_GetISteamGenericInterface\0")?;
                let gc = generic(
                    client(),
                    user(),
                    pipe(),
                    c"SteamGameCoordinator001".as_ptr(),
                );
                if gc.is_null() {
                    bail!("Steam has no Game Coordinator interface for us");
                }
                Ok(SteamGc { lib, gc })
            }
        }

        /// Where CS2 is installed, as Steam knows it.
        pub fn cs2_folder(&self) -> Option<PathBuf> {
            type Apps = unsafe extern "C" fn() -> *mut c_void;
            type InstallDir = unsafe extern "C" fn(*mut c_void, u32, *mut c_char, u32) -> u32;
            // SAFETY: signatures from the SDK's steam_api_flat.h; the buffer
            // is as long as we say.
            unsafe {
                let apps: libloading::Symbol<Apps> =
                    self.lib.get(b"SteamAPI_SteamApps_v009\0").ok()?;
                let dir: libloading::Symbol<InstallDir> = self
                    .lib
                    .get(b"SteamAPI_ISteamApps_GetAppInstallDir\0")
                    .ok()?;
                let apps = apps();
                if apps.is_null() {
                    return None;
                }
                let mut buf = [0 as c_char; 1024];
                let n = dir(apps, super::CS2_APP_ID, buf.as_mut_ptr(), buf.len() as u32);
                if n == 0 {
                    return None;
                }
                buf[buf.len() - 1] = 0;
                let s = CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned();
                (!s.is_empty()).then(|| PathBuf::from(s))
            }
        }

        fn method<T: Copy>(&self, index: usize) -> T {
            // SAFETY: gc points at an ISteamGameCoordinator, whose vtable
            // holds SendMessage, IsMessageAvailable, RetrieveMessage in order.
            unsafe {
                let vtable = *(self.gc as *const *const usize);
                let f = *vtable.add(index);
                std::mem::transmute_copy::<usize, T>(&f)
            }
        }

        fn run_callbacks(&self) {
            // SAFETY: plain call into steam_api64.dll after a successful init.
            unsafe {
                if let Ok(f) = self.lib.get::<Void>(b"SteamAPI_RunCallbacks\0") {
                    f();
                }
            }
        }
    }

    impl Transport for SteamGc {
        fn send(&mut self, ty: u32, data: &[u8]) -> Result<()> {
            let send: SendMessage = self.method(0);
            // SAFETY: valid pointer and length for the duration of the call.
            let r = unsafe { send(self.gc, ty, data.as_ptr().cast(), data.len() as u32) };
            match r {
                0 => Ok(()),
                3 => bail!("Steam is not signed in"),
                r => bail!("Steam refused the message (code {r})"),
            }
        }

        fn poll(&mut self) -> Result<Option<(u32, Vec<u8>)>> {
            self.run_callbacks();
            let available: IsMessageAvailable = self.method(1);
            let retrieve: RetrieveMessage = self.method(2);
            let mut size = 0u32;
            // SAFETY: out pointers are valid locals; the buffer has `size` bytes.
            unsafe {
                if !available(self.gc, &mut size) {
                    return Ok(None);
                }
                let mut buf = vec![0u8; size as usize];
                let mut ty = 0u32;
                let mut real = 0u32;
                let r = retrieve(self.gc, &mut ty, buf.as_mut_ptr().cast(), size, &mut real);
                if r != 0 {
                    bail!("reading from Steam failed (code {r})");
                }
                buf.truncate(real as usize);
                Ok(Some((ty, buf)))
            }
        }
    }

    impl Drop for SteamGc {
        fn drop(&mut self) {
            // SAFETY: shut down what open() started.
            unsafe {
                if let Ok(f) = self.lib.get::<Void>(b"SteamAPI_Shutdown\0") {
                    f();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;
    use crate::fetch::gc::tests::match_list;

    /// A pretend Game Coordinator.
    #[derive(Default)]
    struct FakeGc {
        /// Answers a question that came with no hello before it.
        answers_strangers: bool,
        /// Turns every hello down, with this message.
        refuses: Option<&'static str>,
        welcomed: bool,
        hellos: usize,
        requests: Vec<Vec<u8>>,
        inbox: VecDeque<(u32, Vec<u8>)>,
        answer: Vec<u8>,
    }

    impl Transport for FakeGc {
        fn send(&mut self, ty: u32, data: &[u8]) -> Result<()> {
            let (id, body) = unframe(ty, data).unwrap();
            assert_eq!(&data[0..4], &ty.to_le_bytes());
            match id {
                MSG_CLIENT_HELLO => {
                    self.hellos += 1;
                    // Like the real one: silence for a hello with no version.
                    if body.first() != Some(&0x08) {
                        return Ok(());
                    }
                    // Something unrelated first.
                    self.inbox.push_back(frame(4009, b"noise"));
                    if let Some(why) = self.refuses {
                        let e = CMsgGccStrike15V2ClientLogonFatalError {
                            errorcode: Some(4),
                            message: Some(why.into()),
                            ..Default::default()
                        };
                        self.inbox
                            .push_back(frame(MSG_LOGON_FATAL_ERROR, &e.encode_to_vec()));
                    } else {
                        self.welcomed = true;
                        self.inbox.push_back(frame(MSG_CLIENT_WELCOME, b""));
                    }
                }
                MSG_MATCH_LIST_REQUEST | MSG_RECENT_REQUEST => {
                    self.requests.push(body.to_vec());
                    if self.welcomed || self.answers_strangers {
                        self.inbox.push_back(frame(MSG_MATCH_LIST, &self.answer));
                    }
                }
                other => panic!("unexpected message {other}"),
            }
            Ok(())
        }

        fn poll(&mut self) -> Result<Option<(u32, Vec<u8>)>> {
            Ok(self.inbox.pop_front())
        }
    }

    fn quick() -> Pace {
        Pace {
            settle: Duration::from_millis(10),
            direct: Duration::from_millis(60),
            repeat: Duration::from_millis(30),
            timeout: Duration::from_millis(900),
        }
    }

    fn ask(gc: &mut dyn Transport, body: &[u8]) -> (Result<Vec<u8>>, String) {
        let mut lines = Vec::new();
        let r = request(
            gc,
            MSG_MATCH_LIST_REQUEST,
            body,
            2_000_935,
            quick(),
            &mut |l| lines.push(l.to_string()),
        );
        (r, lines.join("\n"))
    }

    #[test]
    fn asks_without_a_hello_first() {
        let m = crate::download::decode_share_code("CSGO-GADqf-jjyJ8-cSP2r-smZRo-TO2xK").unwrap();
        let answer = match_list(
            m.match_id,
            Some("http://replay1.valve.net/730/x.dem.bz2"),
            3,
        );
        let mut gc = FakeGc {
            answers_strangers: true,
            answer: answer.clone(),
            ..Default::default()
        };
        let (body, _) = ask(&mut gc, &match_request_body(&m));
        let body = body.unwrap();
        assert_eq!(body, answer);
        assert_eq!((gc.hellos, gc.requests.len()), (0, 1));
        let req =
            CMsgGccStrike15V2MatchListRequestFullGameInfo::decode(&gc.requests[0][..]).unwrap();
        assert_eq!(req.matchid, Some(m.match_id));
        assert_eq!(req.outcomeid, Some(m.outcome_id));
        assert_eq!(req.token, Some(u32::from(m.token)));
        let replay = crate::fetch::gc::parse_match_list(&body, 1)
            .unwrap()
            .unwrap();
        assert!(replay.url.unwrap().ends_with(".dem.bz2"));
    }

    #[test]
    fn says_hello_with_a_version_when_nothing_comes_back() {
        // Made once: it holds the time.
        let answer = match_list(5, None, 3);
        let mut gc = FakeGc {
            answer: answer.clone(),
            ..Default::default()
        };
        let (body, log) = ask(&mut gc, b"");
        assert_eq!(body.unwrap(), answer);
        assert_eq!(gc.hellos, 1);
        assert!(log.contains("hello with version 2000935"), "{log}");
        assert!(log.contains("got message 4004"), "{log}");
    }

    #[test]
    fn passes_on_why_valve_turned_us_down() {
        let mut gc = FakeGc {
            refuses: Some("Your game is out of date"),
            ..Default::default()
        };
        let (r, log) = ask(&mut gc, b"");
        let err = r.unwrap_err().to_string();
        assert!(err.contains("Your game is out of date, code 4"), "{err}");
        assert!(log.contains("turned down"), "{log}");
    }

    #[test]
    fn gives_up_when_nobody_answers() {
        struct Silent;
        impl Transport for Silent {
            fn send(&mut self, _: u32, _: &[u8]) -> Result<()> {
                Ok(())
            }
            fn poll(&mut self) -> Result<Option<(u32, Vec<u8>)>> {
                Ok(None)
            }
        }
        let (r, log) = ask(&mut Silent, b"");
        assert!(format!("{}", r.unwrap_err()).contains("did not answer"));
        assert!(log.ends_with("no answer, no welcome"), "{log}");
    }

    #[test]
    fn reads_the_game_version() {
        let inf = "ClientVersion=2000935\r\nServerVersion=2000935\r\nPatchVersion=1.41.9.2\r\n";
        assert_eq!(client_version(inf), Some(2_000_935));
        assert_eq!(client_version("PatchVersion=1.41"), None);
    }

    #[test]
    fn framing() {
        let (ty, data) = frame(MSG_CLIENT_HELLO, &hello_body(300));
        assert_eq!(ty, 4006 | 0x8000_0000);
        assert_eq!(data[..8], [0xa6, 0x0f, 0, 0x80, 0, 0, 0, 0]);
        let body = [0x08u8, 0xac, 0x02, 0x18, 0, 0x20, 0, 0x48, 0];
        assert_eq!(unframe(ty, &data), Some((4006, &body[..])));
        // A header of 3 bytes is skipped.
        let with_header = [ty.to_le_bytes().to_vec(), vec![3, 0, 0, 0, 9, 9, 9, 7]].concat();
        assert_eq!(unframe(ty, &with_header), Some((4006, &[7u8][..])));
        assert_eq!(unframe(ty, &[1, 2]), None);
    }

    #[test]
    fn vendored_library_is_the_known_one() {
        use sha2::{Digest, Sha256};
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/vendor/steam/steam_api64.dll"
        ))
        .unwrap();
        let hex: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(
            hex,
            "eb17909a76668cf9ae0b92a618a34a50f6c73d3a6787cb4dd8ce36a8b10bfb75"
        );
    }

    #[test]
    fn prepares_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        prepare_dir(dir.path()).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join("steam_appid.txt")).unwrap(),
            "730"
        );
    }
}
