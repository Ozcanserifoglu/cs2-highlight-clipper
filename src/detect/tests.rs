//! Detector tests on hand-made timelines (no demo file needed).

use super::*;
use crate::model::{PlayerInfo, RosterEntry, Round, Shot, Team};

const RATE: f32 = 64.0;

/// Yaw/pitch that point from the standing eye above `from` (feet) at `to`.
fn look_at(from: [f32; 3], to: [f32; 3]) -> (f32, f32) {
    let d = [to[0] - from[0], to[1] - from[1], to[2] - (from[2] + 64.0)];
    let yaw = d[1].atan2(d[0]).to_degrees();
    let pitch = -(d[2].atan2((d[0] * d[0] + d[1] * d[1]).sqrt())).to_degrees();
    (pitch, yaw)
}

struct Fixture {
    tl: Timeline,
}

impl Fixture {
    fn new(players: usize) -> Self {
        let mut tl = Timeline {
            map: "de_test".into(),
            tick_rate: RATE,
            ..Default::default()
        };
        for i in 0..players {
            tl.players.push(PlayerInfo {
                slot: i as Slot,
                steamid: 7656119800000000 + i as u64,
                name: format!("p{i}"),
            });
            tl.tracks.push(Vec::new());
        }
        tl.rounds.push(Round {
            number: 1,
            live_tick: 0,
            ..Default::default()
        });
        Fixture { tl }
    }

    /// Player standing still at `pos` for ticks `from..=to`, looking at `look`.
    fn stand(&mut self, slot: Slot, from: u32, to: u32, pos: [f32; 3], look: [f32; 3]) {
        let (pitch, yaw) = look_at(pos, look);
        for t in from..=to {
            self.push(slot, t, pos, pitch, yaw);
        }
    }

    fn push(&mut self, slot: Slot, tick: u32, pos: [f32; 3], pitch: f32, yaw: f32) {
        self.tl.tracks[slot as usize].push(Sample {
            tick,
            pos,
            pitch,
            yaw,
            health: 100,
            duck: 0.0,
            scoped: false,
            spotted_by: 0,
        });
    }

    /// Peek along +y: wait at `start` until `go`, accelerate to `top` u/s over
    /// 0.15 s, hold it for `run_ticks`, then decelerate to 0 over `stop_ticks`.
    /// The crosshair keeps pointing at `aim_at` (+ `aim_offset_deg` of yaw).
    /// Returns the tick the player stands still again.
    #[allow(clippy::too_many_arguments)]
    fn peek(
        &mut self,
        slot: Slot,
        start: [f32; 3],
        go: u32,
        top: f32,
        run_ticks: u32,
        stop_ticks: u32,
        aim_at: [f32; 3],
        aim_offset_deg: f32,
    ) -> u32 {
        let mut pos = start;
        let accel_ticks = 10;
        let mut t = go;
        let mut speed;
        let total = accel_ticks + run_ticks + stop_ticks;
        for i in 0..=total {
            speed = if i < accel_ticks {
                top * i as f32 / accel_ticks as f32
            } else if i < accel_ticks + run_ticks {
                top
            } else {
                top * (1.0 - (i - accel_ticks - run_ticks) as f32 / stop_ticks.max(1) as f32)
            };
            pos[1] += speed / RATE;
            let (p, y) = look_at(pos, aim_at);
            self.push(slot, t, pos, p, y + aim_offset_deg);
            t += 1;
        }
        t - 1
    }

    fn hold_last(&mut self, slot: Slot, until: u32) {
        let last = *self.tl.tracks[slot as usize].last().unwrap();
        for t in last.tick + 1..=until {
            self.push(slot, t, last.pos, last.pitch, last.yaw);
        }
    }

    /// Mark `target` as spotted by `viewer` on ticks `from..=to`.
    fn spotted(&mut self, target: Slot, viewer: Slot, from: u32, to: u32) {
        for s in self.tl.tracks[target as usize].iter_mut() {
            if s.tick >= from && s.tick <= to {
                s.spotted_by |= 1 << viewer;
            }
        }
    }

    fn shot(&mut self, shooter: Slot, tick: u32, weapon: &str) {
        self.tl.shots.push(Shot {
            tick,
            shooter,
            weapon: weapon.into(),
        });
    }

