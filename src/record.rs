//! Driving CS2 to film the moments. A demo is match data, not video, so the
//! clips come from CS2 playing the demo while the app records the screen:
//! console commands go over CS2's network console (launch option
//! `-netconport 2121`) and [`crate::capture`] records each view with ffmpeg.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::capture::FfmpegRecorder;
use crate::config::Settings;
use crate::cs2::{MENU_UP, connect_or_launch};
use crate::fetch::net::UreqHttp;
use crate::finish::{FinishSettings, Recorded, RecordedClip, RecordedPov, finish_all};
use crate::plan::{PovRecording, RecordingPlan};
use crate::tools::find_or_fetch;

pub trait Console {
    fn send(&mut self, line: &str) -> Result<()>;

    /// Ask CS2 which demo tick it is on, waiting up to `wait` for the
    /// answer. `None` when the console cannot tell.
    fn demo_tick(&mut self, _wait: Duration) -> Option<u32> {
        None
    }

    /// How many lines CS2 has printed so far, to read on from there with
    /// [`Console::since`].
    fn mark(&self) -> usize {
        0
    }

    /// Everything CS2 printed after `mark`.
    fn since(&self, _mark: usize) -> Vec<String> {
        Vec::new()
    }

    /// Whether CS2 has hung up.
    fn closed(&self) -> bool {
        false
    }

    /// Whether anything has come back over this console yet.
    fn heard_back(&self) -> bool {
        false
    }
}

/// Prints commands instead of sending them.
pub struct DryRun;

impl Console for DryRun {
    fn send(&mut self, line: &str) -> Result<()> {
        println!("> {line}");
        Ok(())
    }
}

/// CS2's network console: commands go in, and everything CS2 prints comes
/// back, which is how the app finds out which tick the demo is on.
pub struct Netcon {
    stream: TcpStream,
    output: Arc<Mutex<Heard>>,
}

#[derive(Default)]
struct Heard {
    lines: Vec<String>,
    /// Lines already dropped from the front of `lines`.
    dropped: usize,
    any: bool,
    closed: bool,
    transcript: Option<std::fs::File>,
    /// When the transcript was started.
    since: Option<Instant>,
}

/// Writes the app's own lines into the transcript, between what CS2 said.
pub struct Notes(Arc<Mutex<Heard>>);

impl Notes {
    pub fn write(&self, line: &str) {
        let mut h = self.0.lock().unwrap();
        let at = h.since.map_or(0.0, |t| t.elapsed().as_secs_f32());
        if let Some(f) = &mut h.transcript {
            let _ = writeln!(f, "# {at:.1} s: {line}");
        }
    }
}

impl Netcon {
    pub fn connect(addr: &str) -> Result<Netcon> {
        let stream = TcpStream::connect(addr)
            .map_err(|_| anyhow::anyhow!("CS2 is not answering at {addr}"))?;
        // A CS2 that hangs stops reading; sending must not hang with it.
        let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
        let output = Arc::new(Mutex::new(Heard::default()));
        if let Ok(read) = stream.try_clone() {
            let output = output.clone();
            std::thread::spawn(move || {
                let mut r = BufReader::new(read);
                let mut buf = Vec::new();
                while let Ok(n) = r.read_until(b'\n', &mut buf) {
                    if n == 0 {
                        break;
                    }
                    let line = String::from_utf8_lossy(&buf).trim_end().to_string();
                    buf.clear();
                    let mut h = output.lock().unwrap();
                    h.any = true;
                    if let Some(f) = &mut h.transcript {
                        let _ = writeln!(f, "< {line}");
                    }
                    if h.lines.len() > 4000 {
                        h.lines.drain(..2000);
                        h.dropped += 2000;
                    }
                    h.lines.push(line);
                }
                output.lock().unwrap().closed = true;
            });
        }
        Ok(Netcon { stream, output })
    }

    /// Keep a copy of everything sent and heard in `path`, to see later what
    /// CS2 did. Starts with what CS2 has printed up to now.
    pub fn transcript_to(&mut self, path: &Path) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut h = self.output.lock().unwrap();
        let mut file = std::fs::File::create(path).ok();
        if let Some(f) = &mut file {
            for line in &h.lines {
                let _ = writeln!(f, "< {line}");
            }
        }
        h.transcript = file;
        h.since = Some(Instant::now());
    }

    /// For the app's own lines in the transcript.
    pub fn notes(&self) -> Notes {
        Notes(self.output.clone())
    }
}

impl Drop for Netcon {
    fn drop(&mut self) {
        // The reader thread holds a copy of the socket; shut it down so CS2
        // sees the app leave and the thread ends.
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }
}

impl Console for Netcon {
    fn send(&mut self, line: &str) -> Result<()> {
        if let Some(f) = &mut self.output.lock().unwrap().transcript {
            let _ = writeln!(f, "> {line}");
        }
        let line = format!("{line}\n");
        let sent = self.stream.write_all(line.as_bytes());
        sent.and_then(|()| self.stream.flush())
            .context(CLOSED)
            .map_err(|e| anyhow::anyhow!("{e}"))
    }

    fn demo_tick(&mut self, wait: Duration) -> Option<u32> {
        let mark = self.mark();
        // Not `demo_info`: it prints the file header, which has the match's
        // first tick in it, and does so while the demo is still loading.
        self.send("demo_marktick").ok()?;
        let end = Instant::now() + wait;
        loop {
            sleep(Duration::from_millis(100));
            let lines = self.since(mark);
            let found = lines.iter().find_map(|l| tick_in(l));
            if found.is_some() || left_demo(&lines) || Instant::now() >= end {
                return found;
            }
        }
    }

    fn heard_back(&self) -> bool {
        self.output.lock().unwrap().any
    }

    fn mark(&self) -> usize {
        let h = self.output.lock().unwrap();
        h.dropped + h.lines.len()
    }

    fn since(&self, mark: usize) -> Vec<String> {
        let h = self.output.lock().unwrap();
        let from = mark.saturating_sub(h.dropped).min(h.lines.len());
        h.lines[from..].to_vec()
    }

    fn closed(&self) -> bool {
        self.output.lock().unwrap().closed
    }
}

