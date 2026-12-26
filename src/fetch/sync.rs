//! The whole run: new share codes, demo links, downloads, analysis, and
//! importing demos from the watched folder.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::config::Settings;
use crate::detect::find_moments;
use crate::download::decode_share_code;
use crate::fetch::account::Account;
use crate::fetch::account::steam_relay;
use crate::fetch::gc::{MatchLookup, Replay, demo_file_name, find_replay, recent_matches};
use crate::fetch::library::{ANALYSIS, Entry, Library, Source, Status, Summary};
use crate::fetch::net::{Body, Http, read_text};
use crate::fetch::steam::{Scan, ScanRequest, ScanStop, scan_new_codes};
use crate::fetch::store::AccountStore;
use crate::fetch::unpack::{unpack_file, unpack_reader_to_file};
use crate::fetch::{now_secs, redact};
use crate::parse;

/// Valve keeps demos for about a month; after that a match is given up on.
pub const KEEP_DAYS: u64 = 31;

/// Earlier matches are listed when they were played in the last 30 days.
pub const LIST_DAYS: u64 = 30;

pub struct Ctx<'a> {
    /// App folder with `library.json`.
    pub dir: &'a Path,
    /// The player's details.
    pub store: &'a AccountStore,
    pub http: &'a dyn Http,
    pub gc: &'a dyn MatchLookup,
    pub settings: &'a Settings,
    /// Download new matches in [`check_steam`]. Off: they are only listed.
    pub download: bool,
    /// Analyse demos right after download.
    pub analyze: bool,
    /// Most new share codes per run.
    pub max_codes: usize,
    /// Wait between Steam Web API calls.
    pub pause: Duration,
    /// Progress lines for the user. Never gets a secret.
    pub log: &'a mut dyn FnMut(&str),
    /// What a list on the screen has to know.
    pub on: &'a mut dyn FnMut(Event),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event<'e> {
    /// `library.json` has something new to show.
    Library,
    /// How far the match with this key is.
    Step { key: &'e str, step: Step },
}

/// The way of a demo from Valve to the list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// Asking Steam for the link.
    Asking,
    /// Bytes so far, and all of them when the server said how many.
    Downloading { done: u64, total: Option<u64> },
    /// Looking for moments.
    Reading,
}

/// A download that says how far it is.
struct Counted<'c, 'e> {
    body: Body,
    key: &'c str,
    done: u64,
    told: u64,
    total: Option<u64>,
    on: &'c mut (dyn FnMut(Event) + 'e),
}

impl Read for Counted<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        const EVERY: u64 = 512 * 1024;
        let n = self.body.read(buf)?;
        self.done += n as u64;
        if self.done - self.told >= EVERY || (n == 0 && self.told < self.done) {
            self.told = self.done;
            (self.on)(Event::Step {
                key: self.key,
                step: Step::Downloading {
                    done: self.done,
                    total: self.total,
                },
            });
        }
        Ok(n)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// Matches the player played since the last check.
    pub new_codes: usize,
    /// Earlier matches this check put on the list, without their demos.
    pub listed: usize,
    /// How many matches Steam's own recent list held. None: no answer.
    pub recent: Option<usize>,
    /// How many of those were too old to list.
    pub recent_old: usize,
    pub downloaded: usize,
    pub analyzed: usize,
    /// Matches still waiting for a demo link or a download.
    pub waiting: usize,
    pub expired: usize,
    /// More codes are left after hitting `max_codes`.
    pub more_left: bool,
    /// Something the user has to fix (a bad auth code, Steam not running).
    pub problem: Option<String>,
}

fn matches(n: usize) -> String {
    match n {
        1 => "1 match".into(),
        n => format!("{n} matches"),
    }
}

impl Report {
    pub fn sentence(&self) -> String {
        let demos = self.demos();
        let mut s = match (self.new_codes, self.listed) {
            (0, n) if n > 0 => format!("Listed {} from the last {LIST_DAYS} days", matches(n)),
            (0, _) => "No new matches".to_string(),
            (1, _) => "1 new match".to_string(),
            (n, _) => format!("{n} new matches"),
        };
        if !demos.is_empty() {
            s.push_str(&format!(", {demos}"));
        }
        s.push('.');
        if self.new_codes > 0 && self.listed > 0 {
            s.push_str(&format!(
                " Also listed {} from before.",
                matches(self.listed)
            ));
        } else if self.new_codes == 0 && self.listed == 0 {
            match self.recent {
                Some(0) => s.push_str(
                    " Steam lists no recent Valve matches for this account. FACEIT demos come \
                     in through the watched folder.",
                ),
                Some(n) if n == self.recent_old => s.push_str(&format!(
                    " The last {} Steam lists are older than {LIST_DAYS} days.",
                    matches(n)
                )),
                Some(n) => s.push_str(&format!(
                    " The last {} Steam lists are already here.",
                    matches(n)
                )),
                None => {}
            }
        }
        if self.more_left {
            s.push_str(" There are more; run the check again.");
        }
        self.add_problem(s)
    }

    /// The same for demos the player asked for.
    pub fn demo_sentence(&self) -> String {
        let mut s = self.demos();
        if s.is_empty() {
            s = "No demo downloaded".into();
        }
        s.push('.');
        self.add_problem(s)
    }

    /// `2 downloaded, 1 analysed, 1 waiting`, or nothing.
    fn demos(&self) -> String {
        let mut parts = Vec::new();
        if self.downloaded > 0 {
            parts.push(format!("{} downloaded", self.downloaded));
            parts.push(format!("{} analysed", self.analyzed));
        }
        if self.waiting > 0 {
            parts.push(format!("{} waiting", self.waiting));
        }
        if self.expired > 0 {
            parts.push(format!("{} expired", self.expired));
        }
        parts.join(", ")
    }

    fn add_problem(&self, mut s: String) -> String {
        if let Some(p) = &self.problem {
            s.push(' ');
            s.push_str(p);
        }
        s
    }

    fn problem(&mut self, text: String) {
        self.problem = Some(match self.problem.take() {
            // Two steps can fail for the same reason; once is enough.
            Some(p) if p.contains(&text) => p,
            Some(p) => format!("{p} {text}"),
            None => text,
        });
    }

    fn count(&mut self, status: Status) {
        match status {
            Status::Listed | Status::Waiting | Status::Failed => {}
            Status::Expired => self.expired += 1,
            Status::Downloaded => self.downloaded += 1,
            Status::Analyzed => {
                self.downloaded += 1;
                self.analyzed += 1;
            }
        }
    }
}

/// What analysing one demo gave.
pub struct Analysis {
    pub summary: Summary,
    pub map: String,
}