    fn kill(&mut self, attacker: Slot, victim: Slot, tick: u32, weapon: &str, headshot: bool) {
        self.tl.kills.push(Kill {
            tick,
            attacker,
            victim,
            weapon: weapon.into(),
            headshot,
            penetrated: false,
            through_smoke: false,
            noscope: false,
            attacker_blind: false,
            distance: 10.0,
        });
    }
}

const ENEMY: [f32; 3] = [600.0, 300.0, 0.0];
const HEAD: [f32; 3] = [600.0, 300.0, 64.0];

/// Attacker (slot 0) swings out with an AK, stops in ~80 ms and one-taps the
/// enemy (slot 1) who is holding still. Returns the kill tick.
fn clean_peek(f: &mut Fixture, aim_offset_deg: f32, reaction_ticks: u32) -> u32 {
    f.stand(0, 900, 1000, [0.0, 0.0, 0.0], HEAD);
    let still = f.peek(0, [0.0, 0.0, 0.0], 1001, 230.0, 12, 5, HEAD, aim_offset_deg);
    let exposed = still - 3;
    let shot = still + reaction_ticks;
    f.hold_last(0, shot + 20);
    f.stand(1, 900, shot, ENEMY, [0.0, 0.0, 64.0 + 64.0]);
    f.spotted(1, 0, exposed, shot);
    f.spotted(0, 1, exposed, shot);
    f.shot(0, shot, "ak47");
    f.kill(0, 1, shot, "ak47", true);
    shot
}

#[test]
fn clean_peek_is_detected_and_scores_high() {
    let mut f = Fixture::new(2);
    let k = clean_peek(&mut f, 0.0, 8);
    let moments = find_moments(&f.tl, &Config::default(), None);
    assert_eq!(moments.len(), 1);
    let m = &moments[0];
    let a = &m.kills[0];
    assert!(a.is_peek, "{a:#?}");
    assert_eq!(a.tick, k);
    assert_eq!(a.shots, 1);
    assert!(a.peak_speed >= 200.0, "{a:#?}");
    assert!(a.shot_speed <= 215.0 * 0.34, "{a:#?}");
    assert!(a.stop_ms.unwrap() <= 120.0, "{a:#?}");
    assert!(a.aim_error_deg.unwrap() < 1.0, "{a:#?}");
    assert_eq!(a.reaction_ms, Some(172.0)); // 11 ticks at 64/s
    assert!(a.tags.iter().any(|t| t == "one-tap"));
    assert!(a.tags.iter().any(|t| t == "pre-aim"));
    assert!(a.tags.iter().any(|t| t == "counter-strafe"));
    assert!(m.score >= 75.0, "score {}: {a:#?}", m.score);
}

#[test]
fn povs_are_killer_then_victim() {
    let mut f = Fixture::new(2);
    clean_peek(&mut f, 0.0, 8);
    let m = &find_moments(&f.tl, &Config::default(), None)[0];
    assert_eq!(m.povs.len(), 2);
    assert_eq!(m.povs[0].role, PovRole::Killer);
    assert_eq!(m.povs[0].slot, 0);
    assert_eq!(m.povs[1].role, PovRole::Victim);
    assert_eq!(m.povs[1].slot, 1);
    // Clip covers the peek with pre-roll and ends after the kill.
    assert!(m.start_tick < 1001 && m.end_tick > m.kills[0].tick);
}

#[test]
fn holding_an_angle_is_not_a_peek() {
    let mut f = Fixture::new(2);
    f.stand(0, 900, 1200, [0.0, 0.0, 0.0], HEAD);
    f.stand(1, 900, 1100, ENEMY, [0.0, 0.0, 64.0 + 64.0]);
    f.spotted(1, 0, 1090, 1100);
    f.shot(0, 1100, "ak47");
    f.kill(0, 1, 1100, "ak47", true);
    assert!(find_moments(&f.tl, &Config::default(), None).is_empty());

    let cfg = Config {
        include_non_peeks: true,
        ..Config::default()
    };
    let m = find_moments(&f.tl, &cfg, None);
    assert_eq!(m.len(), 1);
    assert!(!m[0].kills[0].is_peek);
    assert_eq!(m[0].kills[0].breakdown.movement, 0.0);
}

