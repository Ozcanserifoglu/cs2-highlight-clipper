//! Checking for a newer cs2clip and installing it, in the background.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui;

use cs2_clipper::fetch::net::UreqHttp;
use cs2_clipper::update::{self, Check, Release};

enum State {
    Idle,
    Checking(Receiver<Check>),
    Available(Release),
    Installing(Receiver<Result<PathBuf, String>>),
    Installed(PathBuf),
    Failed(String),
}

pub struct Updater {
    state: State,
    /// The user closed the banner.
    pub dismissed: bool,
}

impl Default for Updater {
    fn default() -> Self {
        Updater {
            state: State::Idle,
            dismissed: false,
        }
    }
}

/// What the banner should show.
pub enum Banner<'a> {
    Available(&'a Release),
    Installing,
    Installed,
    Failed(&'a str),
}

impl Updater {
    pub fn start_check(&mut self, ctx: &egui::Context) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = update::check(
                &UreqHttp::default(),
                update::repo_slug(),
                update::current_version(),
            );
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        self.state = State::Checking(rx);
    }

    pub fn install(&mut self, ctx: &egui::Context) {
        let State::Available(r) = &self.state else {
            return;
        };
        let r = r.clone();
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = update::update_running_program(&UreqHttp::default(), &r)
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        self.state = State::Installing(rx);
    }

    /// Start the new program and close this one.
    pub fn restart(&self, ctx: &egui::Context) {
        if let State::Installed(exe) = &self.state
            && std::process::Command::new(exe).spawn().is_ok()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    pub fn poll(&mut self) {
        match &self.state {
            State::Checking(rx) => {
                if let Ok(c) = rx.try_recv() {
                    // No network, a private repository or GitHub's rate limit
                    // are not worth bothering anyone about.
                    self.state = match c {
                        Check::Newer(r) => State::Available(r),
                        _ => State::Idle,
                    };
                }
            }
            State::Installing(rx) => {
                if let Ok(r) = rx.try_recv() {
                    self.state = match r {
                        Ok(exe) => State::Installed(exe),
                        Err(e) => State::Failed(e),
                    };
                }
            }
            _ => {}
        }
    }

    pub fn banner(&self) -> Option<Banner<'_>> {
        if self.dismissed {
            return None;
        }
        match &self.state {
            State::Available(r) => Some(Banner::Available(r)),
            State::Installing(_) => Some(Banner::Installing),
            State::Installed(_) => Some(Banner::Installed),
            State::Failed(e) => Some(Banner::Failed(e)),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn set_available(&mut self, r: Release) {
        self.state = State::Available(r);
    }
}
