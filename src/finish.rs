//! Turns the recorded POV files of a moment into finished videos with ffmpeg:
//! the views one after another, killer and victim side by side, and a 9:16
//! cut for TikTok, Shorts and Reels. Each can carry a caption with the
//! player, the moment and its score, and a watermark (see [`crate::overlay`]).
//!
//! The quiet time between kills is left out (see [`cut`]), and the logo
//! closes each video. Both can be turned off, and the recorded views are
//! never changed, so the videos can be made again either way.
//!
//! The commands are built as argument lists, not shell strings, and run with
//! the output folder as the working folder, so file names never need quoting.

mod cut;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::detect::PovRole;
use crate::overlay::{
    self, Assets, CaptionLook, Overlay, looks,
    outro::{self, Outro},
    scene::Area,
    stream::Track,
};
use crate::plan::Beat;
use cut::{FPS, Piece, Take};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    /// 1920x1080, the killer's view then each victim's.
    Sequence,
    /// 1920x1080, killer left and the victim right, in step. A kill whose
    /// victim was not recorded has the killer's view on the whole picture.
    SideBySide,
    /// 1080x1920 for phones. Killer on top and the victim below, or the
    /// killer's view over a blurred copy of itself when there is no victim.
    Vertical,
}

impl Format {
    pub fn suffix(self) -> &'static str {
        match self {
            Format::Sequence => "",
            Format::SideBySide => "_side_by_side",
            Format::Vertical => "_vertical",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FinishSettings {
    /// Which videos to make for each moment.
    pub formats: Vec<Format>,
    /// Write the player, the moment and the score on the video.
    pub caption: bool,
    /// Leave out the quiet time between kills. Off: the whole recording.
    pub cut: bool,
    /// Font file for the caption. Empty: the app's own fonts.
    pub font: String,
    /// x264 quality, lower is better and bigger. 18 looks like the source.
    pub crf: u32,
    pub ffmpeg: String,
    pub ffprobe: String,
    /// How the caption looks and moves, and the watermark.
    pub overlay: Overlay,
}

impl Default for FinishSettings {
    fn default() -> Self {
        FinishSettings {
            formats: vec![Format::Sequence, Format::SideBySide, Format::Vertical],
            caption: true,
            cut: true,
            font: String::new(),
            crf: 18,
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
            overlay: Overlay::default(),
        }
    }
}

/// One recorded view of a moment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedPov {
    pub role: PovRole,
    pub name: String,
    /// File name inside the output folder.
    pub file: String,
    /// Tick the recording started at, to line the views up.
    pub goto_tick: u32,
    #[serde(default)]
    pub has_audio: bool,
}

/// Everything recorded for one moment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedClip {
    pub id: String,
    pub score: f32,
    pub attacker: String,
    pub title: String,
    pub tick_rate: f32,
    pub povs: Vec<RecordedPov>,
    /// What is worth seeing. Empty in recordings from before 0.13.
    #[serde(default)]
    pub beats: Vec<Beat>,
}

impl RecordedClip {
    pub fn output(&self, f: Format) -> String {
        format!("{}{}.mp4", self.id, f.suffix())
    }
}

/// One ffmpeg run: arguments after `ffmpeg`, and the file it makes.
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub output: String,
    pub args: Vec<String>,
    /// What is drawn over the picture, fed to ffmpeg while it runs.
    pub overlay: Option<Track>,
}

const FIT_1080P: &str =
    "scale=1920:1080:force_original_aspect_ratio=decrease,pad=1920:1080:(ow-iw)/2:(oh-ih)/2";
const CROP_HALF: &str = "crop=min(iw\\,ih*9/8):ih,scale=1080:960";

/// The filter that cuts a view to its `game` and shows all of it on `w` by
/// `h`, over a blurred copy of itself where it leaves room. `id` keeps its
/// labels apart from those of the view beside it.
fn over_itself(game: Area, (w, h): (u32, u32), id: &str) -> String {
    let game = without_bars(game);
    format!(
        "crop=iw*{:.4}:ih*{:.4}:iw*{:.4}:ih*{:.4},split[{id}bg0][{id}fg0];\
         [{id}bg0]scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},\
         boxblur=24:2[{id}bg];\
         [{id}fg0]scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2[{id}fg];\
         [{id}bg][{id}fg]overlay=(W-w)/2:(H-h)/2",
        game.w(),
        game.h(),
        game.l,
        game.t
    )
}

/// Samples of sound to a frame of picture, at 48 kHz.
const SAMPLES: u32 = 48_000 / FPS;
/// Seconds the sound takes to come up or go down where the picture jumps, so
/// that it does not click.
const SOUND_EDGE_S: f32 = 0.02;

/// The game's box a little inside its black bars, which are only known to a
/// few pixels.
fn without_bars(game: Area) -> Area {
    let edge = |bar: f32| if bar > 0.0 { 0.004 } else { 0.0 };
    game.grow(-edge(game.l), -edge(game.t))
}

/// Input arguments that read `file` from frame `from` on, `frames` long.
/// ffmpeg seeks to the frame at or after the time, so that is a little early.
fn read(file: &str, from: u32, frames: u32) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    if from > 0 {
        let at = from as f32 / FPS as f32 - 0.004;
        a.extend(["-ss".into(), format!("{at:.3}")]);
    }
    let long = frames as f32 / FPS as f32 + 0.5;
    a.extend(["-t".into(), format!("{long:.3}")]);
    a.extend(["-i".into(), file.into()]);
    a
}