#[test]
fn shooting_while_running_is_not_a_peek() {
    let mut f = Fixture::new(2);
    f.stand(0, 900, 1000, [0.0, 0.0, 0.0], HEAD);
    // Long run with no stop; shoot mid-run.
    f.peek(0, [0.0, 0.0, 0.0], 1001, 230.0, 60, 5, HEAD, 0.0);
    let shot = 1040;
    f.stand(1, 900, shot, ENEMY, [0.0, 0.0, 64.0 + 64.0]);
    f.spotted(1, 0, 1030, shot);
    f.shot(0, shot, "ak47");
    f.kill(0, 1, shot, "ak47", true);
    let cfg = Config {
        include_non_peeks: true,
        ..Config::default()
    };
    let a = &find_moments(&f.tl, &cfg, None)[0].kills[0];
    assert!(!a.is_peek, "{a:#?}");
    assert!(a.shot_speed > 150.0);
}

#[test]
fn good_crosshair_beats_bad_crosshair() {
    let mut good = Fixture::new(2);
    clean_peek(&mut good, 0.0, 8);
    let mut bad = Fixture::new(2);
    clean_peek(&mut bad, 18.0, 8);
    let g = &find_moments(&good.tl, &Config::default(), None)[0];
    let b = &find_moments(&bad.tl, &Config::default(), None)[0];
    assert!(b.kills[0].aim_error_deg.unwrap() > 15.0);
    assert!(g.score > b.score, "good {} bad {}", g.score, b.score);
}

#[test]
fn slow_reaction_scores_lower() {
    let mut fast = Fixture::new(2);
    clean_peek(&mut fast, 0.0, 6);
    let mut slow = Fixture::new(2);
    clean_peek(&mut slow, 0.0, 40);
    let f = find_moments(&fast.tl, &Config::default(), None)[0].kills[0].clone();
    let s = find_moments(&slow.tl, &Config::default(), None)[0].kills[0].clone();
    assert!(f.reaction_ms.unwrap() < s.reaction_ms.unwrap());
    assert!(f.score > s.score);
}

#[test]
fn quick_kills_merge_into_one_moment() {
    let mut f = Fixture::new(3);
    let k1 = clean_peek(&mut f, 0.0, 8);
    let second = [620.0, 380.0, 0.0];
    f.stand(2, 900, k1 + 30, second, [0.0, 0.0, 64.0 + 64.0]);
    f.spotted(2, 0, k1 + 5, k1 + 30);
    f.shot(0, k1 + 28, "ak47");
    f.shot(0, k1 + 30, "ak47");
    f.kill(0, 2, k1 + 30, "ak47", false);
    let cfg = Config {
        victim_pov_min_score: 80.0,
        ..Config::default()
    };
    let m = find_moments(&f.tl, &cfg, None);
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].kills.len(), 2);
    assert!(m[0].has_kind(HighlightKind::MultiKill));
    assert!(m[0].has_kind(HighlightKind::Peek));
    assert_eq!(m[0].title, "2K · peek");
    // The one-tap gets a victim POV, the spray does not.
    assert!(!m[0].kills[1].good_shot);
    assert_eq!(m[0].povs.len(), 2);
    assert_eq!(m[0].povs[1].slot, 1);
    let single = m[0].kills.iter().map(|k| k.score).fold(0.0f32, f32::max);
    assert!(m[0].score > single);
}

#[test]
fn knife_and_team_or_self_kills_are_ignored() {
    let mut f = Fixture::new(2);
    clean_peek(&mut f, 0.0, 8);
    f.tl.kills[0].weapon = "knife_t".into();
    assert!(
        find_moments(
            &f.tl,
            &Config {
                include_non_peeks: true,
                ..Config::default()
            },
            None
        )
        .is_empty()
    );
    f.tl.kills[0].weapon = "ak47".into();
    f.tl.kills[0].victim = 0;
    assert!(
        find_moments(
            &f.tl,
            &Config {
                include_non_peeks: true,
                ..Config::default()
            },
            None
        )
        .is_empty()
    );
}

#[test]
fn player_filter_keeps_only_their_kills() {
    let mut f = Fixture::new(2);
    clean_peek(&mut f, 0.0, 8);
    assert_eq!(find_moments(&f.tl, &Config::default(), Some(0)).len(), 1);
    assert!(find_moments(&f.tl, &Config::default(), Some(1)).is_empty());
}

#[test]
fn unseen_victim_has_no_exposure() {
    let mut f = Fixture::new(2);
    clean_peek(&mut f, 0.0, 8);
    for s in f.tl.tracks.iter_mut().flatten() {
        s.spotted_by = 0;
    }
    let a = &find_moments(&f.tl, &Config::default(), None)[0].kills[0];
    assert_eq!(a.exposure_tick, None);
    assert_eq!(a.reaction_ms, None);
}

