//! Turns the recorded POV files of a moment into finished videos with ffmpeg:
//! the views one after another, killer and victim side by side, and a 9:16
//! cut for TikTok, Shorts and Reels. Each can carry a caption with the
//! player, the moment and its score.
//!
//! The commands are built as argument lists, not shell strings, and run with
//! the output folder as the working folder, so file names never need quoting.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::detect::PovRole;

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
    /// Font file for the caption. Empty: a bold system font.
    pub font: String,
    /// x264 quality, lower is better and bigger. 18 looks like the source.
    pub crf: u32,
    pub ffmpeg: String,
    pub ffprobe: String,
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
    pub fn caption(&self) -> String {
        format!("{}\n{}  ·  {:.0}", self.attacker, self.title, self.score)
    }

    pub fn output(&self, f: Format) -> String {
        format!("{}{}.mp4", self.id, f.suffix())
    }
}

/// One ffmpeg run: arguments after `ffmpeg`, and the file it makes.
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub output: String,
    pub args: Vec<String>,
    /// Caption text to write to `<output>.txt` before running.
    pub caption: Option<String>,
}

/// Escape a value for an ffmpeg filter option and quote it.
fn filter_value(s: &str) -> String {
    let s = s.replace('\\', "/").replace('\'', "").replace(':', "\\:");
    format!("'{s}'")
}

/// A bold font that exists on this PC, for captions.
pub fn system_font() -> Option<PathBuf> {
    [
        r"C:\Windows\Fonts\arialbd.ttf",
        r"C:\Windows\Fonts\segoeuib.ttf",
        r"C:\Windows\Fonts\arial.ttf",
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        "/Library/Fonts/Arial Bold.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/freefont/FreeSansBold.ttf",
    ]
    .iter()
    .map(PathBuf::from)
    .find(|p| p.exists())
}

