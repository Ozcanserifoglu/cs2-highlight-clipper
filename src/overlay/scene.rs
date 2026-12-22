//! What moves on the video: parts drawn once as pictures, then placed,
//! clipped and faded for each frame. The app's preview and the finished
//! video both come from [`Scene::draw`], so they look the same.

use serde::{Deserialize, Serialize};
use tiny_skia::{
    Color, FillRule, FilterQuality, LineJoin, Paint, Path, PathBuilder, Pattern, Pixmap,
    PixmapPaint, PremultipliedColorU8, SpreadMode, Stroke, Transform,
};

pub type Rgb = [u8; 3];

/// The slice through the logo runs up and to the right at this angle.
pub(super) const SLICE_DEG: f32 = 24.0;

/// How something comes on screen and leaves it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    /// There from one frame to the next.
    None,
    Fade,
    Slide,
    /// Uncovered from left to right behind a slanted edge.
    Wipe,
    /// Two halves that slide together along the logo's slice.
    #[default]
    Cut,
    Pop,
    /// Letters come up one after another.
    Rise,
    /// Letters typed one by one.
    Type,
    Glitch,
}

impl Motion {
    pub const ALL: [Motion; 9] = [
        Motion::None,
        Motion::Fade,
        Motion::Slide,
        Motion::Wipe,
        Motion::Cut,
        Motion::Pop,
        Motion::Rise,
        Motion::Type,
        Motion::Glitch,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Motion::None => "None",
            Motion::Fade => "Fade",
            Motion::Slide => "Slide",
            Motion::Wipe => "Wipe",
            Motion::Cut => "Cut",
            Motion::Pop => "Pop",
            Motion::Rise => "Rise",
            Motion::Type => "Type",
            Motion::Glitch => "Glitch",
        }
    }

    /// Seconds it takes for a part with this many letters.
    fn seconds(self, letters: usize) -> f32 {
        match self {
            Motion::None => 0.0,
            Motion::Fade => 0.35,
            Motion::Slide => 0.5,
            Motion::Wipe => 0.45,
            Motion::Cut => 0.5,
            Motion::Pop => 0.38,
            Motion::Rise => 0.65,
            Motion::Type => (letters as f32 * 0.05).clamp(0.35, 1.4),
            Motion::Glitch => 0.45,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Speed {
    Slow,
    #[default]
    Normal,
    Fast,
}

impl Speed {
    pub const ALL: [Speed; 3] = [Speed::Slow, Speed::Normal, Speed::Fast];

    pub fn label(self) -> &'static str {
        match self {
            Speed::Slow => "Slow",
            Speed::Normal => "Normal",
            Speed::Fast => "Fast",
        }
    }

    fn factor(self) -> f32 {
        match self {
            Speed::Slow => 1.7,
            Speed::Normal => 1.0,
            Speed::Fast => 0.6,
        }
    }
}

/// What a watermark does while it is on screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Idle {
    #[default]
    Still,
    /// A band of light crosses it now and then.
    Shine,
    Breathe,
    /// Fades out and comes back in the next corner.
    Corners,
}

impl Idle {
    pub const ALL: [Idle; 4] = [Idle::Still, Idle::Shine, Idle::Breathe, Idle::Corners];

    pub fn label(self) -> &'static str {
        match self {
            Idle::Still => "Still",
            Idle::Shine => "Shine",
            Idle::Breathe => "Breathe",
            Idle::Corners => "Change corners",
        }
    }
}

const SHINE_EVERY: f32 = 5.0;
const SHINE_SECS: f32 = 0.9;
const BREATHE_SECS: f32 = 3.6;
const CORNER_SECS: f32 = 8.0;
const CORNER_FADE: f32 = 0.45;

/// A box on the frame, in pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Area {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}

impl Area {
    pub fn new(l: f32, t: f32, w: f32, h: f32) -> Area {
        Area {
            l,
            t,
            r: l + w,
            b: t + h,
        }
    }
    pub fn w(&self) -> f32 {
        self.r - self.l
    }
    pub fn h(&self) -> f32 {
        self.b - self.t
    }
    pub fn centre(&self) -> (f32, f32) {
        ((self.l + self.r) / 2.0, (self.t + self.b) / 2.0)
    }
    pub fn grow(&self, x: f32, y: f32) -> Area {
        Area {
            l: self.l - x,
            t: self.t - y,
            r: self.r + x,
            b: self.b + y,
        }
    }
    pub fn shift(&self, x: f32, y: f32) -> Area {
        Area {
            l: self.l + x,
            t: self.t + y,
            r: self.r + x,
            b: self.b + y,
        }
    }
    pub fn union(&self, o: &Area) -> Area {
        Area {
            l: self.l.min(o.l),
            t: self.t.min(o.t),
            r: self.r.max(o.r),
            b: self.b.max(o.b),
        }
    }
    pub fn touches(&self, o: &Area) -> bool {
        self.l < o.r && o.l < self.r && self.t < o.b && o.t < self.b
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.l && x <= self.r && y >= self.t && y <= self.b
    }
}

