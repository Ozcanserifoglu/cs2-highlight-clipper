//! The caption, the view labels and the watermark: what they are made of and
//! where they go in each format.

use tiny_skia::{FilterQuality, Path, Pixmap, PixmapPaint, Transform};

use super::scene::{Area, Idle, Ink, Item, Look, Motion, Part, Rgb, SLANT, Scene, Sprite, polygon};
use super::text::{self, Font, Line, Pen};
use super::{Assets, CaptionLook, Mark, Overlay, Picture, Place, Stay};
use crate::finish::Format;

pub const CREAM: Rgb = [0xf1, 0xe4, 0xcc];
pub const DARK: Rgb = [0x17, 0x12, 0x0e];
pub const ORANGE: Rgb = [0xef, 0x7a, 0x45];
/// The second view's colour, and the first one's when that is teal already.
pub const TEAL: Rgb = [0x5f, 0xb7, 0xc3];

/// How long the caption stays when it does not stay for the whole clip.
pub const INTRO_SECS: f32 = 4.0;

/// Black or cream, whichever reads better on `c`.
pub fn on(c: Rgb) -> Rgb {
    let l = 0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32;
    if l > 110.0 { DARK } else { CREAM }
}

/// What the caption says.
#[derive(Debug, Clone, Default)]
pub struct Words {
    pub player: String,
    /// "1v2 clutch · 3K"
    pub title: String,
    pub score: f32,
}

/// One recorded view as it appears in the video, for as long as it does.
#[derive(Debug, Clone)]
pub struct Shown {
    pub name: String,
    /// The box the game's picture fills on the frame, black bars left out.
    pub picture: Area,
    pub from: f32,
    pub to: f32,
}

/// The video the overlay goes on.
#[derive(Debug, Clone)]
pub struct Stage {
    pub format: Format,
    pub w: f32,
    pub h: f32,
    pub seconds: f32,
    /// The killer's view first.
    pub views: Vec<Shown>,
}

impl Stage {
    /// The same video at another size.
    pub fn scaled(&self, w: f32, h: f32) -> Stage {
        let (kx, ky) = (w / self.w, h / self.h);
        let mut s = self.clone();
        (s.w, s.h) = (w, h);
        for v in &mut s.views {
            let p = v.picture;
            v.picture = Area {
                l: p.l * kx,
                t: p.t * ky,
                r: p.r * kx,
                b: p.b * ky,
            };
        }
        s
    }

    /// The same video with no view longer than `max` seconds, for a preview
    /// that does not take all day.
    pub fn shortened(&self, max: f32) -> Stage {
        let mut s = self.clone();
        if s.format != Format::Sequence {
            s.views.truncate(2);
        }
        let mut from = 0.0;
        for v in &mut s.views {
            let len = (v.to - v.from).min(max);
            (v.from, v.to) = (from, from + len);
            if s.format == Format::Sequence {
                from += len;
            }
        }
        s.seconds = s.views.iter().fold(0.0, |m, v| m.max(v.to));
        s
    }

    /// Two views with nothing in them, for when there is no clip to show.
    pub fn empty(format: Format) -> Stage {
        let boxes = match format {
            Format::Sequence => [Area::new(0.0, 0.0, 1920.0, 1080.0); 2],
            Format::SideBySide => [
                Area::new(0.0, 180.0, 960.0, 720.0),
                Area::new(960.0, 180.0, 960.0, 720.0),
            ],
            Format::Vertical => [
                Area::new(0.0, 0.0, 1080.0, 960.0),
                Area::new(0.0, 960.0, 1080.0, 960.0),
            ],
        };
        let (w, h) = match format {
            Format::Vertical => (1080.0, 1920.0),
            _ => (1920.0, 1080.0),
        };
        let view = |name: &str, picture: Area, from: f32| Shown {
            name: name.into(),
            picture,
            from,
            to: from + 8.0,
        };
        let second = if format == Format::Sequence { 8.0 } else { 0.0 };
        Stage {
            format,
            w,
            h,
            seconds: second + 8.0,
            views: vec![
                view("you", boxes[0], 0.0),
                view("the one you peeked", boxes[1], second),
            ],
        }
    }
}

/// Pieces of one item, built with its top left corner at 0, 0.
struct Kit<'a> {
    /// Pixels to a unit: 1 at 1080 lines.
    k: f32,
    own: Option<&'a text::Face>,
    parts: Vec<Part>,
    area: Option<Area>,
    glow: Option<Sprite>,
}

impl<'a> Kit<'a> {
    fn new(k: f32, assets: &'a Assets) -> Kit<'a> {
        Kit {
            k,
            own: assets.font.as_ref(),
            parts: Vec::new(),
            area: None,
            glow: None,
        }
    }

    fn pen(&self, f: Font) -> Pen<'a> {
        self.own.map_or(Pen::Bundled(f), Pen::Own)
    }

    fn cover(&mut self, a: Area) {
        self.area = Some(self.area.map_or(a, |b| b.union(&a)));
    }