fn drawtext(font: &str, textfile: &str, vertical: bool, y: &str) -> String {
    let size = if vertical { "w/18" } else { "h/24" };
    format!(
        "drawtext=fontfile={}:textfile={}:fontcolor=white:fontsize={size}:line_spacing=8:\
         box=1:boxcolor=black@0.55:boxborderw=18:x=(w-text_w)/2:y={y}",
        filter_value(font),
        filter_value(textfile)
    )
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
    font: Option<&str>,
) -> Option<Job> {
    if clip.povs.is_empty() || (fmt == Format::SideBySide && clip.povs.len() < 2) {
        return None;
    }
    let output = clip.output(fmt);
    let textfile = format!("{output}.txt");
    let cap = |vertical: bool, y: &str| {
        font.filter(|_| s.caption)
            .map(|f| format!(",{}", drawtext(f, &textfile, vertical, y)))
            .unwrap_or_default()
    };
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
            f.push_str(&format!(";[cat]null{}[v]", cap(false, "h*0.05")));
            (f, all_audio.then(|| "[aout]".to_string()))
        }
        Format::SideBySide => {
            let f = format!(
                "[0:v]scale=960:540:force_original_aspect_ratio=decrease,pad=960:540:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=60[a];\
                 [1:v]scale=960:540:force_original_aspect_ratio=decrease,pad=960:540:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=60,{}[b];\
                 [a][b]hstack=inputs=2:shortest=1,pad=1920:1080:0:270{}[v]",
                line_up(offset_s(clip, 1)),
                cap(false, "h*0.06")
            );
            (f, inputs[0].has_audio.then(|| "0:a".to_string()))
        }
        Format::Vertical => {
            let half = "crop=min(iw\\,ih*9/8):ih,scale=1080:960,setsar=1,fps=60";
            let f = if inputs.len() >= 2 {
                format!(
                    "[0:v]{half}[a];[1:v]{half},{}[b];[a][b]vstack=inputs=2:shortest=1{}[v]",
                    line_up(offset_s(clip, 1)),
                    cap(true, "(h-text_h)/2")
                )
            } else {
                format!(
                    "[0:v]split[bg0][fg0];\
                     [bg0]scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920,boxblur=24:2[bg];\
                     [fg0]scale=1080:-2[fg];[bg][fg]overlay=(W-w)/2:(H-h)/2,setsar=1,fps=60{}[v]",
                    cap(true, "h*0.18")
                )
            };
            (f, inputs[0].has_audio.then(|| "0:a".to_string()))
        }
    };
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
    let caption = (s.caption && font.is_some()).then(|| clip.caption());
    Some(Job {
        output,
        args,
        caption,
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
        caption: None,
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
    if let Some(text) = &job.caption {
        std::fs::write(dir.join(format!("{}.txt", job.output)), text)?;
    }
    let out = crate::tools::command(&s.ffmpeg)
        .args(["-y", "-hide_banner", "-loglevel", "error", "-nostdin"])
        .args(&job.args)
        .current_dir(dir)
        .output()
        .with_context(|| {
            format!(
                "starting {}. Record once from the app to have it fetched, install ffmpeg \
                 (https://ffmpeg.org/download.html), or set [finish] ffmpeg in clipper.toml",
                s.ffmpeg
            )
        })?;
    if job.caption.is_some() {
        let _ = std::fs::remove_file(dir.join(format!("{}.txt", job.output)));
    }
    if !out.status.success() {
        bail!(
            "ffmpeg could not make {}: {}",
            job.output,
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(dir.join(&job.output))
}

/// Make every format in the settings for one clip. Returns the files made.
pub fn finish_clip(clip: &RecordedClip, dir: &Path, s: &FinishSettings) -> Result<Vec<PathBuf>> {
    let font = if s.font.is_empty() {
        system_font().map(|p| p.to_string_lossy().into_owned())
    } else {
        Some(s.font.clone())
    };
    let mut made = Vec::new();
    for &fmt in &s.formats {
        if let Some(j) = job(clip, fmt, s, font.as_deref()) {
            made.push(run_job(&j, dir, s)?);
        }
    }
    Ok(made)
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
        made.extend(finish_clip(clip, dir, s)?);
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
    fn caption_only_with_a_font() {
        let s = FinishSettings::default();
        assert!(
            job(&clip(1), Format::Vertical, &s, None)
                .unwrap()
                .caption
                .is_none()
        );
        let j = job(
            &clip(1),
            Format::Vertical,
            &s,
            Some(r"C:\Windows\Fonts\arialbd.ttf"),
        )
        .unwrap();
        assert_eq!(
            j.caption.as_deref(),
            Some("alice\n1v2 clutch · peek  ·  87")
        );
        let f = j.args.iter().find(|a| a.contains("drawtext")).unwrap();
        assert!(
            f.contains(r"fontfile='C\:/Windows/Fonts/arialbd.ttf'"),
            "{f}"
        );
        let off = FinishSettings {
            caption: false,
            ..Default::default()
        };
        assert!(
            job(&clip(1), Format::Vertical, &off, Some("x.ttf"))
                .unwrap()
                .caption
                .is_none()
        );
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
        let made = finish_clip(&c, dir.path(), &s).unwrap();
        assert_eq!(made.len(), 3);
        let seq = probe(dir.path(), "01_r3_alice_1200.mp4");
        assert!(seq.contains("1920,1080") && seq.contains("audio"), "{seq}");
        assert!(probe(dir.path(), "01_r3_alice_1200_side_by_side.mp4").contains("1920,1080"));
        assert!(probe(dir.path(), "01_r3_alice_1200_vertical.mp4").contains("1080,1920"));
        // No caption files left behind.
        assert!(!dir.path().join("01_r3_alice_1200.mp4.txt").exists());

        // A single view still gets a vertical cut.
        let one = RecordedClip {
            id: "solo".into(),
            ..clip(1)
        };
        finish_clip(&one, dir.path(), &s).unwrap();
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