/// How a shape is coloured in.
#[derive(Clone, Copy)]
pub struct Ink {
    pub fill: Rgb,
    pub alpha: f32,
    /// A line around the shape, this many pixels wide.
    pub edge: Option<(Rgb, f32)>,
    /// Softness of the shadow in pixels, 0 for none, and how dark it is.
    pub shadow: (f32, f32),
}

impl Ink {
    pub fn flat(fill: Rgb) -> Ink {
        Ink {
            fill,
            alpha: 1.0,
            edge: None,
            shadow: (0.0, 0.0),
        }
    }
    pub fn alpha(self, alpha: f32) -> Ink {
        Ink { alpha, ..self }
    }
    pub fn shadow(self, soft: f32, dark: f32) -> Ink {
        Ink {
            shadow: (soft, dark),
            ..self
        }
    }
    pub fn edge(self, c: Rgb, width: f32) -> Ink {
        Ink {
            edge: Some((c, width)),
            ..self
        }
    }
}

/// A drawn piece and where its top left corner goes on the frame.
#[derive(Clone)]
pub struct Sprite {
    pub pix: Pixmap,
    pub x: f32,
    pub y: f32,
}

fn paint(c: Rgb, alpha: f32) -> Paint<'static> {
    let mut p = Paint {
        anti_alias: true,
        ..Default::default()
    };
    p.set_color_rgba8(c[0], c[1], c[2], (alpha.clamp(0.0, 1.0) * 255.0) as u8);
    p
}

impl Sprite {
    /// Draw shapes that share one shadow, first to last. None when there is
    /// nothing to see.
    pub fn shapes(shapes: &[(&Path, Ink)]) -> Option<Sprite> {
        let mut area: Option<Area> = None;
        for (p, ink) in shapes {
            let b = p.bounds();
            let reach = ink.edge.map_or(0.0, |e| e.1 / 2.0) + ink.shadow.0 * 2.0 + 2.0;
            let a = Area {
                l: b.left(),
                t: b.top(),
                r: b.right(),
                b: b.bottom(),
            }
            .grow(reach, reach);
            area = Some(area.map_or(a, |x| x.union(&a)));
        }
        let area = area?;
        let (x, y) = (area.l.floor(), area.t.floor());
        let (w, h) = ((area.r - x).ceil() as u32, (area.b - y).ceil() as u32);
        let mut pix = Pixmap::new(w.clamp(1, 8192), h.clamp(1, 8192))?;
        let at = Transform::from_translate(-x, -y);

        let (soft, dark) = shapes
            .iter()
            .map(|s| s.1.shadow)
            .fold((0.0f32, 0.0f32), |a, b| (a.0.max(b.0), a.1.max(b.1)));
        if soft > 0.0 && dark > 0.0 {
            let mut under = Pixmap::new(pix.width(), pix.height())?;
            let drop = at.post_translate(0.0, soft * 0.35);
            for (p, ink) in shapes {
                under.fill_path(p, &paint([0; 3], 1.0), FillRule::Winding, drop, None);
                if let Some((_, w)) = ink.edge {
                    under.stroke_path(p, &paint([0; 3], 1.0), &round(w), drop, None);
                }
            }
            blur(&mut under, soft);
            let p = PixmapPaint {
                opacity: dark.min(1.0),
                ..Default::default()
            };
            pix.draw_pixmap(0, 0, under.as_ref(), &p, Transform::identity(), None);
        }
        for (p, ink) in shapes {
            if let Some((c, w)) = ink.edge {
                pix.stroke_path(p, &paint(c, ink.alpha), &round(w), at, None);
            }
        }
        for (p, ink) in shapes {
            pix.fill_path(p, &paint(ink.fill, ink.alpha), FillRule::Winding, at, None);
        }
        Some(Sprite { pix, x, y })
    }

    pub fn shape(path: &Path, ink: Ink) -> Option<Sprite> {
        Sprite::shapes(&[(path, ink)])
    }

    /// The same picture in one colour.
    pub fn tinted(&self, c: Rgb) -> Sprite {
        let mut s = self.clone();
        for p in s.pix.pixels_mut() {
            let a = p.alpha() as u32;
            let m = |v: u8| ((v as u32 * a + 127) / 255) as u8;
            *p = PremultipliedColorU8::from_rgba(m(c[0]), m(c[1]), m(c[2]), a as u8)
                .expect("never brighter than its alpha");
        }
        s
    }

    fn corners(&self) -> [(f32, f32); 4] {
        let (w, h) = (self.pix.width() as f32, self.pix.height() as f32);
        [
            (self.x, self.y),
            (self.x + w, self.y),
            (self.x + w, self.y + h),
            (self.x, self.y + h),
        ]
    }
}

