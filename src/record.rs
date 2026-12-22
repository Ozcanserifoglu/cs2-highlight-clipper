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
use crate::cs2::connect_or_launch;
use crate::fetch::net::UreqHttp;
use crate::finish::{FinishSettings, Recorded, RecordedClip, RecordedPov, finish_all};
use crate::plan::RecordingPlan;
use crate::tools::find_or_fetch;

pub trait Console {
    fn send(&mut self, line: &str) -> Result<()>;

    /// Ask CS2 which demo tick it is on (`demo_info`), waiting up to `wait`
    /// for the answer. `None` when the console cannot tell.
    fn demo_tick(&mut self, _wait: Duration) -> Option<u32> {
        None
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
    any: bool,
    transcript: Option<std::fs::File>,
}

impl Netcon {
    pub fn connect(addr: &str) -> Result<Netcon> {
        let stream = TcpStream::connect(addr)
            .map_err(|_| anyhow::anyhow!("CS2 is not answering at {addr}"))?;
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
                    }
                    h.lines.push(line);
                }
            });
        }
        Ok(Netcon { stream, output })
    }

    /// Keep a copy of everything sent and heard in `path`, to see later what
    /// CS2 did.
    pub fn transcript_to(&mut self, path: &Path) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        self.output.lock().unwrap().transcript = std::fs::File::create(path).ok();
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
        self.stream.write_all(line.as_bytes())?;
        self.stream.write_all(b"\n")?;
        self.stream.flush()?;
        Ok(())
    }

    fn demo_tick(&mut self, wait: Duration) -> Option<u32> {
        self.output.lock().unwrap().lines.clear();
        self.send("demo_info").ok()?;
        let end = Instant::now() + wait;
        loop {
            sleep(Duration::from_millis(100));
            let found = {
                let h = self.output.lock().unwrap();
                h.lines.iter().find_map(|l| tick_in(l))
            };
            if found.is_some() || Instant::now() >= end {
                return found;
            }
        }
    }

    fn heard_back(&self) -> bool {
        self.output.lock().unwrap().any
    }
}

/// The current tick in a line of `demo_info` output, such as
/// `Current tick: 51234` or `tick 51234 / 160000`. Ignores tick rates.
pub fn tick_in(line: &str) -> Option<u32> {
    let low = line.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = low[from..].find("tick") {
        let at = from + i + 4;
        from = at;
        let rest = &low[at..];
        if rest.starts_with("rate")
            || rest.starts_with("_rate")
            || rest.starts_with(" rate")
            || rest.starts_with("s per")
            || rest.starts_with(" interval")
            || rest.starts_with("interval")
        {
            continue;
        }
        let gap: String = rest.chars().take_while(|c| !c.is_ascii_digit()).collect();
        if gap.len() > 12 || gap.chars().any(|c| c.is_ascii_alphabetic()) {
            continue;
        }
        let digits: String = rest[gap.len()..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if let Ok(t) = digits.parse() {
            return Some(t);
        }
    }
    None
}

/// Starts and stops the video recording around each POV.
pub trait Recorder {
    fn start(&mut self, file: &str) -> Result<()>;
    /// Stop, and say where the recording went when the recorder knows.
    fn stop(&mut self) -> Result<Option<PathBuf>>;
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
    /// Seconds to wait after `playdemo` for the map to load.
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
    /// Sent once the demo has loaded (what the HUD shows, see
    /// [`crate::capture::Hud`]).
    pub setup: Vec<String>,
    /// Sent when every view is recorded, to put CS2 back as it was.
    pub cleanup: Vec<String>,
}

/// The error a cancelled recording ends with.
pub const CANCELLED: &str = "recording stopped before it was done";

/// Walk the plan: send console commands for each POV and record it. Returns
/// what was recorded, ready for [`crate::finish`].
pub fn run(
    plan: &RecordingPlan,
    console: &mut dyn Console,
    recorder: &mut dyn Recorder,
    opts: &RecordOptions,
    log: &mut dyn FnMut(&str),
) -> Result<Vec<RecordedClip>> {
    let wait = |s: f32| {
        if opts.real_time && s > 0.0 {
            sleep(Duration::from_secs_f32(s));
        }
    };
    for line in &plan.load_console {
        console.send(line)?;
    }
    let ticks = opts.real_time && wait_for_demo(console, opts.load_wait_s, log);
    if opts.real_time && !ticks {
        wait(opts.load_wait_s);
    }
    for line in &opts.setup {
        console.send(line)?;
    }
    let mut done = Vec::new();
    let mut at_tick = 0u32;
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
        for pov in &clip.povs {
            if opts
                .cancel
                .as_ref()
                .is_some_and(|c| c.load(Ordering::Relaxed))
            {
                bail!(CANCELLED);
            }
            let (play_at, after) = split_console(&pov.console);
            for line in play_at {
                console.send(line)?;
            }
            wait(opts.seek_wait_s);
            if ticks {
                settle_at(console, pov.goto_tick, plan.tick_rate, log)?;
            } else {
                // No way to ask CS2 where it is: give a long jump more time,
                // since CS2 plays through the demo to get there.
                let far = pov.goto_tick.abs_diff(at_tick) as f32 / plan.tick_rate.max(1.0);
                wait((far / 20.0).min(15.0));
            }
            at_tick = pov.end_tick;
            log(&format!("recording {} ({:.1} s)", pov.file, pov.seconds));
            recorder.start(&pov.file)?;
            for line in after.iter().take(1) {
                console.send(line)?;
            }
            wait(pov.seconds);
            for line in after.iter().skip(1) {
                console.send(line)?;
            }
            let raw = recorder.stop()?;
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
            povs.push(RecordedPov {
                role: pov.role,
                name: pov.name.clone(),
                file,
                goto_tick: pov.goto_tick,
                has_audio: false,
            });
        }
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
        });
    }
    for line in &opts.cleanup {
        console.send(line)?;
    }
    Ok(done)
}

