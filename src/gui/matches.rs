//! The "My matches" screen: Steam details, the check for new matches, the
//! watched folder and the list of fetched demos.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Layout, RichText, ScrollArea};

use cs2_clipper::best::{self, Candidate};
use cs2_clipper::capture::Hud;
use cs2_clipper::config::Settings;
use cs2_clipper::fetch::account::steam_relay;
use cs2_clipper::fetch::gc::SavedReply;
use cs2_clipper::fetch::net::UreqHttp;
use cs2_clipper::fetch::steam_login;
use cs2_clipper::fetch::steamgc::InAppGc;
use cs2_clipper::fetch::sync::{Ctx, check_steam, fetch_demos, import_file};
use cs2_clipper::fetch::sync::{outdated, refresh_analyses};
use cs2_clipper::fetch::watch::FolderWatcher;
use cs2_clipper::fetch::{
    Account, AccountStore, Entry, Event, Library, Outcome, Source, Status, Step, app_dir,
};
use cs2_clipper::install::{self, Place};
use cs2_clipper::plan::RecordingPlan;
use cs2_clipper::record::record_and_finish;
use cs2_clipper::tools::find_or_fetch;
use cs2_clipper::{auto, cs2};

use super::account::AccountView;
use super::theme::{self, ACCENT, BLUE, GREEN, MUTED, RED, icon};

/// Run `work` on its own thread. Progress lines and the result come back
/// through the returned job.
fn spawn<F>(home: &Path, ctx: &egui::Context, work: F) -> Job
where
    F: FnOnce(&Path, &mut dyn FnMut(&str), &mut dyn FnMut(Event)) -> Result<String, String>
        + Send
        + 'static,
{
    let (tx, rx) = channel();
    let home = home.to_path_buf();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let log_tx = tx.clone();
        let log_ctx = ctx.clone();
        let mut log = move |l: &str| {
            let _ = log_tx.send(JobMsg::Log(l.to_string()));
            log_ctx.request_repaint();
        };
        let on_tx = tx.clone();
        let on_ctx = ctx.clone();
        let mut on = move |e: Event| {
            let _ = on_tx.send(match e {
                Event::Library => JobMsg::Library,
                Event::Step { key, step } => JobMsg::Step(key.to_string(), step),
            });
            on_ctx.request_repaint();
        };
        let result = work(&home, &mut log, &mut on);
        let _ = tx.send(JobMsg::Done(result));
        ctx.request_repaint();
    });
    Job { rx }
}

fn fields(a: &Account) -> serde_json::Map<String, serde_json::Value> {
    match serde_json::to_value(a) {
        Ok(serde_json::Value::Object(m)) => m,
        _ => Default::default(),
    }
}

/// `now`, with what it does not have taken from `mine`.
fn with_missing(now: &Account, mine: &Account) -> Account {
    let (empty, mut all) = (fields(&Account::default()), fields(now));
    for (name, value) in fields(mine) {
        if all.get(&name) == empty.get(&name) {
            all.insert(name, value);
        }
    }
    serde_json::from_value(all.into()).unwrap_or_else(|_| now.clone())
}

/// `now`, with every field that is typed in `form` but not in `saved` yet.
fn with_typing(form: &Account, saved: &Account, now: &Account) -> Account {
    let (form_fields, saved, mut all) = (fields(form), fields(saved), fields(now));
    for (name, typed) in form_fields {
        if saved.get(&name) != Some(&typed) {
            all.insert(name, typed);
        }
    }
    serde_json::from_value(all.into()).unwrap_or_else(|_| form.clone())
}

/// How often the app looks whether the player is away.
const AUTO_EVERY: Duration = Duration::from_secs(30);

/// The player's own match history on Steam, on the Competitive tab. It goes
/// further back than the 8 matches Steam gives the app.
const STEAM_HISTORY: &str =
    "https://steamcommunity.com/my/gcpd/730?tab=matchhistorycompetitivepermap";

/// How often the watched folder is read.
const POLL_EVERY: Duration = Duration::from_secs(3);

enum JobMsg {
    Log(String),
    /// The library on disk has something new to show.
    Library,
    /// How far the demo of the match with this key is.
    Step(String, Step),
    Done(Result<String, String>),
}

struct Job {
    rx: Receiver<JobMsg>,
}

pub struct MatchesView {
    pub home: PathBuf,
    /// Where the player's details are kept.
    pub store: AccountStore,
    loaded: bool,
    /// What the form shows; saved before every check.
    pub account: Account,
    saved: Account,
    pub library: Library,
    job: Option<Job>,
    /// Recording runs on its own, so its errors stay out of the
    /// library and the library can keep working meanwhile.
    rec_job: Option<Job>,
    /// Last line from the recording, while it runs.
    pub rec_progress: Option<String>,
    /// How the last recording or setup check ended. Shown in the Recording box.
    pub rec_message: Option<(String, bool)>,
    /// The same, once, for the status bar. The app takes it.
    rec_result: Option<(String, bool)>,
    /// Whether the running job is a recording (true) or the setup check, whose
    /// answer stays in the Recording box.
    rec_announce: bool,
    /// Stops the running clip making when the player comes back.
    rec_cancel: Option<Arc<AtomicBool>>,
    /// Whether matches an older version read have been looked for.
    refreshed: bool,
    /// Next look at whether the player is away.
    next_auto_check: Option<Instant>,
    /// Whether the desktop and Start menu shortcuts exist, once Windows has
    /// said (it takes a moment, so it is asked on a thread).
    shortcuts: Arc<Mutex<Option<(bool, bool)>>>,
    /// Latest progress lines, newest last.
    pub log: VecDeque<String>,
    pub watching: bool,
    watcher: Option<FolderWatcher>,
    next_poll: Option<Instant>,
    queue: VecDeque<PathBuf>,
    /// Listed matches whose demo the player asked for, by library key.
    pub wanted: Vec<String>,
    /// The one being downloaded now, and how far it is.
    pub getting: Option<(String, Step)>,
    /// The running job asks Steam for matches.
    checking: bool,
    pub message: Option<(String, bool)>,
    /// Best moments across the library, worked out when it loads.
    pub best: BestView,
}

/// What the "Your best" card shows.
#[derive(Default)]
pub struct BestView {
    pub picks: Vec<Candidate>,
    pub usual: Option<f32>,
    pub total: usize,
}

