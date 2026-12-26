//! `account.toml`: the player's Steam details and where demos go.

use std::fmt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

pub const ACCOUNT_FILE: &str = "account.toml";

/// Folder for `account.toml`, `library.json` and (by default) the demos.
///
/// `CS2CLIP_HOME` wins when set. Otherwise `%APPDATA%\cs2clip` on Windows,
/// `~/Library/Application Support/cs2clip` on macOS and
/// `$XDG_CONFIG_HOME/cs2clip` (or `~/.config/cs2clip`) elsewhere.
pub fn app_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("CS2CLIP_HOME") {
        return PathBuf::from(p);
    }
    let home = || {
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
    };
    if cfg!(windows) {
        if let Some(p) = std::env::var_os("APPDATA") {
            return PathBuf::from(p).join("cs2clip");
        }
        return home().join("AppData").join("Roaming").join("cs2clip");
    }
    if cfg!(target_os = "macos") {
        return home()
            .join("Library")
            .join("Application Support")
            .join("cs2clip");
    }
    match std::env::var_os("XDG_CONFIG_HOME") {
        Some(p) if !p.is_empty() => PathBuf::from(p).join("cs2clip"),
        _ => home().join(".config").join("cs2clip"),
    }
}

/// The CS Clipper relay on Cloudflare, used when nothing else is set.
pub const DEFAULT_STEAM_RELAY: &str = "https://csclipper-steam.serifogluozcan.workers.dev";

/// The CS Clipper relay that asks Steam with its own API key, so players
/// need none. `CS2CLIP_STEAM_RELAY` at run time wins over the address built
/// in at compile time (the repository variable `STEAM_RELAY_URL`), and both
/// win over [`DEFAULT_STEAM_RELAY`].
pub fn steam_relay() -> Option<String> {
    relay_from(
        std::env::var("CS2CLIP_STEAM_RELAY").ok().as_deref(),
        option_env!("CS2CLIP_STEAM_RELAY"),
    )
}

fn relay_from(run_time: Option<&str>, built_in: Option<&str>) -> Option<String> {
    [run_time, built_in, Some(DEFAULT_STEAM_RELAY)]
        .into_iter()
        .flatten()
        .map(|s| s.trim().trim_end_matches('/'))
        .find(|s| !s.is_empty())
        .map(str::to_string)
        .filter(|s| s.starts_with("https://") || s.starts_with("http://127.0.0.1"))
}

/// The user's Downloads folder, the usual place FACEIT demos land.
pub fn downloads_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .filter(|_| cfg!(windows))
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join("Downloads")
}

/// Everything the fetcher needs to know about the player. Kept in
/// `account.toml` in [`app_dir`]. The API key and auth code are secrets:
/// `Debug` hides them and nothing here logs them.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    /// Steam Web API key, from steamcommunity.com/dev/apikey.
    pub steam_api_key: String,
    /// SteamID64 of the player, 17 digits starting with 7656119.
    pub steamid: String,
    /// Match history authentication code (Steam Support, CS2 match history).
    pub auth_code: String,
    /// Share code of the newest match we know about. The fetcher moves it
    /// forward on its own.
    pub last_share_code: String,
    /// Where downloaded demos go. Empty: `<app dir>/demos`.
    pub demos_dir: String,
    /// Folder to watch for downloaded demos. Empty: the Downloads folder.
    pub watch_dir: String,
    /// CS2 network console (launch option -netconport). Empty: 127.0.0.1:2121.
    pub cs2_console: String,
    /// Where recordings and finished videos go. Empty: `<app dir>/clips`.
    pub clips_dir: String,
    /// Make clips of new matches on its own while the player is away.
    pub auto_clips: bool,
    /// The player said "Not now" to installing the app.
    pub install_hidden: bool,
    /// The player has read that details go when the app closes.
    pub close_told: bool,
    /// What CS2 draws over the clips (`kill_feed`, `hidden`, `full`).
    /// Empty: the `[capture]` setting.
    pub hud: String,
    /// Leave out the quiet time between kills. None: the `[finish]` setting.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cut: Option<bool>,
    /// What was picked on the Overlay page. None: the `[finish.overlay]`
    /// setting.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
    pub overlay: Option<crate::overlay::Overlay>,
}

