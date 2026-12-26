//! Where the player's details are: in memory without an e-mail account, in
//! `account.toml` with one.
//!
//! Every read and save goes through an [`AccountStore`]. Clones share the
//! same memory, so work in the background sees what the screen shows.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use super::account::{Account, Synced, write_private};

/// Says who is signed in, next to `account.toml`.
pub const SESSION_FILE: &str = "session.toml";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// `account.toml` holds everything, and the e-mail account has a copy.
    SignedIn,
    /// Details are in memory only. `account.toml` holds the folders.
    SignedOut,
    /// `account.toml` has details from before there were accounts, or cannot
    /// be read. It is used as it always was until the player chooses.
    Undecided,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub token: String,
    pub email: String,
    /// The player wants mail about new versions.
    pub news: bool,
    /// Which of the account's settings are here.
    pub revision: u64,
    /// Something changed here that the account does not have yet.
    pub pending: bool,
    /// The server does not know the token any more.
    pub expired: bool,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("revision", &self.revision)
            .field("pending", &self.pending)
            .field("expired", &self.expired)
            .finish_non_exhaustive()
    }
}

/// The details while they are in memory only.
type Held = Option<Account>;

#[derive(Clone)]
pub struct AccountStore {
    dir: Arc<PathBuf>,
    held: Arc<Mutex<Held>>,
}

