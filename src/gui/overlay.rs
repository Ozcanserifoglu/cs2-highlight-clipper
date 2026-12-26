//! The Overlay page: how the caption looks and moves, and the watermark, with
//! a preview drawn by the same code that makes the videos. The preview stands
//! on a frame from the newest clip when there is one.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Layout, RichText, ScrollArea};
use egui_phosphor::regular as icon;

use cs2_clipper::clips;
use cs2_clipper::config::Settings;
use cs2_clipper::finish::{self, Format, Recorded};
use cs2_clipper::overlay::looks::{self, Stage, Words};
use cs2_clipper::overlay::outro::{self, Drawing};
use cs2_clipper::overlay::scene::{Canvas, Scene};
use cs2_clipper::overlay::{
    self, Assets, COLORS, CaptionLook, Font, Idle, Mark, Motion, Overlay, Picture, Place, Rgb,
    Speed, Stay,
};
use cs2_clipper::tools::{self, Tools};

use super::theme::{self, ACCENT, LINE, MUTED, RED};

/// Longest a view plays in the preview.
const VIEW_SECS: f32 = 5.5;
/// How long the last frame stands before the preview starts over.
const REST_SECS: f32 = 0.8;

const FORMATS: [(Format, &str); 3] = [
    (Format::Sequence, "Full"),
    (Format::SideBySide, "Side by side"),
    (Format::Vertical, "Vertical"),
];

fn preview_px(f: Format) -> (u32, u32) {
    match f {
        Format::Vertical => (540, 960),
        _ => (1280, 720),
    }
}

/// What the preview stands on, one per format.
struct Backdrop {
    /// A frame for each view that has the whole picture to itself.
    frames: Vec<Vec<u8>>,
    stage: Stage,
    words: Words,
}

type Made = (Format, Option<Backdrop>);

#[derive(Default)]
struct Ground {
    asked: bool,
    textures: Vec<egui::TextureHandle>,
    stage: Option<Stage>,
    words: Option<Words>,
}

pub struct OverlayView {
    /// What the page shows. Saved a moment after each change.
    pub overlay: Overlay,
    loaded: bool,
    dirty: bool,
    format: Format,
    grounds: [Ground; 3],
    coming: Vec<Receiver<Made>>,
    assets: Assets,
    /// The picture file `assets` was read from.
    assets_for: Option<String>,
    problem: Option<String>,
    scene: Option<Scene>,
    /// The outro at the size of the preview it was drawn for.
    outro: Option<((u32, u32), Drawing)>,
    /// Seconds the preview's views take, without the outro.
    length: f32,
    drawn: Option<egui::TextureHandle>,
    drawn_at: Option<f32>,
    started: Instant,
    tools: Option<Tools>,
}

impl Default for OverlayView {
    fn default() -> OverlayView {
        OverlayView {
            overlay: Overlay::default(),
            loaded: false,
            dirty: false,
            format: Format::Sequence,
            grounds: Default::default(),
            coming: Vec::new(),
            assets: Assets::default(),
            assets_for: None,
            problem: None,
            scene: None,
            outro: None,
            length: 0.0,
            drawn: None,
            drawn_at: None,
            started: Instant::now(),
            tools: None,
        }
    }
}

/// The newest clip whose raw views are still there, with a frame of it in
/// `fmt`.
fn backdrop(root: &Path, fmt: Format, s: &Settings, tools: &Tools) -> Option<Backdrop> {
    let mut fin = s.finish.clone();
    fin.ffmpeg = tools.ffmpeg.to_string_lossy().into_owned();
    fin.ffprobe = tools.ffprobe.to_string_lossy().into_owned();
    let (dir, clip) = clips::scan(root).into_iter().find_map(|f| {
        let rec = Recorded::load(&f.dir).ok()?;
        let clip = rec.clips.into_iter().find(|c| {
            c.povs.len() > usize::from(fmt == Format::SideBySide)
                && c.povs.iter().all(|p| f.dir.join(&p.file).is_file())
        })?;
        Some((f.dir, clip))
    })?;
    let size = preview_px(fmt);
    let (first, stage) = finish::still(&clip, &dir, fmt, &fin, 1.5, size).ok()?;
    let mut frames = vec![first];
    if fmt == Format::Sequence
        && let Some(v) = stage.views.get(1)
        && let Ok((px, _)) = finish::still(&clip, &dir, fmt, &fin, v.from + 1.5, size)
    {
        frames.push(px);
    }
    Some(Backdrop {
        frames,
        stage,
        words: Words {
            player: clip.attacker.clone(),
            title: clip.title.clone(),
            score: clip.score,
        },
    })
}