/// The part of an [`Account`] that an e-mail account keeps, so another PC can
/// have it too. Folders, the API key and the console address belong to this
/// PC and are not in it.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Synced {
    pub steamid: String,
    pub auth_code: String,
    pub last_share_code: String,
    pub hud: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cut: Option<bool>,
    /// Without the path of the watermark picture, a file on one PC.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
    pub overlay: Option<crate::overlay::Overlay>,
    /// The account has an overlay that this version cannot read.
    #[serde(skip)]
    pub overlay_unread: bool,
}

impl Synced {
    /// As the account server keeps it.
    pub fn from_json(json: serde_json::Value) -> serde_json::Result<Synced> {
        let has_overlay = json.get("overlay").is_some_and(|o| !o.is_null());
        let mut s: Synced = serde_json::from_value(json)?;
        s.overlay_unread = has_overlay && s.overlay.is_none();
        Ok(s)
    }
}

impl fmt::Debug for Synced {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Synced").finish_non_exhaustive()
    }
}

/// An overlay this version cannot read (written by a newer one, say) counts
/// as none, so it never keeps the rest of the account from loading.
fn lenient<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<crate::overlay::Overlay>, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).ok())
}

impl fmt::Debug for Account {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hidden = |s: &str| if s.is_empty() { "" } else { "<set>" };
        f.debug_struct("Account")
            .field("steam_api_key", &hidden(&self.steam_api_key))
            .field("steamid", &self.steamid)
            .field("auth_code", &hidden(&self.auth_code))
            .field("last_share_code", &self.last_share_code)
            .field("demos_dir", &self.demos_dir)
            .field("watch_dir", &self.watch_dir)
            .field("cs2_console", &self.cs2_console)
            .field("clips_dir", &self.clips_dir)
            .field("auto_clips", &self.auto_clips)
            .field("install_hidden", &self.install_hidden)
            .field("close_told", &self.close_told)
            .field("hud", &self.hud)
            .field("cut", &self.cut)
            .field("overlay", &self.overlay)
            .finish()
    }
}

impl Account {
    pub fn path(dir: &Path) -> PathBuf {
        dir.join(ACCOUNT_FILE)
    }

    /// Load `account.toml` from `dir`. A missing file gives an empty account.
    pub fn load(dir: &Path) -> Result<Account> {
        let path = Self::path(dir);
        if !path.exists() {
            return Ok(Account::default());
        }
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        // The parser's own message quotes the line, and that can be a secret.
        let mut a: Account = toml::from_str(&text).map_err(|e| {
            let at = e.span().map_or(0, |s| s.start.min(text.len()));
            let line = text.as_bytes()[..at]
                .iter()
                .filter(|&&b| b == b'\n')
                .count()
                + 1;
            anyhow!("parsing {}: line {line} cannot be read", path.display())
        })?;
        a.trim();
        Ok(a)
    }

    /// Write `account.toml`, readable only by the user on Unix.
    pub fn save(&self, dir: &Path) -> Result<()> {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let path = Self::path(dir);
        let text = format!(
            "# cs2clip account settings. Holds your Steam Web API key and match\n\
             # history auth code: do not share this file or commit it anywhere.\n\n{}",
            toml::to_string_pretty(self).expect("account serializes")
        );
        write_private(&path, text.as_bytes())
    }

    /// What an e-mail account keeps of this.
    pub fn synced(&self) -> Synced {
        let mut overlay = self.overlay.clone();
        if let Some(o) = &mut overlay {
            o.watermark.image.clear();
        }
        Synced {
            steamid: self.steamid.clone(),
            auth_code: self.auth_code.clone(),
            last_share_code: self.last_share_code.clone(),
            hud: self.hud.clone(),
            cut: self.cut,
            overlay,
            overlay_unread: false,
        }
    }