/// After `playdemo`: wait until CS2 says which tick the demo is on, which
/// means the map has loaded. The first start of CS2 can take minutes, so a
/// fixed wait is not enough. Returns whether CS2 reports ticks at all; when
/// it does not, the caller falls back to waiting `load_wait_s`.
fn wait_for_demo(console: &mut dyn Console, load_wait_s: f32, log: &mut dyn FnMut(&str)) -> bool {
    let start = Instant::now();
    let limit = Duration::from_secs_f32(load_wait_s.max(0.0)) + Duration::from_secs(180);
    let mut said = false;
    loop {
        if let Some(t) = console.demo_tick(Duration::from_secs(1)) {
            log(&format!("The demo is playing (tick {t})"));
            // Let the first frames draw before jumping.
            sleep(Duration::from_secs(2));
            return true;
        }
        let waited = start.elapsed();
        // CS2 answers nothing at all: it cannot tell us, so stop asking.
        if !console.heard_back() && waited >= Duration::from_secs(5) {
            return false;
        }
        if waited >= limit {
            log("CS2 never said which tick the demo is on; going on anyway");
            return false;
        }
        if !said && waited >= Duration::from_secs(10) {
            log("Waiting for CS2 to load the demo");
            said = true;
        }
        sleep(Duration::from_millis(500));
    }
}

