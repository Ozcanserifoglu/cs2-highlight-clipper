//! Tunable thresholds. Defaults are starting points, not truths: tweak them
//! in a `clipper.toml` (see `cs2clip config`) after watching real clips.

use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::plan::RecordTemplates;

/// Everything a `clipper.toml` can hold: detection thresholds at the top
/// level and console command templates under `[record]`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(flatten)]
    pub detect: Config,
    pub record: RecordTemplates,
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
    /// Clip padding before the fight starts / after the last kill (seconds).
    pub pre_roll_s: f32,
    pub post_roll_s: f32,
    /// List kills that were not peeks too (e.g. holding an angle).
    pub include_non_peeks: bool,
    pub weights: Weights,
    /// Points added per extra kill in the same moment.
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
            multikill_gap_s: 3.0,
            pre_roll_s: 3.0,
            post_roll_s: 2.0,
            include_non_peeks: false,
            weights: Weights::default(),
            multikill_bonus: 8.0,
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
