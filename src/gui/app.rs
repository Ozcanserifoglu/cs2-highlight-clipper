//! The desktop app: open a demo, pick a player, look through the ranked
//! clutches, multikills and peeks and export a recording plan.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui::{self, Align, Layout, RichText, ScrollArea, Sense, UiBuilder};

use cs2_clipper::config::Settings;
use cs2_clipper::detect::{HighlightKind, KillAnalysis, Moment, PovRole, find_moments};
use cs2_clipper::model::{PlayerInfo, Slot, Timeline};
use cs2_clipper::parse;
use cs2_clipper::plan::{ClipPlan, RecordingPlan, build_plan};

use super::account::{Effect, window};
use super::matches::MatchesView;
use super::theme::{self, ACCENT, CARD, GREEN, LINE, MUTED, RED, icon};

/// Which screen shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    /// One demo's ranked moments.
    #[default]
    Highlights,
    /// Steam details, fetched demos and the watched folder.
    Matches,
    /// The videos the app has made.
    Clips,
    /// How the caption and the watermark look on them.
    Overlay,
}

/// Kinds with their own filter switch, in the order shown.
const FILTER_KINDS: [(HighlightKind, &str); 3] = [
    (HighlightKind::Clutch, "Clutches"),
    (HighlightKind::MultiKill, "Multikills"),
    (HighlightKind::Peek, "Peeks"),
];

pub struct Demo {
    pub path: PathBuf,
    pub tl: Arc<Timeline>,
    /// Players with their kill count, most kills first.
    pub players: Vec<(PlayerInfo, usize)>,
}

struct Loading {
    path: PathBuf,
    rx: Receiver<anyhow::Result<Timeline>>,
}

#[derive(Default)]
pub struct ClipperApp {
    pub view: View,
    pub updater: super::updater::Updater,
    pub matches: MatchesView,
    pub account_view: super::account::AccountView,
    pub clips: super::clips::ClipsView,
    pub overlay: super::overlay::OverlayView,
    /// Pick this player (SteamID64 or name) when the next demo opens.
    pub preferred_player: Option<String>,
    pub settings: Settings,
    pub settings_path: Option<PathBuf>,
    pub demo: Option<Demo>,
    loading: Option<Loading>,
    pub player: Option<Slot>,
    pub include_non_peeks: bool,
    /// Kinds switched off in the filter.
    pub hidden_kinds: BTreeSet<HighlightKind>,
    /// Everything found for the current player, before the kind filter.
    pub all_moments: Vec<Moment>,
    /// What the list shows.
    pub moments: Vec<Moment>,
    /// Index into `moments`.
    pub selected: Option<usize>,
    /// Ranks picked for export.
    pub marked: BTreeSet<usize>,
    /// Demo path as CS2 sees it on the PC that will record.
    pub pc_path: String,
    pub status: Option<(String, bool)>,
    /// The offer to install the app, shown while it runs from elsewhere.
    pub install: InstallOffer,
    /// A new copy of the app is taking over: closing loses nothing.
    pub closing_for_restart: bool,
    /// The warning before details are cleared is open.
    close_warning: bool,
    /// Why "Continue without" did not work.
    choice_error: Option<String>,
    /// That question waits for the next start.
    ask_later: bool,
}

/// The "Install CS Clipper on this PC" bar.
pub struct InstallOffer {
    pub show: bool,
    pub desktop: bool,
    pub start_menu: bool,
    pub problem: Option<Problem>,
}

/// A short line to show, with the full text behind "Show details".
#[derive(Clone, Debug, Default)]
pub struct Problem {
    pub summary: String,
    pub details: String,
    pub open: bool,
}

impl Problem {
    pub fn new(summary: impl Into<String>, details: impl Into<String>) -> Self {
        Problem {
            summary: summary.into(),
            details: details.into(),
            open: false,
        }
    }

    /// The summary in red, and the details behind a toggle.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&self.summary).color(RED));
            if !self.details.is_empty() {
                let label = if self.open {
                    "Hide details"
                } else {
                    "Show details"
                };
                if ui.small_button(label).clicked() {
                    self.open = !self.open;
                }
            }
        });
        if self.open {
            egui::ScrollArea::vertical()
                .max_height(160.0)
                .id_salt("problem-details")
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(&self.details)
                            .small()
                            .monospace()
                            .color(MUTED),
                    );
                });
        }
    }
}

impl Default for InstallOffer {
    fn default() -> Self {
        InstallOffer {
            show: false,
            desktop: true,
            start_menu: true,
            problem: None,
        }
    }
}

/// The message for an install whose copy worked but some shortcut did not.
pub fn shortcut_problem(installed: &cs2_clipper::install::Installed) -> Problem {
    let names: Vec<&str> = installed
        .failed
        .iter()
        .map(|(p, _)| cs2_clipper::install::place_name(*p))
        .collect();
    let details = installed
        .failed
        .iter()
        .map(|(_, e)| format!("{e:#}"))
        .collect::<Vec<_>>()
        .join("\n\n");
    Problem::new(
        format!(
            "CS Clipper is installed, but Windows could not make the {}. Press Install to try again.",
            names.join(" or the ")
        ),
        details,
    )
}

impl ClipperApp {
    pub fn new(settings: Settings, settings_path: Option<PathBuf>) -> Self {
        ClipperApp {
            settings,
            settings_path,
            ..Default::default()
        }
    }

