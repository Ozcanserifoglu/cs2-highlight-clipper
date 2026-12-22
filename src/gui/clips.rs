//! The My clips page: every video the app has made, grouped by recording,
//! with a preview frame, Play, Show in folder and Delete.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{self, Align, Layout, RichText, ScrollArea};
use egui_phosphor::regular as icon;

use cs2_clipper::clips::{self, Folder, THUMB_H, THUMB_W, Video};
use cs2_clipper::finish::{FinishSettings, finish_all};
use cs2_clipper::overlay::Mark;
use cs2_clipper::tools;

use super::theme::{self, ACCENT, MUTED, RED};

enum Thumb {
    Loading,
    Ready(egui::TextureHandle),
    Missing,
}

/// Something the player asked to delete, waiting for "Delete" a second time.
#[derive(Clone, PartialEq)]
enum Doomed {
    Clip(PathBuf, String),
    Video(PathBuf),
}

#[derive(Default)]
pub struct ClipsView {
    pub folders: Vec<Folder>,
    pub loaded_from: Option<PathBuf>,
    thumbs: HashMap<PathBuf, Thumb>,
    jobs: Option<Sender<PathBuf>>,
    done: Option<Receiver<(PathBuf, Option<Vec<u8>>)>>,
    doomed: Option<Doomed>,
    pub message: Option<(String, bool)>,
    /// The clip open in the editor.
    pub editing: Option<super::editor::Editor>,
    /// ffmpeg and ffprobe, once looked for.
    tools: Option<Option<tools::Tools>>,
    /// The folder whose videos are being made again.
    redoing: Option<Redo>,
    /// The watermark set on the Overlay page, for the editor to start with.
    mark: Mark,
}

struct Redo {
    dir: PathBuf,
    done: Receiver<Result<usize, String>>,
}

impl ClipsView {
    /// Read the videos folder again.
    pub fn refresh(&mut self, root: &Path) {
        self.folders = clips::scan(root);
        self.loaded_from = Some(root.to_path_buf());
        self.doomed = None;
    }