/// The number right after `label` in `line`.
fn number_after(line: &str, label: &str) -> Option<u32> {
    let rest = &line[line.find(label)? + label.len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

/// The current tick, from `Marked tick 39262 in 'a.dem'` or
/// `Currently playing 5574 of 160517 ticks`. No other line counts: the file
/// header also has ticks in it, and they say nothing about where the demo is.
pub fn tick_in(line: &str) -> Option<u32> {
    number_after(line, "Marked tick ").or_else(|| number_after(line, "Currently playing "))
}

/// What CS2 prints when a demo has loaded. A pause or a jump before this line
/// crashes CS2 with "CopyNewEntity: invalid class index, out of range 0",
/// because it has no list of the demo's classes yet.
const DEMO_LOADED: &str = "Host activate: Playing Demo";

/// Whether `lines` say that no demo is open any more: CS2 is back in its main
/// menu, or has turned down a demo command.
fn left_demo(lines: &[String]) -> bool {
    lines
        .iter()
        .any(|l| l.contains("Not currently playing back a demo") || l.contains(MENU_UP))
}

/// How long CS2 gets to start its own jump to the first tick, which it makes
/// about three seconds after a demo has loaded.
const OWN_JUMP_WAIT: Duration = Duration::from_secs(8);

/// The jumps in `lines`: whether one is still going on, and the tick the last
/// finished one ended at. CS2 can print these at the end of another line.
fn jumps(lines: &[String]) -> (bool, Option<u32>) {
    let mut state = (false, None);
    for l in lines {
        if let Some(t) = number_after(l, "Demo Skipping finished at tick ") {
            state = (false, Some(t));
        } else if l.contains("Demo Skipping: skipping") {
            state.0 = true;
        }
    }
    state
}

const CLOSED: &str = "CS2 closed before the recording was done. Press Record to try again.";

/// An error when `lines` say that CS2 crashed, or when it has hung up.
pub(crate) fn still_there(console: &dyn Console, lines: &[String]) -> Result<()> {
    if let Some(at) = lines
        .iter()
        .find_map(|l| l.find("FATAL ERROR").map(|i| &l[i..]))
    {
        bail!("CS2 crashed ({at}). Close its error window and press Record again.");
    }
    if console.closed() {
        bail!(CLOSED);
    }
    Ok(())
}

/// Why CS2 will not play the demo, when `lines` say so.
fn refused(lines: &[String]) -> Option<&'static str> {
    lines.iter().find_map(|l| {
        if l.contains("REPLAY_INCOMPATIBLE")
            || (l.contains("etwork version") && l.contains("is incompatible"))
        {
            Some("CS2 can't play this demo: it comes from another version of the game.")
        } else if l.contains(".dem")
            && (l.contains("couldn't open file") || l.contains("doesn't exist"))
        {
            Some("CS2 could not open the demo file. Check that it is still where it was.")
        } else {
            None
        }
    })
}

/// Starts and stops the video recording around each POV.
pub trait Recorder {
    fn start(&mut self, file: &str) -> Result<()>;
    /// Stop, and say where the recording went when the recorder knows.
    fn stop(&mut self) -> Result<Option<PathBuf>>;
    /// What the player should know about the recordings since the last call.
    fn notes(&mut self) -> Vec<String> {
        Vec::new()
    }
    /// Lines about the recordings since the last call for the log only.
    fn details(&mut self) -> Vec<String> {
        Vec::new()
    }
}

/// A CS2 setting the recording changes and puts back after. CS2 saves many of
/// these when it closes, so a value left behind would show up in the player's
/// next match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Borrowed {
    pub name: &'static str,
    /// Its value while recording.
    pub value: &'static str,
    /// CS2's own default, put back when CS2 did not say what it was before.
    pub default: &'static str,
}

impl Borrowed {
    pub const fn new(name: &'static str, value: &'static str, default: &'static str) -> Borrowed {
        Borrowed {
            name,
            value,
            default,
        }
    }
}

/// The value CS2 prints for the setting `name`, as in `cl_showfps = 0` or
/// `"cl_showfps" = "0"`. Only numbers, `true` and `false` count, because it
/// is sent back to CS2 later.
fn value_in(line: &str, name: &str) -> Option<String> {
    let at = line.find(name)?;
    if line[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
        return None;
    }
    let rest = line[at + name.len()..].trim_start_matches('"').trim_start();
    let value = rest
        .strip_prefix('=')?
        .trim_start_matches([' ', '"'])
        .split([' ', '"'])
        .next()?;
    let known = matches!(value, "true" | "false") || value.parse::<f32>().is_ok_and(f32::is_finite);
    known.then(|| value.to_string())
}

/// The commands that put `settings` back to what they are now. Asks CS2 for
/// the values, and uses its defaults for any it does not give.
fn put_back(console: &mut dyn Console, settings: &[Borrowed]) -> Result<Vec<String>> {
    let mark = console.mark();
    let mut lines = Vec::new();
    if console.heard_back() && !settings.is_empty() {
        for s in settings {
            console.send(s.name)?;
        }
        let end = Instant::now() + Duration::from_secs(2);
        loop {
            lines = console.since(mark);
            let told = |s: &Borrowed| lines.iter().any(|l| value_in(l, s.name).is_some());
            if settings.iter().all(told) || Instant::now() >= end {
                break;
            }
            sleep(Duration::from_millis(50));
        }
    }
    Ok(settings
        .iter()
        .map(|s| {
            let was = lines.iter().find_map(|l| value_in(l, s.name));
            format!("{} {}", s.name, was.as_deref().unwrap_or(s.default))
        })
        .collect())
}

/// No recorder: tells you when to press your own record hotkey.
pub struct Manual;

impl Recorder for Manual {
    fn start(&mut self, file: &str) -> Result<()> {
        println!("# START recording -> {file}");
        Ok(())
    }
    fn stop(&mut self) -> Result<Option<PathBuf>> {
        println!("# STOP recording");
        Ok(None)
    }
}

pub struct RecordOptions {
    /// Seconds to wait after `playdemo` for the map to load when CS2 prints
    /// nothing over the console, so that its own word cannot be waited for.
    pub load_wait_s: f32,
    /// Seconds to wait after jumping to a tick before playing.
    pub seek_wait_s: f32,
    /// Only record these clip ranks (empty = all).
    pub ranks: Vec<usize>,
    /// Whether to actually sleep between steps (false for dry runs).
    pub real_time: bool,
    /// Move each recording here under the plan's file name.
    pub out_dir: Option<PathBuf>,
    /// Set from outside to stop before the next view.
    pub cancel: Option<Arc<AtomicBool>>,
    /// CS2 settings to change for the recording and put back after it.
    pub borrow: Vec<Borrowed>,
    /// Sent once the demo has loaded (what the HUD shows, see
    /// [`crate::capture::Hud`]).
    pub setup: Vec<String>,
    /// Sent when every view is recorded, to put CS2 back as it was.
    pub cleanup: Vec<String>,
}

/// The error a cancelled recording ends with.
pub const CANCELLED: &str = "recording stopped before it was done";

/// Walk `plans` one after another. Returns what was recorded, ready for
/// [`crate::finish`], and how it ended: views recorded before something went
/// wrong are still there.
pub fn run_all(
    plans: &[RecordingPlan],
    console: &mut dyn Console,
    recorder: &mut dyn Recorder,
    opts: &RecordOptions,
    log: &mut dyn FnMut(&str),
) -> (Vec<RecordedClip>, Result<()>) {
    let mut done = Vec::new();
    for p in plans {
        if let Err(e) = run(p, console, recorder, opts, &mut done, log) {
            return (done, Err(e));
        }
    }
    (done, Ok(()))
}

/// Walk the plan: send console commands for each POV and record it. Every
/// clip goes to `done`, also one that has only some of its views when the
/// recording is stopped or goes wrong. CS2's settings are put back then too.
pub fn run(
    plan: &RecordingPlan,
    console: &mut dyn Console,
    recorder: &mut dyn Recorder,
    opts: &RecordOptions,
    done: &mut Vec<RecordedClip>,
    log: &mut dyn FnMut(&str),
) -> Result<()> {
    let before = put_back(console, &opts.borrow)?;
    let result = film(plan, console, recorder, opts, done, log);
    for line in opts.cleanup.iter().chain(&before) {
        let sent = console.send(line);
        if result.is_ok() {
            sent?;
        }
    }
    result
}

fn wait(opts: &RecordOptions, s: f32) {
    if opts.real_time && s > 0.0 {
        sleep(Duration::from_secs_f32(s));
    }
}

fn film(
    plan: &RecordingPlan,
    console: &mut dyn Console,
    recorder: &mut dyn Recorder,
    opts: &RecordOptions,
    done: &mut Vec<RecordedClip>,
    log: &mut dyn FnMut(&str),
) -> Result<()> {
    let mut demo = open_demo(plan, console, opts, log)?;
    for clip in plan
        .clips
        .iter()
        .filter(|c| opts.ranks.is_empty() || opts.ranks.contains(&c.rank))
    {
        log(&format!(
            "# clip {} ({}), score {}",
            clip.id, clip.summary, clip.score
        ));
        let mut povs = Vec::new();
        let result: Result<()> = clip.povs.iter().try_for_each(|pov| {
            let (view, ended) = film_view(plan, pov, &mut demo, console, recorder, opts, log)?;
            povs.push(view);
            ended
        });
        if result.is_ok() || !povs.is_empty() {
            done.push(RecordedClip {
                id: clip.id.clone(),
                score: clip.score,
                attacker: clip.attacker.clone(),
                title: if clip.title.is_empty() {
                    clip.summary.clone()
                } else {
                    clip.title.clone()
                },
                tick_rate: plan.tick_rate,
                povs,
                beats: clip.beats.clone(),
            });
        }
        result?;
    }
    Ok(())
}

