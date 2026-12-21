//! Peek detection and scoring.
//!
//! For every gun kill we rebuild the fight from the attacker's point of view:
//!
//! 1. **Burst**: the attacker's shots leading up to the kill (`first_shot`).
//! 2. **Exposure**: when the victim became visible to the attacker, from the
//!    victim's `spotted_by` mask (the game's own line-of-sight check).
//! 3. **Movement**: how fast the attacker was moving just before the first
//!    shot and whether they stopped (counter-strafed) before shooting.
//! 4. **Aim**: how far the crosshair was from the victim's head when the
//!    victim appeared (pre-aim), and how big the flick to the shot was.
//!
//! Each part becomes a 0..1 component; a weighted sum gives a 0..100 score.
//! Kills by the same player close together are merged into one moment.

pub mod weapons;

use serde::Serialize;

use crate::config::Config;
use crate::geometry::{angle_between, eye_height, len_xy, sub, view_delta, view_dir};
use crate::model::{Kill, Sample, Slot, Timeline};

/// Largest gap between two samples we still treat as continuous movement.
const MAX_SAMPLE_GAP: u32 = 8;
/// Faster than this per tick is a teleport (spawn, round reset), not movement.
const MAX_UNITS_PER_TICK: f32 = 30.0;

#[derive(Debug, Clone, Serialize)]
pub struct Breakdown {
    pub movement: f32,
    pub reaction: f32,
    pub aim: f32,
    pub finish: f32,
}

/// Everything we measured about one kill.
#[derive(Debug, Clone, Serialize)]
pub struct KillAnalysis {
    pub tick: u32,
    pub attacker: Slot,
    pub victim: Slot,
    pub weapon: String,
    pub headshot: bool,
    pub shots: u32,
    pub first_shot_tick: u32,
    /// When the victim became visible to the attacker (None: never spotted,
    /// e.g. wallbang or through smoke).
    pub exposure_tick: Option<u32>,
    /// Exposure -> first shot after it. None when unseen or pre-fired.
    pub reaction_ms: Option<f32>,
    /// False when `reaction_ms` is too short to be a real reaction (see
    /// `Config::reaction_floor_ms`). It is then scored as unknown.
    pub reaction_trusted: bool,
    /// The attacker started shooting before the victim was visible.
    pub prefire: bool,
    pub peak_speed: f32,
    pub shot_speed: f32,
    /// Time from near top speed to accurate speed before the shot.
    pub stop_ms: Option<f32>,
    pub travel: f32,
    /// Crosshair distance from the victim's head when they appeared (degrees).
    pub aim_error_deg: Option<f32>,
    /// How far the crosshair moved from exposure to the first shot (degrees).
    pub flick_deg: Option<f32>,
    pub is_peek: bool,
    pub breakdown: Breakdown,
    pub score: f32,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Pov {
    pub slot: Slot,
    pub steamid: u64,
    pub name: String,
    pub role: PovRole,
}

#[derive(Debug, Clone, Copy, Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PovRole {
    Killer,
    Victim,
}

/// A clip-worthy moment: one or more kills by the same player.
#[derive(Debug, Clone, Serialize)]
pub struct Moment {
    pub rank: usize,
    pub round: Option<u32>,
    pub attacker: Slot,
    pub attacker_name: String,
    pub score: f32,
    pub start_tick: u32,
    pub end_tick: u32,
    pub kills: Vec<KillAnalysis>,
    pub povs: Vec<Pov>,
}

/// Analyse every kill in the timeline and return ranked moments, best first.
/// `only_attacker` keeps moments where that slot got the kills.
pub fn find_moments(tl: &Timeline, cfg: &Config, only_attacker: Option<Slot>) -> Vec<Moment> {
    let mut analyses: Vec<KillAnalysis> = tl
        .kills
        .iter()
        .filter(|k| only_attacker.is_none_or(|a| k.attacker == a))
        .filter_map(|k| analyze_kill(tl, cfg, k))
        .collect();
    analyses.sort_by_key(|a| (a.attacker, a.tick));

    let gap = tl.ticks(cfg.multikill_gap_s);
    let mut groups: Vec<Vec<KillAnalysis>> = Vec::new();
    for a in analyses {
        match groups.last_mut() {
            Some(g)
                if g.last().is_some_and(|l| {
                    l.attacker == a.attacker
                        && a.tick - l.tick <= gap
                        && tl.round_at(l.tick).map(|r| r.number)
                            == tl.round_at(a.tick).map(|r| r.number)
                }) =>
            {
                g.push(a)
            }
            _ => groups.push(vec![a]),
        }
    }

    let mut moments: Vec<Moment> = groups
        .into_iter()
        .filter(|g| cfg.include_non_peeks || g.iter().any(|k| k.is_peek))
        .map(|kills| build_moment(tl, cfg, kills))
        .collect();
    moments.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then(a.start_tick.cmp(&b.start_tick))
    });
    for (i, m) in moments.iter_mut().enumerate() {
        m.rank = i + 1;
    }
    moments
}

