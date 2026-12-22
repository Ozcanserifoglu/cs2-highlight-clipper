//! Turning words into shapes: the bundled fonts, the system fonts that fill
//! in for letters those lack, and the outlines of a line of text.

use std::path::Path as FilePath;
use std::sync::{Arc, OnceLock};

use harfrust::{Buffer, ShapeOptions, ShaperFont, font::Blob};
use serde::{Deserialize, Serialize};
use tiny_skia::{Path, PathBuilder, Transform};

/// Finlandica Headline ExtraBold: the overlay's main face and the app's
/// headings.
pub const HEADLINE: &[u8] = include_bytes!("../../assets/fonts/FinlandicaHeadline-ExtraBold.ttf");

/// Typefaces the overlay can write in. All of them have Turkish and Cyrillic
/// letters. The aliases are the fonts of the first test builds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Font {
    /// Finlandica Headline ExtraBold.
    #[default]
    #[serde(alias = "barlow")]
    Headline,
    #[serde(alias = "fast")]
    Italic,
    /// Finlandica Headline Black.
    #[serde(alias = "poster")]
    Heavy,
    /// Sofia Sans Condensed ExtraBold, for long lines.
    #[serde(alias = "tech")]
    Narrow,
}

impl Font {
    pub const ALL: [Font; 4] = [Font::Headline, Font::Italic, Font::Heavy, Font::Narrow];

    pub fn label(self) -> &'static str {
        match self {
            Font::Headline => "Headline",
            Font::Italic => "Italic",
            Font::Heavy => "Heavy",
            Font::Narrow => "Narrow",
        }
    }

    fn face(self) -> &'static Face {
        static FACES: OnceLock<[Face; 4]> = OnceLock::new();
        let load = |b: &'static [u8]| Face::new(b.to_vec(), 0).expect("a bundled font reads");
        &FACES.get_or_init(|| {
            [
                load(HEADLINE),
                load(include_bytes!(
                    "../../assets/fonts/FinlandicaHeadline-ExtraBoldItalic.ttf"
                )),
                load(include_bytes!(
                    "../../assets/fonts/FinlandicaHeadline-Black.ttf"
                )),
                load(include_bytes!(
                    "../../assets/fonts/SofiaSansCondensed-ExtraBold.ttf"
                )),
            ]
        })[self as usize]
    }
}

/// A font file, ready to shape and draw with.
pub struct Face {
    data: Arc<Vec<u8>>,
    index: u32,
    shaper: harfrust::Font,
}

impl Face {
    fn new(data: Vec<u8>, index: u32) -> Option<Face> {
        let data = Arc::new(data);
        ttf_parser::Face::parse(&data, index).ok()?;
        let shared: Arc<dyn AsRef<[u8]> + Send + Sync> = data.clone();
        let shaper = harfrust::Font::new(Blob::from(shared), index)?;
        Some(Face {
            data,
            index,
            shaper,
        })
    }

    pub fn load(path: &FilePath) -> Option<Face> {
        Face::new(std::fs::read(path).ok()?, 0)
    }

    fn parsed(&self) -> ttf_parser::Face<'_> {
        ttf_parser::Face::parse(&self.data, self.index).expect("checked in new")
    }
}

/// Fonts to look in, in this order, for letters the chosen one lacks: player
/// names come in every script.
const SYSTEM_FONTS: [&str; 14] = [
    r"C:\Windows\Fonts\segoeuib.ttf",
    r"C:\Windows\Fonts\arialbd.ttf",
    r"C:\Windows\Fonts\msyhbd.ttc",
    r"C:\Windows\Fonts\YuGothB.ttc",
    r"C:\Windows\Fonts\malgunbd.ttf",
    r"C:\Windows\Fonts\LeelaUIb.ttf",
    r"C:\Windows\Fonts\seguisym.ttf",
    r"C:\Windows\Fonts\seguiemj.ttf",
    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
    "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/freefont/FreeSansBold.ttf",
];

/// The first system font with this letter. Each file is read once, and only
/// when a letter needs it.
fn fallback(c: char) -> Option<&'static Face> {
    static LOADED: [OnceLock<Option<Face>>; SYSTEM_FONTS.len()] =
        [const { OnceLock::new() }; SYSTEM_FONTS.len()];
    SYSTEM_FONTS.iter().zip(&LOADED).find_map(|(path, slot)| {
        slot.get_or_init(|| Face::load(FilePath::new(path)))
            .as_ref()
            .filter(|f| f.parsed().glyph_index(c).is_some())
    })
}

/// One drawn letter of a [`Line`].
#[derive(Clone)]
pub struct Glyph {
    /// Where the pen stood, from the start of the line.
    pub x: f32,
    pub advance: f32,
    /// The outline, placed in the line with the baseline at y = 0. None for
    /// a space.
    pub path: Option<Path>,
}

/// A line of text as outlines. The baseline is at y = 0 and y grows down.
#[derive(Clone)]
pub struct Line {
    pub glyphs: Vec<Glyph>,
    pub width: f32,
    /// Height of the capitals.
    pub cap: f32,
    /// How far letters such as g reach under the baseline.
    pub descent: f32,
    /// How far the tallest letters, with their accents, reach over it.
    pub ascent: f32,
}

struct Outline {
    b: PathBuilder,
    k: f32,
    dx: f32,
    dy: f32,
}

impl Outline {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (self.dx + x * self.k, self.dy - y * self.k)
    }
}

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.b.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.b.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x1, y1) = self.at(x1, y1);
        let (x, y) = self.at(x, y);
        self.b.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (x1, y1) = self.at(x1, y1);
        let (x2, y2) = self.at(x2, y2);
        let (x, y) = self.at(x, y);
        self.b.cubic_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.b.close();
    }
}