    /// Take over what an e-mail account keeps. What belongs to this PC stays.
    pub fn apply(&mut self, s: &Synced) {
        self.steamid.clone_from(&s.steamid);
        self.auth_code.clone_from(&s.auth_code);
        self.last_share_code.clone_from(&s.last_share_code);
        self.hud.clone_from(&s.hud);
        self.cut = s.cut;
        if s.overlay_unread {
            return;
        }
        let picture = self.overlay.take().map(|o| o.watermark.image);
        self.overlay.clone_from(&s.overlay);
        if let Some(o) = &mut self.overlay {
            o.watermark.image = picture.unwrap_or_default();
        }
    }

    /// The part that stays on this PC without an e-mail account: where files
    /// go, and which questions were answered.
    pub fn local_only(&self) -> Account {
        Account {
            demos_dir: self.demos_dir.clone(),
            watch_dir: self.watch_dir.clone(),
            clips_dir: self.clips_dir.clone(),
            install_hidden: self.install_hidden,
            close_told: self.close_told,
            ..Default::default()
        }
    }

    /// Whether there is anything a player without an account would lose.
    pub fn has_details(&self) -> bool {
        *self != self.local_only()
    }

    pub(crate) fn trim(&mut self) {
        for s in [
            &mut self.steam_api_key,
            &mut self.steamid,
            &mut self.auth_code,
            &mut self.last_share_code,
            &mut self.demos_dir,
            &mut self.watch_dir,
            &mut self.cs2_console,
            &mut self.clips_dir,
        ] {
            *s = s.trim().to_string();
        }
    }

    pub fn steamid64(&self) -> Result<u64> {
        let id: u64 = self
            .steamid
            .trim()
            .parse()
            .context("the SteamID64 should be a 17 digit number")?;
        if !(76_561_197_960_265_728..=76_561_202_255_233_023).contains(&id) {
            bail!("{id} does not look like a SteamID64 (17 digits starting with 7656119)");
        }
        Ok(id)
    }

    /// Fields still missing before a Steam check can run.
    pub fn missing_for_steam(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.steam_api_key.trim().is_empty() && steam_relay().is_none() {
            out.push("Steam Web API key");
        }
        if self.steamid.trim().is_empty() {
            out.push("SteamID64");
        }
        if self.auth_code.trim().is_empty() {
            out.push("match history auth code");
        }
        // The last share code may stay empty: the first check asks Steam
        // for the newest match instead.
        out
    }

    pub fn demos_dir(&self, app_dir: &Path) -> PathBuf {
        if self.demos_dir.trim().is_empty() {
            app_dir.join("demos")
        } else {
            PathBuf::from(self.demos_dir.trim())
        }
    }

    pub fn watch_dir(&self) -> PathBuf {
        if self.watch_dir.trim().is_empty() {
            downloads_dir()
        } else {
            PathBuf::from(self.watch_dir.trim())
        }
    }

    /// The settings to record with: `settings` with this player's choices.
    pub fn recording_settings(
        &self,
        settings: &crate::config::Settings,
    ) -> crate::config::Settings {
        let mut s = settings.clone();
        if let Some(h) = crate::capture::Hud::from_key(&self.hud) {
            s.capture.hud = h;
        }
        if let Some(cut) = self.cut {
            s.finish.cut = cut;
        }
        if let Some(o) = &self.overlay {
            s.finish.overlay = o.clone();
            s.finish.caption = true;
        }
        s
    }

    pub fn cs2_console_addr(&self) -> &str {
        match self.cs2_console.trim() {
            "" => "127.0.0.1:2121",
            a => a,
        }
    }

    pub fn clips_dir(&self, app_dir: &Path) -> PathBuf {
        if self.clips_dir.trim().is_empty() {
            app_dir.join("clips")
        } else {
            PathBuf::from(self.clips_dir.trim())
        }
    }

    /// Strings that must never show up in logs.
    pub fn secrets(&self) -> [&str; 2] {
        [self.steam_api_key.as_str(), self.auth_code.as_str()]
    }
}

