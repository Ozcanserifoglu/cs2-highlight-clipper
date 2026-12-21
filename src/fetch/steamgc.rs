//! Talking to Valve's Game Coordinator through the Steam client on this PC,
//! so no separate program is needed for demo links.
//!
//! The Steamworks library (`steam_api64.dll`, from Valve's SDK) is built
//! into the program and written to the app folder on first use. A child
//! copy of cs2clip (`cs2clip gc-lookup ...`) loads it with app id 730, says
//! hello to the CS2 Game Coordinator, asks for one match and writes the
//! `CMsgGCCStrike15_v2_MatchList` reply to a file. Running it in a child
//! keeps Steam's "playing CS2" status to those few seconds, and a stuck
//! Steam cannot hang the app. The player's password is never involved: the
//! Steam client that is already signed in does the talking.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use source2_demo::proto::{
    CMsgGccStrike15V2MatchListRequestFullGameInfo,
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
const PROTOBUF_FLAG: u32 = 0x8000_0000;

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

/// `CMsgClientHello { client_session_need: 1 }`, field 3 as a varint.
pub fn hello_body() -> Vec<u8> {
    vec![0x18, 0x01]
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

/// Say hello until the Game Coordinator welcomes us, ask for the match and
/// return the body of its `MatchList` reply.
pub fn request_match(t: &mut dyn Transport, m: &MatchInfo, timeout: Duration) -> Result<Vec<u8>> {
    request(t, MSG_MATCH_LIST_REQUEST, &match_request_body(m), timeout)
}

/// Say hello, send `msg` with `body` and return the `MatchList` reply.
pub fn request(t: &mut dyn Transport, msg: u32, body: &[u8], timeout: Duration) -> Result<Vec<u8>> {
    let start = Instant::now();
    let mut welcomed = false;
    let mut last_send: Option<Instant> = None;
    loop {
        let resend = last_send.is_none_or(|at| at.elapsed() >= Duration::from_secs(3));
        if resend {
            let (ty, data) = if welcomed {
                frame(msg, body)
            } else {
                frame(MSG_CLIENT_HELLO, &hello_body())
            };
            t.send(ty, &data)?;
            last_send = Some(Instant::now());
        }
        while let Some((ty, data)) = t.poll()? {
            let Some((id, body)) = unframe(ty, &data) else {
                continue;
            };
            match id {
                MSG_CLIENT_WELCOME if !welcomed => {
                    welcomed = true;
                    last_send = None;
                }
                MSG_MATCH_LIST => return Ok(body.to_vec()),
                _ => {}
            }
        }
        if start.elapsed() > timeout {
            if welcomed {
                bail!("Valve's Game Coordinator did not answer about this match");
            }
            bail!(
                "Valve's Game Coordinator did not answer. Is Steam signed in, and is CS2 \
                 available on this account?"
            );
        }
        std::thread::sleep(Duration::from_millis(100));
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
            timeout: Duration::from_secs(60),
        })
    }
}

impl MatchLookup for InAppGc {
    fn recent(&self, accountid: u32) -> Result<Vec<u8>> {
        self.recent_list(accountid)
    }

    fn lookup(&self, m: &MatchInfo) -> Result<Vec<u8>> {
        if !cfg!(windows) {
            bail!("asking Steam for demo links works on Windows only for now");
        }
        let dir = crate::fetch::app_dir().join("steam");
        prepare_dir(&dir)?;
        let out = tempfile::tempdir().context("making a temp folder")?;
        let out_file = out.path().join("matchlist.bin");
        let mut args = vec!["gc-lookup".to_string()];
        args.extend(crate::download::match_args(&out_file, m));
        crate::fetch::gc::run_child(
            &self.exe,
            &args,
            &dir,
            &[("SteamAppId", "730"), ("SteamGameId", "730")],
            self.timeout,
            &out_file,
        )
    }
}

impl InAppGc {
    fn recent_list(&self, accountid: u32) -> Result<Vec<u8>> {
        if !cfg!(windows) {
            bail!("asking Steam for recent matches works on Windows only for now");
        }
        let dir = crate::fetch::app_dir().join("steam");
        prepare_dir(&dir)?;
        let out = tempfile::tempdir().context("making a temp folder")?;
        let out_file = out.path().join("recent.bin");
        let args = vec![
            "gc-recent".to_string(),
            out_file.display().to_string(),
            accountid.to_string(),
        ];
        crate::fetch::gc::run_child(
            &self.exe,
            &args,
            &dir,
            &[("SteamAppId", "730"), ("SteamGameId", "730")],
            self.timeout,
            &out_file,
        )
    }
}