    /// Start reading a demo in the background.
    pub fn open(&mut self, path: PathBuf, ctx: &egui::Context) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        let p = path.clone();
        std::thread::spawn(move || {
            let _ = tx.send(parse::parse_file(&p));
            ctx.request_repaint();
        });
        self.status = None;
        self.view = View::Highlights;
        self.loading = Some(Loading { path, rx });
    }

    /// Read a demo on this thread (used by the tests).
    #[cfg(test)]
    pub fn open_blocking(&mut self, path: &Path) -> anyhow::Result<()> {
        let tl = parse::parse_file(path)?;
        self.set_demo(path.to_path_buf(), tl);
        Ok(())
    }

    fn set_demo(&mut self, path: PathBuf, tl: Timeline) {
        let mut players: Vec<(PlayerInfo, usize)> = tl
            .players
            .iter()
            .map(|p| {
                let kills = tl
                    .kills
                    .iter()
                    .filter(|k| k.attacker == p.slot && k.victim != p.slot)
                    .count();
                (p.clone(), kills)
            })
            .collect();
        players.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.name.cmp(&b.0.name)));
        self.pc_path = path.display().to_string();
        self.demo = Some(Demo {
            path,
            tl: Arc::new(tl),
            players,
        });
        self.player = self.preferred_player.take().and_then(|q| {
            let demo = self.demo.as_ref()?;
            demo.tl.find_player(&q).map(|p| p.slot)
        });
        self.recompute();
    }

    pub fn recompute(&mut self) {
        let Some(demo) = &self.demo else {
            self.moments.clear();
            return;
        };
        let mut cfg = self.settings.detect.clone();
        cfg.include_non_peeks |= self.include_non_peeks;
        self.all_moments = find_moments(&demo.tl, &cfg, self.player);
        self.marked.clear();
        self.apply_kind_filter();
    }

    /// Rebuild the visible list from `all_moments`. A moment stays when any
    /// of its kinds is switched on (a clutch with a peek in it shows under both).
    pub fn apply_kind_filter(&mut self) {
        let hidden = &self.hidden_kinds;
        self.moments = self
            .all_moments
            .iter()
            .filter(|m| m.kinds.iter().any(|k| !hidden.contains(k)))
            .cloned()
            .collect();
        self.marked
            .retain(|r| self.moments.iter().any(|m| m.rank == *r));
        self.selected = (!self.moments.is_empty()).then_some(0);
    }

    fn poll_loading(&mut self) {
        let Some(loading) = &self.loading else {
            return;
        };
        let Ok(result) = loading.rx.try_recv() else {
            return;
        };
        let path = loading.path.clone();
        self.loading = None;
        match result {
            Ok(tl) => self.set_demo(path, tl),
            Err(e) => {
                self.status = Some((format!("Could not read {}: {e:#}", path.display()), true))
            }
        }
    }

    fn plan_for(&self, moments: &[Moment]) -> Option<RecordingPlan> {
        let demo = self.demo.as_ref()?;
        Some(build_plan(
            &demo.tl,
            moments,
            &self.pc_path,
            &self.settings.record,
        ))
    }

    fn marked_moments(&self) -> Vec<Moment> {
        self.moments
            .iter()
            .filter(|m| self.marked.contains(&m.rank))
            .cloned()
            .collect()
    }

    fn pick_demo(&mut self, ctx: &egui::Context) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Open a CS2 demo")
            .add_filter("CS2 demo", &["dem", "gz", "bz2", "zst"])
            .pick_file()
        {
            self.open(path, ctx);
        }
    }

    fn pick_settings(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Load settings")
            .add_filter("TOML", &["toml"])
            .pick_file()
        else {
            return;
        };
        match Settings::load(&path) {
            Ok(s) => {
                self.settings = s;
                self.settings_path = Some(path);
                self.recompute();
                self.status = Some(("Settings loaded".into(), false));
            }
            Err(e) => self.status = Some((format!("{e:#}"), true)),
        }
    }

    fn save_plan(&mut self, moments: Vec<Moment>) {
        let Some(plan) = self.plan_for(&moments) else {
            return;
        };
        let Some(path) = rfd::FileDialog::new()
            .set_title("Save recording plan")
            .set_file_name("plan.json")
            .add_filter("JSON", &["json"])
            .save_file()
        else {
            return;
        };
        let result = serde_json::to_string_pretty(&plan)
            .map_err(anyhow::Error::from)
            .and_then(|json| std::fs::write(&path, json).map_err(Into::into));
        self.status = Some(match result {
            Ok(()) => (
                format!("Saved {} clip(s) to {}", plan.clips.len(), path.display()),
                false,
            ),
            Err(e) => (format!("Could not save: {e:#}"), true),
        });
    }

    fn copy(&mut self, ctx: &egui::Context, text: String, what: &str) {
        ctx.copy_text(text);
        self.status = Some((format!("Copied {what}"), false));
    }

    /// Draw the whole window.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        self.poll_loading();
        self.updater.poll();
        let ctx = ui.ctx().clone();
        self.account_view.tick(&ctx, &self.matches.store);
        self.account_view.dialogs(&ctx, &self.matches.store);
        self.ask_old_player(&ctx);
        self.warn_before_closing(&ctx);
        self.account_effect();
        self.matches.tick(&ctx, &self.settings);

        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if let Some(path) = dropped.into_iter().next() {
            self.open(path, &ctx);
        }

        egui::Panel::left("nav")
            .exact_size(212.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::NAV)
                    .inner_margin(egui::Margin::symmetric(12, 16)),
            )
            .show(ui, |ui| self.sidebar(ui));

        egui::Panel::top("top")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin {
                        left: 20,
                        right: 20,
                        top: 16,
                        bottom: 12,
                    }),
            )
            .show(ui, |ui| self.top_bar(ui));

        egui::Panel::bottom("status")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::symmetric(20, 6)),
            )
            .show(ui, |ui| self.status_bar(ui));

        if self.view == View::Clips {
            let root = self.matches.account.clips_dir(&self.matches.home);
            let home = self.matches.home.clone();
            let settings = self.matches.account.recording_settings(&self.settings);
            self.clips
                .show(ui, &root, &home, &settings.finish, self.matches.rec_busy());
            return;
        }

        if self.view == View::Overlay {
            let root = self.matches.account.clips_dir(&self.matches.home);
            let home = self.matches.home.clone();
            let settings = self.matches.account.recording_settings(&self.settings);
            if self.overlay.show(ui, &settings, &root, &home) {
                self.matches.save_overlay(self.overlay.overlay.clone());
            }
            return;
        }

        if self.view == View::Matches {
            if let Some(path) = self
                .matches
                .show(ui, &self.settings, &mut self.account_view)
            {
                let me = self.matches.account.steamid.trim().to_string();
                self.preferred_player = (!me.is_empty()).then_some(me);
                self.view = View::Highlights;
                self.open(path, &ctx);
            }
            return;
        }

        if self.demo.is_some() {
            egui::Panel::left("filters")
                .default_size(250.0)
                .min_size(210.0)
                .frame(
                    egui::Frame::new()
                        .fill(theme::PANEL)
                        .inner_margin(egui::Margin::same(16)),
                )
                .show(ui, |ui| self.filters(ui));
            egui::Panel::right("detail")
                .default_size(460.0)
                .min_size(340.0)
                .frame(
                    egui::Frame::new()
                        .fill(theme::PANEL)
                        .inner_margin(egui::Margin::same(18)),
                )
                .show(ui, |ui| self.detail(ui));
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ui, |ui| {
                if self.demo.is_some() {
                    self.moment_list(ui);
                } else {
                    self.empty_state(ui);
                }
            });

        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let rect = ctx.content_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("drop"),
            ));
            painter.rect_filled(rect, 0.0, theme::BG.gamma_multiply(0.85));
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                format!("{}  Drop the demo to open it", icon::FILM_STRIP),
                egui::FontId::proportional(24.0),
                ACCENT,
            );
        }
    }

    /// Details from before there were accounts: ask once what to do with them.
    /// Nothing changes until the player picks.
    fn ask_old_player(&mut self, ctx: &egui::Context) {
        // A file that cannot be read is the player's to fix, not to clear.
        if self.ask_later
            || !self.account_view.undecided()
            || self.account_view.window_open()
            || self.matches.store.load().is_err()
        {
            return;
        }
        let (mut keep, mut without, mut later) = (false, false, false);
        let escape = window(
            ctx,
            "old",
            "CS Clipper now keeps your details only with an account",
            |ui| {
                ui.label(
                    "Until you choose, nothing changes. Without an account, your Steam details \
                     and settings are cleared when you close the app. Your demos and clips stay.",
                );
                if let Some(e) = &self.choice_error {
                    ui.label(RichText::new(e).color(RED));
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    keep = ui
                        .add(theme::primary("Keep them with your e-mail"))
                        .clicked();
                    without = ui.button("Continue without").clicked();
                    later = ui.button("Ask me later").clicked();
                });
            },
        );
        if keep {
            self.account_view.open_login();
        }
        // The file goes on working as it did until the next start asks again.
        self.ask_later = later || escape;
        if without {
            // The details stay in the app until it closes.
            self.choice_error = match self.matches.store.sign_out(true) {
                Ok(()) => None,
                Err(e) => Some(format!("{e:#}")),
            };
        }
    }

    /// The first time closing would clear details, say so.
    fn warn_before_closing(&mut self, ctx: &egui::Context) {
        let account = &self.matches.account;
        if ctx.input(|i| i.viewport().close_requested())
            && self.account_view.signed_out()
            && account.has_details()
            && !account.close_told
            && !self.closing_for_restart
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_warning = true;
        }
        if !self.close_warning {
            return;
        }
        let (mut keep, mut close) = (false, false);
        let escape = window(ctx, "close", "Close and clear your details?", |ui| {
            ui.label(
                "Without an account, your Steam details and settings are cleared now. Your \
                 demos and clips stay.",
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                keep = ui
                    .add(theme::primary("Keep them with your e-mail"))
                    .clicked();
                close = ui.button("Close").clicked();
            });
        });
        if keep {
            self.account_view.open_login();
        }
        if close {
            self.matches.remember(|a| a.close_told = true);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.close_warning = !(keep || close || escape);
    }

    /// Carry over what happened in the account to the form and the pages.
    fn account_effect(&mut self) {
        let typing_stays = match self.account_view.take_effect() {
            None => return,
            Some(Effect::SaveTyping) => {
                self.matches.save_typing();
                return;
            }
            Some(Effect::Adopt) => {
                self.matches.adopt_account();
                self.overlay.reload();
                return;
            }
            Some(Effect::Merge) => true,
            Some(Effect::Replace) => false,
        };
        self.matches.refresh_account(typing_stays);
        self.overlay.reload();
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            theme::logo(ui, 28.0);
            ui.add_space(2.0);
            ui.label(theme::head("CS Clipper", 26.0));
        });
        ui.add_space(22.0);
        for (view, glyph, label) in [
            (View::Highlights, icon::FILM_STRIP, "Highlights"),
            (View::Matches, icon::CLOUD_ARROW_DOWN, "My matches"),
            (View::Clips, icon::VIDEO, "My clips"),
            (View::Overlay, icon::TEXT_AA, "Overlay"),
        ] {
            if theme::nav_item(ui, glyph, label, self.view == view).clicked() {
                if view == View::Clips {
                    // Pick up videos made since the page was last open.
                    self.clips.loaded_from = None;
                }
                if view == View::Overlay && self.view != view {
                    self.overlay.refresh();
                }
                self.view = view;
            }
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.label(
                RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                    .small()
                    .color(MUTED),
            );
            let checking = self.updater.busy();
            if ui
                .add_enabled(!checking, egui::Button::new("Check for updates").small())
                .clicked()
            {
                let ctx = ui.ctx().clone();
                self.updater.check_now(&ctx);
            }
            if self.matches.busy() || self.matches.watching {
                ui.horizontal(|ui| {
                    if self.matches.busy() {
                        ui.spinner();
                        ui.label(RichText::new("Working").small().color(MUTED));
                    } else {
                        ui.label(RichText::new(icon::EYE).color(GREEN));
                        ui.label(RichText::new("Watching folder").small().color(MUTED));
                    }
                });
            }
        });
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        self.update_banner(ui);
        self.install_banner(ui);
        ui.horizontal(|ui| match self.view {
            View::Clips => {
                theme::header(
                    ui,
                    "My clips",
                    "The videos CS Clipper made, newest recording first",
                );
            }
            View::Overlay => {
                theme::header(
                    ui,
                    "Overlay",
                    "The caption, the watermark and the outro on your videos",
                );
            }
            View::Matches => {
                theme::header(
                    ui,
                    "My matches",
                    "Your Valve matches from Steam and demos from the watched folder",
                );
            }
            View::Highlights => {
                if let Some(l) = &self.loading {
                    ui.spinner();
                    theme::header(ui, &format!("Reading {}", file_name(&l.path)), "");
                } else if let Some(d) = &self.demo {
                    theme::header(
                        ui,
                        &file_name(&d.path),
                        &format!(
                            "{}  ·  {} rounds  ·  {} kills  ·  {:.0} tick",
                            d.tl.map,
                            d.tl.rounds.len(),
                            d.tl.kills.len(),
                            d.tl.tick_rate
                        ),
                    );
                } else {
                    theme::header(ui, "Highlights", "Open a demo to rank its best moments");
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button(format!("{}  Open demo…", icon::FOLDER_OPEN))
                        .clicked()
                    {
                        let ctx = ui.ctx().clone();
                        self.pick_demo(&ctx);
                    }
                });
            }
        });
    }

    /// Without an account, what is typed but not saved goes along too: saving
    /// it writes nothing to the disk.
    fn save_for_restart(&mut self) {
        if self.account_view.signed_out() {
            self.matches.save_typing();
        }
    }

    fn close_for_restart(&mut self, ctx: &egui::Context) {
        self.closing_for_restart = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn install_banner(&mut self, ui: &mut egui::Ui) {
        if !self.install.show {
            return;
        }
        let mut install = false;
        let mut later = false;
        egui::Frame::new()
            .fill(theme::CARD)
            .stroke(egui::Stroke::new(1.0, theme::LINE))
            .corner_radius(12)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    theme::logo(ui, 22.0);
                    ui.label(RichText::new("Install CS Clipper on this PC?").strong());
                    ui.label(
                        RichText::new("It moves out of Downloads and keeps updating itself.")
                            .color(MUTED),
                    );
                    ui.checkbox(&mut self.install.desktop, "Desktop shortcut");
                    ui.checkbox(&mut self.install.start_menu, "Start menu");
                    install = ui.add(theme::primary("Install")).clicked();
                    later = ui.button("Not now").clicked();
                });
                if let Some(p) = &mut self.install.problem {
                    p.show(ui);
                }
            });
        ui.add_space(10.0);
        if later {
            self.install.show = false;
            self.matches.remember(|a| a.install_hidden = true);
        }
        if install {
            self.install.problem = None;
            self.save_for_restart();
            let installed = std::env::current_exe()
                .map_err(anyhow::Error::from)
                .and_then(|exe| {
                    cs2_clipper::install::install(
                        &exe,
                        self.install.desktop,
                        self.install.start_menu,
                    )
                });
            match installed {
                Err(e) => {
                    self.install.problem = Some(Problem::new(
                        "Could not install CS Clipper.",
                        format!("{e:#}"),
                    ))
                }
                Ok(i) if !i.failed.is_empty() => self.install.problem = Some(shortcut_problem(&i)),
                Ok(i) => match super::handover::start(&i.exe, &self.matches.store) {
                    Ok(()) => self.close_for_restart(ui.ctx()),
                    Err(e) => {
                        self.install.problem = Some(Problem::new(
                            "CS Clipper is installed, but the new copy did not start. Open it from the shortcut.",
                            format!("{}: {e}", i.exe.display()),
                        ))
                    }
                },
            }
        }
    }

    fn update_banner(&mut self, ui: &mut egui::Ui) {
        use super::updater::Banner;
        let Some(banner) = self.updater.banner() else {
            return;
        };
        let ctx = ui.ctx().clone();
        let mut install = false;
        let mut restart = false;
        let mut close = false;
        egui::Frame::new()
            .fill(ACCENT.gamma_multiply(0.12))
            .stroke(egui::Stroke::new(1.0, ACCENT.gamma_multiply(0.4)))
            .corner_radius(10)
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icon::SPARKLE).color(ACCENT));
                    match banner {
                        Banner::Available(r) => {
                            ui.label(
                                RichText::new(format!("Version {} is out", r.version)).strong(),
                            );
                            ui.hyperlink_to("What's new", &r.page);
                        }
                        Banner::Installing => {
                            ui.spinner();
                            ui.label("Downloading the update…");
                        }
                        Banner::Installed => {
                            ui.label(RichText::new("Update installed").strong());
                            ui.label(
                                RichText::new("It starts the next time you open the app.")
                                    .color(MUTED),
                            );
                        }
                        Banner::Failed(e) => {
                            ui.label(RichText::new(format!("Update failed: {e}")).color(RED));
                        }
                        Banner::Note(n) => {
                            ui.label(n);
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button(icon::X).on_hover_text("Hide").clicked() {
                            close = true;
                        }
                        match banner {
                            Banner::Available(_)
                                if cs2_clipper::update::can_install()
                                    && ui.add(theme::primary("Update")).clicked() =>
                            {
                                install = true;
                            }
                            Banner::Installed
                                if ui.add(theme::primary("Restart now")).clicked() =>
                            {
                                restart = true;
                            }
                            _ => {}
                        }
                    });
                });
            });
        ui.add_space(10.0);
        if install {
            self.updater.install(&ctx);
        }
        if restart {
            self.save_for_restart();
            if self.updater.restart(&self.matches.store) {
                self.close_for_restart(&ctx);
            }
        }
        if close {
            self.updater.dismissed = true;
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        if let Some(r) = self.matches.take_rec_result() {
            self.status = Some(r);
            self.clips.loaded_from = None;
        }
        if self.matches.rec_busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                let line = self.matches.rec_progress.as_deref().unwrap_or("Starting…");
                ui.label(
                    RichText::new(format!("Recording: {line}"))
                        .small()
                        .color(MUTED),
                );
            });
            return;
        }
        ui.horizontal(|ui| match &self.status {
            Some((text, true)) => {
                ui.label(
                    RichText::new(format!("{}  {text}", icon::WARNING_CIRCLE))
                        .small()
                        .color(RED),
                );
            }
            Some((text, false)) => {
                ui.label(
                    RichText::new(format!("{}  {text}", icon::CHECK_CIRCLE))
                        .small()
                        .color(GREEN),
                );
            }
            None => {
                let settings = match &self.settings_path {
                    Some(p) => format!("Settings: {}", p.display()),
                    None => "Default settings".into(),
                };
                ui.label(RichText::new(settings).small().color(MUTED));
            }
        });
    }

    fn empty_state(&mut self, ui: &mut egui::Ui) {
        ui.with_layout(Layout::top_down(Align::Center), |ui| {
            ui.add_space((ui.available_height() * 0.22).max(20.0));
            ui.label(RichText::new(icon::FILM_STRIP).size(56.0).color(ACCENT));
            ui.add_space(8.0);
            ui.label(theme::head("Open a CS2 demo", 31.0));
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Drag a .dem, .dem.gz, .dem.zst or .dem.bz2 file onto this window, or pick one.",
                )
                .color(MUTED),
            );
            ui.add_space(18.0);
            let open = theme::primary(RichText::new("Choose a demo file").size(15.0))
                .min_size(egui::vec2(240.0, 40.0));
            if ui.add(open).clicked() {
                let ctx = ui.ctx().clone();
                self.pick_demo(&ctx);
            }
            ui.add_space(8.0);
            if ui
                .add(egui::Button::new("Get my matches from Steam").min_size(egui::vec2(240.0, 36.0)))
                .clicked()
            {
                self.view = View::Matches;
            }
            ui.add_space(28.0);
            ui.label(
                RichText::new(
                    "The app finds clutches, multikills and peeks, scores each one \
                     from 0 to 100 and ranks them in one list.",
                )
                .small()
                .color(MUTED),
            );
        });
    }

    fn filters(&mut self, ui: &mut egui::Ui) {
        let Some(demo) = &self.demo else { return };
        let mut new_player = self.player;
        let total_kills = demo.tl.kills.len();
        let players = demo.players.clone();

        theme::section(ui, "Player");
        ScrollArea::vertical()
            .id_salt("players")
            .max_height(ui.available_height() * 0.55)
            .show(ui, |ui| {
                if player_row(ui, self.player.is_none(), "Everyone", total_kills) {
                    new_player = None;
                }
                for (p, kills) in &players {
                    if player_row(ui, self.player == Some(p.slot), &p.name, *kills) {
                        new_player = Some(p.slot);
                    }
                }
            });
        if new_player != self.player {
            self.player = new_player;
            self.recompute();
        }

        theme::section(ui, "Highlights");
        let mut kinds_changed = false;
        for (kind, label) in FILTER_KINDS {
            let n = self.all_moments.iter().filter(|m| m.has_kind(kind)).count();
            let mut on = !self.hidden_kinds.contains(&kind);
            ui.horizontal(|ui| {
                if ui.checkbox(&mut on, label).changed() {
                    kinds_changed = true;
                }
                ui.label(RichText::new(n.to_string()).color(theme::kind_color(kind)));
            });
            if on {
                self.hidden_kinds.remove(&kind);
            } else {
                self.hidden_kinds.insert(kind);
            }
        }
        if ui
            .checkbox(&mut self.include_non_peeks, "Other kills")
            .on_hover_text("Single kills that are not a clutch, a multikill or a peek")
            .changed()
        {
            self.recompute();
        } else if kinds_changed {
            self.apply_kind_filter();
        }

        theme::section(ui, "Demo path on the PC that runs CS2");
        ui.add(
            egui::TextEdit::singleline(&mut self.pc_path)
                .desired_width(f32::INFINITY)
                .hint_text(r"C:\demos\match.dem"),
        );
        ui.label(
            RichText::new("The playdemo command in the recording plan uses this path.")
                .small()
                .color(MUTED),
        );

        theme::section(ui, "Settings");
        ui.horizontal(|ui| {
            if ui.button("Load clipper.toml…").clicked() {
                self.pick_settings();
            }
            if self.settings_path.is_some() && ui.button("Reset").clicked() {
                self.settings = Settings::default();
                self.settings_path = None;
                self.recompute();
            }
        });
    }

    fn moment_list(&mut self, ui: &mut egui::Ui) {
        ui.label(theme::head(format!("{} moments", self.moments.len()), 26.0));
        ui.horizontal_wrapped(|ui| {
            let n = self.marked.len();
            let record_button = if n > 0 {
                theme::primary(format!("{}  Record ({n})", icon::RECORD))
            } else {
                egui::Button::new(format!("{}  Record ({n})", icon::RECORD))
            };
            let record = ui
                .add_enabled(n > 0 && !self.matches.rec_busy(), record_button)
                .on_hover_text(
                    "Opens the demo in CS2, records the ticked moments and makes the videos",
                )
                .on_disabled_hover_text("Tick some moments first");
            if record.clicked()
                && let Some(plan) = self.plan_for(&self.marked_moments())
            {
                let ctx = ui.ctx().clone();
                self.matches.record(&ctx, &self.settings, vec![plan], false);
            }
            if ui
                .add_enabled(n > 0, egui::Button::new(format!("Save plan ({n})")))
                .on_disabled_hover_text("Tick some moments first")
                .clicked()
            {
                let m = self.marked_moments();
                self.save_plan(m);
            }
            if ui.button("Tick top 5").clicked() {
                self.marked = self.moments.iter().take(5).map(|m| m.rank).collect();
            }
            if n > 0 && ui.button("Clear").clicked() {
                self.marked.clear();
            }
        });
        ui.add_space(6.0);

        if self.moments.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Nothing to show").size(18.0));
                ui.label(
                    RichText::new("Pick another player or switch more highlights on.").color(MUTED),
                );
            });
            return;
        }

        let Some(demo) = &self.demo else { return };
        let tl = demo.tl.clone();
        let mut clicked = None;
        let mut toggled = None;
        ScrollArea::vertical()
            .id_salt("moments")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, m) in self.moments.iter().enumerate() {
                    let marked = self.marked.contains(&m.rank);
                    let (card, tick) = moment_card(ui, &tl, m, self.selected == Some(i), marked);
                    if card {
                        clicked = Some(i);
                    }
                    if tick {
                        toggled = Some(m.rank);
                    }
                    ui.add_space(6.0);
                }
            });
        if let Some(i) = clicked {
            self.selected = Some(i);
        }
        if let Some(rank) = toggled
            && !self.marked.remove(&rank)
        {
            self.marked.insert(rank);
        }
    }

    fn detail(&mut self, ui: &mut egui::Ui) {
        let Some(m) = self.selected.and_then(|i| self.moments.get(i)).cloned() else {
            ui.label(RichText::new("Pick a moment on the left.").color(MUTED));
            return;
        };
        let Some(demo) = &self.demo else { return };
        let tl = demo.tl.clone();
        let plan = self.plan_for(std::slice::from_ref(&m));
        let ctx = ui.ctx().clone();
        let mut copy: Option<(String, &'static str)> = None;
        let mut save = false;

        ScrollArea::vertical()
            .id_salt("detail")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    theme::score_badge(ui, m.score, egui::vec2(64.0, 52.0), 26.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(format!("#{}  {}", m.rank, m.attacker_name))
                                .size(19.0)
                                .strong(),
                        );
                        let secs = tl.seconds((m.end_tick - m.start_tick) as f32);
                        ui.label(
                            RichText::new(format!(
                                "Round {}  ·  ticks {} to {}  ·  {:.1} s",
                                m.round.map_or("?".into(), |r| r.to_string()),
                                m.start_tick,
                                m.end_tick,
                                secs
                            ))
                            .color(MUTED),
                        );
                    });
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (text, color) in kind_chips(&m) {
                        theme::chip(ui, &text, color);
                    }
                });
                if let Some(c) = &m.clutch {
                    let alone = tl.seconds(c.end_tick.saturating_sub(c.start_tick) as f32);
                    ui.label(
                        RichText::new(format!(
                            "Last one alive against {} for {:.0} s, {} kill{}, round {}",
                            c.opponents,
                            alone,
                            c.kills,
                            if c.kills == 1 { "" } else { "s" },
                            if c.won { "won" } else { "lost" }
                        ))
                        .color(MUTED),
                    );
                }
                if m.has_kind(HighlightKind::MultiKill) {
                    ui.label(
                        RichText::new(format!(
                            "{} kills: the best kill plus up to {:.0} points for each extra one, \
                             the full amount when they come fast",
                            m.kills.len(),
                            self.settings.detect.multikill_bonus
                        ))
                        .small()
                        .color(MUTED),
                    );
                }

                for k in &m.kills {
                    ui.add_space(8.0);
                    kill_block(ui, &tl, k, &self.settings);
                }

                if let Some(plan) = &plan
                    && let Some(clip) = plan.clips.first()
                {
                    ui.add_space(6.0);
                    ui.separator();
                    theme::section(ui, "Recording plan");
                    let d = &self.settings.detect;
                    ui.label(
                        RichText::new(format!(
                            "The victim's view is added for good shots only: a score of {:.0} \
                             or more, or a {} kill.",
                            d.victim_pov_min_score,
                            d.victim_pov_tags.join(" / ")
                        ))
                        .small()
                        .color(MUTED),
                    );
                    if let Some(c) = recording_block(ui, &plan.load_console, clip) {
                        copy = Some(c);
                    }
                    ui.add_space(8.0);
                    if ui.button("Save this moment as plan.json…").clicked() {
                        save = true;
                    }
                }
            });

        if let Some((text, what)) = copy {
            self.copy(&ctx, text, what);
        }
        if save {
            self.save_plan(vec![m]);
        }
    }
}