/// The demo that is open in CS2.
struct OpenDemo {
    /// Whether CS2 says over the console which tick it is on.
    ticks: bool,
    /// How much CS2 had printed when the demo was ready.
    mark: usize,
    /// The tick the last view ended at.
    at_tick: u32,
}

/// Load the plan's demo and set CS2 up for filming.
fn open_demo(
    plan: &RecordingPlan,
    console: &mut dyn Console,
    opts: &RecordOptions,
    log: &mut dyn FnMut(&str),
) -> Result<OpenDemo> {
    // Once before the demo, so that its playback bar never comes up, and once
    // after, in case loading the demo sets any of them again.
    let quiet: Vec<String> = opts
        .borrow
        .iter()
        .map(|b| format!("{} {}", b.name, b.value))
        .collect();
    for line in &quiet {
        console.send(line)?;
    }
    let loading = console.mark();
    for line in &plan.load_console {
        console.send(line)?;
    }
    let ticks = opts.real_time && wait_for_demo(console, loading, opts.load_wait_s, log)?;
    if !ticks {
        wait(opts, opts.load_wait_s);
    }
    for line in quiet.iter().chain(&opts.setup) {
        console.send(line)?;
    }
    Ok(OpenDemo {
        ticks,
        mark: console.mark(),
        at_tick: 0,
    })
}

/// The longest a view is recorded, whatever the plan says. Longer than any
/// clip the app plans; a plan from an older version can ask for more.
const LONGEST_VIEW_S: f32 = 180.0;

/// Take CS2 to `pov` and record it. When something goes wrong while the view
/// plays, the part up to there comes back with what went wrong.
fn film_view(
    plan: &RecordingPlan,
    pov: &PovRecording,
    demo: &mut OpenDemo,
    console: &mut dyn Console,
    recorder: &mut dyn Recorder,
    opts: &RecordOptions,
    log: &mut dyn FnMut(&str),
) -> Result<(RecordedPov, Result<()>)> {
    if opts
        .cancel
        .as_ref()
        .is_some_and(|c| c.load(Ordering::Relaxed))
    {
        bail!(CANCELLED);
    }
    let (play_at, after) = split_console(&pov.console);
    // The camera comes after the jump: CS2 can forget a player picked
    // while it is still jumping.
    let (jump, camera) = split_after_jump(play_at);
    if demo.ticks {
        jump_to(plan, pov.goto_tick, jump, demo, console, opts, log)?;
    } else {
        for line in jump {
            console.send(line)?;
        }
        // No way to ask CS2 where it is: give a long jump more time,
        // since CS2 plays through the demo to get there.
        let far = pov.goto_tick.abs_diff(demo.at_tick) as f32 / plan.tick_rate.max(1.0);
        wait(opts, (far / 20.0).min(15.0));
    }
    for line in camera {
        console.send(line)?;
    }
    wait(opts, opts.seek_wait_s);
    demo.at_tick = pov.end_tick;
    let seconds = pov.seconds.min(LONGEST_VIEW_S);
    log(&format!("recording {} ({seconds:.1} s)", pov.file));
    if seconds < pov.seconds {
        log(&format!(
            "The plan has {:.0} s for this view; it stops after {seconds:.0} s. Analyse the demo again.",
            pov.seconds
        ));
    }
    recorder.start(&pov.file)?;
    let filmed = (|| -> Result<()> {
        let mark = console.mark();
        for line in after.iter().take(1) {
            console.send(line)?;
        }
        if opts.real_time {
            let left = play_for(console, mark, seconds)?;
            if left > 0.0 {
                log(&format!(
                    "The demo ended {left:.1} s before the clip did; the clip stops there"
                ));
            }
        }
        for line in after.iter().skip(1) {
            console.send(line)?;
        }
        Ok(())
    })();
    // Also when CS2 is gone, so that the view up to there is a whole file.
    let raw = recorder.stop();
    for line in recorder.details().iter().chain(&recorder.notes()) {
        log(line);
    }
    let raw = match raw {
        Ok(raw) => raw,
        // What went wrong first says more.
        Err(e) => return Err(filmed.err().unwrap_or(e)),
    };
    let file = match (raw, &opts.out_dir) {
        (Some(raw), Some(dir)) => {
            if opts.real_time {
                wait_until_written(&raw);
            }
            let name = named_like(&pov.file, &raw);
            move_file(&raw, &dir.join(&name))?;
            name
        }
        (Some(raw), None) => raw.to_string_lossy().into_owned(),
        (None, _) => pov.file.clone(),
    };
    let view = RecordedPov {
        role: pov.role,
        name: pov.name.clone(),
        file,
        goto_tick: pov.goto_tick,
        has_audio: false,
    };
    Ok((view, filmed))
}

/// Let the demo play for `seconds`, or until CS2 says that it is over.
/// Returns how many seconds were left then. `mark` is from before the demo
/// was set playing.
fn play_for(console: &mut dyn Console, mut mark: usize, seconds: f32) -> Result<f32> {
    let end = Instant::now() + Duration::from_secs_f32(seconds.max(0.0));
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(0.0);
        }
        sleep(left.min(Duration::from_millis(100)));
        let lines = console.since(mark);
        still_there(console, &lines)?;
        if left_demo(&lines) || lines.iter().any(|l| l.contains("Demo playback finished")) {
            mark = console.mark();
            if console.demo_tick(Duration::from_secs(1)).is_none() {
                return Ok(left.as_secs_f32());
            }
        }
    }
}

/// Send `jump` and wait until CS2 is at `goto`. A demo that has played to its
/// end is not open any more, or can't be jumped in; it is opened once more.
fn jump_to(
    plan: &RecordingPlan,
    goto: u32,
    jump: &[String],
    demo: &mut OpenDemo,
    console: &mut dyn Console,
    opts: &RecordOptions,
    log: &mut dyn FnMut(&str),
) -> Result<()> {
    let mut there = !left_demo(&console.since(demo.mark))
        || console.demo_tick(Duration::from_secs(1)).is_some();
    for again in [false, true] {
        if !there {
            log("The demo is over in CS2; opening it again");
            wait_for_menu_after_demo(console, demo.mark)?;
            *demo = open_demo(plan, console, opts, log)?;
        }
        let jumping = console.mark();
        for line in jump {
            console.send(line)?;
        }
        there = settle_at(console, jumping, goto, plan.tick_rate, log)?;
        if there {
            return Ok(());
        }
        if again {
            break;
        }
    }
    bail!(
        "CS2 did not get to the moment at tick {goto}, not even after the demo was opened again. \
         Press Record to try once more."
    )
}

/// When CS2 has left the demo, let its main menu come up before the next
/// `playdemo`: one sent during the change can get lost.
fn wait_for_menu_after_demo(console: &mut dyn Console, mark: usize) -> Result<()> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        let lines = console.since(mark);
        still_there(console, &lines)?;
        if !left_demo(&lines) {
            // Still in the demo, at its end.
            return Ok(());
        }
        if lines.iter().any(|l| l.contains(MENU_UP)) {
            sleep(Duration::from_secs(2));
            return Ok(());
        }
        sleep(Duration::from_millis(100));
    }
    Ok(())
}

