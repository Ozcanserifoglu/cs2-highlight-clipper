//! The e-mail account in the app: signing in, what is kept where, and keeping
//! this PC and the account in step.
//!
//! Without an account nothing here asks the server anything until the player
//! presses "Send code". Requests run on their own threads.

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText};

use cs2_clipper::fetch::account::Account;
use cs2_clipper::fetch::cloud::account_server;
use cs2_clipper::fetch::cloud_sync::{
    self, AfterLogin, Keep, SignOutError, SyncDone, choose, finish_login,
};
use cs2_clipper::fetch::net::{Http, UreqHttp};
use cs2_clipper::fetch::{AccountStore, Cloud, CloudError, Login, Mode, Session};

use super::theme::{self, MUTED, RED};

const PRIVACY: &str = "https://csclipper.com/#privacy";

/// The server sends one address one code a minute.
const SEND_AGAIN: Duration = Duration::from_secs(60);
/// After a sync that did not work.
const TRY_AGAIN: Duration = Duration::from_secs(60);
/// So that dragging a slider does not send every step of it.
const BETWEEN_SENDS: Duration = Duration::from_secs(5);

/// What the rest of the app has to do after something happened here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Save what is typed in the form: the player wants to keep it.
    SaveTyping,
    /// Read the details again, and leave alone what is typed but not saved.
    Merge,
    /// The player signed in outside the app, which held details in memory.
    Adopt,
    /// Read the details again: they are another set now.
    Replace,
}

#[derive(Default)]
struct LoginForm {
    email: String,
    code: String,
    news: bool,
    /// When the code went out. None: still asking for the address.
    sent: Option<Instant>,
    /// Back at the address, although a code is on its way.
    change_email: bool,
    error: Option<String>,
}

enum Dialog {
    Login(LoginForm),
    /// This PC and the account have different details.
    Choose(Box<Login>, Option<String>),
    /// Signing out would lose the last changes.
    Unsent,
    Delete(Option<String>),
}

enum Answer {
    CodeSent(Result<(), CloudError>),
    LoggedIn(Result<Box<Login>, CloudError>),
    News(Result<(), CloudError>),
    SignedOut(Result<(), SignOutError>),
    Deleted(Result<(), CloudError>),
}

pub struct AccountView {
    http: Arc<dyn Http>,
    base: String,
    /// As the store had them at the start of this frame.
    mode: Mode,
    session: Option<Session>,
    /// `mode` and `session` have been read at least once.
    looked: bool,
    dialog: Option<Dialog>,
    job: Option<Receiver<Answer>>,
    syncing: Option<Receiver<Result<SyncDone, CloudError>>>,
    /// The account was asked for newer settings since the app opened.
    synced: bool,
    next_sync: Option<Instant>,
    /// Why the last sync did not work.
    problem: Option<CloudError>,
    /// Something that went wrong outside a window.
    note: Option<String>,
    effect: Option<Effect>,
}

impl Default for AccountView {
    fn default() -> Self {
        AccountView::with_http(Arc::new(UreqHttp::default()))
    }
}

impl AccountView {
    pub fn with_http(http: Arc<dyn Http>) -> Self {
        AccountView {
            http,
            // Tests never reach the real one.
            base: if cfg!(test) {
                "http://127.0.0.1:9".into()
            } else {
                account_server()
            },
            mode: Mode::SignedOut,
            session: None,
            looked: false,
            dialog: None,
            job: None,
            syncing: None,
            synced: false,
            next_sync: None,
            problem: None,
            note: None,
            effect: None,
        }
    }

    /// Open the sign in window.
    pub fn open_login(&mut self) {
        self.dialog = Some(Dialog::Login(LoginForm {
            email: self
                .session
                .as_ref()
                .map_or(String::new(), |s| s.email.clone()),
            ..Default::default()
        }));
        self.note = None;
        self.effect = Some(Effect::SaveTyping);
    }

    /// Whether one of the windows here is open.
    pub fn window_open(&self) -> bool {
        self.dialog.is_some()
    }

