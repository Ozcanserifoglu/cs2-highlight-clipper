//! The command line side of cs2clip.

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use clap::{CommandFactory, Parser, Subcommand};

use cs2_clipper::capture::FfmpegRecorder;
use cs2_clipper::config::{Config, Settings};
use cs2_clipper::detect::{HighlightKind, Moment, find_moments};
use cs2_clipper::fetch::cloud::account_server;
use cs2_clipper::fetch::cloud_sync::{self, AfterLogin, Keep, SignOutError};
use cs2_clipper::fetch::gc::{MatchLookup, SavedReply};
use cs2_clipper::fetch::net::UreqHttp;
use cs2_clipper::fetch::steamgc::{InAppGc, lookup_in_this_process};
use cs2_clipper::fetch::sync::{Ctx, check_steam, import_file};
use cs2_clipper::fetch::watch::FolderWatcher;
use cs2_clipper::fetch::{
    Account, AccountStore, Cloud, CloudError, Library, Login, Mode, Status, app_dir, date, now_secs,
};
use cs2_clipper::finish::{Recorded, finish_all};
use cs2_clipper::model::Timeline;
use cs2_clipper::plan::build_plan;
use cs2_clipper::tools::find_or_fetch;
use cs2_clipper::{best, download, parse, record, update};