fn round(width: f32) -> Stroke {
    Stroke {
        width,
        line_join: LineJoin::Round,
        ..Default::default()
    }
}

/// Three box blurs, close enough to a gaussian. For black pictures: only the
/// alpha is blurred.
fn blur(pix: &mut Pixmap, soft: f32) {
    let (w, h) = (pix.width() as usize, pix.height() as usize);
    let r = ((soft * 0.9).round() as usize).max(1);
    let mut a: Vec<f32> = pix.pixels().iter().map(|p| p.alpha() as f32).collect();
    let mut row = vec![0.0f32; w.max(h)];
    let mut pass = |a: &mut [f32], start: usize, step: usize, n: usize| {
        let k = 1.0 / (2 * r + 1) as f32;
        let mut sum: f32 = (0..r.min(n)).map(|i| a[start + i * step]).sum();
        for (i, out) in row.iter_mut().enumerate().take(n) {
            if i + r < n {
                sum += a[start + (i + r) * step];
            }
            if i > r {
                sum -= a[start + (i - r - 1) * step];
            }
            *out = sum * k;
        }
        for (i, v) in row.iter().enumerate().take(n) {
            a[start + i * step] = *v;
        }
    };
    for _ in 0..3 {
        for y in 0..h {
            pass(&mut a, y * w, 1, w);
        }
        for x in 0..w {
            pass(&mut a, x, w, h);
        }
    }
    for (p, v) in pix.pixels_mut().iter_mut().zip(&a) {
        *p = PremultipliedColorU8::from_rgba(0, 0, 0, v.round().clamp(0.0, 255.0) as u8)
            .expect("black");
    }
}

/// What a part shows.
#[derive(Clone)]
pub enum Look {
    Picture(Sprite),
    /// Words: whole for when they stand still, and letter by letter.
    Words {
        whole: Sprite,
        letters: Vec<Sprite>,
        /// The line the letters stand in: where they come up from behind.
        line: Area,
    },
    /// A number counting up to its last value.
    Count(Vec<Sprite>),
    /// A line that grows to its full width over the whole clip.
    Progress(Area, Rgb),
}

#[derive(Clone)]
pub struct Part {
    pub look: Look,
    /// Steps it waits behind the first part.
    pub delay: f32,
}

/// Seconds between one step of [`Part::delay`] and the next.
const STEP: f32 = 0.07;

/// Things that come and go together.
#[derive(Clone)]
pub struct Item {
    /// The box they fill at rest, without shadows.
    pub area: Area,
    pub parts: Vec<Part>,
    pub from: f32,
    pub to: f32,
    pub enter: Motion,
    pub leave: Motion,
    pub speed: Speed,
    pub opacity: f32,
    /// The side a slide comes from: -1 left, 1 right, 0 from below.
    pub side: f32,
    pub accent: Rgb,
    pub idle: Idle,
    /// White copy without a shadow, for [`Idle::Shine`].
    pub glow: Option<Sprite>,
    /// Moves to the other corners, for [`Idle::Corners`].
    pub homes: Vec<(f32, f32)>,
}

/// Everything on one video.
#[derive(Clone, Default)]
pub struct Scene {
    pub w: f32,
    pub h: f32,
    /// Length of the video, for [`Look::Progress`].
    pub seconds: f32,
    pub items: Vec<Item>,
}

/// Keep the side of a line where `a * x + b * y <= c`.
#[derive(Clone, Copy)]
pub(super) struct Half {
    pub a: f32,
    pub b: f32,
    pub c: f32,
}

impl Half {
    /// Left (or right) of a line through `x`, `y` that leans like the slanted
    /// panels.
    fn slanted(x: f32, y: f32, left: bool) -> Half {
        let lean = SLANT;
        let c = x + lean * y;
        if left {
            Half { a: 1.0, b: lean, c }
        } else {
            Half {
                a: -1.0,
                b: -lean,
                c: -c,
            }
        }
    }
    pub(super) fn below(y: f32) -> Half {
        Half {
            a: 0.0,
            b: -1.0,
            c: -y,
        }
    }
    pub(super) fn above(y: f32) -> Half {
        Half {
            a: 0.0,
            b: 1.0,
            c: y,
        }
    }
    fn off(&self, p: (f32, f32)) -> f32 {
        self.a * p.0 + self.b * p.1 - self.c
    }
}

/// Sideways pixels per pixel of height on slanted edges.
pub const SLANT: f32 = 0.268;

/// The part of a polygon inside every half plane.
fn clip(mut poly: Vec<(f32, f32)>, halves: &[Half]) -> Vec<(f32, f32)> {
    for h in halves {
        let mut out = Vec::with_capacity(poly.len() + 1);
        for i in 0..poly.len() {
            let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
            let (dp, dq) = (h.off(p), h.off(q));
            if dp <= 0.0 {
                out.push(p);
            }
            if (dp < 0.0 && dq > 0.0) || (dp > 0.0 && dq < 0.0) {
                let k = dp / (dp - dq);
                out.push((p.0 + (q.0 - p.0) * k, p.1 + (q.1 - p.1) * k));
            }
        }
        poly = out;
    }
    poly
}