impl OverlayView {
    /// Look for the newest clip again the next time the page shows.
    pub fn reload(&mut self) {
        self.loaded = false;
    }

    pub fn refresh(&mut self) {
        self.grounds = Default::default();
        self.scene = None;
        self.started = Instant::now();
    }

    /// Draw the page. Returns true when `self.overlay` should be saved.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        settings: &Settings,
        root: &Path,
        app_dir: &Path,
    ) -> bool {
        let ctx = ui.ctx().clone();
        if !self.loaded {
            self.overlay = settings.finish.overlay.clone();
            if !settings.finish.caption {
                self.overlay.look = CaptionLook::Off;
            }
            self.loaded = true;
        }
        if self.tools.is_none() {
            self.tools = tools::find(app_dir, &settings.finish.ffmpeg, None);
        }
        self.gather(&ctx, settings, root);
        self.read_assets(&settings.finish.font);

        let before = self.overlay.clone();
        egui::Panel::right("overlay_settings")
            .resizable(false)
            .exact_size(372.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("overlay_settings")
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.controls(ui));
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ui, |ui| self.preview(ui));

        if self.overlay != before {
            self.dirty = true;
            self.scene = None;
            // Show a new look or motion from its start.
            let moves = |o: &Overlay| {
                (
                    o.look,
                    o.motion,
                    o.speed,
                    o.stay,
                    o.watermark.picture,
                    o.watermark.motion,
                )
            };
            if moves(&self.overlay) != moves(&before) {
                self.started = Instant::now();
            }
            // A light band or a move to the next corner comes later: start
            // just before it.
            if self.overlay.watermark.idle != before.watermark.idle {
                let skip = match self.overlay.watermark.idle {
                    Idle::Corners => 7.0,
                    _ => 0.5,
                };
                self.started = Instant::now()
                    .checked_sub(Duration::from_secs_f32(skip))
                    .unwrap_or_else(Instant::now);
            }
        }
        // The outro is at the end.
        if self.overlay.outro && !before.outro {
            self.started = Instant::now()
                .checked_sub(Duration::from_secs_f32((self.length - 1.0).max(0.0)))
                .unwrap_or_else(Instant::now);
        }
        // Once per change, not on every pixel a slider moves.
        if self.dirty && !ctx.input(|i| i.pointer.any_down()) {
            self.dirty = false;
            return true;
        }
        false
    }

    fn gather(&mut self, ctx: &egui::Context, settings: &Settings, root: &Path) {
        let slot = FORMATS.iter().position(|f| f.0 == self.format).unwrap_or(0);
        if let Some(t) = &self.tools
            && !self.grounds[slot].asked
        {
            self.grounds[slot].asked = true;
            let (tx, rx) = channel();
            let (fmt, root, s, t) = (self.format, root.to_path_buf(), settings.clone(), t.clone());
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send((fmt, backdrop(&root, fmt, &s, &t)));
                ctx.request_repaint();
            });
            self.coming.push(rx);
        }
        let mut made = Vec::new();
        self.coming.retain(|rx| match rx.try_recv() {
            Ok(m) => {
                made.push(m);
                false
            }
            Err(e) => e == std::sync::mpsc::TryRecvError::Empty,
        });
        for (fmt, b) in made {
            let Some(b) = b else { continue };
            let slot = FORMATS.iter().position(|f| f.0 == fmt).unwrap_or(0);
            let (w, h) = preview_px(fmt);
            self.grounds[slot] = Ground {
                asked: true,
                textures: b
                    .frames
                    .iter()
                    .enumerate()
                    .map(|(i, px)| {
                        ctx.load_texture(
                            format!("overlay-ground-{slot}-{i}"),
                            egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], px),
                            egui::TextureOptions::LINEAR,
                        )
                    })
                    .collect(),
                stage: Some(b.stage),
                words: Some(b.words),
            };
            self.scene = None;
        }
    }

    fn read_assets(&mut self, font: &str) {
        let m = &self.overlay.watermark;
        let want = if m.picture == Picture::Image {
            m.image.trim().to_string()
        } else {
            String::new()
        };
        if self.assets_for.as_ref() == Some(&want) {
            return;
        }
        self.problem = None;
        let Some(t) = &self.tools else {
            if !want.is_empty() {
                self.problem = Some(NEEDS_FFMPEG.into());
            }
            self.assets_for = Some(want);
            return;
        };
        let mut problem = None;
        self.assets = Assets::load(&t.ffmpeg, font, &self.overlay, &mut |l| {
            problem = Some(l.to_string())
        });
        self.problem = problem;
        self.assets_for = Some(want);
        self.scene = None;
    }

    fn preview(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (f, name) in FORMATS {
                if ui
                    .add(egui::Button::selectable(self.format == f, name))
                    .clicked()
                    && self.format != f
                {
                    self.format = f;
                    self.scene = None;
                    self.started = Instant::now();
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .button(format!("{}  Play again", icon::ARROW_COUNTER_CLOCKWISE))
                    .clicked()
                {
                    self.started = Instant::now();
                }
            });
        });
        ui.add_space(8.0);

        let slot = FORMATS.iter().position(|f| f.0 == self.format).unwrap_or(0);
        let (w, h) = preview_px(self.format);
        let stage = self.grounds[slot]
            .stage
            .clone()
            .unwrap_or_else(|| Stage::empty(self.format))
            .shortened(if self.overlay.watermark.idle == Idle::Corners {
                VIEW_SECS * 2.0
            } else {
                VIEW_SECS
            })
            .scaled(w as f32, h as f32);
        if self.scene.is_none() {
            let words = self.grounds[slot].words.clone().unwrap_or(Words {
                player: "you".into(),
                title: "1v3 clutch · 3K".into(),
                score: 92.0,
            });
            self.scene = Some(looks::build(&stage, &words, &self.overlay, &self.assets));
            self.drawn_at = None;
        }
        self.length = stage.seconds;
        let shuts = stage.seconds - outro::COVER_S;
        let total = if self.overlay.outro {
            shuts + outro::SECONDS
        } else {
            stage.seconds
        };
        let mut t = self.started.elapsed().as_secs_f32();
        if t > total + REST_SECS {
            self.started = Instant::now();
            t = 0.0;
        }
        let t = t.min(total - 0.02);
        let closing = self.overlay.outro && t >= shuts;
        if closing && self.outro.as_ref().is_none_or(|o| o.0 != (w, h)) {
            self.outro = Drawing::new(w as f32, h as f32).map(|d| ((w, h), d));
        }
        if let Some(s) = &self.scene
            && (closing || !self.drawn_at.is_some_and(|b| s.same(b, t)))
        {
            let end = self.outro.as_ref().filter(|_| closing);
            paint_with(ui.ctx(), (w, h), &mut self.drawn, |c| {
                s.draw(t.min(stage.seconds - 0.02), c);
                if let Some((_, d)) = end {
                    d.draw(t - shuts, c);
                }
            });
        }
        self.drawn_at = Some(t);

        let room = ui.available_size() - egui::vec2(0.0, 34.0);
        let k = (room.x / w as f32).min(room.y / h as f32).max(0.05);
        let size = egui::vec2(w as f32 * k, h as f32 * k);
        ui.vertical_centered(|ui| {
            let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Image, true, "Overlay preview")
            });
            let ground = &self.grounds[slot];
            let view = stage
                .views
                .iter()
                .rposition(|v| stage.format == Format::Sequence && t >= v.from)
                .unwrap_or(0);
            match ground.textures.get(view).or(ground.textures.first()) {
                Some(tex) => {
                    egui::Image::new((tex.id(), size)).paint_at(ui, rect);
                }
                None => {
                    let p = ui.painter();
                    p.rect_filled(rect, 0, egui::Color32::BLACK);
                    for v in &stage.views {
                        let a = v.picture;
                        let r = egui::Rect::from_min_max(
                            rect.min + egui::vec2(a.l, a.t) * k,
                            rect.min + egui::vec2(a.r, a.b) * k,
                        );
                        p.rect_filled(r.shrink(1.0), 0, egui::Color32::from_rgb(0x4d, 0x4a, 0x46));
                    }
                }
            }
            if let Some(tex) = &self.drawn {
                egui::Image::new((tex.id(), size)).paint_at(ui, rect);
            }
            ui.add_space(6.0);
            let line = if ground.textures.is_empty() {
                "Record a clip and the preview shows your own game here."
            } else {
                "A frame from your newest clip. The finished video gets exactly this overlay."
            };
            ui.label(RichText::new(line).small().color(MUTED));
        });
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        let o = &mut self.overlay;
        ui.label(theme::head("Caption", 22.0));
        ui.horizontal_wrapped(|ui| {
            for l in CaptionLook::ALL {
                pick(ui, &mut o.look, l, l.label());
            }
        });
        if o.look != CaptionLook::Off {
            ui.add_space(4.0);
            colors(ui, "Colour", &mut o.accent);
            percent(ui, "Size", &mut o.size, 60..=160);
            ui.horizontal(|ui| {
                name(ui, "Position");
                egui::ComboBox::from_id_salt("caption_place")
                    .selected_text(o.place.map_or("Automatic", Place::label))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut o.place, None, "Automatic");
                        for p in Place::ALL {
                            ui.selectable_value(&mut o.place, Some(p), p.label());
                        }
                    })
                    .response
                    .on_hover_text(
                        "Automatic picks the free corner in each video: next to the views \
                         side by side, between them in the vertical cut",
                    );
            });
            ui.horizontal(|ui| {
                name(ui, "Stays");
                if o.look == CaptionLook::Bar {
                    ui.label(RichText::new("The whole clip").color(MUTED));
                } else {
                    let first = format!("First {:.0} seconds", looks::INTRO_SECS);
                    pick(ui, &mut o.stay, Stay::Intro, &first)
                        .on_hover_text("Side by side it always stays: it covers nothing there");
                    pick(ui, &mut o.stay, Stay::Whole, "Whole clip");
                }
            });
            ui.horizontal(|ui| {
                name(ui, "Shows");
                ui.checkbox(&mut o.score, "Score");
                ui.checkbox(&mut o.views, "Victim's view label");
            });
            ui.add_space(4.0);
            motions(ui, "Animation", &mut o.motion);
            speeds(ui, &mut o.speed);
        }
        ui.add_space(14.0);
        mark_controls(ui, &mut o.watermark, self.problem.as_deref());
        ui.add_space(14.0);
        ui.label(theme::head("Outro", 22.0));
        ui.checkbox(&mut o.outro, "End with the CS Clipper logo")
            .on_hover_text(
                "Two panels close over the last moment, the sound fades out and the logo \
                 comes in. Adds under two seconds to each video, once to a montage",
            );
        ui.add_space(14.0);
        if ui
            .add_enabled(
                *o != Overlay::default(),
                egui::Button::new("Back to the first settings"),
            )
            .clicked()
        {
            *o = Overlay::default();
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "New clips use this. For clips you already have, press Redo the videos on \
                 My clips.",
            )
            .small()
            .color(MUTED),
        );
    }
}

