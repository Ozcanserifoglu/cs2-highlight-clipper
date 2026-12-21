use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};

use cs2_clipper::config::{Config, Settings};
use cs2_clipper::detect::{HighlightKind, Moment, find_moments};
use cs2_clipper::fetch::gc::{BoilerWritter, MatchLookup, SavedReply};
use cs2_clipper::fetch::net::UreqHttp;
use cs2_clipper::fetch::sync::{Ctx, check_steam, import_file};
use cs2_clipper::fetch::watch::FolderWatcher;
use cs2_clipper::fetch::{Account, Library, Status, app_dir};
use cs2_clipper::model::Timeline;
use cs2_clipper::plan::build_plan;
use cs2_clipper::{download, parse, record};

#[derive(Parser)]
#[command(
    name = "cs2clip",
    version,
    about = "Find peeks, multikills and clutches in CS2 demos and plan the clips"
)]
struct Cli {
    /// Settings file (see `cs2clip config`).
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    /// Folder for account.toml, library.json and downloaded demos
    /// (default: CS2CLIP_HOME, or the usual app data folder).
    #[arg(long, global = true)]
    home: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum AccountCmd {
    /// Show what is set (secrets stay hidden).
    Show,
    /// Ask for each value in turn. Press Enter to keep the current one.
    Set {
        /// SteamID64 (17 digits).
        #[arg(long)]
        steamid: Option<String>,
        /// Share code of one of your recent matches.
        #[arg(long)]
        last_code: Option<String>,
        /// Path to the boiler-writter program.
        #[arg(long)]
        boiler_writter: Option<PathBuf>,
        /// Where downloaded demos go.
        #[arg(long)]
        demos: Option<PathBuf>,
        /// Folder to watch for demos.
        #[arg(long)]
        watch: Option<PathBuf>,
        /// Do not ask anything; only apply the options given.
        #[arg(long)]
        no_prompt: bool,
    },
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
        /// Only these kinds: clutch, multikill, peek, kill (comma separated).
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
        /// Only these kinds: clutch, multikill, peek, kill (comma separated).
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
    /// Show or change the Steam details used to fetch your matches.
    Account {
        #[command(subcommand)]
        action: Option<AccountCmd>,
    },
    /// Download and analyse your new Valve matchmaking and Premier demos.
    /// Steam must be open and signed in on this PC.
    Fetch {
        /// Most new matches to look up in one run.
        #[arg(long, default_value_t = 20)]
        max: usize,
        /// Download only, skip the analysis.
        #[arg(long)]
        no_analyze: bool,
        /// Read the Game Coordinator reply from this file instead of running
        /// boiler-writter (for debugging).
        #[arg(long, hide = true)]
        gc_file: Option<PathBuf>,
    },
    /// Watch a folder (Downloads by default) and import every demo that
    /// lands there, e.g. FACEIT demos from the match room's Watch Demo button.
    Watch {
        /// Folder to watch (default: the one in account.toml, or Downloads).
        dir: Option<PathBuf>,
        /// Seconds between looks at the folder.
        #[arg(long, default_value_t = 5)]
        every: u64,
        /// Also import demos that are already in the folder.
        #[arg(long)]
        existing: bool,
        /// Also check Steam for new matches every this many minutes.
        #[arg(long)]
        steam_every: Option<u64>,
        /// Import only, skip the analysis.
        #[arg(long)]
        no_analyze: bool,
        /// Look once and quit.
        #[arg(long)]
        once: bool,
    },
    /// List the matches fetched or imported so far.
    Library,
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
        Cmd::Account { action } => {
            let home = cli.home.unwrap_or_else(app_dir);
            match action.unwrap_or(AccountCmd::Show) {
                AccountCmd::Show => show_account(&home)?,
                AccountCmd::Set {
                    steamid,
                    last_code,
                    boiler_writter,
                    demos,
                    watch,
                    no_prompt,
                } => {
                    let mut a = Account::load(&home)?;
                    let path_text = |p: PathBuf| p.display().to_string();
                    if let Some(v) = steamid {
                        a.steamid = v;
                    }
                    if let Some(v) = last_code {
                        a.last_share_code = v;
                    }
                    if let Some(v) = boiler_writter {
                        a.boiler_writter = path_text(v);
                    }
                    if let Some(v) = demos {
                        a.demos_dir = path_text(v);
                    }
                    if let Some(v) = watch {
                        a.watch_dir = path_text(v);
                    }
                    if !no_prompt {
                        prompt_account(&mut a)?;
                    }
                    a.save(&home)?;
                    println!("saved {}", Account::path(&home).display());
                    show_account(&home)?;
                }
            }
        }
        Cmd::Fetch {
            max,
            no_analyze,
            gc_file,
        } => {
            let home = cli.home.unwrap_or_else(app_dir);
            let account = Account::load(&home)?;
            let gc: Box<dyn MatchLookup> = match gc_file {
                Some(f) => Box::new(SavedReply(f)),
                None => Box::new(BoilerWritter::new(&account.boiler_writter)),
            };
            let report = steam_once(&home, &file_cfg, gc.as_ref(), max, !no_analyze)?;
            if report.problem.is_some() {
                std::process::exit(2);
            }
        }
        Cmd::Watch {
            dir,
            every,
            existing,
            steam_every,
            no_analyze,
            once,
        } => {
            let home = cli.home.unwrap_or_else(app_dir);
            watch(
                &home,
                &file_cfg,
                dir,
                Duration::from_secs(every.max(1)),
                existing,
                steam_every.map(|m| Duration::from_secs(m.max(1) * 60)),
                !no_analyze,
                once,
            )?;
        }
        Cmd::Library => {
            let home = cli.home.unwrap_or_else(app_dir);
            print_library(&Library::load(&home)?);
        }
    }
    Ok(())
}