/// A picture of a piece of the frame that starts at `x`, `y`.
pub struct Canvas {
    pub pix: Pixmap,
    pub x: f32,
    pub y: f32,
}

impl Canvas {
    pub fn new(x: f32, y: f32, w: u32, h: u32) -> Option<Canvas> {
        Some(Canvas {
            pix: Pixmap::new(w, h)?,
            x,
            y,
        })
    }

    pub fn clear(&mut self) {
        self.pix.fill(Color::TRANSPARENT);
    }

    pub(super) fn put(&mut self, s: &Sprite, tf: Transform, alpha: f32, halves: &[Half]) {
        let alpha = alpha.clamp(0.0, 1.0);
        if alpha < 0.004 {
            return;
        }
        let whole =
            tf.is_identity() || (tf.is_translate() && tf.tx.fract() == 0.0 && tf.ty.fract() == 0.0);
        if halves.is_empty() && whole {
            self.pix.draw_pixmap(
                (s.x + tf.tx - self.x) as i32,
                (s.y + tf.ty - self.y) as i32,
                s.pix.as_ref(),
                &PixmapPaint {
                    opacity: alpha,
                    ..Default::default()
                },
                Transform::identity(),
                None,
            );
            return;
        }
        let mut pts = s
            .corners()
            .map(|(x, y)| tiny_skia::Point::from_xy(x, y))
            .to_vec();
        tf.map_points(&mut pts);
        let poly = clip(pts.iter().map(|p| (p.x, p.y)).collect(), halves);
        let Some(path) = polygon(&poly) else { return };
        let to_canvas = Transform::from_translate(-self.x, -self.y);
        let p = Paint {
            anti_alias: true,
            shader: Pattern::new(
                s.pix.as_ref(),
                SpreadMode::Pad,
                if whole {
                    FilterQuality::Nearest
                } else {
                    FilterQuality::Bilinear
                },
                alpha,
                tf.pre_translate(s.x, s.y),
            ),
            ..Default::default()
        };
        self.pix
            .fill_path(&path, &p, FillRule::Winding, to_canvas, None);
    }

    pub(super) fn fill(&mut self, poly: &[(f32, f32)], c: Rgb, alpha: f32) {
        if let Some(path) = polygon(poly) {
            self.pix.fill_path(
                &path,
                &paint(c, alpha),
                FillRule::Winding,
                Transform::from_translate(-self.x, -self.y),
                None,
            );
        }
    }
}

pub fn polygon(p: &[(f32, f32)]) -> Option<Path> {
    if p.len() < 3 {
        return None;
    }
    let mut b = PathBuilder::new();
    b.move_to(p[0].0, p[0].1);
    for q in &p[1..] {
        b.line_to(q.0, q.1);
    }
    b.close();
    b.finish()
}

pub(super) fn ease(p: f32) -> f32 {
    1.0 - (1.0 - p.clamp(0.0, 1.0)).powi(3)
}

pub(super) fn ease_hard(p: f32) -> f32 {
    if p >= 1.0 {
        1.0
    } else {
        1.0 - 2f32.powf(-9.0 * p.max(0.0))
    }
}

/// Goes past 1 and comes back.
pub(super) fn ease_back(p: f32) -> f32 {
    let q = p.clamp(0.0, 1.0) - 1.0;
    1.0 + 2.4 * q.powi(3) + 1.4 * q.powi(2)
}

/// A number from 0 to 1 that looks random and is the same every time.
fn noise(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(374_761_393) ^ b.wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65535.0
}

impl Item {
    fn letters(&self) -> usize {
        self.parts
            .iter()
            .map(|p| match &p.look {
                Look::Words { letters, .. } => letters.len(),
                _ => 0,
            })
            .max()
            .unwrap_or(0)
    }

    /// Seconds to come in and to leave, without the parts' waiting.
    fn lengths(&self) -> (f32, f32) {
        let n = self.letters();
        let k = self.speed.factor();
        let (a, b) = (
            self.enter.seconds(n) * k,
            self.leave.seconds(n).min(0.6) * k * 0.8,
        );
        let wait = self.wait() * 2.0;
        let room = (self.to - self.from).max(0.01);
        let fit = (room / (a + b + wait).max(0.001)).min(1.0);
        (a * fit, b * fit)
    }

    fn wait(&self) -> f32 {
        self.parts.iter().fold(0.0f32, |m, p| m.max(p.delay)) * STEP * self.speed.factor()
    }

    pub fn shows_at(&self, t: f32) -> bool {
        t >= self.from && t < self.to
    }

