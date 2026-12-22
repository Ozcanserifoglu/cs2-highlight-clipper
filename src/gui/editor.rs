//! Watching a clip inside the app and cutting its start and end. Frames come
//! from [`cs2_clipper::player::Decoder`]; the cut is saved as a new file next
//! to the clip, so the original stays as it was.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use eframe::egui::{self, Align, Layout, RichText};
use egui_phosphor::regular as icon;

use cs2_clipper::player::{self, Decoder, Event, Frame, Info, clock};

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
}

impl Editor {
    pub fn open(
        ffmpeg: &Path,
        ffprobe: &Path,
        video: &Path,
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
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = player::trim(&ffmpeg, &video, from, to, 18).map_err(|e| format!("{e:#}"));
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
            ui.label(theme::head(
                self.video.file_name().unwrap_or_default().to_string_lossy(),
                22.0,
            ));
        });
        ui.add_space(8.0);

        // The picture, as large as fits.
        let aspect = self.decoder.width as f32 / self.decoder.height.max(1) as f32;
        let room = ui.available_size() - egui::vec2(0.0, 190.0);
        let h = room.y.max(120.0).min(room.x / aspect);
        let size = egui::vec2(h * aspect, h);
        ui.vertical_centered(|ui| match &self.texture {
            Some(t) => {
                ui.add(egui::Image::new((t.id(), size)).corner_radius(8));
            }
            None => {
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                ui.painter().rect_filled(rect, 8, theme::NAV);
                ui.put(rect, egui::Spinner::new());
            }
        });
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
        ui.horizontal(|ui| {
            let whole = self.cut_from <= 0.01 && self.cut_to >= seconds - 0.01;
            let busy = self.saving.is_some();
            if ui
                .add_enabled(
                    !whole && !busy,
                    theme::primary(format!("{}  Save the cut", icon::SCISSORS)),
                )
                .on_hover_text("Saves the kept part as a new video next to this one")
                .on_disabled_hover_text("Move the start or the end first")
                .clicked()
            {
                self.save(&ctx);
            }
            if busy {
                ui.spinner();
                ui.label(RichText::new("Saving…").color(MUTED));
            }
            if let Some((m, err)) = &self.message {
                ui.label(RichText::new(m).color(if *err { RED } else { MUTED }));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new("The original stays as it is.")
                        .small()
                        .color(MUTED),
                );
            });
        });
        action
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