fn build_moment(tl: &Timeline, cfg: &Config, kills: Vec<KillAnalysis>) -> Moment {
    let first = &kills[0];
    let last = &kills[kills.len() - 1];
    let fight_start = kills
        .iter()
        .map(|k| {
            k.exposure_tick
                .unwrap_or(k.first_shot_tick)
                .min(k.first_shot_tick)
        })
        .min()
        .unwrap_or(first.tick);
    let peek_start = fight_start.saturating_sub(tl.ticks(cfg.peek_window_s));
    let round = tl.round_at(first.tick);
    let mut start_tick = peek_start.saturating_sub(tl.ticks(cfg.pre_roll_s));
    if let Some(r) = round {
        start_tick = start_tick.max(r.live_tick);
    }
    let end_tick = last.tick + tl.ticks(cfg.post_roll_s);

    let best = kills.iter().map(|k| k.score).fold(0.0f32, f32::max);
    let score = best + cfg.multikill_bonus * (kills.len() as f32 - 1.0);

    let pov = |slot: Slot, role: PovRole| {
        let p = tl.player(slot);
        Pov {
            slot,
            steamid: p.map(|p| p.steamid).unwrap_or(0),
            name: p
                .map(|p| p.name.clone())
                .unwrap_or_else(|| format!("slot {slot}")),
            role,
        }
    };
    let mut povs = vec![pov(first.attacker, PovRole::Killer)];
    for k in &kills {
        if !povs.iter().any(|p| p.slot == k.victim) {
            povs.push(pov(k.victim, PovRole::Victim));
        }
    }

    Moment {
        rank: 0,
        round: round.map(|r| r.number),
        attacker: first.attacker,
        attacker_name: povs[0].name.clone(),
        score: (score * 10.0).round() / 10.0,
        start_tick,
        end_tick,
        kills,
        povs,
    }
}