/// Write a file through a temp file and a rename, so a crash never leaves
/// half a file. On Unix the file is made readable by the owner only.
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    {
        use std::io::Write;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts
            .open(&tmp)
            .with_context(|| format!("writing {}", tmp.display()))?;
        f.write_all(bytes)?;
        f.sync_all().ok();
    }
    std::fs::rename(&tmp, path).with_context(|| format!("writing {}", path.display()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An account with something in every field.
    pub(crate) fn full() -> Account {
        let mut overlay = crate::overlay::Overlay {
            size: 120,
            ..Default::default()
        };
        overlay.watermark.picture = crate::overlay::Picture::Image;
        overlay.watermark.image = "C:/me/logo.png".into();
        Account {
            steam_api_key: "APIKEY0123456789".into(),
            steamid: "76561198000000001".into(),
            auth_code: "ABCD-EFGHI-JKLM".into(),
            last_share_code: "CSGO-GADqf-jjyJ8-cSP2r-smZRo-TO2xK".into(),
            demos_dir: "d".into(),
            watch_dir: "w".into(),
            cs2_console: "127.0.0.1:2122".into(),
            clips_dir: "c".into(),
            auto_clips: true,
            install_hidden: true,
            close_told: true,
            hud: "hidden".into(),
            cut: Some(false),
            overlay: Some(overlay),
        }
    }

    #[test]
    fn local_only_keeps_folders_and_nothing_private() {
        let l = full().local_only();
        assert_eq!(
            (&*l.demos_dir, &*l.watch_dir, &*l.clips_dir),
            ("d", "w", "c")
        );
        assert!(l.install_hidden && l.close_told);
        let text = toml::to_string(&l).unwrap();
        for private in ["76561198000000001", "ABCD-EFGHI-JKLM", "CSGO-", "APIKEY"] {
            assert!(!text.contains(private), "{private}");
        }
        assert!(!l.has_details() && full().has_details());
        assert!(!l.auto_clips && l.overlay.is_none() && l.cs2_console.is_empty());
        assert!(l.hud.is_empty() && l.cut.is_none());
    }

    #[test]
    fn synced_leaves_out_what_belongs_to_this_pc() {
        let s = full().synced();
        let json = serde_json::to_string(&s).unwrap();
        for kept_here in ["APIKEY", "2122", "logo.png", "_dir", "auto_clips", "told"] {
            assert!(!json.contains(kept_here), "{kept_here}");
        }
        assert_eq!(serde_json::from_str::<Synced>(&json).unwrap(), s);
        assert_eq!(s.steamid, "76561198000000001");
        assert_eq!(s.cut, Some(false));
        assert_eq!(s.overlay.as_ref().unwrap().size, 120);
        assert!(!format!("{s:?}").contains("ABCD-EFGHI-JKLM"));
    }

    #[test]
    fn applying_keeps_this_pcs_picture_and_folders() {
        let mut other = full();
        other.steamid = "76561198000000002".into();
        other.clips_dir = "elsewhere".into();
        let o = other.overlay.as_mut().unwrap();
        o.size = 80;
        o.watermark.image = "D:/not/here.png".into();
        let mut a = full();
        a.apply(&other.synced());
        assert_eq!(a.steamid, "76561198000000002");
        let o = a.overlay.as_ref().unwrap();
        assert_eq!((o.size, &*o.watermark.image), (80, "C:/me/logo.png"));
        assert_eq!(a.synced(), other.synced());
        assert_eq!(
            (&*a.clips_dir, &*a.steam_api_key),
            ("c", "APIKEY0123456789")
        );
        assert_eq!(a.local_only(), full().local_only());
    }

    #[test]
    fn a_newer_overlay_does_not_break_the_rest() {
        for overlay in [r#"{"look":"hologram"}"#, "7", "null"] {
            let json = format!(r#"{{"steamid":"1","new_thing":[1],"overlay":{overlay}}}"#);
            let s: Synced = serde_json::from_str(&json).unwrap();
            assert_eq!(s.steamid, "1");
            assert!(s.overlay.is_none());
        }
    }

    fn filled() -> Account {
        Account {
            steam_api_key: "0123456789ABCDEF0123456789ABCDEF".into(),
            steamid: "76561198000000001".into(),
            auth_code: "ABCD-EFGHI-JKLM".into(),
            last_share_code: "CSGO-GADqf-jjyJ8-cSP2r-smZRo-TO2xK".into(),
            ..Default::default()
        }
    }

    #[test]
    fn save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let a = filled();
        a.save(dir.path()).unwrap();
        assert_eq!(Account::load(dir.path()).unwrap(), a);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(Account::path(dir.path()))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(
                mode & 0o077,
                0,
                "account.toml must not be readable by others"
            );
        }
    }

    #[test]
    fn keeps_the_overlay_and_survives_one_it_cannot_read() {
        use crate::overlay::{CaptionLook, Motion, Overlay, Picture};
        let dir = tempfile::tempdir().unwrap();
        let mut a = filled();
        let mut o = Overlay {
            look: CaptionLook::Punch,
            motion: Motion::Glitch,
            ..Default::default()
        };
        o.watermark.picture = Picture::Text;
        o.watermark.text = "@özcan".into();
        a.overlay = Some(o.clone());
        a.save(dir.path()).unwrap();
        let back = Account::load(dir.path()).unwrap();
        assert_eq!(back, a);
        let mut base = crate::config::Settings::default();
        base.finish.caption = false;
        let s = back.recording_settings(&base);
        assert!(s.finish.caption);
        assert_eq!(s.finish.overlay, o);

        let path = Account::path(dir.path());
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, text.replace("\"punch\"", "\"hologram\"")).unwrap();
        let back = Account::load(dir.path()).unwrap();
        assert_eq!(back.steamid, a.steamid);
        assert!(back.overlay.is_none());
    }

    #[test]
    fn missing_file_is_empty_account() {
        let dir = tempfile::tempdir().unwrap();
        let a = Account::load(dir.path()).unwrap();
        assert_eq!(a.missing_for_steam().len(), 2);
    }

    #[test]
    fn debug_hides_secrets() {
        let text = format!("{:?}", filled());
        assert!(!text.contains("0123456789ABCDEF"));
        assert!(!text.contains("ABCD-EFGHI-JKLM"));
        assert!(text.contains("76561198000000001"));
    }

    #[test]
    fn steamid_checks() {
        let mut a = filled();
        assert_eq!(a.steamid64().unwrap(), 76561198000000001);
        a.steamid = "12345".into();
        assert!(a.steamid64().is_err());
        a.steamid = "abc".into();
        assert!(a.steamid64().is_err());
        assert!(filled().missing_for_steam().is_empty());
    }

    #[test]
    fn a_broken_file_is_not_quoted() {
        let dir = tempfile::tempdir().unwrap();
        let text = "steamid = \"\"\nauth_code = \"ABCD-EFGHI";
        std::fs::write(Account::path(dir.path()), text).unwrap();
        let e = format!("{:#}", Account::load(dir.path()).unwrap_err());
        assert!(!e.contains("ABCD") && e.contains("line 2"), "{e}");
    }

    #[test]
    fn trims_pasted_values() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            Account::path(dir.path()),
            "steamid = \" 76561198000000001 \"\nauth_code = \"ABCD-EFGHI-JKLM\\n\"\n",
        )
        .unwrap();
        let a = Account::load(dir.path()).unwrap();
        assert_eq!(a.steamid, "76561198000000001");
        assert_eq!(a.auth_code, "ABCD-EFGHI-JKLM");
    }

    #[test]
    fn relay_falls_back_to_the_built_in_server() {
        assert_eq!(relay_from(None, None).as_deref(), Some(DEFAULT_STEAM_RELAY));
        assert_eq!(
            relay_from(Some(""), Some("  ")).as_deref(),
            Some(DEFAULT_STEAM_RELAY)
        );
        assert_eq!(
            relay_from(None, Some("https://relay.example/")).as_deref(),
            Some("https://relay.example")
        );
        assert_eq!(
            relay_from(Some("http://127.0.0.1:8787"), Some("https://relay.example")).as_deref(),
            Some("http://127.0.0.1:8787")
        );
        assert_eq!(relay_from(Some("http://evil.example"), None), None);
    }
}