#[test]
fn speed_series_ignores_teleports() {
    let mut f = Fixture::new(1);
    f.push(0, 1, [0.0, 0.0, 0.0], 0.0, 0.0);
    f.push(0, 2, [2.0, 0.0, 0.0], 0.0, 0.0);
    f.push(0, 3, [2000.0, 0.0, 0.0], 0.0, 0.0);
    f.push(0, 4, [2002.0, 0.0, 0.0], 0.0, 0.0);
    let s = speed_series(&f.tl.tracks[0], RATE);
    assert!(s.iter().all(|(_, v)| *v < 200.0), "{s:?}");
}

#[test]
fn second_kill_does_not_reuse_first_spray() {
    let mut f = Fixture::new(3);
    let k1 = clean_peek(&mut f, 0.0, 8);
    let second = [620.0, 380.0, 0.0];
    f.stand(2, 900, k1 + 40, second, [0.0, 0.0, 64.0 + 64.0]);
    f.spotted(2, 0, k1 + 20, k1 + 40);
    f.shot(0, k1 + 30, "ak47");
    f.shot(0, k1 + 40, "ak47");
    f.kill(0, 2, k1 + 40, "ak47", false);
    let m = find_moments(&f.tl, &Config::default(), None);
    let second_kill = m[0].kills.iter().find(|k| k.victim == 2).unwrap();
    assert_eq!(second_kill.first_shot_tick, k1 + 30);
    assert_eq!(second_kill.shots, 2);
    assert_eq!(second_kill.reaction_ms, Some(156.0)); // 10 ticks
}

#[test]
fn shooting_before_visible_is_prefire() {
    let mut f = Fixture::new(2);
    let k = clean_peek(&mut f, 0.0, 8);
    // Victim only becomes visible 20 ticks after the (only) shot... move the shot earlier.
    f.tl.shots.clear();
    f.shot(0, k - 25, "ak47");
    f.shot(0, k - 15, "ak47");
    f.shot(0, k, "ak47");
    for s in f.tl.tracks[1].iter_mut() {
        s.spotted_by = if s.tick >= k - 5 { 1 } else { 0 };
    }
    let cfg = Config {
        include_non_peeks: true,
        ..Config::default()
    };
    let a = &find_moments(&f.tl, &cfg, None)[0].kills[0];
    assert!(a.prefire, "{a:#?}");
    assert_eq!(a.reaction_ms, None);
    assert!(a.tags.iter().any(|t| t == "pre-fire"));
}

#[test]
fn reaction_under_the_floor_is_not_trusted() {
    let mut f = Fixture::new(2);
    clean_peek(&mut f, 0.0, 2); // 5 ticks after the spotted flag: 78 ms
    let a = &find_moments(&f.tl, &Config::default(), None)[0].kills[0];
    assert_eq!(a.reaction_ms, Some(78.0));
    assert!(!a.reaction_trusted);
    assert_eq!(
        a.breakdown.reaction,
        Config::default().reaction_untrusted_score
    );
    assert!(!a.tags.iter().any(|t| t == "fast reaction"), "{a:#?}");
}

#[test]
fn exposure_takes_the_earlier_spotted_direction() {
    let mut f = Fixture::new(2);
    let k = clean_peek(&mut f, 0.0, 8);
    // The attacker's flag on the victim comes 6 ticks late; the victim saw
    // the attacker on time, so the reaction is measured from that.
    for s in f.tl.tracks[1].iter_mut() {
        if s.tick < k - 5 {
            s.spotted_by = 0;
        }
    }
    let a = &find_moments(&f.tl, &Config::default(), None)[0].kills[0];
    assert_eq!(a.reaction_ms, Some(172.0));
    assert!(a.reaction_trusted);
}

/// Slots 0 and 1 play T, 2 and 3 CT. Slot 2 kills slot 1 at tick 500, so
/// slot 0 is left alone against two. Returns the fixture.
fn one_v_two() -> Fixture {
    let mut f = Fixture::new(4);
    f.tl.rounds[0].roster = vec![
        RosterEntry {
            slot: 0,
            team: Team::T,
        },
        RosterEntry {
            slot: 1,
            team: Team::T,
        },
        RosterEntry {
            slot: 2,
            team: Team::Ct,
        },
        RosterEntry {
            slot: 3,
            team: Team::Ct,
        },
    ];
    f.tl.rounds[0].end_tick = Some(3000);
    f.shot(2, 500, "m4a1");
    f.kill(2, 1, 500, "m4a1", false);
    f
}

