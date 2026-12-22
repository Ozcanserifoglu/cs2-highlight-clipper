//! Clutch detection: a player left alone on their team against one or more
//! enemies.
//!
//! Who is alive comes from the round's roster (taken when freeze time ends)
//! and from deaths: a `player_death` event when there is one, otherwise the
//! last tick the player was seen alive (falls, the bomb, disconnects).

use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::model::{Round, Slot, Team, Timeline};

/// One 1vX situation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Clutch {
    pub player: Slot,
    pub team: Team,
    /// Enemies alive when the player became the last one on their team.
    pub opponents: u8,
    pub won: bool,
    /// The last teammate died here.
    pub start_tick: u32,
    /// The round ended here, or the clutching player died.
    pub end_tick: u32,
    /// Enemies the player killed after `start_tick`.
    pub kills: u8,
}

impl Clutch {
    /// "1v3 clutch", or "1v3 clutch (lost)".
    pub fn label(&self) -> String {
        if self.won {
            format!("1v{} clutch", self.opponents)
        } else {
            format!("1v{} clutch (lost)", self.opponents)
        }
    }
}

/// Every clutch in the demo worth showing under `cfg`: won ones with at
/// least `clutch_min_kills` kills and lost ones with at least
/// `clutch_lost_min_kills`.
pub fn find_clutches(tl: &Timeline, cfg: &Config) -> Vec<Clutch> {
    let mut out = Vec::new();
    for r in &tl.rounds {
        for c in round_clutches(tl, r) {
            let enough = if c.won {
                c.kills as u32 >= cfg.clutch_min_kills
            } else {
                cfg.clutch_lost_min_kills > 0 && c.kills as u32 >= cfg.clutch_lost_min_kills
            };
            if enough && c.opponents as u32 >= cfg.clutch_min_opponents.max(1) {
                out.push(c);
            }
        }
    }
    out
}

/// All 1vX situations in one round, whether or not they are worth a clip.
pub fn round_clutches(tl: &Timeline, r: &Round) -> Vec<Clutch> {
    if r.roster.len() < 2 {
        return Vec::new();
    }
    let end = tl.round_limit(r);
    let grace = tl.ticks(0.5);

    // When did each rostered player die (None: alive at round end)?
    let mut deaths: Vec<(u32, Slot)> = Vec::new();
    for e in &r.roster {
        let by_event = tl
            .kills
            .iter()
            .filter(|k| k.victim == e.slot && k.tick >= r.live_tick && k.tick <= end)
            .map(|k| k.tick)
            .min();
        let by_track = tl
            .samples_between(e.slot, r.live_tick, end)
            .last()
            .map(|s| s.tick)
            .filter(|&t| t + grace < end)
            .map(|t| t + 1);
        if let Some(t) = by_event.or(by_track) {
            deaths.push((t, e.slot));
        }
    }
    deaths.sort_unstable();

    let team_of = |slot: Slot| r.roster.iter().find(|e| e.slot == slot).map(|e| e.team);
    let start_count = |team: Team| r.roster.iter().filter(|e| e.team == team).count();
    let mut alive: Vec<Slot> = r.roster.iter().map(|e| e.slot).collect();
    let mut started: Vec<(Team, Slot, u32, usize)> = Vec::new();

    let mut i = 0;
    while i < deaths.len() {
        let tick = deaths[i].0;
        while i < deaths.len() && deaths[i].0 == tick {
            alive.retain(|&s| s != deaths[i].1);
            i += 1;
        }
        for team in [Team::T, Team::Ct] {
            if start_count(team) < 2 || started.iter().any(|s| s.0 == team) {
                continue;
            }
            let mine: Vec<Slot> = alive
                .iter()
                .copied()
                .filter(|&s| team_of(s) == Some(team))
                .collect();
            let enemies = alive.iter().filter(|&&s| team_of(s) != Some(team)).count();
            if mine.len() == 1 && enemies >= 1 {
                started.push((team, mine[0], tick, enemies));
            }
        }
    }

    started
        .into_iter()
        .map(|(team, player, start_tick, opponents)| {
            let death = deaths.iter().find(|d| d.1 == player).map(|d| d.0);
            // When the last enemy died (None: not all of them did).
            let last_enemy = r
                .roster
                .iter()
                .filter(|e| e.team != team)
                .map(|e| deaths.iter().find(|d| d.1 == e.slot).map(|d| d.0))
                .collect::<Option<Vec<u32>>>()
                .and_then(|v| v.into_iter().max());
            let won = match r.winner {
                Some(w) => w == team,
                // The demo does not say: won if every enemy died first.
                None => match (last_enemy, death) {
                    (Some(e), Some(d)) => e < d,
                    (Some(_), None) => true,
                    (None, _) => false,
                },
            };
            let mut end_tick = death.unwrap_or(end).min(end);
            if let (None, true, Some(e)) = (r.end_tick, won, last_enemy) {
                // Without the round's end, the last kill is what decided it.
                end_tick = end_tick.min(e);
            }
            let kills = tl
                .kills
                .iter()
                .filter(|k| {
                    k.attacker == player
                        && k.tick >= start_tick
                        && k.tick <= end
                        && team_of(k.victim).is_some_and(|t| t != team)
                })
                .count();
            Clutch {
                player,
                team,
                opponents: opponents.min(255) as u8,
                won,
                start_tick,
                end_tick,
                kills: kills.min(255) as u8,
            }
        })
        .collect()
}
