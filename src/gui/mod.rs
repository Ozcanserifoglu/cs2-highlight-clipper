//! The desktop app.
//!
//! `cs2clip [demo] [--config clipper.toml]`

mod account;
mod app;
mod clips;
mod editor;
mod handover;
mod matches;
mod overlay;
mod theme;
mod updater;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use cs2_clipper::config::Settings;
use eframe::egui;

/// What the app was started with.
pub struct Start {
    pub demo: Option<PathBuf>,
    pub config: Option<PathBuf>,
    /// The copy of the app before this one sends its details.
    pub handover: bool,
}

impl Start {
    /// `Some` when the arguments ask for the app: nothing, a demo file,
    /// `--config <file>`, or `--gui`. `None` means the command line.
    pub fn from_args(args: &[OsString], commands: &[String]) -> Option<Start> {
        let mut start = Start {
            demo: None,
            config: None,
            handover: false,
        };
        let mut it = args.iter();
        while let Some(a) = it.next() {
            let s = a.to_string_lossy();
            match s.as_ref() {
                "--gui" => {}
                handover::FLAG => start.handover = true,
                "--config" => start.config = Some(PathBuf::from(it.next()?)),
                _ if s.starts_with('-') => return None,
                _ if commands.iter().any(|c| *c == s) => return None,
                _ if start.demo.is_none() => start.demo = Some(PathBuf::from(a)),
                _ => return None,
            }
        }
        Some(start)
    }
}

pub fn run(start: Start) -> ExitCode {
    // A clipper.toml next to the program or in the working folder is picked up on its own.
    let config = start.config.or_else(|| {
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
    if let Ok(exe) = std::env::current_exe() {
        cs2_clipper::update::clean_up(&exe);
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("CS Clipper")
            .with_app_id("cs2clip")
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([980.0, 600.0])
            .with_drag_and_drop(true)
            .with_icon(egui::IconData {
                rgba: theme::logo_pixels(64),
                width: 64,
                height: 64,
            }),
        ..Default::default()
    };
    let demo = start.demo;
    let mut app = app::ClipperApp::new(settings, settings_path);
    if start.handover {
        handover::take(std::io::stdin(), &app.matches.store);
    }
    let result = eframe::run_native(
        "cs2clip",
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            if let Some(e) = settings_error {
                app.status = Some((e, true));
            }
            app.install.show = cfg!(windows)
                && !app.matches.store.load().is_ok_and(|a| a.install_hidden)
                && std::env::current_exe().is_ok_and(|e| !cs2_clipper::install::is_installed(&e));
            if let Some(d) = demo {
                app.open(d, &cc.egui_ctx);
            }
            if cs2_clipper::update::checks_enabled() {
                app.updater.start_check(&cc.egui_ctx);
            }
            Ok(Box::new(app))
        }),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(args: &[&str]) -> Option<Start> {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        Start::from_args(&args, &["analyze".into(), "fetch".into(), "help".into()])
    }

    #[test]
    fn handover_flag_opens_the_app() {
        assert!(start(&["--handover"]).unwrap().handover);
        assert!(!start(&[]).unwrap().handover);
    }

    #[test]
    fn tells_the_app_from_the_command_line() {
        assert!(start(&[]).is_some());
        assert_eq!(
            start(&["match.dem"]).unwrap().demo,
            Some(PathBuf::from("match.dem"))
        );
        let s = start(&["--config", "c.toml", "m.dem"]).unwrap();
        assert_eq!(s.config, Some(PathBuf::from("c.toml")));
        assert!(start(&["--gui"]).is_some());
        assert!(start(&["analyze", "m.dem"]).is_none());
        assert!(start(&["fetch"]).is_none());
        assert!(start(&["--help"]).is_none());
        assert!(start(&["--version"]).is_none());
        assert!(start(&["--config", "c.toml", "analyze", "m.dem"]).is_none());
        assert!(start(&["a.dem", "b.dem"]).is_none());
        assert!(start(&["--config"]).is_none());
    }
}
