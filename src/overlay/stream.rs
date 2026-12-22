//! Feeding the overlay to ffmpeg: its frames go in on standard input as one
//! more video, only as large as the part of the picture they cover.

use std::io::Write;

use super::scene::{Canvas, Scene};

/// A scene cut down to the box it covers, at the video's frame rate.
#[derive(Clone)]
pub struct Track {
    pub scene: Scene,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    fps: f32,
    /// Where on the scene's clock the video starts.
    start: f32,
    seconds: f32,
}

impl std::fmt::Debug for Track {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Track({}x{} at {},{})", self.w, self.h, self.x, self.y)
    }
}

impl PartialEq for Track {
    fn eq(&self, o: &Track) -> bool {
        (self.x, self.y, self.w, self.h) == (o.x, o.y, o.w, o.h)
            && self.scene.items.len() == o.scene.items.len()
    }
}

impl Track {
    /// None when the scene draws nothing.
    pub fn new(scene: Scene, fps: f32, start: f32, seconds: f32) -> Option<Track> {
        let (x, y, w, h) = scene.region()?;
        Some(Track {
            scene,
            x,
            y,
            w,
            h,
            fps: fps.clamp(1.0, 240.0),
            start,
            seconds,
        })
    }

    /// ffmpeg arguments for the extra input. It has to come after the others.
    pub fn input(&self) -> Vec<String> {
        [
            "-f",
            "rawvideo",
            "-pixel_format",
            "rgba",
            "-video_size",
            &format!("{}x{}", self.w, self.h),
            "-framerate",
            &format!("{:.3}", self.fps),
            "-i",
            "pipe:0",
        ]
        .map(String::from)
        .to_vec()
    }

    /// The filter that lays input `n` over `from` and calls the result `to`.
    /// The video ends with `from`: [`Track::write`] never runs out first.
    pub fn filter(&self, from: &str, n: usize, to: &str) -> String {
        format!(
            "[{from}][{n}:v]overlay={}:{}:shortest=1[{to}]",
            self.x, self.y
        )
    }

    /// Write frames to `out` until ffmpeg has all it needs and closes its
    /// side.
    pub fn write(&self, mut out: impl Write) {
        let Some(mut c) = Canvas::new(self.x as f32, self.y as f32, self.w, self.h) else {
            return;
        };
        let mut bytes = Vec::new();
        let mut last = None;
        // On past the end, since lengths are rounded and a recording cut off
        // by a crash may not know its own. An hour is only there to stop.
        let n = ((self.seconds.max(0.0) + 3600.0) * self.fps) as u32;
        for i in 0..n {
            let t = self.start + i as f32 / self.fps;
            if !last.is_some_and(|b| self.scene.same(b, t)) {
                self.scene.draw(t, &mut c);
                straight(&c, &mut bytes);
            }
            last = Some(t);
            if out.write_all(&bytes).is_err() {
                return;
            }
        }
    }
}

/// RGBA with the alpha taken out of the colours, as ffmpeg expects it.
pub(super) fn straight(c: &Canvas, out: &mut Vec<u8>) {
    out.clear();
    out.extend_from_slice(c.pix.data());
    for p in out.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        if a != 0 && a != 255 {
            for v in &mut p[..3] {
                *v = ((*v as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}
