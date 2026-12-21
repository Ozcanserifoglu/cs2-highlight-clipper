use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};

use cs2_clipper::config::{Config, Settings};
use cs2_clipper::detect::{HighlightKind, Moment, find_moments};
use cs2_clipper::model::Timeline;
use cs2_clipper::plan::build_plan;
use cs2_clipper::{download, parse, record};

#[derive(Parser)]
#[command(
    name = "cs2clip",
    version,
    about = "Find peeks, multi-kills and clutches in CS2 demos and plan the clips"
)]
struct Cli {
    /// Settings file (see `cs2clip config`).
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// List the players in a demo.
    Players { demo: PathBuf },
    /// Rank the best moments in a demo.
    Analyze {
        demo: PathBuf,
        /// Only this player's kills (steamid or part of the name).
        #[arg(short, long)]
        player: Option<String>,
        /// How many moments to show.
        #[arg(short = 'n', long, default_value_t = 10)]
        top: usize,
        /// Only these kinds: clutch, multi-kill, peek, kill (comma separated).
        #[arg(short, long, value_delimiter = ',', value_parser = parse_kind)]
        kind: Vec<HighlightKind>,
        /// Also list single kills that are not a peek, multi-kill or clutch.
        #[arg(long)]
        all: bool,
        /// Write the full analysis as JSON.
        #[arg(long)]
        json: Option<PathBuf>,
    },
    /// Write a recording plan (clips, console commands, ffmpeg) as JSON.
    Plan {
        demo: PathBuf,
        #[arg(short, long)]
        player: Option<String>,
        #[arg(short = 'n', long, default_value_t = 5)]
        top: usize,
        /// Only these kinds: clutch, multi-kill, peek, kill (comma separated).
        #[arg(short, long, value_delimiter = ',', value_parser = parse_kind)]
        kind: Vec<HighlightKind>,
        /// Demo path on the PC that runs CS2 (default: the path given above).
        #[arg(long)]
        demo_path_on_pc: Option<String>,
        #[arg(short, long, default_value = "plan.json")]
        out: PathBuf,
    },
    /// Send a plan's console commands to CS2 (draft; prints them with --dry-run).
    Record {
        plan: PathBuf,
        /// CS2 network console address (start CS2 with -netconport 2121).
        #[arg(long, default_value = "127.0.0.1:2121")]
        netcon: String,
        #[arg(long)]
        dry_run: bool,
        /// Only these clip ranks, e.g. --rank 1 --rank 3.
        #[arg(long)]
        rank: Vec<usize>,
        #[arg(long, default_value_t = 20.0)]
        load_wait: f32,
        #[arg(long, default_value_t = 2.0)]
        seek_wait: f32,
    },
    /// Dump the parsed tick data as JSON, to debug the parser or compare it with other tools.
    Dump {
        demo: PathBuf,
        /// Only samples with from <= tick <= to.
        #[arg(long, default_value_t = 0)]
        from: u32,
        #[arg(long, default_value_t = u32::MAX)]
        to: u32,
        #[arg(short, long, default_value = "timeline.json")]
        out: PathBuf,
    },
    /// Decode a match share code (CSGO-xxxxx-...).
    Sharecode { code: String },
    /// Print the default settings as TOML.
    Config,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let file_cfg = match &cli.config {
        Some(p) => Settings::load(p)?,
        None => Settings::default(),
    };
    let cfg = file_cfg.detect.clone();

    match cli.cmd {
        Cmd::Players { demo } => {
            let tl = parse::parse_file(&demo)?;
            println!(
                "map {} | {} rounds | {} kills",
                tl.map,
                tl.rounds.len(),
                tl.kills.len()
            );
            for p in &tl.players {
                let kills = tl
                    .kills
                    .iter()
                    .filter(|k| k.attacker == p.slot && k.victim != p.slot)
                    .count();
                println!(
                    "{:>2}  {:<20}  {:<24} {} kills",
                    p.slot, p.steamid, p.name, kills
                );
            }
        }
        Cmd::Analyze {
            demo,
            player,
            top,
            kind,
            all,
            json,
        } => {
            let cfg = Config {
                include_non_peeks: all
                    || cfg.include_non_peeks
                    || kind.contains(&HighlightKind::Kill),
                ..cfg
            };
            let (tl, moments) = load_and_find(&demo, player.as_deref(), &cfg, &kind)?;
            print_moments(&tl, &moments, top);
            if let Some(path) = json {
                std::fs::write(&path, serde_json::to_string_pretty(&moments)?)?;
                println!("\nwrote {}", path.display());
            }
        }
        Cmd::Plan {
            demo,
            player,
            top,
            kind,
            demo_path_on_pc,
            out,
        } => {
            let cfg = Config {
                include_non_peeks: cfg.include_non_peeks || kind.contains(&HighlightKind::Kill),
                ..cfg
            };
            let (tl, moments) = load_and_find(&demo, player.as_deref(), &cfg, &kind)?;
            let pc_path = demo_path_on_pc.unwrap_or_else(|| demo.display().to_string());
            let moments: Vec<Moment> = moments.into_iter().take(top).collect();
            let plan = build_plan(&tl, &moments, &pc_path, &file_cfg.record);
            std::fs::write(&out, serde_json::to_string_pretty(&plan)?)?;
            println!("wrote {} clips to {}", plan.clips.len(), out.display());
            for c in &plan.clips {
                println!("  #{} {}  {}", c.rank, c.id, c.summary);
            }
        }
        Cmd::Record {
            plan,
            netcon,
            dry_run,
            rank,
            load_wait,
            seek_wait,
        } => {
            let plan: cs2_clipper::plan::RecordingPlanFile =
                serde_json::from_str(&std::fs::read_to_string(&plan)?)?;
            let opts = record::RecordOptions {
                load_wait_s: load_wait,
                seek_wait_s: seek_wait,
                ranks: rank,
                real_time: !dry_run,
            };
            if dry_run {
                record::run(&plan, &mut record::DryRun, &opts)?;
            } else {
                let mut con = record::Netcon::connect(&netcon)?;
                record::run(&plan, &mut con, &opts)?;
            }
        }
        Cmd::Dump {
            demo,
            from,
            to,
            out,
        } => {
            let mut tl = parse::parse_file(&demo)?;
            for track in tl.tracks.iter_mut() {
                track.retain(|s| s.tick >= from && s.tick <= to);
            }
            std::fs::write(&out, serde_json::to_string(&tl)?)?;
            println!("wrote {}", out.display());
        }
        Cmd::Sharecode { code } => {
            let m = download::decode_share_code(&code)?;
            println!(
                "match_id   {}\noutcome_id {}\ntoken      {}",
                m.match_id, m.outcome_id, m.token
            );
        }
        Cmd::Config => print!("{}", file_cfg.to_toml()),
    }
    Ok(())
}

