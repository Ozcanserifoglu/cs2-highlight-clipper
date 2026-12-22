//! Turns a CS2 `.dem` file into a [`Timeline`] using the `source2-demo` crate.
//!
//! Field notes (checked against demoparser2 on a real matchmaking demo):
//! - Pawn origin is `cell * 512 - 16384 + vec` per axis.
//! - `m_angEyeAngles` comes out of source2-demo shifted by +180 degrees on
//!   both pitch and yaw compared with what the game shows, so we subtract 180
//!   and wrap (except the unset default 0.0).
//! - `m_bSpottedByMask` bits are player slots (matches demoparser2's
//!   `approximate_spotted_by`).
//! - `userid` / `attacker` in game events are player slots, which equal the
//!   controller entity index minus one.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;

use anyhow::{Context as _, Result};
use source2_demo::prelude::*;
use source2_demo::proto::CDemoFileHeader;

use crate::geometry::wrap_deg;
use crate::model::*;

const MAX_PLAYER_SLOTS: usize = 64;
const CELL_WIDTH: f32 = 512.0;
const WORLD_HALF: f32 = 16384.0;

/// Parse a demo file from disk. `.dem.gz`, `.dem.zst` (FACEIT) and
/// `.dem.bz2` (Valve) are unpacked in memory first.
pub fn parse_file(path: &Path) -> Result<Timeline> {
    let bytes = read_demo(path)?;
    parse_bytes(&bytes).with_context(|| format!("parsing {}", path.display()))
}

/// Read a demo, unpacking gzip, bzip2 or zstd by their first bytes.
pub fn read_demo(path: &Path) -> Result<Vec<u8>> {
    let f = std::fs::File::open(path).with_context(|| format!("reading {}", path.display()))?;
    let mut out = Vec::new();
    crate::fetch::unpack::unpack(f, &mut out)
        .with_context(|| format!("reading {}", path.display()))?;
    Ok(out)
}

/// Parse demo bytes that are already in memory.
pub fn parse_bytes(bytes: &[u8]) -> Result<Timeline> {
    parse_with(bytes, true)
}

/// The same for a demo without `round_end` events, for the tests.
#[doc(hidden)]
pub fn parse_without_round_end(bytes: &[u8]) -> Result<Timeline> {
    parse_with(bytes, false)
}

fn parse_with(bytes: &[u8], round_end: bool) -> Result<Timeline> {
    let mut parser = Parser::from_slice(bytes).map_err(|e| anyhow::anyhow!("{e}"))?;
    let collector: Rc<RefCell<Collector>> = parser.register_observer::<Collector>();
    collector.borrow_mut().no_round_end = !round_end;
    parser.run_to_end().map_err(|e| anyhow::anyhow!("{e}"))?;
    let c = collector.take();
    Ok(c.finish())
}

#[derive(Default)]
struct Collector {
    map: String,
    playback: Option<(u32, f32)>,
    players: BTreeMap<Slot, PlayerInfo>,
    tracks: Vec<Vec<Sample>>,
    kills: Vec<Kill>,
    shots: Vec<Shot>,
    rounds: Vec<Round>,
    warmup: bool,
    match_started: bool,
    /// Team and alive flag per slot, refreshed every tick.
    live_players: BTreeMap<Slot, (Team, bool)>,
    total_rounds_played: i64,
    last_tick: u32,
    /// Leave `round_end` events out.
    no_round_end: bool,
}

impl Collector {
    fn finish(mut self) -> Timeline {
        let tick_rate = match self.playback {
            Some((ticks, secs)) if ticks > 0 && secs > 0.0 => {
                // CS2 servers run at 64 ticks/s; snap small rounding errors.
                let r = ticks as f32 / secs;
                if (r - 64.0).abs() < 2.0 { 64.0 } else { r }
            }
            _ => 64.0,
        };
        // Drop rounds that never went live in a real match (e.g. warmup leftovers).
        self.rounds.retain(|r| r.number > 0);
        Timeline {
            map: self.map,
            tick_rate,
            players: self.players.into_values().collect(),
            tracks: self.tracks,
            kills: self.kills,
            shots: self.shots,
            rounds: self.rounds,
            last_tick: self.last_tick,
        }
    }

