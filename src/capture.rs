//! Records CS2 while it plays a moment, with ffmpeg and nothing else.
//!
//! On Windows the input is ffmpeg's `gfxcapture`, which gets the picture of
//! one window from Windows (Windows Graphics Capture), so notifications and
//! other windows in front of CS2 stay out. When Windows hands over nothing
//! for the CS2 window, the app reads the whole monitor with `ddagrab`
//! (Desktop Duplication) instead. Each view is written to its own `.mkv` file, which stays
//! playable even if the recording is cut short.
//!
//! The sound comes from [`crate::sound`], next to ffmpeg. ffmpeg prints the
//! time of day at its first frame, so the sound can be cut to start with the
//! picture and joined to the `.mkv` when the view is done.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::{JoinHandle, sleep};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::cs2::NoOverlay;
use crate::record::{Borrowed, Recorder};
use crate::sound::{Sound, Track, unix_now};
use crate::tools::command;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptureSettings {
    /// Record only the CS2 window. Off: the whole monitor.
    pub window: bool,
    /// Which monitor to record, 0 for the main one.
    pub monitor: u32,
    pub framerate: u32,
    /// ffmpeg input arguments that replace the screen grab, e.g.
    /// `["-f", "gdigrab", "-framerate", "60", "-i", "desktop"]` for older
    /// ffmpeg builds. Empty: `ddagrab` on the monitor above.
    pub input: Vec<String>,
    /// Video encoder arguments. The default is quick on the CPU so the game
    /// keeps its frame rate; the finished videos are encoded again anyway.
    pub encoder: Vec<String>,
    /// Seconds to let the recorder start before the demo plays.
    pub start_wait_s: f32,
    /// Seconds CS2 gets to load the demo after `playdemo` when it does not say
    /// over the console that the demo has loaded.
    pub load_wait_s: f32,
    /// Seconds CS2 gets after jumping to a tick, before recording.
    pub seek_wait_s: f32,
    /// What CS2 draws over the game while recording.
    pub hud: Hud,
}

/// What CS2 draws over the game in the clips.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hud {
    /// Only the crosshair and the kill feed, the usual look for clips.
    #[default]
    KillFeed,
    /// No HUD at all: no kill feed, no crosshair.
    Hidden,
    /// Everything, as when watching a demo.
    Full,
}

impl Hud {
    pub const ALL: [Hud; 3] = [Hud::KillFeed, Hud::Hidden, Hud::Full];

    pub fn label(self) -> &'static str {
        match self {
            Hud::KillFeed => "Kill feed only",
            Hud::Hidden => "Nothing",
            Hud::Full => "Full HUD",
        }
    }

    /// Console commands that set it up once the demo has loaded.
    pub fn setup(self) -> Vec<String> {
        let lines: &[&str] = match self {
            Hud::KillFeed => &["cl_drawhud 1", "cl_draw_only_deathnotices 1"],
            Hud::Hidden => &["sv_cheats 1", "cl_draw_only_deathnotices 0", "cl_drawhud 0"],
            Hud::Full => &["cl_drawhud 1", "cl_draw_only_deathnotices 0"],
        };
        lines.iter().map(|l| l.to_string()).collect()
    }

    /// Put the HUD back, for a CS2 the player keeps using.
    pub fn restore() -> Vec<String> {
        ["cl_drawhud 1", "cl_draw_only_deathnotices 0"]
            .map(String::from)
            .to_vec()
    }

    /// CS2 settings to change while recording. What CS2 draws for the person
    /// watching a demo goes away whatever the HUD shows. Both hiding modes
    /// also turn off the spectator X-ray outlines.
    pub fn borrow(self) -> Vec<Borrowed> {
        let mut b = DEMO_VIEW.to_vec();
        if self != Hud::Full {
            b.push(Borrowed::new("spec_show_xray", "0", "1"));
        }
        b
    }

    /// The name used in settings files and `account.toml`.
    pub fn key(self) -> &'static str {
        match self {
            Hud::KillFeed => "kill_feed",
            Hud::Hidden => "hidden",
            Hud::Full => "full",
        }
    }

    pub fn from_key(key: &str) -> Option<Hud> {
        Hud::ALL.into_iter().find(|h| h.key() == key.trim())
    }
}

