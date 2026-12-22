//! Plain data extracted from a demo. Everything downstream (detection,
//! scoring, clip planning) works on these types only, so it can be tested
//! with hand-made fixtures and never needs a real `.dem` file.

use serde::{Deserialize, Serialize};

/// Player slot as used by game events (`userid`): controller entity index - 1.
pub type Slot = u8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Team {
    Spectator,
    T,
    Ct,
}

impl Team {
    pub fn from_num(n: u64) -> Option<Team> {
        match n {
            1 => Some(Team::Spectator),
            2 => Some(Team::T),
            3 => Some(Team::Ct),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerInfo {
    pub slot: Slot,
    pub steamid: u64,
    pub name: String,
}

/// One player's state on one tick. Only stored while the player is alive.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub tick: u32,
    /// Feet position in world units.
    pub pos: [f32; 3],
    /// Degrees, positive looks down. Range -90..90.
    pub pitch: f32,
    /// Degrees, range -180..180.
    pub yaw: f32,
    pub health: u8,
    /// 0.0 standing .. 1.0 fully crouched.
    pub duck: f32,
    pub scoped: bool,
    /// Bit `n` is set when the player in slot `n` currently spots this player
    /// (the server's radar visibility check, so it is approximate).
    pub spotted_by: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Kill {
    pub tick: u32,
    pub attacker: Slot,
    pub victim: Slot,
    pub weapon: String,
    pub headshot: bool,
    pub penetrated: bool,
    pub through_smoke: bool,
    pub noscope: bool,
    pub attacker_blind: bool,
    /// In metres as reported by the game.
    pub distance: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shot {
    pub tick: u32,
    pub shooter: Slot,
    pub weapon: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Round {
    /// 1-based round number.
    pub number: u32,
    /// Tick when freeze time ended (players can move).
    pub live_tick: u32,
    /// Tick when the round ended, if it did.
    pub end_tick: Option<u32>,
    /// Team that won the round, from the `round_end` event.
    #[serde(default)]
    pub winner: Option<Team>,
    /// Players alive on T or CT when freeze time ended, with their team.
    #[serde(default)]
    pub roster: Vec<RosterEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterEntry {
    pub slot: Slot,
    pub team: Team,
}

/// Everything the detector needs from one demo.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Timeline {
    pub map: String,
    pub tick_rate: f32,
    pub players: Vec<PlayerInfo>,
    /// `tracks[slot]` holds that player's samples ordered by tick.
    pub tracks: Vec<Vec<Sample>>,
    pub kills: Vec<Kill>,
    pub shots: Vec<Shot>,
    pub rounds: Vec<Round>,
    /// The last tick in the demo, 0 when it is not known.
    #[serde(default)]
    pub last_tick: u32,
}

impl Timeline {
    pub fn player(&self, slot: Slot) -> Option<&PlayerInfo> {
        self.players.iter().find(|p| p.slot == slot)
    }

    pub fn track(&self, slot: Slot) -> &[Sample] {
        self.tracks
            .get(slot as usize)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// Latest sample at or before `tick`, if it is not older than `max_age` ticks.
    pub fn sample_at(&self, slot: Slot, tick: u32, max_age: u32) -> Option<&Sample> {
        let track = self.track(slot);
        let idx = track.partition_point(|s| s.tick <= tick);
        let s = track.get(idx.checked_sub(1)?)?;
        (tick - s.tick <= max_age).then_some(s)
    }

    /// Samples with `from <= tick <= to`.
    pub fn samples_between(&self, slot: Slot, from: u32, to: u32) -> &[Sample] {
        let track = self.track(slot);
        let a = track.partition_point(|s| s.tick < from);
        let b = track.partition_point(|s| s.tick <= to);
        &track[a..b.max(a)]
    }

    /// Round that was live at `tick`.
    pub fn round_at(&self, tick: u32) -> Option<&Round> {
        self.rounds
            .iter()
            .rev()
            .find(|r| r.live_tick <= tick && r.end_tick.is_none_or(|e| tick <= e + 64 * 3))
    }

    /// The last tick that can belong to `r`: its end, or for a round whose end
    /// is not in the demo, the tick before the next one starts.
    pub fn round_limit(&self, r: &Round) -> u32 {
        r.end_tick.unwrap_or_else(|| {
            let next = self.rounds.iter().map(|n| n.live_tick);
            next.filter(|t| *t > r.live_tick)
                .min()
                .map(|t| t - 1)
                .or_else(|| {
                    self.tracks
                        .iter()
                        .filter_map(|t| Some(t.last()?.tick))
                        .max()
                })
                .unwrap_or(0)
        })
    }

    /// Team of `slot` in the round live at `tick`, from that round's roster.
    pub fn team_at(&self, slot: Slot, tick: u32) -> Option<Team> {
        self.round_at(tick)?
            .roster
            .iter()
            .find(|e| e.slot == slot)
            .map(|e| e.team)
    }

    /// Resolve a player by exact steamid or case-insensitive name substring.
    pub fn find_player(&self, query: &str) -> Option<&PlayerInfo> {
        if let Ok(id) = query.parse::<u64>()
            && let Some(p) = self.players.iter().find(|p| p.steamid == id)
        {
            return Some(p);
        }
        let q = query.to_lowercase();
        self.players
            .iter()
            .find(|p| p.name.to_lowercase() == q)
            .or_else(|| {
                self.players
                    .iter()
                    .find(|p| p.name.to_lowercase().contains(&q))
            })
    }

    pub fn seconds(&self, ticks: f32) -> f32 {
        ticks / self.tick_rate
    }

    pub fn ticks(&self, seconds: f32) -> u32 {
        (seconds * self.tick_rate).round().max(0.0) as u32
    }
}
