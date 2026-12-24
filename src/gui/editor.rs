//! Watching a clip inside the app, cutting its start and end, and putting
//! text and a watermark on it. Frames come from [`cs2_clipper::player::Decoder`]; the edit is
//! saved by [`cs2_clipper::overlay::export`] as a new file next to the clip,
//! so the original stays as it was.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use eframe::egui::{self, Align, Layout, RichText};
use egui_phosphor::regular as icon;

use cs2_clipper::overlay::scene::{Area, Scene};
use cs2_clipper::overlay::{self, Assets, Backing, Mark, Motion, Picture, TextLayer};
use cs2_clipper::player::{self, Decoder, Event, Frame, Info, clock};

use super::overlay::{fonts, mark_assets, mark_controls, motions, paint, speeds, swatches};
use super::theme::{self, ACCENT, LINE, MUTED, RED};

/// Largest preview the editor decodes.
const MAX_W: u32 = 960;
const MAX_H: u32 = 540;
/// Frames decoded ahead while playing.
const AHEAD: usize = 8;

/// What the editor asks of the page that holds it.
pub enum Action {
    None,
    Close,
    /// A trimmed copy was saved.
    Saved,
}

struct Playing {
    started: Instant,
    from: f32,
    ended: bool,
}

pub struct Editor {
    pub video: PathBuf,
    pub info: Info,
    ffmpeg: PathBuf,
    decoder: Decoder,
    texture: Option<egui::TextureHandle>,
    /// Seconds from the start of the video.
    pub pos: f32,
    playing: Option<Playing>,
    buffer: VecDeque<Frame>,
    /// The part to keep, in seconds.
    pub cut_from: f32,
    pub cut_to: f32,
    saving: Option<Receiver<Result<PathBuf, String>>>,
    message: Option<(String, bool)>,
    /// Text on the video, drawn in order.
    pub layers: Vec<TextLayer>,
    pub selected: Option<usize>,
    /// The layer being dragged on the picture.
    dragging: Option<usize>,
    /// Shows the selected text coming in, or leaving, while paused.
    trying: Option<Trying>,
    /// The watermark. Off to begin with: the app's own videos may carry it
    /// already.
    pub mark: Mark,
    assets: Assets,
    assets_for: String,
    problem: Option<String>,
    drawn: Drawn,
    /// Of what is under the picture, as last drawn.
    controls_height: f32,
}

struct Trying {
    started: Instant,
    /// Seconds on the video where it begins and ends.
    from: f32,
    to: f32,
}

/// The overlay as last drawn over the picture, and what it was drawn from.
#[derive(Default)]
struct Drawn {
    scene: Scene,
    /// Each text's box on the preview, for the mouse.
    boxes: Vec<Option<Area>>,
    layers: Vec<TextLayer>,
    mark: Option<Mark>,
    cut: (f32, f32),
    still: Option<usize>,
    at: Option<f32>,
    texture: Option<egui::TextureHandle>,
}

impl Editor {
    pub fn open(
        ffmpeg: &Path,
        ffprobe: &Path,
        video: &Path,
        mark: &Mark,
        ctx: &egui::Context,
    ) -> anyhow::Result<Editor> {
        let info = player::probe(ffprobe, video)?;
        let wake = ctx.clone();
        let mut decoder = Decoder::new(
            ffmpeg.to_path_buf(),
            video.to_path_buf(),
            info,
            MAX_W,
            MAX_H,
            move || wake.request_repaint(),
        );
        decoder.still(0.0);
        Ok(Editor {
            video: video.to_path_buf(),
            info,
            ffmpeg: ffmpeg.to_path_buf(),
            decoder,
            texture: None,
            pos: 0.0,
            playing: None,
            buffer: VecDeque::new(),
            cut_from: 0.0,
            cut_to: info.seconds,
            saving: None,
            message: None,
            layers: Vec::new(),
            selected: None,
            dragging: None,
            trying: None,
            mark: Mark {
                picture: Picture::Off,
                ..mark.clone()
            },
            assets: Assets::default(),
            assets_for: String::new(),
            problem: None,
            drawn: Drawn::default(),
            controls_height: 0.0,
        })
    }

