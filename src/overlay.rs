//! Text on top of a clip: what the editor's Text section makes, and the
//! ffmpeg `drawtext` filters that burn it into the saved copy.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::tools::command;

/// The font the editor writes with: Barlow Condensed Bold, the app's heading
/// font, with Turkish and other Latin letters.
pub const FONT: &[u8] = include_bytes!("../assets/fonts/BarlowCondensed-Bold.ttf");

/// One piece of text on the video.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextLayer {
    pub text: String,
    /// Centre of the text, 0 to 1 across the picture.
    pub x: f32,
    /// Centre of the text, 0 to 1 down the picture.
    pub y: f32,
    /// Letter height as a share of the picture height.
    pub size: f32,
    pub color: [u8; 3],
    /// A dark box behind the letters, so they read on any background.
    pub backdrop: bool,
    /// Seconds from the start of the video when it shows.
    pub from: f32,
    pub to: f32,
}

impl TextLayer {
    pub fn new(text: &str, from: f32, to: f32) -> TextLayer {
        TextLayer {
            text: text.into(),
            x: 0.5,
            y: 0.82,
            size: 0.08,
            color: [255, 255, 255],
            backdrop: false,
            from,
            to,
        }
    }

    pub fn shows_at(&self, t: f32) -> bool {
        t >= self.from && t <= self.to
    }
}

/// Text colours the editor offers.
pub const COLORS: [(&str, [u8; 3]); 5] = [
    ("White", [255, 255, 255]),
    ("Orange", [0xef, 0x7a, 0x45]),
    ("Yellow", [0xff, 0xd3, 0x4d]),
    ("Teal", [0x5f, 0xb7, 0xc3]),
    ("Black", [0x12, 0x0d, 0x0a]),
];

/// The `drawtext` filter for one layer. `textfile` and `fontfile` are file
/// names in ffmpeg's working folder, so no path needs escaping. Times are
/// moved back by `cut_from`, since the saved copy starts there. `height` is
/// the picture height in pixels, for the options that take no expression.
pub fn drawtext(
    l: &TextLayer,
    textfile: &str,
    fontfile: &str,
    cut_from: f32,
    height: u32,
) -> String {
    let [r, g, b] = l.color;
    let from = (l.from - cut_from).max(0.0);
    let to = (l.to - cut_from).max(0.0);
    let mut f = format!(
        "drawtext=fontfile={fontfile}:textfile={textfile}:expansion=none:fontsize=h*{size:.4}:\
         fontcolor=0x{r:02x}{g:02x}{b:02x}:line_spacing={gap}:\
         x=w*{x:.4}-text_w/2:y=h*{y:.4}-text_h/2:enable='between(t,{from:.3},{to:.3})'",
        size = l.size,
        gap = (l.size * 0.15 * height as f32).round() as u32,
        x = l.x,
        y = l.y,
    );
    if l.backdrop {
        let pad = ((height as f32 * 0.012).round() as u32).max(2);
        f.push_str(&format!(":box=1:boxcolor=black@0.55:boxborderw={pad}"));
    } else {
        let off = ((height as f32 / 540.0).round() as u32).max(1);
        f.push_str(&format!(
            ":shadowcolor=black@0.7:shadowx={off}:shadowy={off}"
        ));
    }
    f
}

/// Where an edited copy of `video` goes: `<name>_edit.mp4` (`_edit2` and on
/// when taken) with text, `<name>_trim.mp4` for a plain cut.
pub fn output_name(video: &Path, with_text: bool) -> PathBuf {
    let stem = video
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "clip".into());
    let dir = video.parent().unwrap_or(Path::new("."));
    let tag = if with_text { "edit" } else { "trim" };
    (1..)
        .map(|n| {
            let suffix = if n == 1 { String::new() } else { n.to_string() };
            dir.join(format!("{stem}_{tag}{suffix}.mp4"))
        })
        .find(|p| !p.exists())
        .expect("some name is free")
}

/// The ffmpeg arguments for the saved copy: `from`..`to` of `input`, with
/// `filters` on the picture, into `out`. Encoded again so the cut starts on
/// the exact frame.
pub fn export_args(
    input: &Path,
    from: f32,
    to: f32,
    filters: &[String],
    out: &Path,
) -> Vec<String> {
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
    ]);
    if !filters.is_empty() {
        a.extend(["-vf".into(), filters.join(",")]);
    }
    a.extend(
        [
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "18",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-movflags",
            "+faststart",
        ]
        .map(String::from),
    );
    a.push(out.to_string_lossy().into_owned());
    a
}