    /// Whether the picture changes around `t`.
    fn moving(&self, t: f32) -> bool {
        let (a, b) = self.lengths();
        let wait = self.wait();
        let counting = self.parts.iter().any(|p| match p.look {
            Look::Count(_) => self.enter != Motion::None && t < self.from + wait + COUNT_SECS,
            Look::Progress(..) => true,
            _ => false,
        });
        counting
            || t < self.from + a + wait
            || (self.leave != Motion::None && t > self.to - b - wait)
            || match self.idle {
                Idle::Still => false,
                Idle::Breathe => true,
                Idle::Shine => shine(t - self.from).is_some(),
                Idle::Corners => corner(t - self.from, self.homes.len()).1 < 1.0,
            }
    }

    /// Everything the item can cover, moves and shadows included.
    fn reach(&self) -> Area {
        let mut a = self.area;
        for p in &self.parts {
            let mut add = |s: &Sprite| {
                a = a.union(&Area::new(
                    s.x,
                    s.y,
                    s.pix.width() as f32,
                    s.pix.height() as f32,
                ))
            };
            match &p.look {
                Look::Picture(s) => add(s),
                Look::Words { whole, line, .. } => {
                    add(whole);
                    // Letters on their way up, and the typing mark.
                    a = a.union(&line.grow(line.h() * 0.25, 2.0));
                }
                Look::Count(v) => v.iter().for_each(add),
                Look::Progress(b, _) => a = a.union(b),
            }
        }
        let mut grown = a;
        for m in [self.enter, self.leave] {
            let g = match m {
                Motion::Slide if self.side == 0.0 => a.grow(0.0, self.travel()),
                Motion::Slide => a.grow(self.travel(), 0.0),
                Motion::Cut => {
                    let (x, y) = self.cut_shift();
                    a.grow(x.abs(), y.abs())
                }
                Motion::Pop => a.grow(a.w() * 0.06, a.h() * 0.06),
                Motion::Glitch => a.grow(self.jolt() * 1.6, 0.0),
                Motion::Wipe => a.grow(a.h() * 0.2, 0.0),
                _ => a,
            };
            grown = grown.union(&g);
        }
        self.homes
            .iter()
            .fold(grown, |g, (x, y)| g.union(&grown.shift(*x, *y)))
    }

    fn travel(&self) -> f32 {
        if self.side == 0.0 {
            self.area.h() * 0.9
        } else {
            (self.area.w() * 0.45).min(self.area.h() * 3.0)
        }
    }

    fn cut_shift(&self) -> (f32, f32) {
        let (sin, cos) = SLICE_DEG.to_radians().sin_cos();
        let d = (self.area.w() * 0.35).min(self.area.h() * 1.8);
        (cos * d, -sin * d)
    }

    fn jolt(&self) -> f32 {
        self.area.h() * 0.28
    }

    fn draw(&self, t: f32, seconds: f32, c: &mut Canvas) {
        if !self.shows_at(t) {
            return;
        }
        let age = t - self.from;
        let (home, seen) = match self.idle {
            Idle::Corners => corner(age, self.homes.len()),
            _ => (0, 1.0),
        };
        let shift = self.homes.get(home).copied().unwrap_or((0.0, 0.0));
        let mut alpha = self.opacity * seen;
        if self.idle == Idle::Breathe {
            alpha *= 0.7 + 0.3 * (age / BREATHE_SECS * std::f32::consts::TAU).cos();
        }
        let (a, b) = self.lengths();
        let step = STEP * self.speed.factor();
        for part in &self.parts {
            let d = part.delay * step;
            let come = progress(age - d, a);
            let go = if self.leave == Motion::None {
                1.0
            } else {
                progress(self.to - t - d, b)
            };
            let (motion, p, leaving) = if go < 1.0 {
                (self.leave, go, true)
            } else {
                (self.enter, come, false)
            };
            if p <= 0.0 && motion != Motion::None {
                continue;
            }
            let look = match &part.look {
                Look::Progress(area, rgb) => {
                    let w = area.w() * (t / seconds.max(0.01)).clamp(0.0, 1.0);
                    let r = Area::new(area.l, area.t, w, area.h());
                    c.fill(
                        &[(r.l, r.t), (r.r, r.t), (r.r, r.b), (r.l, r.b)],
                        *rgb,
                        alpha * if p < 1.0 { ease(p) } else { 1.0 },
                    );
                    continue;
                }
                l => l,
            };
            // Parts take their turn to show, but move as one piece.
            let all = if leaving {
                progress(self.to - t, b)
            } else {
                progress(age, a)
            };
            let turn = Turn {
                motion,
                p,
                all,
                leaving,
            };
            self.place(look, turn, alpha, age - d, shift, c);
        }
        let whole = |m: Motion, p: f32| m == Motion::Cut && p > 0.0 && p < 1.0;
        let come = progress(age, a);
        let go = progress(self.to - t, b);
        if whole(self.enter, come) {
            self.flash(come, alpha, c);
        } else if whole(self.leave, go) {
            self.flash(go, alpha, c);
        }
        if self.idle == Idle::Shine
            && let (Some(k), Some(glow)) = (shine(age), &self.glow)
        {
            let y = self.area.centre().1;
            let wide = (self.area.h() * 0.9).min(self.area.w() * 0.3);
            let x = self.area.l - wide + (self.area.w() + wide * 2.0) * k;
            for n in [1.0, 0.62, 0.3] {
                let band = [
                    Half::slanted(x + wide * n / 2.0, y, true),
                    Half::slanted(x - wide * n / 2.0, y, false),
                ];
                c.put(glow, Transform::identity(), 0.42, &band);
            }
        }
    }