impl eframe::App for ClipperApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.display().to_string())
}

fn player_row(ui: &mut egui::Ui, selected: bool, name: &str, kills: usize) -> bool {
    let w = ui.available_width();
    ui.add(
        egui::Button::selectable(selected, name)
            .truncate()
            .right_text(RichText::new(kills.to_string()).color(MUTED))
            .min_size(egui::vec2(w, 26.0)),
    )
    .clicked()
}

/// One row in the moment list. Returns (card clicked, tick box toggled).
fn moment_card(
    ui: &mut egui::Ui,
    tl: &Timeline,
    m: &Moment,
    selected: bool,
    marked: bool,
) -> (bool, bool) {
    let id = ui.scope_id().with(("card", m.rank));
    let hovered = ui.ctx().read_response(id).is_some_and(|r| r.hovered());
    let mut toggled = false;
    let resp = ui
        .scope_builder(
            UiBuilder::new()
                .scope_id(id)
                .sense(Sense::click())
                .accessibility_label(format!("Moment {}", m.rank)),
            |ui| {
                theme::card_frame(selected, hovered).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        theme::score_badge(ui, m.score, egui::vec2(52.0, 44.0), 20.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("#{}", m.rank)).color(MUTED));
                                ui.label(RichText::new(&m.attacker_name).strong());
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let mut on = marked;
                                    if ui
                                        .checkbox(&mut on, "")
                                        .on_hover_text("Include in the saved plan")
                                        .changed()
                                    {
                                        toggled = true;
                                    }
                                    if let Some(r) = m.round {
                                        ui.label(RichText::new(format!("R{r}")).color(MUTED));
                                    }
                                });
                            });
                            let victims: Vec<&str> = m
                                .kills
                                .iter()
                                .map(|k| tl.player(k.victim).map_or("?", |p| p.name.as_str()))
                                .collect();
                            let mut weapons: Vec<&str> = Vec::new();
                            for k in &m.kills {
                                if !weapons.contains(&k.weapon.as_str()) {
                                    weapons.push(&k.weapon);
                                }
                            }
                            let line = if victims.is_empty() {
                                "no kills".to_string()
                            } else {
                                format!("{}  ·  {}", weapons.join(", "), victims.join(", "))
                            };
                            ui.label(RichText::new(line).color(MUTED));
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let kinds = kind_chips(m);
                                for (text, color) in &kinds {
                                    theme::chip(ui, text, *color);
                                }
                                let mut tags: Vec<&str> = Vec::new();
                                for k in &m.kills {
                                    for t in &k.tags {
                                        if !tags.contains(&t.as_str()) {
                                            tags.push(t);
                                        }
                                    }
                                }
                                for t in tags {
                                    if !kinds.iter().any(|(k, _)| k == t) {
                                        theme::chip(ui, t, theme::tag_color(t));
                                    }
                                }
                            });
                        });
                    });
                });
            },
        )
        .response;
    (resp.clicked() && !toggled, toggled)
}

