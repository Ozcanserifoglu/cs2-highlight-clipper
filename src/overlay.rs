//! What the app writes and draws on a video: the caption and the watermark of
//! finished clips, and the text the editor adds. Rust draws every frame of it
//! and ffmpeg lays the result over the game, so the app can show exactly what
//! will be saved.

pub mod looks;
pub mod outro;
pub mod scene;
pub mod stream;
pub mod text;

use std::path::{Path, PathBuf};
use std::process::Stdio;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use tiny_skia::Pixmap;

pub use scene::{Idle, Motion, Rgb, Speed};
pub use text::Font;

use crate::tools::command;
use looks::{ORANGE, on};
use scene::{Area, Ink, Item, Look, Part, SLANT, Scene, Sprite, polygon};
use stream::Track;

/// How the caption of a finished video looks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptionLook {
    Off,
    /// Slanted panels, cut like the logo.
    #[default]
    Slice,
    /// The moment in poster letters.
    Punch,
    /// A strip across the picture that fills as the clip plays.
    Bar,
    /// Words alone.
    Clean,
}

impl CaptionLook {
    pub const ALL: [CaptionLook; 5] = [
        CaptionLook::Slice,
        CaptionLook::Punch,
        CaptionLook::Bar,
        CaptionLook::Clean,
        CaptionLook::Off,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CaptionLook::Off => "Off",
            CaptionLook::Slice => "Slice",
            CaptionLook::Punch => "Punch",
            CaptionLook::Bar => "Bar",
            CaptionLook::Clean => "Clean",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    #[default]
    TopLeft,
    Top,
    TopRight,
    Middle,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Place {
    pub const ALL: [Place; 7] = [
        Place::TopLeft,
        Place::Top,
        Place::TopRight,
        Place::Middle,
        Place::BottomLeft,
        Place::Bottom,
        Place::BottomRight,
    ];
    /// In the order a moving watermark visits them.
    pub const CORNERS: [Place; 4] = [
        Place::TopLeft,
        Place::TopRight,
        Place::BottomRight,
        Place::BottomLeft,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Place::TopLeft => "Top left",
            Place::Top => "Top",
            Place::TopRight => "Top right",
            Place::Middle => "Middle",
            Place::BottomLeft => "Bottom left",
            Place::Bottom => "Bottom",
            Place::BottomRight => "Bottom right",
        }
    }

    /// The same side at the other end of the picture.
    pub fn flip(self) -> Place {
        match self {
            Place::TopLeft => Place::BottomLeft,
            Place::Top => Place::Bottom,
            Place::TopRight => Place::BottomRight,
            Place::Middle => Place::Top,
            Place::BottomLeft => Place::TopLeft,
            Place::Bottom => Place::Top,
            Place::BottomRight => Place::TopRight,
        }
    }
}

/// How long the caption stays.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stay {
    /// The first [`looks::INTRO_SECS`] seconds of each view.
    #[default]
    Intro,
    Whole,
}

/// What the watermark shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Picture {
    #[default]
    Off,
    Text,
    /// A picture file of the player's own.
    Image,
    /// The CS Clipper logo.
    Logo,
}

impl Picture {
    pub const ALL: [Picture; 4] = [Picture::Off, Picture::Text, Picture::Image, Picture::Logo];

