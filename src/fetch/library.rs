//! `library.json`: every match we know about and what became of it.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::detect::{HighlightKind, Moment};
use crate::download::decode_share_code;
use crate::fetch::account::write_private;

pub const LIBRARY_FILE: &str = "library.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// Valve matchmaking or Premier, found through the Steam Web API.
    Valve,
    /// Picked up from the watched folder (FACEIT and others).
    Folder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Known, and its demo is downloaded when the player asks for it.
    Listed,
    /// Asked for, but there is no demo yet.
    Waiting,
    /// Demo on disk, analysis failed or was skipped.
    Downloaded,
    /// Demo on disk and analysed.
    Analyzed,
    /// Valve no longer has the demo (they keep them about a month).
    Expired,
    /// Something went wrong that a retry will not fix.
    Failed,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Listed => "not downloaded",
            Status::Waiting => "waiting",
            Status::Downloaded => "downloaded",
            Status::Analyzed => "analysed",
            Status::Expired => "expired",
            Status::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Win,
    Loss,
    Draw,
}

/// How a Valve match went for the player, as Steam's reply has it. Whatever
/// the reply does not hold stays `None`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scoreboard {
    /// Rounds won by the player's team and by the other one.
    pub rounds: Option<(u32, u32)>,
    pub outcome: Option<Outcome>,
    /// The player's own kills, deaths and assists.
    pub kda: Option<(u32, u32, u32)>,
}

/// What the analysis found, short enough to list.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Summary {
    /// Whose moments were counted. `None`: everyone in the demo.
    pub player: Option<String>,
    pub moments: usize,
    pub clutches: usize,
    pub multikills: usize,
    pub peeks: usize,
    pub best_score: Option<f32>,
    pub best_title: Option<String>,
    /// Full analysis as JSON, next to the demo.
    pub moments_file: Option<PathBuf>,
    /// The [`ANALYSIS`] the moments were found with.
    pub analysis: u32,
}

/// Goes up when the app finds moments in another way, so that matches
/// analysed before are read again. 1: rounds without an end in the demo no
/// longer run on to the end of the match.
pub const ANALYSIS: u32 = 1;