/// How many moments the "Your best" card lists and the montage takes.
pub const BEST_N: usize = 5;

impl Default for MatchesView {
    fn default() -> Self {
        // Tests must not read this PC's own details.
        let home = if cfg!(test) {
            std::env::temp_dir().join("cs2clip-no-such-folder")
        } else {
            app_dir()
        };
        MatchesView {
            store: AccountStore::open(&home),
            home,
            loaded: false,
            account: Account::default(),
            saved: Account::default(),
            library: Library::default(),
            job: None,
            rec_job: None,
            rec_progress: None,
            rec_message: None,
            rec_result: None,
            rec_announce: false,
            rec_cancel: None,
            refreshed: false,
            next_auto_check: None,
            shortcuts: Arc::new(Mutex::new(None)),
            log: VecDeque::new(),
            watching: false,
            watcher: None,
            next_poll: None,
            queue: VecDeque::new(),
            wanted: Vec::new(),
            getting: None,
            checking: false,
            message: None,
            best: BestView::default(),
        }
    }
}

impl MatchesView {
    /// A view on the app folder `home`, read right away.
    #[cfg(test)]
    pub fn new(home: PathBuf) -> Self {
        let mut v = MatchesView {
            store: AccountStore::open(&home),
            home,
            ..Default::default()
        };
        v.load();
        v
    }

    fn load(&mut self) {
        self.loaded = true;
        // Tests must not depend on this PC's desktop.
        if cfg!(test) {
            *self.shortcuts.lock().unwrap() = Some((false, false));
        } else if cfg!(windows) {
            let slot = self.shortcuts.clone();
            std::thread::spawn(move || {
                let found = (
                    install::has_shortcut(Place::Desktop),
                    install::has_shortcut(Place::StartMenu),
                );
                *slot.lock().unwrap() = Some(found);
            });
        }
        match self.store.load() {
            Ok(a) => {
                self.account = a.clone();
                self.saved = a;
            }
            Err(e) => self.message = Some((format!("{e:#}"), true)),
        }
        self.reload_library();
    }

    fn reload_library(&mut self) {
        match Library::load(&self.home) {
            Ok(l) => self.library = l,
            Err(e) => self.message = Some((format!("{e:#}"), true)),
        }
        let (all, _) = best::collect(&self.library);
        let scores: Vec<f32> = all.iter().map(|c| c.moment.score).collect();
        self.best = BestView {
            picks: best::pick(&all, BEST_N, None, &[]),
            usual: best::usual_level(&scores),
            total: all.len(),
        };
    }

    /// Record `plans` on a background thread, then make the videos.
    pub fn record(
        &mut self,
        ctx: &egui::Context,
        settings: &Settings,
        plans: Vec<RecordingPlan>,
        montage: bool,
    ) {
        if self.rec_busy() || !self.save_account() {
            return;
        }
        let a = self.account.clone();
        let settings = a.recording_settings(settings);
        self.start_rec(ctx, true, move |home, log| {
            // Each recording gets its own folder, so My clips can tell runs
            // apart and a new run never replaces an older one's list.
            let demo = plans.first().map(|p| p.demo.as_str()).unwrap_or("clips");
            let out = cs2_clipper::clips::run_folder(
                &a.clips_dir(home),
                demo,
                std::time::SystemTime::now(),
            );
            record_and_finish(
                &plans,
                montage,
                &out,
                a.cs2_console_addr(),
                &settings,
                home,
                None,
                log,
            )
            .map(|made| made.sentence())
            .map_err(|e| format!("{e:#}"))
        });
    }