    /// The bright line along the slice while the halves are apart.
    fn flash(&self, p: f32, alpha: f32, c: &mut Canvas) {
        let (sin, cos) = SLICE_DEG.to_radians().sin_cos();
        let (x, y) = self.area.centre();
        let len = (self.area.h() * 1.1 + self.area.w() * 0.12) * ease_hard(p * 1.6);
        let thick = (self.area.h() * 0.035).max(1.0) * (1.0 - ease(p));
        let (dx, dy) = (cos * len, -sin * len);
        let (nx, ny) = (sin * thick, cos * thick);
        c.fill(
            &[
                (x - dx, y - dy),
                (x - nx, y - ny),
                (x + dx, y + dy),
                (x + nx, y + ny),
            ],
            self.accent,
            alpha * (1.0 - p),
        );
    }

    fn place(
        &self,
        look: &Look,
        turn: Turn,
        alpha: f32,
        age: f32,
        shift: (f32, f32),
        c: &mut Canvas,
    ) {
        let Turn {
            motion,
            p,
            all,
            leaving,
        } = turn;
        let home = Transform::from_translate(shift.0, shift.1);
        let sprite = match look {
            Look::Picture(s) => s,
            Look::Words { whole, .. } => whole,
            Look::Count(v) => {
                let k = if self.enter == Motion::None {
                    1.0
                } else {
                    ease(age / COUNT_SECS)
                };
                let i = (k * (v.len() - 1) as f32).round() as usize;
                &v[i.min(v.len() - 1)]
            }
            Look::Progress(..) => return,
        };
        if p >= 1.0 || motion == Motion::None {
            c.put(sprite, home, alpha, &[]);
            return;
        }
        let e = ease(p);
        let wipe = |c: &mut Canvas| {
            let a = self.area;
            let lean = a.h() * SLANT;
            let run = a.w() + lean * 2.0;
            // The edge runs on in the same direction when it leaves.
            let edge = if leaving {
                Half::slanted(a.l - lean + run * (1.0 - e), a.centre().1, false)
            } else {
                Half::slanted(a.l - lean + run * e, a.centre().1, true)
            };
            c.put(sprite, home, alpha, &[edge]);
        };
        match motion {
            Motion::None => {}
            Motion::Fade => c.put(sprite, home, alpha * e, &[]),
            Motion::Slide => {
                let d = self.travel() * (1.0 - ease_hard(all));
                let tf = if self.side == 0.0 {
                    Transform::from_translate(0.0, d)
                } else {
                    Transform::from_translate(self.side * d, 0.0)
                };
                c.put(sprite, tf, alpha * (p * 3.0).min(1.0), &[]);
            }
            Motion::Wipe => wipe(c),
            Motion::Cut => {
                let (sin, cos) = SLICE_DEG.to_radians().sin_cos();
                let (cx, cy) = self.area.centre();
                let (sx, sy) = self.cut_shift();
                let k = (1.0 - all).powi(4);
                for up in [1.0, -1.0] {
                    let (dx, dy) = (sx * k * up, sy * k * up);
                    let at = (cx + dx) * sin + (cy + dy) * cos;
                    // A hair of overlap hides the seam.
                    let h = Half {
                        a: sin * up,
                        b: cos * up,
                        c: at * up + 0.25,
                    };
                    c.put(
                        sprite,
                        Transform::from_translate(dx, dy),
                        alpha * (p * 5.0).min(1.0),
                        &[h],
                    );
                }
            }
            Motion::Pop => {
                let s = if leaving {
                    0.75 + 0.25 * ease(all)
                } else {
                    0.45 + 0.55 * ease_back(all)
                };
                let (x, y) = self.area.centre();
                let tf = Transform::from_translate(x, y)
                    .pre_scale(s, s)
                    .pre_translate(-x, -y);
                c.put(sprite, tf, alpha * (p * 3.5).min(1.0), &[]);
            }
            Motion::Rise => match look {
                Look::Words { letters, line, .. } => {
                    let n = letters.len().max(1) as f32;
                    let spread = (n * 0.12).min(1.6);
                    for (i, l) in letters.iter().enumerate() {
                        // They leave from the left too, ahead of the panel.
                        let i = if leaving { letters.len() - 1 - i } else { i };
                        let q = p * (1.0 + spread) - i as f32 / n * spread;
                        if q <= 0.0 {
                            continue;
                        }
                        let k = 1.0 - ease(q);
                        let (dy, edge) = if leaving {
                            (-line.h() * k, Half::below(line.t))
                        } else {
                            (line.h() * k, Half::above(line.b))
                        };
                        c.put(l, Transform::from_translate(0.0, dy), alpha, &[edge]);
                    }
                }
                _ => wipe(c),
            },
            Motion::Type => match look {
                Look::Words { letters, line, .. } => {
                    let shown = (p * letters.len() as f32).ceil() as usize;
                    for l in letters.iter().take(shown) {
                        c.put(l, home, alpha, &[]);
                    }
                    let x = letters
                        .get(shown.saturating_sub(1))
                        .map_or(line.l, |l| l.x + l.pix.width() as f32);
                    let w = (line.h() * 0.09).max(2.0);
                    let (t, b) = (line.t + line.h() * 0.08, line.b - line.h() * 0.08);
                    c.fill(
                        &[(x, t), (x + w, t), (x + w, b), (x, b)],
                        self.accent,
                        alpha,
                    );
                }
                _ => c.put(sprite, home, alpha * (p * 4.0).min(1.0), &[]),
            },
            Motion::Glitch => self.glitch(sprite, all, alpha, c),
        }
    }

