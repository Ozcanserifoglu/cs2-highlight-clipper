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
//!
//! Kills by the same player close together are merged into one moment, which
//! becomes a multi-kill when it holds enough kills. Clutches (see [`clutch`])
//! take in the kills the player made while alone. Every moment ends up with
//! one 0..100 score so peeks, multi-kills and clutches rank in one list.

pub mod clutch;
pub mod weapons;

pub use clutch::Clutch;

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
    /// Worth showing from the victim's eyes too (see `Config::victim_pov_min_score`).
    pub good_shot: bool,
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
    /// Part of the moment worth recording from these eyes. A victim's POV
    /// covers only their own fight.
    pub start_tick: u32,
    pub end_tick: u32,
}

#[derive(Debug, Clone, Copy, Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PovRole {
    Killer,
    Victim,
}

/// Why a moment is worth a clip. One moment can be several at once, e.g. a
/// clutch that contains a 3K and a peek.
#[derive(Debug, Clone, Copy, Serialize, serde::Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum HighlightKind {
    Clutch,
    MultiKill,
    Peek,
    /// A single kill that is none of the above (listed with `include_non_peeks`).
    Kill,
}

impl HighlightKind {
    pub const ALL: [HighlightKind; 4] = [
        HighlightKind::Clutch,
        HighlightKind::MultiKill,
        HighlightKind::Peek,
        HighlightKind::Kill,
    ];

    pub fn label(self) -> &'static str {
        match self {
            HighlightKind::Clutch => "clutch",
            HighlightKind::MultiKill => "multikill",
            HighlightKind::Peek => "peek",
            HighlightKind::Kill => "kill",
        }
    }

    /// Accepts the label, the snake_case name and a few short forms.
    pub fn parse(s: &str) -> Option<HighlightKind> {
        match s
            .trim()
            .to_lowercase()
            .replace(['-', '_', ' '], "")
            .as_str()
        {
            "clutch" | "clutches" => Some(HighlightKind::Clutch),
            "multikill" | "multikills" | "multi" => Some(HighlightKind::MultiKill),
            "peek" | "peeks" => Some(HighlightKind::Peek),
            "kill" | "kills" | "other" => Some(HighlightKind::Kill),
            _ => None,
        }
    }
}

/// A clip-worthy moment: one or more kills by the same player, a clutch, or both.
#[derive(Debug, Clone, Serialize)]
pub struct Moment {
    pub rank: usize,
    pub round: Option<u32>,
    pub attacker: Slot,
    pub attacker_name: String,
    /// Strongest kind first.
    pub kinds: Vec<HighlightKind>,
    /// Short description, e.g. "1v3 clutch · 3K · peek".
    pub title: String,
    pub score: f32,
    pub start_tick: u32,
    pub end_tick: u32,
    pub clutch: Option<Clutch>,
    pub kills: Vec<KillAnalysis>,
    pub povs: Vec<Pov>,
}

impl Moment {
    pub fn has_kind(&self, kind: HighlightKind) -> bool {
        self.kinds.contains(&kind)
    }
}

/// Analyse every kill in the timeline and return ranked moments, best first.
/// `only_attacker` keeps moments where that slot got the kills (or clutched).
pub fn find_moments(tl: &Timeline, cfg: &Config, only_attacker: Option<Slot>) -> Vec<Moment> {
    let mut analyses: Vec<KillAnalysis> = tl
        .kills
        .iter()
        .filter(|k| only_attacker.is_none_or(|a| k.attacker == a))
        .filter(|k| !is_team_kill(tl, k))
        .filter_map(|k| {
            if weapons::is_gun(&k.weapon) {
                analyze_kill(tl, cfg, k)
            } else {
                other_kill(tl, k)
            }
        })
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

    let mut moments = Vec::new();
    // A clutch takes in every kill group of the clutching player that
    // overlaps it, so the same kills never show up twice.
    for c in clutch::find_clutches(tl, cfg) {
        if only_attacker.is_some_and(|a| a != c.player) {
            continue;
        }
        let round_end = tl
            .round_at(c.start_tick)
            .and_then(|r| r.end_tick)
            .unwrap_or(c.end_tick);
        let (inside, rest): (Vec<_>, Vec<_>) = groups.into_iter().partition(|g| {
            g[0].attacker == c.player
                && g.iter()
                    .any(|k| k.tick >= c.start_tick && k.tick <= round_end)
        });
        groups = rest;
        moments.push(build_moment(tl, cfg, inside, Some(c)));
    }
    for g in groups {
        let m = build_moment(tl, cfg, vec![g], None);
        let keep = m.kinds.iter().any(|&k| k != HighlightKind::Kill)
            || (cfg.include_non_peeks && m.kills.iter().any(|k| weapons::is_gun(&k.weapon)));
        if keep {
            moments.push(m);
        }
    }
    moments.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then(b.kills.len().cmp(&a.kills.len()))
            .then(a.start_tick.cmp(&b.start_tick))
    });
    for (i, m) in moments.iter_mut().enumerate() {
        m.rank = i + 1;
    }
    moments
}