#[derive(Parser)]
#[command(
    name = "cs2clip",
    version,
    about = "Find peeks, multikills and clutches in CS2 demos and plan the clips",
    after_help = "Run cs2clip with no command, or with only a demo file, to open the app."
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
    /// Sign in with your e-mail, so your details are kept.
    Login,
    /// Sign out and clear your details from this PC.
    Logout,
    /// Sign in through Steam in the browser to fill in your SteamID64.
    Signin,
    /// Ask for each value in turn. Press Enter to keep the current one.
    Set {
        /// SteamID64 (17 digits).
        #[arg(long)]
        steamid: Option<String>,
        /// Share code of one of your recent matches.
        #[arg(long)]
        last_code: Option<String>,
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
    /// Record a plan (or a montage from `best`): CS2 plays each moment while
    /// the app records the screen, then ffmpeg makes the finished videos.
    Record {
        plan: PathBuf,
        /// CS2 network console address. On Windows the app opens its own CS2
        /// with -insecure on this port and closes it after; it refuses a CS2
        /// that is already open.
        #[arg(long, default_value = "127.0.0.1:2121")]
        netcon: String,
        /// Print the console commands instead of sending them.
        #[arg(long)]
        dry_run: bool,
        /// Do not record the screen: print when to start and stop your own
        /// recorder, then run `cs2clip finish` on the files.
        #[arg(long)]
        manual: bool,
        /// Folder for the recordings and finished videos (default: a clips
        /// folder next to the plan).
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Only record; run `cs2clip finish` later.
        #[arg(long)]
        no_finish: bool,
        /// Only these clip ranks, e.g. --rank 1 --rank 3.
        #[arg(long)]
        rank: Vec<usize>,
        #[arg(long, default_value_t = 60.0)]
        load_wait: f32,
        #[arg(long, default_value_t = 2.0)]
        seek_wait: f32,
    },
    /// Make the finished videos (full, side by side, vertical, montage) from
    /// recordings in a folder written by `record`.
    Finish {
        /// The folder with recorded.json.
        dir: PathBuf,
    },
    /// Your best moments across every analysed match, marked when they beat
    /// your usual level, and a montage plan for them.
    Best {
        #[arg(short = 'n', long, default_value_t = 10)]
        top: usize,
        /// Only matches from the last this many days.
        #[arg(long)]
        days: Option<u64>,
        /// Only these kinds: clutch, multikill, peek, kill (comma separated).
        #[arg(short, long, value_delimiter = ',', value_parser = parse_kind)]
        kind: Vec<HighlightKind>,
        /// Write a montage plan for `cs2clip record`.
        #[arg(short, long)]
        out: Option<PathBuf>,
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
        /// Read the Game Coordinator reply from this file instead of asking
        /// Steam (for debugging).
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
    /// Check GitHub for a newer version and install it (Windows).
    Update {
        /// Only say whether there is one.
        #[arg(long)]
        check: bool,
    },
    /// Used by `fetch`: ask the Game Coordinator about one match through the
    /// Steam client and write the reply to a file.
    #[command(hide = true)]
    GcLookup {
        out: PathBuf,
        match_id: u64,
        outcome_id: u64,
        token: u16,
    },
    /// Used by `fetch`: ask the Game Coordinator for the player's recent
    /// matches and write the reply to a file.
    #[command(hide = true)]
    GcRecent { out: PathBuf, accountid: u32 },
    /// Print the default settings as TOML.
    Config,
}

/// Names of the commands, so `cs2clip <demo>` can tell a file from a command.
pub fn command_names() -> Vec<String> {
    let mut names: Vec<String> = Cli::command()
        .get_subcommands()
        .flat_map(|c| {
            std::iter::once(c.get_name().to_string()).chain(c.get_all_aliases().map(str::to_string))
        })
        .collect();
    names.push("help".into());
    names
}

pub fn run() -> Result<ExitCode> {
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
            manual,
            out,
            no_finish,
            rank,
            load_wait,
            seek_wait,
        } => {
            let (plans, montage) = best::load_plans(&plan)?;
            let out = out.unwrap_or_else(|| {
                plan.parent()
                    .map(|p| p.join("clips"))
                    .unwrap_or_else(|| PathBuf::from("clips"))
            });
            let opts = record::RecordOptions {
                load_wait_s: load_wait,
                seek_wait_s: seek_wait,
                ranks: rank,
                real_time: !dry_run,
                out_dir: Some(out.clone()),
                cancel: None,
                borrow: file_cfg.capture.hud.borrow(),
                setup: file_cfg.capture.hud.setup(),
                cleanup: cs2_clipper::capture::Hud::restore(),
            };
            let capture = !manual && !dry_run;
            let tools = if capture {
                let home = cli.home.clone().unwrap_or_else(app_dir);
                Some(find_or_fetch(
                    &home,
                    &file_cfg.finish.ffmpeg,
                    file_cfg.capture.needs_filter(),
                    &UreqHttp::default(),
                    &mut |l| println!("{l}"),
                )?)
            } else {
                None
            };
            let mut session = if dry_run {
                None
            } else {
                Some(cs2_clipper::cs2::connect_or_launch(
                    &netcon,
                    Duration::from_secs(180),
                    &mut |l| println!("{l}"),
                )?)
            };
            let mut recorder: Box<dyn record::Recorder> = match &tools {
                Some(t) => {
                    let mut r = FfmpegRecorder::new(
                        t.ffmpeg.clone(),
                        file_cfg.capture.clone(),
                        out.clone(),
                        true,
                    );
                    if let Some(s) = session.as_ref().filter(|s| s.launched) {
                        r.film_cs2(s.pid, &mut |l| println!("{l}"));
                    }
                    Box::new(r)
                }
                None => Box::new(record::Manual),
            };
            let mut dry = record::DryRun;
            let con: &mut dyn record::Console = match session.as_mut() {
                Some(s) => &mut s.con,
                None => &mut dry,
            };
            let (clips, result) =
                record::run_all(&plans, con, recorder.as_mut(), &opts, &mut |l| {
                    println!("{l}")
                });
            if let Some(s) = session {
                s.close(&mut |l| println!("{l}"));
            }
            if dry_run {
                return result.map(|()| ExitCode::SUCCESS);
            }
            // What was recorded before something went wrong can be finished.
            if result.is_ok() || !clips.is_empty() {
                Recorded { clips, montage }.save(&out)?;
            }
            result?;
            if let Some(t) = tools.filter(|_| !no_finish) {
                let mut settings = file_cfg.clone();
                settings.finish.ffmpeg = t.ffmpeg.to_string_lossy().into_owned();
                settings.finish.ffprobe = t.ffprobe.to_string_lossy().into_owned();
                finish_folder(&out, &settings)?;
            } else {
                println!(
                    "save each recording in {} under the name printed above, then run: cs2clip finish \"{}\"",
                    out.display(),
                    out.display()
                );
            }
        }
        Cmd::Finish { dir } => {
            let home = cli.home.clone().unwrap_or_else(app_dir);
            let mut settings = file_cfg.clone();
            if let Some(t) = cs2_clipper::tools::find(&home, &file_cfg.finish.ffmpeg, None) {
                settings.finish.ffmpeg = t.ffmpeg.to_string_lossy().into_owned();
                settings.finish.ffprobe = t.ffprobe.to_string_lossy().into_owned();
            }
            finish_folder(&dir, &settings)?
        }
        Cmd::Best {
            top,
            days,
            kind,
            out,
        } => {
            let home = cli.home.clone().unwrap_or_else(app_dir);
            let lib = Library::load(&home)?;
            let (all, skipped) = best::collect(&lib);
            for s in &skipped {
                eprintln!("skipped {s}: its moments file is missing or unreadable");
            }
            if all.is_empty() {
                bail!(
                    "no analysed matches in {}. Fetch or import some first (cs2clip fetch, cs2clip watch)",
                    home.display()
                );
            }
            let scores: Vec<f32> = all.iter().map(|c| c.moment.score).collect();
            let usual = best::usual_level(&scores);
            let since = days.map(|d| now_secs().saturating_sub(d * 86_400));
            let picks = best::pick(&all, top, since, &kind);
            // Without a player in account.toml every player's moments count.
            let whose = if all.iter().any(|c| c.player.is_some()) {
                "your"
            } else {
                "the"
            };
            match usual {
                Some(u) => println!(
                    "{} moments in {} matches; {whose} usual level is {:.0} (better than 3 in 4 of the moments)\n",
                    all.len(),
                    lib.entries.len(),
                    u
                ),
                None => println!(
                    "{} moments so far; analyse a few more matches to see {whose} usual level\n",
                    all.len()
                ),
            }
            for (i, c) in picks.iter().enumerate() {
                let above = usual.is_some_and(|u| c.moment.score > u);
                println!(
                    "#{:<2} {:>5.1}{} {:<36} {:<12} round {:<2} {}",
                    i + 1,
                    c.moment.score,
                    if above { " +" } else { "  " },
                    c.moment.title,
                    c.map,
                    c.moment.round.unwrap_or(0),
                    date(c.when)
                );
            }
            if usual.is_some() {
                println!("\n+ above {whose} usual level");
            }
            if let Some(out) = out {
                let m = best::montage(&picks, &file_cfg)?;
                std::fs::write(&out, serde_json::to_string_pretty(&m)?)?;
                println!(
                    "\nwrote a montage of {} clips from {} demos to {}. Record it with: cs2clip record {}",
                    picks.len(),
                    m.plans.len(),
                    out.display(),
                    out.display()
                );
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
            let store = AccountStore::open(&home);
            match action.unwrap_or(AccountCmd::Show) {
                AccountCmd::Show => show_account(&home, &store)?,
                AccountCmd::Login => login(&store)?,
                AccountCmd::Logout => logout(&store)?,
                AccountCmd::Signin => {
                    needs_account(&store)?;
                    bring_back(&store);
                    println!("Opening the Steam sign in page in your browser…");
                    let id = cs2_clipper::fetch::steam_login::sign_in(
                        &UreqHttp::default(),
                        &mut |url| cs2_clipper::fetch::steam_login::open_browser(url),
                        Duration::from_secs(300),
                    )?;
                    let mut a = store.load()?;
                    a.steamid = id.to_string();
                    store.save(&a)?;
                    println!("signed in as SteamID64 {id}");
                    send_changes(&store);
                }
                AccountCmd::Set {
                    steamid,
                    last_code,
                    demos,
                    watch,
                    no_prompt,
                } => {
                    let folders = demos.is_some() || watch.is_some();
                    if !folders || !no_prompt || steamid.is_some() || last_code.is_some() {
                        needs_account(&store)?;
                    }
                    bring_back(&store);
                    let mut a = store.load()?;
                    let path_text = |p: PathBuf| p.display().to_string();
                    if let Some(v) = steamid {
                        a.steamid = v;
                    }
                    if let Some(v) = last_code {
                        a.last_share_code = v;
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
                    store.save(&a)?;
                    println!("saved {}", Account::path(&home).display());
                    show_account(&home, &store)?;
                    send_changes(&store);
                }
            }
        }
        Cmd::Fetch {
            max,
            no_analyze,
            gc_file,
        } => {
            let home = cli.home.unwrap_or_else(app_dir);
            let store = AccountStore::open(&home);
            details_for_now(&store)?;
            bring_back(&store);
            let gc: Box<dyn MatchLookup> = match gc_file {
                Some(f) => Box::new(SavedReply(f)),
                None => Box::new(InAppGc::new()?),
            };
            let report = steam_once(&home, &store, &file_cfg, gc.as_ref(), max, !no_analyze)?;
            send_changes(&store);
            if report.problem.is_some() {
                return Ok(ExitCode::from(2));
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
            let store = AccountStore::open(&home);
            if steam_every.is_some() {
                details_for_now(&store)?;
            }
            watch(
                &home,
                &store,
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
        Cmd::Update { check } => return self_update(check),
        Cmd::GcRecent { out, accountid } => {
            cs2_clipper::fetch::steamgc::recent_in_this_process(accountid, &out)?;
        }
        Cmd::GcLookup {
            out,
            match_id,
            outcome_id,
            token,
        } => {
            let m = download::MatchInfo {
                match_id,
                outcome_id,
                token,
            };
            lookup_in_this_process(&m, &out)?;
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn self_update(check_only: bool) -> Result<ExitCode> {
    let http = UreqHttp::default();
    let current = update::current_version();
    match update::check(&http, update::repo_slug(), current) {
        update::Check::Newer(r) => {
            println!(
                "version {} is out (you have {current}): {}",
                r.version, r.page
            );
            if check_only {
                return Ok(ExitCode::SUCCESS);
            }
            if !update::can_install() {
                println!("download it from the page above");
                return Ok(ExitCode::SUCCESS);
            }
            let exe = update::update_running_program(&http, &r)?;
            println!("updated {} to {}", exe.display(), r.version);
        }
        update::Check::UpToDate => println!("{current} is the latest version"),
        update::Check::NoReleases => println!("no public release found"),
        update::Check::RateLimited => {
            println!("GitHub asked to wait; try again in an hour");
            return Ok(ExitCode::from(2));
        }
        update::Check::Failed(e) => bail!("checking for updates failed: {e}"),
    }
    Ok(ExitCode::SUCCESS)
}

fn finish_folder(dir: &Path, settings: &Settings) -> Result<()> {
    let made = finish_all(dir, &settings.finish, &mut |l| println!("{l}"))?;
    if made.is_empty() {
        println!("nothing to finish in {}", dir.display());
    } else {
        println!("made {} videos in {}", made.len(), dir.display());
    }
    Ok(())
}

fn log_line(line: &str) {
    println!("{line}");
}

fn steam_once(
    home: &Path,
    store: &AccountStore,
    settings: &Settings,
    gc: &dyn MatchLookup,
    max: usize,
    analyze: bool,
) -> Result<cs2_clipper::fetch::Report> {
    let http = UreqHttp::default();
    let mut log = log_line;
    check_steam(&mut Ctx {
        dir: home,
        store,
        http: &http,
        gc,
        settings,
        download: true,
        analyze,
        max_codes: max,
        pause: Duration::from_millis(1500),
        log: &mut log,
        on: &mut |_| {},
    })
}

#[allow(clippy::too_many_arguments)]
fn watch(
    home: &Path,
    store: &AccountStore,
    settings: &Settings,
    dir: Option<PathBuf>,
    every: Duration,
    existing: bool,
    steam_every: Option<Duration>,
    analyze: bool,
    once: bool,
) -> Result<()> {
    let account = store.load()?;
    let dir = dir.unwrap_or_else(|| account.watch_dir());
    let mut watcher = FolderWatcher::new(&dir, existing)?;
    let http = UreqHttp::default();
    let gc = InAppGc::new()?;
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
            if let Err(e) = steam_once(home, store, settings, &gc, 20, analyze) {
                eprintln!("Steam check failed: {e:#}");
            }
            send_changes(store);
            next_steam = Instant::now() + gap;
        }
        // Two looks, a moment apart, so a file has to stop growing first.
        for _ in 0..2 {
            for path in watcher.poll()? {
                let mut log = log_line;
                let mut ctx = Ctx {
                    dir: home,
                    store,
                    http: &http,
                    gc: &gc,
                    settings,
                    download: true,
                    analyze,
                    max_codes: 20,
                    pause: Duration::ZERO,
                    log: &mut log,
                    on: &mut |_| {},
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

fn show_account(home: &Path, store: &AccountStore) -> Result<()> {
    let a = store.load()?;
    let set = |s: &str| if s.is_empty() { "not set" } else { "set" };
    let or_none = |s: &str| {
        if s.is_empty() {
            "not set".to_string()
        } else {
            s.to_string()
        }
    };
    let who = match (store.mode(), store.session()) {
        (Mode::SignedIn, Some(s)) if !s.expired => s.email,
        (Mode::SignedIn, _) => "signed out, run `cs2clip account login`".into(),
        _ => "none".into(),
    };
    println!("CS Clipper account {who}");
    println!("account file       {}", Account::path(home).display());
    println!("Steam Web API key  {}", set(&a.steam_api_key));
    println!("SteamID64          {}", or_none(&a.steamid));
    println!("auth code          {}", set(&a.auth_code));
    println!("last share code    {}", or_none(&a.last_share_code));
    println!("demos folder       {}", a.demos_dir(home).display());
    println!("watched folder     {}", a.watch_dir().display());
    let missing = a.missing_for_steam();
    if !missing.is_empty() {
        println!("\nstill needed for `cs2clip fetch`: {}", missing.join(", "));
    }
    Ok(())
}

/// Without an account Steam details have nowhere to stay.
fn needs_account(store: &AccountStore) -> Result<()> {
    match store.mode() {
        Mode::SignedOut => bail!(
            r#"Steam details are only kept with an account. Run "cs2clip account login" first."#
        ),
        Mode::Undecided if store.load().is_ok() => eprintln!(
            r#"Open CS Clipper or run "cs2clip account login" to choose how your details are kept."#
        ),
        _ => {}
    }
    Ok(())
}

/// Steam details for this run: without an account they are asked for, and
/// forgotten when it ends.
fn details_for_now(store: &AccountStore) -> Result<()> {
    if store.mode() != Mode::SignedOut || !std::io::stdin().is_terminal() {
        return needs_account(store);
    }
    println!("Without an account your Steam details are only used for this run.");
    let mut a = store.load()?;
    prompt_account(&mut a)?;
    store.save(&a)
}

/// The account server, reached with `http`.
fn cloud(http: &UreqHttp) -> Cloud<'_> {
    Cloud {
        http,
        base: account_server(),
    }
}

/// Bring the account up to date. A server that cannot be reached is only
/// worth a warning: the changes are saved here and go next time.
fn send_changes(store: &AccountStore) {
    if store.mode() == Mode::SignedIn
        && let Err(e) = cloud_sync::sync(store, &cloud(&UreqHttp::default()))
    {
        eprintln!("Your account is not up to date: {e}");
    }
}

/// Get the account's details first when this PC has none of them, as after
/// deleting a broken file: what changes here would go over them.
fn bring_back(store: &AccountStore) {
    if store.session().is_some_and(|s| s.revision == 0) {
        send_changes(store);
    }
}

/// Ask for one line. None at the end of the input.
fn ask_line(label: &str) -> Result<Option<String>> {
    print!("{label} ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    let n = std::io::stdin().read_line(&mut line)?;
    Ok((n > 0).then(|| line.trim().to_string()))
}

/// Ask for something that cannot be left out.
fn ask_or_stop(label: &str) -> Result<String> {
    match ask_line(label)? {
        Some(v) if !v.is_empty() => Ok(v),
        _ => bail!("not signed in"),
    }
}

fn says_yes(answer: Option<String>) -> bool {
    answer.is_some_and(|a| matches!(a.to_lowercase().as_str(), "y" | "yes"))
}

fn login(store: &AccountStore) -> Result<()> {
    if let Some(s) = store.session().filter(|s| !s.expired) {
        println!("already signed in as {}", s.email);
        return Ok(());
    }
    // Found out now, not after a code was sent for nothing.
    store.load()?;
    let http = UreqHttp::default();
    let cloud = cloud(&http);
    println!(
        "We store your e-mail, and your Steam ID, match history code and clip settings \
         encrypted.\nPrivacy: https://csclipper.com/#privacy"
    );
    let email = ask_or_stop("E-mail:")?;
    let news = says_yes(ask_line("E-mail me about new versions? [y/N]")?);
    cloud.send_code(&email)?;
    println!("Sent to {email}.");
    let login = loop {
        let code = ask_or_stop("Code:")?;
        match cloud.login(&email, &code, news) {
            Ok(l) => break l,
            Err(e @ CloudError::WrongCode) => println!("{e}"),
            Err(e) => return Err(e.into()),
        }
    };
    let (token, email) = (login.token.clone(), login.email.clone());
    if let Err(e) = finish(store, login) {
        // Nobody will use this session.
        let _ = cloud.logout(&token);
        return Err(e);
    }
    println!("signed in as {email}");
    send_changes(store);
    Ok(())
}

fn finish(store: &AccountStore, login: Login) -> Result<()> {
    let AfterLogin::Choose(login) = cloud_sync::finish_login(store, login)? else {
        return Ok(());
    };
    let keep = loop {
        let label = "Keep the settings on this PC or in your account? [pc/account]";
        match ask_or_stop(label)?.to_lowercase().as_str() {
            "pc" => break Keep::ThisPc,
            "account" => break Keep::Account,
            _ => {}
        }
    };
    cloud_sync::choose(store, *login, keep)
}

fn logout(store: &AccountStore) -> Result<()> {
    if store.mode() != Mode::SignedIn {
        println!("not signed in");
        return Ok(());
    }
    let http = UreqHttp::default();
    let cloud = cloud(&http);
    let mut r = cloud_sync::sign_out(store, &cloud, false);
    if r == Err(SignOutError::Unsent) {
        println!("Your last changes are not in your account yet.");
        if !says_yes(ask_line("Sign out anyway? [y/N]")?) {
            bail!("still signed in");
        }
        r = cloud_sync::sign_out(store, &cloud, true);
    }
    match r {
        Ok(()) => println!("signed out"),
        Err(SignOutError::Other(e)) => bail!("{e}"),
        Err(SignOutError::Unsent) => bail!("still signed in"),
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