/// Analyse a demo on disk and write the full result next to it as
/// `<name>.moments.json`. `player` picks whose moments count (SteamID64 or
/// part of a name); when that player is not in the demo, everyone counts.
pub fn analyze_demo(path: &Path, player: Option<&str>, settings: &Settings) -> Result<Analysis> {
    let tl = parse::parse_file(path)?;
    let who = player
        .filter(|q| !q.trim().is_empty())
        .and_then(|q| tl.find_player(q))
        .map(|p| (p.slot, p.name.clone()));
    let moments = find_moments(&tl, &settings.detect, who.as_ref().map(|w| w.0));
    let json = moments_file(path);
    std::fs::write(&json, serde_json::to_string_pretty(&moments)?)
        .with_context(|| format!("writing {}", json.display()))?;
    let mut summary = Summary::from_moments(who.map(|w| w.1), &moments);
    summary.moments_file = Some(json);
    Ok(Analysis {
        summary,
        map: tl.map.clone(),
    })
}

pub fn moments_file(demo: &Path) -> PathBuf {
    let name = demo
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = name.strip_suffix(".dem").unwrap_or(&name);
    demo.with_file_name(format!("{stem}.moments.json"))
}

fn analyze_into(entry: &mut Entry, settings: &Settings, player: Option<&str>) -> bool {
    let Some(demo) = entry.demo.clone() else {
        return false;
    };
    match analyze_demo(&demo, player, settings) {
        Ok(a) => {
            // The demo knows its map better than Steam's reply.
            if !a.map.is_empty() {
                entry.map = Some(a.map);
            }
            entry.summary = Some(a.summary);
            entry.status = Status::Analyzed;
            entry.note.clear();
            true
        }
        Err(e) => {
            entry.status = Status::Downloaded;
            entry.note = format!("analysis failed: {e:#}");
            false
        }
    }
}

/// The entry of a share code: the same code, or another code of that match.
fn entry_of<'l>(lib: &'l mut Library, code: &str) -> Option<&'l mut Entry> {
    if lib.get(code).is_some() {
        return lib.get_mut(code);
    }
    let id = decode_share_code(code).ok()?.match_id;
    lib.valve_mut(id)
}

fn earlier_match(code: &str, now: u64) -> Entry {
    let mut e = Entry::valve(code, now);
    e.status = Status::Listed;
    e.earlier = true;
    e
}

fn add_details(e: &mut Entry, r: &Replay) {
    e.played_at = r.played_at.or(e.played_at);
    if r.map.is_some() {
        e.map.clone_from(&r.map);
    }
    e.result = r.result.or(e.result);
}

/// A sentence with a full stop.
fn stop(text: &str) -> String {
    format!("{}.", text.trim_end_matches('.'))
}

/// Ask Steam for the player's matches.
///
/// The matches on Steam's own recent list (the last 8) are listed and saved
/// before anything else, so the player sees them at once. Then the share
/// codes after the last one say which are new since the last check. With
/// [`Ctx::download`] the new ones are downloaded and analysed too. Matches
/// from before, like the ones after a share code the player pasted, only go
/// on the list. Their demos come with [`fetch_demos`].
pub fn check_steam(ctx: &mut Ctx) -> Result<Report> {
    let mut account = ctx.store.load()?;
    let missing = account.missing_for_steam();
    if !missing.is_empty() {
        bail!("fill in first: {}", missing.join(", "));
    }
    let steamid = account.steamid64()?;
    let accountid = (steamid & 0xffff_ffff) as u32;
    let relay = steam_relay();
    let mut lib = Library::load(ctx.dir)?;
    let mut report = Report::default();
    let now = now_secs();
    let other_account = crate::cs2::steam_account().is_some_and(|a| a != accountid);

    (ctx.log)("Asking Steam for your last matches");
    let asked = ctx
        .gc
        .recent(accountid)
        .and_then(|b| recent_matches(&b, accountid));
    let recent = match asked {
        Ok(r) => {
            report.recent = Some(r.len());
            r
        }
        Err(e) => {
            let why = redact(&format!("{e:#}"), &account.secrets());
            report.problem(stop(&why));
            Vec::new()
        }
    };
    if recent.is_empty() && other_account {
        report.problem(format!(
            "Steam on this PC is signed in to another account than SteamID64 {steamid}, and it \
             only gives out its own matches."
        ));
    }

    // Whether what comes after the last share code is new, or older matches
    // the player asked for by pasting a code.
    let typed = account.last_share_code.trim().to_string();
    let mut following = match &lib.caught_up_to {
        Some(c) => *c == typed,
        // Before 0.11 only the matches in the library showed it.
        None => lib.get(&typed).is_some_and(|e| !e.earlier),
    };

    let mut added: Vec<String> = Vec::new();
    for r in &recent {
        let mut e = earlier_match(&r.share_code, now);
        add_details(&mut e, &r.replay);
        if e.older_than(LIST_DAYS, now) {
            report.recent_old += 1;
        } else if let Some(known) = entry_of(&mut lib, &r.share_code) {
            add_details(known, &r.replay);
        } else {
            added.push(e.key.clone());
            lib.add(e);
        }
    }
    if !recent.is_empty() {
        lib.save(ctx.dir)?;
        (ctx.on)(Event::Library);
    }

    if typed.is_empty() {
        following = true;
        if let Some(newest) = recent.first() {
            account.last_share_code = newest.share_code.clone();
            // A download run starts with the newest match.
            if ctx.download
                && let Some(e) = entry_of(&mut lib, &newest.share_code)
                && e.status == Status::Listed
            {
                e.status = Status::Waiting;
                e.earlier = false;
                report.new_codes += 1;
            }
        } else if let Some(code) = lib.caught_up_to.clone() {
            account.last_share_code = code;
        } else if let Some(p) = report.problem {
            bail!(
                "Steam could not list your matches. {p} You can also paste the share code of \
                 one of your matches into Last share code."
            );
        } else {
            bail!(
                "Steam lists no recent Valve matches for this account. Play one, or paste the \
                 share code of one. FACEIT demos come in through the watched folder."
            );
        }
    }
    decode_share_code(&account.last_share_code)
        .context("the last share code does not look like CSGO-xxxxx-xxxxx-xxxxx-xxxxx-xxxxx")?;

    (ctx.log)("Asking Steam for matches after the last share code");
    let started_at = account.last_share_code.clone();
    let scanned = scan_new_codes(
        ctx.http,
        &ScanRequest {
            api_key: &account.steam_api_key,
            relay: relay.as_deref(),
            steamid,
            auth_code: &account.auth_code,
            known_code: &started_at,
            max: ctx.max_codes,
            pause: ctx.pause,
        },
    );
    let scan = match scanned {
        Ok(scan) => {
            let other = scan.stop == ScanStop::BadAuth && other_account;
            if other {
                report.problem = Some(format!(
                    "Steam turned down the match history auth code. Steam on this PC is signed \
                     in to another account than SteamID64 {steamid}; the code has to come from \
                     the same account as the SteamID. Sign in through Steam again, or make the \
                     code on that account."
                ));
            } else if let Some(p) = scan.stop.problem() {
                report.problem(p);
            }
            report.more_left = scan.stop == ScanStop::Limit;
            scan
        }
        // Steam's own list is still worth showing.
        Err(e) if !recent.is_empty() => {
            report.problem(stop(&format!("{e:#}")));
            Scan {
                codes: Vec::new(),
                stop: ScanStop::RetryLater,
            }
        }
        Err(e) => return Err(e),
    };

    if following {
        let status = if ctx.download {
            Status::Waiting
        } else {
            Status::Listed
        };
        for code in &scan.codes {
            match entry_of(&mut lib, code) {
                // Just listed from Steam's own list.
                Some(e) if e.status == Status::Listed && e.earlier => {
                    e.status = status;
                    e.earlier = false;
                }
                Some(_) => continue,
                None => {
                    let mut e = Entry::valve(code, now);
                    e.status = status;
                    lib.add(e);
                }
            }
            report.new_codes += 1;
        }
    }
    // The pasted code's own match and the ones after it, oldest first.
    let mut pasted: Vec<String> = Vec::new();
    if !following {
        for code in std::iter::once(&started_at).chain(&scan.codes) {
            if entry_of(&mut lib, code).is_none() {
                pasted.push(code.clone());
                lib.add(earlier_match(code, now));
            }
        }
    }
    let gc_works = date_listed(
        ctx,
        &mut lib,
        &pasted,
        accountid,
        &account.secrets(),
        &mut report,
    );
    lib.entries
        .retain(|e| e.status != Status::Listed || !e.older_than(LIST_DAYS, now));
    report.listed = added
        .iter()
        .chain(&pasted)
        .filter(|k| lib.get(k).is_some_and(|e| e.earlier))
        .count();

    if let Some(code) = scan.codes.last() {
        account.last_share_code = code.clone();
    }
    if following || scan.stop == ScanStop::UpToDate {
        lib.caught_up_to = Some(account.last_share_code.clone());
    }
    lib.save(ctx.dir)?;
    // Only the code: other details can have changed while Steam was asked, and
    // the code belongs to this player alone.
    ctx.store.update(|now| {
        if now.steamid == account.steamid {
            now.last_share_code.clone_from(&account.last_share_code);
        }
    })?;
    (ctx.log)(&match report.new_codes {
        0 => "No new matches on Steam".to_string(),
        n => format!("Steam lists {n} new match(es)"),
    });

    if ctx.download {
        let waiting = |lib: &Library| -> Vec<String> {
            lib.entries
                .iter()
                .filter(|e| e.source == Source::Valve && e.status == Status::Waiting)
                .map(|e| e.key.clone())
                .collect()
        };
        if gc_works {
            let keys = waiting(&lib);
            download_all(ctx, &account, &mut lib, &keys, &mut report)?;
        }
        report.waiting = waiting(&lib).len();
    }
    (ctx.log)(&report.sentence());
    Ok(report)
}