    /// Start making clips when the player is away, stop when they are back.
    fn auto_tick(&mut self, ctx: &egui::Context, settings: &Settings) {
        if !self.saved.auto_clips {
            return;
        }
        ctx.request_repaint_after(AUTO_EVERY);
        if let Some(c) = &self.rec_cancel {
            if self.rec_busy() && auto::player_is_back(auto::idle_seconds()) {
                c.store(true, Ordering::Relaxed);
            }
            return;
        }
        if self.rec_busy() || self.next_auto_check.is_some_and(|t| Instant::now() < t) {
            return;
        }
        self.next_auto_check = Some(Instant::now() + AUTO_EVERY);
        let idle = auto::idle_seconds();
        if !auto::should_start(idle, cs2::is_running(), &settings.auto)
            || auto::pending(&self.library, &settings.auto).is_empty()
        {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let settings = settings.clone();
        let store = self.store.clone();
        self.start_rec(ctx, true, move |home, log| {
            auto::run(home, &store, &settings, flag, log).map_err(|e| format!("{e:#}"))
        });
        self.rec_cancel = Some(cancel);
    }

    /// Plan and record a montage of the best moments in the library.
    fn record_best(&mut self, ctx: &egui::Context, settings: &Settings) {
        if self.rec_busy() || !self.save_account() {
            return;
        }
        let picks = self.best.picks.clone();
        let a = self.account.clone();
        let settings = a.recording_settings(settings);
        self.start_rec(ctx, true, move |home, log| {
            log("Reading the demos for the montage");
            let m = best::montage(&picks, &settings).map_err(|e| format!("{e:#}"))?;
            let out = cs2_clipper::clips::run_folder(
                &a.clips_dir(home),
                "best",
                std::time::SystemTime::now(),
            );
            record_and_finish(
                &m.plans,
                true,
                &out,
                a.cs2_console_addr(),
                &settings,
                home,
                None,
                log,
            )
            .map(|made| made.sentence())
            .map_err(|e| format!("{e:#}"))
        });
    }

    /// Make sure ffmpeg is here, fetching it if needed, without touching CS2.
    fn check_setup(&mut self, ctx: &egui::Context, settings: &Settings) {
        if self.rec_busy() || !self.save_account() {
            return;
        }
        let ffmpeg = settings.finish.ffmpeg.clone();
        let need = settings.capture.needs_filter();
        self.start_rec(ctx, false, move |home, log| {
            find_or_fetch(home, &ffmpeg, need, &UreqHttp::default(), log)
                .map(|_| {
                    "Ready to record. Close CS2 before you press Record; the app opens it"
                        .to_string()
                })
                .map_err(|e| format!("{e:#}"))
        });
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn rec_busy(&self) -> bool {
        self.rec_job.is_some()
    }

    /// How the last recording ended, once. For the status bar.
    pub fn take_rec_result(&mut self) -> Option<(String, bool)> {
        self.rec_result.take()
    }

    /// Like [`Self::start`], for recording and the setup check.
    pub fn start_rec<F>(&mut self, ctx: &egui::Context, announce: bool, work: F)
    where
        F: FnOnce(&Path, &mut dyn FnMut(&str)) -> Result<String, String> + Send + 'static,
    {
        self.rec_announce = announce;
        self.rec_cancel = None;
        self.rec_job = Some(spawn(&self.home, ctx, move |home, log, _| work(home, log)));
        self.rec_message = None;
        self.rec_progress = None;
    }

    fn save_account(&mut self) -> bool {
        // Only what was typed: the command line can have saved something or
        // taken in newer settings since the form was read.
        let (form, saved) = (&self.account, &self.saved);
        match self
            .store
            .update(|now| *now = with_typing(form, saved, now))
        {
            Ok(a) => {
                self.account = a.clone();
                self.saved = a;
                true
            }
            Err(e) => {
                self.message = Some((format!("Could not save: {e:#}"), true));
                false
            }
        }
    }

    /// Save what is typed in the form, if anything is.
    pub fn save_typing(&mut self) {
        if self.account != self.saved {
            self.save_account();
        }
    }

    /// Read the details again after they changed somewhere else. With
    /// `typing_stays`, what is typed in the form but not saved is left alone.
    pub fn refresh_account(&mut self, typing_stays: bool) {
        match self.store.load() {
            Ok(now) => {
                self.account = if typing_stays {
                    with_typing(&self.account, &self.saved, &now)
                } else {
                    now.clone()
                };
                self.saved = now;
            }
            Err(e) => self.message = Some((format!("{e:#}"), true)),
        }
    }

    /// Signed in on the command line while the app held details in memory:
    /// they go to the account wherever it has nothing.
    pub fn adopt_account(&mut self) {
        let mine = self.account.clone();
        self.refresh_account(false);
        self.account = with_missing(&self.account, &mine);
        self.save_typing();
    }

    /// Keep an answer the player gave, apart from what is typed in the form.
    pub fn remember(&mut self, f: impl Fn(&mut Account)) {
        f(&mut self.account);
        f(&mut self.saved);
        if let Err(e) = self.store.update(f) {
            self.message = Some((format!("Could not save: {e:#}"), true));
        }
    }

    /// Keep what was picked on the Overlay page for the next recordings.
    pub fn save_overlay(&mut self, o: cs2_clipper::overlay::Overlay) {
        self.account.overlay = Some(o);
        self.save_account();
    }

    fn push_log(&mut self, line: String) {
        self.log.push_back(line);
        while self.log.len() > 6 {
            self.log.pop_front();
        }
    }

    /// Run `work` on a thread, with progress lines coming back here.
    fn start<F>(&mut self, ctx: &egui::Context, work: F)
    where
        F: FnOnce(&Path, &mut dyn FnMut(&str), &mut dyn FnMut(Event)) -> Result<String, String>
            + Send
            + 'static,
    {
        self.job = Some(spawn(&self.home, ctx, work));
        self.message = None;
    }

    /// Steam's OpenID sign in in the browser; saves the SteamID64 it gives.
    fn steam_sign_in(&mut self, ctx: &egui::Context) {
        if self.busy() || !self.save_account() {
            return;
        }
        let store = self.store.clone();
        self.start(ctx, move |_, log, _| {
            log("Waiting for the Steam sign in in your browser");
            let id = steam_login::sign_in(
                &UreqHttp::default(),
                &mut |url| steam_login::open_browser(url),
                Duration::from_secs(300),
            )
            .map_err(|e| format!("{e:#}"))?;
            store
                .update(|a| a.steamid = id.to_string())
                .map_err(|e| format!("{e:#}"))?;
            Ok(format!("Signed in through Steam as {id}"))
        });
    }

    pub fn check_steam(&mut self, ctx: &egui::Context, settings: &Settings) {
        if self.busy() || !self.save_account() {
            return;
        }
        let settings = settings.clone();
        let store = self.store.clone();
        self.checking = true;
        self.start(ctx, move |home, log, on| {
            let http = UreqHttp::default();
            let gc = InAppGc::new().map_err(|e| format!("{e:#}"))?;
            check_steam(&mut Ctx {
                dir: home,
                store: &store,
                http: &http,
                gc: &gc,
                settings: &settings,
                // The player picks on the list.
                download: false,
                analyze: true,
                max_codes: 20,
                pause: Duration::from_millis(1500),
                log,
                on,
            })
            .map_err(|e| format!("{e:#}"))
            .and_then(|r| {
                // A problem with nothing found is an error: show it in red.
                if r.problem.is_some() && r.new_codes + r.listed == 0 {
                    Err(r.sentence())
                } else {
                    Ok(r.sentence())
                }
            })
        });
    }

    /// Download the next demo the player asked for on the list. One job per
    /// demo, so each row is ready as soon as its own demo is.
    fn get_wanted(&mut self, ctx: &egui::Context, settings: &Settings) {
        let key = self.wanted.remove(0);
        if !self.save_account() {
            return;
        }
        let settings = settings.clone();
        let store = self.store.clone();
        self.getting = Some((key.clone(), Step::Asking));
        self.start(ctx, move |home, log, on| {
            let http = UreqHttp::default();
            let gc = InAppGc::new().map_err(|e| format!("{e:#}"))?;
            let r = fetch_demos(
                &mut Ctx {
                    dir: home,
                    store: &store,
                    http: &http,
                    gc: &gc,
                    settings: &settings,
                    download: true,
                    analyze: true,
                    max_codes: 0,
                    pause: Duration::ZERO,
                    log,
                    on,
                },
                &[key],
            )
            .map_err(|e| format!("{e:#}"))?;
            if r.problem.is_some() {
                Err(r.demo_sentence())
            } else {
                // The row says it all.
                Ok(String::new())
            }
        });
    }

    /// New matches whose demos are not here yet. With "Make clips by itself"
    /// on, the app gets these without being asked.
    fn queue_new_matches(&mut self) {
        for e in self.library.newest_first() {
            if e.can_fetch() && !e.earlier && !self.wanted.contains(&e.key) {
                self.wanted.push(e.key.clone());
            }
        }
    }

    fn import(&mut self, ctx: &egui::Context, settings: &Settings, files: Vec<PathBuf>) {
        if self.busy() || files.is_empty() || !self.save_account() {
            return;
        }
        let settings = settings.clone();
        let store = self.store.clone();
        self.start(ctx, move |home, log, on| {
            let http = UreqHttp::default();
            // Imports never ask Steam.
            let gc = SavedReply(PathBuf::new());
            let mut done = 0;
            let mut failed = 0;
            for f in &files {
                let r = import_file(
                    &mut Ctx {
                        dir: home,
                        store: &store,
                        http: &http,
                        gc: &gc,
                        settings: &settings,
                        download: false,
                        analyze: true,
                        max_codes: 0,
                        pause: Duration::ZERO,
                        log: &mut *log,
                        on: &mut *on,
                    },
                    f,
                );
                match r {
                    Ok(e) if e.status != Status::Failed => done += 1,
                    _ => failed += 1,
                }
            }
            let mut s = format!("Imported {done} demo(s).");
            if failed > 0 {
                s.push_str(&format!(" {failed} could not be read."));
            }
            Ok(s)
        });
    }

    /// Start or stop watching the folder in the form.
    pub fn set_watching(&mut self, on: bool) {
        self.watching = on;
        self.watcher = None;
        self.next_poll = None;
        if !on {
            return;
        }
        let dir = self.account.watch_dir();
        match FolderWatcher::new(&dir, false) {
            Ok(w) => {
                self.push_log(format!("Watching {}", dir.display()));
                self.watcher = Some(w);
                self.next_poll = Some(Instant::now());
            }
            Err(e) => {
                self.watching = false;
                self.message = Some((format!("{e:#}"), true));
            }
        }
    }

    /// Background bookkeeping, run every frame while the app is open
    /// (whichever screen shows).
    pub fn tick(&mut self, ctx: &egui::Context, settings: &Settings) {
        if !self.loaded {
            self.load();
        }
        if let Some(job) = &self.job {
            let mut lines = Vec::new();
            let mut done = None;
            let mut fresh = false;
            while let Ok(msg) = job.rx.try_recv() {
                match msg {
                    JobMsg::Log(l) => lines.push(l),
                    JobMsg::Library => fresh = true,
                    JobMsg::Step(key, step) => self.getting = Some((key, step)),
                    JobMsg::Done(r) => done = Some(r),
                }
            }
            if fresh && done.is_none() {
                self.reload_library();
            }
            for l in lines {
                self.push_log(l);
            }
            if let Some(r) = done {
                self.job = None;
                self.getting = None;
                self.message = match r {
                    Ok(s) if s.is_empty() => None,
                    Ok(s) => Some((s, false)),
                    Err(e) => Some((e, true)),
                };
                // The check moves the last share code on; the sign in sets
                // the SteamID.
                if let Ok(a) = self.store.load() {
                    self.account.last_share_code = a.last_share_code.clone();
                    self.saved.last_share_code = a.last_share_code;
                    self.account.steamid = a.steamid.clone();
                    self.saved.steamid = a.steamid;
                }
                self.reload_library();
                if std::mem::take(&mut self.checking) && self.saved.auto_clips {
                    self.queue_new_matches();
                }
            }
        }
        if let Some(job) = &self.rec_job {
            let mut done = None;
            while let Ok(msg) = job.rx.try_recv() {
                match msg {
                    JobMsg::Library | JobMsg::Step(..) => {}
                    JobMsg::Log(l) => self.rec_progress = Some(l),
                    JobMsg::Done(r) => done = Some(r),
                }
            }
            if let Some(r) = done {
                self.rec_job = None;
                self.rec_progress = None;
                let m = match r {
                    Ok(s) => (s, false),
                    Err(e) => (e, true),
                };
                if self.rec_announce {
                    self.rec_result = Some(m.clone());
                }
                self.rec_message = Some(m);
            }
        }
        self.auto_tick(ctx, settings);
        if let (Some(w), Some(at)) = (&mut self.watcher, self.next_poll)
            && Instant::now() >= at
        {
            match w.poll() {
                Ok(files) => self.queue.extend(files),
                Err(e) => self.push_log(format!("{e:#}")),
            }
            self.next_poll = Some(Instant::now() + POLL_EVERY);
        }
        if self.watching {
            ctx.request_repaint_after(POLL_EVERY);
        }
        if !self.queue.is_empty() && !self.busy() {
            let files: Vec<PathBuf> = self.queue.drain(..).collect();
            self.import(ctx, settings, files);
        }
        if !self.wanted.is_empty() && !self.busy() {
            self.get_wanted(ctx, settings);
        }
        if !self.refreshed && !self.busy() && !self.rec_busy() {
            self.refreshed = true;
            if !outdated(&self.library).is_empty() {
                let settings = settings.clone();
                let store = self.store.clone();
                self.start(ctx, move |home, log, _| {
                    refresh_analyses(home, &store, &settings, log)
                        .map(|_| String::new())
                        .map_err(|e| format!("{e:#}"))
                });
            }
        }
    }

    /// Draw the screen. Returns a demo to open in the highlights screen.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        settings: &Settings,
        account: &mut AccountView,
    ) -> Option<PathBuf> {
        egui::Panel::left("account")
            .default_size(360.0)
            .min_size(300.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("account_form")
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.form(ui, settings, account));
            });
        let mut open = None;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ui, |ui| open = self.list(ui, settings));
        open
    }

    fn form(&mut self, ui: &mut egui::Ui, settings: &Settings, account: &mut AccountView) {
        let a = &self.account;
        let relay = steam_relay().is_some();
        let done = [
            relay || !a.steam_api_key.trim().is_empty(),
            !a.steamid.trim().is_empty(),
            !a.auth_code.trim().is_empty(),
            // Optional: the first check starts from Steam's own list.
            true,
        ];
        let n_done = done.iter().filter(|d| **d).count();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(icon::GAME_CONTROLLER)
                    .size(18.0)
                    .color(ACCENT),
            );
            ui.label(theme::head("Steam", 22.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (text, color) = if n_done == 4 {
                    ("Ready".to_string(), GREEN)
                } else {
                    (format!("{n_done} of 4 set"), MUTED)
                };
                theme::chip(ui, &text, color);
            });
        });
        account.sign_in_offer(ui);
        ui.label(
            RichText::new(
                "Valve keeps Competitive and Premier demos for about a month. With these \
                 filled in and Steam open on this PC, the app lists your last 8 matches and \
                 you pick the ones to download.",
            )
            .small()
            .color(MUTED),
        );
        ui.add_space(8.0);
        if !relay {
            field(
                ui,
                (1, done[0]),
                "Steam Web API key",
                &mut self.account.steam_api_key,
                true,
                "Make one at steamcommunity.com/dev/apikey (any domain name works).",
            );
        }
        if ui
            .add_enabled(
                !self.busy(),
                egui::Button::new(format!("{}  Sign in through Steam", icon::STEAM_LOGO)),
            )
            .on_hover_text(
                "Opens Steam's own sign in page in your browser and fills in your SteamID64",
            )
            .clicked()
        {
            let ctx = ui.ctx().clone();
            self.steam_sign_in(&ctx);
        }
        ui.add_space(4.0);
        field(
            ui,
            (2, done[1]),
            "SteamID64",
            &mut self.account.steamid,
            false,
            "Sign in through Steam fills it in, or type the 17 digits starting with 7656119.",
        );
        field(
            ui,
            (3, done[2]),
            "Match history auth code",
            &mut self.account.auth_code,
            true,
            "On Steam Support, pick Counter-Strike 2, then match history, and create the code. \
             The same page shows your latest share code.",
        );
        field(
            ui,
            (4, done[3]),
            "Last share code",
            &mut self.account.last_share_code,
            false,
            "Optional. The app fills it in and moves it forward. Paste the code of an older \
             match to list the ones you played after it, up to 30 days back.",
        );

        ui.add_space(6.0);
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new(icon::FOLDER_OPEN).size(18.0).color(ACCENT));
            ui.label(theme::head("Folders", 22.0));
        });
        let demos_hint = format!("Empty: {}", self.account.demos_dir(&self.home).display());
        path_field(
            ui,
            "Demos go to",
            &mut self.account.demos_dir,
            true,
            &demos_hint,
        );
        let watch_hint = format!("Empty: {}", self.account.watch_dir().display());
        path_field(
            ui,
            "Watched folder",
            &mut self.account.watch_dir,
            true,
            &watch_hint,
        );
        let mut watching = self.watching;
        if ui
            .checkbox(&mut watching, "Pick up new demos from the watched folder")
            .on_hover_text(
                "For FACEIT: press Watch Demo in the match room and the download is \
                 imported and analysed as soon as it finishes.",
            )
            .changed()
        {
            let _ = self.save_account();
            self.set_watching(watching);
        }
        if ui
            .add_enabled(
                !self.busy(),
                egui::Button::new("Import demos already there"),
            )
            .clicked()
        {
            let ctx = ui.ctx().clone();
            match FolderWatcher::new(self.account.watch_dir(), true).and_then(|mut w| {
                // Two looks: the first sees the files, the second hands them out.
                w.poll()?;
                w.poll()
            }) {
                Ok(files) if files.is_empty() => {
                    self.message = Some(("No demos in the watched folder".into(), false));
                }
                Ok(files) => self.import(&ctx, settings, files),
                Err(e) => self.message = Some((format!("{e:#}"), true)),
            }
        }

        ui.add_space(6.0);
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new(icon::VIDEO_CAMERA).size(18.0).color(ACCENT));
            ui.label(theme::head("Recording", 22.0));
        });
        ui.label(
            RichText::new(
                "A demo is match data, not video, so the app opens it in CS2 and records \
                 the game while each moment plays. CS2 opens by itself in insecure mode \
                 (VAC off, no matchmaking) and closes when the clips are done; start CS2 \
                 normally to play. The app gets ffmpeg by itself the first time.",
            )
            .small()
            .color(MUTED),
        );
        ui.add_space(6.0);
        plain_field(
            ui,
            "CS2 console",
            &mut self.account.cs2_console,
            false,
            "Port the app opens CS2 with. Empty: 127.0.0.1:2121",
        );
        let clips_hint = format!("Empty: {}", self.account.clips_dir(&self.home).display());
        path_field(
            ui,
            "Videos go to",
            &mut self.account.clips_dir,
            true,
            &clips_hint,
        );
        if ui
            .button(format!("{}  Open the videos folder", icon::FOLDER_OPEN))
            .clicked()
        {
            let dir = self.account.clips_dir(&self.home);
            if let Err(e) = open_folder(&dir) {
                self.message = Some((format!("Could not open {}: {e:#}", dir.display()), true));
            }
        }
        let current = Hud::from_key(&self.account.hud).unwrap_or(settings.capture.hud);
        egui::ComboBox::from_label("On screen in clips")
            .selected_text(current.label())
            .show_ui(ui, |ui| {
                for h in Hud::ALL {
                    if ui.selectable_label(h == current, h.label()).clicked() {
                        self.account.hud = h.key().to_string();
                    }
                }
            })
            .response
            .on_hover_text(
                "Kill feed only hides the HUD and the X-ray outlines but keeps the crosshair \
                 and kill feed. Nothing hides those too.",
            );
        let mut cut = self.account.cut.unwrap_or(settings.finish.cut);
        if ui
            .checkbox(&mut cut, "Cut the quiet time between kills")
            .on_hover_text(
                "Your videos keep a few seconds around each kill and leave out the rest. \
                 Turn it off to get the whole recording. The recording itself always stays \
                 whole: press Redo the videos on My clips to make older videos the other way.",
            )
            .changed()
        {
            self.account.cut = Some(cut);
            let _ = self.save_account();
        }
        if ui
            .add_enabled(!self.rec_busy(), egui::Button::new("Check recording setup"))
            .on_hover_text("Gets ffmpeg if this PC has none. Does not need CS2 open")
            .clicked()
        {
            let ctx = ui.ctx().clone();
            self.check_setup(&ctx, settings);
        }
        let mut auto_on = self.account.auto_clips;
        if ui
            .checkbox(&mut auto_on, "Make clips by itself while I'm away")
            .on_hover_text(format!(
                "After {} minutes without mouse or keyboard, and only while CS2 is closed, \
                 the app makes clips of the best moments of new matches. Their demos download \
                 by themselves after a check. It stops and closes CS2 as soon as you touch \
                 the PC. CS Clipper has to stay open.",
                settings.auto.idle_minutes
            ))
            .changed()
        {
            self.account.auto_clips = auto_on;
            let _ = self.save_account();
        }
        self.rec_status(ui);

        ui.add_space(10.0);
        let dirty = self.account != self.saved;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(dirty, theme::primary("Save"))
                .on_disabled_hover_text("Nothing changed")
                .clicked()
                && self.save_account()
            {
                self.message = Some(("Saved".into(), false));
            }
            if dirty {
                ui.label(RichText::new("Unsaved changes").small().color(ACCENT));
            }
        });
        account.section(ui, &self.store, &self.home);
        self.shortcut_section(ui);
    }

    /// Desktop and Start menu shortcuts, on Windows.
    fn shortcut_section(&mut self, ui: &mut egui::Ui) {
        if !cfg!(windows) {
            return;
        }
        ui.add_space(6.0);
        ui.separator();
        ui.horizontal(|ui| {
            theme::logo(ui, 20.0);
            ui.label(theme::head("Shortcuts", 22.0));
        });
        let state = *self.shortcuts.lock().unwrap();
        let Some((mut desktop, mut start)) = state else {
            ui.spinner();
            return;
        };
        let target = install::installed_exe()
            .filter(|p| p.is_file())
            .or_else(|| std::env::current_exe().ok());
        let mut changed = None;
        if ui.checkbox(&mut desktop, "Desktop shortcut").changed() {
            changed = Some((Place::Desktop, desktop));
        }
        if ui.checkbox(&mut start, "Start menu entry").changed() {
            changed = Some((Place::StartMenu, start));
        }
        if let (Some((place, on)), Some(t)) = (changed, target) {
            match install::set_shortcut(place, &t, on) {
                Ok(()) => *self.shortcuts.lock().unwrap() = Some((desktop, start)),
                Err(e) => {
                    self.message = Some((format!("{e}. Try again, or make it by hand."), true))
                }
            }
        }
    }

    fn list(&mut self, ui: &mut egui::Ui, settings: &Settings) -> Option<PathBuf> {
        let missing = self.account.missing_for_steam();
        ui.horizontal(|ui| {
            let n = self.library.entries.len();
            ui.label(theme::head(
                match n {
                    0 => "Library".to_string(),
                    1 => "1 match".to_string(),
                    n => format!("{n} matches"),
                },
                24.0,
            ));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let check =
                    theme::primary("Check for new matches").min_size(egui::vec2(200.0, 34.0));
                let enabled = missing.is_empty() && !self.busy();
                let resp = ui.add_enabled(enabled, check);
                let resp = if missing.is_empty() {
                    resp.on_disabled_hover_text(if self.getting.is_some() {
                        "A demo is downloading"
                    } else {
                        "Busy"
                    })
                } else {
                    resp.on_disabled_hover_text(format!("Fill in: {}", missing.join(", ")))
                };
                if resp.clicked() {
                    let ctx = ui.ctx().clone();
                    self.check_steam(&ctx, settings);
                }
                if self.busy() && self.getting.is_none() {
                    ui.spinner();
                }
            });
        });

        if !missing.is_empty() {
            ui.label(
                RichText::new(format!("Still needed for Steam: {}.", missing.join(", ")))
                    .color(MUTED),
            );
        }
        if let Some((text, err)) = &self.message {
            ui.label(RichText::new(text).color(if *err { RED } else { GREEN }));
        }
        if self.busy()
            && self.getting.is_none()
            && let Some(last) = self.log.back()
        {
            ui.label(RichText::new(last).color(MUTED));
        }
        if self.library.entries.iter().any(Entry::can_fetch) {
            ui.label(
                RichText::new("Download a match to find your moments in it.")
                    .small()
                    .color(MUTED),
            );
        }
        ui.add_space(6.0);

        if self.library.entries.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(icon::CLOUD_ARROW_DOWN)
                        .size(48.0)
                        .color(MUTED),
                );
                ui.add_space(6.0);
                ui.label(theme::head("No matches yet", 25.0));
                ui.label(
                    RichText::new(
                        "Fill in the Steam details and press Check for new matches, or \
                         switch on the watched folder and download a demo.",
                    )
                    .color(MUTED),
                );
            });
            ui.add_space(24.0);
            self.older_matches(ui);
            return None;
        }

        if !self.best.picks.is_empty() {
            self.best_card(ui, settings);
            ui.add_space(8.0);
        }

        let mut open = None;
        let mut clicked = None;
        let entries: Vec<Entry> = self.library.newest_first().into_iter().cloned().collect();
        ScrollArea::vertical()
            .id_salt("library")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for e in &entries {
                    let demo = match &self.getting {
                        Some((key, step)) if *key == e.key => DemoState::Getting(*step),
                        _ if self.wanted.contains(&e.key) => DemoState::Queued,
                        _ => DemoState::Idle,
                    };
                    match match_row(ui, e, demo) {
                        Some(Pressed::Open(p)) => open = Some(p),
                        Some(Pressed::Demo) => clicked = Some(e.key.clone()),
                        None => {}
                    }
                    ui.add_space(6.0);
                }
                self.older_matches(ui);
            });
        if let Some(key) = clicked {
            // A second press takes it off the queue again.
            match self.wanted.iter().position(|k| *k == key) {
                Some(i) => {
                    self.wanted.remove(i);
                }
                None => self.wanted.push(key),
            }
        }
        open
    }

    /// What the list cannot hold, and where to get it.
    fn older_matches(&mut self, ui: &mut egui::Ui) {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Missing a match?").strong());
            ui.label(
                RichText::new(
                    "Steam gives the app your last 8 Competitive and Premier matches. Your match \
                     history on Steam goes further back: download a replay there, while Valve \
                     still has it, and the watched folder picks it up. FACEIT demos come in the \
                     same way, with Watch Demo in the match room.",
                )
                .small()
                .color(MUTED),
            );
            ui.horizontal(|ui| {
                if ui
                    .button("Open my match history on Steam")
                    .on_hover_text(
                        "Opens in your browser, on the Competitive tab. Premier has its own tab. \
                         Steam may ask you to sign in",
                    )
                    .clicked()
                    && let Err(e) = steam_login::open_browser(STEAM_HISTORY)
                {
                    self.message = Some((format!("{e:#}"), true));
                }
                if !self.watching && ui.button("Watch my download folder").clicked() {
                    let _ = self.save_account();
                    self.set_watching(true);
                }
            });
        });
    }
}