/// Badges for a moment's kinds, worded like its title ("1v3 clutch", "2K", "peek").
fn kind_chips(m: &Moment) -> Vec<(String, egui::Color32)> {
    m.kinds
        .iter()
        .filter(|&&k| k != HighlightKind::Kill)
        .zip(m.title.split(" · "))
        .map(|(&k, text)| (text.to_string(), theme::kind_color(k)))
        .collect()
}

fn kill_block(ui: &mut egui::Ui, tl: &Timeline, k: &KillAnalysis, settings: &Settings) {
    let victim = tl.player(k.victim).map_or("?", |p| p.name.as_str());
    egui::Frame::new()
        .fill(CARD)
        .stroke(egui::Stroke::new(1.0, LINE))
        .corner_radius(10)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Killed {victim}")).strong());
                ui.label(RichText::new(&k.weapon).color(MUTED));
                if k.headshot {
                    theme::chip(ui, "HS", ACCENT);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{:.1}", k.score))
                            .strong()
                            .color(theme::score_color(k.score)),
                    );
                    ui.label(
                        RichText::new(format!("tick {}", k.tick))
                            .small()
                            .color(MUTED),
                    );
                });
            });
            ui.add_space(4.0);
            let w = &settings.detect.weights;
            let sum = (w.movement + w.reaction + w.aim + w.finish).max(f32::EPSILON);
            theme::meter(ui, "Movement", k.breakdown.movement, w.movement / sum);
            theme::meter(ui, "Reaction", k.breakdown.reaction, w.reaction / sum);
            theme::meter(ui, "Aim", k.breakdown.aim, w.aim / sum);
            theme::meter(ui, "Finish", k.breakdown.finish, w.finish / sum);
            ui.add_space(6.0);

            let ms = |v: Option<f32>| v.map_or("n/a".to_string(), |x| format!("{x:.0} ms"));
            let deg = |v: Option<f32>| v.map_or("n/a".to_string(), |x| format!("{x:.1}°"));
            let reaction = match (k.reaction_ms, k.prefire) {
                (_, true) => "pre-fired".to_string(),
                (Some(x), _) if !k.reaction_trusted => format!("{x:.0} ms (too fast to trust)"),
                (v, _) => ms(v),
            };
            egui::Grid::new(("stats", k.tick, k.victim))
                .num_columns(4)
                .spacing([14.0, 4.0])
                .show(ui, |ui| {
                    stat(ui, "Top speed", &format!("{:.0} u/s", k.peak_speed));
                    stat(ui, "Speed at shot", &format!("{:.0} u/s", k.shot_speed));
                    ui.end_row();
                    stat(ui, "Stop", &ms(k.stop_ms));
                    stat(ui, "Travel", &format!("{:.0} units", k.travel));
                    ui.end_row();
                    stat(ui, "Reaction", &reaction);
                    stat(ui, "Shots", &k.shots.to_string());
                    ui.end_row();
                    stat(ui, "Crosshair off", &deg(k.aim_error_deg));
                    stat(ui, "Flick", &deg(k.flick_deg));
                    ui.end_row();
                });
            if !k.tags.is_empty() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for t in &k.tags {
                        theme::chip(ui, t, theme::tag_color(t));
                    }
                });
            }
        });
}