pub const NEEDS_FFMPEG: &str =
    "Your image shows once ffmpeg is here: press Check recording setup on My matches";

/// Draw a scene into a texture of `size` pixels.
pub fn paint(
    ctx: &egui::Context,
    s: &Scene,
    t: f32,
    (w, h): (u32, u32),
    into: &mut Option<egui::TextureHandle>,
) {
    paint_with(ctx, (w, h), into, |c| s.draw(t, c));
}

fn paint_with(
    ctx: &egui::Context,
    (w, h): (u32, u32),
    into: &mut Option<egui::TextureHandle>,
    draw: impl FnOnce(&mut Canvas),
) {
    let Some(mut c) = Canvas::new(0.0, 0.0, w, h) else {
        return;
    };
    draw(&mut c);
    let img = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], c.pix.data());
    match into {
        Some(tex) => tex.set(img, egui::TextureOptions::LINEAR),
        None => *into = Some(ctx.load_texture("overlay", img, egui::TextureOptions::LINEAR)),
    }
}

/// The name in front of a row of controls.
fn name(ui: &mut egui::Ui, text: &str) {
    ui.allocate_ui_with_layout(
        egui::vec2(60.0, ui.spacing().interact_size.y),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_width(60.0);
            ui.label(RichText::new(text).color(MUTED));
        },
    );
}