impl MatchesView {
    /// Progress of a running recording, or how the last one ended.
    fn rec_status(&self, ui: &mut egui::Ui) {
        if self.rec_busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                let line = self.rec_progress.as_deref().unwrap_or("Starting…");
                ui.label(RichText::new(line).small().color(MUTED));
            });
        } else if let Some((text, err)) = &self.rec_message {
            ui.label(
                RichText::new(text)
                    .small()
                    .color(if *err { RED } else { GREEN }),
            );
        }
    }

    fn best_card(&mut self, ui: &mut egui::Ui, settings: &Settings) {
        let mut go = false;
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon::TROPHY).size(18.0).color(ACCENT));
                ui.label(theme::head("Your best", 22.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let n = self.best.picks.len();
                    go = ui
                        .add_enabled(
                            !self.rec_busy() && n >= 2,
                            theme::primary(format!("Record a montage of {n}")),
                        )
                        .on_hover_text(
                            "Opens each moment in CS2, records it, makes the clips and \
                             joins them, best last",
                        )
                        .clicked();
                });
            });
            let line = match self.best.usual {
                Some(u) => format!(
                    "Across {} moments in your matches. Your usual level is {u:.0}; \
                     a + means the moment beats it.",
                    self.best.total
                ),
                None => format!(
                    "Across {} moments. After a few more matches this card also shows \
                     your usual level.",
                    self.best.total
                ),
            };
            ui.label(RichText::new(line).small().color(MUTED));
            self.rec_status(ui);
            ui.add_space(4.0);
            for c in &self.best.picks {
                ui.horizontal(|ui| {
                    theme::score_badge(ui, c.moment.score, egui::vec2(40.0, 26.0), 14.0);
                    if self.best.usual.is_some_and(|u| c.moment.score > u) {
                        theme::chip(ui, "+", GREEN);
                    }
                    ui.label(RichText::new(&c.moment.title).strong());
                    ui.label(
                        RichText::new(format!(
                            "{}  ·  round {}  ·  {}",
                            c.map,
                            c.moment.round.unwrap_or(0),
                            cs2_clipper::fetch::date(c.when)
                        ))
                        .color(MUTED),
                    );
                });
            }
        });
        if go {
            let ctx = ui.ctx().clone();
            self.record_best(&ctx, settings);
        }
    }
}

