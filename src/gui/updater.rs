//! Checking for a newer cs2clip and installing it, in the background.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui;

use cs2_clipper::fetch::AccountStore;
use cs2_clipper::fetch::net::UreqHttp;
use cs2_clipper::update::{self, Check, Release};

use super::handover;

enum State {
    Idle,
    Checking(Receiver<Check>),
    Available(Release),
    Installing(Receiver<Result<PathBuf, String>>),
    Installed(PathBuf),
    Failed(String),
    /// The answer to a check the player asked for.
    Note(String),
}

pub struct Updater {
    state: State,
    /// The user closed the banner.
    pub dismissed: bool,
    /// The player pressed Check for updates, so say how it went even when
    /// there is nothing new.
    manual: bool,
}

impl Default for Updater {
    fn default() -> Self {
        Updater {
            state: State::Idle,
            dismissed: false,
            manual: false,
        }
    }
}

/// What the banner should show.
pub enum Banner<'a> {
    Available(&'a Release),
    Installing,
    Installed,
    Failed(&'a str),
    Note(&'a str),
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

    /// A check the player asked for: shows a line even when nothing is new.
    pub fn check_now(&mut self, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        self.manual = true;
        self.dismissed = false;
        self.start_check(ctx);
    }

    /// Checking or downloading right now.
    pub fn busy(&self) -> bool {
        matches!(self.state, State::Checking(_) | State::Installing(_))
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

    /// Start the new program with the details in `store`. True when this one
    /// can close.
    pub fn restart(&self, store: &AccountStore) -> bool {
        matches!(&self.state, State::Installed(exe) if handover::start(exe, store).is_ok())
    }

    pub fn poll(&mut self) {
        match &self.state {
            State::Checking(rx) => {
                if let Ok(c) = rx.try_recv() {
                    // No network, a private repository or GitHub's rate limit
                    // are not worth bothering anyone about.
                    let manual = std::mem::take(&mut self.manual);
                    self.state = match c {
                        Check::Newer(r) => State::Available(r),
                        _ if !manual => State::Idle,
                        Check::UpToDate | Check::NoReleases => State::Note(format!(
                            "You have the latest version, {}.",
                            env!("CARGO_PKG_VERSION")
                        )),
                        Check::RateLimited => State::Note(
                            "GitHub asked to wait before checking again. Try in an hour.".into(),
                        ),
                        Check::Failed(e) => {
                            State::Note(format!("Could not check for updates: {e}"))
                        }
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
            State::Note(n) => Some(Banner::Note(n)),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn set_available(&mut self, r: Release) {
        self.state = State::Available(r);
    }
}