/// The child's side of [`InAppGc::recent`].
pub fn recent_in_this_process(accountid: u32, out: &Path, timeout: Duration) -> Result<()> {
    #[cfg(windows)]
    {
        let mut client = native::SteamGc::open(Path::new(native::DLL_NAME))?;
        let body = request(
            &mut client,
            MSG_RECENT_REQUEST,
            &recent_request_body(accountid),
            timeout,
        )?;
        std::fs::write(out, body).with_context(|| format!("writing {}", out.display()))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (accountid, out, timeout);
        bail!("asking Steam for recent matches works on Windows only for now")
    }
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

/// The child's side: load Steamworks, ask, write the reply to `out`.
/// Expects to run in the folder [`prepare_dir`] filled.
pub fn lookup_in_this_process(m: &MatchInfo, out: &Path, timeout: Duration) -> Result<()> {
    #[cfg(windows)]
    {
        let mut client = native::SteamGc::open(Path::new(native::DLL_NAME))?;
        let body = request_match(&mut client, m, timeout)?;
        std::fs::write(out, body).with_context(|| format!("writing {}", out.display()))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (m, out, timeout);
        bail!("asking Steam for demo links works on Windows only for now")
    }
}

#[cfg(windows)]
mod native {
    use std::ffi::{CStr, c_char, c_void};
    use std::path::Path;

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

    /// A pretend Game Coordinator: welcomes after `hellos` hellos and
    /// answers the match request.
    struct FakeGc {
        hellos_needed: usize,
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
                    if self.hellos == self.hellos_needed {
                        // Something unrelated first, as the real GC does.
                        self.inbox.push_back(frame(4009, b"noise"));
                        self.inbox.push_back(frame(MSG_CLIENT_WELCOME, b""));
                    }
                }
                MSG_MATCH_LIST_REQUEST => {
                    self.requests.push(body.to_vec());
                    self.inbox.push_back(frame(MSG_MATCH_LIST, &self.answer));
                }
                other => panic!("unexpected message {other}"),
            }
            Ok(())
        }

        fn poll(&mut self) -> Result<Option<(u32, Vec<u8>)>> {
            Ok(self.inbox.pop_front())
        }
    }

    #[test]
    fn hello_welcome_request_reply() {
        let m = crate::download::decode_share_code("CSGO-GADqf-jjyJ8-cSP2r-smZRo-TO2xK").unwrap();
        let answer = match_list(
            m.match_id,
            Some("http://replay1.valve.net/730/x.dem.bz2"),
            3,
        );
        let mut gc = FakeGc {
            hellos_needed: 1,
            hellos: 0,
            requests: vec![],
            inbox: VecDeque::new(),
            answer: answer.clone(),
        };
        let body = request_match(&mut gc, &m, Duration::from_secs(5)).unwrap();
        assert_eq!(body, answer);
        let req =
            CMsgGccStrike15V2MatchListRequestFullGameInfo::decode(&gc.requests[0][..]).unwrap();
        assert_eq!(req.matchid, Some(m.match_id));
        assert_eq!(req.outcomeid, Some(m.outcome_id));
        assert_eq!(req.token, Some(u32::from(m.token)));
        let replay = crate::fetch::gc::parse_match_list(&body).unwrap().unwrap();
        assert!(replay.url.unwrap().ends_with(".dem.bz2"));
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
        let m = crate::download::decode_share_code("CSGO-GADqf-jjyJ8-cSP2r-smZRo-TO2xK").unwrap();
        let err = request_match(&mut Silent, &m, Duration::from_millis(300)).unwrap_err();
        assert!(format!("{err}").contains("did not answer"));
    }

    #[test]
    fn framing() {
        let (ty, data) = frame(MSG_CLIENT_HELLO, &hello_body());
        assert_eq!(ty, 4006 | 0x8000_0000);
        assert_eq!(data, [0xa6, 0x0f, 0, 0x80, 0, 0, 0, 0, 0x18, 0x01]);
        assert_eq!(unframe(ty, &data), Some((4006, &[0x18u8, 0x01][..])));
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