/// A text field without a step number.
fn plain_field(ui: &mut egui::Ui, label: &str, value: &mut String, secret: bool, hint: &str) {
    let l = ui.label(RichText::new(label).strong());
    ui.add(
        egui::TextEdit::singleline(value)
            .password(secret)
            .margin(egui::Margin::symmetric(8, 6))
            .desired_width(f32::INFINITY),
    )
    .labelled_by(l.id);
    ui.label(RichText::new(hint).small().color(MUTED));
    ui.add_space(6.0);
}

fn field(
    ui: &mut egui::Ui,
    step: (usize, bool),
    label: &str,
    value: &mut String,
    secret: bool,
    hint: &str,
) {
    let l = ui
        .horizontal(|ui| {
            theme::step_dot(ui, step.0, step.1);
            ui.label(RichText::new(label).strong())
        })
        .inner;
    ui.add(
        egui::TextEdit::singleline(value)
            .password(secret)
            .margin(egui::Margin::symmetric(8, 6))
            .desired_width(f32::INFINITY),
    )
    .labelled_by(l.id);
    ui.label(RichText::new(hint).small().color(MUTED));
    ui.add_space(8.0);
}

/// A path with a Browse button. `folder` picks a folder, else a file.
fn path_field(ui: &mut egui::Ui, label: &str, value: &mut String, folder: bool, hint: &str) {
    let l = ui.label(RichText::new(label).strong());
    ui.horizontal(|ui| {
        let browse = ui.button(icon::FOLDER_OPEN).on_hover_text("Browse…");
        ui.add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY))
            .labelled_by(l.id);
        if browse.clicked() {
            let picked = if folder {
                rfd::FileDialog::new().set_title(label).pick_folder()
            } else {
                rfd::FileDialog::new().set_title(label).pick_file()
            };
            if let Some(p) = picked {
                *value = p.display().to_string();
            }
        }
    });
    ui.label(RichText::new(hint).small().color(MUTED));
    ui.add_space(4.0);
}