impl AccountStore {
    /// The store of the app folder `dir`. Changes nothing on disk.
    pub fn open(dir: &Path) -> AccountStore {
        AccountStore {
            dir: Arc::new(dir.to_path_buf()),
            held: Arc::new(Mutex::new(None)),
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode_with(&mut self.lock())
    }

    pub fn load(&self) -> Result<Account> {
        self.load_with(&mut self.lock())
    }

    pub fn save(&self, a: &Account) -> Result<()> {
        self.save_with(&mut self.lock(), a)
    }

    /// Change what is there now, and give it back.
    pub fn update(&self, f: impl FnOnce(&mut Account)) -> Result<Account> {
        let mut held = self.lock();
        let mut a = self.load_with(&mut held)?;
        f(&mut a);
        self.save_with(&mut held, &a)?;
        Ok(a)
    }

    /// Who is signed in. None too when `session.toml` cannot be read.
    pub fn session(&self) -> Option<Session> {
        let _held = self.lock();
        self.read_session()
    }

    /// Change the session of `token`. False when it is not the one signed in
    /// any more: an answer from the server can come after a sign out.
    pub fn update_session(&self, token: &str, f: impl FnOnce(&mut Session)) -> Result<bool> {
        let _held = self.lock();
        let Some(mut s) = self.read_session().filter(|s| s.token == token) else {
            return Ok(false);
        };
        let before = s.clone();
        f(&mut s);
        if s != before {
            self.write_session(&s)?;
        }
        Ok(true)
    }

    /// The account took `sent` as `revision`. What was changed here since
    /// still has to go.
    pub fn sent(&self, token: &str, revision: u64, sent: &Synced) -> Result<bool> {
        let _held = self.lock();
        let Some(mut s) = self.read_session().filter(|s| s.token == token) else {
            return Ok(false);
        };
        s.revision = revision;
        s.pending = Account::load(&self.dir)?.synced() != *sent;
        self.write_session(&s)?;
        Ok(true)
    }

    /// Take over the account's settings, unless something changed here or the
    /// player signed out since they were asked for.
    pub fn received(&self, token: &str, revision: u64, settings: &Synced) -> Result<bool> {
        let _held = self.lock();
        let session = self.read_session();
        let Some(mut s) = session.filter(|s| s.token == token && !s.pending) else {
            return Ok(false);
        };
        let mut a = Account::load(&self.dir)?;
        a.apply(settings);
        a.save(&self.dir)?;
        s.revision = revision;
        self.write_session(&s)?;
        Ok(true)
    }

    /// Keep `a` on disk from now on, for the player of `s`.
    pub fn sign_in(&self, s: Session, a: &Account) -> Result<()> {
        let mut held = self.lock();
        self.readable()?;
        // The session last: without it the details still wait for a choice.
        a.save(&self.dir)?;
        self.write_session(&s)?;
        *held = None;
        Ok(())
    }

    /// Take the details off the disk. With `keep_until_close` the app goes on
    /// with them until it closes.
    pub fn sign_out(&self, keep_until_close: bool) -> Result<()> {
        let mut held = self.lock();
        let a = self.load_with(&mut held)?;
        let session = self.session_path();
        if session.exists() {
            std::fs::remove_file(&session)
                .with_context(|| format!("removing {}", session.display()))?;
        }
        let local = a.local_only();
        if Account::path(&self.dir).exists() || local != Account::default() {
            local.save(&self.dir)?;
        }
        *held = Some(if keep_until_close { a } else { local });
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, Held> {
        // A panic elsewhere cannot leave half an account behind.
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn session_path(&self) -> PathBuf {
        self.dir.join(SESSION_FILE)
    }

    /// Looks at the disk each time: the command line can sign in or out while
    /// the app is open.
    fn mode_with(&self, held: &mut Held) -> Mode {
        if self.session_path().exists() {
            *held = None;
            return Mode::SignedIn;
        }
        if held.is_none() {
            match Account::load(&self.dir) {
                Ok(a) if !a.has_details() => *held = Some(a),
                _ => return Mode::Undecided,
            }
        }
        Mode::SignedOut
    }

    fn load_with(&self, held: &mut Held) -> Result<Account> {
        self.mode_with(held);
        match held {
            Some(a) => Ok(a.clone()),
            None => Account::load(&self.dir),
        }
    }

    fn save_with(&self, held: &mut Held, a: &Account) -> Result<()> {
        let mode = self.mode_with(held);
        if let Some(old) = held {
            let local = a.local_only();
            if local != old.local_only() {
                local.save(&self.dir)?;
            }
            old.clone_from(a);
            old.trim();
            return Ok(());
        }
        let old = self.readable()?;
        if mode == Mode::SignedIn && !Account::path(&self.dir).exists() {
            // The account's copy is still to come back (see `read_session`).
            // What is saved before that must not go over it.
            if let Some(s) = self.read_session() {
                self.write_session(&s)?;
            }
        } else if mode == Mode::SignedIn
            && old.synced() != a.synced()
            && let Some(mut s) = self.read_session()
            && !s.pending
        {
            // First, so a crash in between cannot lose the change.
            s.pending = true;
            self.write_session(&s)?;
        }
        a.save(&self.dir)
    }

    /// The file as it is. One that cannot be read is never written over.
    fn readable(&self) -> Result<Account> {
        Account::load(&self.dir).context("your details were not saved, fix or delete the file")
    }

    fn read_session(&self) -> Option<Session> {
        let text = std::fs::read_to_string(self.session_path()).ok()?;
        let mut s: Session = toml::from_str(&text).ok()?;
        if !Account::path(&self.dir).exists() {
            // Signing in always writes that file, so the player deleted it,
            // for example because it was broken. Nothing of the account is
            // here any more, and nothing is not a change to send.
            s.revision = 0;
            s.pending = false;
        }
        Some(s)
    }

    fn write_session(&self, s: &Session) -> Result<()> {
        let text = format!(
            "# Keeps CS Clipper signed in to your account: do not share this file.\n\n{}",
            toml::to_string_pretty(s).expect("session serializes")
        );
        write_private(&self.session_path(), text.as_bytes())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::fetch::account::tests::full;

    pub(crate) fn session() -> Session {
        Session {
            token: "TOKEN-TOKEN-TOKEN".into(),
            email: "a@example.com".into(),
            revision: 2,
            ..Default::default()
        }
    }

    /// Everything in the folder, as text.
    pub(crate) fn on_disk(dir: &Path) -> String {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap())
            .collect()
    }

    #[test]
    fn signed_out_details_never_touch_the_disk() {
        let dir = tempfile::tempdir().unwrap();
        let s = AccountStore::open(dir.path());
        assert_eq!(s.mode(), Mode::SignedOut);
        s.save(&full()).unwrap();
        assert_eq!(s.load().unwrap(), full());
        // Work in the background sees the same memory.
        assert_eq!(s.clone().load().unwrap(), full());
        s.clone()
            .update(|a| a.last_share_code = "CSGO-new".into())
            .unwrap();
        assert_eq!(s.load().unwrap().last_share_code, "CSGO-new");
        let text = on_disk(dir.path());
        for private in ["76561198000000001", "ABCD-EFGHI-JKLM", "CSGO-", "APIKEY"] {
            assert!(!text.contains(private), "{private}");
        }
        let next = AccountStore::open(dir.path());
        assert_eq!(next.mode(), Mode::SignedOut);
        assert_eq!(next.load().unwrap(), full().local_only());
    }

    #[test]
    fn details_alone_make_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let s = AccountStore::open(dir.path());
        s.update(|a| a.steamid = " 76561198000000001 ".into())
            .unwrap();
        assert_eq!(s.load().unwrap().steamid, "76561198000000001");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn an_old_file_waits_for_a_choice() {
        let dir = tempfile::tempdir().unwrap();
        full().save(dir.path()).unwrap();
        let before = on_disk(dir.path());
        for _ in 0..2 {
            let s = AccountStore::open(dir.path());
            assert_eq!(s.mode(), Mode::Undecided);
            assert_eq!(s.load().unwrap(), full());
            assert_eq!(on_disk(dir.path()), before);
        }
        let s = AccountStore::open(dir.path());
        // Until then the file keeps working as it did.
        s.update(|a| a.hud = "full".into()).unwrap();
        assert_eq!(Account::load(dir.path()).unwrap().hud, "full");
        s.update(|a| a.hud = full().hud).unwrap();

        s.sign_out(true).unwrap();
        assert_eq!(s.mode(), Mode::SignedOut);
        assert_eq!(s.load().unwrap(), full());
        assert_eq!(Account::load(dir.path()).unwrap(), full().local_only());
        assert_eq!(AccountStore::open(dir.path()).mode(), Mode::SignedOut);
    }

    #[test]
    fn signed_in_keeps_everything_and_marks_changes() {
        let dir = tempfile::tempdir().unwrap();
        AccountStore::open(dir.path())
            .sign_in(session(), &full())
            .unwrap();
        let s = AccountStore::open(dir.path());
        assert_eq!(s.mode(), Mode::SignedIn);
        assert_eq!(s.load().unwrap(), full());
        assert_eq!(s.session(), Some(session()));

        s.update(|a| a.clips_dir = "elsewhere".into()).unwrap();
        assert!(!s.session().unwrap().pending);
        s.update(|a| a.hud = "full".into()).unwrap();
        assert!(s.session().unwrap().pending);
        assert_eq!(Account::load(dir.path()).unwrap().hud, "full");
        assert!(!format!("{:?}", s.session()).contains("TOKEN"));
    }

    #[test]
    fn sign_out_empties_the_app_unless_told() {
        for (keep, left) in [(false, full().local_only()), (true, full())] {
            let dir = tempfile::tempdir().unwrap();
            let s = AccountStore::open(dir.path());
            s.sign_in(session(), &full()).unwrap();
            s.sign_out(keep).unwrap();
            assert_eq!(s.mode(), Mode::SignedOut);
            assert_eq!(s.session(), None);
            assert_eq!(s.load().unwrap(), left);
            let text = on_disk(dir.path());
            assert!(!text.contains("76561198000000001") && !text.contains("TOKEN"));
        }
    }

    #[test]
    fn a_sync_that_ends_late_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let s = AccountStore::open(dir.path());
        s.sign_in(session(), &full()).unwrap();
        let token = session().token;
        // A change made here while the answer was on its way wins.
        s.update(|a| a.hud = "full".into()).unwrap();
        assert!(!s.received(&token, 9, &Synced::default()).unwrap());
        assert_eq!(s.load().unwrap().hud, "full");
        // What was sent is not what is here any more: still to be sent.
        s.sent(&token, 3, &full().synced()).unwrap();
        let now = s.session().unwrap();
        assert_eq!((now.revision, now.pending), (3, true));
        s.sent(&token, 4, &s.load().unwrap().synced()).unwrap();
        assert!(!s.session().unwrap().pending);
        assert!(s.received(&token, 9, &full().synced()).unwrap());
        assert_eq!(s.load().unwrap(), full());
        assert_eq!(s.session().unwrap().revision, 9);

        // Signed out meanwhile: nothing comes back.
        s.sign_out(false).unwrap();
        s.sent(&token, 10, &full().synced()).unwrap();
        assert!(!s.received(&token, 10, &full().synced()).unwrap());
        assert!(!s.update_session(&token, |n| n.expired = true).unwrap());
        assert_eq!(s.mode(), Mode::SignedOut);
        assert_eq!(s.load().unwrap(), full().local_only());
    }

    #[test]
    fn signing_in_or_out_elsewhere_is_noticed() {
        // The command line and the app can be open at the same time.
        let dir = tempfile::tempdir().unwrap();
        let app = AccountStore::open(dir.path());
        app.update(|a| a.hud = "full".into()).unwrap();
        AccountStore::open(dir.path())
            .sign_in(session(), &full())
            .unwrap();
        assert_eq!(app.mode(), Mode::SignedIn);
        app.update(|a| a.clips_dir = "x".into()).unwrap();
        assert_eq!(app.load().unwrap().steamid, full().steamid);
        AccountStore::open(dir.path()).sign_out(false).unwrap();
        assert_eq!(app.mode(), Mode::SignedOut);
        app.save(&full()).unwrap();
        assert!(!on_disk(dir.path()).contains("76561198000000001"));
    }

    #[test]
    fn broken_files_are_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let account = Account::path(dir.path());
        std::fs::write(&account, "steamid = [broken").unwrap();
        let s = AccountStore::open(dir.path());
        assert_eq!(s.mode(), Mode::Undecided);
        assert!(s.load().is_err());
        assert!(s.save(&full()).is_err());
        assert!(s.update(|_| {}).is_err());
        assert!(s.sign_out(true).is_err());
        assert!(s.sign_in(session(), &full()).is_err());
        assert_eq!(on_disk(dir.path()), "steamid = [broken");

        std::fs::remove_file(&account).unwrap();
        full().save(dir.path()).unwrap();
        std::fs::write(dir.path().join(SESSION_FILE), "token = [broken").unwrap();
        let before = on_disk(dir.path());
        let s = AccountStore::open(dir.path());
        assert_eq!(s.mode(), Mode::SignedIn);
        assert_eq!(s.session(), None);
        assert_eq!(s.load().unwrap(), full());
        s.save(&full()).unwrap();
        assert_eq!(on_disk(dir.path()), before);
    }

    #[cfg(unix)]
    #[test]
    fn session_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let s = AccountStore::open(dir.path());
        s.sign_in(session(), &full()).unwrap();
        let meta = std::fs::metadata(dir.path().join(SESSION_FILE)).unwrap();
        assert_eq!(meta.permissions().mode() & 0o077, 0);
    }
}