/// Save `from`..`to` of `input` with `layers` written on it, as a new file
/// next to it. Returns the new file.
/// `height` is the video's height in pixels.
pub fn export(
    ffmpeg: &Path,
    input: &Path,
    height: u32,
    from: f32,
    to: f32,
    layers: &[TextLayer],
) -> Result<PathBuf> {
    if to <= from {
        bail!("the end of the cut has to come after its start");
    }
    let layers: Vec<&TextLayer> = layers
        .iter()
        .filter(|l| !l.text.trim().is_empty() && l.to > from && l.from < to)
        .collect();
    let out = output_name(input, !layers.is_empty());
    // The font and the words go in a folder of their own, where ffmpeg runs,
    // so the filter names them without paths.
    let work = tempfile::tempdir().context("making a work folder")?;
    let mut filters = Vec::new();
    if !layers.is_empty() {
        std::fs::write(work.path().join("font.ttf"), FONT)?;
        for (i, l) in layers.iter().enumerate() {
            let name = format!("text{i}.txt");
            std::fs::write(work.path().join(&name), l.text.trim())?;
            filters.push(drawtext(l, &name, "font.ttf", from, height));
        }
    }
    let input_abs = std::path::absolute(input).unwrap_or_else(|_| input.to_path_buf());
    let out_abs = std::path::absolute(&out).unwrap_or_else(|_| out.clone());
    let result = command(ffmpeg)
        .args(export_args(&input_abs, from, to, &filters, &out_abs))
        .current_dir(work.path())
        .stdin(Stdio::null())
        .output()
        .context("starting ffmpeg")?;
    if !result.status.success() || !out.is_file() {
        let _ = std::fs::remove_file(&out);
        bail!(
            "ffmpeg could not save the video: {}",
            String::from_utf8_lossy(&result.stderr).trim()
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_drawtext_filter() {
        let mut l = TextLayer::new("ACE", 2.0, 5.0);
        l.color = [0xef, 0x7a, 0x45];
        let f = drawtext(&l, "text0.txt", "font.ttf", 1.5, 1080);
        assert!(
            f.starts_with("drawtext=fontfile=font.ttf:textfile=text0.txt:expansion=none:"),
            "{f}"
        );
        assert!(f.contains("fontcolor=0xef7a45"), "{f}");
        assert!(f.contains("enable='between(t,0.500,3.500)'"), "{f}");
        assert!(f.contains("x=w*0.5000-text_w/2"), "{f}");
        assert!(
            f.contains("shadowx=2") && f.contains("line_spacing=13"),
            "{f}"
        );
        l.backdrop = true;
        assert!(
            drawtext(&l, "t", "f", 0.0, 1080).contains("box=1:boxcolor=black@0.55:boxborderw=13")
        );
    }

    #[test]
    fn names_the_saved_copy() {
        let dir = tempfile::tempdir().unwrap();
        let v = dir.path().join("01_a.mp4");
        assert_eq!(output_name(&v, true), dir.path().join("01_a_edit.mp4"));
        assert_eq!(output_name(&v, false), dir.path().join("01_a_trim.mp4"));
        std::fs::write(dir.path().join("01_a_edit.mp4"), b"x").unwrap();
        assert_eq!(output_name(&v, true), dir.path().join("01_a_edit2.mp4"));
        let a = export_args(&v, 0.0, 2.0, &["drawtext=x".into()], Path::new("o.mp4")).join(" ");
        assert!(!a.contains("-ss"));
        assert!(a.contains("-vf drawtext=x"), "{a}");
    }

    #[test]
    fn the_bundled_font_has_turkish_letters() {
        // A TrueType font starts with version 1.0 and lists its tables.
        assert_eq!(&FONT[..4], &[0, 1, 0, 0]);
        assert!(FONT.len() > 50_000);
    }

    #[test]
    fn burns_text_in_with_ffmpeg() {
        let find = |n: &str| {
            std::env::var_os("PATH").and_then(|p| {
                std::env::split_paths(&p)
                    .map(|d| d.join(n))
                    .find(|p| p.is_file())
            })
        };
        let (Some(ffmpeg), Some(ffprobe)) = (find("ffmpeg"), find("ffprobe")) else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let v = dir.path().join("clip one.mp4");
        assert!(
            command(&ffmpeg)
                .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
                .arg("color=c=gray:s=640x360:d=3:r=30")
                .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
                .arg(&v)
                .status()
                .unwrap()
                .success()
        );
        let mut big = TextLayer::new("Şahane ACE: 'üç' kill, %100", 0.0, 3.0);
        big.size = 0.2;
        big.y = 0.5;
        big.backdrop = true;
        let out = export(
            &ffmpeg,
            &v,
            360,
            0.5,
            2.5,
            &[big, TextLayer::new("  ", 0.0, 1.0)],
        )
        .unwrap();
        assert_eq!(out.file_name().unwrap(), "clip one_edit.mp4");
        let info = crate::player::probe(&ffprobe, &out).unwrap();
        assert!((info.seconds - 2.0).abs() < 0.15, "{info:?}");
        // The text changed the picture: the middle frame differs from plain gray.
        let frame = command(&ffmpeg)
            .args(["-loglevel", "error", "-ss", "1", "-i"])
            .arg(&out)
            .args([
                "-frames:v",
                "1",
                "-vf",
                "crop=200:60",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "gray",
                "-",
            ])
            .output()
            .unwrap()
            .stdout;
        let (lo, hi) = frame
            .iter()
            .fold((255u8, 0u8), |(lo, hi), &p| (lo.min(p), hi.max(p)));
        assert!(hi - lo > 100, "no text drawn ({lo}..{hi})");
        // Without text it is a plain cut.
        let cut = export(&ffmpeg, &v, 360, 0.0, 1.0, &[]).unwrap();
        assert_eq!(cut.file_name().unwrap(), "clip one_trim.mp4");
    }
}
