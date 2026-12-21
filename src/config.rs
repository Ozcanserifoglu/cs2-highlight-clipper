//! Tunable thresholds. Defaults are starting points, not truths: tweak them
//! in a `clipper.toml` (see `cs2clip config`) after watching real clips.

use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::finish::FinishSettings;
use crate::plan::RecordTemplates;

/// Everything a `clipper.toml` can hold: detection thresholds at the top
/// level and console command templates under `[record]`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(flatten)]
    pub detect: Config,
    pub record: RecordTemplates,
    pub finish: FinishSettings,
    pub obs: ObsSettings,
}

/// Where OBS listens. Turn the server on in OBS under Tools > WebSocket
/// Server Settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ObsSettings {
    pub address: String,
    /// Leave empty and pass `--obs-password`, or set `CS2CLIP_OBS_PASSWORD`,
    /// to keep it out of this file.
    pub password: String,
}

impl Default for ObsSettings {
    fn default() -> Self {
        ObsSettings {
            address: "127.0.0.1:4455".into(),
            password: String::new(),
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Result<Settings> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    pub fn to_toml(&self) -> String {
        let mut out = self.detect.to_toml();
        out.push_str("\n[record]\n");
        out.push_str(&toml::to_string_pretty(&self.record).expect("templates serialize"));
        out.push_str("\n[finish]\n");
        out.push_str(&toml::to_string_pretty(&self.finish).expect("finish settings serialize"));
        out.push_str("\n[obs]\n");
        out.push_str(&toml::to_string_pretty(&self.obs).expect("obs settings serialize"));
        out
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// How far back before a kill we look for the fight (seconds).
    pub lookback_s: f32,
    /// Shots closer than this belong to the same burst (seconds).
    pub shot_chain_gap_s: f32,
    /// Window before the first shot in which the peek movement must happen (seconds).
    pub peek_window_s: f32,
    /// Minimum top horizontal speed in that window to call it a peek (units/s).
    pub min_peek_speed: f32,
    /// Minimum distance moved in that window (units).
    pub min_peek_travel: f32,
    /// Fraction of the weapon's max speed below which shots are accurate.
    pub accurate_speed_ratio: f32,
    /// Kills by the same player closer than this form one moment (seconds).
    pub multikill_gap_s: f32,
    /// Kills in one moment needed to call it a multi-kill.
    pub multikill_min_kills: u32,
    /// Average gap between kills at or under which a multi-kill gets its
    /// full bonus (seconds). Slower ones get down to 60% of it.
    pub multikill_fast_s: f32,
    /// Clip padding before the fight starts / after the last kill (seconds).
    pub pre_roll_s: f32,
    pub post_roll_s: f32,
    /// Also list single kills that are not a peek, a multi-kill or a clutch
    /// (e.g. holding an angle).
    pub include_non_peeks: bool,
    /// Clutch needs at least this many enemies alive at its start (1 = 1v1).
    pub clutch_min_opponents: u32,
    /// Kills the player needs in a won clutch for it to be listed.
    pub clutch_min_kills: u32,
    /// Kills needed to list a lost clutch. 0 never lists lost clutches.
    pub clutch_lost_min_kills: u32,
    /// Base score of a won 1v1, 1v2, 1v3, 1v4 and 1v5.
    pub clutch_scores: Vec<f32>,
    /// A lost clutch gets this share of the base score.
    pub clutch_lost_factor: f32,
    /// Share of a clutch's score that comes from its best kill (0..1).
    pub clutch_kill_weight: f32,
    /// Longest clutch clip; longer ones start closer to the first fight (seconds).
    pub clutch_max_s: f32,
    /// A kill with at least this score counts as a good shot and also gets
    /// the victim's POV recorded.
    pub victim_pov_min_score: f32,
    /// Kill tags that make a kill a good shot regardless of its score.
    pub victim_pov_tags: Vec<String>,
    /// Most victim POVs per moment (best shots first).
    pub max_victim_povs: u32,
    pub weights: Weights,
    /// Points added per extra kill in a multi-kill (before the pace factor).
    pub multikill_bonus: f32,
    /// Reaction time (enemy visible -> first shot) mapped to 1.0 .. 0.0.
    pub reaction_best_ms: f32,
    pub reaction_worst_ms: f32,
    /// Measured reactions shorter than this are not believed: the spotted
    /// flag lags behind real line of sight, so they get `reaction_untrusted_score`.
    pub reaction_floor_ms: f32,
    pub reaction_untrusted_score: f32,
    /// Crosshair error when the enemy appears, mapped to 1.0 .. 0.0.
    pub aim_best_deg: f32,
    pub aim_worst_deg: f32,
    /// Time from full speed to accurate speed (counter-strafe), mapped to 1.0 .. 0.0.
    pub stop_best_ms: f32,
    pub stop_worst_ms: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Weights {
    pub movement: f32,
    pub reaction: f32,
    pub aim: f32,
    pub finish: f32,
}

impl Default for Weights {
    fn default() -> Self {
        Weights {
            movement: 0.35,
            reaction: 0.25,
            aim: 0.20,
            finish: 0.20,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            lookback_s: 3.0,
            shot_chain_gap_s: 0.6,
            peek_window_s: 0.75,
            min_peek_speed: 140.0,
            min_peek_travel: 24.0,
            accurate_speed_ratio: 0.34,
            multikill_gap_s: 4.0,
            multikill_min_kills: 2,
            multikill_fast_s: 1.5,
            pre_roll_s: 3.0,
            post_roll_s: 2.0,
            include_non_peeks: false,
            clutch_min_opponents: 1,
            clutch_min_kills: 1,
            clutch_lost_min_kills: 2,
            clutch_scores: vec![60.0, 75.0, 88.0, 96.0, 100.0],
            clutch_lost_factor: 0.6,
            clutch_kill_weight: 0.25,
            clutch_max_s: 45.0,
            victim_pov_min_score: 70.0,
            victim_pov_tags: ["one-tap", "flick", "noscope"].map(String::from).to_vec(),
            max_victim_povs: 3,
            weights: Weights::default(),
            multikill_bonus: 10.0,
            reaction_best_ms: 150.0,
            reaction_worst_ms: 700.0,
            reaction_floor_ms: 120.0,
            reaction_untrusted_score: 0.5,
            aim_best_deg: 2.0,
            aim_worst_deg: 20.0,
            stop_best_ms: 80.0,
            stop_worst_ms: 350.0,
        }
    }
}

impl Config {
    /// Base score of a won 1vN clutch.
    pub fn clutch_base(&self, opponents: u8) -> f32 {
        let i = (opponents.max(1) as usize - 1).min(self.clutch_scores.len().saturating_sub(1));
        self.clutch_scores.get(i).copied().unwrap_or(60.0)
    }

    pub fn load(path: &Path) -> Result<Config> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).expect("config serializes")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_toml_keeps_defaults() {
        let c: Config = toml::from_str("min_peek_speed = 180.0\n[weights]\naim = 0.5\n").unwrap();
        assert_eq!(c.min_peek_speed, 180.0);
        assert_eq!(c.weights.aim, 0.5);
        assert_eq!(c.weights.movement, Weights::default().movement);
        assert_eq!(c.lookback_s, Config::default().lookback_s);
    }

    #[test]
    fn settings_roundtrip() {
        let s = Settings::default();
        let back: Settings = toml::from_str(&s.to_toml()).unwrap();
        assert_eq!(back.record.load, s.record.load);
        assert_eq!(back.detect.reaction_floor_ms, s.detect.reaction_floor_ms);
    }

    #[test]
    fn roundtrip() {
        let c = Config::default();
        let back: Config = toml::from_str(&c.to_toml()).unwrap();
        assert_eq!(back.pre_roll_s, c.pre_roll_s);
    }
}
