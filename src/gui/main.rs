//! cs2clip-gui: desktop app for cs2clip.
//!
//! `cs2clip-gui [demo] [--config clipper.toml]`

// No console window next to the app on Windows release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod matches;
mod theme;

use std::path::PathBuf;

use cs2_clipper::config::Settings;
use eframe::egui;

fn main() -> eframe::Result {
    let mut demo: Option<PathBuf> = None;
    let mut config: Option<PathBuf> = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(a) = args.next() {
        if a == "--config" {
            config = args.next().map(PathBuf::from);
        } else {
            demo = Some(PathBuf::from(a));
        }
    }
    // A clipper.toml next to the program or in the working folder is picked up on its own.
    let config = config.or_else(|| {
        let beside = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|d| d.join("clipper.toml")));
        [beside, Some(PathBuf::from("clipper.toml"))]
            .into_iter()
            .flatten()
            .find(|p| p.is_file())
    });
    let (settings, settings_path, settings_error) = match &config {
        Some(p) => match Settings::load(p) {
            Ok(s) => (s, Some(p.clone()), None),
            Err(e) => (Settings::default(), None, Some(format!("{e:#}"))),
        },
        None => (Settings::default(), None, None),
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("cs2clip")
            .with_app_id("cs2clip")
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([980.0, 600.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "cs2clip",
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            let mut app = app::ClipperApp::new(settings, settings_path);
            if let Some(e) = settings_error {
                app.status = Some((e, true));
            }
            if let Some(d) = demo {
                app.open(d, &cc.egui_ctx);
            }
            Ok(Box::new(app))
        }),
    )
}