    /// Some Valve demos have no `round_end` for a round. The game's own state
    /// tells the same on the same tick: who won, and one more round played.
    fn end_round_by_state(&mut self, tick: u32, win_status: i64) {
        if let Some(r) = self.rounds.last_mut()
            && r.end_tick.is_none()
            && tick > r.live_tick
            && (win_status != 0 || self.total_rounds_played >= i64::from(r.number))
        {
            r.end_tick = Some(tick);
            r.winner = Team::from_num(win_status.max(0) as u64)
                .filter(|t| matches!(t, Team::T | Team::Ct));
        }
    }

    fn live(&self) -> bool {
        self.match_started && !self.warmup
    }
}

#[observer]
#[uses_all]
impl Collector {
    #[on_message]
    fn on_header(&mut self, header: CDemoFileHeader) -> ObserverResult {
        self.map = header.map_name().to_string();
        Ok(())
    }

    #[on_tick_end]
    fn on_tick(&mut self, ctx: &Context) -> ObserverResult {
        let tick = ctx.tick();
        // Counted here because the file header can name a later tick than
        // the last one that is really in the demo.
        self.last_tick = self.last_tick.max(tick);
        let ents = ctx.entities();

        if let Ok(rules) = ents.get_by_class_name("CCSGameRulesProxy") {
            self.warmup = prop_bool(rules, "m_pGameRules.m_bWarmupPeriod").unwrap_or(false);
            self.match_started =
                prop_bool(rules, "m_pGameRules.m_bHasMatchStarted").unwrap_or(true);
            if let Some(n) = prop_i64(rules, "m_pGameRules.m_totalRoundsPlayed") {
                self.total_rounds_played = n;
            }
            let won = prop_i64(rules, "m_pGameRules.m_iRoundWinStatus").unwrap_or(0);
            self.end_round_by_state(tick, won);
        }

        for index in 1..=MAX_PLAYER_SLOTS {
            let Ok(ctrl) = ents.get_by_index(index) else {
                continue;
            };
            if ctrl.class().name() != "CCSPlayerController" {
                continue;
            }
            let slot = (index - 1) as Slot;
            let steamid = prop_u64(ctrl, "m_steamID").unwrap_or(0);
            let name = prop_string(ctrl, "m_iszPlayerName").unwrap_or_default();
            let team = prop_u64(ctrl, "m_iTeamNum").and_then(Team::from_num);
            let alive = prop_bool(ctrl, "m_bPawnIsAlive").unwrap_or(false);
            match team {
                Some(t @ (Team::T | Team::Ct)) => {
                    self.live_players.insert(slot, (t, alive));
                }
                _ => {
                    self.live_players.remove(&slot);
                }
            }
            if matches!(team, Some(Team::T | Team::Ct)) && (steamid != 0 || !name.is_empty()) {
                let entry = self.players.entry(slot).or_insert_with(|| PlayerInfo {
                    slot,
                    steamid,
                    name: name.clone(),
                });
                // Keep the latest identity; slots are stable within a match.
                entry.steamid = steamid;
                if !name.is_empty() {
                    entry.name = name;
                }
            }

            if !alive {
                continue;
            }
            let Some(handle) = prop_u64(ctrl, "m_hPlayerPawn") else {
                continue;
            };
            let Ok(pawn) = ents.get_by_handle(handle as usize) else {
                continue;
            };
            let Some(pos) = pawn_origin(pawn) else {
                continue;
            };
            let (pitch, yaw) = match pawn.get_property("m_angEyeAngles") {
                Ok(FieldValue::Vector3D(a)) => (eye_angle(a[0]), eye_angle(a[1])),
                _ => continue,
            };
            let health = prop_i64(pawn, "m_iHealth").unwrap_or(0).clamp(0, 255) as u8;
            if health == 0 {
                continue;
            }
            let mask_lo = prop_u64(pawn, "m_entitySpottedState.m_bSpottedByMask.0000").unwrap_or(0);
            let mask_hi = prop_u64(pawn, "m_entitySpottedState.m_bSpottedByMask.0001").unwrap_or(0);
            let sample = Sample {
                tick,
                pos,
                pitch,
                yaw,
                health,
                duck: prop_f32(pawn, "m_pMovementServices.m_flDuckAmount").unwrap_or(0.0),
                scoped: prop_bool(pawn, "m_bIsScoped").unwrap_or(false),
                spotted_by: (mask_lo & 0xffff_ffff) | ((mask_hi & 0xffff_ffff) << 32),
            };
            let s = slot as usize;
            if self.tracks.len() <= s {
                self.tracks.resize_with(s + 1, Vec::new);
            }
            self.tracks[s].push(sample);
        }
        Ok(())
    }