/// After `playdemo`: wait until CS2 says that the demo has loaded, then let it
/// make its own jump to the first tick. `mark` is from before `playdemo`, so
/// that an earlier demo does not count. Returns whether CS2 prints anything
/// over this console; when it does not, the caller waits `load_wait_s`.
fn wait_for_demo(
    console: &mut dyn Console,
    mark: usize,
    load_wait_s: f32,
    log: &mut dyn FnMut(&str),
) -> Result<bool> {
    let start = Instant::now();
    let limit = Duration::from_secs_f32(load_wait_s.max(0.0)) + Duration::from_secs(180);
    let mut said = false;
    let loaded = loop {
        let lines = console.since(mark);
        still_there(console, &lines)?;
        if let Some(why) = refused(&lines) {
            bail!(why);
        }
        if let Some(i) = lines.iter().position(|l| l.contains(DEMO_LOADED)) {
            break mark + i + 1;
        }
        let waited = start.elapsed();
        if !console.heard_back() && waited >= Duration::from_secs(5) {
            return Ok(false);
        }
        if waited >= limit {
            bail!(
                "CS2 did not load the demo within {} s. If it shows an error window, close it \
                 and press Record again.",
                limit.as_secs()
            );
        }
        if !said && waited >= Duration::from_secs(10) {
            log("Waiting for CS2 to load the demo");
            said = true;
        }
        sleep(Duration::from_millis(100));
    };
    log("The demo has loaded");
    // FACEIT demos start paused on their first tick, and CS2 can crash when
    // its own jump goes back from there. In a playing demo it is safe.
    console.send("demo_resume")?;
    let start = Instant::now();
    loop {
        let lines = console.since(loaded);
        still_there(console, &lines)?;
        match jumps(&lines) {
            (false, Some(_)) => break,
            (false, None) if start.elapsed() >= OWN_JUMP_WAIT => break,
            _ if start.elapsed() >= JUMP_LIMIT => break,
            _ => sleep(Duration::from_millis(100)),
        }
    }
    // Let the first frames draw before the app's own jump.
    sleep(Duration::from_secs(1));
    Ok(true)
}

/// The longest CS2's own jump to the first tick can take.
const JUMP_LIMIT: Duration = Duration::from_secs(180);

/// The longest a jump to a view can take, and how long CS2 gets to be at the
/// right tick when no jump is going on. Short in the tests.
const VIEW_JUMP_LIMIT: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 90 });
const SETTLE_LIMIT: Duration = Duration::from_secs(if cfg!(test) { 10 } else { 45 });

/// After `demo_gototick`: wait until CS2 is on (or just before) `goto`. CS2
/// says when a jump is done, and a second jump during the first can crash it,
/// so nothing is sent while one is going on. A paused jump can stop short of
/// the tick; then the demo plays up to it and pauses again. `mark` is from
/// before the jump was sent. Returns false when CS2 will not get there: no
/// demo is open any more, or the jump never ends.
fn settle_at(
    console: &mut dyn Console,
    mut mark: usize,
    goto: u32,
    tick_rate: f32,
    log: &mut dyn FnMut(&str),
) -> Result<bool> {
    let rate = tick_rate.max(1.0);
    let near = (rate * 0.5) as u32;
    let start = Instant::now();
    let mut deadline = start + SETTLE_LIMIT;
    let mut last = None;
    let mut same = 0;
    let mut said = false;
    loop {
        let lines = console.since(mark);
        still_there(console, &lines)?;
        if left_demo(&lines) {
            return Ok(false);
        }
        if !said && start.elapsed() >= Duration::from_secs(10) {
            log("Waiting for CS2 to get to the moment");
            said = true;
        }
        let (jumping, landed) = jumps(&lines);
        if jumping && start.elapsed() < VIEW_JUMP_LIMIT {
            deadline = Instant::now() + SETTLE_LIMIT;
            sleep(Duration::from_millis(100));
            continue;
        }
        if landed.is_some_and(|t| t.abs_diff(goto) <= near) {
            return Ok(true);
        }
        let tick = console.demo_tick(Duration::from_secs(1));
        if jumping && tick.is_none_or(|t| t.abs_diff(goto) > near) {
            log(&format!("CS2 never finished the jump to tick {goto}"));
            return Ok(false);
        }
        if let Some(t) = tick {
            if t.abs_diff(goto) <= near {
                return Ok(true);
            }
            same = if last == Some(t) { same + 1 } else { 0 };
            last = Some(t);
            if same >= 2 && t < goto {
                // Stopped short: play up to the tick.
                console.send("demo_resume")?;
                let mut there = false;
                while !there && Instant::now() < deadline {
                    let lines = console.since(mark);
                    still_there(console, &lines)?;
                    if left_demo(&lines) {
                        return Ok(false);
                    }
                    there = console
                        .demo_tick(Duration::from_secs(1))
                        .is_some_and(|t| t + near >= goto);
                    sleep(Duration::from_millis(50));
                }
                console.send("demo_pause")?;
                return Ok(there);
            }
            if same >= 2 && t > goto {
                log(&format!("CS2 is at tick {t}, past {goto}; jumping again"));
                mark = console.mark();
                console.send(&format!("demo_gototick {goto}"))?;
                same = 0;
            }
        }
        if Instant::now() >= deadline {
            if console.heard_back() && console.since(mark).is_empty() {
                bail!(
                    "CS2 stopped answering. If it shows an error window, close it and press \
                     Record again."
                );
            }
            // A few seconds off still shows the moment. Further away the
            // recording would show something else.
            let close = last.is_some_and(|t| t.abs_diff(goto) as f32 <= rate * 5.0);
            log(&format!(
                "CS2 did not reach tick {goto} (last seen {}){}",
                last.map(|t| t.to_string())
                    .unwrap_or_else(|| "nothing".into()),
                if close { "; recording anyway" } else { "" }
            ));
            return Ok(close);
        }
        sleep(Duration::from_millis(250));
    }
}

/// The videos of a recording.
#[derive(Debug, Default)]
pub struct Made {
    pub files: Vec<PathBuf>,
    /// What was wrong with their sound, if anything.
    pub sound_problem: Option<String>,
}

impl Made {
    /// One line for the player.
    pub fn sentence(&self) -> String {
        let made = match self.files.len() {
            1 => "Made 1 video. It is on My clips.".to_string(),
            n => format!("Made {n} videos. They are on My clips."),
        };
        match &self.sound_problem {
            Some(p) => format!("{made} {p}"),
            None => made,
        }
    }
}

/// Play each moment in CS2, record the screen and make the finished videos:
/// what the app's Record buttons run. `plans` share one output folder;
/// `montage` joins them. ffmpeg is fetched into `app_dir` on first use.
#[allow(clippy::too_many_arguments)]
pub fn record_and_finish(
    plans: &[RecordingPlan],
    montage: bool,
    out: &Path,
    cs2_console: &str,
    settings: &Settings,
    app_dir: &Path,
    cancel: Option<Arc<AtomicBool>>,
    log: &mut dyn FnMut(&str),
) -> Result<Made> {
    let tools = find_or_fetch(
        app_dir,
        &settings.finish.ffmpeg,
        settings.capture.needs_filter(),
        &UreqHttp::default(),
        log,
    )?;
    let opts = RecordOptions {
        load_wait_s: settings.capture.load_wait_s,
        seek_wait_s: settings.capture.seek_wait_s,
        ranks: Vec::new(),
        real_time: true,
        out_dir: Some(out.to_path_buf()),
        cancel,
        borrow: settings.capture.hud.borrow(),
        setup: settings.capture.hud.setup(),
        cleanup: crate::capture::Hud::restore(),
    };
    let mut rec = FfmpegRecorder::new(
        tools.ffmpeg.clone(),
        settings.capture.clone(),
        out.to_path_buf(),
        true,
    );
    let mut cs2 = connect_or_launch(cs2_console, Duration::from_secs(180), log)?;
    cs2.con.transcript_to(&out.join("cs2-console.log"));
    let notes = cs2.con.notes();
    let log = &mut |line: &str| {
        notes.write(line);
        log(line);
    };
    if cs2.launched {
        rec.film_cs2(cs2.pid, log);
    }
    log("Loading the demo in CS2");
    let (clips, result) = run_all(plans, &mut cs2.con, &mut rec, &opts, log);
    if let Err(e) = &result {
        log(&format!("{e:#}"));
    }
    if let Some(line) = rec.done() {
        notes.write(&line);
    }
    cs2.close(log);
    let mut failed = result.err();
    if let Some(e) = failed.take_if(|e| clips.is_empty() || e.to_string() == CANCELLED) {
        return Err(e);
    }
    Recorded { clips, montage }.save(out)?;
    let finish = FinishSettings {
        ffmpeg: tools.ffmpeg.to_string_lossy().into_owned(),
        ffprobe: tools.ffprobe.to_string_lossy().into_owned(),
        ..settings.finish.clone()
    };
    let made = finish_all(out, &finish, log);
    let sound_problem = rec.sound_problem().map(String::from);
    match (failed, made) {
        (None, made) => Ok(Made {
            files: made?,
            sound_problem,
        }),
        // The views from before it went wrong are worth keeping.
        (Some(e), Ok(made)) if !made.is_empty() => {
            let why = format!("{e:#}");
            bail!(
                "{}. What was recorded before that is on My clips.{}",
                why.trim_end_matches('.'),
                sound_problem.map(|p| format!(" {p}")).unwrap_or_default()
            )
        }
        (Some(e), _) => Err(e),
    }
}