fn log_line(line: &str) {
    println!("{line}");
}

fn steam_once(
    home: &Path,
    settings: &Settings,
    gc: &dyn MatchLookup,
    max: usize,
    analyze: bool,
) -> Result<cs2_clipper::fetch::Report> {
    let http = UreqHttp::default();
    let mut log = log_line;
    check_steam(&mut Ctx {
        dir: home,
        http: &http,
        gc,
        settings,
        analyze,
        max_codes: max,
        pause: Duration::from_millis(1500),
        log: &mut log,
    })
}

#[allow(clippy::too_many_arguments)]
fn watch(
    home: &Path,
    settings: &Settings,
    dir: Option<PathBuf>,
    every: Duration,
    existing: bool,
    steam_every: Option<Duration>,
    analyze: bool,
    once: bool,
) -> Result<()> {
    let account = Account::load(home)?;
    let dir = dir.unwrap_or_else(|| account.watch_dir());
    let mut watcher = FolderWatcher::new(&dir, existing)?;
    let http = UreqHttp::default();
    let gc = BoilerWritter::new(&account.boiler_writter);
    println!(
        "watching {} for demos{}. Ctrl+C stops.",
        dir.display(),
        if steam_every.is_some() {
            " and Steam for new matches"
        } else {
            ""
        }
    );
    let mut next_steam = Instant::now();
    loop {
        if let Some(gap) = steam_every
            && Instant::now() >= next_steam
        {
            if let Err(e) = steam_once(home, settings, &gc, 20, analyze) {
                eprintln!("Steam check failed: {e:#}");
            }
            next_steam = Instant::now() + gap;
        }
        // Two looks, a moment apart, so a file has to stop growing first.
        for _ in 0..2 {
            for path in watcher.poll()? {
                let mut log = log_line;
                let mut ctx = Ctx {
                    dir: home,
                    http: &http,
                    gc: &gc,
                    settings,
                    analyze,
                    max_codes: 20,
                    pause: Duration::ZERO,
                    log: &mut log,
                };
                if let Err(e) = import_file(&mut ctx, &path) {
                    eprintln!("{}: {e:#}", path.display());
                }
            }
            if once {
                std::thread::sleep(Duration::from_millis(500));
            }
        }
        if once {
            return Ok(());
        }
        std::thread::sleep(every);
    }
}