/// The playback bar, the frame rate and network numbers and the TrueView line,
/// all off. Names, values and defaults are from CS2's own list of settings.
/// The last two: a demo that has played to its end stays open, so that the
/// next view can go back in it, and CS2 does not go quiet behind another window.
const DEMO_VIEW: [Borrowed; 11] = [
    Borrowed::new("demo_ui_mode", "0", "2"),
    Borrowed::new("cl_trueview_show_status", "0", "2"),
    Borrowed::new("cl_showfps", "0", "0"),
    Borrowed::new("cl_hud_telemetry_frametime_show", "0", "1"),
    Borrowed::new("cl_hud_telemetry_ping_show", "0", "1"),
    Borrowed::new("cl_hud_telemetry_net_misdelivery_show", "0", "1"),
    Borrowed::new("cl_hud_telemetry_net_detailed", "0", "0"),
    Borrowed::new("cl_hud_telemetry_net_quality_graph_show", "0", "0"),
    Borrowed::new("cl_hud_telemetry_serverrecvmargin_graph_show", "0", "0"),
    Borrowed::new("demo_pause_at_end", "1", "1"),
    Borrowed::new("snd_mute_losefocus", "0", "1"),
];

/// A filter that leaves the picture alone and prints the time of day at the
/// first frame, as an error so that ffmpeg shows it at every log level.
const SAY_START: &str = "setpts='PTS+0*if(eq(N,0),print(time(0),16),0)'";

impl Default for CaptureSettings {
    fn default() -> Self {
        CaptureSettings {
            window: true,
            monitor: 0,
            framerate: 60,
            input: Vec::new(),
            encoder: ["-c:v", "libx264", "-preset", "ultrafast", "-crf", "16"]
                .map(String::from)
                .to_vec(),
            start_wait_s: 0.7,
            load_wait_s: 60.0,
            seek_wait_s: 2.0,
            hud: Hud::default(),
        }
    }
}

impl CaptureSettings {
    /// Filter the default input needs, to check the ffmpeg build has it.
    pub fn needs_filter(&self) -> Option<&'static str> {
        self.input.is_empty().then_some("ddagrab")
    }

    /// The filter that films `window`. It asks for twice the frames and lets
    /// ffmpeg pick, because Windows hands them over at uneven times.
    fn window_input(&self, window: Window) -> String {
        format!(
            "gfxcapture=hwnd={}:capture_cursor=0:max_framerate={}:width=-2:height=-2{}",
            window.handle,
            self.framerate * 2,
            // Without this, newer versions start with black frames.
            if window.can_repeat {
                ":dup_frames=0"
            } else {
                ""
            }
        )
    }

    /// The ffmpeg arguments that record `window`, or the monitor, to `out`.
    pub fn args(&self, out: &Path, window: Option<Window>) -> Vec<String> {
        let mut a: Vec<String> = ["-y", "-hide_banner", "-loglevel", "error", "-nostats"]
            .map(String::from)
            .to_vec();
        if let Some(w) = window.filter(|_| self.input.is_empty()) {
            a.extend(["-f", "lavfi", "-i"].map(String::from));
            a.push(self.window_input(w));
            a.push("-vf".into());
            a.push(format!(
                "fps={},hwdownload,format=bgra,{SAY_START}",
                self.framerate
            ));
        } else if self.input.is_empty() {
            a.extend([
                "-f".into(),
                "lavfi".into(),
                "-i".into(),
                format!(
                    "ddagrab=output_idx={}:framerate={}:draw_mouse=0",
                    self.monitor, self.framerate
                ),
                "-vf".into(),
                format!("hwdownload,format=bgra,{SAY_START}"),
            ]);
        } else {
            a.extend(self.input.iter().cloned());
            // ffmpeg takes one filter; leave the player's own in place.
            let filters = ["-vf", "-filter:v", "-filter_complex", "-lavfi"];
            if !self.input.iter().any(|a| filters.contains(&a.as_str())) {
                a.extend(["-vf".into(), SAY_START.into()]);
            }
        }
        a.extend(self.encoder.iter().cloned());
        a.extend(["-pix_fmt".into(), "yuv420p".into()]);
        a.push(out.to_string_lossy().into_owned());
        a
    }
}

/// A window to film.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub handle: u64,
    /// Whether this ffmpeg repeats frames of a window that shows nothing new.
    pub can_repeat: bool,
}

/// What a trial recording has to show before a window is filmed.
const TRIAL_FRAMES: usize = 60;
const TRIAL_WAIT: Duration = Duration::from_secs(5);