    #[on_game_event]
    fn on_event(&mut self, ctx: &Context, ev: &GameEvent) -> ObserverResult {
        let tick = ctx.tick();
        match ev.name() {
            "player_death" => {
                if !self.live() {
                    return Ok(());
                }
                let (Some(victim), Some(attacker)) =
                    (ev_slot(ev, "userid"), ev_slot(ev, "attacker"))
                else {
                    return Ok(());
                };
                self.kills.push(Kill {
                    tick,
                    attacker,
                    victim,
                    weapon: ev_string(ev, "weapon").unwrap_or_default(),
                    headshot: ev_bool(ev, "headshot"),
                    penetrated: ev_i64(ev, "penetrated").unwrap_or(0) > 0,
                    through_smoke: ev_bool(ev, "thrusmoke"),
                    noscope: ev_bool(ev, "noscope"),
                    attacker_blind: ev_bool(ev, "attackerblind"),
                    distance: ev_f32(ev, "distance").unwrap_or(0.0),
                });
            }
            "weapon_fire" => {
                if !self.live() {
                    return Ok(());
                }
                if let Some(shooter) = ev_slot(ev, "userid") {
                    let weapon = ev_string(ev, "weapon").unwrap_or_default();
                    let weapon = weapon
                        .strip_prefix("weapon_")
                        .unwrap_or(&weapon)
                        .to_string();
                    self.shots.push(Shot {
                        tick,
                        shooter,
                        weapon,
                    });
                }
            }
            "round_freeze_end" => {
                if !self.live() {
                    return Ok(());
                }
                let roster = self
                    .live_players
                    .iter()
                    .filter(|(_, (_, alive))| *alive)
                    .map(|(&slot, &(team, _))| RosterEntry { slot, team })
                    .collect();
                self.rounds.push(Round {
                    number: (self.total_rounds_played + 1).max(1) as u32,
                    live_tick: tick,
                    end_tick: None,
                    winner: None,
                    roster,
                });
            }
            "round_end" if !self.no_round_end => {
                if let Some(r) = self.rounds.last_mut()
                    && r.end_tick.is_none()
                {
                    r.end_tick = Some(tick);
                    r.winner = ev_i64(ev, "winner").and_then(|n| Team::from_num(n as u64));
                }
            }
            _ => {}
        }
        Ok(())
    }

    #[on_stop]
    fn on_stop(&mut self, ctx: &Context) -> ObserverResult {
        let info = ctx.replay_info();
        self.playback = Some((info.playback_ticks() as u32, info.playback_time()));
        Ok(())
    }
}

/// source2-demo yields eye angles shifted by +180; an exact 0.0 is the
/// default before the angle is first networked and is not shifted.
fn eye_angle(raw: f32) -> f32 {
    if raw == 0.0 {
        0.0
    } else {
        wrap_deg(raw - 180.0)
    }
}

fn pawn_origin(pawn: &Entity) -> Option<[f32; 3]> {
    let mut out = [0.0f32; 3];
    for (i, axis) in ["X", "Y", "Z"].iter().enumerate() {
        let base = "CBodyComponent.m_skeletonInstance.m_vecOrigin";
        let cell = prop_f32(pawn, &format!("{base}.m_cell{axis}"))?;
        let off = prop_f32(pawn, &format!("{base}.m_vec{axis}"))?;
        out[i] = cell * CELL_WIDTH - WORLD_HALF + off;
    }
    Some(out)
}