/// Where a match's demo is on its way to this PC.
#[derive(Clone, Copy)]
enum DemoState {
    Idle,
    Queued,
    Getting(Step),
}

enum Pressed {
    Open(PathBuf),
    /// The download button, or the queued one to change one's mind.
    Demo,
}

/// `de_dust2` as players say it: `Dust 2`.
fn map_name(map: &str) -> String {
    let short = ["de_", "cs_", "ar_"]
        .iter()
        .find_map(|p| map.strip_prefix(p))
        .unwrap_or(map);
    match short {
        "dust2" => "Dust 2".into(),
        "cbble" => "Cobblestone".into(),
        _ => {
            let mut c = short.chars();
            c.next()
                .map(|f| {
                    f.to_uppercase()
                        .chain(c)
                        .collect::<String>()
                        .replace('_', " ")
                })
                .unwrap_or_default()
        }
    }
}

/// A square button with only an icon. `label` is its name for the tooltip
/// and for screen readers.
fn icon_button(ui: &mut egui::Ui, glyph: &str, main: bool, label: &str) -> egui::Response {
    let text = RichText::new(glyph).size(20.0);
    let button = if main {
        theme::primary(text)
    } else {
        egui::Button::new(text.color(MUTED)).corner_radius(10)
    };
    let resp = ui
        .add(button.min_size(egui::vec2(42.0, 42.0)))
        .on_hover_text(label);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    resp
}