/// Try `input` with `filter` for a moment: an error when it brings no steady
/// stream of frames, or only black ones. Windows does both for some games in
/// exclusive fullscreen.
fn try_out(ffmpeg: &Path, input: &str, filter: &str) -> Result<()> {
    const PIXELS: usize = 16 * 9;
    let mut child = command(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-nostdin"])
        .args(["-f", "lavfi", "-i", input, "-vf"])
        .arg(format!("{filter}scale=16:9:flags=area,format=gray"))
        .args(["-fps_mode", "passthrough", "-frames:v"])
        .arg(TRIAL_FRAMES.to_string())
        .args(["-f", "rawvideo", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("starting {}", ffmpeg.display()))?;
    let frames = child.stdout.take().map(|mut o| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = o.read_to_end(&mut b);
            b
        })
    });
    let end = Instant::now() + TRIAL_WAIT;
    while child.try_wait()?.is_none() && Instant::now() < end {
        sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
    let frames = frames.and_then(|f| f.join().ok()).unwrap_or_default();
    if frames.len() < TRIAL_FRAMES * PIXELS {
        let mut said = Vec::new();
        if let Some(e) = child.stderr.as_mut() {
            let _ = e.take(2048).read_to_end(&mut said);
        }
        let said = String::from_utf8_lossy(&said);
        let first = said.lines().next().unwrap_or_default().trim();
        bail!("only {} frames came. {first}", frames.len() / PIXELS);
    }
    if frames.iter().all(|p| *p <= 18) {
        bail!("the picture was black");
    }
    Ok(())
}

/// Records each view with an ffmpeg process of its own.
pub struct FfmpegRecorder {
    ffmpeg: PathBuf,
    settings: CaptureSettings,
    dir: PathBuf,
    real_time: bool,
    running: Option<Running>,
    sound: Option<Box<dyn Sound>>,
    /// The process id of the CS2 the app opened.
    cs2: Option<u32>,
    /// Keeps Steam's messages out of it from the first view on.
    no_overlay: Option<NoOverlay>,
    /// Whether its window can be filmed, once that has been tried.
    films_window: Option<bool>,
    /// Notes not passed on yet, and every note so far.
    notes: Vec<String>,
    noted: Vec<String>,
    /// Lines for the log only.
    details: Vec<String>,
    /// What was wrong with the sound, for the end of the recording.
    sound_problem: Option<String>,
}

/// An ffmpeg that is recording a view.
struct Running {
    child: Child,
    out: PathBuf,
    /// When ffmpeg was started, since the Unix epoch.
    spawned: Duration,
    /// What ffmpeg has printed so far.
    said: Arc<Mutex<String>>,
    reader: Option<JoinHandle<()>>,
    listening: bool,
}

impl Running {
    /// What ffmpeg complained about, once it has ended.
    fn complaint(&mut self) -> String {
        if let Some(r) = self.reader.take() {
            let _ = r.join();
        }
        let said = self.said.lock().unwrap();
        let lines: Vec<&str> = said.lines().filter(|l| start_in(l).is_none()).collect();
        lines.join("\n").trim().to_string()
    }

    /// When the picture starts. An ffmpeg that did not say counts from its
    /// start, which can put the sound a moment early.
    fn picture_start(&self) -> Duration {
        let said = self.said.lock().unwrap();
        said.lines().find_map(start_in).unwrap_or(self.spawned)
    }
}

/// The time in the line that [`SAY_START`] prints. Some versions of ffmpeg
/// write `[Eval @ 0x7f0212378a20] 1797939922.448672`, others the bare number.
fn start_in(line: &str) -> Option<Duration> {
    let line = line.trim();
    let number = match line.strip_prefix("[Eval @ ") {
        Some(rest) => rest.split_once("] ")?.1,
        None => line,
    };
    Duration::try_from_secs_f64(number.parse().ok()?).ok()
}

impl FfmpegRecorder {
    /// Recordings go to `dir`. `real_time` false skips the start wait (tests).
    pub fn new(ffmpeg: PathBuf, settings: CaptureSettings, dir: PathBuf, real_time: bool) -> Self {
        FfmpegRecorder {
            ffmpeg,
            settings,
            dir,
            real_time,
            running: None,
            sound: None,
            cs2: None,
            no_overlay: None,
            films_window: None,
            notes: Vec::new(),
            noted: Vec::new(),
            details: Vec::new(),
            sound_problem: None,
        }
    }