/// Ask Steam when and where the listed matches without a date were played.
/// `chain` holds codes in the order they were played: once one of them turns
/// out too old, the ones before it go too, without asking. Returns false when
/// Steam stopped answering.
fn date_listed(
    ctx: &mut Ctx,
    lib: &mut Library,
    chain: &[String],
    accountid: u32,
    secrets: &[&str],
    report: &mut Report,
) -> bool {
    let now = now_secs();
    let undated: Vec<String> = lib
        .entries
        .iter()
        .rev()
        .filter(|e| e.status == Status::Listed && e.played_at.is_none())
        .map(|e| e.key.clone())
        .collect();
    let mut gone: Vec<String> = Vec::new();
    let mut too_old = false;
    let mut works = true;
    for (i, key) in undated.iter().enumerate() {
        let in_chain = chain.contains(key);
        if too_old && in_chain {
            gone.push(key.clone());
            continue;
        }
        let Ok(m) = decode_share_code(key) else {
            continue;
        };
        (ctx.log)(&format!(
            "Asking Steam about match {} of {}",
            i + 1,
            undated.len()
        ));
        match find_replay(ctx.gc, &m, accountid) {
            Ok(Some(r)) => {
                let e = lib.get_mut(key).expect("key from this library");
                add_details(e, &r);
                too_old |= in_chain && e.older_than(LIST_DAYS, now);
            }
            // Valve no longer knows it.
            Ok(None) => gone.push(key.clone()),
            Err(e) => {
                report.problem(stop(&redact(&format!("{e:#}"), secrets)));
                works = false;
                break;
            }
        }
    }
    lib.entries.retain(|e| !gone.contains(&e.key));
    works
}

/// Download and analyse the demos of `keys`, saving after each one.
fn download_all(
    ctx: &mut Ctx,
    account: &Account,
    lib: &mut Library,
    keys: &[String],
    report: &mut Report,
) -> Result<()> {
    let demos_dir = account.demos_dir(ctx.dir);
    let secrets = account.secrets();
    let steamid = account.steamid64()?;
    for key in keys {
        let entry = lib.get_mut(key).expect("key from this library");
        let problem = fetch_valve(ctx, entry, &demos_dir, steamid, &secrets);
        report.count(entry.status);
        lib.save(ctx.dir)?;
        if let Some(problem) = problem {
            // Steam is not usable right now; the rest would fail the same
            // way.
            report.problem(stop(&problem));
            break;
        }
    }
    Ok(())
}

/// Get the demos of listed matches the player picked. What cannot be had yet
/// waits until the player asks again, or until the next download run.
pub fn fetch_demos(ctx: &mut Ctx, keys: &[String]) -> Result<Report> {
    let account = ctx.store.load()?;
    let mut lib = Library::load(ctx.dir)?;
    let mut picked = Vec::new();
    for e in lib.entries.iter_mut() {
        if keys.contains(&e.key) && e.can_fetch() {
            e.status = Status::Waiting;
            picked.push(e.key.clone());
        }
    }
    lib.save(ctx.dir)?;
    let mut report = Report::default();
    download_all(ctx, &account, &mut lib, &picked, &mut report)?;
    for e in picked.iter().filter_map(|k| lib.get(k)) {
        if e.status == Status::Waiting {
            report.waiting += 1;
        }
        if !e.note.is_empty() && e.status != Status::Analyzed {
            report.problem(stop(&e.note));
        }
    }
    (ctx.log)(&report.demo_sentence());
    Ok(report)
}

