//! Turns ranked moments into a recording plan: which tick range to record
//! from whose eyes, the CS2 console commands to get there, and the ffmpeg
//! commands to put the POVs together.
//!
//! The console commands are templates (see [`RecordTemplates`]) because they
//! still need to be checked in the real game; they can be changed in
//! `clipper.toml` without touching code.

use serde::{Deserialize, Serialize};

use crate::detect::{HighlightKind, Moment, PovRole, clutch::Clutch};
use crate::model::Timeline;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordTemplates {
    /// Sent once to load the demo. `{demo}` is the demo path on the PC.
    pub load: Vec<String>,
    /// Sent before each POV. Placeholders: `{tick}`, `{name}`, `{steamid}`,
    /// `{accountid}`, `{slot}`, `{userid}`.
    pub before_pov: Vec<String>,
    /// Sent to start playback once the POV is set.
    pub play: Vec<String>,
    /// Sent after the POV is recorded.
    pub after_pov: Vec<String>,
    /// Seconds to rewind before the clip start so the game has time to settle.
    pub settle_s: f32,
}

impl Default for RecordTemplates {
    fn default() -> Self {
        RecordTemplates {
            load: vec!["playdemo \"{demo}\"".into()],
            before_pov: vec![
                "demo_pause".into(),
                "demo_gototick {tick}".into(),
                "spec_mode 2".into(),
                "spec_player \"{name}\"".into(),
            ],
            play: vec!["demo_resume".into()],
            after_pov: vec!["demo_pause".into()],
            settle_s: 1.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PovRecording {
    pub file: String,
    pub role: PovRole,
    pub name: String,
    pub steamid: u64,
    /// Tick to jump to (clip start minus settle time).
    pub goto_tick: u32,
    pub start_tick: u32,
    pub end_tick: u32,
    pub seconds: f32,
    pub console: Vec<String>,
}

/// Something worth seeing in a clip. The time between two of these can go.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Beat {
    pub tick: u32,
    /// Who dies here. None: the clutch is decided another way.
    pub victim: Option<String>,
}

/// The beats of a moment from its kills, in order, and its clutch. The end of
/// a clutch counts when the player did not simply kill everyone: a defuse,
/// the time running out, or their own death.
pub(crate) fn beats(kills: Vec<Beat>, clutch: Option<&Clutch>, end_tick: u32) -> Vec<Beat> {
    let mut beats = kills;
    if let Some(c) = clutch
        && !(c.won && c.kills >= c.opponents)
    {
        beats.push(Beat {
            tick: c.end_tick.min(end_tick),
            victim: None,
        });
    }
    beats.sort_by_key(|b| b.tick);
    beats
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipPlan {
    pub id: String,
    pub rank: usize,
    pub score: f32,
    pub round: Option<u32>,
    pub attacker: String,
    /// What makes the moment a highlight, strongest first.
    #[serde(default)]
    pub kinds: Vec<HighlightKind>,
    /// The moment's title, e.g. "1v3 clutch · 3K".
    #[serde(default)]
    pub title: String,
    pub summary: String,
    pub povs: Vec<PovRecording>,
    #[serde(default)]
    pub beats: Vec<Beat>,
    /// Killer and first victim side by side (only when a victim POV is planned).
    pub ffmpeg_side_by_side: Option<String>,
    /// Killer POV, then each victim POV, one after another.
    pub ffmpeg_sequence: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordingPlan {
    pub demo: String,
    pub map: String,
    pub tick_rate: f32,
    pub load_console: Vec<String>,
    pub clips: Vec<ClipPlan>,
}

/// Same as [`RecordingPlan`]; the name used when reading a plan back from disk.
pub type RecordingPlanFile = RecordingPlan;

pub fn build_plan(
    tl: &Timeline,
    moments: &[Moment],
    demo_path_on_pc: &str,
    t: &RecordTemplates,
) -> RecordingPlan {
    let clips = moments.iter().map(|m| clip_plan(tl, m, t)).collect();
    RecordingPlan {
        demo: demo_path_on_pc.to_string(),
        map: tl.map.clone(),
        tick_rate: tl.tick_rate,
        load_console: t
            .load
            .iter()
            .map(|l| l.replace("{demo}", demo_path_on_pc))
            .collect(),
        clips,
    }
}

/// Seconds to stay away from the end of the demo. CS2 can stop a little before
/// the last tick, and a demo that has run out has to be opened again.
const END_MARGIN_S: f32 = 3.0;

/// Seconds a view shows after its last kill or the end of its clutch, however
/// near the end of the demo is.
const AFTER_SHOWN_S: f32 = 1.0;

/// The tick to stop a view at that would end at `end`: earlier when the demo
/// is over by then, but not before what it is about has been seen.
fn stop_before_the_end(tl: &Timeline, m: &Moment, end: u32) -> u32 {
    if tl.last_tick == 0 {
        return end;
    }
    let kills = m.kills.iter().map(|k| k.tick);
    let last = kills.chain(m.clutch.as_ref().map(|c| c.end_tick));
    let last = last.filter(|t| *t <= end).max();
    let needed = last.map_or(0, |t| (t + tl.ticks(AFTER_SHOWN_S)).min(end));
    let safe = tl.last_tick.saturating_sub(tl.ticks(END_MARGIN_S));
    end.min(safe.max(needed))
}

/// A clip's id without its rank, which says which moment of the demo it is.
pub(crate) fn moment_id(round: Option<u32>, attacker: &str, tick: u32) -> String {
    format!("_r{}_{}_{tick}", round.unwrap_or(0), safe_name(attacker))
}

fn clip_plan(tl: &Timeline, m: &Moment, t: &RecordTemplates) -> ClipPlan {
    let first = m.kills.first().map_or(m.start_tick, |k| k.tick);
    let id = format!(
        "{:02}{}",
        m.rank,
        moment_id(m.round, &m.attacker_name, first)
    );
    let settle = tl.ticks(t.settle_s);
    let povs: Vec<PovRecording> = m
        .povs
        .iter()
        .map(|p| {
            // The detector already cut each POV to its own part of the moment:
            // a victim's eyes only cover their fight.
            let start_tick = p.start_tick;
            let end_tick = stop_before_the_end(tl, m, p.end_tick).max(start_tick);
            let goto_tick = start_tick.saturating_sub(settle);
            let vars = |line: &String| {
                line.replace("{tick}", &goto_tick.to_string())
                    .replace("{name}", &p.name.replace('"', ""))
                    .replace("{steamid}", &p.steamid.to_string())
                    .replace("{accountid}", &(p.steamid & 0xffff_ffff).to_string())
                    .replace("{slot}", &p.slot.to_string())
                    .replace("{userid}", &p.slot.to_string())
            };
            let mut console: Vec<String> = t.before_pov.iter().map(vars).collect();
            console.extend(t.play.iter().map(vars));
            console.extend(t.after_pov.iter().map(vars));
            let role = match p.role {
                PovRole::Killer => "killer",
                PovRole::Victim => "victim",
            };
            PovRecording {
                file: format!("{id}_{role}_{}.mp4", safe_name(&p.name)),
                role: p.role,
                name: p.name.clone(),
                steamid: p.steamid,
                goto_tick,
                start_tick,
                end_tick,
                seconds: tl.seconds((end_tick - goto_tick) as f32),
                console,
            }
        })
        .collect();

    let ffmpeg_side_by_side = (povs.len() >= 2).then(|| {
        format!(
            "ffmpeg -i \"{}\" -i \"{}\" -filter_complex \"[0:v]scale=960:-2[a];[1:v]scale=960:-2,tpad=stop_mode=clone:stop_duration=30[b];[a][b]hstack=inputs=2:shortest=1[v]\" -map \"[v]\" -map 0:a? -c:v libx264 -crf 18 \"{id}_side_by_side.mp4\"",
            povs[0].file, povs[1].file
        )
    });
    let inputs: String = povs.iter().map(|p| format!("-i \"{}\" ", p.file)).collect();
    let streams: String = (0..povs.len()).map(|i| format!("[{i}:v]")).collect();
    let ffmpeg_sequence = format!(
        "ffmpeg {inputs}-filter_complex \"{streams}concat=n={}:v=1:a=0[v]\" -map \"[v]\" -c:v libx264 -crf 18 \"{id}_sequence.mp4\"",
        povs.len()
    );

    let mut weapons: Vec<&str> = Vec::new();
    for k in &m.kills {
        if !weapons.contains(&k.weapon.as_str()) {
            weapons.push(&k.weapon);
        }
    }
    let summary = format!(
        "{}: {}, {} kill{} with {}",
        m.attacker_name,
        m.title,
        m.kills.len(),
        if m.kills.len() == 1 { "" } else { "s" },
        weapons.join("/")
    );

    let kills = m.kills.iter().map(|k| Beat {
        tick: k.tick,
        victim: tl.player(k.victim).map(|p| p.name.clone()),
    });

    ClipPlan {
        beats: beats(kills.collect(), m.clutch.as_ref(), m.end_tick),
        id,
        rank: m.rank,
        score: m.score,
        round: m.round,
        attacker: m.attacker_name.clone(),
        kinds: m.kinds.clone(),
        title: m.title.clone(),
        summary,
        povs,
        ffmpeg_side_by_side,
        ffmpeg_sequence,
    }
}

fn safe_name(s: &str) -> String {
    let out: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "player".into()
    } else {
        trimmed.chars().take(24).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_names() {
        assert_eq!(safe_name("Подсосник blick'a"), "blick_a");
        assert_eq!(safe_name("<3"), "3");
        assert_eq!(safe_name("ΩΩ"), "player");
        assert_eq!(safe_name("s1mple"), "s1mple");
    }
}