    fn start_thumbs(&mut self, ctx: &egui::Context, app_dir: &Path, ffmpeg_setting: &str) {
        if self.jobs.is_some() {
            return;
        }
        let (job_tx, job_rx) = channel::<PathBuf>();
        let (done_tx, done_rx) = channel();
        let app_dir = app_dir.to_path_buf();
        let configured = ffmpeg_setting.to_string();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let ffmpeg = tools::find(&app_dir, &configured, None).map(|t| t.ffmpeg);
            for video in job_rx {
                let frame = ffmpeg
                    .as_ref()
                    .and_then(|f| clips::thumbnail(f, &video).ok());
                if done_tx.send((video, frame)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        self.jobs = Some(job_tx);
        self.done = Some(done_rx);
    }

    fn take_thumbs(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.done else { return };
        while let Ok((path, frame)) = rx.try_recv() {
            let t = match frame {
                Some(rgba) => Thumb::Ready(ctx.load_texture(
                    path.to_string_lossy(),
                    egui::ColorImage::from_rgba_unmultiplied([THUMB_W, THUMB_H], &rgba),
                    egui::TextureOptions::LINEAR,
                )),
                None => Thumb::Missing,
            };
            self.thumbs.insert(path, t);
        }
    }

    fn thumb(&mut self, ui: &mut egui::Ui, video: Option<&Video>, w: f32) {
        let size = egui::vec2(w, w * THUMB_H as f32 / THUMB_W as f32);
        let tex = video.and_then(|v| match self.thumbs.get(&v.path) {
            Some(Thumb::Ready(t)) => Some(t.id()),
            Some(_) => None,
            None => {
                if let Some(tx) = &self.jobs {
                    let _ = tx.send(v.path.clone());
                }
                self.thumbs.insert(v.path.clone(), Thumb::Loading);
                None
            }
        });
        match tex {
            Some(id) => {
                ui.add(egui::Image::new((id, size)).corner_radius(8));
            }
            None => {
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                ui.painter().rect_filled(rect, 8, theme::BG);
                let loading =
                    video.is_some_and(|v| matches!(self.thumbs.get(&v.path), Some(Thumb::Loading)));
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    if loading {
                        icon::HOURGLASS
                    } else {
                        icon::FILM_STRIP
                    },
                    egui::FontId::proportional(28.0),
                    MUTED,
                );
            }
        }
    }

    /// Draw the page. `root` is the videos folder.
    /// `recording` is true while new clips are being made.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        root: &Path,
        app_dir: &Path,
        finish: &FinishSettings,
        recording: bool,
    ) {
        let ffmpeg_setting = &finish.ffmpeg;
        let ctx = ui.ctx().clone();
        self.take_redone(root);
        if self.loaded_from.as_deref() != Some(root) {
            self.refresh(root);
        }
        self.start_thumbs(&ctx, app_dir, ffmpeg_setting);
        self.take_thumbs(&ctx);
        if self.tools.is_none() {
            self.tools = Some(tools::find(app_dir, ffmpeg_setting, None));
        }

        self.mark = finish.overlay.watermark.clone();
        if let Some(ed) = &mut self.editing {
            let mut action = super::editor::Action::None;
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::new()
                        .fill(theme::BG)
                        .inner_margin(egui::Margin::same(16)),
                )
                .show(ui, |ui| action = ed.show(ui));
            match action {
                super::editor::Action::Close => self.editing = None,
                super::editor::Action::Saved => self.refresh(root),
                super::editor::Action::None => {}
            }
            return;
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let n: usize = self.folders.iter().map(|f| f.video_count()).sum();
                    ui.label(theme::head(
                        match n {
                            1 => "1 video".to_string(),
                            n => format!("{n} videos"),
                        },
                        24.0,
                    ));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .button(format!("{}  Open the videos folder", icon::FOLDER_OPEN))
                            .clicked()
                            && let Err(e) = super::matches::open_folder(root)
                        {
                            self.message =
                                Some((format!("Could not open the folder: {e:#}"), true));
                        }
                        if ui
                            .button(format!("{}  Refresh", icon::ARROWS_CLOCKWISE))
                            .clicked()
                        {
                            self.refresh(root);
                        }
                    });
                });
                if let Some((m, err)) = &self.message {
                    ui.label(RichText::new(m).color(if *err { RED } else { MUTED }));
                }
                ui.add_space(8.0);
                if self.folders.is_empty() {
                    ui.add_space(40.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(icon::FILM_STRIP).size(40.0).color(ACCENT));
                        ui.label(theme::head("No clips yet", 26.0));
                        ui.label(
                            RichText::new(
                                "Tick moments on Highlights and press Record. The videos show \
                                 up here.",
                            )
                            .color(MUTED),
                        );
                        ui.label(
                            RichText::new(root.display().to_string())
                                .small()
                                .color(MUTED),
                        );
                    });
                    return;
                }
                ScrollArea::vertical()
                    .id_salt("clips")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let folders = self.folders.clone();
                        for f in &folders {
                            self.folder(ui, f, finish, recording);
                            ui.add_space(14.0);
                        }
                    });
            });
    }

    /// Make a folder's videos again from its raw views, with the overlay and
    /// the cutting as they are set now.
    fn redo(&mut self, ctx: &egui::Context, dir: &Path, finish: &FinishSettings) {
        let Some(t) = self.tools.clone().flatten() else {
            return;
        };
        let (tx, rx) = channel();
        let mut s = finish.clone();
        s.ffmpeg = t.ffmpeg.to_string_lossy().into_owned();
        s.ffprobe = t.ffprobe.to_string_lossy().into_owned();
        let (folder, ctx) = (dir.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            let r = finish_all(&folder, &s, &mut |_| {});
            let _ = tx.send(r.map(|v| v.len()).map_err(|e| format!("{e:#}")));
            ctx.request_repaint();
        });
        self.message = None;
        self.redoing = Some(Redo {
            dir: dir.to_path_buf(),
            done: rx,
        });
    }

    fn take_redone(&mut self, root: &Path) {
        let Some(r) = &self.redoing else { return };
        let Ok(result) = r.done.try_recv() else {
            return;
        };
        self.message = Some(match result {
            Ok(n) => (format!("Made {n} videos again."), false),
            Err(e) => (format!("Could not make them again: {e}"), true),
        });
        // Their preview frames are old now.
        let dir = r.dir.clone();
        self.thumbs.retain(|p, _| !p.starts_with(&dir));
        self.redoing = None;
        self.refresh(root);
    }

    fn redo_button(
        &mut self,
        ui: &mut egui::Ui,
        f: &Folder,
        finish: &FinishSettings,
        recording: bool,
    ) {
        if f.clips.iter().all(|c| c.views.is_empty()) {
            return;
        }
        if self.redoing.as_ref().is_some_and(|r| r.dir == f.dir) {
            ui.spinner();
            ui.label(RichText::new("Making the videos again…").color(MUTED));
            return;
        }
        let ready = self.tools.as_ref().is_some_and(|t| t.is_some());
        let free = ready && !recording && self.redoing.is_none();
        if ui
            .add_enabled(
                free,
                egui::Button::new(format!("{}  Redo the videos", icon::ARROWS_CLOCKWISE)).small(),
            )
            .on_hover_text(
                "Makes this recording's videos again with what is set now, in place of the ones \
                 here: the look and the outro on Overlay, and whether quiet time is cut on \
                 My matches. Your cuts and edits stay",
            )
            .on_disabled_hover_text(if ready {
                "Wait until the other videos are done"
            } else {
                "Needs ffmpeg: press Check recording setup on My matches once"
            })
            .clicked()
        {
            self.redo(&ui.ctx().clone(), &f.dir, finish);
        }
    }

    fn folder(&mut self, ui: &mut egui::Ui, f: &Folder, finish: &FinishSettings, recording: bool) {
        ui.horizontal(|ui| {
            ui.label(theme::head(&f.name, 20.0));
            ui.label(
                RichText::new(format!(
                    "{}  ·  {} videos",
                    &clips::stamp(f.modified)[..10],
                    f.video_count()
                ))
                .small()
                .color(MUTED),
            );
            self.redo_button(ui, f, finish, recording);
        });
        ui.add_space(4.0);
        for c in &f.clips {
            let doomed = Doomed::Clip(f.dir.clone(), c.id.clone());
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    self.thumb(ui, c.videos.first(), 192.0);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            theme::score_badge(ui, c.score, egui::vec2(46.0, 30.0), 22.0);
                            ui.label(theme::head(format!("{} · {}", c.attacker, c.title), 20.0));
                        });
                        ui.horizontal_wrapped(|ui| {
                            for v in &c.videos {
                                self.play_button(ui, v);
                            }
                            if c.videos.is_empty() {
                                ui.label(
                                    RichText::new("Not finished yet: only the raw views are here.")
                                        .color(MUTED),
                                );
                            }
                        });
                        ui.horizontal(|ui| {
                            self.edit_button(ui, &c.videos);
                            let first = c.videos.first().map(|v| &v.path).or(c.views.first());
                            if let Some(p) = first {
                                self.show_in_folder_button(ui, p);
                            }
                            self.delete_button(ui, doomed.clone(), "Delete clip");
                        });
                    });
                });
            });
            ui.add_space(6.0);
        }
        for v in &f.other {
            let doomed = Doomed::Video(v.path.clone());
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    self.thumb(ui, Some(v), 192.0);
                    ui.vertical(|ui| {
                        ui.label(theme::head(v.kind, 20.0));
                        ui.label(
                            RichText::new(
                                v.path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_default(),
                            )
                            .small()
                            .color(MUTED),
                        );
                        ui.horizontal(|ui| {
                            self.play_button(ui, v);
                            self.edit_button(ui, std::slice::from_ref(v));
                            self.show_in_folder_button(ui, &v.path);
                            self.delete_button(ui, doomed.clone(), "Delete video");
                        });
                    });
                });
            });
            ui.add_space(6.0);
        }
    }

    fn open_editor(&mut self, ctx: &egui::Context, v: &Video) {
        let Some(t) = self.tools.clone().flatten() else {
            return;
        };
        match super::editor::Editor::open(&t.ffmpeg, &t.ffprobe, &v.path, &self.mark, ctx) {
            Ok(ed) => self.editing = Some(ed),
            Err(e) => self.message = Some((format!("Could not open it: {e:#}"), true)),
        }
    }

    /// "Watch and cut": opens the video, or asks which one when a clip has
    /// several.
    fn edit_button(&mut self, ui: &mut egui::Ui, videos: &[Video]) {
        let ready = self.tools.as_ref().is_some_and(|t| t.is_some());
        let label = format!("{}  Watch and cut", icon::SCISSORS);
        if !ready {
            ui.add_enabled(false, egui::Button::new(label))
                .on_disabled_hover_text(
                    "Needs ffmpeg: press Check recording setup on My matches once",
                );
            return;
        }
        match videos {
            [] => {}
            [v] => {
                if ui
                    .button(label)
                    .on_hover_text("Watch it here and cut its start and end")
                    .clicked()
                {
                    self.open_editor(ui.ctx(), v);
                }
            }
            many => {
                let mut pick = None;
                ui.menu_button(label, |ui| {
                    for v in many {
                        if ui.button(v.kind).clicked() {
                            pick = Some(v.clone());
                            ui.close();
                        }
                    }
                });
                if let Some(v) = pick {
                    self.open_editor(ui.ctx(), &v);
                }
            }
        }
    }

    fn play_button(&mut self, ui: &mut egui::Ui, v: &Video) {
        if ui
            .button(format!("{}  {}", icon::PLAY, v.kind))
            .on_hover_text(format!(
                "Opens {} in your video player ({:.1} MB)",
                v.path.display(),
                v.bytes as f64 / 1e6
            ))
            .clicked()
            && let Err(e) = open_file(&v.path)
        {
            self.message = Some((format!("Could not play it: {e:#}"), true));
        }
    }

    fn show_in_folder_button(&mut self, ui: &mut egui::Ui, p: &Path) {
        if ui
            .button(format!("{}  Show in folder", icon::FOLDER_OPEN))
            .clicked()
            && let Err(e) = show_in_folder(p)
        {
            self.message = Some((format!("Could not open the folder: {e:#}"), true));
        }
    }

    fn delete_button(&mut self, ui: &mut egui::Ui, what: Doomed, label: &str) {
        if self.doomed.as_ref() == Some(&what) {
            ui.label(RichText::new("Delete for good?").color(RED));
            if ui
                .add(egui::Button::new(RichText::new("Delete").color(RED)))
                .clicked()
            {
                let result = match &what {
                    Doomed::Clip(dir, id) => clips::delete_clip(dir, id),
                    Doomed::Video(p) => clips::delete_video(p),
                };
                self.message = Some(match result {
                    Ok(()) => ("Deleted.".into(), false),
                    Err(e) => (format!("Could not delete: {e:#}"), true),
                });
                if let Some(root) = self.loaded_from.clone() {
                    self.refresh(&root);
                }
            }
            if ui.button("Keep").clicked() {
                self.doomed = None;
            }
        } else if ui.button(format!("{}  {label}", icon::TRASH)).clicked() {
            self.doomed = Some(what);
        }
    }
}

/// Open a file with its usual app (the video player for a video).
pub fn open_file(p: &Path) -> anyhow::Result<()> {
    let mut c = if cfg!(windows) {
        tools::command("explorer")
    } else if cfg!(target_os = "macos") {
        tools::command("open")
    } else {
        tools::command("xdg-open")
    };
    c.arg(p).spawn()?;
    Ok(())
}

/// Show `p` selected in Explorer (its folder elsewhere).
pub fn show_in_folder(p: &Path) -> anyhow::Result<()> {
    if cfg!(windows) {
        tools::command("explorer")
            .arg(format!("/select,{}", p.display()))
            .spawn()?;
        return Ok(());
    }
    super::matches::open_folder(p.parent().unwrap_or(Path::new(".")))
}