    /// Record this sound with every view from now on.
    pub fn listen_to(&mut self, sound: Box<dyn Sound>) {
        self.sound = Some(sound);
    }

    /// Record the picture and the sound of the CS2 that the app opened, and
    /// nothing else on the PC. Without a process to go by, the clips show the
    /// whole monitor and stay silent.
    pub fn film_cs2(&mut self, pid: Option<u32>, log: &mut dyn FnMut(&str)) {
        self.cs2 = pid;
        match pid {
            #[cfg(windows)]
            Some(pid) => self.listen_to(Box::new(crate::sound::ProcessSound::new(pid))),
            _ => {
                let why = "Recording without sound: the app did not find the CS2 it opened";
                self.sound_problem = Some(why.into());
                log(why);
            }
        }
    }

    /// The CS2 window, when it can be filmed on its own.
    fn window(&mut self) -> Option<Window> {
        let pid = self
            .cs2
            .filter(|_| self.settings.window && self.settings.input.is_empty())?;
        let overlay = self.no_overlay.get_or_insert_with(|| NoOverlay::of(pid));
        if overlay.stuck() {
            self.note(
                "Steam messages can show up in the clips. To keep them out, turn off the Steam \
                 overlay for CS2 in Steam: Properties, General."
                    .into(),
            );
        }
        if self.films_window == Some(false) {
            return None;
        }
        let tried = crate::cs2::window_of(pid)
            .context("CS2 has no window")
            .and_then(|handle| {
                let window = Window {
                    handle,
                    can_repeat: crate::tools::filter_help(&self.ffmpeg, "gfxcapture")
                        .contains("dup_frames"),
                };
                if self.films_window.is_none() {
                    let input = self.settings.window_input(window);
                    try_out(&self.ffmpeg, &input, "hwdownload,format=bgra,")?;
                }
                Ok(window)
            });
        self.films_window = Some(tried.is_ok());
        match tried {
            Ok(w) => Some(w),
            Err(e) => {
                self.note(format!(
                    "Recording the whole screen, so notifications can show up in the clips. \
                     The CS2 window could not be recorded alone: {e:#}"
                ));
                None
            }
        }
    }

    /// Say something once, however many views it happens in.
    fn note(&mut self, line: String) {
        if !self.noted.contains(&line) {
            self.noted.push(line.clone());
            self.notes.push(line);
        }
    }

    /// Every view is recorded: let Steam have its overlay back. Returns a line
    /// for the log.
    pub fn done(&mut self) -> Option<String> {
        let n = self.no_overlay.take()?.closed();
        Some(format!("Steam's overlay was closed {n} times"))
    }

    /// What was wrong with the sound of the views so far, if anything.
    pub fn sound_problem(&self) -> Option<&str> {
        self.sound_problem.as_deref()
    }

    fn sound_note(&mut self, line: String) {
        self.sound_problem.get_or_insert_with(|| line.clone());
        self.note(line);
    }

    fn join_sound(&mut self, run: &Running, track: Result<Track>) {
        if let Ok(t) = &track {
            self.details.push(t.describe());
            if let Some(why) = &t.broke {
                self.sound_note(format!("The sound stopped before the picture did: {why}"));
            }
        }
        let joined = track.and_then(|t| {
            if t.is_silent() {
                return Ok(false);
            }
            add_sound(&self.ffmpeg, &run.out, &t.wav_from(run.picture_start()))?;
            Ok(true)
        });
        match joined {
            Ok(true) => {}
            Ok(false) => self.sound_note(
                "CS2 played no sound. Check its volume in the game and in the Windows volume mixer."
                    .into(),
            ),
            Err(e) => self.sound_note(format!("The sound could not be recorded: {e:#}")),
        }
    }
}