/// After `demo_gototick`: wait until CS2 is on (or just before) `goto`. CS2
/// plays through the demo to reach a tick, which takes a while for a long
/// jump, and a paused jump can stop short of the tick; then the demo plays
/// up to it and pauses again.
fn settle_at(
    console: &mut dyn Console,
    goto: u32,
    tick_rate: f32,
    log: &mut dyn FnMut(&str),
) -> Result<()> {
    let rate = tick_rate.max(1.0);
    let near = (rate * 0.5) as u32;
    let deadline = Instant::now() + Duration::from_secs(45);
    let mut last = None;
    let mut same = 0;
    loop {
        if let Some(t) = console.demo_tick(Duration::from_secs(1)) {
            if t + near >= goto && t <= goto + near {
                return Ok(());
            }
            same = if last == Some(t) { same + 1 } else { 0 };
            last = Some(t);
            if same >= 2 && t < goto {
                // Stopped short: play up to the tick.
                console.send("demo_resume")?;
                while Instant::now() < deadline {
                    if console
                        .demo_tick(Duration::from_secs(1))
                        .is_some_and(|t| t + near >= goto)
                    {
                        break;
                    }
                    sleep(Duration::from_millis(50));
                }
                console.send("demo_pause")?;
                return Ok(());
            }
            if same >= 2 && t > goto {
                log(&format!("CS2 is at tick {t}, past {goto}; jumping again"));
                console.send(&format!("demo_gototick {goto}"))?;
                same = 0;
            }
        }
        if Instant::now() >= deadline {
            log(&format!(
                "CS2 did not reach tick {goto} (last seen {}); recording anyway",
                last.map(|t| t.to_string())
                    .unwrap_or_else(|| "nothing".into())
            ));
            return Ok(());
        }
        sleep(Duration::from_millis(250));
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
) -> Result<Vec<PathBuf>> {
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
    log("Loading the demo in CS2");
    let mut clips = Vec::new();
    let mut result = Ok(());
    for p in plans {
        match run(p, &mut cs2.con, &mut rec, &opts, log) {
            Ok(c) => clips.extend(c),
            Err(e) => {
                result = Err(e);
                break;
            }
        }
    }
    cs2.close(log);
    result?;
    Recorded { clips, montage }.save(out)?;
    let finish = FinishSettings {
        ffmpeg: tools.ffmpeg.to_string_lossy().into_owned(),
        ffprobe: tools.ffprobe.to_string_lossy().into_owned(),
        ..settings.finish.clone()
    };
    finish_all(out, &finish, log)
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
    fn reads_the_tick_from_demo_info() {
        assert_eq!(tick_in("Current tick: 51234"), Some(51234));
        assert_eq!(tick_in("demo tick 7000 / 160000"), Some(7000));
        assert_eq!(tick_in("Tick=12"), Some(12));
        assert_eq!(tick_in("Tickrate: 64"), None);
        assert_eq!(tick_in("tick rate 64, tick 900"), Some(900));
        assert_eq!(tick_in("ticks per second 64"), None);
        assert_eq!(tick_in("Playing demo from foo.dem"), None);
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
        settle_at(&mut c, 5000, 64.0, &mut |_| {}).unwrap();
        assert_eq!(c.tick, 5000);
        assert!(!c.sent.contains(&"demo_resume".to_string()));
    }

    #[test]
    fn a_jump_that_stops_short_plays_up_to_the_tick() {
        let mut c = fake(3000);
        c.send("demo_pause").unwrap();
        c.send("demo_gototick 5000").unwrap();
        let mut log = Vec::new();
        settle_at(&mut c, 5000, 64.0, &mut |l| log.push(l.to_string())).unwrap();
        assert!(c.tick + 32 >= 5000 && c.tick <= 5032, "at {}", c.tick);
        assert!(!c.playing, "paused again before recording");
        assert_eq!(c.sent.last().unwrap(), "demo_pause");
    }

    #[test]
    fn waits_for_the_demo_to_load() {
        // Answers only from the fourth question on, like a CS2 still loading.
        struct Loading(u32);
        impl Console for Loading {
            fn send(&mut self, _: &str) -> Result<()> {
                Ok(())
            }
            fn demo_tick(&mut self, _: Duration) -> Option<u32> {
                self.0 += 1;
                (self.0 >= 4).then_some(100)
            }
            fn heard_back(&self) -> bool {
                true
            }
        }
        let mut c = Loading(0);
        assert!(wait_for_demo(&mut c, 0.0, &mut |_| {}));
        assert_eq!(c.0, 4);
        // A console that never answers is given up on quickly.
        let mut silent = fake(0);
        silent.answers = false;
        let t = Instant::now();
        assert!(!wait_for_demo(&mut silent, 0.0, &mut |_| {}));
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
            setup: vec![],
            cleanup: vec![],
        };
        let clips = run(&plan, &mut con, &mut rec, &opts, &mut |_| {}).unwrap();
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
        .unwrap();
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
        assert_eq!(sent[0], "playdemo a.dem");
        assert_eq!(sent.iter().filter(|l| *l == "demo_resume").count(), 2);
    }
}