/// The plan's file name with the extension of the recording (mkv, mp4...).
fn named_like(planned: &str, raw: &Path) -> String {
    let stem = Path::new(planned)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| planned.to_string());
    match raw.extension() {
        Some(ext) => format!("{stem}.{}", ext.to_string_lossy()),
        None => stem,
    }
}

/// A recorder can return before the file is closed. Wait until its size stops
/// changing, for up to ten seconds.
fn wait_until_written(path: &Path) {
    let size = || std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let mut last = size();
    for _ in 0..20 {
        sleep(Duration::from_millis(500));
        let now = size();
        if now > 0 && now == last {
            return;
        }
        last = now;
    }
}

fn move_file(from: &Path, to: &Path) -> Result<()> {
    if from == to {
        return Ok(());
    }
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    // Another drive: copy, then remove.
    std::fs::copy(from, to)
        .with_context(|| format!("copying {} to {}", from.display(), to.display()))?;
    let _ = std::fs::remove_file(from);
    Ok(())
}

/// Split a POV's command list at the play command (`demo_resume`).
fn split_console(lines: &[String]) -> (&[String], &[String]) {
    let idx = lines
        .iter()
        .position(|l| l.trim_start().starts_with("demo_resume"))
        .unwrap_or(lines.len());
    lines.split_at(idx)
}