fn is_team_kill(tl: &Timeline, k: &Kill) -> bool {
    match (tl.team_at(k.attacker, k.tick), tl.team_at(k.victim, k.tick)) {
        (Some(a), Some(v)) => a == v && k.attacker != k.victim,
        _ => false,
    }
}

/// Tick where the fight for this kill started (first sight or first shot).
fn fight_start(k: &KillAnalysis) -> u32 {
    k.exposure_tick
        .unwrap_or(k.first_shot_tick)
        .min(k.first_shot_tick)
}

/// Score of kills by one player close together: the best kill plus a bonus
/// for each extra kill, scaled by how quickly they came.
fn group_score(cfg: &Config, tl: &Timeline, kills: &[KillAnalysis]) -> f32 {
    let best = kills.iter().map(|k| k.score).fold(0.0f32, f32::max);
    let n = kills.len() as u32;
    if n < 2 || n < cfg.multikill_min_kills {
        return best;
    }
    let span = tl.seconds((kills[kills.len() - 1].tick - kills[0].tick) as f32);
    let avg_gap = span / (n - 1) as f32;
    let pace = 0.6 + 0.4 * unlerp(avg_gap, cfg.multikill_gap_s, cfg.multikill_fast_s);
    best + cfg.multikill_bonus * (n - 1) as f32 * pace
}

/// Seconds between two kills from which one victim can't stand beside the
/// killer for both.
const ALONE_S: f32 = 6.0;

fn build_moment(
    tl: &Timeline,
    cfg: &Config,
    groups: Vec<Vec<KillAnalysis>>,
    clutch: Option<Clutch>,
) -> Moment {
    let mut kinds = Vec::new();
    let group_best = groups
        .iter()
        .map(|g| group_score(cfg, tl, g))
        .fold(0.0f32, f32::max);
    let multi = groups
        .iter()
        .map(|g| g.len() as u32)
        .max()
        .filter(|&n| n >= cfg.multikill_min_kills.max(2));
    let kills: Vec<KillAnalysis> = groups.into_iter().flatten().collect();
    let attacker = clutch
        .as_ref()
        .map(|c| c.player)
        .unwrap_or_else(|| kills[0].attacker);
    let best_kill = kills.iter().map(|k| k.score).fold(0.0f32, f32::max);

    let mut score = group_best;
    if let Some(c) = &clutch {
        kinds.push(HighlightKind::Clutch);
        let mut base = cfg.clutch_base(c.opponents);
        if !c.won {
            base *= cfg.clutch_lost_factor;
        }
        let w = cfg.clutch_kill_weight.clamp(0.0, 1.0);
        score = score.max(base * (1.0 - w) + best_kill * w);
    }
    if multi.is_some() {
        kinds.push(HighlightKind::MultiKill);
    }
    if kills.iter().any(|k| k.is_peek) {
        kinds.push(HighlightKind::Peek);
    }
    if kinds.is_empty() {
        kinds.push(HighlightKind::Kill);
    }
    let score = score.clamp(0.0, 100.0);

    // Clip range.
    let first_fight = kills.iter().map(fight_start).min();
    let lead = tl.ticks(cfg.peek_window_s + cfg.pre_roll_s);
    let round = match (&clutch, kills.first()) {
        (Some(c), _) => tl.round_at(c.start_tick),
        (None, Some(k)) => tl.round_at(k.tick),
        _ => None,
    };
    let (mut start_tick, end_tick) = match &clutch {
        Some(c) => {
            let last_kill = kills.iter().map(|k| k.tick).max().unwrap_or(c.end_tick);
            // Nothing worth a clip happens this long after the last kill. It
            // also stops a clip whose end was read wrong from the demo.
            let quiet = kills.iter().map(|k| k.tick).max().unwrap_or(c.start_tick)
                + tl.ticks(cfg.clutch_max_s);
            let end = c.end_tick.min(quiet).max(last_kill) + tl.ticks(cfg.post_roll_s);
            let mut start = c.start_tick.saturating_sub(tl.ticks(cfg.pre_roll_s));
            let max_len = tl.ticks(cfg.clutch_max_s);
            if end - start > max_len {
                start = end.saturating_sub(max_len);
                if let Some(f) = first_fight {
                    start = start.min(f.saturating_sub(lead));
                }
            }
            (start, end)
        }
        None => {
            let start = first_fight.unwrap_or(0).saturating_sub(lead);
            let end = kills.iter().map(|k| k.tick).max().unwrap_or(0) + tl.ticks(cfg.post_roll_s);
            (start, end)
        }
    };
    if let Some(r) = round {
        start_tick = start_tick.max(r.live_tick);
    }
    // Whatever the demo says, no clip is longer than this. Its end matters
    // more than its start.
    start_tick = start_tick.max(end_tick.saturating_sub(tl.ticks(cfg.clip_max_s)));

    let pov = |slot: Slot, role: PovRole, start: u32, end: u32| {
        let p = tl.player(slot);
        Pov {
            slot,
            steamid: p.map(|p| p.steamid).unwrap_or(0),
            name: p
                .map(|p| p.name.clone())
                .unwrap_or_else(|| format!("slot {slot}")),
            role,
            start_tick: start,
            end_tick: end,
        }
    };
    let mut povs = vec![pov(attacker, PovRole::Killer, start_tick, end_tick)];
    // Victim POVs for good shots, best first, then in kill order. In a moment
    // that has them, a kill far from all of those gets one as well: its part
    // of the clip would have nobody to show beside the killer.
    let mut ranked: Vec<&KillAnalysis> = kills.iter().filter(|k| k.shots > 0).collect();
    ranked.sort_by(|a, b| {
        let good = b.good_shot.cmp(&a.good_shot);
        good.then(b.score.total_cmp(&a.score))
    });
    let far = tl.ticks(ALONE_S);
    let mut shots: Vec<&KillAnalysis> = Vec::new();
    for k in ranked {
        let alone = !shots.is_empty() && shots.iter().all(|s| s.tick.abs_diff(k.tick) > far);
        if shots.len() < cfg.max_victim_povs as usize && (k.good_shot || alone) {
            shots.push(k);
        }
    }
    shots.sort_by_key(|k| k.tick);
    for k in shots {
        if povs.iter().any(|p| p.slot == k.victim) || k.tick < start_tick {
            continue;
        }
        let start = fight_start(k).saturating_sub(lead).max(start_tick);
        let end = (k.tick + tl.ticks(1.0)).min(end_tick);
        povs.push(pov(k.victim, PovRole::Victim, start, end));
    }

    let mut parts: Vec<String> = Vec::new();
    if let Some(c) = &clutch {
        parts.push(c.label());
    }
    if let Some(n) = multi {
        parts.push(if n >= 5 {
            "ace".into()
        } else {
            format!("{n}K")
        });
    }
    if kinds.contains(&HighlightKind::Peek) {
        parts.push("peek".into());
    }
    if parts.is_empty() {
        parts.push(kills.first().map(|k| k.weapon.clone()).unwrap_or_default());
    }

    Moment {
        rank: 0,
        round: round.map(|r| r.number),
        attacker,
        attacker_name: povs[0].name.clone(),
        kinds,
        title: parts.join(" · "),
        score: (score * 10.0).round() / 10.0,
        start_tick,
        end_tick,
        clutch,
        kills,
        povs,
    }
}

