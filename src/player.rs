//! Watching and trimming a finished video inside the app, with ffmpeg doing
//! the decoding: ffprobe reads the size and length, ffmpeg streams small RGBA
//! frames the window can draw, and a trim is a new file cut by ffmpeg.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};

use anyhow::{Context, Result, bail};

use crate::tools::command;

/// What ffprobe says about a video.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Info {
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    pub seconds: f32,
}

/// Parse `ffprobe -of json` output with the first video stream and format.
pub fn parse_probe(json: &str) -> Result<Info> {
    let v: serde_json::Value = serde_json::from_str(json).context("reading ffprobe output")?;
    let s = v["streams"]
        .as_array()
        .and_then(|a| a.first())
        .context("the file has no video")?;
    let rate = |key: &str| {
        let r = s[key].as_str()?;
        let (n, d) = r.split_once('/').unwrap_or((r, "1"));
        let (n, d): (f32, f32) = (n.parse().ok()?, d.parse().ok()?);
        (d > 0.0 && n > 0.0).then(|| n / d)
    };
    let seconds = v["format"]["duration"]
        .as_str()
        .and_then(|d| d.parse::<f32>().ok())
        .or_else(|| s["duration"].as_str().and_then(|d| d.parse().ok()))
        .unwrap_or(0.0);
    Ok(Info {
        width: s["width"].as_u64().unwrap_or(0) as u32,
        height: s["height"].as_u64().unwrap_or(0) as u32,
        fps: rate("avg_frame_rate")
            .or_else(|| rate("r_frame_rate"))
            .unwrap_or(30.0),
        seconds,
    })
}

pub fn probe(ffprobe: &Path, video: &Path) -> Result<Info> {
    let out = command(ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,avg_frame_rate,r_frame_rate,duration:format=duration",
            "-of",
            "json",
        ])
        .arg(video)
        .output()
        .context("starting ffprobe")?;
    if !out.status.success() {
        bail!(
            "ffprobe could not read {}: {}",
            video.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    let info = parse_probe(&String::from_utf8_lossy(&out.stdout))?;
    if info.width == 0 || info.height == 0 {
        bail!("{} has no picture", video.display());
    }
    Ok(info)
}

/// The size to show a `w` by `h` video at, inside `max_w` by `max_h`, kept
/// even for ffmpeg.
pub fn preview_size(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let scale = (max_w as f32 / w.max(1) as f32)
        .min(max_h as f32 / h.max(1) as f32)
        .min(1.0);
    let even = |x: f32| ((x / 2.0).round() as u32).max(1) * 2;
    (even(w as f32 * scale), even(h as f32 * scale))
}

/// Preview frames are made at this rate at most.
pub const PREVIEW_FPS: f32 = 30.0;

/// One decoded frame.
pub struct Frame {
    /// Which request it answers, so stale frames can be dropped.
    pub generation: u64,
    /// Seconds from the start of the video.
    pub at: f32,
    pub rgba: Vec<u8>,
}

/// What the decoder sends back.
pub enum Event {
    Frame(Frame),
    /// Playback reached the end of the video.
    End(u64),
    Failed(u64, String),
}

enum Command {
    Play(u64, f32),
    Still(u64, f32),
    Stop,
}

/// Decodes a video on a background thread: a stream of frames from a time
/// while playing, or a single frame for a paused seek.
pub struct Decoder {
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    commands: std::sync::mpsc::Sender<Command>,
    pub events: Receiver<Event>,
    generation: u64,
}

impl Decoder {
    pub fn new(
        ffmpeg: PathBuf,
        video: PathBuf,
        info: Info,
        max_w: u32,
        max_h: u32,
        wake: impl Fn() + Send + 'static,
    ) -> Decoder {
        let (width, height) = preview_size(info.width, info.height, max_w, max_h);
        let fps = info.fps.clamp(1.0, PREVIEW_FPS);
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
        let (ev_tx, ev_rx) = sync_channel(4);
        let job = Job {
            ffmpeg,
            video,
            width,
            height,
            fps,
        };
        std::thread::spawn(move || job.run(cmd_rx, ev_tx, wake));
        Decoder {
            width,
            height,
            fps,
            commands: cmd_tx,
            events: ev_rx,
            generation: 0,
        }
    }

    /// Play from `at` seconds. Returns the generation its frames carry.
    pub fn play(&mut self, at: f32) -> u64 {
        self.generation += 1;
        let _ = self.commands.send(Command::Play(self.generation, at));
        self.generation
    }

    /// Show the frame at `at` seconds.
    pub fn still(&mut self, at: f32) -> u64 {
        self.generation += 1;
        let _ = self.commands.send(Command::Still(self.generation, at));
        self.generation
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Stop);
    }
}