fn parse_kind(s: &str) -> Result<HighlightKind, String> {
    HighlightKind::parse(s)
        .ok_or_else(|| format!("unknown kind {s:?} (use clutch, multi-kill, peek or kill)"))
}

fn load_and_find(
    demo: &std::path::Path,
    player: Option<&str>,
    cfg: &Config,
    kinds: &[HighlightKind],
) -> Result<(Timeline, Vec<Moment>)> {
    let tl = parse::parse_file(demo)?;
    let slot = match player {
        Some(q) => match tl.find_player(q) {
            Some(p) => Some(p.slot),
            None => bail!(
                "no player matching {q:?} (try `cs2clip players {}`)",
                demo.display()
            ),
        },
        None => None,
    };
    let mut moments = find_moments(&tl, cfg, slot);
    if !kinds.is_empty() {
        moments.retain(|m| kinds.iter().any(|&k| m.has_kind(k)));
        for (i, m) in moments.iter_mut().enumerate() {
            m.rank = i + 1;
        }
    }
    Ok((tl, moments))
}

fn print_moments(tl: &Timeline, moments: &[Moment], top: usize) {
    println!(
        "map {} | {} kills | {} moments found\n",
        tl.map,
        tl.kills.len(),
        moments.len()
    );
    let count = |k: HighlightKind| moments.iter().filter(|m| m.has_kind(k)).count();
    println!(
        "{} clutches, {} multi-kills, {} peeks\n",
        count(HighlightKind::Clutch),
        count(HighlightKind::MultiKill),
        count(HighlightKind::Peek)
    );
    for m in moments.iter().take(top) {
        let secs = tl.seconds((m.end_tick - m.start_tick) as f32);
        println!(
            "#{:<2} score {:>5.1}  round {:<2}  {}  [{}]  ticks {}-{} ({:.1}s)",
            m.rank,
            m.score,
            m.round.map(|r| r.to_string()).unwrap_or("-".into()),
            m.attacker_name,
            m.title,
            m.start_tick,
            m.end_tick,
            secs
        );
        if let Some(c) = &m.clutch {
            println!(
                "     {} from tick {}, {} kill{} while alone",
                c.label(),
                c.start_tick,
                c.kills,
                if c.kills == 1 { "" } else { "s" }
            );
        }
        for k in &m.kills {
            let victim = tl.player(k.victim).map(|p| p.name.as_str()).unwrap_or("?");
            let opt =
                |v: Option<f32>, unit: &str| v.map(|x| format!("{x}{unit}")).unwrap_or("-".into());
            println!(
                "     -> {victim} with {} | peak {} u/s, shot at {} u/s, stop {} | react {} | aim off {} | {} shot(s) | [{}]",
                k.weapon,
                k.peak_speed,
                k.shot_speed,
                opt(k.stop_ms, "ms"),
                match k.reaction_ms {
                    Some(ms) if !k.reaction_trusted => format!("{ms}ms (too fast to trust)"),
                    v => opt(v, "ms"),
                },
                opt(k.aim_error_deg, "°"),
                k.shots,
                k.tags.join(", ")
            );
            println!(
                "        move {:.2} react {:.2} aim {:.2} finish {:.2} = {}{}",
                k.breakdown.movement,
                k.breakdown.reaction,
                k.breakdown.aim,
                k.breakdown.finish,
                k.score,
                if k.good_shot {
                    "  (good shot: victim POV)"
                } else {
                    ""
                }
            );
        }
        let povs: Vec<String> = m
            .povs
            .iter()
            .map(|p| {
                format!(
                    "{} ({:?}, {:.1}s)",
                    p.name,
                    p.role,
                    tl.seconds((p.end_tick - p.start_tick) as f32)
                )
            })
            .collect();
        println!("     record POVs: {}\n", povs.join(", "));
    }
}