    pub fn is_playing(&self) -> bool {
        self.playing.is_some()
    }

    /// Play the kept part from the playhead (or from its start when the
    /// playhead is outside it).
    pub fn play(&mut self) {
        let from = if self.pos >= self.cut_from && self.pos < self.cut_to - 0.05 {
            self.pos
        } else {
            self.cut_from
        };
        self.pos = from;
        self.trying = None;
        self.buffer.clear();
        self.decoder.play(from);
        self.playing = Some(Playing {
            started: Instant::now(),
            from,
            ended: false,
        });
    }

    pub fn pause(&mut self) {
        self.playing = None;
        self.buffer.clear();
        self.decoder.still(self.pos);
    }

    pub fn seek(&mut self, to: f32) {
        self.pos = to.clamp(0.0, self.info.seconds);
        if self.playing.is_some() {
            self.play();
        } else {
            self.buffer.clear();
            self.decoder.still(self.pos);
        }
    }

    fn show_frame(&mut self, ctx: &egui::Context, f: &Frame) {
        let img = egui::ColorImage::from_rgba_unmultiplied(
            [self.decoder.width as usize, self.decoder.height as usize],
            &f.rgba,
        );
        match &mut self.texture {
            Some(t) => t.set(img, egui::TextureOptions::LINEAR),
            None => {
                self.texture = Some(ctx.load_texture("editor", img, egui::TextureOptions::LINEAR))
            }
        }
    }

    /// Take decoded frames and move the playhead.
    fn pump(&mut self, ctx: &egui::Context) {
        let current = self.decoder.generation();
        loop {
            if self.playing.is_some() && self.buffer.len() >= AHEAD {
                break;
            }
            let Ok(ev) = self.decoder.events.try_recv() else {
                break;
            };
            match ev {
                Event::Frame(f) if f.generation == current => {
                    if self.playing.is_some() {
                        self.buffer.push_back(f);
                    } else {
                        self.show_frame(ctx, &f);
                    }
                }
                Event::End(g) if g == current => {
                    if let Some(p) = &mut self.playing {
                        p.ended = true;
                    }
                }
                Event::Failed(g, e) if g == current => {
                    self.message = Some((format!("Could not show the video: {e}"), true));
                    self.playing = None;
                }
                _ => {}
            }
        }
        let Some((from, started, p_ended)) =
            self.playing.as_ref().map(|p| (p.from, p.started, p.ended))
        else {
            return;
        };
        let now = from + started.elapsed().as_secs_f32();
        let mut shown = None;
        while self.buffer.front().is_some_and(|f| f.at <= now) {
            shown = self.buffer.pop_front();
        }
        if let Some(f) = shown {
            self.show_frame(ctx, &f);
        }
        let ended = p_ended && self.buffer.is_empty();
        self.pos = now.min(self.info.seconds);
        if now >= self.cut_to || ended {
            self.pos = self.pos.min(self.cut_to);
            self.playing = None;
            self.buffer.clear();
            self.decoder.still(self.pos);
        } else {
            ctx.request_repaint();
        }
    }

    fn save(&mut self, ctx: &egui::Context) {
        let (tx, rx) = channel();
        let (ffmpeg, video) = (self.ffmpeg.clone(), self.video.clone());
        let (from, to) = (self.cut_from, self.cut_to);
        let layers = self.layers.clone();
        let info = self.info;
        let mark = self.mark.is_on().then(|| self.mark.clone());
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let assets = mark
                .as_ref()
                .map(|m| mark_assets(&ffmpeg, m).0)
                .unwrap_or_default();
            let edit = overlay::Edit {
                input: &video,
                info,
                from,
                to,
                layers: &layers,
                mark: mark.as_ref(),
                assets: &assets,
            };
            let r = overlay::export(&ffmpeg, &edit).map_err(|e| format!("{e:#}"));
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        self.saving = Some(rx);
        self.message = None;
    }