    /// Whether details from before there were accounts wait for a choice.
    pub fn undecided(&self) -> bool {
        self.mode == Mode::Undecided
    }

    /// Whether closing the app clears the details.
    pub fn signed_out(&self) -> bool {
        self.mode == Mode::SignedOut
    }

    pub fn take_effect(&mut self) -> Option<Effect> {
        self.effect.take()
    }

    /// Take in answers and keep the account in step. Run every frame.
    pub fn tick(&mut self, ctx: &egui::Context, store: &AccountStore) {
        if let Some(answer) = self.job.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.job = None;
            self.answered(ctx, store, answer);
        }
        if let Some(done) = self.syncing.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.syncing = None;
            let wait = if done.is_ok() {
                BETWEEN_SENDS
            } else {
                TRY_AGAIN
            };
            self.next_sync = Some(Instant::now() + wait);
            match done {
                Ok(d) => {
                    self.synced = true;
                    self.problem = None;
                    if d == SyncDone::Received {
                        self.effect = Some(Effect::Merge);
                    }
                }
                Err(e) => self.problem = Some(e),
            }
        }
        let mode = store.mode();
        // Here, or on the command line while the app is open.
        let first_look = !std::mem::replace(&mut self.looked, true);
        if mode != self.mode && !first_look && self.effect.is_none() {
            self.effect = match (self.mode, mode) {
                (Mode::SignedOut, Mode::SignedIn) => Some(Effect::Adopt),
                (_, Mode::SignedIn) => Some(Effect::Merge),
                // The details of a deleted account stay until the app closes.
                (Mode::SignedIn, _) if !matches!(self.dialog, Some(Dialog::Delete(_))) => {
                    Some(Effect::Replace)
                }
                _ => None,
            };
        }
        if mode != Mode::SignedIn && matches!(self.dialog, Some(Dialog::Unsent)) {
            self.dialog = None;
        }
        self.mode = mode;
        let session = store.session();
        // The details were deleted here: get them again.
        if let (Some(old), Some(new)) = (&self.session, &session)
            && new.revision < old.revision
        {
            self.synced = false;
            self.next_sync = None;
        }
        self.session = session;
        self.keep_in_step(ctx, store);
    }

    fn keep_in_step(&mut self, ctx: &egui::Context, store: &AccountStore) {
        let Some(s) = self.session.as_ref().filter(|s| !s.expired) else {
            return;
        };
        if self.syncing.is_some() || self.job.is_some() || (self.synced && !s.pending) {
            return;
        }
        let now = Instant::now();
        if let Some(at) = self.next_sync.filter(|at| now < *at) {
            ctx.request_repaint_after(at - now);
            return;
        }
        self.syncing = Some(self.ask(ctx, store, cloud_sync::sync));
    }

    /// Run `work` on its own thread.
    fn ask<T: Send + 'static>(
        &self,
        ctx: &egui::Context,
        store: &AccountStore,
        work: impl FnOnce(&AccountStore, &Cloud) -> T + Send + 'static,
    ) -> Receiver<T> {
        let (tx, rx) = channel();
        let (http, base) = (self.http.clone(), self.base.clone());
        let (ctx, store) = (ctx.clone(), store.clone());
        std::thread::spawn(move || {
            let cloud = Cloud { http: &*http, base };
            let _ = tx.send(work(&store, &cloud));
            ctx.request_repaint();
        });
        rx
    }

    /// Give up a session nobody uses.
    fn drop_session(&self, ctx: &egui::Context, store: &AccountStore, token: String) {
        let _ = self.ask(ctx, store, move |_, cloud| {
            let _ = cloud.logout(&token);
        });
    }

    fn answered(&mut self, ctx: &egui::Context, store: &AccountStore, answer: Answer) {
        match (answer, &mut self.dialog) {
            (Answer::CodeSent(r), Some(Dialog::Login(form))) => match r {
                Ok(()) => {
                    form.sent = Some(Instant::now());
                    form.change_email = false;
                    form.code.clear();
                    form.error = None;
                }
                Err(e) => form.error = Some(e.to_string()),
            },
            // The window was closed meanwhile.
            (Answer::CodeSent(_), _) => {}
            (Answer::LoggedIn(Ok(login)), Some(Dialog::Login(form))) => {
                let token = login.token.clone();
                match finish_login(store, *login) {
                    Ok(AfterLogin::Done) => self.signed_in(),
                    Ok(AfterLogin::Choose(login)) => {
                        self.dialog = Some(Dialog::Choose(login, None));
                    }
                    Err(e) => {
                        form.error = Some(format!("{e:#}"));
                        self.drop_session(ctx, store, token);
                    }
                }
            }
            (Answer::LoggedIn(Err(e)), Some(Dialog::Login(form))) => {
                form.error = Some(e.to_string());
            }
            (Answer::LoggedIn(Ok(login)), _) => self.drop_session(ctx, store, login.token),
            (Answer::LoggedIn(Err(_)), _) => {}
            (Answer::News(r), _) => self.note = r.err().map(|e| e.to_string()),
            (Answer::SignedOut(Ok(())), _) => {}
            (Answer::SignedOut(Err(SignOutError::Unsent)), _) => {
                self.dialog = Some(Dialog::Unsent);
            }
            (Answer::SignedOut(Err(SignOutError::Other(e))), _) => {
                self.dialog = None;
                self.note = Some(e);
            }
            (Answer::Deleted(Ok(())), Some(Dialog::Delete(_))) => self.dialog = None,
            (Answer::Deleted(Ok(())), _) => {}
            (Answer::Deleted(Err(e)), Some(Dialog::Delete(error))) => {
                *error = Some(e.to_string());
            }
            (Answer::Deleted(Err(e)), _) => self.note = Some(e.to_string()),
        }
    }

    fn signed_in(&mut self) {
        self.dialog = None;
        self.synced = true;
        self.next_sync = None;
        self.problem = None;
        self.effect = Some(Effect::Merge);
    }

    fn sign_out(&mut self, ctx: &egui::Context, store: &AccountStore, anyway: bool) {
        self.note = None;
        self.job = Some(self.ask(ctx, store, move |store, cloud| {
            Answer::SignedOut(cloud_sync::sign_out(store, cloud, anyway))
        }));
    }

    /// Where the details are, under the form that asks for them.
    /// For a player who already has an account, before typing anything.
    pub fn sign_in_offer(&mut self, ui: &mut egui::Ui) {
        if self.mode == Mode::SignedIn {
            return;
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Have an account?").small().color(MUTED));
            if ui.button("Sign in with your e-mail").clicked() {
                self.open_login();
            }
        });
    }

    pub fn section(&mut self, ui: &mut egui::Ui, store: &AccountStore, home: &Path) {
        let ctx = ui.ctx().clone();
        let small = |text: String| RichText::new(text).small().color(MUTED);
        match (self.mode, self.session.clone()) {
            (Mode::SignedOut, _) => {
                ui.label(small(
                    "Not saved. Your Steam details and settings are cleared when you close \
                     CS Clipper."
                        .into(),
                ));
                if ui.button("Keep them with your e-mail").clicked() {
                    self.open_login();
                }
            }
            (Mode::Undecided, _) => {
                let file = Account::path(home);
                ui.label(small(format!(
                    "Kept in {} on this PC only.",
                    file.display()
                )));
            }
            (Mode::SignedIn, Some(s)) if !s.expired => {
                match &self.problem {
                    Some(CloudError::Here(e)) => {
                        ui.label(RichText::new(e).small().color(RED));
                    }
                    Some(_) if s.pending => {
                        ui.label(small(
                            "Saved on this PC. Your account gets it when you are back online."
                                .into(),
                        ));
                    }
                    _ if s.pending => {
                        ui.label(small(format!("Saving to your account, {}.", s.email)));
                    }
                    _ => {
                        ui.label(small(format!("Saved to your account, {}.", s.email)));
                    }
                }
                ui.add_enabled_ui(self.job.is_none(), |ui| {
                    let mut news = s.news;
                    if ui
                        .checkbox(&mut news, "E-mail me about new versions")
                        .changed()
                    {
                        self.note = None;
                        self.job = Some(self.ask(&ctx, store, move |store, cloud| {
                            Answer::News(cloud_sync::set_news(store, cloud, news))
                        }));
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Sign out").clicked() {
                            self.sign_out(&ctx, store, false);
                        }
                        if ui.button("Delete account").clicked() {
                            self.dialog = Some(Dialog::Delete(None));
                        }
                    });
                });
            }
            // The session ended, or session.toml cannot be read.
            (Mode::SignedIn, _) => {
                ui.label(small(
                    "You are signed out of your account. Your details are still on this PC.".into(),
                ));
                ui.horizontal(|ui| {
                    if ui.button("Sign in again").clicked() {
                        self.open_login();
                    }
                    let sign_out = egui::Button::new("Sign out");
                    if ui.add_enabled(self.job.is_none(), sign_out).clicked() {
                        self.sign_out(&ctx, store, false);
                    }
                });
            }
        }
        if let Some(note) = &self.note {
            ui.label(RichText::new(note).small().color(RED));
        }
    }

    /// The windows on top of the app.
    pub fn dialogs(&mut self, ctx: &egui::Context, store: &AccountStore) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let busy = self.job.is_some();
        let keep = match &mut dialog {
            Dialog::Login(form) => self.login_window(ctx, store, form, busy),
            Dialog::Choose(login, error) => {
                let mut pick = None;
                let shut = window(ctx, "choose", "Which settings do you want to keep?", |ui| {
                    ui.horizontal(|ui| {
                        if ui.add(theme::primary("The ones on this PC")).clicked() {
                            pick = Some(Keep::ThisPc);
                        }
                        if ui.add(theme::primary("The ones in my account")).clicked() {
                            pick = Some(Keep::Account);
                        }
                    });
                    show_error(ui, error);
                });
                if shut {
                    self.drop_session(ctx, store, login.token.clone());
                }
                match pick.map(|k| choose(store, (**login).clone(), k)) {
                    Some(Ok(())) => {
                        self.signed_in();
                        false
                    }
                    Some(Err(e)) => {
                        *error = Some(format!("{e:#}"));
                        true
                    }
                    None => !shut,
                }
            }
            Dialog::Unsent => {
                let mut stay = false;
                let title = "Your last changes are not in your account yet.";
                let shut = window(ctx, "unsent", title, |ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        ui.horizontal(|ui| {
                            if ui.button("Sign out anyway").clicked() {
                                self.sign_out(ctx, store, true);
                            }
                            stay = ui.add(theme::primary("Stay signed in")).clicked();
                        });
                    });
                });
                !(shut || stay)
            }
            Dialog::Delete(error) => {
                let mut cancel = false;
                let shut = window(ctx, "delete", "", |ui| {
                    ui.label(
                        "Delete your account? Your e-mail and everything stored with it are \
                         deleted. This cannot be undone. Your details on this PC are cleared \
                         when you close CS Clipper; demos and clips stay.",
                    );
                    show_error(ui, error);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(!busy, |ui| {
                            if ui.button("Delete account").clicked() {
                                *error = None;
                                self.job = Some(self.ask(ctx, store, |store, cloud| {
                                    Answer::Deleted(cloud_sync::delete_account(store, cloud))
                                }));
                            }
                        });
                        // Once asked for, it cannot be taken back.
                        cancel = ui.add_enabled(!busy, theme::primary("Cancel")).clicked();
                        if busy {
                            ui.spinner();
                        }
                    });
                });
                busy || !(shut || cancel)
            }
        };
        if keep && self.dialog.is_none() {
            self.dialog = Some(dialog);
        }
    }

    /// Returns false when the window was closed.
    fn login_window(
        &mut self,
        ctx: &egui::Context,
        store: &AccountStore,
        form: &mut LoginForm,
        busy: bool,
    ) -> bool {
        let mut cancel = false;
        let (mut send, mut sign_in) = (false, false);
        let shut = window(ctx, "login", "Your CS Clipper account", |ui| {
            let sent = form.sent.filter(|_| !form.change_email);
            if let Some(sent) = sent {
                ui.label(RichText::new(format!("Sent to {}.", form.email.trim())).color(MUTED));
                ui.add_space(6.0);
                let enter = text_field(ui, "Code", &mut form.code);
                let ready = !busy && !form.code.trim().is_empty();
                show_error(ui, &form.error);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let go = ui.add_enabled(ready, theme::primary("Sign in"));
                    sign_in = go.clicked() || (enter && ready);
                    let left = SEND_AGAIN.saturating_sub(sent.elapsed());
                    if left.is_zero() {
                        send = ui
                            .add_enabled(!busy, egui::Button::new("Send again"))
                            .clicked();
                    } else {
                        let label = format!("Send again ({} s)", left.as_secs() + 1);
                        ui.add_enabled(false, egui::Button::new(label));
                        ctx.request_repaint_after(Duration::from_secs(1));
                    }
                    if ui
                        .add_enabled(!busy, egui::Button::new("Use another e-mail"))
                        .clicked()
                    {
                        form.change_email = true;
                        form.error = None;
                    }
                    cancel = ui.button("Cancel").clicked();
                    if busy {
                        ui.spinner();
                    }
                });
                return;
            }
            let enter = text_field(ui, "E-mail", &mut form.email);
            ui.checkbox(&mut form.news, "E-mail me about new versions");
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "We store your e-mail, and your Steam ID, match history code and clip \
                     settings encrypted.",
                )
                .small()
                .color(MUTED),
            );
            ui.hyperlink_to(RichText::new("Privacy").small(), PRIVACY);
            show_error(ui, &form.error);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ready = !busy && !form.email.trim().is_empty();
                let go = ui.add_enabled(ready, theme::primary("Send code"));
                send = go.clicked() || (enter && ready);
                cancel = ui.button("Cancel").clicked();
                if busy {
                    ui.spinner();
                }
            });
        });
        let email = form.email.clone();
        if send {
            form.error = None;
            self.job = Some(self.ask(ctx, store, move |_, cloud| {
                Answer::CodeSent(cloud.send_code(&email))
            }));
        } else if sign_in {
            form.error = None;
            let (code, news) = (form.code.clone(), form.news);
            self.job = Some(self.ask(ctx, store, move |_, cloud| {
                Answer::LoggedIn(cloud.login(&email, &code, news).map(Box::new))
            }));
        }
        !(shut || cancel)
    }
}