/// Measure one kill. Returns None for kills that can never be a peek clip
/// (knife, grenades, world, team kills, suicides).
pub fn analyze_kill(tl: &Timeline, cfg: &Config, kill: &Kill) -> Option<KillAnalysis> {
    if kill.attacker == kill.victim || !weapons::is_gun(&kill.weapon) {
        return None;
    }
    if tl.round_at(kill.tick).is_none() && !tl.rounds.is_empty() {
        return None;
    }
    let k = kill.tick;
    let lookback = tl.ticks(cfg.lookback_s);
    // A fight starts after the attacker's previous kill: a spray that killed
    // someone else first must not count as this kill's reaction or peek.
    let prev_kill = tl
        .kills
        .iter()
        .filter(|o| o.attacker == kill.attacker && o.tick < k && o.victim != kill.attacker)
        .map(|o| o.tick)
        .max();
    let window_start = k
        .saturating_sub(lookback)
        .max(prev_kill.map_or(0, |t| t + 1));

    // 1. Burst of shots that ends in this kill.
    let chain_gap = tl.ticks(cfg.shot_chain_gap_s);
    let mut burst: Vec<u32> = tl
        .shots
        .iter()
        .filter(|s| s.shooter == kill.attacker && s.tick >= window_start && s.tick <= k)
        .map(|s| s.tick)
        .collect();
    burst.sort_unstable();
    let mut first_shot = k;
    let mut shots = 0u32;
    let mut prev = k;
    for &t in burst.iter().rev() {
        if prev - t > chain_gap {
            break;
        }
        first_shot = t;
        shots += 1;
        prev = t;
    }
    let shots = shots.max(1);

    // 2. When did the two players first see each other? Line of sight works
    // both ways, but the game sets each direction's spotted flag on its own
    // schedule, so the earlier of the two is closer to the real moment.
    let exposure = [
        exposure_tick(tl, kill.victim, kill.attacker, window_start, k),
        exposure_tick(tl, kill.attacker, kill.victim, window_start, k),
    ]
    .into_iter()
    .flatten()
    .min();
    // Spotting is re-checked every few ticks, so allow a little lag. Shooting
    // clearly before the victim was visible is a pre-fire: no reaction time.
    let spot_lag = tl.ticks(0.06).max(2);
    let prefire = exposure.is_some_and(|e| first_shot + spot_lag < e);
    let reaction_shot = match exposure {
        Some(e) if !prefire => burst
            .iter()
            .copied()
            .find(|&t| t >= first_shot && t + spot_lag >= e)
            .unwrap_or(first_shot),
        _ => first_shot,
    };
    let reaction_ms = match exposure {
        Some(e) if !prefire => Some(tl.seconds(reaction_shot.saturating_sub(e) as f32) * 1000.0),
        _ => None,
    };
    // Nobody reacts in under ~120 ms. A shorter time means the spotted flag
    // came late (or the enemy walked into a held crosshair), so the number
    // says nothing about reaction speed.
    let reaction_trusted = reaction_ms.is_some_and(|ms| ms >= cfg.reaction_floor_ms);

    // 3. Movement before the first shot.
    let max_speed = weapons::max_speed(&kill.weapon);
    let accurate = max_speed * cfg.accurate_speed_ratio;
    let peek_from = first_shot.saturating_sub(tl.ticks(cfg.peek_window_s));
    let track = tl.samples_between(kill.attacker, peek_from.saturating_sub(2), first_shot);
    let speeds = speed_series(track, tl.tick_rate);
    let peak = speeds.iter().map(|s| s.1).fold(0.0f32, f32::max);
    let shot_speed = speeds.last().map(|s| s.1).unwrap_or(0.0);
    let stop_ms = stop_time(&speeds, peak, accurate).map(|t| tl.seconds(t as f32) * 1000.0);
    let travel = match (track.first(), track.last()) {
        (Some(a), Some(b)) => len_xy(sub(b.pos, a.pos)),
        _ => 0.0,
    };
    let is_peek =
        peak >= cfg.min_peek_speed && travel >= cfg.min_peek_travel && shot_speed <= accurate * 1.5;

    // 4. Aim.
    let aim_tick = exposure.unwrap_or(first_shot.saturating_sub(tl.ticks(0.25)));
    let a_at_exp = tl.sample_at(kill.attacker, aim_tick, MAX_SAMPLE_GAP);
    let v_at_exp = tl.sample_at(kill.victim, aim_tick, MAX_SAMPLE_GAP);
    let a_at_shot = tl.sample_at(kill.attacker, reaction_shot, MAX_SAMPLE_GAP);
    let aim_error_deg = match (a_at_exp, v_at_exp) {
        (Some(a), Some(v)) => Some(aim_error(a, v)),
        _ => None,
    };
    let flick_deg = match (a_at_exp, a_at_shot) {
        (Some(a), Some(b)) => Some(view_delta(a.pitch, a.yaw, b.pitch, b.yaw)),
        _ => None,
    };

    // Components.
    let movement = if is_peek {
        let speed_part = unlerp(peak, cfg.min_peek_speed, max_speed);
        let stop_part = stop_ms
            .map(|ms| unlerp(ms, cfg.stop_worst_ms, cfg.stop_best_ms))
            .unwrap_or(0.0);
        let accuracy_part = 1.0 - (shot_speed / accurate).clamp(0.0, 1.0);
        0.4 * speed_part + 0.3 * stop_part + 0.3 * accuracy_part
    } else {
        0.0
    };
    let reaction = match reaction_ms {
        Some(ms) if reaction_trusted => unlerp(ms, cfg.reaction_worst_ms, cfg.reaction_best_ms),
        Some(_) => cfg.reaction_untrusted_score,
        None if prefire => 0.6,
        None => 0.3,
    };
    let crosshair = aim_error_deg
        .map(|d| unlerp(d, cfg.aim_worst_deg, cfg.aim_best_deg))
        .unwrap_or(0.3);
    let flick = match (flick_deg, reaction_ms) {
        (Some(f), Some(r)) if reaction_trusted && f >= 25.0 && r <= 300.0 => {
            0.9 * (f / 60.0).min(1.0)
        }
        _ => 0.0,
    };
    let aim = crosshair.max(flick);
    let finish = match (kill.headshot, shots) {
        (true, 1) => 1.0,
        (true, _) => 0.75,
        (false, 1) if weapons::is_sniper(&kill.weapon) => 0.6,
        (false, _) => 0.35,
    };
    let w = &cfg.weights;
    let wsum = (w.movement + w.reaction + w.aim + w.finish).max(f32::EPSILON);
    let score = 100.0
        * (w.movement * movement + w.reaction * reaction + w.aim * aim + w.finish * finish)
        / wsum;

    let mut tags = Vec::new();
    if is_peek {
        tags.push(if travel >= 80.0 { "wide swing" } else { "peek" });
        if stop_ms.is_some_and(|ms| ms <= 150.0) {
            tags.push("counter-strafe");
        }
    }
    if kill.headshot && shots == 1 {
        tags.push("one-tap");
    } else if kill.headshot {
        tags.push("headshot");
    }
    if crosshair >= 0.8 {
        tags.push("pre-aim");
    } else if flick > crosshair {
        tags.push("flick");
    }
    if reaction_trusted && reaction_ms.is_some_and(|ms| ms <= 200.0) {
        tags.push("fast reaction");
    }
    if prefire {
        tags.push("pre-fire");
    }
    if kill.penetrated {
        tags.push("wallbang");
    }
    if kill.through_smoke {
        tags.push("through smoke");
    }
    if kill.noscope {
        tags.push("noscope");
    }
    if kill.attacker_blind {
        tags.push("blind");
    }

    let r1 = |x: f32| (x * 100.0).round() / 100.0;
    Some(KillAnalysis {
        tick: k,
        attacker: kill.attacker,
        victim: kill.victim,
        weapon: kill.weapon.clone(),
        headshot: kill.headshot,
        shots,
        first_shot_tick: first_shot,
        exposure_tick: exposure,
        reaction_ms: reaction_ms.map(|x| x.round()),
        reaction_trusted,
        prefire,
        peak_speed: peak.round(),
        shot_speed: shot_speed.round(),
        stop_ms: stop_ms.map(|x| x.round()),
        travel: travel.round(),
        aim_error_deg: aim_error_deg.map(|x| (x * 10.0).round() / 10.0),
        flick_deg: flick_deg.map(|x| (x * 10.0).round() / 10.0),
        is_peek,
        breakdown: Breakdown {
            movement: r1(movement),
            reaction: r1(reaction),
            aim: r1(aim),
            finish: r1(finish),
        },
        score: (score * 10.0).round() / 10.0,
        tags: tags.into_iter().map(String::from).collect(),
    })
}