/// Split the commands before the play command right after the jump.
fn split_after_jump(lines: &[String]) -> (&[String], &[String]) {
    let end = lines
        .iter()
        .position(|l| l.trim_start().starts_with("demo_goto"))
        .map_or(lines.len(), |i| i + 1);
    lines.split_at(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_at_resume() {
        let l: Vec<String> = ["demo_pause", "demo_gototick 5", "demo_resume", "demo_pause"]
            .map(String::from)
            .to_vec();
        let (a, b) = split_console(&l);
        assert_eq!(a.len(), 2);
        assert_eq!(b[0], "demo_resume");
    }

    #[test]
    fn keeps_the_recording_extension() {
        assert_eq!(
            named_like(
                "01_r3_a_killer_a.mp4",
                Path::new("/v/2026-12-21 20-01-02.mkv")
            ),
            "01_r3_a_killer_a.mkv"
        );
    }

    /// Writes a small file per view, in a folder of its own, like a
    /// recorder that saves elsewhere.
    struct FakeRecorder {
        dir: PathBuf,
        log: Vec<String>,
        n: usize,
    }

    impl Recorder for FakeRecorder {
        fn start(&mut self, file: &str) -> Result<()> {
            self.log.push(format!("start {file}"));
            Ok(())
        }
        fn stop(&mut self) -> Result<Option<PathBuf>> {
            self.log.push("stop".into());
            self.n += 1;
            let p = self.dir.join(format!("raw_{}.mkv", self.n));
            std::fs::write(&p, b"video")?;
            Ok(Some(p))
        }
    }

    struct Log(Vec<String>);
    impl Console for Log {
        fn send(&mut self, line: &str) -> Result<()> {
            self.0.push(line.to_string());
            Ok(())
        }
    }

    #[test]
    fn reads_the_current_tick() {
        assert_eq!(tick_in("Marked tick 39262 in 'a.dem'"), Some(39262));
        assert_eq!(
            tick_in("  Currently playing 5574 of 160517 ticks. Minutes:41.80 File:a.dem"),
            Some(5574)
        );
        // Lines of the file header that demo_info prints.
        assert_eq!(tick_in("server_start_tick: 4121"), None);
        assert_eq!(tick_in("playback_ticks: 160517"), None);
        assert_eq!(tick_in("playing demo from 'a.dem'"), None);
    }

    #[test]
    fn follows_jumps_in_the_console() {
        let start = "Demo Skipping: skipping to demo tick 0 (game tick 4121)".to_string();
        let end = "Missing file ''Demo Skipping finished at tick 0".to_string();
        assert_eq!(jumps(&[]), (false, None));
        assert_eq!(jumps(std::slice::from_ref(&start)), (true, None));
        assert_eq!(jumps(&[start.clone(), end.clone()]), (false, Some(0)));
        assert_eq!(jumps(&[start.clone(), end, start]), (true, Some(0)));
    }

    #[test]
    fn picks_the_player_after_the_jump() {
        let l: Vec<String> = ["demo_pause", "demo_gototick 5", "spec_player \"ann\""]
            .map(String::from)
            .to_vec();
        let (jump, camera) = split_after_jump(&l);
        assert_eq!(jump.len(), 2);
        assert_eq!(camera, ["spec_player \"ann\""]);
    }

    #[test]
    fn says_why_cs2_refuses_a_demo() {
        let says = |l: &str| refused(&[l.to_string()]);
        assert!(says("Disconnect: NETWORK_DISCONNECT_REPLAY_INCOMPATIBLE").is_some());
        assert!(says("CDemoFile::Open: couldn't open file a.dem for reading.").is_some());
        // CS2 prints this one on every start.
        assert_eq!(says("couldn't open file ServerConfig.vdf"), None);
    }

    #[test]
    fn reads_the_value_of_a_setting() {
        let v = |l: &str| value_in(l, "cl_showfps");
        assert_eq!(v("cl_showfps = 2").as_deref(), Some("2"));
        assert_eq!(
            v("[Console] cl_showfps = 0 ( def. 0 )").as_deref(),
            Some("0")
        );
        assert_eq!(
            v("\"cl_showfps\" = \"true\" client").as_deref(),
            Some("true")
        );
        // An echo, another setting, and something that is no plain value.
        assert_eq!(v("] cl_showfps"), None);
        assert_eq!(v("old_cl_showfps = 1"), None);
        assert_eq!(v("cl_showfps_log = 1"), None);
        assert_eq!(v("cl_showfps = 1;quit"), None);
    }

    /// A console that knows two settings and stops working at the demo.
    struct Settled(Vec<String>);
    impl Console for Settled {
        fn send(&mut self, line: &str) -> Result<()> {
            self.0.push(line.to_string());
            if line.starts_with("playdemo") {
                bail!("no demo today");
            }
            Ok(())
        }
        fn heard_back(&self) -> bool {
            true
        }
        fn since(&self, _mark: usize) -> Vec<String> {
            vec!["a_setting = 7".into(), "b_setting = false".into()]
        }
    }

    #[test]
    fn puts_the_players_settings_back_after_a_failure() {
        let opts = RecordOptions {
            load_wait_s: 0.0,
            seek_wait_s: 0.0,
            ranks: vec![],
            real_time: false,
            out_dir: None,
            cancel: None,
            borrow: vec![
                Borrowed::new("a_setting", "0", "1"),
                Borrowed::new("b_setting", "0", "true"),
            ],
            setup: vec![],
            cleanup: vec!["cl_drawhud 1".into()],
        };
        let mut con = Settled(Vec::new());
        let (none, e) = run_all(&[short_plan()], &mut con, &mut Manual, &opts, &mut |_| {});
        assert!(none.is_empty());
        let e = e.unwrap_err();
        assert_eq!(e.to_string(), "no demo today");
        assert_eq!(
            con.0,
            [
                "a_setting",
                "b_setting",
                "a_setting 0",
                "b_setting 0",
                "playdemo \"a.dem\"",
                "cl_drawhud 1",
                "a_setting 7",
                "b_setting false",
            ]
        );
        // One that CS2 does not answer for goes to its default.
        let b = [Borrowed::new("c_setting", "0", "3")];
        assert_eq!(put_back(&mut con, &b).unwrap(), ["c_setting 3"]);
    }

    /// A CS2 stand-in: a paused jump lands `short` ticks before the target,
    /// and every tick question moves a playing demo on by `step` ticks.
    struct FakeCs2 {
        tick: u32,
        playing: bool,
        short: u32,
        step: u32,
        answers: bool,
        sent: Vec<String>,
    }

    impl Console for FakeCs2 {
        fn send(&mut self, line: &str) -> Result<()> {
            self.sent.push(line.to_string());
            if let Some(t) = line.strip_prefix("demo_gototick ") {
                self.tick = t.trim().parse::<u32>().unwrap().saturating_sub(self.short);
            }
            match line {
                "demo_resume" => self.playing = true,
                "demo_pause" => self.playing = false,
                _ => {}
            }
            Ok(())
        }
        fn demo_tick(&mut self, _wait: Duration) -> Option<u32> {
            if !self.answers {
                return None;
            }
            if self.playing {
                self.tick += self.step;
            }
            Some(self.tick)
        }
        fn heard_back(&self) -> bool {
            self.answers
        }
    }

    fn fake(short: u32) -> FakeCs2 {
        FakeCs2 {
            tick: 0,
            playing: true,
            short,
            step: 32,
            answers: true,
            sent: Vec::new(),
        }
    }

    #[test]
    fn a_jump_that_lands_on_the_tick_is_left_alone() {
        let mut c = fake(0);
        c.send("demo_pause").unwrap();
        c.send("demo_gototick 5000").unwrap();
        assert!(settle_at(&mut c, 0, 5000, 64.0, &mut |_| {}).unwrap());
        assert_eq!(c.tick, 5000);
        assert!(!c.sent.contains(&"demo_resume".to_string()));
    }

    #[test]
    fn a_jump_that_stops_short_plays_up_to_the_tick() {
        let mut c = fake(3000);
        c.send("demo_pause").unwrap();
        c.send("demo_gototick 5000").unwrap();
        let mut log = Vec::new();
        assert!(settle_at(&mut c, 0, 5000, 64.0, &mut |l| log.push(l.to_string())).unwrap());
        assert!(c.tick + 32 >= 5000 && c.tick <= 5032, "at {}", c.tick);
        assert!(!c.playing, "paused again before recording");
        assert_eq!(c.sent.last().unwrap(), "demo_pause");
    }

    #[test]
    fn gives_up_quickly_on_a_console_that_never_prints() {
        let mut silent = fake(0);
        silent.answers = false;
        let t = Instant::now();
        assert!(!wait_for_demo(&mut silent, 0, 0.0, &mut |_| {}).unwrap());
        assert!(t.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn records_each_pov_and_names_the_files() {
        use crate::detect::PovRole;
        use crate::plan::{ClipPlan, PovRecording};
        let raw = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let pov = |role, name: &str, tick| PovRecording {
            file: format!("01_r2_ann_500_{name}.mp4"),
            role,
            name: name.into(),
            steamid: 1,
            goto_tick: tick,
            start_tick: tick + 64,
            end_tick: tick + 320,
            seconds: 0.1,
            console: vec![
                "demo_pause".into(),
                format!("demo_gototick {tick}"),
                "demo_resume".into(),
                "demo_pause".into(),
            ],
        };
        let plan = RecordingPlan {
            demo: "C:/demos/a.dem".into(),
            map: "de_mirage".into(),
            tick_rate: 64.0,
            load_console: vec!["playdemo a".into()],
            clips: vec![ClipPlan {
                id: "01_r2_ann_500".into(),
                rank: 1,
                score: 91.0,
                round: Some(2),
                attacker: "ann".into(),
                kinds: vec![],
                title: "3K · peek".into(),
                summary: "ann: 3K · peek".into(),
                povs: vec![
                    pov(PovRole::Killer, "ann", 400),
                    pov(PovRole::Victim, "ben", 460),
                ],
                beats: vec![],
                ffmpeg_side_by_side: None,
                ffmpeg_sequence: String::new(),
            }],
        };
        let mut con = Log(Vec::new());
        let mut rec = FakeRecorder {
            dir: raw.path().to_path_buf(),
            log: Vec::new(),
            n: 0,
        };
        let opts = RecordOptions {
            load_wait_s: 0.0,
            seek_wait_s: 0.0,
            ranks: vec![],
            real_time: false,
            out_dir: Some(out.path().to_path_buf()),
            cancel: None,
            borrow: vec![],
            setup: vec![],
            cleanup: vec![],
        };
        let (clips, result) = run_all(&[plan], &mut con, &mut rec, &opts, &mut |_| {});
        result.unwrap();
        assert_eq!(clips.len(), 1);
        let files: Vec<&str> = clips[0].povs.iter().map(|p| p.file.as_str()).collect();
        assert_eq!(files, ["01_r2_ann_500_ann.mkv", "01_r2_ann_500_ben.mkv"]);
        for f in files {
            assert!(out.path().join(f).exists());
        }
        assert_eq!(clips[0].title, "3K · peek");
        assert_eq!(clips[0].povs[1].goto_tick, 460);
        assert_eq!(
            rec.log,
            [
                "start 01_r2_ann_500_ann.mp4",
                "stop",
                "start 01_r2_ann_500_ben.mp4",
                "stop"
            ]
        );
        assert_eq!(con.0[0], "playdemo a");
        assert_eq!(con.0.iter().filter(|l| *l == "demo_resume").count(), 2);
    }

    /// How the pretend CS2 below behaves, in milliseconds.
    #[derive(Clone, Copy)]
    struct Game {
        /// From the first connection to the main menu.
        menu: u64,
        /// From `playdemo` to a loaded demo.
        load: u64,
        /// From a loaded demo to CS2's own jump to the start.
        own_skip: u64,
        /// The tick the demo ends at, and what CS2 does there.
        end: Option<(u32, AtEnd)>,
    }

    const GAME: Game = Game {
        menu: 0,
        load: 200,
        own_skip: 200,
        end: None,
    };

    /// What the pretend CS2 does when a demo has played to its end.
    #[derive(Clone, Copy, PartialEq)]
    enum AtEnd {
        /// Goes back to the main menu and takes a new `playdemo` there.
        Menu,
        /// Goes back to the menu and dies on the next `playdemo`.
        Crash,
        /// Closes, as when the player closes it.
        Close,
        /// Stays on the last tick and never finishes a jump away from it.
        Stuck,
    }

    /// A CS2 behind a real network console. It prints the lines CS2 prints,
    /// in the order it prints them, and dies like CS2 when a demo command
    /// comes before the demo's class table is there. Returns its address and
    /// every command it got.
    fn pretend_cs2(g: Game) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let sent = Arc::new(Mutex::new(Vec::new()));
        let seen = sent.clone();
        std::thread::spawn(move || {
            let (mut out, _) = listener.accept().unwrap();
            let (tx, rx) = std::sync::mpsc::channel();
            let input = out.try_clone().unwrap();
            std::thread::spawn(move || {
                for l in BufReader::new(input).lines().map_while(|l| l.ok()) {
                    let _ = tx.send(l);
                }
            });
            let ms = Duration::from_millis;
            let start = Instant::now();
            let (mut menu, mut loading) = (false, None::<Instant>);
            let (mut loaded, mut skipped) = (None::<Instant>, false);
            let mut tick = 0u32;
            // Since when the demo plays, and whether it has run out.
            let (mut playing, mut over) = (None::<Instant>, false);
            loop {
                if let Some(t) = playing {
                    tick += (t.elapsed().as_secs_f32() * 64.0) as u32;
                    playing = Some(Instant::now());
                }
                if let Some((last, then)) = g.end
                    && loaded.is_some()
                    && !over
                    && tick >= last
                {
                    (over, playing, tick) = (true, None, last);
                    if then == AtEnd::Close {
                        let _ = out.shutdown(std::net::Shutdown::Both);
                        return;
                    }
                    if then != AtEnd::Stuck {
                        loaded = None;
                        let _ = writeln!(
                            out,
                            "Demo playback finished ( 9.0 seconds, 540 render frames, 60.00 fps)."
                        );
                        let _ = writeln!(out, "Host activate: Idle (levelload)");
                    }
                }
                if !menu && start.elapsed() >= ms(g.menu) {
                    menu = true;
                    let _ = writeln!(out, "Host activate: Idle (levelload)");
                }
                if loading.is_some_and(|t| t.elapsed() >= ms(g.load)) {
                    loading = None;
                    loaded = Some(Instant::now());
                    skipped = false;
                    let _ = writeln!(out, "Host activate: Playing Demo (a.dem)");
                    let _ = writeln!(
                        out,
                        "CNetworkGameClient::ProcessClassInfo: create on client true"
                    );
                }
                if !skipped && loaded.is_some_and(|t| t.elapsed() >= ms(g.own_skip)) {
                    skipped = true;
                    tick = 0;
                    let _ = writeln!(
                        out,
                        "Demo Skipping: skipping to demo tick 0 (game tick 4121)"
                    );
                    let _ = writeln!(out, "Missing file ''Demo Skipping finished at tick 0");
                }
                let Ok(line) = rx.recv_timeout(ms(20)) else {
                    continue;
                };
                seen.lock().unwrap().push(line.clone());
                if line == "quit" {
                    return;
                }
                if over && loaded.is_none() && loading.is_none() && line.starts_with("demo_") {
                    let _ = writeln!(out, "Error - Not currently playing back a demo.");
                    continue;
                }
                let fatal = "FATAL ERROR: CopyNewEntity: invalid class index (221), out of range 0";
                if line.starts_with("playdemo") {
                    if !menu {
                        seen.lock().unwrap().push("CRASH".into());
                        let _ = writeln!(out, "{fatal}");
                        return;
                    }
                    if over && g.end.is_some_and(|e| e.1 == AtEnd::Crash) {
                        let _ = writeln!(out, "{fatal}");
                        return;
                    }
                    let _ = writeln!(out, "playing demo from 'a.dem'");
                    loading = Some(Instant::now());
                    loaded = None;
                    (over, playing, tick) = (false, None, 0);
                } else if line == "demo_info" && (loading.is_some() || loaded.is_some()) {
                    // The file header, there from the first moment on.
                    let _ = writeln!(out, "Demo contents for a.dem:");
                    let _ = writeln!(out, "server_start_tick: 4121");
                    let _ = writeln!(out, "playback_ticks: 160517");
                } else if line == "demo_marktick" && loaded.is_some() {
                    let _ = writeln!(out, "Marked tick {tick} in 'a.dem'");
                } else if line == "demo_pause" || line.starts_with("demo_gototick") {
                    if loaded.is_none() {
                        seen.lock().unwrap().push("CRASH".into());
                        let _ = writeln!(out, "{fatal}");
                        return;
                    }
                    playing = None;
                    if let Some(t) = line.strip_prefix("demo_gototick ") {
                        if over {
                            let _ = writeln!(out, "Demo Skipping: skipping to demo tick {t}");
                            continue;
                        }
                        tick = t.parse().unwrap();
                        let _ = writeln!(out, "Demo Skipping: skipping to demo tick {tick}");
                        let _ = writeln!(out, "Demo Skipping finished at tick {tick}");
                    }
                } else if line == "demo_resume" && loaded.is_some() {
                    playing = Some(Instant::now());
                }
            }
        });
        (addr, sent)
    }

    fn short_plan() -> RecordingPlan {
        use crate::detect::PovRole;
        use crate::plan::{ClipPlan, PovRecording};
        RecordingPlan {
            demo: "a.dem".into(),
            map: "de_mirage".into(),
            tick_rate: 64.0,
            load_console: vec!["playdemo \"a.dem\"".into()],
            clips: vec![ClipPlan {
                id: "01_r2_ann_500".into(),
                rank: 1,
                score: 91.0,
                round: Some(2),
                attacker: "ann".into(),
                kinds: vec![],
                title: "3K".into(),
                summary: "ann: 3K".into(),
                povs: vec![PovRecording {
                    file: "01_r2_ann_500_ann.mp4".into(),
                    role: PovRole::Killer,
                    name: "ann".into(),
                    steamid: 1,
                    goto_tick: 5000,
                    start_tick: 5064,
                    end_tick: 5320,
                    seconds: 0.1,
                    console: vec![
                        "demo_pause".into(),
                        "demo_gototick 5000".into(),
                        "spec_mode 2".into(),
                        "spec_player \"ann\"".into(),
                        "demo_resume".into(),
                        "demo_pause".into(),
                    ],
                }],
                beats: vec![],
                ffmpeg_side_by_side: None,
                ffmpeg_sequence: String::new(),
            }],
        }
    }

    /// Record `plans` one after another in the CS2 at `addr`.
    fn record_in(addr: &str, plans: &[RecordingPlan]) -> Result<usize> {
        let (views, result) = views_in(addr, plans);
        result.map(|()| views)
    }

    /// The same, with the number of views also when it goes wrong.
    fn views_in(addr: &str, plans: &[RecordingPlan]) -> (usize, Result<()>) {
        let raw = tempfile::tempdir().unwrap();
        let mut rec = FakeRecorder {
            dir: raw.path().to_path_buf(),
            log: Vec::new(),
            n: 0,
        };
        let opts = RecordOptions {
            load_wait_s: 1.0,
            seek_wait_s: 0.0,
            ranks: vec![],
            real_time: true,
            out_dir: None,
            cancel: None,
            borrow: vec![],
            setup: vec![],
            cleanup: vec![],
        };
        let mut con = Netcon::connect(addr).unwrap();
        let (clips, result) = run_all(plans, &mut con, &mut rec, &opts, &mut |_| {});
        (clips.iter().map(|c| c.povs.len()).sum(), result)
    }

    #[test]
    fn does_not_touch_the_demo_while_it_loads() {
        let (addr, sent) = pretend_cs2(Game {
            menu: 0,
            load: 4000,
            own_skip: 500,
            end: None,
        });
        let done = record_in(&addr, &[short_plan()]);
        let sent = sent.lock().unwrap();
        assert!(!sent.contains(&"CRASH".to_string()), "{sent:?}");
        assert_eq!(done.unwrap(), 1);
    }

    #[test]
    fn waits_again_when_the_next_demo_loads() {
        let (addr, sent) = pretend_cs2(Game {
            menu: 0,
            load: 3000,
            own_skip: 200,
            end: None,
        });
        let done = record_in(&addr, &[short_plan(), short_plan()]);
        let sent = sent.lock().unwrap();
        assert!(!sent.contains(&"CRASH".to_string()), "{sent:?}");
        assert_eq!(done.unwrap(), 2);
    }

    #[test]
    fn a_crash_ends_the_recording_with_what_cs2_said() {
        // This CS2 gets the demo before its menu is there, which kills it.
        let (addr, _) = pretend_cs2(Game {
            menu: 60_000,
            load: 0,
            own_skip: 0,
            end: None,
        });
        let t = Instant::now();
        let e = record_in(&addr, &[short_plan()]).unwrap_err().to_string();
        assert!(e.contains("CS2 crashed (FATAL ERROR: CopyNewEntity"), "{e}");
        assert!(t.elapsed() < Duration::from_secs(5));
    }

    /// A moment in the last round: the killer's view runs past the end of the
    /// demo, then the victim's view has to go back.
    fn last_round_plan() -> RecordingPlan {
        let mut plan = short_plan();
        let killer = &mut plan.clips[0].povs[0];
        killer.seconds = 3.0;
        let mut victim = killer.clone();
        victim.file = "01_r2_ann_500_ben.mp4".into();
        victim.role = crate::detect::PovRole::Victim;
        victim.name = "ben".into();
        victim.seconds = 0.1;
        plan.clips[0].povs.push(victim);
        plan
    }

    #[test]
    fn goes_on_after_the_demo_has_run_out() {
        let (addr, sent) = pretend_cs2(Game {
            end: Some((5064, AtEnd::Menu)),
            ..GAME
        });
        let t = Instant::now();
        let done = record_in(&addr, &[last_round_plan()]);
        let sent = sent.lock().unwrap();
        assert_eq!(done.unwrap(), 2, "{sent:?}");
        let loads = sent.iter().filter(|l| l.starts_with("playdemo")).count();
        assert_eq!(loads, 2, "the demo is opened again: {sent:?}");
        assert!(t.elapsed() < Duration::from_secs(30));
    }

    #[test]
    fn opens_the_demo_again_when_a_jump_from_its_end_never_ends() {
        let (addr, sent) = pretend_cs2(Game {
            end: Some((5064, AtEnd::Stuck)),
            ..GAME
        });
        let done = record_in(&addr, &[last_round_plan()]);
        let sent = sent.lock().unwrap();
        assert_eq!(done.unwrap(), 2, "{sent:?}");
        let loads = sent.iter().filter(|l| l.starts_with("playdemo")).count();
        assert_eq!(loads, 2, "{sent:?}");
    }

    #[test]
    fn a_view_stops_where_the_demo_does() {
        let (addr, _) = pretend_cs2(Game {
            end: Some((64, AtEnd::Menu)),
            ..GAME
        });
        let mut con = Netcon::connect(&addr).unwrap();
        con.send("playdemo a").unwrap();
        while !con.since(0).iter().any(|l| l.contains(DEMO_LOADED)) {
            sleep(Duration::from_millis(20));
        }
        sleep(Duration::from_millis(500));
        let mark = con.mark();
        con.send("demo_resume").unwrap();
        let t = Instant::now();
        let left = play_for(&mut con, mark, 8.0).unwrap();
        assert!((5.0..7.5).contains(&left), "{left}");
        assert!(t.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn keeps_the_part_of_a_view_that_cs2_closed_in() {
        let (addr, _) = pretend_cs2(Game {
            end: Some((5064, AtEnd::Close)),
            ..GAME
        });
        let (views, result) = views_in(&addr, &[last_round_plan()]);
        assert_eq!(result.unwrap_err().to_string(), CLOSED);
        assert_eq!(views, 1);
    }

    #[test]
    fn the_player_hears_about_missing_sound() {
        let mut m = Made {
            files: vec!["a.mp4".into()],
            sound_problem: None,
        };
        assert_eq!(m.sentence(), "Made 1 video. It is on My clips.");
        m.sound_problem = Some("CS2 played no sound.".into());
        assert!(m.sentence().ends_with("My clips. CS2 played no sound."));
    }

    #[test]
    fn keeps_the_views_from_before_it_went_wrong() {
        let (addr, _) = pretend_cs2(Game {
            end: Some((5064, AtEnd::Crash)),
            ..GAME
        });
        let (views, result) = views_in(&addr, &[last_round_plan(), short_plan()]);
        let e = result.unwrap_err().to_string();
        assert!(e.contains("FATAL ERROR"), "{e}");
        assert_eq!(views, 1);
    }

    #[test]
    fn a_fresh_cs2_gets_the_demo_after_its_menu() {
        let (addr, sent) = pretend_cs2(Game {
            menu: 1500,
            load: 200,
            own_skip: 200,
            end: None,
        });
        let mut con = Netcon::connect(&addr).unwrap();
        crate::cs2::wait_for_menu(&mut con, &mut |_| {}).unwrap();
        con.send("playdemo \"a.dem\"").unwrap();
        assert!(wait_for_demo(&mut con, 0, 1.0, &mut |_| {}).unwrap());
        assert!(!sent.lock().unwrap().contains(&"CRASH".to_string()));
    }

    #[test]
    fn the_transcript_starts_with_what_cs2_said_before() {
        let (addr, _) = pretend_cs2(Game {
            menu: 0,
            load: 0,
            own_skip: 0,
            end: None,
        });
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cs2-console.log");
        let mut con = Netcon::connect(&addr).unwrap();
        crate::cs2::wait_for_menu(&mut con, &mut |_| {}).unwrap();
        con.transcript_to(&path);
        con.send("demo_resume").unwrap();
        let log = std::fs::read_to_string(&path).unwrap();
        assert!(log.starts_with("< Host activate: Idle"), "{log}");
        assert!(log.contains("> demo_resume"), "{log}");
    }

    /// The whole path with a fake CS2 console and a test pattern in place
    /// of the screen. Needs ffmpeg on PATH; skipped without it. Not on
    /// Windows, where the app only records in a CS2 it opened.
    #[cfg(not(windows))]
    #[test]
    fn record_and_finish_end_to_end() {
        use crate::detect::PovRole;
        use crate::plan::{ClipPlan, PovRecording};
        use std::io::{BufRead, BufReader};
        if !crate::tools::command("ffmpeg")
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            eprintln!("ffmpeg not found, skipping");
            return;
        }
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let cs2 = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            BufReader::new(s)
                .lines()
                .map_while(|l| l.ok())
                .collect::<Vec<String>>()
        });
        let pov = |role, name: &str, tick| PovRecording {
            file: format!("01_r2_ann_500_{name}.mp4"),
            role,
            name: name.into(),
            steamid: 1,
            goto_tick: tick,
            start_tick: tick,
            end_tick: tick + 64,
            seconds: 1.0,
            console: vec![
                format!("demo_gototick {tick}"),
                "demo_resume".into(),
                "demo_pause".into(),
            ],
        };
        let plan = RecordingPlan {
            demo: "a.dem".into(),
            map: "de_mirage".into(),
            tick_rate: 64.0,
            load_console: vec!["playdemo a.dem".into()],
            clips: vec![ClipPlan {
                id: "01_r2_ann_500".into(),
                rank: 1,
                score: 91.0,
                round: Some(2),
                attacker: "ann".into(),
                kinds: vec![],
                title: "3K".into(),
                summary: "ann: 3K".into(),
                povs: vec![
                    pov(PovRole::Killer, "ann", 400),
                    pov(PovRole::Victim, "ben", 432),
                ],
                beats: vec![],
                ffmpeg_side_by_side: None,
                ffmpeg_sequence: String::new(),
            }],
        };
        let mut settings = Settings::default();
        settings.capture.input = ["-re", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30"]
            .map(String::from)
            .to_vec();
        settings.capture.load_wait_s = 0.0;
        settings.capture.seek_wait_s = 0.0;
        settings.finish.crf = 30;
        let home = tempfile::tempdir().unwrap();
        let out = home.path().join("clips");
        let mut lines = Vec::new();
        let made = record_and_finish(
            &[plan],
            false,
            &out,
            &addr,
            &settings,
            home.path(),
            None,
            &mut |l| lines.push(l.to_string()),
        )
        .unwrap()
        .files;
        let names: Vec<String> = made
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            [
                "01_r2_ann_500.mp4",
                "01_r2_ann_500_side_by_side.mp4",
                "01_r2_ann_500_vertical.mp4"
            ]
        );
        assert!(out.join("01_r2_ann_500_ann.mkv").is_file());
        assert!(out.join("recorded.json").is_file());
        // The console connection closes when recording is done, which ends
        // the fake CS2.
        let sent = cs2.join().unwrap();
        let count = |line: &str| sent.iter().filter(|l| *l == line).count();
        assert_eq!(count("demo_resume"), 2);
        // The playback bar is off before the demo loads and back at the end.
        let at = |line: &str| sent.iter().position(|l| l == line).unwrap();
        assert!(at("demo_ui_mode 0") < at("playdemo a.dem"));
        assert!(at("demo_ui_mode 2") > at("demo_resume"));
        assert_eq!(count("demo_ui_mode 0"), 2);
    }
}
