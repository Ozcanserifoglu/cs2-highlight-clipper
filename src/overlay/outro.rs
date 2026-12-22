//! The end of a finished video: two dark panels shut over the last moment of
//! the game along the logo's slice, and the logo comes together on them.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use anyhow::{Context, Result, bail};
use tempfile::TempDir;
use tiny_skia::Transform;

use super::looks::{CREAM, DARK, ORANGE, svg_path};
use super::scene::{Canvas, Half, Ink, SLICE_DEG, Sprite, ease, ease_back, ease_hard, progress};
use crate::finish::Format;
use crate::tools::command;

/// How long it takes, from the first frame the panels are on.
pub const SECONDS: f32 = 2.2;
/// How much of that lies over the end of the game. The sound fades with it.
pub const COVER_S: f32 = 0.5;
const FPS: u32 = 60;

/// Frames the video goes on after the game.
pub fn after() -> u32 {
    ((SECONDS - COVER_S) * FPS as f32).round() as u32
}

/// When the panels meet.
const SHUT: f32 = 0.42;

/// The drawn outro of a video of one size.
pub struct Drawing {
    w: f32,
    h: f32,
    /// Pixels to a unit: 1 at 1080 lines.
    one: f32,
    /// The logo's frame, drawn in two halves, and its triangle.
    frame: Sprite,
    play: Sprite,
    play_at: (f32, f32),
    /// The name, cut in two like in the logo, with the line each half keeps to.
    name: [(Sprite, Half); 2],
    /// Beside the mark, the name comes out from behind this line.
    behind: Half,
}

/// The pieces of the logo file: the frame, the triangle, and the name twice.
fn logo() -> Option<[tiny_skia::Path; 4]> {
    let svg = include_str!("../../packaging/logo/lockup-dark.svg");
    let mut p = svg
        .split(" d=\"")
        .skip(1)
        .filter_map(|p| svg_path(p.split('"').next()?));
    Some([p.next()?, p.next()?, p.next()?, p.next()?])
}

impl Drawing {
    pub fn new(w: f32, h: f32) -> Option<Drawing> {
        let one = w.min(h) / 1080.0;
        let tall = h > w;
        // The file has the mark on 0..100 and the name on 130..472, both
        // 100 high. On a tall video the name stands under the mark.
        let (mark, name, name_x, name_y) = if tall {
            (2.9 * one, 2.35 * one, 301.0, 262.0 * one)
        } else {
            (2.1 * one, 2.1 * one, 236.0, 0.0)
        };
        let place = |k: f32, x: f32, y: f32| {
            Transform::from_translate(w / 2.0, h / 2.0 + y)
                .pre_scale(k, k)
                .pre_translate(-x, -50.0)
        };
        let up = if tall { -100.0 * one } else { 0.0 };
        let at = place(mark, if tall { 50.0 } else { 236.0 }, up);
        let words = place(name, name_x, up + name_y);
        let [frame, play, upper, lower] = logo()?;
        let (frame, play) = (frame.transform(at)?, play.transform(at)?);
        // The upper half of the name stands a little to the right.
        let upper = upper.transform(words.pre_translate(7.0, 0.0))?;
        let lower = lower.transform(words)?;
        let line = |y: f32| y * words.sy + words.ty;
        let left = if tall {
            0.0
        } else {
            112.0 * words.sx + words.tx
        };
        let cream = Ink::flat(CREAM);
        let b = play.bounds();
        let whole = Sprite::shape(&frame, cream)?;
        Some(Drawing {
            w,
            h,
            one,
            frame: whole,
            play: Sprite::shape(&play, Ink::flat(ORANGE))?,
            behind: Half {
                a: -1.0,
                b: 0.0,
                c: -left,
            },
            play_at: ((b.left() + b.right()) / 2.0, (b.top() + b.bottom()) / 2.0),
            name: [
                (Sprite::shape(&upper, cream)?, Half::above(line(47.9))),
                (Sprite::shape(&lower, cream)?, Half::below(line(54.3))),
            ],
        })
    }

    /// Draw the frame `t` seconds in, over what is on `c`.
    pub fn draw(&self, t: f32, c: &mut Canvas) {
        if t < 0.0 {
            return;
        }
        let (sin, cos) = SLICE_DEG.to_radians().sin_cos();
        let (cx, cy) = (self.w / 2.0, self.h / 2.0);
        // Along the slice, and straight up from it.
        let along = |d: f32| (cx + cos * d, cy - sin * d);
        let far = self.w + self.h;
        let reach = (self.w * sin + self.h * cos) / 2.0;
        let p = progress(t, SHUT);
        // Slow at first and fast into each other.
        let gap = reach * (1.0 - p * p * (2.4 - 1.4 * p));
        let edge = 9.0 * self.one;
        for way in [-1.0, 1.0] {
            // A band beside the slice, on this side of it.
            let strip = |from: f32, to: f32| {
                let (a, b) = (along(-far), along(far));
                let (nx, ny) = (sin * way, cos * way);
                [
                    (a.0 + nx * from, a.1 + ny * from),
                    (b.0 + nx * from, b.1 + ny * from),
                    (b.0 + nx * to, b.1 + ny * to),
                    (a.0 + nx * to, a.1 + ny * to),
                ]
            };
            // They meet with a hair of overlap.
            c.fill(&strip(gap - 0.5, far * 2.0), DARK, 1.0);
            if p < 1.0 {
                c.fill(&strip(gap, gap + edge), ORANGE, 1.0);
            }
        }
        // Where they met, a line that burns out from the middle.
        let q = progress(t - SHUT, 0.34);
        if t >= SHUT && q < 1.0 {
            let long = far * 0.6;
            let thick = edge * 1.3 * (1.0 - ease(q));
            let from = long * ease_hard(q * 0.8);
            for way in [-1.0, 1.0] {
                let (a, b) = (along(way * from), along(way * long));
                c.fill(
                    &[
                        a,
                        (b.0 - sin * thick, b.1 - cos * thick),
                        (b.0 + sin * thick, b.1 + cos * thick),
                    ],
                    ORANGE,
                    1.0 - q,
                );
            }
        }
        self.mark(t - SHUT + 0.04, c);
    }