/// What to write with: a bundled font, or the user's own file.
#[derive(Clone, Copy)]
pub enum Pen<'a> {
    Bundled(Font),
    Own(&'a Face),
}

impl<'a> Pen<'a> {
    fn face(self) -> &'a Face {
        match self {
            Pen::Bundled(f) => f.face(),
            Pen::Own(f) => f,
        }
    }
}

/// Lay `text` out on one line, `size` pixels to the em, with `tracking`
/// (a share of the em) added after each letter.
pub fn line(text: &str, pen: Pen, size: f32, tracking: f32) -> Line {
    let first = pen.face();
    let parsed = first.parsed();
    let em = parsed.units_per_em() as f32;
    let k = size / em;
    let cap = parsed.capital_height().filter(|&h| h > 0);
    let mut out = Line {
        glyphs: Vec::new(),
        width: 0.0,
        cap: cap.map_or(size * 0.7, |h| h as f32 * k),
        descent: -(parsed.descender() as f32) * k,
        ascent: parsed.ascender() as f32 * k,
    };

    // Runs of letters that come from the same font.
    let mut runs: Vec<(&Face, String)> = Vec::new();
    for c in text.chars().map(|c| if c.is_control() { ' ' } else { c }) {
        let current = runs.last().map(|r| r.0);
        let has = |f: &Face| f.parsed().glyph_index(c).is_some();
        let face = if parsed.glyph_index(c).is_some() {
            first
        } else {
            match current {
                Some(f) if has(f) => f,
                _ => match fallback(c) {
                    Some(f) => f,
                    // No font has it: leave it out rather than draw a box.
                    None => continue,
                },
            }
        };
        match runs.last_mut() {
            Some((f, s)) if std::ptr::eq(*f, face) => s.push(c),
            _ => runs.push((face, c.to_string())),
        }
    }

    let mut pen_x = 0.0;
    for (face, text) in runs {
        let parsed = face.parsed();
        let k = size / parsed.units_per_em() as f32;
        let mut buffer = Buffer::new();
        buffer.push_str(&text);
        buffer.guess_segment_properties();
        if harfrust::shape(
            &ShaperFont::new(&face.shaper),
            &mut buffer,
            ShapeOptions::new(),
        )
        .is_err()
        {
            continue;
        }
        for (info, pos) in buffer.glyph_infos().iter().zip(buffer.glyph_positions()) {
            let mut o = Outline {
                b: PathBuilder::new(),
                k,
                dx: pen_x + pos.x_offset as f32 * k,
                dy: -(pos.y_offset as f32) * k,
            };
            parsed.outline_glyph(ttf_parser::GlyphId(info.glyph_id as u16), &mut o);
            let step = pos.x_advance as f32 * k;
            let advance = if step > 0.0 {
                step + tracking * size
            } else {
                step
            };
            out.glyphs.push(Glyph {
                x: pen_x,
                advance,
                path: o.b.finish(),
            });
            pen_x += advance;
        }
    }
    out.width = (pen_x - tracking * size).max(0.0);
    out
}

/// Like [`line`], but made smaller (down to 60%) and then cut short with an
/// ellipsis so that it fits in `max` pixels.
pub fn fit(text: &str, pen: Pen, size: f32, tracking: f32, max: f32) -> Line {
    let l = line(text, pen, size, tracking);
    if l.width <= max {
        return l;
    }
    let size = size * (max / l.width).max(0.6);
    let l = line(text, pen, size, tracking);
    if l.width <= max + 0.5 {
        return l;
    }
    let mut chars: Vec<char> = text.chars().collect();
    while chars.pop().is_some() {
        let short: String = chars.iter().collect::<String>().trim_end().to_string() + "…";
        let l = line(&short, pen, size, tracking);
        if l.width <= max {
            return l;
        }
    }
    line("", pen, size, tracking)
}

impl Line {
    /// All letters as one shape, moved to `x`, `y` (the baseline).
    pub fn path(&self, x: f32, y: f32) -> Option<Path> {
        let mut b = PathBuilder::new();
        for p in self.glyphs.iter().filter_map(|g| g.path.as_ref()) {
            b.push_path(p);
        }
        b.finish()?.transform(Transform::from_translate(x, y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_font_writes_turkish_and_cyrillic() {
        for f in Font::ALL {
            for c in "ŞşĞğİıÇçÖöÜüЖжщЫёЇ·…'".chars() {
                assert!(f.face().parsed().glyph_index(c).is_some(), "{f:?} {c}");
            }
            let l = line("ŞĞİıçöü 86", Pen::Bundled(f), 100.0, 0.0);
            assert_eq!(l.glyphs.len(), 10, "{f:?}");
            assert!(
                l.glyphs.iter().filter(|g| g.path.is_some()).count() == 9,
                "{f:?}"
            );
            assert!(l.width > 100.0 && l.cap > 50.0, "{f:?}");
        }
    }

    #[test]
    fn long_names_fit() {
        let pen = Pen::Bundled(Font::Headline);
        let l = fit("a very very long player name indeed", pen, 60.0, 0.0, 300.0);
        assert!(l.width <= 300.5 && l.width > 200.0, "{}", l.width);
        let l = fit("bob", pen, 60.0, 0.0, 300.0);
        assert!(l.width < 200.0);
    }

    #[test]
    fn letters_no_font_has_are_left_out() {
        let l = line("a\u{F8FF}b\n", Pen::Bundled(Font::Narrow), 40.0, 0.0);
        assert!(l.glyphs.len() >= 3);
    }
}