/// Put `wav` under the picture of `video`, which keeps its length. The video
/// stays as it was when that fails.
fn add_sound(ffmpeg: &Path, video: &Path, wav: &[u8]) -> Result<()> {
    let sound = video.with_extension("wav");
    let both = video.with_extension("sound.mkv");
    let made = std::fs::write(&sound, wav)
        .with_context(|| format!("writing {}", sound.display()))
        .and_then(|()| {
            let out = command(ffmpeg)
                .args(["-y", "-hide_banner", "-loglevel", "error", "-nostdin", "-i"])
                .arg(video)
                .arg("-i")
                .arg(&sound)
                .args(["-map", "0:v", "-map", "1:a", "-c:v", "copy"])
                .args(["-af", "apad", "-c:a", "pcm_s16le", "-shortest"])
                .arg(&both)
                .output()
                .with_context(|| format!("starting {}", ffmpeg.display()))?;
            if !out.status.success() {
                bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
            }
            std::fs::rename(&both, video).with_context(|| format!("replacing {}", video.display()))
        });
    let _ = std::fs::remove_file(&sound);
    if made.is_err() {
        let _ = std::fs::remove_file(&both);
    }
    made
}

impl Recorder for FfmpegRecorder {
    fn start(&mut self, file: &str) -> Result<()> {
        if self.running.is_some() {
            self.stop()?;
        }
        std::fs::create_dir_all(&self.dir)
            .with_context(|| format!("creating {}", self.dir.display()))?;
        let stem = Path::new(file)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| file.to_string());
        let out = self.dir.join(format!("{stem}.mkv"));
        let window = self.window();
        // Before the picture, so that the sound covers all of it.
        let listening = match self.sound.as_mut().map(|s| s.start()) {
            Some(Ok(())) => true,
            Some(Err(e)) => {
                self.sound_note(format!("The sound could not be recorded: {e:#}"));
                false
            }
            None => false,
        };
        let spawned = unix_now();
        let mut child = command(&self.ffmpeg)
            .args(self.settings.args(&out, window))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("starting {}", self.ffmpeg.display()))?;
        let said = Arc::new(Mutex::new(String::new()));
        let reader = child.stderr.take().map(|e| {
            let said = said.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(e).split(b'\n').map_while(|l| l.ok()) {
                    let mut said = said.lock().unwrap();
                    if said.len() < 4096 {
                        said.push_str(&String::from_utf8_lossy(&line));
                        said.push('\n');
                    }
                }
            })
        });
        let mut run = Running {
            child,
            out,
            spawned,
            said,
            reader,
            listening,
        };
        if self.real_time {
            sleep(Duration::from_secs_f32(self.settings.start_wait_s));
        }
        if let Some(status) = run.child.try_wait()? {
            bail!(
                "the screen recorder stopped at once ({status}): {}",
                run.complaint()
            );
        }
        self.running = Some(run);
        Ok(())
    }

    fn stop(&mut self) -> Result<Option<PathBuf>> {
        let Some(mut run) = self.running.take() else {
            return Ok(None);
        };
        // `q` asks ffmpeg to finish the file properly.
        if let Some(mut stdin) = run.child.stdin.take() {
            let _ = stdin.write_all(b"q");
        }
        let deadline = Instant::now() + Duration::from_secs(15);
        let status = loop {
            if let Some(status) = run.child.try_wait()? {
                break status;
            }
            if Instant::now() > deadline {
                // The file stays playable, and the sound can still go in.
                let _ = run.child.kill();
                self.note("The screen recorder did not stop by itself, so the app ended it".into());
                break run.child.wait()?;
            }
            sleep(Duration::from_millis(50));
        };
        let track = match self.sound.as_mut() {
            Some(s) if run.listening => Some(s.stop()),
            _ => None,
        };
        if !run.out.is_file() {
            bail!(
                "the screen recorder wrote nothing ({status}): {}",
                run.complaint()
            );
        }
        if let Some(track) = track {
            self.join_sound(&run, track);
        }
        Ok(Some(run.out))
    }

    fn notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    fn details(&mut self) -> Vec<String> {
        std::mem::take(&mut self.details)
    }
}