#[test]
fn won_clutch_takes_in_the_kills() {
    let mut f = one_v_two();
    // clean_peek has slot 0 one-tap slot 1; point the kill at slot 2, an enemy.
    let k1 = clean_peek(&mut f, 0.0, 8);
    f.tl.kills.last_mut().unwrap().victim = 2;
    // Slot 0 stays alive to the end of the round.
    f.hold_last(0, 3000);
    f.shot(0, k1 + 400, "ak47");
    f.kill(0, 3, k1 + 400, "ak47", false);
    f.tl.rounds[0].winner = Some(Team::T);

    let m = find_moments(&f.tl, &Config::default(), None);
    let clutches: Vec<_> = m
        .iter()
        .filter(|m| m.has_kind(HighlightKind::Clutch))
        .collect();
    assert_eq!(clutches.len(), 1, "{m:#?}");
    let c = clutches[0];
    let info = c.clutch.as_ref().unwrap();
    assert_eq!(
        (info.player, info.opponents, info.won, info.kills),
        (0, 2, true, 2)
    );
    assert_eq!(info.start_tick, 500);
    assert_eq!(c.title, "1v2 clutch · peek");
    // Both of slot 0's kills live in the clutch, not in a moment of their own.
    assert_eq!(c.kills.len(), 2);
    assert!(m.iter().filter(|x| x.attacker == 0).count() == 1);
    assert!(c.start_tick <= 500 && c.end_tick >= 3000);
    // The one-tap's victim gets a POV that covers only their fight.
    let v = c.povs.iter().find(|p| p.role == PovRole::Victim).unwrap();
    assert_eq!(v.slot, 2);
    assert!(v.start_tick > c.start_tick && v.end_tick < c.end_tick);
}

#[test]
fn a_kill_on_its_own_gets_a_victim_view_too() {
    let slots = |gap: u32| -> Vec<Slot> {
        let mut f = one_v_two();
        let k1 = clean_peek(&mut f, 0.0, 8);
        f.tl.kills.last_mut().unwrap().victim = 2;
        f.hold_last(0, 3000);
        f.shot(0, k1 + gap, "ak47");
        f.kill(0, 3, k1 + gap, "ak47", false);
        f.tl.rounds[0].winner = Some(Team::T);
        let m = find_moments(&f.tl, &Config::default(), None);
        let c = m.iter().find(|m| m.clutch.is_some()).unwrap();
        assert!(!c.kills[1].good_shot);
        c.povs.iter().map(|p| p.slot).collect()
    };
    // Ten seconds after the good shot, and three.
    assert_eq!(slots(640), [0, 2, 3]);
    assert_eq!(slots(192), [0, 2]);
}

#[test]
fn lost_clutch_needs_two_kills() {
    let mut f = one_v_two();
    f.shot(0, 900, "ak47");
    f.kill(0, 2, 900, "ak47", false);
    f.shot(3, 950, "m4a1");
    f.kill(3, 0, 950, "m4a1", false);
    f.tl.rounds[0].winner = Some(Team::Ct);
    // Slot 0's 1v2 with one kill is not listed. Slot 3, left alone after
    // slot 0's kill, won a 1v1 with one kill, which is.
    let cfg = Config::default();
    let m = find_moments(&f.tl, &cfg, None);
    let clutchers: Vec<Slot> = m
        .iter()
        .filter_map(|m| m.clutch.as_ref().map(|c| c.player))
        .collect();
    assert_eq!(clutchers, vec![3]);
    let cfg = Config {
        clutch_lost_min_kills: 1,
        ..Config::default()
    };
    let m = find_moments(&f.tl, &cfg, None);
    let c = m.iter().find(|m| m.attacker == 0).unwrap();
    assert_eq!(c.title, "1v2 clutch (lost)");
    assert_eq!(c.clutch.as_ref().unwrap().end_tick, 950);
}

#[test]
fn bigger_clutch_scores_higher() {
    let cfg = Config::default();
    assert!(cfg.clutch_base(1) < cfg.clutch_base(3));
    assert_eq!(cfg.clutch_base(9), *cfg.clutch_scores.last().unwrap());
}