impl Summary {
    pub fn from_moments(player: Option<String>, moments: &[Moment]) -> Summary {
        let count = |k| moments.iter().filter(|m| m.has_kind(k)).count();
        Summary {
            player,
            moments: moments.len(),
            clutches: count(HighlightKind::Clutch),
            multikills: count(HighlightKind::MultiKill),
            peeks: count(HighlightKind::Peek),
            best_score: moments.first().map(|m| m.score),
            best_title: moments.first().map(|m| m.title.clone()),
            moments_file: None,
            analysis: ANALYSIS,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Share code for Valve matches, `file name:size` for folder imports.
    pub key: String,
    pub source: Source,
    #[serde(default)]
    pub share_code: Option<String>,
    #[serde(default)]
    pub match_id: Option<u64>,
    #[serde(default)]
    pub map: Option<String>,
    /// Unix time the match was played, when known.
    #[serde(default)]
    pub played_at: Option<u64>,
    /// Unix time we first saw it.
    pub added_at: u64,
    pub status: Status,
    #[serde(default)]
    pub demo: Option<PathBuf>,
    /// Last thing worth telling the user (why it waits, why it failed).
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub summary: Option<Summary>,
    /// Unix time the app made this match's clips on its own, so it does
    /// not make them twice.
    #[serde(default)]
    pub rendered_at: Option<u64>,
    /// An earlier match from Steam's list, not one the app saw come in. The
    /// app never makes clips of these by itself.
    #[serde(default)]
    pub earlier: bool,
    #[serde(default)]
    pub result: Option<Scoreboard>,
}

impl Entry {
    pub fn new(key: String, source: Source, added_at: u64) -> Entry {
        Entry {
            key,
            source,
            share_code: None,
            match_id: None,
            map: None,
            played_at: None,
            added_at,
            status: Status::Waiting,
            demo: None,
            note: String::new(),
            summary: None,
            rendered_at: None,
            earlier: false,
            result: None,
        }
    }

    /// A Valve match known by its share code.
    pub fn valve(code: &str, added_at: u64) -> Entry {
        let mut e = Entry::new(code.to_string(), Source::Valve, added_at);
        e.share_code = Some(code.to_string());
        e.match_id = decode_share_code(code).ok().map(|m| m.match_id);
        e
    }

    /// The match was played more than `days` days before `now`.
    pub fn older_than(&self, days: u64, now: u64) -> bool {
        self.played_at
            .is_some_and(|t| now.saturating_sub(t) > days * 86_400)
    }

    /// Whether the player can ask for the demo of this match.
    pub fn can_fetch(&self) -> bool {
        self.source == Source::Valve && matches!(self.status, Status::Listed | Status::Waiting)
    }

    /// Short name to show in lists.
    pub fn title(&self) -> String {
        let when = match (self.status, self.played_at) {
            // The day we first saw an earlier match says nothing about it.
            (Status::Listed, None) => "date not known yet".to_string(),
            (_, at) => crate::fetch::date(at.unwrap_or(self.added_at)),
        };
        let map = self.map.as_deref().unwrap_or(match self.source {
            Source::Valve => "Valve match",
            Source::Folder => "demo",
        });
        format!("{map}  ·  {when}")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Library {
    pub entries: Vec<Entry>,
    /// Share code the app itself last got to on Steam. Matches after it are
    /// new; when the player pastes another code, the ones after that are not.
    #[serde(default)]
    pub caught_up_to: Option<String>,
}

impl Library {
    pub fn path(dir: &Path) -> PathBuf {
        dir.join(LIBRARY_FILE)
    }

    pub fn load(dir: &Path) -> Result<Library> {
        let path = Self::path(dir);
        if !path.exists() {
            return Ok(Library::default());
        }
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let json = serde_json::to_string_pretty(self)?;
        write_private(&Self::path(dir), json.as_bytes())
    }

    pub fn get(&self, key: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.key == key)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.key == key)
    }

    /// Add an entry unless one with the same key exists. Returns true when added.
    pub fn add(&mut self, e: Entry) -> bool {
        if self.get(&e.key).is_some() {
            return false;
        }
        self.entries.push(e);
        true
    }

    /// The Valve match with this match id, whatever its share code says.
    pub fn valve_mut(&mut self, match_id: u64) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| {
            e.source == Source::Valve
                && (e.match_id == Some(match_id)
                    || e.share_code
                        .as_deref()
                        .and_then(|c| decode_share_code(c).ok())
                        .is_some_and(|m| m.match_id == match_id))
        })
    }

    /// Newest first, for showing.
    pub fn newest_first(&self) -> Vec<&Entry> {
        let mut v: Vec<&Entry> = self.entries.iter().collect();
        v.sort_by_key(|e| std::cmp::Reverse(e.played_at.unwrap_or(e.added_at)));
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_load_and_dedupe() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::default();
        assert!(lib.add(Entry::new("A".into(), Source::Valve, 10)));
        assert!(!lib.add(Entry::new("A".into(), Source::Valve, 20)));
        let mut b = Entry::new("b.dem.gz:123".into(), Source::Folder, 30);
        b.status = Status::Analyzed;
        b.summary = Some(Summary {
            moments: 4,
            best_score: Some(81.5),
            ..Default::default()
        });
        lib.add(b);
        lib.save(dir.path()).unwrap();
        let back = Library::load(dir.path()).unwrap();
        assert_eq!(back, lib);
        assert_eq!(back.newest_first()[0].key, "b.dem.gz:123");
    }

    #[test]
    fn missing_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Library::load(dir.path()).unwrap().entries.is_empty());
    }
}