/// The filter that gives `piece` its place on the frame. `n` is its first
/// input; a second one follows when there is a view beside it.
fn piece_filter(p: &Piece, fmt: Format, n: usize, views: &[Source], out: &str) -> String {
    let frames = p.frames;
    // Exactly as long as planned, whatever the file holds.
    let main = format!("[{n}:v]fps={FPS},tpad=stop_mode=clone:stop=-1,trim=end_frame={frames}");
    let done = format!("setsar=1,format=yuv420p[{out}]");
    let game = views[p.view].game;
    let Some((other, starts)) = p.beside else {
        let fit = match fmt {
            Format::Sequence => FIT_1080P.to_string(),
            Format::SideBySide => over_itself(game, (1920, 1080), out),
            Format::Vertical => over_itself(game, (1080, 1920), out),
        };
        return format!("{main},{fit},{done}");
    };
    let late = (-starts).max(0);
    let beside = format!(
        "[{}:v]fps={FPS},tpad=start_mode=clone:start={late}:stop_mode=clone:stop=-1,\
         trim=end_frame={frames}",
        n + 1
    );
    let half = |game: Area, id: &str| match fmt {
        Format::Vertical => CROP_HALF.to_string(),
        // All of it, since the kill feed is at the edge of the picture.
        _ => over_itself(game, (960, 1080), id),
    };
    let (a, b) = (format!("{out}a"), format!("{out}b"));
    let (first, second) = (half(game, &a), half(views[other].game, &b));
    let stack = match fmt {
        Format::Vertical => "vstack",
        _ => "hstack",
    };
    // Two pictures only stack when their pixels have the same shape.
    format!(
        "{main},{first},setsar=1[{a}];{beside},{second},setsar=1[{b}];\
         [{a}][{b}]{stack}=inputs=2,{done}"
    )
}

/// The ffmpeg run that makes `fmt` of this clip out of `take`.
fn job(
    clip: &RecordedClip,
    fmt: Format,
    take: &Take,
    views: &[Source],
    s: &FinishSettings,
    overlay: Option<Track>,
    outro: Option<&Outro>,
) -> Job {
    let output = clip.output(fmt);
    let file = |view: usize| clip.povs[view].file.as_str();
    let mut args: Vec<String> = Vec::new();
    let mut filter = String::new();
    let mut inputs = 0;
    for (i, p) in take.pieces.iter().enumerate() {
        args.extend(read(file(p.view), p.from, p.frames));
        filter.push_str(&piece_filter(p, fmt, inputs, views, &format!("p{i}")));
        filter.push(';');
        inputs += 1;
        if let Some((view, starts)) = p.beside {
            args.extend(read(file(view), starts.max(0) as u32, p.frames));
            inputs += 1;
        }
    }
    for i in 0..take.pieces.len() {
        filter.push_str(&format!("[p{i}]"));
    }
    filter.push_str(&format!("concat=n={}:v=1:a=0[game]", take.pieces.len()));

    // The sound has cuts of its own: the picture also changes where the view
    // beside it does, and the sound runs on there.
    let heard = take.sound.iter().all(|p| clip.povs[p.view].has_audio);
    let ends = take.frames();
    if heard {
        for (i, p) in take.sound.iter().enumerate() {
            args.extend(read(file(p.view), p.from, p.frames));
            let mut edges = String::new();
            if i > 0 {
                edges.push_str(&format!(",afade=t=in:d={SOUND_EDGE_S}"));
            }
            if i + 1 < take.sound.len() {
                let at = p.frames as f32 / FPS as f32 - SOUND_EDGE_S;
                edges.push_str(&format!(",afade=t=out:st={at:.3}:d={SOUND_EDGE_S}"));
            }
            filter.push_str(&format!(
                ";[{inputs}:a]aresample=48000,aformat=channel_layouts=stereo,apad,\
                 atrim=end_sample={}{edges}[s{i}]",
                p.frames * SAMPLES
            ));
            inputs += 1;
        }
        filter.push(';');
        for i in 0..take.sound.len() {
            filter.push_str(&format!("[s{i}]"));
        }
        filter.push_str(&format!("concat=n={}:v=0:a=1", take.sound.len()));
        if outro.is_some() {
            filter.push_str(&format!(
                ",afade=t=out:st={:.3}:d={},apad,atrim=end_sample={}",
                (ends as f32 / FPS as f32 - outro::COVER_S).max(0.0),
                outro::COVER_S,
                (ends + outro::after()) * SAMPLES
            ));
        }
        filter.push_str("[aout]");
    }

    let mut last = "game";
    if let Some(o) = outro {
        args.extend(["-i".into(), o.file(fmt).to_string_lossy().into_owned()]);
        inputs += 1;
    }
    // The overlay is the last input, since it comes in through the pipe.
    if let Some(t) = &overlay {
        filter.push(';');
        filter.push_str(&t.filter(last, inputs, "drawn"));
        args.extend(t.input());
        last = "drawn";
    }
    if outro.is_some() {
        let n = inputs - 1;
        filter.push_str(&format!(
            ";[{last}]tpad=stop_mode=clone:stop={}[long];\
             [{n}:v]setpts=PTS-STARTPTS+{:.4}/TB[outro];\
             [long][outro]overlay=eof_action=repeat,trim=end_frame={}[v]",
            outro::after(),
            ends as f32 / FPS as f32 - outro::COVER_S,
            ends + outro::after()
        ));
    } else {
        filter.push_str(&format!(";[{last}]null[v]"));
    }
    args.extend([
        "-filter_complex".into(),
        filter,
        "-map".into(),
        "[v]".into(),
    ]);
    if heard {
        args.extend(["-map", "[aout]", "-c:a", "aac", "-b:a", "160k"].map(String::from));
    } else {
        args.push("-an".into());
    }
    args.extend(
        [
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-crf",
            &s.crf.to_string(),
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ]
        .map(String::from),
    );
    args.push(output.clone());
    Job {
        output,
        args,
        overlay,
    }
}