/// Move one waiting Valve match forward. Returns a problem when the Game
/// Coordinator step fails, which means the rest should wait too.
fn fetch_valve(
    ctx: &mut Ctx,
    entry: &mut Entry,
    demos_dir: &Path,
    steamid: u64,
    secrets: &[&str],
) -> Option<String> {
    let key = entry.key.clone();
    let code = entry
        .share_code
        .clone()
        .unwrap_or_else(|| entry.key.clone());
    let m = match decode_share_code(&code) {
        Ok(m) => m,
        Err(e) => {
            entry.status = Status::Failed;
            entry.note = format!("{e:#}");
            return None;
        }
    };
    entry.match_id = Some(m.match_id);
    (ctx.log)(&format!(
        "Asking Steam for the demo of match {}",
        m.match_id
    ));
    (ctx.on)(Event::Step {
        key: &key,
        step: Step::Asking,
    });
    let replay = match find_replay(ctx.gc, &m, (steamid & 0xffff_ffff) as u32) {
        Ok(r) => r,
        Err(e) => {
            let msg = redact(&format!("{e:#}"), secrets);
            entry.note = msg.clone();
            return Some(msg);
        }
    };
    let url = match replay {
        Some(r) => {
            if r.match_id != 0 {
                entry.match_id = Some(r.match_id);
            }
            add_details(entry, &r);
            r.url
        }
        None => None,
    };
    let old =
        now_secs().saturating_sub(entry.played_at.unwrap_or(entry.added_at)) > KEEP_DAYS * 86_400;
    let Some(url) = url else {
        if old {
            entry.status = Status::Expired;
            entry.note = "Valve no longer has this demo".into();
        } else {
            entry.note = "Valve has no demo link for this match yet".into();
        }
        return None;
    };

    let dest = demos_dir.join(demo_file_name(entry.match_id.unwrap_or(m.match_id)));
    if !dest.is_file() {
        (ctx.log)(&format!(
            "Downloading {}",
            dest.file_name().unwrap_or_default().to_string_lossy()
        ));
        match ctx.http.get_sized(&url) {
            Ok((200, total, body)) => {
                (ctx.on)(Event::Step {
                    key: &key,
                    step: Step::Downloading { done: 0, total },
                });
                let body = Counted {
                    body,
                    key: &key,
                    done: 0,
                    told: 0,
                    total,
                    on: &mut *ctx.on,
                };
                if let Err(e) = unpack_reader_to_file(body, &dest) {
                    entry.note = format!("download failed: {e:#}");
                    return None;
                }
            }
            Ok((404 | 410, _, body)) => {
                let _ = read_text(body);
                entry.status = Status::Expired;
                entry.note = "Valve no longer has this demo".into();
                return None;
            }
            Ok((status, _, body)) => {
                let _ = read_text(body);
                entry.note = format!("download failed with HTTP {status}");
                return None;
            }
            Err(e) => {
                entry.note = format!("download failed: {e:#}");
                return None;
            }
        }
    }
    entry.demo = Some(dest);
    entry.status = Status::Downloaded;
    entry.note.clear();
    if ctx.analyze {
        (ctx.log)("Looking for highlights");
        (ctx.on)(Event::Step {
            key: &key,
            step: Step::Reading,
        });
        analyze_into(entry, ctx.settings, Some(&steamid.to_string()));
    }
    None
}

/// Copy (and unpack) a demo from the watched folder into the demos folder,
/// add it to the library and analyse it. Files already imported are skipped.
pub fn import_file(ctx: &mut Ctx, src: &Path) -> Result<Entry> {
    let account = ctx.store.load()?;
    let mut lib = Library::load(ctx.dir)?;
    let meta = std::fs::metadata(src).with_context(|| format!("reading {}", src.display()))?;
    let name = src
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "demo".into());
    let key = format!("{name}:{}", meta.len());
    if let Some(e) = lib.get(&key) {
        (ctx.log)(&format!("{name} is already in the library"));
        return Ok(e.clone());
    }

    let mut entry = Entry::new(key.clone(), Source::Folder, now_secs());
    entry.played_at = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs());
    let dest = free_name(&account.demos_dir(ctx.dir), &plain_demo_name(&name));
    (ctx.log)(&format!("Importing {name}"));
    match unpack_file(src, &dest) {
        Ok(_) => {
            entry.demo = Some(dest);
            entry.status = Status::Downloaded;
            if ctx.analyze {
                (ctx.log)("Looking for highlights");
                let player = account.steamid.trim().to_string();
                analyze_into(&mut entry, ctx.settings, Some(&player));
            }
        }
        Err(e) => {
            entry.status = Status::Failed;
            entry.note = format!("{e:#}");
        }
    }
    lib.add(entry.clone());
    lib.save(ctx.dir)?;
    (ctx.log)(&match entry.status {
        Status::Analyzed => format!("{name}: done"),
        Status::Failed => format!("{name}: {}", entry.note),
        _ => format!("{name}: imported. {}", entry.note),
    });
    Ok(entry)
}

/// Analyse an entry again (after changing the settings, say).
pub fn reanalyze(ctx: &mut Ctx, key: &str) -> Result<Entry> {
    let account = ctx.store.load()?;
    let mut lib = Library::load(ctx.dir)?;
    let Some(entry) = lib.get_mut(key) else {
        bail!("{key} is not in the library");
    };
    let player = account.steamid.trim().to_string();
    analyze_into(entry, ctx.settings, Some(&player));
    let out = entry.clone();
    lib.save(ctx.dir)?;
    Ok(out)
}

/// Library keys of matches whose moments were found by an older app and whose
/// demo is still there.
pub fn outdated(lib: &Library) -> Vec<String> {
    lib.entries
        .iter()
        .filter(|e| e.status == Status::Analyzed)
        .filter(|e| e.summary.as_ref().is_some_and(|s| s.analysis < ANALYSIS))
        .filter(|e| e.demo.as_ref().is_some_and(|d| d.is_file()))
        .map(|e| e.key.clone())
        .collect()
}

/// Find the moments of the [`outdated`] matches again. A match that cannot be
/// read stays as it was. Returns how many were read.
pub fn refresh_analyses(
    dir: &Path,
    store: &AccountStore,
    settings: &Settings,
    log: &mut dyn FnMut(&str),
) -> Result<usize> {
    let keys = outdated(&Library::load(dir)?);
    let mut read = 0;
    for (i, key) in keys.iter().enumerate() {
        log(&format!(
            "Reading your matches again for this version ({} of {})",
            i + 1,
            keys.len()
        ));
        let Some(e) = Library::load(dir)?.get(key).cloned() else {
            continue;
        };
        let (Some(demo), Some(old)) = (&e.demo, &e.summary) else {
            continue;
        };
        let steamid = store.load()?.steamid.trim().to_string();
        let player = Some(steamid)
            .filter(|s| !s.is_empty())
            .or_else(|| old.player.clone());
        let Ok(a) = analyze_demo(demo, player.as_deref(), settings) else {
            continue;
        };
        // Loaded again: this took a while and something else can have saved.
        let mut lib = Library::load(dir)?;
        if let Some(e) = lib.get_mut(key) {
            e.summary = Some(a.summary);
            lib.save(dir)?;
            read += 1;
        }
    }
    Ok(read)
}