fn pick<T: PartialEq>(ui: &mut egui::Ui, now: &mut T, value: T, label: &str) -> egui::Response {
    let r = ui.add(egui::Button::selectable(*now == value, label));
    if r.clicked() {
        *now = value;
    }
    r
}

fn percent(ui: &mut egui::Ui, label: &str, v: &mut u16, range: std::ops::RangeInclusive<u16>) {
    ui.horizontal(|ui| {
        name(ui, label);
        // Beside a clip the page is as dark as the usual rail.
        ui.visuals_mut().widgets.inactive.bg_fill = LINE;
        ui.add(egui::Slider::new(v, range).suffix("%"));
    });
}

/// A round colour button, ringed when it is the current colour.
pub fn swatch(ui: &mut egui::Ui, name: &str, c: Rgb, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    let [r, g, b] = c;
    let p = ui.painter();
    p.circle_filled(rect.center(), 8.0, egui::Color32::from_rgb(r, g, b));
    p.circle_stroke(rect.center(), 8.0, egui::Stroke::new(1.0, LINE));
    if on {
        p.circle_stroke(rect.center(), 10.5, egui::Stroke::new(2.0, ACCENT));
    }
    resp.on_hover_text(name)
}

/// The offered colours and one of the user's own, on one row.
pub fn swatches(ui: &mut egui::Ui, now: &mut Rgb) -> bool {
    let before = *now;
    let own = 30.0;
    // Closer together where there is less room: beside a clip.
    let n = COLORS.len() as f32;
    let gap = (ui.available_width() - own - n * 22.0) / n;
    ui.spacing_mut().item_spacing.x = gap.clamp(1.0, 5.0);
    for (name, c) in COLORS {
        if swatch(ui, name, c, *now == c).clicked() {
            *now = c;
        }
    }
    ui.spacing_mut().interact_size.x = own;
    ui.color_edit_button_srgb(now)
        .on_hover_text("Any other colour");
    *now != before
}

