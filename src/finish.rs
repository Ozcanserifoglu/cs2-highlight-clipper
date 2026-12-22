//! Turns the recorded POV files of a moment into finished videos with ffmpeg:
//! the views one after another, killer and victim side by side, and a 9:16
//! cut for TikTok, Shorts and Reels. Each can carry a caption with the
//! player, the moment and its score, and a watermark (see [`crate::overlay`]).
//!
//! The commands are built as argument lists, not shell strings, and run with
//! the output folder as the working folder, so file names never need quoting.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::detect::PovRole;
use crate::overlay::{self, Assets, CaptionLook, Overlay, looks, scene::Area, stream::Track};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    /// 1920x1080, the killer's view then each victim's.
    Sequence,
    /// 1920x1080, killer left and first victim right, in step.
    SideBySide,
    /// 1080x1920 for phones. Killer on top and first victim below, or the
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

const FIT_1080P: &str = "scale=1920:1080:force_original_aspect_ratio=decrease,pad=1920:1080:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=60";

/// Seconds the view at `i` starts after the killer's, from their ticks.
fn offset_s(clip: &RecordedClip, i: usize) -> f32 {
    let k = clip.povs[0].goto_tick as f32;
    let v = clip.povs[i].goto_tick as f32;
    ((v - k) / clip.tick_rate.max(1.0)).max(0.0)
}

/// Freeze the first frame for `start` seconds and the last frame for as long
/// as the other view needs.
fn line_up(start: f32) -> String {
    format!("tpad=start_mode=clone:start_duration={start:.3}:stop_mode=clone:stop_duration=600")
}