    /// The logo, `t` seconds after it starts to come.
    fn mark(&self, t: f32, c: &mut Canvas) {
        if t <= 0.0 {
            return;
        }
        let seen = |p: f32| (p * 5.0).min(1.0);
        let (sin, cos) = SLICE_DEG.to_radians().sin_cos();
        // The two halves of the frame slide together along the slice.
        let p = progress(t, 0.55);
        let d = 230.0 * self.one * (1.0 - p).powi(4);
        let at = self.play_at.0 * sin + self.play_at.1 * cos;
        for up in [1.0, -1.0] {
            let half = Half {
                a: sin * up,
                b: cos * up,
                c: at * up,
            };
            let go = Transform::from_translate(cos * d * up, -sin * d * up);
            c.put(&self.frame, go, seen(p), &[half]);
        }
        // The triangle lands when they meet.
        let p = progress(t - 0.2, 0.36);
        if p > 0.0 {
            let k = 0.3 + 0.7 * ease_back(p);
            let (x, y) = self.play_at;
            let go = Transform::from_translate(x, y)
                .pre_scale(k, k)
                .pre_translate(-x, -y);
            let go = if p < 1.0 { go } else { Transform::identity() };
            c.put(&self.play, go, seen(p), &[]);
        }
        // The halves of the name come from either side.
        let p = progress(t - 0.12, 0.6);
        if p > 0.0 {
            let d = 260.0 * self.one * (1.0 - ease_hard(p));
            for ((s, half), way) in self.name.iter().zip([1.0, -1.0]) {
                let go = Transform::from_translate(d * way, 0.0);
                c.put(s, go, seen(p), &[*half, self.behind]);
            }
        }
    }
}

/// The outro as videos with a clear background, one per picture size, kept
/// until this is dropped.
pub struct Outro {
    _dir: TempDir,
    wide: PathBuf,
    tall: PathBuf,
}

impl Outro {
    /// Draw it for `formats`.
    pub fn make(ffmpeg: &Path, formats: &[Format]) -> Result<Outro> {
        let dir = tempfile::tempdir().context("making a folder for it")?;
        let o = Outro {
            wide: dir.path().join("wide.mkv"),
            tall: dir.path().join("tall.mkv"),
            _dir: dir,
        };
        if formats.iter().any(|f| *f != Format::Vertical) {
            film(ffmpeg, 1920, 1080, &o.wide)?;
        }
        if formats.contains(&Format::Vertical) {
            film(ffmpeg, 1080, 1920, &o.tall)?;
        }
        Ok(o)
    }

    pub fn file(&self, f: Format) -> &Path {
        match f {
            Format::Vertical => &self.tall,
            _ => &self.wide,
        }
    }
}

fn film(ffmpeg: &Path, w: u32, h: u32, out: &Path) -> Result<()> {
    let drawing = Drawing::new(w as f32, h as f32).context("reading the logo")?;
    let mut c = Canvas::new(0.0, 0.0, w, h).context("no room for a frame")?;
    let size = format!("{w}x{h}");
    let mut child = command(ffmpeg)
        .args(["-y", "-hide_banner", "-loglevel", "error"])
        .args(["-f", "rawvideo", "-pixel_format", "rgba", "-video_size"])
        .args([&size, "-framerate", &FPS.to_string(), "-i", "pipe:0"])
        .args(["-c:v", "ffv1", "-pix_fmt", "bgra"])
        .arg(out)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context("starting ffmpeg")?;
    if let Some(mut pipe) = child.stdin.take() {
        let mut bytes = Vec::new();
        for i in 0..(SECONDS * FPS as f32).round() as u32 {
            c.clear();
            drawing.draw(i as f32 / FPS as f32, &mut c);
            super::stream::straight(&c, &mut bytes);
            if pipe.write_all(&bytes).is_err() {
                break;
            }
        }
    }
    let done = child.wait_with_output()?;
    if !done.status.success() {
        bail!("{}", String::from_utf8_lossy(&done.stderr).trim());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clear(d: &Drawing, t: f32) -> (f32, usize) {
        let mut c = Canvas::new(0.0, 0.0, d.w as u32, d.h as u32).unwrap();
        d.draw(t, &mut c);
        let px = c.pix.pixels();
        let open = px.iter().filter(|p| p.alpha() < 255).count();
        let cream = |p: &&tiny_skia::PremultipliedColorU8| p.red() > 200 && p.blue() > 150;
        let logo = px.iter().filter(cream).count();
        (open as f32 / px.len() as f32, logo)
    }

    #[test]
    fn shuts_over_the_game_before_it_ends() {
        for (w, h) in [(640.0, 360.0), (360.0, 640.0)] {
            let d = Drawing::new(w, h).unwrap();
            assert_eq!(clear(&d, -0.1).0, 1.0);
            let (half, _) = clear(&d, SHUT * 0.5);
            assert!(half > 0.1 && half < 0.95, "{half}");
            // Nothing of the frozen last frame is seen.
            for t in [COVER_S - 0.02, 1.0, SECONDS] {
                assert_eq!(clear(&d, t).0, 0.0, "{w}x{h} at {t}");
            }
            assert!(clear(&d, SECONDS).1 > 1000, "the logo is there");
        }
    }
}