/// A window over the app. True when the player pressed Escape. A click beside
/// it does nothing, so typing is not lost by accident.
pub fn window(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    content: impl FnOnce(&mut egui::Ui),
) -> bool {
    let frame = egui::Frame::new()
        .fill(theme::PANEL)
        .stroke(egui::Stroke::new(1.0, theme::LINE))
        .corner_radius(12)
        .inner_margin(egui::Margin::same(20));
    egui::Modal::new(egui::Id::unique(("account", id)))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(440.0);
            if !title.is_empty() {
                ui.label(theme::head(title, 22.0));
                ui.add_space(8.0);
            }
            content(ui);
        });
    ctx.input(|i| i.key_pressed(egui::Key::Escape))
}

fn show_error(ui: &mut egui::Ui, error: &Option<String>) {
    if let Some(e) = error {
        ui.label(RichText::new(e).color(RED));
    }
}

/// True when Enter was pressed in it.
fn text_field(ui: &mut egui::Ui, label: &str, value: &mut String) -> bool {
    let l = ui.label(RichText::new(label).strong());
    let r = ui
        .add(
            egui::TextEdit::singleline(value)
                .margin(egui::Margin::symmetric(8, 6))
                .desired_width(f32::INFINITY),
        )
        .labelled_by(l.id);
    ui.add_space(6.0);
    r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}