// ---- field helpers -------------------------------------------------------

fn prop_f64(e: &Entity, name: &str) -> Option<f64> {
    Some(match e.get_property(name).ok()? {
        FieldValue::Float(v) => *v as f64,
        FieldValue::Signed8(v) => *v as f64,
        FieldValue::Signed16(v) => *v as f64,
        FieldValue::Signed32(v) => *v as f64,
        FieldValue::Signed64(v) => *v as f64,
        FieldValue::Unsigned8(v) => *v as f64,
        FieldValue::Unsigned16(v) => *v as f64,
        FieldValue::Unsigned32(v) => *v as f64,
        FieldValue::Unsigned64(v) => *v as f64,
        FieldValue::Boolean(v) => *v as u8 as f64,
        _ => return None,
    })
}

fn prop_f32(e: &Entity, name: &str) -> Option<f32> {
    prop_f64(e, name).map(|v| v as f32)
}

fn prop_i64(e: &Entity, name: &str) -> Option<i64> {
    Some(match e.get_property(name).ok()? {
        FieldValue::Signed8(v) => *v as i64,
        FieldValue::Signed16(v) => *v as i64,
        FieldValue::Signed32(v) => *v as i64,
        FieldValue::Signed64(v) => *v,
        FieldValue::Unsigned8(v) => *v as i64,
        FieldValue::Unsigned16(v) => *v as i64,
        FieldValue::Unsigned32(v) => *v as i64,
        FieldValue::Unsigned64(v) => *v as i64,
        _ => return None,
    })
}

fn prop_u64(e: &Entity, name: &str) -> Option<u64> {
    Some(match e.get_property(name).ok()? {
        FieldValue::Unsigned8(v) => *v as u64,
        FieldValue::Unsigned16(v) => *v as u64,
        FieldValue::Unsigned32(v) => *v as u64,
        FieldValue::Unsigned64(v) => *v,
        FieldValue::Signed32(v) => *v as u32 as u64,
        FieldValue::Signed64(v) => *v as u64,
        _ => return None,
    })
}

fn prop_bool(e: &Entity, name: &str) -> Option<bool> {
    match e.get_property(name).ok()? {
        FieldValue::Boolean(v) => Some(*v),
        _ => None,
    }
}

fn prop_string(e: &Entity, name: &str) -> Option<String> {
    match e.get_property(name).ok()? {
        FieldValue::String(s) => Some(s.clone()),
        _ => None,
    }
}

fn ev_i64(ev: &GameEvent, key: &str) -> Option<i64> {
    Some(match ev.get_value(key).ok()? {
        EventValue::Int(v) => *v as i64,
        EventValue::Byte(v) => *v as i64,
        EventValue::U64(v) => *v as i64,
        EventValue::Bool(v) => *v as i64,
        EventValue::Float(v) => *v as i64,
        EventValue::String(_) => return None,
    })
}

/// Event player slot; 65535 / negative / > 63 means "nobody" (world, bomb...).
fn ev_slot(ev: &GameEvent, key: &str) -> Option<Slot> {
    let v = ev_i64(ev, key)?;
    (0..MAX_PLAYER_SLOTS as i64)
        .contains(&v)
        .then_some(v as Slot)
}

fn ev_bool(ev: &GameEvent, key: &str) -> bool {
    ev_i64(ev, key).unwrap_or(0) != 0
}

fn ev_f32(ev: &GameEvent, key: &str) -> Option<f32> {
    match ev.get_value(key).ok()? {
        EventValue::Float(v) => Some(*v),
        _ => ev_i64(ev, key).map(|v| v as f32),
    }
}

fn ev_string(ev: &GameEvent, key: &str) -> Option<String> {
    match ev.get_value(key).ok()? {
        EventValue::String(s) => Some(s.clone()),
        _ => None,
    }
}