/// `1-abc.dem.gz` -> `1-abc.dem`.
fn plain_demo_name(name: &str) -> String {
    let lower = name.to_lowercase();
    for ext in [".gz", ".bz2", ".zst"] {
        if lower.ends_with(ext) {
            return name[..name.len() - ext.len()].to_string();
        }
    }
    if lower.ends_with(".dem") {
        name.to_string()
    } else {
        format!("{name}.dem")
    }
}

/// `dir/name`, or `dir/name-2.dem` and so on when it is taken.
fn free_name(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let stem = name.strip_suffix(".dem").unwrap_or(name);
    (2..)
        .map(|i| dir.join(format!("{stem}-{i}.dem")))
        .find(|p| !p.exists())
        .expect("some name is free")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fetch::gc::tests::{FakeGc, match_list, recent_list};
    use crate::fetch::steam::tests::{FakeHttp, latest, next};
    use crate::fetch::unpack::tests::{bz2, fake_demo, gz};

    const START: &str = "CSGO-GADqf-jjyJ8-cSP2r-smZRo-TO2xK";
    const NEW: &str = "CSGO-sSwJV-DwH6k-ZTp5e-xQV89-m9ROG";
    const THIRD: &str = "CSGO-HMbev-XOW9Z-2bfja-NeZek-2h3RG";
    const URL: &str = "http://replay183.valve.net/730/003_1.dem.bz2";

    fn account(dir: &Path) -> Account {
        let a = Account {
            steam_api_key: "SECRETKEY123".into(),
            steamid: "76561198000000001".into(),
            auth_code: "AAAA-BBBBB-CCCC".into(),
            last_share_code: START.into(),
            demos_dir: dir.join("demos").display().to_string(),
            ..Default::default()
        };
        a.save(dir).unwrap();
        // The app has been here before and got as far as START.
        let lib = Library {
            caught_up_to: Some(START.into()),
            ..Default::default()
        };
        lib.save(dir).unwrap();
        a
    }

    /// The same player, who has just pasted START into a new app.
    fn pasted(dir: &Path) {
        account(dir);
        Library::default().save(dir).unwrap();
    }

    fn run(dir: &Path, http: &FakeHttp, gc: &dyn MatchLookup) -> (Result<Report>, Vec<String>) {
        let settings = Settings::default();
        let mut lines = Vec::new();
        let mut log = |l: &str| lines.push(l.to_string());
        let r = check_steam(&mut Ctx {
            dir,
            store: &AccountStore::open(dir),
            http,
            gc,
            settings: &settings,
            download: true,
            analyze: true,
            max_codes: 20,
            pause: Duration::ZERO,
            log: &mut log,
            on: &mut |_| {},
        });
        (r, lines)
    }

    #[test]
    fn downloads_a_new_match() {
        let dir = tempfile::tempdir().unwrap();
        account(dir.path());
        let http = FakeHttp::new(vec![next(NEW), latest(), (200, bz2(&fake_demo()))]);
        let gc = FakeGc(match_list(99, Some(URL), 24));
        let (r, lines) = run(dir.path(), &http, &gc);
        let r = r.unwrap();
        assert_eq!(r.new_codes, 1);
        assert_eq!(r.downloaded, 1);
        // Fake demo bytes do not parse, so analysis fails but the file stays.
        assert_eq!(r.analyzed, 0);
        assert_eq!(http.urls.lock().unwrap()[2], URL);

        let lib = Library::load(dir.path()).unwrap();
        let e = lib.get(NEW).unwrap();
        assert_eq!(e.status, Status::Downloaded);
        assert_eq!(e.match_id, Some(99));
        assert_eq!(e.map.as_deref(), Some("de_mirage"));
        assert!(e.note.starts_with("analysis failed"), "{}", e.note);
        let demo = e.demo.clone().unwrap();
        assert_eq!(demo.file_name().unwrap(), "valve-99.dem");
        assert_eq!(std::fs::read(demo).unwrap(), fake_demo());
        // The cursor moved on.
        assert_eq!(Account::load(dir.path()).unwrap().last_share_code, NEW);

        let all = lines.join("\n");
        assert!(!all.contains("SECRETKEY123") && !all.contains("AAAA-BBBBB-CCCC"));
    }

    #[test]
    fn a_check_without_an_account_moves_the_code_in_memory() {
        let dir = tempfile::tempdir().unwrap();
        let a = account(dir.path());
        std::fs::remove_file(Account::path(dir.path())).unwrap();
        let store = AccountStore::open(dir.path());
        store.save(&a).unwrap();
        let http = FakeHttp::new(vec![next(NEW), latest()]);
        let settings = Settings::default();
        // Something else is saved while the check runs, and stays.
        let mut once = true;
        check_steam(&mut Ctx {
            dir: dir.path(),
            store: &store,
            http: &http,
            gc: &NoSteam,
            settings: &settings,
            download: false,
            analyze: true,
            max_codes: 20,
            pause: Duration::ZERO,
            log: &mut |_| {
                if std::mem::take(&mut once) {
                    store.update(|a| a.hud = "full".into()).unwrap();
                }
            },
            on: &mut |_| {},
        })
        .unwrap();
        let now = store.load().unwrap();
        assert_eq!(now.last_share_code, NEW);
        assert_eq!(now.hud, "full");
        for f in std::fs::read_dir(dir.path()).unwrap() {
            let text = std::fs::read_to_string(f.unwrap().path()).unwrap();
            for private in ["AAAA-BBBBB-CCCC", "76561198000000001", "SECRETKEY123"] {
                assert!(!text.contains(private), "{private}");
            }
        }
    }

    /// Has a recent list, and knows single matches: their hours of age.
    #[derive(Default)]
    struct RecentGc {
        recent: Vec<(&'static str, u64)>,
        known: Vec<(&'static str, u64)>,
        url: Option<&'static str>,
        asked: std::sync::Mutex<Vec<u64>>,
    }
    impl MatchLookup for RecentGc {
        fn lookup(&self, m: &crate::download::MatchInfo) -> Result<Vec<u8>> {
            self.asked.lock().unwrap().push(m.match_id);
            if self.url.is_some() {
                return Ok(match_list(m.match_id, self.url, 3));
            }
            let known: Vec<_> = self
                .known
                .iter()
                .filter(|(c, _)| decode_share_code(c).unwrap() == *m)
                .copied()
                .collect();
            Ok(recent_list(&known))
        }
        fn recent(&self, accountid: u32) -> Result<Vec<u8>> {
            assert_eq!(accountid, (76561198000000001u64 & 0xffff_ffff) as u32);
            Ok(recent_list(&self.recent))
        }
    }

    fn statuses(dir: &Path) -> Vec<(String, Status)> {
        let lib = Library::load(dir).unwrap();
        lib.newest_first()
            .iter()
            .map(|e| (e.key.clone(), e.status))
            .collect()
    }

    #[test]
    fn lists_recent_matches_when_the_newest_code_was_pasted() {
        let dir = tempfile::tempdir().unwrap();
        pasted(dir.path());
        let gc = RecentGc {
            // START is the newest one; THIRD is out of the 30 days.
            recent: vec![(START, 20), (NEW, 30), (THIRD, 24 * 31)],
            ..Default::default()
        };
        let http = FakeHttp::new(vec![latest()]);
        let (r, _) = run(dir.path(), &http, &gc);
        let r = r.unwrap();
        assert_eq!((r.new_codes, r.listed, r.downloaded), (0, 2, 0));
        assert_eq!(r.problem, None);
        assert_eq!(r.sentence(), "Listed 2 matches from the last 30 days.");
        assert_eq!(
            statuses(dir.path()),
            [(START.into(), Status::Listed), (NEW.into(), Status::Listed)]
        );
        let lib = Library::load(dir.path()).unwrap();
        assert!(lib.entries.iter().all(|e| e.earlier && e.map.is_some()));

        // Checking again adds nothing twice and says what it looked at.
        let http = FakeHttp::new(vec![latest()]);
        let (r, _) = run(dir.path(), &http, &gc);
        assert_eq!(
            r.unwrap().sentence(),
            "No new matches. The last 3 matches Steam lists are already here."
        );
        assert_eq!(statuses(dir.path()).len(), 2);
    }

    #[test]
    fn a_check_can_list_new_matches_without_downloading() {
        let dir = tempfile::tempdir().unwrap();
        account(dir.path());
        let gc = RecentGc {
            recent: vec![(NEW, 1), (START, 20)],
            url: Some(URL),
            ..Default::default()
        };
        let http = FakeHttp::new(vec![next(NEW), latest()]);
        let settings = Settings::default();
        // What the screen can show at the moment it is told to look.
        let mut shown = Vec::new();
        let asked = &http.urls;
        let r = check_steam(&mut Ctx {
            dir: dir.path(),
            store: &AccountStore::open(dir.path()),
            http: &http,
            gc: &gc,
            settings: &settings,
            download: false,
            analyze: true,
            max_codes: 20,
            pause: Duration::ZERO,
            log: &mut |_| {},
            on: &mut |e| {
                assert_eq!(e, Event::Library);
                shown.push((asked.lock().unwrap().len(), statuses(dir.path()).len()));
            },
        })
        .unwrap();
        // Both matches are there before the first question to the Web API.
        assert_eq!(shown, [(0, 2)]);
        assert_eq!((r.new_codes, r.listed, r.downloaded), (1, 1, 0));
        assert_eq!(
            r.sentence(),
            "1 new match. Also listed 1 match from before."
        );
        // No demo was asked for, and the new one is known as new.
        assert!(gc.asked.lock().unwrap().is_empty());
        let lib = Library::load(dir.path()).unwrap();
        assert!(lib.entries.iter().all(|e| e.status == Status::Listed));
        assert!(!lib.get(NEW).unwrap().earlier);
        assert!(lib.get(START).unwrap().earlier);
    }

    #[test]
    fn an_empty_code_lists_everything_as_earlier() {
        let dir = tempfile::tempdir().unwrap();
        pasted(dir.path());
        let mut a = Account::load(dir.path()).unwrap();
        a.last_share_code.clear();
        a.save(dir.path()).unwrap();
        let gc = RecentGc {
            recent: vec![(START, 20), (NEW, 30)],
            ..Default::default()
        };
        let settings = Settings::default();
        let r = check_steam(&mut Ctx {
            dir: dir.path(),
            store: &AccountStore::open(dir.path()),
            http: &FakeHttp::new(vec![latest()]),
            gc: &gc,
            settings: &settings,
            download: false,
            analyze: true,
            max_codes: 20,
            pause: Duration::ZERO,
            log: &mut |_| {},
            on: &mut |_| {},
        })
        .unwrap();
        assert_eq!((r.new_codes, r.listed), (0, 2));
        assert_eq!(
            statuses(dir.path()),
            [(START.into(), Status::Listed), (NEW.into(), Status::Listed)]
        );
    }

    #[test]
    fn a_download_says_how_far_it_is() {
        let mut steps = Vec::new();
        let mut on = |e: Event| {
            if let Event::Step { key, step } = e {
                assert_eq!(key, "k");
                steps.push(step);
            }
        };
        let mut c = Counted {
            body: Box::new(std::io::Cursor::new(vec![7u8; 700 * 1024])),
            key: "k",
            done: 0,
            told: 0,
            total: Some(700 * 1024),
            on: &mut on,
        };
        assert_eq!(
            std::io::copy(&mut c, &mut std::io::sink()).unwrap(),
            700 * 1024
        );
        let last = Step::Downloading {
            done: 700 * 1024,
            total: Some(700 * 1024),
        };
        assert_eq!((steps.len(), steps.last()), (2, Some(&last)));
    }

    #[test]
    fn a_match_after_the_first_check_is_new_and_downloads() {
        let dir = tempfile::tempdir().unwrap();
        pasted(dir.path());
        let gc = RecentGc {
            recent: vec![(START, 20)],
            ..Default::default()
        };
        run(dir.path(), &FakeHttp::new(vec![latest()]), &gc)
            .0
            .unwrap();
        let gc = RecentGc {
            recent: vec![(NEW, 1), (START, 20)],
            url: Some(URL),
            ..Default::default()
        };
        let http = FakeHttp::new(vec![next(NEW), latest(), (200, bz2(&fake_demo()))]);
        let (r, _) = run(dir.path(), &http, &gc);
        let r = r.unwrap();
        assert_eq!((r.new_codes, r.listed, r.downloaded), (1, 0, 1));
        let lib = Library::load(dir.path()).unwrap();
        assert!(!lib.get(NEW).unwrap().earlier);
        assert_eq!(lib.get(START).unwrap().status, Status::Listed);
    }

    #[test]
    fn a_new_match_listed_during_a_steam_hiccup_still_downloads() {
        let dir = tempfile::tempdir().unwrap();
        account(dir.path());
        let gc = RecentGc {
            recent: vec![(NEW, 1)],
            url: Some(URL),
            ..Default::default()
        };
        let http = FakeHttp::new(vec![(429, vec![])]);
        let r = run(dir.path(), &http, &gc).0.unwrap();
        assert_eq!((r.new_codes, r.listed), (0, 1));
        let http = FakeHttp::new(vec![next(NEW), latest(), (200, bz2(&fake_demo()))]);
        let r = run(dir.path(), &http, &gc).0.unwrap();
        assert_eq!((r.new_codes, r.downloaded), (1, 1));
        assert!(!Library::load(dir.path()).unwrap().get(NEW).unwrap().earlier);
    }

    #[test]
    fn an_older_code_lists_what_came_after_it() {
        let dir = tempfile::tempdir().unwrap();
        pasted(dir.path());
        // START is 40 days old, THIRD 20 and NEW 10; Steam's list has none.
        let gc = RecentGc {
            known: vec![(START, 24 * 40), (THIRD, 24 * 20), (NEW, 24 * 10)],
            ..Default::default()
        };
        let http = FakeHttp::new(vec![next(THIRD), next(NEW), latest()]);
        let r = run(dir.path(), &http, &gc).0.unwrap();
        assert_eq!((r.new_codes, r.listed, r.downloaded), (0, 2, 0));
        assert_eq!(
            statuses(dir.path()),
            [(NEW.into(), Status::Listed), (THIRD.into(), Status::Listed)]
        );
        assert_eq!(Account::load(dir.path()).unwrap().last_share_code, NEW);
        assert_eq!(
            Library::load(dir.path()).unwrap().caught_up_to.as_deref(),
            Some(NEW)
        );
    }

    #[test]
    fn a_long_walk_from_an_old_code_never_turns_into_downloads() {
        let dir = tempfile::tempdir().unwrap();
        pasted(dir.path());
        let gc = RecentGc {
            known: vec![(START, 24 * 9), (THIRD, 24 * 8), (NEW, 24 * 7)],
            ..Default::default()
        };
        let settings = Settings::default();
        let check = |http: &FakeHttp| {
            check_steam(&mut Ctx {
                dir: dir.path(),
                store: &AccountStore::open(dir.path()),
                http,
                gc: &gc,
                settings: &settings,
                download: true,
                analyze: true,
                max_codes: 1,
                pause: Duration::ZERO,
                log: &mut |_| {},
                on: &mut |_| {},
            })
            .unwrap()
        };
        let r = check(&FakeHttp::new(vec![next(THIRD)]));
        assert!(r.more_left);
        let r = check(&FakeHttp::new(vec![next(NEW)]));
        assert_eq!((r.new_codes, r.listed, r.waiting), (0, 1, 0));
    }

    #[test]
    fn once_a_match_is_too_old_the_ones_before_are_not_asked_about() {
        let dir = tempfile::tempdir().unwrap();
        pasted(dir.path());
        let gc = RecentGc {
            known: vec![(START, 24 * 60), (THIRD, 24 * 50), (NEW, 24)],
            ..Default::default()
        };
        let http = FakeHttp::new(vec![next(THIRD), next(NEW), latest()]);
        let r = run(dir.path(), &http, &gc).0.unwrap();
        assert_eq!(r.listed, 1);
        assert_eq!(gc.asked.lock().unwrap().len(), 2);
        assert_eq!(statuses(dir.path()), [(NEW.into(), Status::Listed)]);
    }

    #[test]
    fn get_demo_downloads_a_listed_match() {
        let dir = tempfile::tempdir().unwrap();
        pasted(dir.path());
        let gc = RecentGc {
            recent: vec![(START, 20), (NEW, 30)],
            ..Default::default()
        };
        run(dir.path(), &FakeHttp::new(vec![latest()]), &gc)
            .0
            .unwrap();
        let settings = Settings::default();
        let http = FakeHttp::new(vec![(200, bz2(&fake_demo()))]);
        let r = fetch_demos(
            &mut Ctx {
                dir: dir.path(),
                store: &AccountStore::open(dir.path()),
                http: &http,
                gc: &FakeGc(match_list(99, Some(URL), 3)),
                settings: &settings,
                download: false,
                analyze: false,
                max_codes: 0,
                pause: Duration::ZERO,
                log: &mut |_| {},
                on: &mut |_| {},
            },
            &[NEW.to_string()],
        )
        .unwrap();
        assert_eq!(r.downloaded, 1);
        assert_eq!(
            statuses(dir.path()),
            [
                (NEW.into(), Status::Downloaded),
                (START.into(), Status::Listed)
            ]
        );
        // Still an earlier match: no clips by themselves.
        let lib = Library::load(dir.path()).unwrap();
        assert!(lib.get(NEW).unwrap().earlier);
    }

    #[test]
    fn empty_share_code_starts_from_the_newest_match() {
        let dir = tempfile::tempdir().unwrap();
        pasted(dir.path());
        let mut a = Account::load(dir.path()).unwrap();
        a.last_share_code.clear();
        a.save(dir.path()).unwrap();
        let gc = RecentGc {
            recent: vec![(NEW, 30), (START, 20)],
            ..Default::default()
        };
        let http = FakeHttp::new(vec![latest()]);
        let (r, _) = run(dir.path(), &http, &gc);
        let r = r.unwrap();
        assert_eq!((r.new_codes, r.listed, r.waiting), (1, 1, 1));
        assert_eq!(Account::load(dir.path()).unwrap().last_share_code, START);
        // The newest one waits for its demo, the one before is listed.
        assert_eq!(
            statuses(dir.path()),
            [
                (START.into(), Status::Waiting),
                (NEW.into(), Status::Listed)
            ]
        );
        assert!(http.urls.lock().unwrap()[0].contains("knowncode=CSGO-GADqf"));
    }

    /// A Steam that never answers.
    struct NoSteam;
    impl MatchLookup for NoSteam {
        fn lookup(&self, _m: &crate::download::MatchInfo) -> Result<Vec<u8>> {
            bail!("Steam is not running")
        }
        fn recent(&self, _: u32) -> Result<Vec<u8>> {
            bail!("Steam is not running")
        }
    }

    #[test]
    fn an_emptied_share_code_comes_back_when_steam_is_silent() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = account(dir.path());
        a.last_share_code.clear();
        a.save(dir.path()).unwrap();
        let r = run(dir.path(), &FakeHttp::new(vec![latest()]), &NoSteam)
            .0
            .unwrap();
        assert_eq!(r.problem.as_deref(), Some("Steam is not running."));
        assert_eq!(Account::load(dir.path()).unwrap().last_share_code, START);

        // With nothing remembered there is nowhere to start.
        pasted(dir.path());
        a.save(dir.path()).unwrap();
        let err = run(dir.path(), &FakeHttp::new(vec![]), &NoSteam)
            .0
            .unwrap_err()
            .to_string();
        assert!(err.contains("Steam is not running. You can"), "{err}");
    }

    #[test]
    fn waits_when_valve_has_no_link_and_retries_later() {
        let dir = tempfile::tempdir().unwrap();
        account(dir.path());
        let http = FakeHttp::new(vec![next(NEW), latest()]);
        let (r, _) = run(dir.path(), &http, &FakeGc(match_list(99, None, 3)));
        let r = r.unwrap();
        assert_eq!(r.waiting, 1);
        assert_eq!(
            Library::load(dir.path()).unwrap().get(NEW).unwrap().status,
            Status::Waiting
        );

        // Next run: nothing new on Steam, but the link is there now.
        let http = FakeHttp::new(vec![latest(), (200, bz2(&fake_demo()))]);
        let (r, _) = run(dir.path(), &http, &FakeGc(match_list(99, Some(URL), 3)));
        let r = r.unwrap();
        assert_eq!((r.new_codes, r.downloaded, r.waiting), (0, 1, 0));
    }

    #[test]
    fn gone_demo_expires() {
        let dir = tempfile::tempdir().unwrap();
        account(dir.path());
        let http = FakeHttp::new(vec![next(NEW), latest(), (404, vec![])]);
        let (r, _) = run(dir.path(), &http, &FakeGc(match_list(99, Some(URL), 3)));
        assert_eq!(r.unwrap().expired, 1);
        assert_eq!(
            Library::load(dir.path()).unwrap().get(NEW).unwrap().status,
            Status::Expired
        );
    }

    #[test]
    fn steam_client_problem_keeps_matches_waiting() {
        let dir = tempfile::tempdir().unwrap();
        account(dir.path());
        let http = FakeHttp::new(vec![next(NEW), next(THIRD), latest()]);
        let (r, _) = run(dir.path(), &http, &NoSteam);
        let r = r.unwrap();
        assert_eq!(r.new_codes, 2);
        assert_eq!(r.waiting, 2);
        assert_eq!(r.problem.as_deref(), Some("Steam is not running."));
    }

    #[test]
    fn incomplete_account_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let http = FakeHttp::new(vec![]);
        let (r, _) = run(dir.path(), &http, &FakeGc(vec![]));
        let err = format!("{:#}", r.unwrap_err());
        assert!(err.contains("SteamID64"), "{err}");
        assert!(http.urls.lock().unwrap().is_empty());
    }

    #[test]
    fn imports_from_the_folder_once() {
        let dir = tempfile::tempdir().unwrap();
        account(dir.path());
        let downloads = dir.path().join("Downloads");
        std::fs::create_dir_all(&downloads).unwrap();
        let src = downloads.join("1-abc-1-1.dem.gz");
        std::fs::write(&src, gz(&fake_demo())).unwrap();

        let settings = Settings::default();
        let http = FakeHttp::new(vec![]);
        let gc = FakeGc(vec![]);
        let mut log = |_: &str| {};
        let mut ctx = Ctx {
            dir: dir.path(),
            store: &AccountStore::open(dir.path()),
            http: &http,
            gc: &gc,
            settings: &settings,
            download: false,
            analyze: false,
            max_codes: 20,
            pause: Duration::ZERO,
            log: &mut log,
            on: &mut |_| {},
        };
        let e = import_file(&mut ctx, &src).unwrap();
        assert_eq!(e.status, Status::Downloaded);
        let demo = e.demo.clone().unwrap();
        assert_eq!(demo, dir.path().join("demos/1-abc-1-1.dem"));
        assert_eq!(std::fs::read(&demo).unwrap(), fake_demo());

        let again = import_file(&mut ctx, &src).unwrap();
        assert_eq!(again.demo, e.demo);
        assert_eq!(Library::load(dir.path()).unwrap().entries.len(), 1);

        let junk = downloads.join("broken.dem.gz");
        std::fs::write(&junk, gz(b"<html>")).unwrap();
        assert_eq!(import_file(&mut ctx, &junk).unwrap().status, Status::Failed);
    }

    /// The public Mirage demo, if scripts/fetch-test-demo.sh has been run.
    fn test_demo() -> Option<Vec<u8>> {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("demos/test_demo.dem");
        if let Ok(b) = std::fs::read(&p) {
            return Some(b);
        }
        assert!(
            std::env::var_os("CS2CLIP_REQUIRE_DEMO").is_none(),
            "test demo missing"
        );
        eprintln!("skipping: demos/test_demo.dem not found");
        None
    }

    #[test]
    fn full_run_analyses_a_real_demo() {
        let Some(demo) = test_demo() else { return };
        let dir = tempfile::tempdir().unwrap();
        account(dir.path());
        let http = FakeHttp::new(vec![next(NEW), latest(), (200, demo)]);
        let (r, _) = run(dir.path(), &http, &FakeGc(match_list(99, Some(URL), 24)));
        let r = r.unwrap();
        assert_eq!((r.downloaded, r.analyzed), (1, 1), "{r:?}");
        let lib = Library::load(dir.path()).unwrap();
        let e = lib.get(NEW).unwrap();
        assert_eq!(e.status, Status::Analyzed);
        let s = e.summary.as_ref().unwrap();
        // The account's SteamID is not in this demo, so everyone counts.
        assert_eq!(s.player, None);
        assert!(s.moments >= 10, "{s:?}");
        let json = std::fs::read_to_string(s.moments_file.as_ref().unwrap()).unwrap();
        assert!(json.trim_start().starts_with('['));
    }

    #[test]
    fn names() {
        assert_eq!(plain_demo_name("a.dem.gz"), "a.dem");
        assert_eq!(plain_demo_name("a.DEM.ZST"), "a.DEM");
        assert_eq!(plain_demo_name("a.dem"), "a.dem");
        assert_eq!(
            moments_file(Path::new("/x/valve-1.dem")),
            Path::new("/x/valve-1.moments.json")
        );
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.dem"), b"").unwrap();
        assert_eq!(free_name(dir.path(), "a.dem"), dir.path().join("a-2.dem"));
    }

    #[test]
    fn report_sentence() {
        let r = Report {
            new_codes: 2,
            downloaded: 1,
            analyzed: 1,
            waiting: 1,
            ..Default::default()
        };
        assert_eq!(
            r.sentence(),
            "2 new matches, 1 downloaded, 1 analysed, 1 waiting."
        );
        let r = Report {
            recent: Some(0),
            ..Default::default()
        };
        assert!(r.sentence().contains("no recent Valve matches"));
        let r = Report {
            recent: Some(8),
            recent_old: 8,
            ..Default::default()
        };
        assert_eq!(
            r.sentence(),
            "No new matches. The last 8 matches Steam lists are older than 30 days."
        );
    }

    #[test]
    fn matches_from_an_older_version_are_read_again() {
        let dir = tempfile::tempdir().unwrap();
        let demo = dir.path().join("a.dem");
        std::fs::write(&demo, b"not a demo").unwrap();
        let mut lib = Library::default();
        for (key, analysis, file) in [
            ("old", 0, Some(demo.clone())),
            ("new", ANALYSIS, Some(demo)),
            ("gone", 0, Some(dir.path().join("gone.dem"))),
        ] {
            let mut e = Entry::new(key.into(), Source::Folder, 1);
            e.status = Status::Analyzed;
            e.demo = file;
            e.summary = Some(Summary {
                moments: 4,
                analysis,
                ..Default::default()
            });
            lib.add(e);
        }
        lib.save(dir.path()).unwrap();
        assert_eq!(outdated(&lib), ["old"]);
        // One that cannot be read keeps what it had.
        let n = refresh_analyses(
            dir.path(),
            &AccountStore::open(dir.path()),
            &Settings::default(),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(n, 0);
        assert_eq!(Library::load(dir.path()).unwrap(), lib);
    }
}