/// The ffmpeg runs that make `fmt` for this clip, or None when the clip has
/// too few views for it (side by side needs a victim).
pub fn job(
    clip: &RecordedClip,
    fmt: Format,
    s: &FinishSettings,
    overlay: Option<Track>,
) -> Option<Job> {
    if clip.povs.is_empty() || (fmt == Format::SideBySide && clip.povs.len() < 2) {
        return None;
    }
    let output = clip.output(fmt);
    let mut args: Vec<String> = Vec::new();
    let inputs: Vec<&RecordedPov> = match fmt {
        Format::Sequence => clip.povs.iter().collect(),
        _ => clip.povs.iter().take(2).collect(),
    };
    for p in &inputs {
        args.extend(["-i".into(), p.file.clone()]);
    }
    let (filter, audio) = match fmt {
        Format::Sequence => {
            let all_audio = inputs.iter().all(|p| p.has_audio);
            let mut f = String::new();
            for i in 0..inputs.len() {
                f.push_str(&format!("[{i}:v]{FIT_1080P}[v{i}];"));
                if all_audio {
                    f.push_str(&format!("[{i}:a]aresample=48000[a{i}];"));
                }
            }
            for i in 0..inputs.len() {
                f.push_str(&format!("[v{i}]"));
                if all_audio {
                    f.push_str(&format!("[a{i}]"));
                }
            }
            f.push_str(&format!(
                "concat=n={}:v=1:a={}[cat]",
                inputs.len(),
                u8::from(all_audio)
            ));
            if all_audio {
                f = f.replacen("[cat]", "[cat][aout]", 1);
            }
            f.push_str(";[cat]null[v]");
            (f, all_audio.then(|| "[aout]".to_string()))
        }
        Format::SideBySide => {
            let f = format!(
                "[0:v]scale=960:540:force_original_aspect_ratio=decrease,pad=960:540:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=60[a];\
                 [1:v]scale=960:540:force_original_aspect_ratio=decrease,pad=960:540:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=60,{}[b];\
                 [a][b]hstack=inputs=2:shortest=1,pad=1920:1080:0:270[v]",
                line_up(offset_s(clip, 1))
            );
            (f, inputs[0].has_audio.then(|| "0:a".to_string()))
        }
        Format::Vertical => {
            let half = "crop=min(iw\\,ih*9/8):ih,scale=1080:960,setsar=1,fps=60";
            let f = if inputs.len() >= 2 {
                format!(
                    "[0:v]{half}[a];[1:v]{half},{}[b];[a][b]vstack=inputs=2:shortest=1[v]",
                    line_up(offset_s(clip, 1))
                )
            } else {
                "[0:v]split[bg0][fg0];\
                 [bg0]scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920,boxblur=24:2[bg];\
                 [fg0]scale=1080:-2[fg];[bg][fg]overlay=(W-w)/2:(H-h)/2,setsar=1,fps=60[v]"
                    .to_string()
            };
            (f, inputs[0].has_audio.then(|| "0:a".to_string()))
        }
    };
    // The overlay is the last input, so the views keep their numbers.
    let mut filter = filter;
    if let Some(t) = &overlay {
        filter = filter.replace("[v]", "[game]");
        filter.push(';');
        filter.push_str(&t.filter("game", inputs.len(), "v"));
        args.extend(t.input());
    }
    args.extend([
        "-filter_complex".into(),
        filter,
        "-map".into(),
        "[v]".into(),
    ]);
    match audio {
        Some(a) => args.extend([
            "-map".into(),
            a,
            "-c:a".into(),
            "aac".into(),
            "-b:a".into(),
            "160k".into(),
        ]),
        None => args.push("-an".into()),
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
    Some(Job {
        output,
        args,
        overlay,
    })
}

/// Join finished videos of the same format into one, in the given order.
pub fn montage_job(
    files: &[(String, bool)],
    fmt: Format,
    output: &str,
    s: &FinishSettings,
) -> Option<Job> {
    if files.is_empty() {
        return None;
    }
    let (w, h) = match fmt {
        Format::Vertical => (1080, 1920),
        _ => (1920, 1080),
    };
    let all_audio = files.iter().all(|f| f.1);
    let mut args: Vec<String> = Vec::new();
    let mut f = String::new();
    for (i, (file, _)) in files.iter().enumerate() {
        args.extend(["-i".into(), file.clone()]);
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
/// each view.
fn stage(clip: &RecordedClip, fmt: Format, views: &[Source]) -> looks::Stage {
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
    let first = views.first().map_or(0.0, |v| v.seconds);
    let mut from = 0.0;
    let mut shown = Vec::new();
    for (i, (v, p)) in views.iter().zip(&clip.povs).enumerate() {
        let x = i as f32;
        let (picture, to) = match fmt {
            Format::Sequence => (fit(v, Area::new(0.0, 0.0, w, h)), from + v.seconds),
            Format::SideBySide => (fit(v, Area::new(960.0 * x, 270.0, 960.0, 540.0)), first),
            Format::Vertical if views.len() < 2 => (fit(v, Area::new(0.0, 0.0, w, h)), first),
            Format::Vertical => {
                let cell = Area::new(0.0, 960.0 * x, 1080.0, 960.0);
                let crop = v.w.min(v.h * 9.0 / 8.0);
                let k = (1080.0 / crop, 960.0 / v.h);
                (
                    landed(v, k, (-(v.w - crop) / 2.0 * k.0, cell.t), cell),
                    first,
                )
            }
        };
        shown.push(looks::Shown {
            name: p.name.clone(),
            picture,
            from,
            to,
        });
        if fmt == Format::Sequence {
            from = to;
        }
    }
    looks::Stage {
        format: fmt,
        w,
        h,
        seconds: if fmt == Format::Sequence { from } else { first },
        views: shown,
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
) -> Result<Vec<PathBuf>> {
    let o = wanted(s);
    let drawn = o.look != CaptionLook::Off || o.watermark.is_on();
    let sources: Vec<Source> = if drawn {
        clip.povs
            .iter()
            .map(|p| source(&dir.join(&p.file), s))
            .collect::<Result<_>>()?
    } else {
        Vec::new()
    };
    let words = looks::Words {
        player: clip.attacker.clone(),
        title: clip.title.clone(),
        score: clip.score,
    };
    let mut made = Vec::new();
    for &fmt in &s.formats {
        let track = drawn
            .then(|| {
                let n = if fmt == Format::Sequence {
                    usize::MAX
                } else {
                    2
                };
                let st = stage(clip, fmt, &sources[..sources.len().min(n)]);
                let seconds = st.seconds;
                Track::new(looks::build(&st, &words, &o, assets), 60.0, 0.0, seconds)
            })
            .flatten();
        if let Some(j) = job(clip, fmt, s, track) {
            made.push(run_job(&j, dir, s)?);
        }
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
    let sources: Vec<Source> = one
        .povs
        .iter()
        .map(|p| source(&dir.join(&p.file), s))
        .collect::<Result<_>>()?;
    let j = job(&one, fmt, s, None).context("this clip has only one view")?;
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
    Ok((out.stdout, stage(&one, fmt, &sources)))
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
        log(&format!("finishing {}", clip.id));
        made.extend(finish_clip(clip, dir, s, &assets)?);
    }
    if rec.montage {
        let mut order: Vec<&RecordedClip> = rec.clips.iter().collect();
        order.sort_by(|a, b| a.score.total_cmp(&b.score));
        for fmt in [Format::Sequence, Format::Vertical] {
            if !s.formats.contains(&fmt) {
                continue;
            }
            let files: Vec<(String, bool)> = order
                .iter()
                .map(|c| c.output(fmt))
                .filter(|f| dir.join(f).exists())
                .map(|f| {
                    let audio = has_audio(s, &dir.join(&f));
                    (f, audio)
                })
                .collect();
            if files.len() < 2 {
                continue;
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
        }
    }

    #[test]
    fn side_by_side_needs_a_victim() {
        let s = FinishSettings::default();
        assert!(job(&clip(1), Format::SideBySide, &s, None).is_none());
        let j = job(&clip(2), Format::SideBySide, &s, None).unwrap();
        assert_eq!(j.output, "01_r3_alice_1200_side_by_side.mp4");
        // The victim starts 128 ticks (2 s) after the killer.
        let f = &j.args[j.args.iter().position(|a| a == "-filter_complex").unwrap() + 1];
        assert!(f.contains("start_duration=2.000"), "{f}");
        assert!(j.args.contains(&"0:a".to_string()));
    }

    #[test]
    fn sequence_drops_sound_when_one_view_has_none() {
        let s = FinishSettings::default();
        let mut c = clip(2);
        assert!(
            job(&c, Format::Sequence, &s, None)
                .unwrap()
                .args
                .contains(&"[aout]".to_string())
        );
        c.povs[1].has_audio = false;
        let j = job(&c, Format::Sequence, &s, None).unwrap();
        assert!(j.args.contains(&"-an".to_string()));
        assert_eq!(j.output, "01_r3_alice_1200.mp4");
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
        let st = stage(&c, Format::Sequence, &sources(2));
        assert_eq!(st.seconds, 16.0);
        assert_eq!(st.views[0].picture, Area::new(240.0, 0.0, 1440.0, 1080.0));
        assert_eq!((st.views[1].from, st.views[1].to), (8.0, 16.0));
        let st = stage(&c, Format::SideBySide, &sources(2));
        assert_eq!(st.seconds, 8.0);
        assert_eq!(st.views[1].picture, Area::new(1080.0, 270.0, 720.0, 540.0));
        let st = stage(&c, Format::Vertical, &sources(2));
        assert_eq!(st.views[1].picture, Area::new(0.0, 960.0, 1080.0, 960.0));
    }

    #[test]
    fn the_overlay_goes_in_as_the_last_input() {
        let s = FinishSettings::default();
        let c = clip(2);
        for fmt in [Format::Sequence, Format::SideBySide, Format::Vertical] {
            let st = stage(&c, fmt, &sources(2));
            let words = looks::Words {
                player: "alice".into(),
                title: c.title.clone(),
                score: c.score,
            };
            let scene = looks::build(&st, &words, &s.overlay, &Assets::default());
            let j = job(&c, fmt, &s, Track::new(scene, 60.0, 0.0, 8.0)).unwrap();
            let all = j.args.join(" ");
            assert!(all.contains("-i k.mp4 -i v.mp4 -f rawvideo"), "{all}");
            assert!(all.contains("[game][2:v]overlay="), "{all}");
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

    /// Runs the real ffmpeg when it is installed.
    #[test]
    fn makes_every_format_with_ffmpeg() {
        if !ffmpeg_ok() {
            eprintln!("ffmpeg not found, skipping");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        fake_recording(dir.path(), "k.mp4", 3, "red");
        fake_recording(dir.path(), "v.mp4", 2, "blue");
        let s = FinishSettings {
            crf: 30,
            ..Default::default()
        };
        let mut c = clip(2);
        for p in &mut c.povs {
            p.has_audio = has_audio(&s, &dir.path().join(&p.file));
            assert!(p.has_audio);
        }
        let made = finish_clip(&c, dir.path(), &s, &Assets::default()).unwrap();
        assert_eq!(made.len(), 3);
        // The overlay adds nothing to the length: 3 s and 2 s.
        for (f, want) in [("", 5.0), ("_side_by_side", 3.0), ("_vertical", 3.0)] {
            let file = dir.path().join(format!("01_r3_alice_1200{f}.mp4"));
            let info = crate::player::probe(Path::new("ffprobe"), &file).unwrap();
            assert!((info.seconds - want).abs() < 0.04, "{f}: {info:?}");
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
        finish_clip(&one, dir.path(), &s, &Assets::default()).unwrap();
        assert!(probe(dir.path(), "solo_vertical.mp4").contains("1080,1920"));

        // Through recorded.json, as `cs2clip finish` does, with a montage.
        let rec = Recorded {
            clips: vec![one, c],
            montage: true,
        };
        rec.save(dir.path()).unwrap();
        let mut lines = Vec::new();
        let made = finish_all(dir.path(), &s, &mut |l| lines.push(l.to_string())).unwrap();
        assert!(made.iter().any(|p| p.ends_with("montage.mp4")));
        assert!(probe(dir.path(), "montage.mp4").contains("audio"));
        assert!(probe(dir.path(), "montage_vertical.mp4").contains("1080,1920"));
        assert!(
            lines.iter().any(|l| l.contains("joining 2 clips")),
            "{lines:?}"
        );
    }
}