    pub fn show(&mut self, ui: &mut egui::Ui) -> Action {
        let ctx = ui.ctx().clone();
        self.pump(&ctx);
        let mut action = Action::None;
        if let Some(rx) = &self.saving
            && let Ok(r) = rx.try_recv()
        {
            self.saving = None;
            match r {
                Ok(p) => {
                    self.message = Some((
                        format!(
                            "Saved {}. It is on My clips.",
                            p.file_name().unwrap_or_default().to_string_lossy()
                        ),
                        false,
                    ));
                    action = Action::Saved;
                }
                Err(e) => self.message = Some((e, true)),
            }
        }

        ui.horizontal(|ui| {
            if ui
                .button(format!("{}  Back to my clips", icon::ARROW_LEFT))
                .clicked()
            {
                action = Action::Close;
            }
            let file = self.video.file_name().unwrap_or_default();
            ui.add(egui::Label::new(theme::head(file.to_string_lossy(), 22.0)).truncate());
        });
        ui.add_space(8.0);

        egui::Panel::right("editor_text")
            .resizable(false)
            .exact_size(320.0)
            .frame(egui::Frame::new().inner_margin(egui::Margin {
                left: 14,
                ..Default::default()
            }))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("editor_text")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.text_panel(ui);
                        ui.add_space(16.0);
                        mark_controls(ui, &mut self.mark, self.problem.as_deref());
                    });
            });
        // The controls take the height they need, more when their rows wrap,
        // and the picture what is left.
        let beside_text = egui::Frame::new().inner_margin(egui::Margin {
            right: 14,
            ..Default::default()
        });
        let controls = egui::Panel::bottom("editor_controls")
            .resizable(false)
            .show_separator_line(false)
            .frame(beside_text)
            .show(ui, |ui| self.playback(ui, &ctx));
        // A panel gets the height of its last frame. Draw again before anyone
        // sees the controls, or clicks them, in the wrong place.
        let height = controls.response.rect.height();
        if (height - self.controls_height).abs() > 0.5 {
            self.controls_height = height;
            ctx.request_discard("the editor's controls changed height");
        }
        egui::CentralPanel::default()
            .frame(beside_text)
            .show(ui, |ui| {
                // As large as fits, with the text on it.
                let aspect = self.decoder.width as f32 / self.decoder.height.max(1) as f32;
                let room = ui.available_size();
                let h = room.y.min(room.x / aspect).max(1.0);
                let size = egui::vec2(h * aspect, h);
                ui.vertical_centered(|ui| self.picture(ui, size));
            });
        action
    }

    /// Everything under the picture: play, the timeline, the cut and saving.
    fn playback(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.add_space(8.0);
        // Playhead.
        let seconds = self.info.seconds.max(0.01);
        ui.horizontal(|ui| {
            let label = if self.is_playing() {
                format!("{}  Pause", icon::PAUSE)
            } else {
                format!("{}  Play", icon::PLAY)
            };
            if ui.add(theme::primary(label)).clicked() {
                if self.is_playing() {
                    self.pause();
                } else {
                    self.play();
                }
            }
            ui.label(
                RichText::new(format!("{} / {}", clock(self.pos), clock(seconds)))
                    .monospace()
                    .color(MUTED),
            );
        });
        ui.add_space(6.0);
        if let Some((t, dragging)) = self.cut_bar(ui, seconds) {
            // Dragging while playing would start ffmpeg on every frame.
            if dragging && self.is_playing() {
                self.playing = None;
                self.buffer.clear();
            }
            self.seek(t);
        }
        // Space plays and pauses, unless a field or button has the keyboard.
        if ctx.input(|i| i.key_pressed(egui::Key::Space)) && ctx.memory(|m| m.focused().is_none()) {
            if self.is_playing() {
                self.pause();
            } else {
                self.play();
            }
        }
        ui.add_space(6.0);

        // The cut.
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::head("Keep", 20.0));
            ui.label("from");
            let mut from = self.cut_from;
            if ui
                .add(
                    egui::DragValue::new(&mut from)
                        .range(0.0..=self.cut_to - 0.1)
                        .speed(0.05)
                        .custom_formatter(|v, _| clock(v as f32)),
                )
                .on_hover_text("Start of the part to keep")
                .changed()
            {
                self.cut_from = from;
            }
            ui.label("to");
            let mut to = self.cut_to;
            if ui
                .add(
                    egui::DragValue::new(&mut to)
                        .range(self.cut_from + 0.1..=seconds)
                        .speed(0.05)
                        .custom_formatter(|v, _| clock(v as f32)),
                )
                .on_hover_text("End of the part to keep")
                .changed()
            {
                self.cut_to = to;
            }
            ui.label(RichText::new(format!("({:.1} s)", self.cut_to - self.cut_from)).color(MUTED));
            ui.separator();
            if ui
                .button(format!("{}  Start here", icon::BRACKETS_SQUARE))
                .on_hover_text("Keep from the playhead")
                .clicked()
            {
                self.cut_from = self.pos.min(self.cut_to - 0.1).max(0.0);
            }
            if ui
                .button(format!("{}  End here", icon::BRACKETS_SQUARE))
                .on_hover_text("Keep up to the playhead")
                .clicked()
            {
                self.cut_to = self.pos.max(self.cut_from + 0.1).min(seconds);
            }
            if ui.button("Reset").clicked() {
                self.cut_from = 0.0;
                self.cut_to = seconds;
            }
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let whole = self.cut_from <= 0.01 && self.cut_to >= seconds - 0.01;
            let busy = self.saving.is_some();
            let text = self.layers.iter().any(|l| !l.text.trim().is_empty());
            let mark = self.mark.is_on();
            let label = if text {
                format!("{}  Save with text", icon::TEXT_T)
            } else if mark {
                format!("{}  Save with watermark", icon::STAMP)
            } else {
                format!("{}  Save the cut", icon::SCISSORS)
            };
            if ui
                .add_enabled((!whole || text || mark) && !busy, theme::primary(label))
                .on_hover_text(
                    "Saves the kept part, with its text and watermark, as a new video next to \
                     this one",
                )
                .on_disabled_hover_text(
                    "Move the start or the end, or add text or a watermark, first",
                )
                .clicked()
            {
                self.save(ctx);
            }
            if busy {
                ui.spinner();
                ui.label(RichText::new("Saving…").color(MUTED));
            }
            ui.label(
                RichText::new("The original stays as it is.")
                    .small()
                    .color(MUTED),
            );
        });
        if let Some((m, err)) = &self.message {
            ui.label(RichText::new(m).color(if *err { RED } else { MUTED }));
        }
    }

    /// The time to draw the overlay at: the playhead, or a moment further on
    /// while an animation is tried out.
    fn overlay_time(&mut self, ctx: &egui::Context) -> f32 {
        if let Some(t) = &self.trying {
            let now = t.from + t.started.elapsed().as_secs_f32();
            if now < t.to {
                ctx.request_repaint();
                return now;
            }
            self.trying = None;
        }
        self.pos
    }

    /// Bring the drawn overlay up to date. The selected text stands still at
    /// its place while paused, so it can be moved at any point of the video.
    fn draw_overlay(&mut self, ctx: &egui::Context) {
        let image = if self.mark.picture == Picture::Image {
            self.mark.image.clone()
        } else {
            String::new()
        };
        if image != self.assets_for {
            (self.assets, self.problem) = mark_assets(&self.ffmpeg, &self.mark);
            self.assets_for = image;
            self.drawn.mark = None;
        }
        let t = self.overlay_time(ctx);
        let paused = !self.is_playing() && self.trying.is_none();
        let still = self.selected.filter(|_| paused);
        let mark = self.mark.is_on().then(|| self.mark.clone());
        let cut = (self.cut_from, self.cut_to);
        let (w, h) = (self.decoder.width, self.decoder.height);
        let size = (w as f32, h as f32);
        let d = &mut self.drawn;
        let fresh = d.at.is_some()
            && d.layers == self.layers
            && d.mark == mark
            && d.cut == cut
            && d.still == still;
        // The selected text shows fainter outside its time.
        let faint = still.is_some_and(|i| self.layers.get(i).is_some_and(|l| !l.shows_at(t)));
        let was_faint = d.scene.items.last().is_some_and(|i| i.opacity < 1.0);
        if !fresh || (still.is_some() && faint != was_faint) {
            d.boxes = self
                .layers
                .iter()
                .map(|l| words_or_hint(l).item(size.0, size.1).map(|i| i.area))
                .collect();
            let moving: Vec<TextLayer> = self
                .layers
                .iter()
                .enumerate()
                .filter(|(i, _)| still != Some(*i))
                .map(|(_, l)| l.clone())
                .collect();
            d.scene = overlay::edit_scene(&moving, mark.as_ref(), &self.assets, size, cut);
            if let Some(l) = still.and_then(|i| self.layers.get(i)) {
                let empty = l.text.trim().is_empty();
                let rest = TextLayer {
                    enter: Motion::None,
                    leave: Motion::None,
                    from: f32::MIN,
                    to: f32::MAX,
                    ..words_or_hint(l)
                };
                if let Some(mut i) = rest.item(size.0, size.1) {
                    i.opacity = if faint || empty { 0.4 } else { 1.0 };
                    d.scene.items.push(i);
                }
            }
            d.layers = self.layers.clone();
            d.mark = mark;
            d.cut = cut;
            d.still = still;
            d.at = None;
        }
        if !d.at.is_some_and(|b| d.scene.same(b, t)) {
            paint(ctx, &d.scene, t, (w, h), &mut d.texture);
        }
        d.at = Some(t);
    }

    /// Play the selected text's way in or out over the paused picture.
    fn try_motion(&mut self, i: usize, leaving: bool) {
        let Some(l) = self.layers.get(i) else { return };
        if self.is_playing() || l.text.trim().is_empty() {
            return;
        }
        let long = l.to - l.from;
        let (from, to) = if leaving {
            (l.to - long.min(1.2), l.to + 0.4)
        } else {
            (l.from, l.from + long.min(1.8))
        };
        self.trying = Some(Trying {
            started: Instant::now(),
            from,
            to,
        });
    }

    fn picture(&mut self, ui: &mut egui::Ui, size: egui::Vec2) {
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Video preview"));
        match &self.texture {
            Some(t) => {
                egui::Image::new((t.id(), size))
                    .corner_radius(8)
                    .paint_at(ui, rect);
            }
            None => {
                ui.painter().rect_filled(rect, 8, theme::NAV);
                ui.put(rect, egui::Spinner::new());
            }
        }
        let ctx = ui.ctx().clone();
        self.draw_overlay(&ctx);
        if let Some(t) = &self.drawn.texture {
            egui::Image::new((t.id(), size)).paint_at(ui, rect);
        }
        let p = ui.painter_at(rect);
        let mut hit = None;
        let k = rect.width() / self.decoder.width.max(1) as f32;
        for (i, l) in self.layers.iter().enumerate() {
            let selected = self.selected == Some(i);
            if !l.shows_at(self.pos) && !selected {
                continue;
            }
            let Some(a) = self.drawn.boxes.get(i).copied().flatten() else {
                continue;
            };
            let area = egui::Rect::from_min_max(
                rect.min + egui::vec2(a.l, a.t) * k,
                rect.min + egui::vec2(a.r, a.b) * k,
            );
            if selected && !self.is_playing() && self.trying.is_none() {
                p.rect_stroke(
                    area.expand(6.0),
                    4,
                    egui::Stroke::new(1.5, ACCENT),
                    egui::StrokeKind::Outside,
                );
            }
            // Where the press began, so a quick drag still picks the words
            // it started on.
            let at = ui
                .input(|inp| inp.pointer.press_origin())
                .or_else(|| resp.interact_pointer_pos());
            if at.is_some_and(|at| area.expand(8.0).contains(at)) {
                hit = Some(i);
            }
        }
        if resp.drag_started() || resp.clicked() {
            self.dragging = hit;
            if hit.is_some() {
                self.selected = hit;
            }
        }
        if let Some(i) = self.dragging
            && resp.dragged()
            && let Some(l) = self.layers.get_mut(i)
        {
            let d = resp.drag_delta();
            l.x = (l.x + d.x / rect.width()).clamp(0.0, 1.0);
            l.y = (l.y + d.y / rect.height()).clamp(0.0, 1.0);
        }
        if resp.drag_stopped() {
            self.dragging = None;
        }
        if hit.is_some() || self.dragging.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
    }

    /// The Text section beside the picture.
    fn text_panel(&mut self, ui: &mut egui::Ui) {
        let seconds = self.info.seconds.max(0.01);
        ui.horizontal(|ui| {
            ui.label(theme::head("Text", 22.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let add = format!("{}  Add text", icon::PLUS);
                let button = if self.layers.is_empty() {
                    theme::primary(add)
                } else {
                    egui::Button::new(add)
                };
                if ui.add(button).clicked() {
                    let from = self.pos.min(seconds - 0.1).max(0.0);
                    self.layers
                        .push(TextLayer::new("", from, (from + 3.0).min(seconds)));
                    self.selected = Some(self.layers.len() - 1);
                }
            });
        });
        if self.layers.is_empty() {
            ui.label(
                RichText::new(
                    "Write a title or a caption on the video. It shows from the playhead \
                     for 3 seconds, and you can change that.",
                )
                .color(MUTED),
            );
            return;
        }
        ui.label(
            RichText::new("Drag the words on the picture to move them.")
                .small()
                .color(MUTED),
        );
        ui.add_space(6.0);
        let pos = self.pos;
        let mut remove = None;
        let mut attempt = None;
        for i in 0..self.layers.len() {
            let selected = self.selected == Some(i);
            let frame = theme::card_frame(selected, false);
            let inner = frame
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    // A selected card has the colour buttons usually have.
                    ui.visuals_mut().widgets.inactive.weak_bg_fill = LINE;
                    let l = &mut self.layers[i];
                    let words = ui.label(RichText::new("Words").small().color(MUTED));
                    let field = ui
                        .add(
                            egui::TextEdit::singleline(&mut l.text)
                                .hint_text("Your text")
                                .desired_width(f32::INFINITY),
                        )
                        .labelled_by(words.id);
                    let mut touched = field.has_focus() || field.changed();
                    ui.horizontal(|ui| touched |= swatches(ui, &mut l.color));
                    ui.horizontal_wrapped(|ui| touched |= fonts(ui, &mut l.font));
                    ui.horizontal_wrapped(|ui| {
                        for b in Backing::ALL {
                            let on = l.backing == b;
                            if ui.add(egui::Button::selectable(on, b.label())).clicked() {
                                l.backing = b;
                                touched = true;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        for (name, size) in [("S", 0.05), ("M", 0.08), ("L", 0.12), ("XL", 0.18)] {
                            let on = (l.size - size).abs() < 0.005;
                            if ui
                                .add(egui::Button::selectable(on, name))
                                .on_hover_text("Letter size")
                                .clicked()
                            {
                                l.size = size;
                                touched = true;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        for (name, y) in [("Top", 0.12), ("Middle", 0.5), ("Bottom", 0.85)] {
                            if ui.small_button(name).clicked() {
                                l.x = 0.5;
                                l.y = y;
                                touched = true;
                            }
                        }
                    });
                    // The animations only on the text being worked on, to keep
                    // the list short.
                    if selected {
                        let come = ui.push_id("enter", |ui| motions(ui, "Comes in", &mut l.enter));
                        let go = ui.push_id("leave", |ui| motions(ui, "Leaves", &mut l.leave));
                        let speed = speeds(ui, &mut l.speed);
                        if come.inner || speed {
                            attempt = Some((i, false));
                        } else if go.inner {
                            attempt = Some((i, true));
                        }
                        touched |= come.inner || go.inner || speed;
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Shows");
                        let to = l.to;
                        ui.add(
                            egui::DragValue::new(&mut l.from)
                                .range(0.0..=(to - 0.1).max(0.0))
                                .speed(0.05)
                                .custom_formatter(|v, _| clock(v as f32)),
                        );
                        ui.label("to");
                        let from = l.from;
                        ui.add(
                            egui::DragValue::new(&mut l.to)
                                .range(from + 0.1..=seconds)
                                .speed(0.05)
                                .custom_formatter(|v, _| clock(v as f32)),
                        );
                    });
                    ui.horizontal(|ui| {
                        if ui
                            .small_button("From here")
                            .on_hover_text("Show it from the playhead")
                            .clicked()
                        {
                            l.from = pos.min(l.to - 0.1).max(0.0);
                        }
                        if ui
                            .small_button("To here")
                            .on_hover_text("Show it up to the playhead")
                            .clicked()
                        {
                            l.to = pos.max(l.from + 0.1).min(seconds);
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .small_button(format!("{}  Remove", icon::TRASH))
                                .clicked()
                            {
                                remove = Some(i);
                            }
                        });
                    });
                    touched
                })
                .inner;
            if inner {
                self.selected = Some(i);
            }
            ui.add_space(6.0);
        }
        if let Some((i, leaving)) = attempt {
            self.try_motion(i, leaving);
        }
        if let Some(i) = remove {
            self.layers.remove(i);
            self.selected = None;
        }
    }

    /// The timeline: the whole length, the kept part in orange and the
    /// playhead. A click or a drag moves the playhead.
    fn cut_bar(&self, ui: &mut egui::Ui, seconds: f32) -> Option<(f32, bool)> {
        let (rect, resp) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), 18.0),
            egui::Sense::click_and_drag(),
        );
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, "Timeline"));
        let x = |t: f32| rect.left() + rect.width() * (t / seconds).clamp(0.0, 1.0);
        let p = ui.painter();
        p.rect_filled(rect, 4, LINE);
        let kept = egui::Rect::from_x_y_ranges(x(self.cut_from)..=x(self.cut_to), rect.y_range());
        p.rect_filled(kept, 4, ACCENT.gamma_multiply(0.55));
        p.line_segment(
            [
                egui::pos2(x(self.pos), rect.top() - 3.0),
                egui::pos2(x(self.pos), rect.bottom() + 3.0),
            ],
            egui::Stroke::new(3.0, theme::TEXT),
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() || resp.dragged() {
            let at = resp.interact_pointer_pos()?;
            let t = ((at.x - rect.left()) / rect.width()).clamp(0.0, 1.0) * seconds;
            return Some((t, resp.dragged()));
        }
        None
    }
}

/// The text itself, or "Your text" while it is empty.
fn words_or_hint(l: &TextLayer) -> TextLayer {
    let mut l = l.clone();
    if l.text.trim().is_empty() {
        l.text = "Your text".into();
    }
    l
}