impl Drop for FfmpegRecorder {
    fn drop(&mut self) {
        if let Some(mut run) = self.running.take() {
            let _ = run.child.kill();
            let _ = run.child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_grabs_the_monitor_with_ddagrab() {
        let s = CaptureSettings {
            monitor: 1,
            ..Default::default()
        };
        let a = s.args(Path::new("x.mkv"), None);
        assert!(
            a.iter()
                .any(|x| x == "ddagrab=output_idx=1:framerate=60:draw_mouse=0")
        );
        // The time is read from frames that are off the graphics card already.
        assert!(a.contains(&format!("hwdownload,format=bgra,{SAY_START}")));
        assert_eq!(a.last().unwrap(), "x.mkv");
        assert_eq!(s.needs_filter(), Some("ddagrab"));
    }

    /// Records a test pattern instead of the screen, with the real ffmpeg.
    #[test]
    fn records_and_stops_with_ffmpeg() {
        if !crate::tools::command("ffmpeg")
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            eprintln!("ffmpeg not found, skipping");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let s = CaptureSettings {
            input: ["-re", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30"]
                .map(String::from)
                .to_vec(),
            ..Default::default()
        };
        assert_eq!(s.needs_filter(), None);
        let mut r = FfmpegRecorder::new("ffmpeg".into(), s, dir.path().to_path_buf(), true);
        r.start("01_r1_a_killer_a.mp4").unwrap();
        sleep(Duration::from_millis(1200));
        let out = r.stop().unwrap().unwrap();
        assert!(out.ends_with("01_r1_a_killer_a.mkv"));
        let probe = crate::tools::command("ffprobe")
            .args([
                "-v",
                "error",
                "-show_entries",
                "format=duration",
                "-of",
                "csv=p=0",
            ])
            .arg(&out)
            .output()
            .unwrap();
        let secs: f32 = String::from_utf8_lossy(&probe.stdout)
            .trim()
            .parse()
            .unwrap();
        assert!(secs > 0.5, "{secs}");
        assert_eq!(r.stop().unwrap(), None);
    }

    #[test]
    fn reads_when_the_picture_starts() {
        assert_eq!(
            start_in("[Eval @ 0x7f0212378a20] 1797939922.448672"),
            Duration::try_from_secs_f64(1_797_939_922.448672).ok()
        );
        assert_eq!(start_in("12.5\r"), Some(Duration::from_millis(12_500)));
        assert_eq!(start_in("[ddagrab @ 0x7f] 12"), None);
        // A filter of the player's own stays the only one.
        let s = CaptureSettings {
            input: ["-i", "desktop", "-vf", "hflip"].map(String::from).to_vec(),
            ..Default::default()
        };
        let a = s.args(Path::new("x.mkv"), None);
        assert_eq!(a.iter().filter(|x| *x == "-vf").count(), 1);
    }

    #[test]
    fn films_the_window_when_there_is_one() {
        let mut s = CaptureSettings::default();
        let w = Window {
            handle: 4242,
            can_repeat: true,
        };
        let a = s.args(Path::new("x.mkv"), Some(w)).join(" ");
        assert!(a.contains("gfxcapture=hwnd=4242:"), "{a}");
        assert!(a.contains(":dup_frames=0 -vf fps=60,hwdownload"), "{a}");
        assert!(!a.contains("ddagrab"), "{a}");
        // An older ffmpeg does not know dup_frames and would refuse to start.
        let old = Window {
            can_repeat: false,
            ..w
        };
        assert!(!s.window_input(old).contains("dup_frames"));
        // The player's own input comes first.
        s.input = ["-i", "desktop"].map(String::from).to_vec();
        let a = s.args(Path::new("x.mkv"), Some(w)).join(" ");
        assert!(!a.contains("gfxcapture"), "{a}");
    }

    #[test]
    fn a_trial_wants_a_live_picture() {
        if !crate::tools::command("ffmpeg")
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            eprintln!("ffmpeg not found, skipping");
            return;
        }
        let says = |input: &str| {
            try_out(Path::new("ffmpeg"), input, "")
                .err()
                .map(|e| e.to_string())
        };
        assert_eq!(says("testsrc2=r=60"), None);
        assert_eq!(says("color=black:r=60").unwrap(), "the picture was black");
        // Three frames and then nothing, like a window that stands still.
        assert_eq!(
            says("testsrc2=r=60:d=0.05").unwrap(),
            "only 3 frames came. "
        );
        let missing = says("nosuchfilter").unwrap();
        assert!(missing.starts_with("only 0 frames came. ["), "{missing}");
        // Too slow to be a game.
        let slow = says("testsrc2=r=2,realtime").unwrap();
        assert!(slow.starts_with("only "), "{slow}");
    }

    #[test]
    fn the_demo_view_is_off_in_every_mode() {
        for h in Hud::ALL {
            let b = h.borrow();
            assert!(b.iter().any(|b| (b.name, b.value) == ("demo_ui_mode", "0")));
            assert_eq!(b.iter().any(|b| b.name == "spec_show_xray"), h != Hud::Full);
        }
    }

    /// Sound that beeps `after` seconds past each start.
    struct Beep {
        after: f64,
        started: Arc<Mutex<Duration>>,
        broken: bool,
    }

    impl Sound for Beep {
        fn start(&mut self) -> Result<()> {
            if self.broken {
                bail!("no sound here");
            }
            *self.started.lock().unwrap() = unix_now();
            Ok(())
        }
        fn stop(&mut self) -> Result<Track> {
            let mut t = Track::new(*self.started.lock().unwrap());
            if self.after > 0.0 {
                t.put(self.after, 0.02, &vec![12000; 9600]);
            }
            Ok(t)
        }
    }

    fn record_with(sound: Beep) -> Option<(tempfile::TempDir, PathBuf, Duration, Vec<String>)> {
        if !crate::tools::command("ffmpeg")
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            eprintln!("ffmpeg not found, skipping");
            return None;
        }
        let dir = tempfile::tempdir().unwrap();
        let s = CaptureSettings {
            input: ["-re", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30"]
                .map(String::from)
                .to_vec(),
            ..Default::default()
        };
        let mut r = FfmpegRecorder::new("ffmpeg".into(), s, dir.path().to_path_buf(), true);
        r.listen_to(Box::new(sound));
        r.start("a.mp4").unwrap();
        sleep(Duration::from_millis(1500));
        let picture = r.running.as_ref().unwrap().picture_start();
        let out = r.stop().unwrap().unwrap();
        let notes = r.notes();
        assert!(r.notes().is_empty());
        Some((dir, out, picture, notes))
    }

    /// Each stream's type and length, and the samples of the sound.
    fn sound_of(video: &Path) -> (bool, Vec<i16>, f32) {
        let o = crate::tools::command("ffprobe")
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_type:format=duration",
            ])
            .args(["-of", "csv=p=0"])
            .arg(video)
            .output()
            .unwrap();
        let text = String::from_utf8(o.stdout).unwrap();
        let secs = text.lines().last().unwrap().trim().parse().unwrap();
        let has = text.contains("audio");
        let o = crate::tools::command("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(video)
            .args(["-f", "s16le", "-ac", "2", "-ar", "48000", "-"])
            .output()
            .unwrap();
        let samples = o
            .stdout
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b))
            .collect();
        (has, samples, secs)
    }

    #[test]
    fn the_sound_lands_where_the_picture_was() {
        let started = Arc::new(Mutex::new(Duration::ZERO));
        let Some((dir, out, picture, notes)) = record_with(Beep {
            after: 1.0,
            started: started.clone(),
            broken: false,
        }) else {
            return;
        };
        assert!(notes.is_empty(), "{notes:?}");
        let (has, samples, secs) = sound_of(&out);
        assert!(has);
        let heard = samples.iter().position(|s| *s != 0).unwrap() as f64 / 96_000.0;
        // The beep came a second after the sound started, and the picture
        // started a little after that.
        let late = (picture - *started.lock().unwrap()).as_secs_f64();
        assert!(late > 0.0 && late < 0.9, "{late}");
        assert!((heard - (1.0 - late)).abs() < 0.03, "{heard} {late}");
        // The sound is as long as the picture and nothing else is left over.
        assert!((samples.len() as f32 / 96_000.0 - secs).abs() < 0.1);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn keeps_the_picture_when_there_is_no_sound() {
        for (broken, says) in [(true, "no sound here"), (false, "CS2 played no sound")] {
            let Some((_dir, out, _, notes)) = record_with(Beep {
                after: 0.0,
                started: Arc::default(),
                broken,
            }) else {
                return;
            };
            assert!(notes.len() == 1 && notes[0].contains(says), "{notes:?}");
            let (has, _, secs) = sound_of(&out);
            assert!(!has && secs > 0.5);
        }
    }

    #[test]
    fn says_why_when_ffmpeg_fails_at_once() {
        if !crate::tools::command("ffmpeg")
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let s = CaptureSettings {
            input: ["-f", "lavfi", "-i", "nosuchfilter"]
                .map(String::from)
                .to_vec(),
            ..Default::default()
        };
        let mut r = FfmpegRecorder::new("ffmpeg".into(), s, dir.path().to_path_buf(), true);
        let err = r.start("a.mp4").unwrap_err().to_string();
        assert!(err.contains("stopped at once"), "{err}");
    }
}