fn stat(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.label(RichText::new(label).color(MUTED));
    ui.label(RichText::new(value).strong());
}

/// Console commands and ffmpeg lines for one clip. Returns text to copy.
fn recording_block(
    ui: &mut egui::Ui,
    load: &[String],
    clip: &ClipPlan,
) -> Option<(String, &'static str)> {
    let mut copy = None;
    if code_box(ui, "Load the demo", &load.join("\n")) {
        copy = Some((load.join("\n"), "the load command"));
    }
    for pov in &clip.povs {
        let role = match pov.role {
            PovRole::Killer => ("Killer POV", GREEN),
            PovRole::Victim => ("Victim POV", RED),
        };
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            theme::chip(ui, role.0, role.1);
            ui.label(RichText::new(&pov.name).strong());
            ui.label(
                RichText::new(format!("{:.1} s  ·  {}", pov.seconds, pov.file))
                    .small()
                    .color(MUTED),
            );
        });
        let text = pov.console.join("\n");
        if code_box(ui, "Console", &text) {
            copy = Some((text, "the console commands"));
        }
    }
    ui.add_space(6.0);
    if let Some(sbs) = &clip.ffmpeg_side_by_side
        && code_box(ui, "ffmpeg: side by side", sbs)
    {
        copy = Some((sbs.clone(), "the ffmpeg command"));
    }
    if code_box(ui, "ffmpeg: one after another", &clip.ffmpeg_sequence) {
        copy = Some((clip.ffmpeg_sequence.clone(), "the ffmpeg command"));
    }
    copy
}

/// Read-only code block with a Copy button. Returns true when Copy was pressed.
fn code_box(ui: &mut egui::Ui, title: &str, text: &str) -> bool {
    let mut pressed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).small().color(MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            pressed = ui.small_button("Copy").clicked();
        });
    });
    egui::Frame::new()
        .fill(theme::BG)
        .stroke(egui::Stroke::new(1.0, LINE))
        .corner_radius(6)
        .inner_margin(8)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(text).monospace()).wrap());
        });
    pressed
}

#[cfg(test)]
mod account_tests;
#[cfg(test)]
mod tests;