/// A kill with a knife, grenade, fire or zeus. It is never a peek, but it
/// still counts towards a multi-kill or a clutch.
fn other_kill(tl: &Timeline, kill: &Kill) -> Option<KillAnalysis> {
    let w = kill.weapon.strip_prefix("weapon_").unwrap_or(&kill.weapon);
    if kill.attacker == kill.victim || w.is_empty() || w == "world" {
        return None;
    }
    if tl.round_at(kill.tick).is_none() && !tl.rounds.is_empty() {
        return None;
    }
    let (tag, score) = if w.starts_with("knife") || w == "bayonet" {
        ("knife", 45.0)
    } else if w == "taser" {
        ("zeus", 40.0)
    } else if matches!(w, "inferno" | "molotov" | "incgrenade") {
        ("fire", 25.0)
    } else if w.contains("grenade") {
        ("grenade", 30.0)
    } else {
        ("other", 20.0)
    };
    Some(KillAnalysis {
        tick: kill.tick,
        attacker: kill.attacker,
        victim: kill.victim,
        weapon: w.to_string(),
        headshot: kill.headshot,
        shots: 0,
        first_shot_tick: kill.tick,
        exposure_tick: None,
        reaction_ms: None,
        reaction_trusted: false,
        prefire: false,
        peak_speed: 0.0,
        shot_speed: 0.0,
        stop_ms: None,
        travel: 0.0,
        aim_error_deg: None,
        flick_deg: None,
        is_peek: false,
        good_shot: false,
        breakdown: Breakdown {
            movement: 0.0,
            reaction: 0.0,
            aim: 0.0,
            finish: 0.0,
        },
        score,
        tags: vec![tag.to_string()],
    })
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

    let score = (score * 10.0).round() / 10.0;
    let good_shot = score >= cfg.victim_pov_min_score
        || tags
            .iter()
            .any(|t| cfg.victim_pov_tags.iter().any(|g| g == t));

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
        good_shot,
        breakdown: Breakdown {
            movement: r1(movement),
            reaction: r1(reaction),
            aim: r1(aim),
            finish: r1(finish),
        },
        score,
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