#[test]
fn team_kills_do_not_count() {
    let mut f = one_v_two();
    f.shot(0, 900, "ak47");
    f.kill(0, 1, 900, "ak47", true);
    let cfg = Config {
        include_non_peeks: true,
        ..Config::default()
    };
    assert!(
        find_moments(&f.tl, &cfg, Some(0)).is_empty(),
        "team kill listed"
    );
}

#[test]
fn knife_kill_counts_towards_a_multi_kill() {
    let mut f = Fixture::new(3);
    let k1 = clean_peek(&mut f, 0.0, 8);
    f.kill(0, 2, k1 + 64, "knife", false);
    let m = find_moments(&f.tl, &Config::default(), None);
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].kills.len(), 2);
    assert!(m[0].has_kind(HighlightKind::MultiKill));
    assert!(m[0].kills[1].tags.contains(&"knife".to_string()));
}

#[test]
fn kinds_parse() {
    assert_eq!(
        HighlightKind::parse("multi-kill"),
        Some(HighlightKind::MultiKill)
    );
    assert_eq!(
        HighlightKind::parse("Clutches"),
        Some(HighlightKind::Clutch)
    );
    assert_eq!(
        HighlightKind::parse("multi_kill"),
        Some(HighlightKind::MultiKill)
    );
    assert_eq!(HighlightKind::parse("nope"), None);
}

#[test]
fn views_stay_away_from_the_end_of_the_demo() {
    use crate::plan::{RecordTemplates, build_plan};
    let mut f = Fixture::new(2);
    let kill = clean_peek(&mut f, 0.0, 8);
    let m = find_moments(&f.tl, &Config::default(), None);
    let mut ends = |last_tick: u32| -> Vec<u32> {
        f.tl.last_tick = last_tick;
        let plan = build_plan(&f.tl, &m, "a.dem", &RecordTemplates::default());
        let povs = &plan.clips[0].povs;
        for p in povs {
            assert_eq!(p.seconds, (p.end_tick - p.goto_tick) as f32 / RATE);
        }
        povs.iter().map(|p| p.end_tick).collect()
    };
    // Two seconds after the kill for the killer, one for the victim.
    assert_eq!(ends(0), [kill + 128, kill + 64]);
    assert_eq!(ends(kill + 5000), [kill + 128, kill + 64]);
    // Three seconds before the end of the demo.
    assert_eq!(ends(kill + 192 + 100), [kill + 100, kill + 64]);
    // The kill itself is never cut off.
    assert_eq!(ends(kill + 70), [kill + 64, kill + 64]);
}

/// Shaped like a real Valve demo: no `round_end` came for round 11, and the
/// clutching player lived through the next rounds and got five more kills.
/// The clip was planned to the end of the match, 303 s.
#[test]
fn a_round_without_an_end_does_not_make_an_endless_clip() {
    let mut f = one_v_two();
    f.tl.rounds[0].end_tick = None;
    let k1 = clean_peek(&mut f, 0.0, 8);
    f.tl.kills.last_mut().unwrap().victim = 2;
    let k2 = k1 + 400;
    f.shot(0, k2, "ak47");
    f.kill(0, 3, k2, "ak47", false);
    let last = k1 + 300 * 64;
    f.hold_last(0, last);
    f.tl.last_tick = last + 200;
    let roster = f.tl.rounds[0].roster.clone();
    let later = |number: u32, live_tick: u32, f: &mut Fixture| {
        f.tl.rounds.push(Round {
            number,
            live_tick,
            roster: roster.clone(),
            ..Default::default()
        });
        f.shot(0, live_tick + 900, "awp");
        f.kill(0, 2, live_tick + 900, "awp", false);
        f.kill(0, 3, live_tick + 1500, "awp", false);
    };
    later(2, k2 + 1500, &mut f);
    later(3, k2 + 8000, &mut f);

    let m = find_moments(&f.tl, &Config::default(), Some(0));
    let c = m.iter().find(|m| m.start_tick < k1).unwrap();
    assert_eq!(c.title, "1v2 clutch · peek");
    assert_eq!(c.kills.len(), 2, "kills of later rounds are not in it");
    // Won with the last enemy's death, and two seconds to see it.
    assert_eq!(c.end_tick, k2 + 128);
    for m in &m {
        let s = f.tl.seconds((m.end_tick - m.start_tick) as f32);
        assert!(s < 45.0, "{} is {s} s long", m.title);
    }
}
