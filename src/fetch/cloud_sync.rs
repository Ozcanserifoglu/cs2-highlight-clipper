//! Keeping the details on this PC and in the e-mail account the same.
//!
//! The PC works on its own files. A change is marked in the session and sent
//! when the server can be reached; when nothing waits here, newer settings
//! from another PC come in.

use anyhow::Result;

use super::account::Synced;
use super::cloud::{Cloud, CloudError, Login};
use super::store::{AccountStore, Mode, Session};

#[derive(Debug)]
pub enum AfterLogin {
    Done,
    /// The account and this PC have different details: ask, then [`choose`].
    Choose(Box<Login>),
}

/// Which details stay when they differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    ThisPc,
    Account,
}

/// Sign in here. Writes nothing when the player has to choose first.
pub fn finish_login(store: &AccountStore, login: Login) -> Result<AfterLogin> {
    let here = store.load()?.synced();
    let nothing = Synced::default();
    let there = login.remote.settings.as_ref().unwrap_or(&nothing);
    // Signing in again to the same account: known who changed something last.
    let again = store.session().filter(|s| s.email == login.email);
    let keep = if *there == here || *there == nothing {
        Keep::ThisPc
    } else if here == nothing || again.as_ref().is_some_and(|s| !s.pending) {
        Keep::Account
    } else if again.is_some_and(|s| s.revision == login.remote.revision) {
        Keep::ThisPc
    } else {
        return Ok(AfterLogin::Choose(Box::new(login)));
    };
    choose(store, login, keep)?;
    Ok(AfterLogin::Done)
}