/// Start of the last continuous stretch (before `kill_tick`) in which
/// `viewer` spotted `target`. Small gaps are tolerated because spotting is
/// only re-checked every few ticks.
fn exposure_tick(
    tl: &Timeline,
    target: Slot,
    viewer: Slot,
    from: u32,
    kill_tick: u32,
) -> Option<u32> {
    let bit = 1u64 << (viewer as u64 % 64);
    let samples = tl.samples_between(target, from, kill_tick);
    let recent = tl.ticks(0.5);
    let last_seen = samples.iter().rev().find(|s| s.spotted_by & bit != 0)?;
    if kill_tick - last_seen.tick > recent {
        return None;
    }
    let tolerance = tl.ticks(0.15).max(4);
    let mut start = last_seen.tick;
    for s in samples.iter().rev().filter(|s| s.tick <= last_seen.tick) {
        if s.spotted_by & bit != 0 {
            if start - s.tick > tolerance {
                break;
            }
            start = s.tick;
        }
    }
    Some(start)
}

/// (tick, horizontal speed in units/s) for each sample after the first.
pub fn speed_series(track: &[Sample], tick_rate: f32) -> Vec<(u32, f32)> {
    let mut out = Vec::with_capacity(track.len());
    for w in track.windows(2) {
        let dt = w[1].tick.saturating_sub(w[0].tick);
        if dt == 0 || dt > MAX_SAMPLE_GAP {
            continue;
        }
        let d = len_xy(sub(w[1].pos, w[0].pos));
        if d / dt as f32 > MAX_UNITS_PER_TICK {
            continue;
        }
        out.push((w[1].tick, d / dt as f32 * tick_rate));
    }
    // Light smoothing: quantised positions make single-tick speeds jumpy.
    let raw = out.clone();
    for i in 1..out.len() {
        out[i].1 = (raw[i - 1].1 + raw[i].1) / 2.0;
    }
    out
}

/// Ticks between the attacker last being near top speed and first being
/// accurate again, if that happened inside the series.
fn stop_time(speeds: &[(u32, f32)], peak: f32, accurate: f32) -> Option<u32> {
    if peak <= accurate {
        return None;
    }
    let fast_idx = speeds.iter().rposition(|s| s.1 >= 0.75 * peak)?;
    let slow = speeds[fast_idx..].iter().find(|s| s.1 <= accurate)?;
    Some(slow.0 - speeds[fast_idx].0)
}

fn aim_error(attacker: &Sample, victim: &Sample) -> f32 {
    let eye = [
        attacker.pos[0],
        attacker.pos[1],
        attacker.pos[2] + eye_height(attacker.duck),
    ];
    let head = [
        victim.pos[0],
        victim.pos[1],
        victim.pos[2] + eye_height(victim.duck),
    ];
    angle_between(view_dir(attacker.pitch, attacker.yaw), sub(head, eye))
}

/// Map `x` linearly so that `zero` -> 0.0 and `one` -> 1.0, clamped.
fn unlerp(x: f32, zero: f32, one: f32) -> f32 {
    if (one - zero).abs() < f32::EPSILON {
        return 0.0;
    }
    ((x - zero) / (one - zero)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests;