    /// Strips pushed aside, with an orange and a teal ghost behind them.
    fn glitch(&self, s: &Sprite, p: f32, alpha: f32, c: &mut Canvas) {
        let beat = (p * 9.0) as u32;
        if beat > 0 && beat < 7 && noise(beat, 91) < 0.22 {
            return;
        }
        let left = 1.0 - p;
        let ghosts = [
            (s.tinted([0xef, 0x7a, 0x45]), -1.0),
            (s.tinted([0x5f, 0xb7, 0xc3]), 1.0),
        ];
        // Strips of the whole item, so words and panel break together.
        let area = self.area.grow(0.0, self.area.h() * 0.3);
        let bands = 9;
        let h = area.h() / bands as f32;
        for i in 0..bands {
            let push = (noise(beat, i + 1) - 0.5) * 2.0 * self.jolt() * left;
            // On whole pixels, so no seam shows between them.
            let top = (area.t + h * i as f32).round();
            let end = (area.t + h * (i + 1) as f32).round();
            let strip = [Half::below(top), Half::above(end)];
            for (g, way) in &ghosts {
                let dx = (push + way * self.jolt() * 0.35 * left).round();
                c.put(g, Transform::from_translate(dx, 0.0), alpha * 0.75, &strip);
            }
            c.put(
                s,
                Transform::from_translate(push.round(), 0.0),
                alpha,
                &strip,
            );
        }
    }
}

/// Where a part is in coming or going.
#[derive(Clone, Copy)]
struct Turn {
    motion: Motion,
    /// 0 to 1 for this part.
    p: f32,
    /// 0 to 1 for the item it belongs to.
    all: f32,
    leaving: bool,
}

const COUNT_SECS: f32 = 0.9;

pub(super) fn progress(age: f32, length: f32) -> f32 {
    if length <= 0.0 {
        return if age >= 0.0 { 1.0 } else { 0.0 };
    }
    (age / length).clamp(0.0, 1.0)
}

/// How far across the band of light is, while it crosses.
fn shine(age: f32) -> Option<f32> {
    let a = (age - 1.0).max(0.0) % SHINE_EVERY;
    (age >= 1.0 && a < SHINE_SECS).then(|| {
        let k = a / SHINE_SECS;
        k * k * (3.0 - 2.0 * k)
    })
}

/// Which corner it is in, and how visible.
fn corner(age: f32, corners: usize) -> (usize, f32) {
    if corners < 2 {
        return (0, 1.0);
    }
    let n = (age / CORNER_SECS).max(0.0);
    let into = n.fract() * CORNER_SECS;
    let come = if n < 1.0 { 1.0 } else { into / CORNER_FADE };
    let go = (CORNER_SECS - into) / CORNER_FADE;
    (n as usize % corners, come.min(go).clamp(0.0, 1.0))
}

impl Scene {
    pub fn new(w: f32, h: f32, seconds: f32) -> Scene {
        Scene {
            w,
            h,
            seconds,
            items: Vec::new(),
        }
    }

    pub fn draw(&self, t: f32, c: &mut Canvas) {
        c.clear();
        for i in &self.items {
            i.draw(t, self.seconds, c);
        }
    }