    pub fn label(self) -> &'static str {
        match self {
            Picture::Off => "Off",
            Picture::Text => "Text",
            Picture::Image => "Your image",
            Picture::Logo => "CS Clipper logo",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mark {
    pub picture: Picture,
    pub text: String,
    /// The picture file for [`Picture::Image`].
    pub image: String,
    pub font: Font,
    pub color: Rgb,
    pub place: Place,
    /// Percent.
    pub size: u16,
    /// Percent.
    pub opacity: u16,
    pub motion: Motion,
    pub idle: Idle,
}

impl Default for Mark {
    fn default() -> Mark {
        Mark {
            picture: Picture::Off,
            text: String::new(),
            image: String::new(),
            font: Font::Headline,
            color: [255, 255, 255],
            place: Place::TopLeft,
            size: 100,
            opacity: 70,
            motion: Motion::Fade,
            idle: Idle::Still,
        }
    }
}

impl Mark {
    /// Whether it would show anything.
    pub fn is_on(&self) -> bool {
        match self.picture {
            Picture::Off => false,
            Picture::Text => !self.text.trim().is_empty(),
            Picture::Image => !self.image.trim().is_empty(),
            Picture::Logo => true,
        }
    }
}

/// What the finished videos carry: `[finish.overlay]` in `clipper.toml`, or
/// what was picked on the Overlay page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Overlay {
    pub look: CaptionLook,
    pub accent: Rgb,
    /// Percent.
    pub size: u16,
    /// None: the corner each format has free.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
    pub stay: Stay,
    pub motion: Motion,
    pub speed: Speed,
    /// Show the moment's score.
    pub score: bool,
    /// Say when the video shows the victim's view.
    pub views: bool,
    pub watermark: Mark,
    /// Close the video with the CS Clipper logo.
    pub outro: bool,
}

impl Default for Overlay {
    fn default() -> Overlay {
        Overlay {
            look: CaptionLook::Slice,
            accent: ORANGE,
            size: 100,
            place: None,
            stay: Stay::Intro,
            motion: Motion::Cut,
            speed: Speed::Normal,
            score: true,
            views: true,
            watermark: Mark::default(),
            outro: true,
        }
    }
}

/// Files the overlay draws with, read once.
#[derive(Default)]
pub struct Assets {
    /// The font set in `clipper.toml`, instead of the bundled ones.
    pub font: Option<text::Face>,
    pub image: Option<Pixmap>,
}

impl Assets {
    /// Read what `o` needs. A file that cannot be used is left out, and said
    /// in `log`: a moved picture should not cost anyone their clips.
    pub fn load(ffmpeg: &Path, font: &str, o: &Overlay, log: &mut dyn FnMut(&str)) -> Assets {
        let mut a = Assets::default();
        if !font.is_empty() {
            a.font = text::Face::load(Path::new(font));
            if a.font.is_none() {
                log(&format!(
                    "could not read the font {font}, using the app's own"
                ));
            }
        }
        if o.watermark.picture == Picture::Image && o.watermark.is_on() {
            match read_image(ffmpeg, Path::new(o.watermark.image.trim())) {
                Ok(p) => a.image = Some(p),
                Err(e) => log(&format!("leaving the watermark out: {e:#}")),
            }
        }
        a
    }
}

/// Any picture ffmpeg can read, at most 1600 pixels on its longer side.
pub fn read_image(ffmpeg: &Path, file: &Path) -> Result<Pixmap> {
    if !file.is_file() {
        bail!("{} is not there", file.display());
    }
    let out = command(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-i"])
        .arg(file)
        .args([
            "-frames:v",
            "1",
            "-vf",
            "scale=w='min(1600,iw)':h='min(1600,ih)':force_original_aspect_ratio=decrease",
            "-pix_fmt",
            "rgba",
            "-c:v",
            "pam",
            "-f",
            "image2pipe",
            "-",
        ])
        .stdin(Stdio::null())
        .output()
        .context("starting ffmpeg")?;
    parse_pam(&out.stdout).with_context(|| format!("{} is not a picture", file.display()))
}

/// A PAM picture (what ffmpeg writes): a short text header, then RGBA.
fn parse_pam(b: &[u8]) -> Option<Pixmap> {
    let end = b.windows(7).position(|w| w == b"ENDHDR\n")? + 7;
    let head = std::str::from_utf8(&b[..end]).ok()?;
    let field = |k: &str| {
        head.lines()
            .find_map(|l| l.strip_prefix(k)?.trim().parse::<u32>().ok())
    };
    let (w, h) = (field("WIDTH")?, field("HEIGHT")?);
    if field("DEPTH")? != 4 {
        return None;
    }
    let mut p = Pixmap::new(w, h)?;
    let px = b[end..].get(..p.data().len())?;
    for (o, i) in p.pixels_mut().iter_mut().zip(px.as_chunks::<4>().0) {
        *o = tiny_skia::ColorU8::from_rgba(i[0], i[1], i[2], i[3]).premultiply();
    }
    Some(p)
}

/// What stands behind the letters of a text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Backing {
    #[default]
    Shadow,
    Outline,
    /// A dark box.
    Box,
    /// A slanted panel in the text's colour.
    Tag,
}

impl Backing {
    pub const ALL: [Backing; 4] = [
        Backing::Shadow,
        Backing::Outline,
        Backing::Box,
        Backing::Tag,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Backing::Shadow => "Shadow",
            Backing::Outline => "Outline",
            Backing::Box => "Box",
            Backing::Tag => "Tag",
        }
    }
}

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
    pub color: Rgb,
    pub font: Font,
    pub backing: Backing,
    pub enter: Motion,
    pub leave: Motion,
    pub speed: Speed,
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
            font: Font::Headline,
            backing: Backing::Shadow,
            enter: Motion::Rise,
            leave: Motion::Fade,
            speed: Speed::Normal,
            from,
            to,
        }
    }

    pub fn shows_at(&self, t: f32) -> bool {
        t >= self.from && t <= self.to
    }

    /// The text on a `w` by `h` picture. None while it is empty.
    pub fn item(&self, w: f32, h: f32) -> Option<Item> {
        let size = (self.size * h).max(4.0);
        let l = text::line(self.text.trim(), text::Pen::Bundled(self.font), size, 0.0);
        let (x, base) = (self.x * w - l.width / 2.0, self.y * h + l.cap / 2.0);
        let ink = match self.backing {
            Backing::Shadow => Ink::flat(self.color).shadow(size * 0.09, 0.8),
            Backing::Outline => Ink::flat(self.color)
                .edge(on(self.color), size * 0.14)
                .shadow(size * 0.06, 0.4),
            Backing::Box => Ink::flat(self.color),
            Backing::Tag => Ink::flat(on(self.color)),
        };
        let words = looks::words(&l, x, base, ink)?;
        let mut area = Area::new(x, base - l.cap, l.width, l.cap);
        let mut parts = Vec::new();
        if matches!(self.backing, Backing::Box | Backing::Tag) {
            area = area.grow(size * 0.26, size * 0.2);
            let (lean, fill, alpha) = if self.backing == Backing::Tag {
                (area.h() * SLANT / 2.0, self.color, 1.0)
            } else {
                (0.0, [0x12, 0x0d, 0x0a], 0.72)
            };
            let Area { l, t, r, b } = area;
            let shape = polygon(&[(l + lean, t), (r + lean, t), (r - lean, b), (l - lean, b)])?;
            parts.push(Part {
                look: Look::Picture(Sprite::shape(&shape, Ink::flat(fill).alpha(alpha))?),
                delay: 0.0,
            });
            area = area.grow(lean, 0.0);
        }
        parts.push(Part {
            look: words,
            delay: parts.len() as f32 * 2.0,
        });
        Some(Item {
            area,
            parts,
            from: self.from,
            to: self.to,
            enter: self.enter,
            leave: self.leave,
            speed: self.speed,
            opacity: 1.0,
            side: if self.x < 0.4 {
                -1.0
            } else if self.x > 0.6 {
                1.0
            } else {
                0.0
            },
            accent: if self.backing == Backing::Tag {
                on(self.color)
            } else {
                self.color
            },
            idle: Idle::Still,
            glow: None,
            homes: Vec::new(),
        })
    }
}

