//! Taking the details of a player without an account to the copy of the app
//! that starts in this one's place. They are in memory only, so they go
//! through a pipe: arguments and files can be read by others.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use cs2_clipper::fetch::{Account, AccountStore, Mode};

/// Tells the new copy that details come on its standard input.
pub const FLAG: &str = "--handover";

/// Start `exe` in place of this app.
pub fn start(exe: &Path, store: &AccountStore) -> std::io::Result<()> {
    let mut cmd = Command::new(exe);
    let Some(details) = pack(store) else {
        return cmd.spawn().map(|_| ());
    };
    let mut child = cmd.arg(FLAG).stdin(Stdio::piped()).spawn()?;
    if let Some(mut pipe) = child.stdin.take() {
        // The new copy runs already; without the details it starts empty.
        let _ = pipe.write_all(details.as_bytes());
    }
    Ok(())
}

/// What the new copy cannot read from the disk itself.
fn pack(store: &AccountStore) -> Option<String> {
    if store.mode() != Mode::SignedOut {
        return None;
    }
    let a = store.load().ok().filter(Account::has_details)?;
    toml::to_string(&a).ok()
}

/// Take over what the copy before this one had.
pub fn take(reader: impl Read, store: &AccountStore) {
    let mut text = String::new();
    if reader.take(1 << 20).read_to_string(&mut text).is_err() || store.mode() != Mode::SignedOut {
        return;
    }
    if let Ok(a) = toml::from_str::<Account>(&text)
        && a.has_details()
    {
        let _ = store.save(&a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cs2_clipper::fetch::Session;

    fn details() -> Account {
        Account {
            steamid: "76561198000000001".into(),
            auth_code: "AAAA-BBBBB-CCCC".into(),
            clips_dir: "D:/clips".into(),
            overlay: Some(Default::default()),
            ..Default::default()
        }
    }

    fn on_disk(dir: &Path) -> String {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap())
            .collect()
    }

    #[test]
    fn details_cross_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let old = AccountStore::open(dir.path());
        old.save(&details()).unwrap();
        let sent = pack(&old).unwrap();
        let new = AccountStore::open(dir.path());
        take(sent.as_bytes(), &new);
        assert_eq!(new.load().unwrap(), details());
        assert!(!on_disk(dir.path()).contains("76561198000000001"));
    }

    #[test]
    fn a_broken_handover_starts_empty() {
        let dir = tempfile::tempdir().unwrap();
        let store = AccountStore::open(dir.path());
        store.save(&details().local_only()).unwrap();
        for sent in [&b""[..], b"steamid = [", b"\xff\xfe\x00", b"steamid = 5"] {
            let new = AccountStore::open(dir.path());
            take(sent, &new);
            assert_eq!(new.load().unwrap(), details().local_only());
        }
    }

    #[test]
    fn signed_in_hands_nothing_over() {
        // The new copy reads the file, as this one did.
        let dir = tempfile::tempdir().unwrap();
        details().save(dir.path()).unwrap();
        let store = AccountStore::open(dir.path());
        assert_eq!(pack(&store), None);
        let session = Session {
            token: "TOKEN".into(),
            ..Default::default()
        };
        store.sign_in(session, &details()).unwrap();
        assert_eq!(pack(&store), None);
        // Nor does what is handed over replace a file.
        let mut other = details();
        other.steamid = "76561198000000002".into();
        let sent = toml::to_string(&other).unwrap();
        take(sent.as_bytes(), &store);
        assert_eq!(store.load().unwrap(), details());

        let empty = tempfile::tempdir().unwrap();
        assert_eq!(pack(&AccountStore::open(empty.path())), None);
    }
}