    /// A slanted panel, `w` wide along its top.
    fn panel(&mut self, x: f32, y: f32, w: f32, h: f32, ink: Ink, delay: f32) {
        let s = h * SLANT;
        if let Some(sprite) = polygon(&[(x + s, y), (x + s + w, y), (x + w, y + h), (x, y + h)])
            .and_then(|p| Sprite::shape(&p, ink))
        {
            self.parts.push(Part {
                look: Look::Picture(sprite),
                delay,
            });
        }
        self.cover(Area::new(x, y, w + s, h));
    }

    fn words(&mut self, l: &Line, x: f32, base: f32, ink: Ink, delay: f32) {
        if let Some(look) = words(l, x, base, ink) {
            self.parts.push(Part { look, delay });
        }
        self.cover(Area::new(x, base - l.cap, l.width, l.cap));
    }

    /// The score, counting up. `x` is its right edge.
    fn score(
        &mut self,
        score: f32,
        (pen, size): (Pen, f32),
        (right, base): (f32, f32),
        ink: Ink,
        d: f32,
    ) {
        let last = score.round().max(0.0) as u32;
        let steps = 14.min(last.max(1));
        let mut seen = Vec::new();
        for i in 0..=steps {
            let n = (last as f32 * i as f32 / steps as f32).round() as u32;
            let l = text::line(&n.to_string(), pen, size, 0.0);
            if let Some(s) = l
                .path(right - l.width, base)
                .and_then(|p| Sprite::shape(&p, ink))
            {
                seen.push(s);
            }
        }
        if !seen.is_empty() {
            self.parts.push(Part {
                look: Look::Count(seen),
                delay: d,
            });
        }
    }

    fn item(self, at: impl FnOnce(f32, f32) -> (f32, f32)) -> Option<Item> {
        let a = self.area?;
        let (x, y) = at(a.w(), a.h());
        let mut item = Item {
            area: a,
            parts: self.parts,
            from: 0.0,
            to: 0.0,
            enter: Motion::None,
            leave: Motion::None,
            speed: Default::default(),
            opacity: 1.0,
            side: 0.0,
            accent: ORANGE,
            idle: Idle::Still,
            glow: self.glow,
            homes: Vec::new(),
        };
        item.shift((x - a.l).round(), (y - a.t).round());
        Some(item)
    }
}

/// Words that can move letter by letter.
pub fn words(l: &Line, x: f32, base: f32, ink: Ink) -> Option<Look> {
    let whole = Sprite::shape(&l.path(x, base)?, ink)?;
    let letters = l
        .glyphs
        .iter()
        .filter_map(|g| {
            let p: Path = g
                .path
                .clone()?
                .transform(Transform::from_translate(x, base))?;
            Sprite::shape(&p, ink)
        })
        .collect();
    let up = l.cap * 1.32;
    Some(Look::Words {
        whole,
        letters,
        line: Area::new(x, base - up, l.width, up + l.descent.max(l.cap * 0.3)),
    })
}

impl Item {
    pub fn shift(&mut self, x: f32, y: f32) {
        self.area = self.area.shift(x, y);
        let go = |s: &mut Sprite| {
            s.x += x;
            s.y += y;
        };
        for p in &mut self.parts {
            match &mut p.look {
                Look::Picture(s) => go(s),
                Look::Words {
                    whole,
                    letters,
                    line,
                } => {
                    go(whole);
                    letters.iter_mut().for_each(go);
                    *line = line.shift(x, y);
                }
                Look::Count(v) => v.iter_mut().for_each(go),
                Look::Progress(a, _) => *a = a.shift(x, y),
            }
        }
        if let Some(g) = &mut self.glow {
            go(g);
        }
    }
}

/// Where a `w` by `h` box goes inside `area`.
fn put(place: Place, area: &Area, w: f32, h: f32) -> (f32, f32) {
    let x = match place {
        Place::TopLeft | Place::BottomLeft => area.l,
        Place::Top | Place::Middle | Place::Bottom => (area.l + area.r - w) / 2.0,
        Place::TopRight | Place::BottomRight => area.r - w,
    };
    let y = match place {
        Place::TopLeft | Place::Top | Place::TopRight => area.t,
        Place::Middle => (area.t + area.b - h) / 2.0,
        Place::BottomLeft | Place::Bottom | Place::BottomRight => area.b - h,
    };
    (x, y)
}

/// The side a slide comes from.
fn side(place: Place) -> f32 {
    match place {
        Place::TopLeft | Place::BottomLeft => -1.0,
        Place::TopRight | Place::BottomRight => 1.0,
        _ => 0.0,
    }
}