struct Job {
    ffmpeg: PathBuf,
    video: PathBuf,
    width: u32,
    height: u32,
    fps: f32,
}

struct Stream {
    child: Child,
    generation: u64,
    from: f32,
    n: u32,
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Job {
    fn spawn(&self, at: f32, frames: Option<u32>) -> Result<Child> {
        let mut c = command(&self.ffmpeg);
        c.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
        if at > 0.0 {
            c.args(["-ss", &format!("{at:.3}")]);
        }
        c.arg("-i").arg(&self.video);
        if let Some(n) = frames {
            c.args(["-frames:v", &n.to_string()]);
        }
        c.args([
            "-an",
            "-vf",
            &format!("fps={},scale={}:{}", self.fps, self.width, self.height),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
        c.spawn().context("starting ffmpeg")
    }

    fn read_frame(&self, child: &mut Child) -> Option<Vec<u8>> {
        let mut buf = vec![0u8; (self.width * self.height * 4) as usize];
        child.stdout.as_mut()?.read_exact(&mut buf).ok()?;
        Some(buf)
    }

    fn run(
        self,
        commands: Receiver<Command>,
        events: SyncSender<Event>,
        wake: impl Fn() + Send + 'static,
    ) {
        let send = |e: Event| {
            let ok = events.send(e).is_ok();
            wake();
            ok
        };
        let mut playing: Option<Stream> = None;
        loop {
            let cmd = if playing.is_some() {
                match commands.try_recv() {
                    Ok(c) => Some(c),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => return,
                }
            } else {
                match commands.recv() {
                    Ok(c) => Some(c),
                    Err(_) => return,
                }
            };
            match cmd {
                Some(Command::Stop) => return,
                Some(Command::Play(generation, at)) => {
                    playing = None;
                    match self.spawn(at, None) {
                        Ok(child) => {
                            playing = Some(Stream {
                                child,
                                generation,
                                from: at,
                                n: 0,
                            })
                        }
                        Err(e) => {
                            if !send(Event::Failed(generation, format!("{e:#}"))) {
                                return;
                            }
                        }
                    }
                }
                Some(Command::Still(mut generation, mut at)) => {
                    playing = None;
                    // Only the newest of several quick seeks matters.
                    while let Ok(c) = commands.try_recv() {
                        match c {
                            Command::Still(g, a) => (generation, at) = (g, a),
                            Command::Stop => return,
                            Command::Play(g, a) => {
                                (generation, at) = (g, a);
                                break;
                            }
                        }
                    }
                    let frame = self.spawn(at, Some(1)).ok().and_then(|mut c| {
                        let f = self.read_frame(&mut c);
                        let _ = c.kill();
                        let _ = c.wait();
                        f
                    });
                    let ev = match frame {
                        Some(rgba) => Event::Frame(Frame {
                            generation,
                            at,
                            rgba,
                        }),
                        None => Event::Failed(generation, "could not read a frame".into()),
                    };
                    if !send(ev) {
                        return;
                    }
                }
                None => {}
            }
            if let Some(s) = playing.as_mut() {
                let frame = self.read_frame(&mut s.child);
                let ev = match frame {
                    Some(rgba) => {
                        let at = s.from + s.n as f32 / self.fps;
                        s.n += 1;
                        Event::Frame(Frame {
                            generation: s.generation,
                            at,
                            rgba,
                        })
                    }
                    None => {
                        let g = s.generation;
                        playing = None;
                        Event::End(g)
                    }
                };
                if !send(ev) {
                    return;
                }
            }
        }
    }
}

/// Where a trimmed copy of `video` goes: `<name>_trim.mp4`, or
/// `<name>_trim2.mp4` and on when that exists.
pub fn trimmed_name(video: &Path) -> PathBuf {
    let stem = video
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "clip".into());
    let dir = video.parent().unwrap_or(Path::new("."));
    (1..)
        .map(|n| {
            let suffix = if n == 1 { String::new() } else { n.to_string() };
            dir.join(format!("{stem}_trim{suffix}.mp4"))
        })
        .find(|p| !p.exists())
        .expect("some name is free")
}

/// The ffmpeg arguments that cut `from`..`to` seconds of `input` into `out`.
/// The cut is encoded again so it starts on the exact frame.
pub fn trim_args(input: &Path, from: f32, to: f32, crf: u8, out: &Path) -> Vec<String> {
    let mut a: Vec<String> = ["-y", "-hide_banner", "-loglevel", "error", "-nostdin"]
        .map(String::from)
        .to_vec();
    if from > 0.0 {
        a.extend(["-ss".into(), format!("{from:.3}")]);
    }
    a.extend([
        "-i".into(),
        input.to_string_lossy().into_owned(),
        "-t".into(),
        format!("{:.3}", (to - from).max(0.05)),
        "-map".into(),
        "0:v:0".into(),
        "-map".into(),
        "0:a?".into(),
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        "veryfast".into(),
        "-crf".into(),
        crf.to_string(),
        "-pix_fmt".into(),
        "yuv420p".into(),
        "-c:a".into(),
        "aac".into(),
        "-movflags".into(),
        "+faststart".into(),
        out.to_string_lossy().into_owned(),
    ]);
    a
}

/// Cut `from`..`to` seconds of `input` into a new file next to it. Returns
/// the new file.
pub fn trim(ffmpeg: &Path, input: &Path, from: f32, to: f32, crf: u8) -> Result<PathBuf> {
    if to <= from {
        bail!("the end of the cut has to come after its start");
    }
    let out = trimmed_name(input);
    let result = command(ffmpeg)
        .args(trim_args(input, from, to, crf, &out))
        .stdin(Stdio::null())
        .output()
        .context("starting ffmpeg")?;
    if !result.status.success() || !out.is_file() {
        let _ = std::fs::remove_file(&out);
        bail!(
            "ffmpeg could not cut the video: {}",
            String::from_utf8_lossy(&result.stderr).trim()
        );
    }
    Ok(out)
}

/// `m:ss.d` for the timeline.
pub fn clock(seconds: f32) -> String {
    let s = seconds.max(0.0);
    let m = (s / 60.0).floor() as u32;
    format!("{m}:{:04.1}", s - m as f32 * 60.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn reads_ffprobe_json() {
        let j = r#"{"streams":[{"width":1920,"height":1080,"avg_frame_rate":"60/1","r_frame_rate":"60/1"}],
                    "format":{"duration":"12.480000"}}"#;
        let i = parse_probe(j).unwrap();
        assert_eq!((i.width, i.height), (1920, 1080));
        assert_eq!(i.fps, 60.0);
        assert!((i.seconds - 12.48).abs() < 1e-4);
        let odd = r#"{"streams":[{"width":10,"height":10,"avg_frame_rate":"0/0","r_frame_rate":"30000/1001"}],"format":{}}"#;
        let i = parse_probe(odd).unwrap();
        assert!((i.fps - 29.97).abs() < 0.01);
        assert_eq!(i.seconds, 0.0);
        assert!(parse_probe(r#"{"streams":[]}"#).is_err());
    }

    #[test]
    fn fits_the_preview() {
        assert_eq!(preview_size(1920, 1080, 960, 540), (960, 540));
        assert_eq!(preview_size(1080, 1920, 960, 540), (304, 540));
        assert_eq!(preview_size(640, 360, 960, 540), (640, 360));
        assert_eq!(preview_size(1001, 333, 960, 540), (960, 320));
    }

    #[test]
    fn names_and_args_for_a_trim() {
        let dir = tempfile::tempdir().unwrap();
        let v = dir.path().join("01_a.mp4");
        assert_eq!(trimmed_name(&v), dir.path().join("01_a_trim.mp4"));
        std::fs::write(dir.path().join("01_a_trim.mp4"), b"x").unwrap();
        assert_eq!(trimmed_name(&v), dir.path().join("01_a_trim2.mp4"));
        let a = trim_args(&v, 1.5, 4.0, 18, Path::new("o.mp4"));
        let s = a.join(" ");
        assert!(s.contains("-ss 1.500 -i"), "{s}");
        assert!(s.contains("-t 2.500"), "{s}");
        assert!(s.ends_with("o.mp4"));
        assert_eq!(clock(75.25), "1:15.2");
        assert_eq!(clock(3.0), "0:03.0");
    }

    fn tools() -> Option<(PathBuf, PathBuf)> {
        let find = |n: &str| {
            std::env::var_os("PATH").and_then(|p| {
                std::env::split_paths(&p)
                    .map(|d| d.join(n))
                    .find(|p| p.is_file())
            })
        };
        Some((find("ffmpeg")?, find("ffprobe")?))
    }

    fn test_video(ffmpeg: &Path, dir: &Path, size: &str) -> PathBuf {
        let v = dir.join("clip.mp4");
        let ok = command(ffmpeg)
            .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
            .arg(format!("testsrc2=s={size}:d=3:r=30"))
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&v)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        v
    }

    #[test]
    fn plays_seeks_and_trims_with_ffmpeg() {
        let Some((ffmpeg, ffprobe)) = tools() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let v = test_video(&ffmpeg, dir.path(), "1280x720");
        let info = probe(&ffprobe, &v).unwrap();
        assert_eq!((info.width, info.height), (1280, 720));
        assert!((info.seconds - 3.0).abs() < 0.2, "{info:?}");

        let mut d = Decoder::new(ffmpeg.clone(), v.clone(), info, 640, 360, || {});
        assert_eq!((d.width, d.height), (640, 360));
        let g = d.still(1.0);
        let next = |d: &Decoder| d.events.recv_timeout(Duration::from_secs(20)).unwrap();
        match next(&d) {
            Event::Frame(f) => {
                assert_eq!(f.generation, g);
                assert_eq!(f.rgba.len(), 640 * 360 * 4);
            }
            _ => panic!("expected a frame"),
        }
        // Playing from 2 s gives about one second of frames, then the end.
        let g = d.play(2.0);
        let start = Instant::now();
        let mut frames = 0;
        let mut last_at = 0.0;
        loop {
            match next(&d) {
                Event::Frame(f) if f.generation == g => {
                    frames += 1;
                    last_at = f.at;
                }
                Event::End(e) if e == g => break,
                Event::Failed(_, e) => panic!("{e}"),
                _ => {}
            }
            assert!(start.elapsed() < Duration::from_secs(30));
        }
        assert!((25..=35).contains(&frames), "{frames} frames");
        assert!(last_at > 2.8 && last_at < 3.1, "{last_at}");
        drop(d);

        let cut = trim(&ffmpeg, &v, 0.5, 2.0, 23).unwrap();
        assert_eq!(cut.file_name().unwrap(), "clip_trim.mp4");
        let ci = probe(&ffprobe, &cut).unwrap();
        assert!((ci.seconds - 1.5).abs() < 0.15, "{ci:?}");
        assert!(trim(&ffmpeg, &v, 2.0, 1.0, 23).is_err());
    }
}