/// The score with the outcome under it, or an icon when it is not known.
fn score_block(ui: &mut egui::Ui, e: &Entry) {
    ui.allocate_ui_with_layout(
        egui::vec2(82.0, 46.0),
        Layout::top_down(Align::Center),
        |ui| {
            ui.set_width(82.0);
            let result = e.result.unwrap_or_default();
            let (word, color) = match result.outcome {
                Some(Outcome::Win) => ("Win", GREEN),
                Some(Outcome::Loss) => ("Loss", RED),
                Some(Outcome::Draw) => ("Draw", BLUE),
                None => ("", theme::TEXT),
            };
            match result.rounds {
                Some((mine, theirs)) => {
                    ui.label(theme::head(format!("{mine} : {theirs}"), 24.0).color(color));
                }
                None => {
                    let glyph = match e.source {
                        Source::Valve => icon::GAME_CONTROLLER,
                        Source::Folder => icon::FILE_VIDEO,
                    };
                    ui.add_space(if word.is_empty() { 8.0 } else { 0.0 });
                    ui.label(RichText::new(glyph).size(24.0).color(MUTED));
                }
            }
            if !word.is_empty() {
                ui.label(RichText::new(word).small().color(color));
            }
        },
    );
}

/// What the player sees of a demo's state.
fn state_chip(e: &Entry, demo: DemoState) -> (&'static str, egui::Color32) {
    match (demo, e.status) {
        (DemoState::Getting(Step::Reading), _) => ("finding moments", ACCENT),
        (DemoState::Getting(_), _) => ("downloading", ACCENT),
        (DemoState::Queued, _) => ("queued", BLUE),
        (_, Status::Listed | Status::Waiting) => ("not downloaded", MUTED),
        (_, Status::Analyzed) => ("ready", GREEN),
        (_, Status::Downloaded) => ("downloaded", BLUE),
        (_, Status::Expired) => ("expired", MUTED),
        (_, Status::Failed) => ("failed", RED),
    }
}