/// A named row whose controls go on below each other when they do not fit.
/// A row that is too wide pushes everything beside it out of view.
fn row<R>(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.horizontal_top(|ui| {
        name(ui, label);
        ui.horizontal_wrapped(add).inner
    })
    .inner
}

fn colors(ui: &mut egui::Ui, label: &str, now: &mut Rgb) {
    row(ui, label, |ui| swatches(ui, now));
}

/// Every motion as a button. True when another one was picked.
pub fn motions(ui: &mut egui::Ui, label: &str, now: &mut Motion) -> bool {
    let before = *now;
    ui.label(RichText::new(label).color(MUTED));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(5.0, 5.0);
        for m in Motion::ALL {
            pick(ui, now, m, m.label());
        }
    });
    *now != before
}

pub fn speeds(ui: &mut egui::Ui, now: &mut Speed) -> bool {
    let before = *now;
    row(ui, "Speed", |ui| {
        for s in Speed::ALL {
            pick(ui, now, s, s.label());
        }
    });
    *now != before
}

/// The Watermark section, shared with the editor.
pub fn mark_controls(ui: &mut egui::Ui, m: &mut Mark, problem: Option<&str>) {
    ui.label(theme::head("Watermark", 22.0));
    ui.horizontal_wrapped(|ui| {
        for p in Picture::ALL {
            pick(ui, &mut m.picture, p, p.label());
        }
    });
    match m.picture {
        Picture::Off => {
            ui.label(
                RichText::new("Put your name, your logo or the CS Clipper mark on the video.")
                    .color(MUTED),
            );
            return;
        }
        Picture::Text => {
            ui.horizontal(|ui| {
                name(ui, "Text");
                ui.add(
                    egui::TextEdit::singleline(&mut m.text)
                        .hint_text("@yourname")
                        .desired_width(f32::INFINITY),
                );
            });
            row(ui, "Font", |ui| fonts(ui, &mut m.font));
            colors(ui, "Colour", &mut m.color);
        }
        Picture::Image => {
            ui.horizontal(|ui| {
                if ui
                    .button(format!("{}  Choose an image…", icon::IMAGE))
                    .on_hover_text("A PNG with a clear background looks best")
                    .clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .add_filter("Images", &["png", "webp", "jpg", "jpeg", "gif", "bmp"])
                        .pick_file()
                {
                    m.image = p.to_string_lossy().into_owned();
                }
                if !m.image.is_empty() {
                    let file = PathBuf::from(&m.image);
                    ui.add(
                        egui::Label::new(
                            RichText::new(file.file_name().unwrap_or_default().to_string_lossy())
                                .color(MUTED),
                        )
                        .truncate(),
                    )
                    .on_hover_text(&m.image);
                }
            });
            if let Some(p) = problem {
                ui.label(RichText::new(p).color(RED));
            }
        }
        Picture::Logo => colors(ui, "Colour", &mut m.color),
    }
    ui.horizontal(|ui| {
        name(ui, "Position");
        egui::ComboBox::from_id_salt("mark_place")
            .selected_text(m.place.label())
            .show_ui(ui, |ui| {
                for p in Place::ALL {
                    ui.selectable_value(&mut m.place, p, p.label());
                }
            })
            .response
            .on_hover_text("If the caption is there, the watermark moves to the other end");
    });
    percent(ui, "Size", &mut m.size, 40..=250);
    percent(ui, "Opacity", &mut m.opacity, 10..=100);
    ui.add_space(4.0);
    motions(ui, "Comes in with", &mut m.motion);
    ui.label(RichText::new("Then").color(MUTED));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(5.0, 5.0);
        for i in Idle::ALL {
            pick(ui, &mut m.idle, i, i.label());
        }
    });
}

pub fn fonts(ui: &mut egui::Ui, now: &mut Font) -> bool {
    let before = *now;
    ui.spacing_mut().item_spacing.x = 3.0;
    for f in Font::ALL {
        pick(ui, now, f, f.label());
    }
    *now != before
}

/// Read what `mark` needs, for the editor.
pub fn mark_assets(ffmpeg: &Path, mark: &Mark) -> (Assets, Option<String>) {
    let mut problem = None;
    let o = Overlay {
        look: CaptionLook::Off,
        watermark: mark.clone(),
        ..Default::default()
    };
    let a = overlay::Assets::load(ffmpeg, "", &o, &mut |l| problem = Some(l.to_string()));
    (a, problem)
}