fn show_account(home: &Path) -> Result<()> {
    let a = Account::load(home)?;
    let set = |s: &str| if s.is_empty() { "not set" } else { "set" };
    let or_none = |s: &str| {
        if s.is_empty() {
            "not set".to_string()
        } else {
            s.to_string()
        }
    };
    println!("account file       {}", Account::path(home).display());
    println!("Steam Web API key  {}", set(&a.steam_api_key));
    println!("SteamID64          {}", or_none(&a.steamid));
    println!("auth code          {}", set(&a.auth_code));
    println!("last share code    {}", or_none(&a.last_share_code));
    println!("boiler-writter     {}", or_none(&a.boiler_writter));
    println!("demos folder       {}", a.demos_dir(home).display());
    println!("watched folder     {}", a.watch_dir().display());
    let missing = a.missing_for_steam();
    if !missing.is_empty() {
        println!("\nstill needed for `cs2clip fetch`: {}", missing.join(", "));
    }
    Ok(())
}

/// Ask for each value. Secrets are read without echo.
fn prompt_account(a: &mut Account) -> Result<()> {
    fn ask(label: &str, current: &str) -> Result<Option<String>> {
        if current.is_empty() {
            print!("{label}: ");
        } else {
            print!("{label} [{current}]: ");
        }
        std::io::stdout().flush()?;
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        let v = line.trim();
        Ok((!v.is_empty()).then(|| v.to_string()))
    }
    fn ask_secret(label: &str, current: &str) -> Result<Option<String>> {
        let hint = if current.is_empty() {
            ""
        } else {
            " [set, Enter keeps it]"
        };
        let v = rpassword::prompt_password(format!("{label}{hint}: "))
            .context("reading from the terminal")?;
        let v = v.trim();
        Ok((!v.is_empty()).then(|| v.to_string()))
    }
    println!("Press Enter to keep a value. Secrets are not shown while you type.");
    if let Some(v) = ask_secret(
        "Steam Web API key (steamcommunity.com/dev/apikey)",
        &a.steam_api_key,
    )? {
        a.steam_api_key = v;
    }
    if let Some(v) = ask("SteamID64", &a.steamid)? {
        a.steamid = v;
    }
    if let Some(v) = ask_secret("Match history auth code", &a.auth_code)? {
        a.auth_code = v;
    }
    if let Some(v) = ask("Share code of a recent match", &a.last_share_code)? {
        a.last_share_code = v;
    }
    if let Some(v) = ask("Path to boiler-writter", &a.boiler_writter)? {
        a.boiler_writter = v;
    }
    if !a.steamid.is_empty() {
        a.steamid64()?;
    }
    if !a.last_share_code.is_empty() {
        download::decode_share_code(&a.last_share_code)?;
    }
    Ok(())
}

fn print_library(lib: &Library) {
    if lib.entries.is_empty() {
        println!("nothing yet: run `cs2clip fetch` or `cs2clip watch`");
        return;
    }
    for e in lib.newest_first() {
        let best = e
            .summary
            .as_ref()
            .and_then(|s| {
                s.best_score.map(|b| {
                    format!(
                        "{} moments, best {:.0} ({})",
                        s.moments,
                        b,
                        s.best_title.as_deref().unwrap_or("")
                    )
                })
            })
            .unwrap_or_default();
        println!("{:<11} {:<32} {}", e.status.label(), e.title(), best);
        if let Some(d) = &e.demo {
            println!("            {}", d.display());
        }
        if !e.note.is_empty() && e.status != Status::Analyzed {
            println!("            {}", e.note);
        }
    }
}

fn parse_kind(s: &str) -> Result<HighlightKind, String> {
    HighlightKind::parse(s)
        .ok_or_else(|| format!("unknown kind {s:?} (use clutch, multikill, peek or kill)"))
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
        "{} clutches, {} multikills, {} peeks\n",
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