/// Colours the app offers for text and accents.
pub const COLORS: [(&str, Rgb); 8] = [
    ("White", [255, 255, 255]),
    ("Cream", looks::CREAM),
    ("Orange", ORANGE),
    ("Yellow", [0xff, 0xd3, 0x4d]),
    ("Green", [0x9c, 0xc9, 0x6b]),
    ("Teal", looks::TEAL),
    ("Red", [0xff, 0x5a, 0x4a]),
    ("Black", [0x12, 0x0d, 0x0a]),
];

/// What the editor puts on `from`..`to` of a video of `w` by `h`: its texts,
/// and the watermark when there is one.
pub fn edit_scene(
    layers: &[TextLayer],
    mark: Option<&Mark>,
    assets: &Assets,
    (w, h): (f32, f32),
    (from, to): (f32, f32),
) -> Scene {
    let seconds = to - from;
    let mut s = Scene::new(w, h, seconds);
    if let Some(m) = mark {
        let frame = Area::new(0.0, 0.0, w, h);
        let stage = looks::Stage {
            format: if h > w {
                crate::finish::Format::Vertical
            } else {
                crate::finish::Format::Sequence
            },
            w,
            h,
            seconds,
            views: vec![looks::Shown {
                name: String::new(),
                picture: frame,
                from: 0.0,
                to: seconds,
            }],
        };
        let only = Overlay {
            look: CaptionLook::Off,
            watermark: m.clone(),
            ..Default::default()
        };
        s.items = looks::build(&stage, &Default::default(), &only, assets).items;
        for i in &mut s.items {
            i.from += from;
            i.to += from;
        }
    }
    s.items.extend(layers.iter().filter_map(|l| l.item(w, h)));
    s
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
/// `track` on the picture, into `out`. Encoded again so the cut starts on
/// the exact frame.
fn export_args(input: &Path, from: f32, to: f32, track: Option<&Track>, out: &Path) -> Vec<String> {
    let mut a: Vec<String> = ["-y", "-hide_banner", "-loglevel", "error", "-nostdin"]
        .map(String::from)
        .to_vec();
    if from > 0.0 {
        a.extend(["-ss".into(), format!("{from:.3}")]);
    }
    a.extend(["-i".into(), input.to_string_lossy().into_owned()]);
    let mut picture = "0:v:0";
    if let Some(t) = track {
        a.extend(t.input());
        a.extend(["-filter_complex".into(), t.filter("0:v:0", 1, "v")]);
        picture = "[v]";
    }
    a.extend(["-t".into(), format!("{:.3}", (to - from).max(0.05))]);
    a.extend(["-map", picture, "-map", "0:a?"].map(String::from));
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

/// Run ffmpeg with `track`'s frames, if any, on its standard input.
pub fn run_with(
    mut ffmpeg: std::process::Command,
    track: Option<&Track>,
) -> Result<std::process::Output> {
    ffmpeg
        .stdin(if track.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = ffmpeg.spawn()?;
    let pipe = child.stdin.take();
    std::thread::scope(|s| {
        if let (Some(t), Some(p)) = (track, pipe) {
            s.spawn(move || t.write(p));
        }
        Ok(child.wait_with_output()?)
    })
}

/// A cut of a video with what the editor put on it.
pub struct Edit<'a> {
    pub input: &'a Path,
    pub info: crate::player::Info,
    pub from: f32,
    pub to: f32,
    pub layers: &'a [TextLayer],
    pub mark: Option<&'a Mark>,
    pub assets: &'a Assets,
}

/// Save an edit as a new file next to the video. Returns the new file.
pub fn export(ffmpeg: &Path, e: &Edit) -> Result<PathBuf> {
    let (from, to) = (e.from, e.to);
    if to <= from {
        bail!("the end of the cut has to come after its start");
    }
    let layers: Vec<TextLayer> = e
        .layers
        .iter()
        .filter(|l| !l.text.trim().is_empty() && l.to > from && l.from < to)
        .cloned()
        .collect();
    let size = (e.info.width as f32, e.info.height as f32);
    let scene = edit_scene(&layers, e.mark, e.assets, size, (from, to));
    let track = Track::new(scene, e.info.fps, from, to - from);
    let out = output_name(e.input, track.is_some());
    let input_abs = std::path::absolute(e.input).unwrap_or_else(|_| e.input.to_path_buf());
    let out_abs = std::path::absolute(&out).unwrap_or_else(|_| out.clone());
    let mut cmd = command(ffmpeg);
    cmd.args(export_args(&input_abs, from, to, track.as_ref(), &out_abs));
    let result = run_with(cmd, track.as_ref()).context("starting ffmpeg")?;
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
    fn names_the_saved_copy() {
        let dir = tempfile::tempdir().unwrap();
        let v = dir.path().join("01_a.mp4");
        assert_eq!(output_name(&v, true), dir.path().join("01_a_edit.mp4"));
        assert_eq!(output_name(&v, false), dir.path().join("01_a_trim.mp4"));
        std::fs::write(dir.path().join("01_a_edit.mp4"), b"x").unwrap();
        assert_eq!(output_name(&v, true), dir.path().join("01_a_edit2.mp4"));
        let a = export_args(&v, 0.0, 2.0, None, Path::new("o.mp4")).join(" ");
        assert!(!a.contains("-ss"));
        assert!(a.contains("-map 0:v:0 -map 0:a?"), "{a}");
        let scene = edit_scene(
            &[TextLayer::new("ACE", 0.0, 2.0)],
            None,
            &Assets::default(),
            (640.0, 360.0),
            (0.0, 2.0),
        );
        let t = Track::new(scene, 30.0, 0.0, 2.0);
        let a = export_args(&v, 0.5, 2.0, t.as_ref(), Path::new("o.mp4")).join(" ");
        assert!(a.contains("-f rawvideo") && a.contains("-map [v]"), "{a}");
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
        big.backing = Backing::Box;
        let assets = Assets::default();
        let info = crate::player::probe(&ffprobe, &v).unwrap();
        let mut edit = Edit {
            input: &v,
            info,
            from: 0.5,
            to: 2.5,
            layers: &[big, TextLayer::new("  ", 0.0, 1.0)],
            mark: None,
            assets: &assets,
        };
        let out = export(&ffmpeg, &edit).unwrap();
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
        (edit.layers, edit.from, edit.to) = (&[], 0.0, 1.0);
        let cut = export(&ffmpeg, &edit).unwrap();
        assert_eq!(cut.file_name().unwrap(), "clip one_trim.mp4");
    }
}