/// A finished video that goes into a montage.
#[derive(Debug, Clone, PartialEq)]
pub struct Joined {
    pub file: String,
    pub has_audio: bool,
    /// Stop after this many seconds: before the video's own outro.
    pub stop: Option<f32>,
}

/// Join finished videos of the same format into one, in the given order.
pub fn montage_job(files: &[Joined], fmt: Format, output: &str, s: &FinishSettings) -> Option<Job> {
    if files.is_empty() {
        return None;
    }
    let (w, h) = match fmt {
        Format::Vertical => (1080, 1920),
        _ => (1920, 1080),
    };
    let all_audio = files.iter().all(|f| f.has_audio);
    let mut args: Vec<String> = Vec::new();
    let mut f = String::new();
    for (i, part) in files.iter().enumerate() {
        if let Some(stop) = part.stop {
            args.extend(["-t".into(), format!("{stop:.3}")]);
        }
        args.extend(["-i".into(), part.file.clone()]);
        f.push_str(&format!(
            "[{i}:v]scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=60[v{i}];"
        ));
        if all_audio {
            f.push_str(&format!("[{i}:a]aresample=48000[a{i}];"));
        }
    }
    for i in 0..files.len() {
        f.push_str(&format!("[v{i}]"));
        if all_audio {
            f.push_str(&format!("[a{i}]"));
        }
    }
    f.push_str(&format!(
        "concat=n={}:v=1:a={}[v]{}",
        files.len(),
        u8::from(all_audio),
        if all_audio { "[a]" } else { "" }
    ));
    args.extend(["-filter_complex".into(), f, "-map".into(), "[v]".into()]);
    if all_audio {
        args.extend(["-map", "[a]", "-c:a", "aac", "-b:a", "160k"].map(String::from));
    } else {
        args.push("-an".into());
    }
    args.extend(
        [
            "-c:v",
            "libx264",
            "-crf",
            &s.crf.to_string(),
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ]
        .map(String::from),
    );
    args.push(output.to_string());
    Some(Job {
        output: output.to_string(),
        args,
        overlay: None,
    })
}

/// Whether a video file has a sound track, by asking ffprobe. False when
/// ffprobe is missing or cannot read the file.
pub fn has_audio(s: &FinishSettings, file: &Path) -> bool {
    crate::tools::command(&s.ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "a",
            "-show_entries",
            "stream=index",
            "-of",
            "csv=p=0",
        ])
        .arg(file)
        .output()
        .map(|o| o.status.success() && !o.stdout.trim_ascii().is_empty())
        .unwrap_or(false)
}