    /// The part of the frame anything ever covers, as even whole pixels
    /// (x, y, width, height). None when there is nothing to draw.
    pub fn region(&self) -> Option<(u32, u32, u32, u32)> {
        let a = self
            .items
            .iter()
            .map(|i| i.reach())
            .reduce(|a, b| a.union(&b))?;
        let down = |v: f32, max: f32| (v.clamp(0.0, max) as u32) / 2 * 2;
        let (x, y) = (down(a.l - 1.0, self.w), down(a.t - 1.0, self.h));
        let up = |v: f32, max: f32| (v.clamp(0.0, max).ceil() as u32).div_ceil(2) * 2;
        let (r, b) = (up(a.r + 1.0, self.w), up(a.b + 1.0, self.h));
        (r > x && b > y).then(|| (x, y, r - x, b - y))
    }

    /// Whether the frame at `t` can be the one from `before` again.
    pub fn same(&self, before: f32, t: f32) -> bool {
        self.items.iter().all(|i| {
            i.shows_at(before) == i.shows_at(t)
                && (!i.shows_at(t) || (!i.moving(before) && !i.moving(t)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::text::{Font, Pen, line};
    use super::*;

    fn item(enter: Motion) -> Item {
        let l = line("ACE", Pen::Bundled(Font::Headline), 60.0, 0.0);
        let look = super::super::looks::words(&l, 100.0, 100.0, Ink::flat([255; 3])).unwrap();
        Item {
            area: Area::new(100.0, 100.0 - l.cap, l.width, l.cap),
            parts: vec![Part { look, delay: 0.0 }],
            from: 1.0,
            to: 3.0,
            enter,
            leave: enter,
            speed: Speed::Normal,
            opacity: 1.0,
            side: -1.0,
            accent: [0xef, 0x7a, 0x45],
            idle: Idle::Still,
            glow: None,
            homes: Vec::new(),
        }
    }

    fn drawn(s: &Scene, t: f32) -> (u64, Vec<u8>) {
        let mut c = Canvas::new(0.0, 0.0, s.w as u32, s.h as u32).unwrap();
        s.draw(t, &mut c);
        let sum = c.pix.pixels().iter().map(|p| p.alpha() as u64).sum();
        (sum, c.pix.data().to_vec())
    }

    #[test]
    fn every_motion_comes_in_rests_and_leaves() {
        for m in Motion::ALL {
            let mut s = Scene::new(400.0, 200.0, 4.0);
            s.items.push(item(m));
            assert_eq!(drawn(&s, 0.9).0, 0, "{m:?} before");
            assert_eq!(drawn(&s, 3.05).0, 0, "{m:?} after");
            let rest = drawn(&s, 2.0);
            assert!(rest.0 > 10_000, "{m:?} at rest");
            // At rest every motion ends in the same picture.
            let mut plain = s.clone();
            (plain.items[0].enter, plain.items[0].leave) = (Motion::None, Motion::None);
            assert_eq!(rest.1, drawn(&plain, 2.0).1, "{m:?}");
            assert!(s.same(1.9, 2.0), "{m:?} stands still");
            if m != Motion::None {
                assert_ne!(drawn(&s, 1.12).1, rest.1, "{m:?} coming in");
                assert_ne!(drawn(&s, 2.93).1, rest.1, "{m:?} leaving");
                assert!(!s.same(1.1, 1.12), "{m:?} moves");
            }
        }
    }

    #[test]
    fn nothing_is_drawn_outside_the_region() {
        for m in Motion::ALL {
            let mut s = Scene::new(600.0, 300.0, 4.0);
            let mut i = item(m);
            i.shift(150.0, 60.0);
            s.items.push(i);
            let (x, y, w, h) = s.region().unwrap();
            assert!(x % 2 == 0 && y % 2 == 0 && w % 2 == 0 && h % 2 == 0);
            for k in 0..60 {
                let t = 1.0 + k as f32 * 2.0 / 60.0;
                let (_, px) = drawn(&s, t);
                for (n, p) in px.as_chunks::<4>().0.iter().enumerate() {
                    let (px, py) = (n as u32 % 600, n as u32 / 600);
                    let inside = (x..x + w).contains(&px) && (y..y + h).contains(&py);
                    assert!(inside || p[3] == 0, "{m:?} at {t}: {px},{py}");
                }
            }
        }
    }

    #[test]
    fn a_short_text_still_comes_and_goes() {
        let mut s = Scene::new(400.0, 200.0, 4.0);
        let mut i = item(Motion::Type);
        i.to = 1.3;
        s.items.push(i);
        assert!(drawn(&s, 1.17).0 > 0);
    }

    #[test]
    fn a_watermark_visits_its_corners() {
        assert_eq!(corner(1.0, 4), (0, 1.0));
        assert_eq!(corner(CORNER_SECS * 1.5, 4), (1, 1.0));
        assert_eq!(corner(CORNER_SECS * 4.5, 4).0, 0);
        assert!(corner(CORNER_SECS - 0.1, 4).1 < 0.5);
        assert!(shine(0.5).is_none() && shine(1.4).is_some());
    }
}