/// How far a download is, in the place of its button.
fn download_progress(ui: &mut egui::Ui, step: Step, width: f32) {
    match step {
        Step::Downloading { done, total } => {
            let mb = done as f32 / 1e6;
            let bar = match total.filter(|t| *t > 0) {
                Some(t) => {
                    let part = (done as f32 / t as f32).min(1.0);
                    egui::ProgressBar::new(part).text(format!("{:.0}%", part * 100.0))
                }
                None => egui::ProgressBar::new(0.0)
                    .animate(true)
                    .text(format!("{mb:.0} MB")),
            };
            ui.add(bar.desired_width(width).fill(ACCENT.gamma_multiply(0.75)));
        }
        Step::Asking | Step::Reading => {
            ui.spinner();
        }
    }
}

/// One match: score, map, when, the player's numbers and the demo's button.
fn match_row(ui: &mut egui::Ui, e: &Entry, state: DemoState) -> Option<Pressed> {
    let mut pressed = None;
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            let roomy = ui.available_width() > 440.0;
            score_block(ui, e);
            let best = e.summary.as_ref().and_then(|s| s.best_score);
            let right = match state {
                DemoState::Getting(Step::Downloading { .. }) if roomy => 160.0,
                DemoState::Getting(Step::Downloading { .. }) => 84.0,
                _ if e.demo.is_some() && best.is_some() && roomy => 136.0,
                _ if e.demo.is_some() => 76.0,
                _ => 46.0,
            };
            let middle = (ui.available_width() - right - 12.0).max(60.0);
            ui.allocate_ui_with_layout(
                egui::vec2(middle, 0.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(middle);
                    match_text(ui, e, state, roomy);
                },
            );
            // As tall as the text beside it, so the button sits in the middle.
            let side = egui::vec2(ui.available_width(), ui.min_rect().height());
            ui.allocate_ui_with_layout(side, Layout::right_to_left(Align::Center), |ui| {
                if let DemoState::Getting(step) = state {
                    download_progress(ui, step, right);
                } else if let Some(demo) = &e.demo {
                    if ui
                        .add_enabled(demo.is_file(), theme::primary("Open"))
                        .on_hover_text("Shows your moments in this match")
                        .on_disabled_hover_text("The demo file is gone")
                        .clicked()
                    {
                        pressed = Some(Pressed::Open(demo.clone()));
                    }
                    if roomy && let Some(score) = best {
                        theme::score_badge(ui, score, egui::vec2(46.0, 36.0), 16.0)
                            .on_hover_text("Your best moment in this match");
                    }
                } else if e.can_fetch() {
                    let hit = if matches!(state, DemoState::Queued) {
                        icon_button(ui, icon::HOURGLASS, false, "Queued. Press to skip it")
                    } else {
                        icon_button(ui, icon::DOWNLOAD_SIMPLE, true, "Download demo")
                    };
                    if hit.clicked() {
                        pressed = Some(Pressed::Demo);
                    }
                }
            });
        });
    });
    pressed
}

fn match_text(ui: &mut egui::Ui, e: &Entry, state: DemoState, roomy: bool) {
    ui.horizontal_wrapped(|ui| {
        let map = match (&e.map, e.source) {
            (Some(m), _) => map_name(m),
            (None, Source::Valve) => "Valve match".into(),
            (None, Source::Folder) => "Demo".into(),
        };
        ui.label(theme::head(map, 19.0));
        let (text, color) = state_chip(e, state);
        theme::chip(ui, text, color);
        if e.source == Source::Folder {
            theme::chip(ui, &format!("{} folder", icon::FOLDER_SIMPLE), MUTED);
        }
    });
    let mut line = match (e.played_at, e.status) {
        (None, Status::Listed) => "Date not known yet".to_string(),
        (at, _) => cs2_clipper::fetch::when(at.unwrap_or(e.added_at)),
    };
    if let Some((k, d, a)) = e.result.and_then(|r| r.kda) {
        line.push_str(&if roomy {
            format!("  ·  {k} kills, {d} deaths, {a} assists")
        } else {
            format!("\n{k} K  ·  {d} D  ·  {a} A")
        });
    }
    ui.label(RichText::new(line).color(MUTED));
    if let Some(s) = &e.summary {
        let who = s.player.as_deref().unwrap_or("everyone");
        ui.label(
            RichText::new(format!(
                "{} moments for {who}: {} clutches, {} multikills, {} peeks{}",
                s.moments,
                s.clutches,
                s.multikills,
                s.peeks,
                s.best_title
                    .as_ref()
                    .map(|t| format!(". Best: {t}"))
                    .unwrap_or_default()
            ))
            .small()
            .color(MUTED),
        );
    }
    if !e.note.is_empty() && e.status != Status::Analyzed && matches!(state, DemoState::Idle) {
        let color = if e.status == Status::Failed {
            RED
        } else {
            MUTED
        };
        ui.label(RichText::new(&e.note).small().color(color));
    }
}

/// Show `dir` in Explorer (Finder, the file manager), making it first.
pub fn open_folder(dir: &std::path::Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir)?;
    let opener = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    // Explorer answers 1 even when it opened the folder, so only a failure
    // to start counts.
    cs2_clipper::tools::command(opener).arg(dir).spawn()?;
    Ok(())
}