/// Sign in here with the details the player picked.
pub fn choose(store: &AccountStore, login: Login, keep: Keep) -> Result<()> {
    let mut a = store.load()?;
    let there = login.remote.settings.unwrap_or_default();
    if keep == Keep::Account {
        a.apply(&there);
    }
    let session = Session {
        token: login.token,
        email: login.email,
        news: login.remote.news,
        revision: login.remote.revision,
        // The account's own set needs no sending, even when this version could
        // not read all of it.
        pending: keep == Keep::ThisPc && a.synced() != there,
        expired: false,
    };
    store.sign_in(session, &a)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncDone {
    Nothing,
    Sent,
    Received,
}

/// Send what changed here, or else take over what is newer in the account.
/// Asks the server nothing without an account.
pub fn sync(store: &AccountStore, cloud: &Cloud) -> Result<SyncDone, CloudError> {
    let Some(s) = store.session() else {
        return Ok(SyncDone::Nothing);
    };
    if s.expired {
        return Err(CloudError::SignedOut);
    }
    let done = if s.pending {
        send(store, cloud, &s)
    } else {
        receive(store, cloud, &s)
    };
    note_end(store, &s.token, done)
}

/// Remember when the server says the session is over. The files stay:
/// signing in again goes on from here.
fn note_end<T>(
    store: &AccountStore,
    token: &str,
    answer: Result<T, CloudError>,
) -> Result<T, CloudError> {
    if matches!(answer, Err(CloudError::SignedOut)) {
        store
            .update_session(token, |s| s.expired = true)
            .map_err(here)?;
    }
    answer
}

/// Agree to mail about new versions, or take that back.
pub fn set_news(store: &AccountStore, cloud: &Cloud, news: bool) -> Result<(), CloudError> {
    let s = store.session().ok_or(CloudError::SignedOut)?;
    let news = note_end(store, &s.token, cloud.set_news(&s.token, news))?;
    store
        .update_session(&s.token, |s| s.news = news)
        .map_err(here)?;
    Ok(())
}

fn send(store: &AccountStore, cloud: &Cloud, s: &Session) -> Result<SyncDone, CloudError> {
    let now = store.load().map_err(here)?.synced();
    let revision = cloud.put_settings(&s.token, &now)?;
    store.sent(&s.token, revision, &now).map_err(here)?;
    Ok(SyncDone::Sent)
}

fn receive(store: &AccountStore, cloud: &Cloud, s: &Session) -> Result<SyncDone, CloudError> {
    let remote = cloud.settings(&s.token)?;
    if remote.settings.is_none() && store.load().map_err(here)?.synced() != Synced::default() {
        return send(store, cloud, s);
    }
    if remote.news != s.news {
        store
            .update_session(&s.token, |s| s.news = remote.news)
            .map_err(here)?;
    }
    if let Some(settings) = remote.settings
        && remote.revision > s.revision
        && store
            .received(&s.token, remote.revision, &settings)
            .map_err(here)?
    {
        return Ok(SyncDone::Received);
    }
    Ok(SyncDone::Nothing)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignOutError {
    /// The last changes are not in the account yet and would be lost.
    Unsent,
    Other(String),
}

/// Sign out on this PC and take the details off it. `anyway` also when the
/// last changes could not be sent.
pub fn sign_out(store: &AccountStore, cloud: &Cloud, anyway: bool) -> Result<(), SignOutError> {
    // Without a readable session nobody knows whether something waits.
    let pending = || match store.session() {
        Some(s) => s.pending,
        None => store.mode() == Mode::SignedIn,
    };
    if pending() {
        let _ = sync(store, cloud);
        if pending() && !anyway {
            return Err(SignOutError::Unsent);
        }
    }
    let session = store.session();
    store
        .sign_out(false)
        .map_err(|e| SignOutError::Other(format!("{e:#}")))?;
    if let Some(s) = session.filter(|s| !s.expired) {
        // Without an answer the session stays on the server, but its token is
        // gone from this PC.
        let _ = cloud.logout(&s.token);
    }
    Ok(())
}

/// Delete the account for good. The details stay in the app until it closes.
pub fn delete_account(store: &AccountStore, cloud: &Cloud) -> Result<(), CloudError> {
    let s = store.session().ok_or(CloudError::SignedOut)?;
    note_end(store, &s.token, cloud.delete_account(&s.token))?;
    store.sign_out(true).map_err(here)
}

fn here(e: anyhow::Error) -> CloudError {
    CloudError::Here(format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use serde_json::json;

    use super::*;
    use crate::fetch::account::tests::full;
    use crate::fetch::cloud::tests::{FakeServer, TOKEN};
    use crate::fetch::store::tests::on_disk;
    use crate::fetch::{Account, Remote};

    /// What the server has: the revision, and the settings when there are any.
    type Saved = Arc<Mutex<(u64, Option<Synced>)>>;

    fn saved(revision: u64, settings: Option<Synced>) -> Saved {
        Arc::new(Mutex::new((revision, settings)))
    }

    /// A server that keeps settings. `during_put` runs while it saves.
    fn server(has: &Saved, mut during_put: impl FnMut() + Send + 'static) -> FakeServer {
        let has = has.clone();
        FakeServer::new(move |c| {
            assert_eq!(c.token.as_deref(), Some(TOKEN));
            let body = match c.method.as_str() {
                "PUT" => {
                    let sent = c.body.as_ref().unwrap()["settings"].clone();
                    let mut has = has.lock().unwrap();
                    *has = (has.0 + 1, Some(serde_json::from_value(sent).unwrap()));
                    during_put();
                    json!({"revision": has.0})
                }
                "GET" => {
                    let has = has.lock().unwrap();
                    json!({"revision": has.0, "settings": has.1, "news": true})
                }
                _ => json!({"ok": true}),
            };
            Some((200, body.to_string()))
        })
    }

    fn login(revision: u64, settings: Option<Synced>) -> Login {
        Login {
            token: TOKEN.into(),
            email: "a@example.com".into(),
            remote: Remote {
                revision,
                settings,
                news: true,
            },
        }
    }

    fn other() -> Synced {
        Synced {
            steamid: "76561198000000002".into(),
            hud: "full".into(),
            ..Default::default()
        }
    }

    /// Signed in with `full()` here and on the server, at revision 2.
    fn in_step(dir: &std::path::Path) -> (AccountStore, Saved) {
        full().save(dir).unwrap();
        let store = AccountStore::open(dir);
        let done = finish_login(&store, login(2, Some(full().synced()))).unwrap();
        assert!(matches!(done, AfterLogin::Done));
        (store, saved(2, Some(full().synced())))
    }

    #[test]
    fn first_login_sends_what_is_here() {
        let dir = tempfile::tempdir().unwrap();
        full().save(dir.path()).unwrap();
        let store = AccountStore::open(dir.path());
        let done = finish_login(&store, login(0, None)).unwrap();
        assert!(matches!(done, AfterLogin::Done));
        let s = store.session().unwrap();
        assert_eq!((s.pending, s.news, s.expired), (true, true, false));
        assert_eq!(store.load().unwrap(), full());

        let has = saved(0, None);
        let server = server(&has, || {});
        assert_eq!(sync(&store, &server.cloud()).unwrap(), SyncDone::Sent);
        assert_eq!(*has.lock().unwrap(), (1, Some(full().synced())));
        let s = store.session().unwrap();
        assert_eq!((s.pending, s.revision), (false, 1));
    }

    #[test]
    fn login_on_a_new_pc_brings_everything_back() {
        let dir = tempfile::tempdir().unwrap();
        let store = AccountStore::open(dir.path());
        store.update(|a| a.clips_dir = "here".into()).unwrap();
        finish_login(&store, login(3, Some(full().synced()))).unwrap();
        let a = store.load().unwrap();
        assert_eq!(a.synced(), full().synced());
        assert_eq!(a.clips_dir, "here");
        let s = store.session().unwrap();
        assert_eq!((s.pending, s.revision), (false, 3));
    }

    #[test]
    fn nothing_anywhere_sends_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let store = AccountStore::open(dir.path());
        finish_login(&store, login(0, None)).unwrap();
        assert_eq!(store.mode(), Mode::SignedIn);
        assert!(!store.session().unwrap().pending);
    }

    #[test]
    fn two_different_sets_ask_and_write_nothing() {
        for (keep, wins, pending) in [
            (Keep::ThisPc, full().synced(), true),
            (Keep::Account, other(), false),
        ] {
            let dir = tempfile::tempdir().unwrap();
            full().save(dir.path()).unwrap();
            let before = on_disk(dir.path());
            let store = AccountStore::open(dir.path());
            let AfterLogin::Choose(l) = finish_login(&store, login(4, Some(other()))).unwrap()
            else {
                panic!("nobody was asked");
            };
            assert_eq!(on_disk(dir.path()), before);
            assert_eq!(store.mode(), Mode::Undecided);

            choose(&store, *l, keep).unwrap();
            assert_eq!(store.load().unwrap().synced(), wins);
            assert_eq!(store.load().unwrap().clips_dir, full().clips_dir);
            let s = store.session().unwrap();
            assert_eq!((s.pending, s.revision), (pending, 4));
        }
    }

    #[test]
    fn signing_in_again_asks_nothing() {
        // The session ended. Whoever changed something since then is newer.
        for (change_here, revision, wins) in [(false, 5, "full"), (true, 2, "here")] {
            let dir = tempfile::tempdir().unwrap();
            let (store, _) = in_step(dir.path());
            store.update_session(TOKEN, |s| s.expired = true).unwrap();
            let mut there = full().synced();
            if change_here {
                store.update(|a| a.hud = "here".into()).unwrap();
            } else {
                there.hud = "full".into();
            }
            let done = finish_login(&store, login(revision, Some(there))).unwrap();
            assert!(matches!(done, AfterLogin::Done));
            assert_eq!(store.load().unwrap().hud, wins);
            let s = store.session().unwrap();
            assert_eq!((s.pending, s.expired), (change_here, false));
        }
        // Another address is another account.
        let dir = tempfile::tempdir().unwrap();
        let (store, _) = in_step(dir.path());
        let mut l = login(5, Some(other()));
        l.email = "b@example.com".into();
        let done = finish_login(&store, l).unwrap();
        assert!(matches!(done, AfterLogin::Choose(_)));
    }

    #[test]
    fn a_change_during_the_upload_is_sent_next() {
        let dir = tempfile::tempdir().unwrap();
        let (store, has) = in_step(dir.path());
        store.update(|a| a.hud = "first".into()).unwrap();
        let (typing, mut once) = (store.clone(), true);
        let server = server(&has, move || {
            if std::mem::take(&mut once) {
                typing.update(|a| a.hud = "second".into()).unwrap();
            }
        });
        assert_eq!(sync(&store, &server.cloud()).unwrap(), SyncDone::Sent);
        assert_eq!(has.lock().unwrap().1.as_ref().unwrap().hud, "first");
        assert!(store.session().unwrap().pending);
        assert_eq!(sync(&store, &server.cloud()).unwrap(), SyncDone::Sent);
        assert_eq!(has.lock().unwrap().1.as_ref().unwrap().hud, "second");
        let s = store.session().unwrap();
        assert_eq!((s.pending, s.revision), (false, 4));
    }

    #[test]
    fn newer_settings_arrive_and_older_do_not() {
        let dir = tempfile::tempdir().unwrap();
        let (store, has) = in_step(dir.path());
        let server = server(&has, || {});
        *has.lock().unwrap() = (2, Some(other()));
        assert_eq!(sync(&store, &server.cloud()).unwrap(), SyncDone::Nothing);
        assert_eq!(store.load().unwrap(), full());
        *has.lock().unwrap() = (3, Some(other()));
        assert_eq!(sync(&store, &server.cloud()).unwrap(), SyncDone::Received);
        assert_eq!(store.load().unwrap().synced(), other());
        assert_eq!(store.session().unwrap().revision, 3);
        assert_eq!(sync(&store, &server.cloud()).unwrap(), SyncDone::Nothing);
    }

    #[test]
    fn offline_changes_wait() {
        let dir = tempfile::tempdir().unwrap();
        let (store, _) = in_step(dir.path());
        store.update(|a| a.hud = "full".into()).unwrap();
        let before = on_disk(dir.path());
        let server = FakeServer::offline();
        let e = sync(&store, &server.cloud()).unwrap_err();
        assert_eq!(e, CloudError::Offline);
        assert_eq!(on_disk(dir.path()), before);
        assert!(store.session().unwrap().pending);
    }

    #[test]
    fn an_ended_session_deletes_nothing() {
        for pending in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let (store, _) = in_step(dir.path());
            if pending {
                store.update(|a| a.hud = "full".into()).unwrap();
            }
            let before = store.load().unwrap();
            let server = FakeServer::always(401, r#"{"error":"signed_out"}"#);
            for _ in 0..2 {
                let e = sync(&store, &server.cloud()).unwrap_err();
                assert_eq!(e, CloudError::SignedOut);
            }
            // It asks once, not on every change after that.
            assert_eq!(server.asked().len(), 1);
            let s = store.session().unwrap();
            assert_eq!((s.expired, s.pending), (true, pending));
            assert_eq!(Account::load(dir.path()).unwrap(), before);
        }
        for news in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let (store, _) = in_step(dir.path());
            let server = FakeServer::always(401, r#"{"error":"signed_out"}"#);
            let e = if news {
                set_news(&store, &server.cloud(), true).unwrap_err()
            } else {
                delete_account(&store, &server.cloud()).unwrap_err()
            };
            assert_eq!(e, CloudError::SignedOut);
            assert!(store.session().unwrap().expired);
            assert_eq!(store.load().unwrap(), full());
        }
    }

    #[test]
    fn without_an_account_nobody_is_asked() {
        let dir = tempfile::tempdir().unwrap();
        let store = AccountStore::open(dir.path());
        store.save(&full()).unwrap();
        let server = FakeServer::offline();
        assert_eq!(sync(&store, &server.cloud()).unwrap(), SyncDone::Nothing);
        sign_out(&store, &server.cloud(), false).unwrap();
        assert!(server.asked().is_empty());
        assert_eq!(store.load().unwrap(), full().local_only());
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_sent() {
        let dir = tempfile::tempdir().unwrap();
        let (store, has) = in_step(dir.path());
        store.update(|a| a.hud = "full".into()).unwrap();
        std::fs::write(Account::path(dir.path()), "auth_code = \"ABCD-EFGHI").unwrap();
        let e = sync(&store, &server(&has, || {}).cloud()).unwrap_err();
        assert!(matches!(e, CloudError::Here(_)));
        assert!(!format!("{e} {e:?}").contains("ABCD"), "{e}");
        assert_eq!(has.lock().unwrap().0, 2);
    }

    #[test]
    fn signing_out_sends_the_last_changes_first() {
        let dir = tempfile::tempdir().unwrap();
        let (store, has) = in_step(dir.path());
        store.update(|a| a.hud = "full".into()).unwrap();
        let server = server(&has, || {});
        sign_out(&store, &server.cloud(), false).unwrap();
        assert_eq!(server.asked(), ["PUT /v1/settings", "POST /v1/logout"]);
        assert_eq!(has.lock().unwrap().1.as_ref().unwrap().hud, "full");
        assert_eq!(store.mode(), Mode::SignedOut);
        assert_eq!(store.load().unwrap(), full().local_only());
    }

    #[test]
    fn signing_out_offline_warns_first() {
        let dir = tempfile::tempdir().unwrap();
        let (store, _) = in_step(dir.path());
        store.update(|a| a.hud = "full".into()).unwrap();
        let before = on_disk(dir.path());
        let server = FakeServer::offline();
        let e = sign_out(&store, &server.cloud(), false).unwrap_err();
        assert_eq!(e, SignOutError::Unsent);
        assert_eq!(on_disk(dir.path()), before);
        sign_out(&store, &server.cloud(), true).unwrap();
        assert_eq!(store.load().unwrap(), full().local_only());
        assert_eq!(store.session(), None);
    }

    #[test]
    fn a_deleted_file_comes_back_from_the_account() {
        // What the app tells the player to do with a file it cannot read.
        for (change_before, change_after) in [(false, false), (true, false), (false, true)] {
            let dir = tempfile::tempdir().unwrap();
            let (store, has) = in_step(dir.path());
            if change_before {
                store.update(|a| a.hud = "full".into()).unwrap();
            }
            std::fs::remove_file(Account::path(dir.path())).unwrap();
            if change_after {
                store.update(|a| a.hud = "full".into()).unwrap();
            }
            let server = server(&has, || {});
            assert_eq!(sync(&store, &server.cloud()).unwrap(), SyncDone::Received);
            assert_eq!(server.asked(), ["GET /v1/settings"]);
            assert_eq!(store.load().unwrap().synced(), full().synced());
            assert_eq!(store.session().unwrap().revision, 2);
        }
        // Nothing there to bring back: what is here goes.
        let dir = tempfile::tempdir().unwrap();
        let (store, _) = in_step(dir.path());
        std::fs::remove_file(Account::path(dir.path())).unwrap();
        store.update(|a| a.hud = "full".into()).unwrap();
        let has = saved(0, None);
        let server = server(&has, || {});
        assert_eq!(sync(&store, &server.cloud()).unwrap(), SyncDone::Sent);
        assert_eq!(has.lock().unwrap().1.as_ref().unwrap().hud, "full");
    }

    #[test]
    fn a_session_that_cannot_be_read_warns_before_sign_out() {
        let dir = tempfile::tempdir().unwrap();
        let (store, _) = in_step(dir.path());
        store.update(|a| a.hud = "full".into()).unwrap();
        std::fs::write(dir.path().join("session.toml"), "token = [broken").unwrap();
        let before = on_disk(dir.path());
        let server = FakeServer::offline();
        let e = sign_out(&store, &server.cloud(), false).unwrap_err();
        assert_eq!(e, SignOutError::Unsent);
        assert_eq!(on_disk(dir.path()), before);
        sign_out(&store, &server.cloud(), true).unwrap();
        assert_eq!(store.mode(), Mode::SignedOut);
    }

    #[test]
    fn an_overlay_from_a_newer_version_leaves_this_one() {
        let dir = tempfile::tempdir().unwrap();
        let (store, _) = in_step(dir.path());
        let mut there = serde_json::to_value(full().synced()).unwrap();
        there["hud"] = json!("full");
        there["overlay"] = json!({"look": "hologram"});
        let text = json!({"revision": 5, "settings": there, "news": true}).to_string();
        let server = FakeServer::always(200, &text);
        assert_eq!(sync(&store, &server.cloud()).unwrap(), SyncDone::Received);
        let a = store.load().unwrap();
        assert_eq!((a.hud.as_str(), a.overlay), ("full", full().overlay));

        // Signing in on a new PC does not send the loss back either.
        let dir = tempfile::tempdir().unwrap();
        let store = AccountStore::open(dir.path());
        let remote = server.cloud().settings(TOKEN).unwrap();
        finish_login(&store, login(5, remote.settings)).unwrap();
        assert!(!store.session().unwrap().pending);
    }

    #[test]
    fn deleting_offline_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (store, _) = in_step(dir.path());
        let before = on_disk(dir.path());
        let e = delete_account(&store, &FakeServer::offline().cloud()).unwrap_err();
        assert_eq!(e, CloudError::Offline);
        assert_eq!(store.mode(), Mode::SignedIn);
        assert_eq!(on_disk(dir.path()), before);
    }

    #[test]
    fn deleting_keeps_details_until_close() {
        let dir = tempfile::tempdir().unwrap();
        let (store, has) = in_step(dir.path());
        let server = server(&has, || {});
        delete_account(&store, &server.cloud()).unwrap();
        assert_eq!(server.asked(), ["DELETE /v1/account"]);
        assert_eq!(store.mode(), Mode::SignedOut);
        assert_eq!(store.load().unwrap(), full());
        assert_eq!(Account::load(dir.path()).unwrap(), full().local_only());
    }
}