/// Run one job inside `dir`.
pub fn run_job(job: &Job, dir: &Path, s: &FinishSettings) -> Result<PathBuf> {
    let mut cmd = crate::tools::command(&s.ffmpeg);
    cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-nostdin"])
        .args(&job.args)
        .current_dir(dir);
    let out = overlay::run_with(cmd, job.overlay.as_ref()).with_context(|| {
        format!(
            "starting {}. Record once from the app to have it fetched, install ffmpeg \
                 (https://ffmpeg.org/download.html), or set [finish] ffmpeg in clipper.toml",
            s.ffmpeg
        )
    })?;
    if !out.status.success() {
        bail!(
            "ffmpeg could not make {}: {}",
            job.output,
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(dir.join(&job.output))
}

/// One view's file: its size, its length and the box the game fills in it.
#[derive(Debug, Clone, Copy)]
struct Source {
    w: f32,
    h: f32,
    seconds: f32,
    game: Area,
}

/// Find black bars at the sides or the top and bottom, as a 4:3 game leaves
/// on a wide screen. `px` is gray frames of `w` by `h`; the result is the box
/// between the bars, as shares of the frame.
fn between_bars(px: &[u8], w: usize, h: usize) -> Area {
    const BLACK: u8 = 12;
    let full = Area::new(0.0, 0.0, 1.0, 1.0);
    let frames: Vec<&[u8]> = px.chunks_exact(w * h).collect();
    let col = |x: usize| frames.iter().all(|f| (0..h).all(|y| f[y * w + x] <= BLACK));
    let row = |y: usize| {
        frames
            .iter()
            .all(|f| f[y * w..(y + 1) * w].iter().all(|&p| p <= BLACK))
    };
    let l = (0..w).take_while(|&x| col(x)).count();
    let r = (0..w).rev().take_while(|&x| col(x)).count();
    let t = (0..h).take_while(|&y| row(y)).count();
    let b = (0..h).rev().take_while(|&y| row(y)).count();
    // Real bars come in pairs. Anything else is a dark picture.
    let pair = |a: usize, b: usize, n: usize| a.abs_diff(b) <= 2 && a + b < n / 2;
    let (l, r) = if pair(l, r, w) { (l, r) } else { (0, 0) };
    let (t, b) = if pair(t, b, h) { (t, b) } else { (0, 0) };
    if frames.is_empty() {
        return full;
    }
    Area {
        l: l as f32 / w as f32,
        t: t as f32 / h as f32,
        r: 1.0 - r as f32 / w as f32,
        b: 1.0 - b as f32 / h as f32,
    }
}

fn source(file: &Path, s: &FinishSettings) -> Result<Source> {
    let info = crate::player::probe(Path::new(&s.ffprobe), file)?;
    let (w, h) = (320, 180);
    let px = crate::tools::command(&s.ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-i"])
        .arg(file)
        .args(["-frames:v", "4", "-vf"])
        .arg(format!("fps=1,scale={w}:{h},format=gray"))
        .args(["-f", "rawvideo", "-"])
        .stdin(std::process::Stdio::null())
        .output()
        .map(|o| o.stdout)
        .unwrap_or_default();
    Ok(Source {
        w: info.width as f32,
        h: info.height as f32,
        seconds: info.seconds,
        game: between_bars(&px, w, h),
    })
}

/// Where a view's picture ends up when it is scaled by `kx`, `ky` with its
/// top left corner at `x`, `y`, cut off at `cell`.
fn landed(v: &Source, (kx, ky): (f32, f32), (x, y): (f32, f32), cell: Area) -> Area {
    Area {
        l: (x + v.game.l * v.w * kx).max(cell.l),
        t: (y + v.game.t * v.h * ky).max(cell.t),
        r: (x + v.game.r * v.w * kx).min(cell.r),
        b: (y + v.game.b * v.h * ky).min(cell.b),
    }
}

/// The finished video as the overlay sees it: what [`job`]'s filters do to
/// each view of `take`.
fn stage(clip: &RecordedClip, fmt: Format, take: &Take, views: &[Source]) -> looks::Stage {
    let (w, h) = match fmt {
        Format::Vertical => (1080.0, 1920.0),
        _ => (1920.0, 1080.0),
    };
    let fit = |v: &Source, cell: Area| {
        let k = (cell.w() / v.w).min(cell.h() / v.h);
        let at = (
            cell.l + (cell.w() - v.w * k) / 2.0,
            cell.t + (cell.h() - v.h * k) / 2.0,
        );
        landed(v, (k, k), at, cell)
    };
    let whole = Area::new(0.0, 0.0, w, h);
    // Cut to the game, as [`over_itself`] does.
    let game_only = |v: &Source, cell: Area| {
        let game = without_bars(v.game);
        let (gw, gh) = (game.w() * v.w, game.h() * v.h);
        let k = (cell.w() / gw).min(cell.h() / gh);
        let (x, y) = cell.centre();
        Area::new(x - gw * k / 2.0, y - gh * k / 2.0, gw * k, gh * k)
    };
    let half = |v: &Source, x: f32| match fmt {
        Format::Vertical => {
            let cell = Area::new(0.0, 960.0 * x, 1080.0, 960.0);
            let crop = v.w.min(v.h * 9.0 / 8.0);
            let k = (1080.0 / crop, 960.0 / v.h);
            landed(v, k, (-(v.w - crop) / 2.0 * k.0, cell.t), cell)
        }
        _ => game_only(v, Area::new(960.0 * x, 0.0, 960.0, h)),
    };
    let seconds = |frames: u32| frames as f32 / FPS as f32;
    let shown = |view: usize, picture: Area, from: u32, to: u32| looks::Shown {
        name: clip.povs[view].name.clone(),
        picture,
        from: seconds(from),
        to: seconds(to),
    };
    let total = take.frames();
    let mut out: Vec<looks::Shown> = Vec::new();
    // The view the last box is about, to carry it on over a cut.
    let mut open = None;
    let mut at = 0;
    if fmt != Format::Sequence
        && let Some(first) = take.pieces.first()
    {
        let v = &views[first.view];
        let picture = match first.beside {
            Some(_) => half(v, 0.0),
            None => game_only(v, whole),
        };
        out.push(shown(first.view, picture, 0, total));
    }
    for p in &take.pieces {
        let end = at + p.frames;
        let now = match fmt {
            Format::Sequence => Some(p.view),
            _ => p.beside.map(|b| b.0),
        };
        match (now, out.last_mut()) {
            (Some(v), Some(l)) if open == Some(v) => l.to = seconds(end),
            (Some(v), _) if fmt == Format::Sequence => {
                out.push(shown(v, fit(&views[v], whole), at, end))
            }
            (Some(v), _) => out.push(shown(v, half(&views[v], 1.0), at, end)),
            (None, _) => {}
        }
        open = now;
        at = end;
    }
    looks::Stage {
        format: fmt,
        w,
        h,
        seconds: seconds(total),
        views: out,
    }
}

/// The overlay in the settings, with the older `caption = false` applied.
fn wanted(s: &FinishSettings) -> Overlay {
    let mut o = s.overlay.clone();
    if !s.caption {
        o.look = CaptionLook::Off;
    }
    o
}

/// Make every format in the settings for one clip. Returns the files made.
pub fn finish_clip(
    clip: &RecordedClip,
    dir: &Path,
    s: &FinishSettings,
    assets: &Assets,
    outro: Option<&Outro>,
) -> Result<Vec<PathBuf>> {
    let o = wanted(s);
    let drawn = o.look != CaptionLook::Off || o.watermark.is_on();
    let sources: Vec<Source> = clip
        .povs
        .iter()
        .map(|p| source(&dir.join(&p.file), s))
        .collect::<Result<_>>()?;
    let lengths: Vec<f32> = sources.iter().map(|v| v.seconds).collect();
    let words = looks::Words {
        player: clip.attacker.clone(),
        title: clip.title.clone(),
        score: clip.score,
    };
    let mut made = Vec::new();
    for &fmt in &s.formats {
        let Some(take) = cut::take(clip, fmt, &lengths, s.cut) else {
            continue;
        };
        let track = drawn
            .then(|| {
                let st = stage(clip, fmt, &take, &sources);
                let seconds = st.seconds;
                let scene = looks::build(&st, &words, &o, assets);
                Track::new(scene, FPS as f32, 0.0, seconds)
            })
            .flatten();
        made.push(run_job(
            &job(clip, fmt, &take, &sources, s, track, outro),
            dir,
            s,
        )?);
    }
    Ok(made)
}

/// One frame of a clip as a finished video shows it, without the overlay:
/// the backdrop for the Overlay page. `w` by `h` RGBA pixels, and what the
/// overlay needs to know about the video.
pub fn still(
    clip: &RecordedClip,
    dir: &Path,
    fmt: Format,
    s: &FinishSettings,
    at: f32,
    (w, h): (u32, u32),
) -> Result<(Vec<u8>, looks::Stage)> {
    let mut one = clip.clone();
    one.povs.truncate(2);
    // Only the picture is wanted.
    one.povs.iter_mut().for_each(|p| p.has_audio = false);
    let sources: Vec<Source> = one
        .povs
        .iter()
        .map(|p| source(&dir.join(&p.file), s))
        .collect::<Result<_>>()?;
    let lengths: Vec<f32> = sources.iter().map(|v| v.seconds).collect();
    let take = cut::take(&one, fmt, &lengths, false).context("this clip has only one view")?;
    let j = job(&one, fmt, &take, &sources, s, None, None);
    let filter = j
        .args
        .iter()
        .position(|a| a == "-filter_complex")
        .context("no filter")?;
    let graph = format!("{};[v]scale={w}:{h}[small]", j.args[filter + 1]);
    let out = crate::tools::command(&s.ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-nostdin"])
        .args(&j.args[..filter])
        .args(["-filter_complex", &graph, "-map", "[small]", "-an"])
        .args(["-ss", &format!("{at:.2}"), "-frames:v", "1"])
        .args(["-pix_fmt", "rgba", "-f", "rawvideo", "-"])
        .current_dir(dir)
        .stdin(std::process::Stdio::null())
        .output()
        .context("starting ffmpeg")?;
    if out.stdout.len() != (w * h * 4) as usize {
        bail!(
            "ffmpeg made no picture: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok((out.stdout, stage(&one, fmt, &take, &sources)))
}

/// What `cs2clip record` wrote to `recorded.json` in the output folder.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Recorded {
    pub clips: Vec<RecordedClip>,
    /// Join the finished clips into one video too.
    #[serde(default)]
    pub montage: bool,
}

pub const RECORDED_FILE: &str = "recorded.json";

impl Recorded {
    pub fn save(&self, dir: &Path) -> Result<()> {
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join(RECORDED_FILE), serde_json::to_string_pretty(self)?)
            .with_context(|| format!("writing {}", dir.join(RECORDED_FILE).display()))
    }

    pub fn load(dir: &Path) -> Result<Recorded> {
        let p = dir.join(RECORDED_FILE);
        let text =
            std::fs::read_to_string(&p).with_context(|| format!("reading {}", p.display()))?;
        serde_json::from_str(&text).with_context(|| format!("parsing {}", p.display()))
    }
}

/// Finish every clip listed in `dir/recorded.json`, and the montage when
/// asked. The montage puts the best moment last. Returns the files made.
pub fn finish_all(
    dir: &Path,
    s: &FinishSettings,
    log: &mut dyn FnMut(&str),
) -> Result<Vec<PathBuf>> {
    let mut rec = Recorded::load(dir)?;
    let mut made = Vec::new();
    let assets = Assets::load(Path::new(&s.ffmpeg), &s.font, &wanted(s), log);
    let outro = match s.overlay.outro {
        true => Outro::make(Path::new(&s.ffmpeg), &s.formats)
            .inspect_err(|e| log(&format!("leaving the outro out: {e:#}")))
            .ok(),
        false => None,
    };
    let mut learned = false;
    for clip in &mut rec.clips {
        let missing: Vec<&str> = clip
            .povs
            .iter()
            .filter(|p| !dir.join(&p.file).exists())
            .map(|p| p.file.as_str())
            .collect();
        if !missing.is_empty() {
            log(&format!(
                "skipping {}: missing {}",
                clip.id,
                missing.join(", ")
            ));
            continue;
        }
        for p in &mut clip.povs {
            p.has_audio = has_audio(s, &dir.join(&p.file));
        }
        if clip.beats.is_empty() {
            clip.beats = cut::recall(dir, clip);
            learned |= !clip.beats.is_empty();
        }
        log(&format!("finishing {}", clip.id));
        made.extend(finish_clip(clip, dir, s, &assets, outro.as_ref())?);
    }
    if learned {
        // The demo may be gone the next time.
        rec.save(dir)?;
    }
    if rec.montage {
        let mut order: Vec<&RecordedClip> = rec.clips.iter().collect();
        order.sort_by(|a, b| a.score.total_cmp(&b.score));
        for fmt in [Format::Sequence, Format::Vertical] {
            if !s.formats.contains(&fmt) {
                continue;
            }
            let mut files: Vec<Joined> = order
                .iter()
                .map(|c| c.output(fmt))
                .filter(|f| dir.join(f).exists())
                .map(|file| Joined {
                    has_audio: has_audio(s, &dir.join(&file)),
                    file,
                    stop: None,
                })
                .collect();
            if files.len() < 2 {
                continue;
            }
            // One outro, at the end of them all.
            let before_last = files.len() - 1;
            for f in &mut files[..before_last] {
                let path = dir.join(&f.file);
                if outro.is_some() && made.contains(&path) {
                    let info = crate::player::probe(Path::new(&s.ffprobe), &path)?;
                    f.stop = Some((info.seconds - outro::SECONDS).max(0.1));
                }
            }
            let name = format!("montage{}.mp4", fmt.suffix());
            log(&format!("joining {} clips into {name}", files.len()));
            if let Some(j) = montage_job(&files, fmt, &name, s) {
                made.push(run_job(&j, dir, s)?);
            }
        }
    }
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(n: usize) -> RecordedClip {
        let mut povs = vec![RecordedPov {
            role: PovRole::Killer,
            name: "alice".into(),
            file: "k.mp4".into(),
            goto_tick: 1000,
            has_audio: true,
        }];
        if n > 1 {
            povs.push(RecordedPov {
                role: PovRole::Victim,
                name: "bob".into(),
                file: "v.mp4".into(),
                goto_tick: 1128,
                has_audio: true,
            });
        }
        RecordedClip {
            id: "01_r3_alice_1200".into(),
            score: 87.4,
            attacker: "alice".into(),
            title: "1v2 clutch · peek".into(),
            tick_rate: 64.0,
            povs,
            beats: vec![],
        }
    }

    fn whole(c: &RecordedClip, fmt: Format, views: &[Source]) -> Option<Take> {
        let lengths: Vec<f32> = views.iter().map(|v| v.seconds).collect();
        cut::take(c, fmt, &lengths, false)
    }

    fn plain_job(c: &RecordedClip, fmt: Format) -> Option<Job> {
        let views = sources(c.povs.len());
        let take = whole(c, fmt, &views)?;
        let s = FinishSettings::default();
        Some(job(c, fmt, &take, &views, &s, None, None))
    }

    fn plain_stage(c: &RecordedClip, fmt: Format) -> looks::Stage {
        let views = sources(c.povs.len());
        stage(c, fmt, &whole(c, fmt, &views).unwrap(), &views)
    }

    #[test]
    fn side_by_side_needs_a_victim() {
        assert!(plain_job(&clip(1), Format::SideBySide).is_none());
        let j = plain_job(&clip(2), Format::SideBySide).unwrap();
        assert_eq!(j.output, "01_r3_alice_1200_side_by_side.mp4");
        // The victim starts 128 ticks (2 s) after the killer.
        let f = &j.args[j.args.iter().position(|a| a == "-filter_complex").unwrap() + 1];
        assert!(f.contains("start_mode=clone:start=120:"), "{f}");
        assert!(j.args.contains(&"[aout]".to_string()));
    }

    #[test]
    fn sequence_drops_sound_when_one_view_has_none() {
        let mut c = clip(2);
        let sound = "[aout]".to_string();
        let j = plain_job(&c, Format::Sequence).unwrap();
        assert!(j.args.contains(&sound));
        c.povs[1].has_audio = false;
        let j = plain_job(&c, Format::Sequence).unwrap();
        assert!(j.args.contains(&"-an".to_string()));
        assert_eq!(j.output, "01_r3_alice_1200.mp4");
        // Side by side only the killer is heard.
        let j = plain_job(&c, Format::SideBySide).unwrap();
        assert!(j.args.contains(&sound));
    }

    #[test]
    fn finds_the_bars_beside_a_4_3_picture() {
        let (w, h) = (320, 180);
        let mut px = vec![0u8; w * h * 2];
        for (i, p) in px.iter_mut().enumerate() {
            let x = i % w;
            if (40..280).contains(&x) {
                *p = 120;
            }
        }
        let a = between_bars(&px, w, h);
        assert_eq!((a.l, a.t, a.r, a.b), (0.125, 0.0, 0.875, 1.0));
        // One dark side is part of the picture.
        for (i, p) in px.iter_mut().enumerate() {
            if i % w >= 280 {
                *p = 120;
            }
        }
        assert_eq!(between_bars(&px, w, h), Area::new(0.0, 0.0, 1.0, 1.0));
        assert_eq!(between_bars(&[], w, h), Area::new(0.0, 0.0, 1.0, 1.0));
    }

    fn sources(n: usize) -> Vec<Source> {
        vec![
            Source {
                w: 1920.0,
                h: 1080.0,
                seconds: 8.0,
                game: Area::new(0.125, 0.0, 0.75, 1.0),
            };
            n
        ]
    }

    #[test]
    fn the_overlay_knows_where_each_view_lands() {
        let c = clip(2);
        let st = plain_stage(&c, Format::Sequence);
        assert_eq!(st.seconds, 16.0);
        assert_eq!(st.views[0].picture, Area::new(240.0, 0.0, 1440.0, 1080.0));
        assert_eq!((st.views[1].from, st.views[1].to), (8.0, 16.0));
        let st = plain_stage(&c, Format::SideBySide);
        assert_eq!(st.seconds, 8.0);
        // Without its black bars each is as wide as its half.
        for (i, v) in st.views.iter().enumerate() {
            let p = v.picture;
            let near = |a: f32, b: f32, by: f32| (a - b).abs() < by;
            assert!(near(p.l, 960.0 * i as f32, 0.1) && near(p.w(), 960.0, 0.1));
            assert!(near(p.h(), 720.0, 8.0) && near(p.centre().1, 540.0, 0.1));
        }
        let st = plain_stage(&c, Format::Vertical);
        assert_eq!(st.views[1].picture, Area::new(0.0, 960.0, 1080.0, 960.0));
        // Alone it is as wide as the video, without its black bars.
        let st = plain_stage(&clip(1), Format::Vertical);
        let p = st.views[0].picture;
        assert_eq!(p.w(), 1080.0);
        assert!(
            (p.h() - 818.0).abs() < 2.0 && p.centre().1 == 960.0,
            "{p:?}"
        );
    }

    #[test]
    fn each_victim_is_named_beside_their_own_kill() {
        let mut c = clip(2);
        c.povs.push(RecordedPov {
            name: "cem".into(),
            goto_tick: 1000 + 20 * 64,
            ..c.povs[1].clone()
        });
        let beat = |s: u32, victim: Option<&str>| Beat {
            tick: 1000 + s * 64,
            victim: victim.map(String::from),
        };
        c.beats = vec![beat(6, Some("bob")), beat(24, Some("cem")), beat(40, None)];
        let views = [60.0, 5.6, 5.6].map(|seconds| Source {
            seconds,
            ..sources(1)[0]
        });
        let take = cut::take(&c, Format::SideBySide, &[60.0, 5.6, 5.6], true).unwrap();
        let st = stage(&c, Format::SideBySide, &take, &views);
        let names: Vec<&str> = st.views.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["alice", "bob", "cem"]);
        assert_eq!(st.views[1].to, st.views[2].from);
        // The last stretch has no victim to show.
        assert!(st.views[2].to < st.seconds - 5.0, "{:?}", st.views);
        let scene = looks::build(
            &st,
            &Default::default(),
            &Overlay::default(),
            &Assets::default(),
        );
        let label = &scene.items[2];
        assert!(label.from > st.views[2].from && label.to <= st.views[2].to);
    }

    #[test]
    fn the_overlay_goes_in_as_the_last_input() {
        let s = FinishSettings::default();
        let c = clip(2);
        for fmt in [Format::Sequence, Format::SideBySide, Format::Vertical] {
            let st = plain_stage(&c, fmt);
            let words = looks::Words {
                player: "alice".into(),
                title: c.title.clone(),
                score: c.score,
            };
            let scene = looks::build(&st, &words, &s.overlay, &Assets::default());
            let track = Track::new(scene, 60.0, 0.0, 8.0);
            let views = sources(2);
            let take = whole(&c, fmt, &views).unwrap();
            let all = job(&c, fmt, &take, &views, &s, track, None).args.join(" ");
            // Two views, and the sound of what is heard.
            let n = if fmt == Format::Sequence { 4 } else { 3 };
            assert_eq!(all.matches("-i ").count(), n + 1, "{all}");
            let last = all.rfind("-i ").unwrap();
            assert!(all[last..].starts_with("-i pipe:0"), "{all}");
            assert!(all.contains(&format!("[game][{n}:v]overlay=")), "{all}");
            assert_eq!(all.matches("[v] ").count(), 2, "{all}");
        }
        let off = FinishSettings {
            caption: false,
            ..Default::default()
        };
        assert_eq!(wanted(&off).look, CaptionLook::Off);
    }

    fn ffmpeg_ok() -> bool {
        std::process::Command::new("ffmpeg")
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
    }

    /// A short test video with a tone, like a screen recording.
    fn fake_recording(dir: &Path, name: &str, secs: u32, color: &str) {
        let st = std::process::Command::new("ffmpeg")
            .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
            .arg(format!("color=c={color}:s=640x360:r=30:d={secs}"))
            .args(["-f", "lavfi", "-i"])
            .arg(format!("sine=frequency=440:duration={secs}"))
            .args([
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-c:a",
                "aac",
                "-shortest",
                name,
            ])
            .current_dir(dir)
            .status()
            .unwrap();
        assert!(st.success());
    }

    fn probe(dir: &Path, file: &str) -> String {
        let o = std::process::Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_type,width,height",
                "-of",
                "csv=p=0",
                file,
            ])
            .current_dir(dir)
            .output()
            .unwrap();
        String::from_utf8(o.stdout).unwrap()
    }

    fn seconds(dir: &Path, file: &str) -> f32 {
        crate::player::probe(Path::new("ffprobe"), &dir.join(file))
            .unwrap()
            .seconds
    }

    /// A folder with two recorded views, or None without ffmpeg.
    fn recorded(killer: u32, victim: u32) -> Option<(tempfile::TempDir, RecordedClip)> {
        if !ffmpeg_ok() {
            eprintln!("ffmpeg not found, skipping");
            return None;
        }
        let dir = tempfile::tempdir().unwrap();
        fake_recording(dir.path(), "k.mp4", killer, "red");
        fake_recording(dir.path(), "v.mp4", victim, "blue");
        Some((dir, clip(2)))
    }

    fn quick() -> FinishSettings {
        let mut s = FinishSettings {
            crf: 40,
            ..Default::default()
        };
        s.overlay.outro = false;
        s
    }

    /// Runs the real ffmpeg when it is installed.
    #[test]
    fn makes_every_format_with_ffmpeg() {
        let Some((dir, mut c)) = recorded(3, 2) else {
            return;
        };
        let s = quick();
        for p in &mut c.povs {
            p.has_audio = has_audio(&s, &dir.path().join(&p.file));
            assert!(p.has_audio);
        }
        let made = finish_clip(&c, dir.path(), &s, &Assets::default(), None).unwrap();
        assert_eq!(made.len(), 3);
        // The overlay adds nothing to the length: 3 s and 2 s.
        for (f, want) in [("", 5.0), ("_side_by_side", 3.0), ("_vertical", 3.0)] {
            let got = seconds(dir.path(), &format!("01_r3_alice_1200{f}.mp4"));
            assert!((got - want).abs() < 0.04, "{f}: {got}");
        }
        let seq = probe(dir.path(), "01_r3_alice_1200.mp4");
        assert!(seq.contains("1920,1080") && seq.contains("audio"), "{seq}");
        assert!(probe(dir.path(), "01_r3_alice_1200_side_by_side.mp4").contains("1920,1080"));
        assert!(probe(dir.path(), "01_r3_alice_1200_vertical.mp4").contains("1080,1920"));
        // A single view still gets a vertical cut.
        let one = RecordedClip {
            id: "solo".into(),
            ..clip(1)
        };
        finish_clip(&one, dir.path(), &s, &Assets::default(), None).unwrap();
        assert!(probe(dir.path(), "solo_vertical.mp4").contains("1080,1920"));
    }

    /// The loudest sample in each 10 ms of a video's sound.
    fn loudness(dir: &Path, file: &str) -> Vec<i16> {
        let o = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-i", file])
            .args(["-f", "s16le", "-ac", "1", "-ar", "48000", "-"])
            .current_dir(dir)
            .output()
            .unwrap();
        let samples: Vec<i16> = o
            .stdout
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b).saturating_abs())
            .collect();
        let loudest = |c: &[i16]| c.iter().copied().max().unwrap_or(0);
        samples.chunks(480).map(loudest).collect()
    }

    /// 20 s with kills at 6 s and 17 s become two stretches and the outro.
    #[test]
    fn cuts_the_quiet_time_and_adds_the_outro() {
        let Some((dir, mut c)) = recorded(20, 5) else {
            return;
        };
        c.beats = [6, 17]
            .map(|s| Beat {
                tick: 1000 + s * 64,
                victim: (s == 6).then(|| "bob".to_string()),
            })
            .to_vec();
        Recorded {
            clips: vec![c],
            montage: false,
        }
        .save(dir.path())
        .unwrap();
        let mut s = quick();
        s.formats = vec![Format::SideBySide];
        s.overlay.outro = true;
        let mut lines = Vec::new();
        let made = finish_all(dir.path(), &s, &mut |l| lines.push(l.to_string())).unwrap();
        assert_eq!(made.len(), 1, "{lines:?}");
        let file = "01_r3_alice_1200_side_by_side.mp4";
        // 0 to 8.6 and 13.6 to 20, less than two seconds of it saved at the
        // ends, and the part of the outro after the game.
        let after = outro::after() as f32 / FPS as f32;
        let game = 8.6 + 6.4;
        let got = seconds(dir.path(), file);
        assert!((got - game - after).abs() < 0.04, "{got}");
        let loud = loudness(dir.path(), file);
        let at = |t: f32| loud[(t * 100.0) as usize];
        assert!(at(4.0) > 2000 && at(12.0) > 2000);
        // Down and up again where it jumps, and out under the outro.
        let jump = loud[840..880].iter().min().unwrap();
        assert!(*jump < at(4.0) / 2, "{jump}");
        assert!(at(game - 0.1) < at(4.0) / 2 && at(game + 0.3) < 60);
        // The other way round from the same views.
        s.cut = false;
        s.overlay.outro = false;
        finish_all(dir.path(), &s, &mut |_| {}).unwrap();
        assert!((seconds(dir.path(), file) - 20.0).abs() < 0.04);
    }

    /// Through recorded.json, as `cs2clip finish` does.
    #[test]
    fn a_montage_has_one_outro() {
        let Some((dir, c)) = recorded(3, 2) else {
            return;
        };
        let one = RecordedClip {
            id: "solo".into(),
            ..clip(1)
        };
        Recorded {
            clips: vec![one, c],
            montage: true,
        }
        .save(dir.path())
        .unwrap();
        let mut s = quick();
        s.formats = vec![Format::Vertical];
        s.overlay.outro = true;
        let mut lines = Vec::new();
        let made = finish_all(dir.path(), &s, &mut |l| lines.push(l.to_string())).unwrap();
        assert!(made.iter().any(|p| p.ends_with("montage_vertical.mp4")));
        let streams = probe(dir.path(), "montage_vertical.mp4");
        assert!(streams.contains("1080,1920") && streams.contains("audio"));
        assert!(
            lines.iter().any(|l| l.contains("joining 2 clips")),
            "{lines:?}"
        );
        let got = seconds(dir.path(), "montage_vertical.mp4");
        let want = 3.0 - outro::COVER_S + 3.0 + outro::SECONDS - outro::COVER_S;
        assert!((got - want).abs() < 0.1, "{got} {want}");
    }
}