/// "peek" and "3K" from "3K · peek", in capitals.
fn title_parts(title: &str) -> Vec<String> {
    title
        .split('·')
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Score block, name and moment on slanted panels: the logo's cut.
fn slice(kit: &mut Kit, w: &Words, o: &Overlay, accent: Rgb, max: f32) {
    let k = kit.k;
    let h = 118.0 * k;
    let lean = h * SLANT;
    let mut x = 0.0;
    let soft = (16.0 * k, 0.45);
    if o.score {
        let pen = kit.pen(Font::Heavy);
        let size = 74.0 * k;
        let n = text::line(&format!("{:.0}", w.score), pen, size, 0.0);
        let block = n.width + 40.0 * k;
        kit.panel(
            0.0,
            0.0,
            block,
            h,
            Ink::flat(accent).shadow(soft.0, soft.1),
            0.0,
        );
        let right = (block + lean + n.width) / 2.0;
        let base = (h + n.cap) / 2.0;
        kit.score(
            w.score,
            (pen, size),
            (right, base),
            Ink::flat(on(accent)),
            1.0,
        );
        x = block + 9.0 * k;
    } else {
        kit.panel(0.0, 0.0, 14.0 * k, h, Ink::flat(accent), 0.0);
        x += 23.0 * k;
    }
    let room = max - x - lean - 60.0 * k;
    let name = text::fit(&w.player, kit.pen(Font::Headline), 58.0 * k, 0.0, room);
    let title = title_parts(&w.title).join("  ·  ");
    let title = text::fit(&title, kit.pen(Font::Headline), 31.0 * k, 0.05, room);
    let wide = name.width.max(title.width) + lean + 40.0 * k;
    kit.panel(
        x,
        0.0,
        wide,
        h,
        Ink::flat(DARK).alpha(0.93).shadow(soft.0, soft.1),
        1.0,
    );
    // The words lean with the panel: the lower line starts further left.
    let left = x + lean + 16.0 * k;
    if title.width > 0.0 {
        kit.words(&name, left, 59.0 * k, Ink::flat(CREAM), 2.0);
        kit.words(&title, left - 11.0 * k, 98.0 * k, Ink::flat(accent), 3.0);
    } else {
        let base = (h + name.cap) / 2.0;
        kit.words(&name, left, base, Ink::flat(CREAM), 2.0);
    }
}

/// The moment in poster letters, the name on a slanted tag over its corner.
fn punch(kit: &mut Kit, w: &Words, o: &Overlay, accent: Rgb, max: f32) {
    let k = kit.k;
    let mut titles = title_parts(&w.title).into_iter();
    let first = titles.next().unwrap_or_default();
    let more = titles.collect::<Vec<_>>().join("  ·  ");
    let big = text::fit(&first, kit.pen(Font::Heavy), 190.0 * k, 0.01, max);
    let ink = Ink::flat(CREAM).edge(DARK, 16.0 * k).shadow(20.0 * k, 0.55);
    kit.words(&big, 0.0, 0.0, ink, 0.0);

    let h = 62.0 * k;
    let lean = h * SLANT;
    let top = -14.0 * k;
    let extra = match (o.score, more.is_empty()) {
        (true, true) => format!("{:.0}", w.score),
        (true, false) => format!("{more}  ·  {:.0}", w.score),
        (false, _) => more,
    };
    let extra = text::line(&extra, kit.pen(Font::Italic), 50.0 * k, 0.0);
    // The name makes room for the box after it.
    let room = max - extra.width - 2.0 * lean - 61.0 * k;
    let name = text::fit(
        &w.player,
        kit.pen(Font::Italic),
        50.0 * k,
        0.0,
        room.clamp(max * 0.2, max * 0.7),
    );
    let wide = name.width + lean + 34.0 * k;
    let x = -10.0 * k;
    kit.panel(
        x,
        top,
        wide,
        h,
        Ink::flat(accent).shadow(10.0 * k, 0.4),
        2.0,
    );
    let base = top + (h + name.cap) / 2.0;
    kit.words(&name, x + lean + 14.0 * k, base, Ink::flat(on(accent)), 3.0);
    if extra.width > 0.0 {
        let l = extra;
        let x = x + wide + 7.0 * k;
        kit.panel(
            x,
            top,
            l.width + lean + 30.0 * k,
            h,
            Ink::flat(DARK).alpha(0.95).shadow(10.0 * k, 0.4),
            3.0,
        );
        kit.words(&l, x + lean + 12.0 * k, base, Ink::flat(CREAM), 4.0);
    }
}

/// A strip across the whole picture with a line that fills as it plays.
fn bar(kit: &mut Kit, w: &Words, o: &Overlay, accent: Rgb, wide: f32) {
    let k = kit.k;
    let h = 66.0 * k;
    let rect = [(0.0, 0.0), (wide, 0.0), (wide, h), (0.0, h)];
    if let Some(s) = polygon(&rect).and_then(|p| Sprite::shape(&p, Ink::flat(DARK).alpha(0.88))) {
        kit.parts.push(Part {
            look: Look::Picture(s),
            delay: 0.0,
        });
    }
    kit.cover(Area::new(0.0, 0.0, wide, h));
    kit.parts.push(Part {
        look: Look::Progress(Area::new(0.0, 0.0, wide, (5.0 * k).max(1.0)), accent),
        delay: 1.0,
    });
    let pad = 26.0 * k;
    let size = 40.0 * k;
    let pen = kit.pen(Font::Headline);
    let name = text::fit(&w.player, pen, size, 0.0, wide * 0.42);
    let base = (h + 5.0 * k + name.cap) / 2.0;
    kit.words(&name, pad, base, Ink::flat(CREAM), 1.0);
    let mut right = wide - pad;
    if o.score {
        let n = text::line(&format!("{:.0}", w.score), pen, size, 0.0);
        kit.score(w.score, (pen, size), (right, base), Ink::flat(accent), 2.0);
        right -= n.width + 22.0 * k;
    }
    let title = title_parts(&w.title).join("  ·  ");
    let title = text::fit(&title, pen, 30.0 * k, 0.05, wide * 0.36);
    // Line the smaller capitals up with the middle of the larger ones.
    let up = (name.cap - title.cap) / 2.0;
    kit.words(
        &title,
        right - title.width,
        base - up,
        Ink::flat(CREAM),
        2.0,
    );
}

/// Words alone, with a soft shadow.
fn clean(kit: &mut Kit, w: &Words, o: &Overlay, accent: Rgb, place: Place, max: f32) {
    let k = kit.k;
    let soft = |c| Ink::flat(c).edge(DARK, 5.0 * k).shadow(9.0 * k, 0.7);
    let name = text::fit(&w.player, kit.pen(Font::Headline), 64.0 * k, 0.0, max);
    let mut under = title_parts(&w.title);
    if o.score {
        under.push(format!("{:.0}", w.score));
    }
    let l = text::fit(
        &under.join("  ·  "),
        kit.pen(Font::Headline),
        36.0 * k,
        0.05,
        max,
    );
    let wide = name.width.max(l.width);
    let x = |w: f32| match side(place) {
        s if s < 0.0 => 0.0,
        s if s > 0.0 => wide - w,
        _ => (wide - w) / 2.0,
    };
    kit.words(&name, x(name.width), 0.0, soft(CREAM), 0.0);
    kit.words(&l, x(l.width), 42.0 * k, soft(accent), 2.0);
}

/// Whose eyes a view is seen through, smaller than the caption.
fn view_label(kit: &mut Kit, name: &str, what: &str, look: CaptionLook, accent: Rgb, max: f32) {
    let k = kit.k;
    if look == CaptionLook::Clean {
        let soft = |c| Ink::flat(c).edge(DARK, 4.0 * k).shadow(8.0 * k, 0.7);
        let what = text::line(what, kit.pen(Font::Headline), 28.0 * k, 0.05);
        let name = text::fit(name, kit.pen(Font::Headline), 48.0 * k, 0.0, max);
        kit.words(&name, 0.0, 0.0, soft(CREAM), 0.0);
        kit.words(&what, 0.0, 32.0 * k, soft(accent), 1.0);
        return;
    }
    let h = 58.0 * k;
    let lean = h * SLANT;
    let what = text::line(what, kit.pen(Font::Headline), 28.0 * k, 0.05);
    let block = what.width + lean + 24.0 * k;
    let soft = (10.0 * k, 0.4);
    kit.panel(
        0.0,
        0.0,
        block,
        h,
        Ink::flat(accent).shadow(soft.0, soft.1),
        0.0,
    );
    let mid = |l: &Line| (h + l.cap) / 2.0;
    kit.words(
        &what,
        lean + 10.0 * k,
        mid(&what),
        Ink::flat(on(accent)),
        1.0,
    );
    let x = block + 6.0 * k;
    let room = max - x - lean - 40.0 * k;
    let name = text::fit(name, kit.pen(Font::Headline), 42.0 * k, 0.0, room);
    let ink = Ink::flat(DARK).alpha(0.93).shadow(soft.0, soft.1);
    kit.panel(x, 0.0, name.width + lean + 28.0 * k, h, ink, 1.0);
    kit.words(
        &name,
        x + lean + 12.0 * k,
        mid(&name),
        Ink::flat(CREAM),
        2.0,
    );
}

/// Between the words over the views side by side and the side of their view.
const EDGE: f32 = 28.0;

/// The room captions and watermarks keep to: inside the game's picture, and
/// on vertical videos clear of what TikTok, Shorts and Reels draw on top.
fn safe(stage: &Stage) -> Area {
    let k = stage.w.min(stage.h) / 1080.0;
    match stage.format {
        Format::Vertical => Area {
            l: 54.0 * k,
            t: 150.0 * k,
            r: stage.w - 54.0 * k,
            b: stage.h - 380.0 * k,
        },
        Format::SideBySide => {
            let all = stage
                .views
                .iter()
                .map(|v| v.picture)
                .reduce(|a, b| a.union(&b))
                .unwrap_or(Area::new(0.0, 0.0, stage.w, stage.h));
            Area {
                l: all.l + EDGE * k,
                t: (all.t - 210.0 * k).max(20.0 * k),
                r: all.r - EDGE * k,
                b: (all.b + 84.0 * k).min(stage.h - 20.0 * k),
            }
        }
        Format::Sequence => stage
            .views
            .first()
            .map(|v| v.picture)
            .unwrap_or(Area::new(0.0, 0.0, stage.w, stage.h))
            .grow(-44.0 * k, -44.0 * k),
    }
}

/// The caption, the labels and the watermark for one finished video.
pub fn build(stage: &Stage, w: &Words, o: &Overlay, assets: &Assets) -> Scene {
    let mut scene = Scene::new(stage.w, stage.h, stage.seconds);
    if o.look != CaptionLook::Off {
        caption(&mut scene, stage, w, o, assets);
    }
    if let Some(m) = watermark(stage, o, assets, &scene) {
        scene.items.push(m);
    }
    scene
}

fn caption(scene: &mut Scene, stage: &Stage, w: &Words, o: &Overlay, assets: &Assets) {
    let one = stage.w.min(stage.h) / 1080.0;
    let size = o.size.clamp(50, 200) as f32 / 100.0;
    let accent = o.accent;
    let second = if accent == TEAL { ORANGE } else { TEAL };
    let vertical = stage.format == Format::Vertical;
    // Whether two views share the picture from the start.
    let split = vertical && stage.views.get(1).is_some_and(|v| v.from <= 0.0);
    let beside = stage.format == Format::SideBySide;
    let area = safe(stage);
    // Words have to be larger on a phone, and Punch is taller than the strip
    // over two 5:4 views.
    let k = one
        * size
        * match (stage.format, o.look) {
            (Format::SideBySide, CaptionLook::Punch) => 0.8,
            (Format::Sequence | Format::SideBySide, _) => 1.0,
            (Format::Vertical, _) => 1.22,
        };

    // On its own it goes to the corner each format has free.
    let place = o.place.unwrap_or(match (stage.format, o.look) {
        (_, CaptionLook::Bar) => Place::Bottom,
        (Format::Sequence, CaptionLook::Punch) => Place::Bottom,
        (Format::Sequence, _) => Place::BottomLeft,
        (Format::SideBySide, _) => Place::TopLeft,
        (Format::Vertical, CaptionLook::Punch) => Place::Middle,
        (Format::Vertical, _) => Place::BottomLeft,
    });
    let lone = o.place.is_none();

    // The strip is as wide as the picture; the others as wide as they need.
    let strip = match stage.format {
        Format::Sequence => stage
            .views
            .first()
            .map_or(Area::new(0.0, 0.0, stage.w, stage.h), |v| v.picture),
        Format::SideBySide => Area {
            l: area.l - EDGE * one,
            t: stage.views.first().map_or(0.0, |v| v.picture.t),
            r: area.r + EDGE * one,
            b: stage.views.first().map_or(stage.h, |v| v.picture.b),
        },
        Format::Vertical => Area::new(0.0, area.t, stage.w, area.h()),
    };
    let seam = stage.h / 2.0;
    let mut kit = Kit::new(k, assets);
    // On its own beside another view it keeps to the first one's side.
    let max = match stage.views.first() {
        Some(v) if lone && beside => v.picture.w().min(area.w() / 2.0) * 0.94,
        _ => area.w() * 0.94,
    };
    match o.look {
        CaptionLook::Slice => slice(&mut kit, w, o, accent, max),
        CaptionLook::Punch => punch(&mut kit, w, o, accent, max),
        CaptionLook::Bar => bar(&mut kit, w, o, accent, strip.w()),
        CaptionLook::Clean => clean(&mut kit, w, o, accent, place, max),
        CaptionLook::Off => return,
    }
    let near = 26.0 * one;
    // Over or under the views side by side: near them, in the middle of the
    // strip when that is low, and never off the video.
    let above = |top: f32, ih: f32| (top - ih - near).max((top - ih) / 2.0).max(0.0);
    let below = |bottom: f32, ih: f32| stage.h - above(stage.h - bottom, ih) - ih;
    let item = kit.item(|iw, ih| {
        if o.look == CaptionLook::Bar {
            let top = matches!(place, Place::TopLeft | Place::Top | Place::TopRight);
            let y = match (stage.format, top) {
                (Format::Vertical, _) if split => seam - ih / 2.0,
                (Format::SideBySide, true) => above(strip.t, ih),
                (Format::SideBySide, false) => below(strip.b, ih),
                (_, true) => strip.t,
                (_, false) => strip.b - ih,
            };
            return (strip.l, y);
        }
        // Side by side it stands on the first view, and on a split vertical
        // video just over the seam: both views stay clear.
        let (x, y) = put(place, &area, iw, ih);
        match () {
            _ if lone && beside => (x, above(strip.t, ih)),
            _ if lone && split && o.look == CaptionLook::Punch => (x, seam - ih / 2.0),
            _ if lone && split => (x, seam - ih - near),
            _ => (x, y),
        }
    });
    let Some(mut item) = item else { return };
    let whole = o.stay == Stay::Whole || beside || o.look == CaptionLook::Bar;
    let first_ends = if stage.format == Format::Sequence && o.look != CaptionLook::Bar {
        stage.views.first().map_or(stage.seconds, |v| v.to)
    } else {
        stage.seconds
    };
    let start = 0.15f32.min(stage.seconds * 0.1);
    let end = |from: f32, last: f32| {
        if whole {
            last
        } else {
            (from + INTRO_SECS).min(last)
        }
    };
    let dress = |i: &mut Item, from: f32, to: f32, place: Place, accent: Rgb| {
        i.from = from;
        i.to = to;
        i.enter = o.motion;
        // Nothing leaves on the last frames: the clip ends first.
        i.leave = if to >= stage.seconds - 0.01 {
            Motion::None
        } else {
            o.motion
        };
        i.speed = o.speed;
        i.side = side(place);
        i.accent = accent;
    };
    dress(&mut item, start, end(start, first_ends), place, accent);
    let card = item.area;
    scene.items.push(item);

    if !o.views {
        return;
    }
    for v in stage.views.iter().skip(1) {
        let mut kit = Kit::new(k, assets);
        let max = if beside {
            v.picture.w() - 2.0 * EDGE * one
        } else {
            max
        };
        view_label(&mut kit, &v.name, "VICTIM'S VIEW", o.look, second, max);
        let place = match stage.format {
            // One after another, the label takes the caption's corner.
            Format::Sequence if o.look == CaptionLook::Punch => Place::BottomLeft,
            _ => match place {
                Place::Middle | Place::Top | Place::Bottom => {
                    if stage.format == Format::Sequence && o.look != CaptionLook::Bar {
                        place
                    } else {
                        Place::BottomLeft
                    }
                }
                p => p,
            },
        };
        let Some(mut label) = kit.item(|iw, ih| {
            // Its usual spot, then the ones beside the caption.
            let (x, tries) = match stage.format {
                Format::SideBySide => {
                    let p = v.picture;
                    let tries = vec![above(p.t, ih), below(p.b, ih), p.t + near];
                    (p.l + EDGE * one, tries)
                }
                Format::Vertical => (area.l, vec![seam + near]),
                Format::Sequence => {
                    let (x, y) = put(place, &area, iw, ih);
                    (x, vec![y])
                }
            };
            let beside = [card.b + near, card.t - ih - near];
            // One after another, the caption has left before the next view
            // starts; only the strip stays all the way.
            let shared = stage.format != Format::Sequence || o.look == CaptionLook::Bar;
            let free = |y: &f32| {
                let a = Area::new(x, *y, iw, ih);
                a.t >= 0.0 && a.b <= stage.h && !(shared && a.touches(&card))
            };
            let y = tries.iter().chain(&beside).copied().find(free);
            (x, y.unwrap_or(tries[0]))
        }) else {
            continue;
        };
        let (from, to) = if stage.format == Format::Sequence {
            (v.from + 0.15, end(v.from + 0.15, v.to))
        } else if v.from <= 0.0 {
            (start + 0.45, end(start, v.to))
        } else {
            (v.from + 0.15, end(v.from + 0.15, v.to))
        };
        if to <= from {
            continue;
        }
        let side = if stage.format == Format::SideBySide {
            Place::BottomRight
        } else {
            Place::BottomLeft
        };
        dress(&mut label, from, to, side, second);
        scene.items.push(label);
    }
}

/// The logo's mark on a `size` box at `x`, `y`: the cut frame and the play
/// triangle, read from the logo file.
fn mark(x: f32, y: f32, size: f32) -> Option<(Path, Path)> {
    let k = size / 100.0;
    let at = Transform::from_translate(x, y).pre_scale(k, k);
    let svg = include_str!("../../packaging/logo/mark-dark.svg");
    let mut paths = svg
        .split(" d=\"")
        .skip(1)
        .filter_map(|p| svg_path(p.split('"').next()?)?.transform(at));
    Some((paths.next()?, paths.next()?))
}

/// The paths the logo files use: `M`, `L`, `H`, `V`, `Q` and `Z`, all with
/// places on the page and not steps from the last one.
pub(super) fn svg_path(d: &str) -> Option<Path> {
    let mut b = tiny_skia::PathBuilder::new();
    let (mut x, mut y) = (0.0, 0.0);
    let mut rest = d.trim();
    while let Some(c) = rest.chars().next() {
        let args = &rest[c.len_utf8()..];
        let end = args.find(|c: char| c.is_ascii_alphabetic());
        let end = end.unwrap_or(args.len());
        let nums = args[..end]
            .split_whitespace()
            .map(|n| n.parse::<f32>().ok())
            .collect::<Option<Vec<f32>>>()?;
        // Numbers that go on after a command repeat it.
        let each = match c {
            'M' | 'L' => 2,
            'H' | 'V' => 1,
            'Q' => 4,
            'Z' if nums.is_empty() => {
                b.close();
                1
            }
            _ => return None,
        };
        if nums.len() % each != 0 {
            return None;
        }
        for (i, n) in nums.chunks_exact(each).enumerate() {
            match (c, n) {
                ('H', &[px]) => x = px,
                ('V', &[py]) => y = py,
                (_, &[.., px, py]) => (x, y) = (px, py),
                _ => return None,
            }
            match (c, n) {
                ('M', _) if i == 0 => b.move_to(x, y),
                ('Q', &[cx, cy, ..]) => b.quad_to(cx, cy, x, y),
                _ => b.line_to(x, y),
            }
        }
        rest = &args[end..];
    }
    b.finish()
}

/// The watermark, out of the caption's way.
fn watermark(stage: &Stage, o: &Overlay, assets: &Assets, scene: &Scene) -> Option<Item> {
    let one = stage.w.min(stage.h) / 1080.0;
    let area = safe(stage);
    let m = &o.watermark;
    let mut item = mark_item(m, one, &area, assets)?;
    let taken: Vec<Area> = scene.items.iter().map(|i| i.area).collect();
    let near = if stage.format == Format::SideBySide {
        70.0 * one
    } else {
        12.0 * one
    };
    let free = |a: &Area| !taken.iter().any(|t| t.grow(near, near).touches(a));
    let mut place = m.place;
    if m.idle == Idle::Corners && m.place == Place::Middle {
        place = Place::TopLeft;
    }
    let own = item.area;
    let spot = |p: Place| {
        let (x, y) = put(p, &area, own.w(), own.h());
        Area::new(x, y, own.w(), own.h())
    };
    // The chosen place, else the same side at the other end, else any corner.
    let mut tries = vec![place, place.flip()];
    tries.extend(Place::CORNERS);
    let home = tries
        .iter()
        .copied()
        .find(|p| free(&spot(*p)))
        .unwrap_or(place);
    let at = spot(home);
    item.shift((at.l - own.l).round(), (at.t - own.t).round());
    if m.idle == Idle::Corners {
        let first = Place::CORNERS.iter().position(|c| *c == home).unwrap_or(0);
        item.homes = (0..4)
            .map(|i| Place::CORNERS[(first + i) % 4])
            .filter(|p| free(&spot(*p)))
            .map(|p| {
                let a = spot(p);
                ((a.l - at.l).round(), (a.t - at.t).round())
            })
            .collect();
    }
    item.side = side(home);
    item.from = 0.0;
    item.to = stage.seconds.max(0.1) + 1.0;
    Some(item)
}

/// The watermark alone, at 0, 0. `one` is pixels to a unit.
pub fn mark_item(m: &Mark, one: f32, area: &Area, assets: &Assets) -> Option<Item> {
    // At 100% the letters are a little smaller than the caption's name.
    let k = one * m.size.clamp(30, 300) as f32 / 100.0;
    let mut kit = Kit::new(k, assets);
    let soft = Ink::flat(m.color).shadow(7.0 * k, 0.6);
    let bare = Ink::flat([255; 3]);
    match m.picture {
        Picture::Off => return None,
        Picture::Text => {
            let l = text::fit(m.text.trim(), kit.pen(m.font), 42.0 * k, 0.01, area.w());
            kit.words(&l, 0.0, 0.0, soft, 0.0);
            kit.glow = l.path(0.0, 0.0).and_then(|p| Sprite::shape(&p, bare));
        }
        Picture::Logo => {
            let size = 54.0 * k;
            let (frame, play) = mark(0.0, 0.0, size)?;
            let look = Sprite::shapes(&[(&frame, soft), (&play, Ink::flat(ORANGE))])?;
            kit.parts.push(Part {
                look: Look::Picture(look),
                delay: 0.0,
            });
            kit.cover(Area::new(0.0, 0.0, size, size));
            let l = text::line("CS CLIPPER", kit.pen(Font::Headline), 43.0 * k, 0.01);
            let (x, base) = (size + 14.0 * k, (size + l.cap) / 2.0);
            kit.words(&l, x, base, soft, 1.0);
            let p = l.path(x, base)?;
            kit.glow = Sprite::shapes(&[(&frame, bare), (&play, bare), (&p, bare)]);
        }
        Picture::Image => {
            let img = assets.image.as_ref()?;
            // As tall as 110 units, or as wide as four of that.
            let (iw, ih) = (img.width() as f32, img.height() as f32);
            let s = (110.0 * k / ih).min(440.0 * k / iw).min(area.w() / iw);
            let sprite = Sprite {
                pix: resized(img, s)?,
                x: 0.0,
                y: 0.0,
            };
            kit.cover(Area::new(
                0.0,
                0.0,
                sprite.pix.width() as f32,
                sprite.pix.height() as f32,
            ));
            kit.glow = Some(sprite.tinted([255; 3]));
            kit.parts.push(Part {
                look: Look::Picture(sprite),
                delay: 0.0,
            });
        }
    }
    let mut item = kit.item(|_, _| (0.0, 0.0))?;
    item.enter = m.motion;
    item.idle = m.idle;
    item.opacity = m.opacity.clamp(5, 100) as f32 / 100.0;
    Some(item)
}

/// `img` at `s` times its size. Halved step by step first, so a big picture
/// made small keeps its thin lines.
fn resized(img: &Pixmap, s: f32) -> Option<Pixmap> {
    let paint = PixmapPaint {
        quality: FilterQuality::Bilinear,
        ..Default::default()
    };
    let to = |src: &Pixmap, w: u32, h: u32| {
        let mut out = Pixmap::new(w.max(1), h.max(1))?;
        let tf = Transform::from_scale(
            out.width() as f32 / src.width() as f32,
            out.height() as f32 / src.height() as f32,
        );
        out.draw_pixmap(0, 0, src.as_ref(), &paint, tf, None);
        Some(out)
    };
    let (w, h) = (
        (img.width() as f32 * s).round() as u32,
        (img.height() as f32 * s).round() as u32,
    );
    let mut now = img.clone();
    while now.width() > w.max(1) * 2 && now.height() > h.max(1) * 2 {
        now = to(&now, now.width() / 2, now.height() / 2)?;
    }
    to(&now, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::stream::Track;

    pub fn stage(format: Format) -> Stage {
        let (w, h) = match format {
            Format::Vertical => (1080.0, 1920.0),
            _ => (1920.0, 1080.0),
        };
        let view = |name: &str, picture, from, to| Shown {
            name: name.into(),
            picture,
            from,
            to,
        };
        let views = match format {
            Format::Sequence => vec![
                view("alice", Area::new(240.0, 0.0, 1440.0, 1080.0), 0.0, 8.0),
                view("bob", Area::new(240.0, 0.0, 1440.0, 1080.0), 8.0, 15.0),
            ],
            Format::SideBySide => vec![
                view("alice", Area::new(0.0, 180.0, 960.0, 720.0), 0.0, 8.0),
                view("bob", Area::new(960.0, 180.0, 960.0, 720.0), 0.0, 8.0),
            ],
            Format::Vertical => vec![
                view("alice", Area::new(0.0, 0.0, 1080.0, 960.0), 0.0, 8.0),
                view("bob", Area::new(0.0, 960.0, 1080.0, 960.0), 0.0, 8.0),
            ],
        };
        Stage {
            format,
            w,
            h,
            seconds: views.last().unwrap().to,
            views,
        }
    }

    const FORMATS: [Format; 3] = [Format::Sequence, Format::SideBySide, Format::Vertical];

    fn words() -> Words {
        Words {
            player: "a rather long player name ışğ 王".into(),
            title: "1v3 clutch · 3K".into(),
            score: 87.4,
        }
    }

    #[test]
    fn every_look_fits_every_format_and_place() {
        let places = std::iter::once(None).chain(Place::ALL.map(Some));
        for place in places {
            for look in CaptionLook::ALL {
                for f in FORMATS {
                    let o = Overlay {
                        look,
                        place,
                        watermark: Mark {
                            picture: Picture::Logo,
                            ..Default::default()
                        },
                        ..Default::default()
                    };
                    let st = stage(f);
                    let s = build(&st, &words(), &o, &Assets::default());
                    let labels = usize::from(look != CaptionLook::Off) * 2;
                    assert_eq!(s.items.len(), labels + 1, "{look:?} {f:?} {place:?}");
                    for (n, i) in s.items.iter().enumerate() {
                        let a = i.area;
                        assert!(
                            a.l >= -1.0 && a.t >= -1.0 && a.r <= st.w + 1.0 && a.b <= st.h + 1.0,
                            "{look:?} {f:?} {place:?}: {a:?}"
                        );
                        // What shows at the same time does not overlap.
                        for j in &s.items[n + 1..] {
                            let together = i.from < j.to && j.from < i.to;
                            assert!(
                                !(together && a.touches(&j.area)),
                                "{look:?} {f:?} {place:?}: {a:?} on {:?}",
                                j.area
                            );
                        }
                    }
                }
            }
        }
    }

    /// 5:4, 4:3 and 16:9 leave strips of different heights, and the caption
    /// can be made larger than some of them.
    #[test]
    fn side_by_side_fits_every_shape_and_size() {
        for tall in [768.0, 720.0, 540.0] {
            let mut st = stage(Format::SideBySide);
            let top = (1080.0 - tall) / 2.0;
            for (i, v) in st.views.iter_mut().enumerate() {
                v.picture = Area::new(960.0 * i as f32, top, 960.0, tall);
            }
            for look in CaptionLook::ALL {
                for size in [60, 100, 130, 160] {
                    let o = Overlay {
                        look,
                        size,
                        ..Default::default()
                    };
                    let s = build(&st, &words(), &o, &Assets::default());
                    let what = format!("{look:?} {size}% over {tall}");
                    for (n, i) in s.items.iter().enumerate() {
                        let a = i.area;
                        assert!(a.t >= -1.0 && a.b <= st.h + 1.0, "{what}: {a:?}");
                        assert!(
                            look == CaptionLook::Bar || n > 0 || a.r <= 960.0,
                            "{what}: {a:?}"
                        );
                        let clear = a.b <= top + 1.0 || a.t >= top + tall - 1.0;
                        assert!(clear || size > 100, "{what} covers the game: {a:?}");
                        for j in &s.items[n + 1..] {
                            assert!(!a.touches(&j.area), "{what}: {a:?} on {:?}", j.area);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_caption_leaves_unless_told_to_stay() {
        let st = stage(Format::Sequence);
        let mut o = Overlay::default();
        let s = build(&st, &words(), &o, &Assets::default());
        assert!((s.items[0].to - 4.15).abs() < 0.01);
        assert_eq!(s.items[1].from, 8.15);
        o.stay = Stay::Whole;
        let s = build(&st, &words(), &o, &Assets::default());
        // The killer's caption makes room for the victim's label.
        assert_eq!((s.items[0].to, s.items[1].to), (8.0, 15.0));
        o.views = false;
        assert_eq!(build(&st, &words(), &o, &Assets::default()).items.len(), 1);
    }

    #[test]
    fn nothing_to_draw_makes_no_track() {
        let mut o = Overlay {
            look: CaptionLook::Off,
            ..Default::default()
        };
        let st = stage(Format::Vertical);
        let track = |o: &Overlay| {
            let s = build(&st, &words(), o, &Assets::default());
            Track::new(s, 60.0, 0.0, 1.0)
        };
        assert!(track(&o).is_none());
        // A missing picture leaves the watermark out.
        o.watermark.picture = Picture::Image;
        o.watermark.image = "gone.png".into();
        assert!(track(&o).is_none());
        o.watermark.picture = Picture::Text;
        o.watermark.text = "@me".into();
        let t = track(&o).unwrap();
        let size: Vec<usize> = t.input()[5]
            .split('x')
            .map(|n| n.parse().unwrap())
            .collect();
        // It goes on past the end until the reader has enough.
        let mut out = vec![0; size[0] * size[1] * 4 * 90];
        t.write(&mut out[..]);
        assert!(out.iter().any(|&b| b != 0));
    }
}
