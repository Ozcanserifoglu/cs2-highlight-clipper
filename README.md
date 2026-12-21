# cs2-highlight-clipper

Finds the moments worth clipping in a Counter-Strike 2 demo: clutches, multikills and good peeks. Each one gets a score from 0 to 100, all three kinds share one ranked list, and every moment comes with a recording plan. The plan films it from the killer's eyes, and from the victim's eyes too when the shot was good enough to watch twice.

It is written in Rust and ships as two programs: `cs2clip-gui`, a desktop app, and `cs2clip`, a command line tool. Both read the same demos and the same settings file.

![cs2clip-gui with the public Mirage test demo open](docs/screenshot.png)

## What works today

| Part | State |
|---|---|
| Reading `.dem`, `.dem.gz` and `.dem.bz2` | Works. Positions, view angles and the spotted mask match demoparser2 on 2986 samples with zero difference |
| Finding and scoring peeks | Works, covered by unit tests and one real demo |
| Clutches (1v1 to 1v5) and multikills | Works on the same tests and demo. Round winners come from the demo's `round_end` event |
| Desktop app | Works on Linux. Builds on Windows in CI; nobody has clicked through it there yet |
| Recording plan (ticks, POVs, CS2 console commands, ffmpeg) | Works. The console commands have not been tried in the game |
| Sending commands to CS2 (`-netconport`) | Draft |
| OBS control | Not written. Start and stop recording by hand or with a hotkey |
| Downloading Valve demos | Share codes decode. The Steam Web API and Game Coordinator steps are still to do |
| FACEIT | FACEIT has closed its download API. Download demos from the match room and open them |

## Install

You need Rust (<https://rustup.rs>). Then:

```
cargo build --release
```

This builds both programs into `target/release/`: `cs2clip-gui` and `cs2clip` (`.exe` on Windows). To build only the command line tool, add `--no-default-features`.

Every push runs CI on GitHub Actions. The Windows job uploads both `.exe` files as an artifact called `cs2clip-windows`, so on Windows you can download them from the run page instead of building.

## The app

Start `cs2clip-gui` and drop a demo on the window, or press **Choose a demo file**. You can also pass a demo as the first argument, which lets you use the app as the "Open with" program for `.dem` files.

The left column lists the players with their kill count. Pick one to see only their moments. Under it, **Highlights** switches clutches, multikills and peeks on and off, with a count next to each. **Other kills** adds single kills that are none of the three.

The middle column ranks the moments, best first. Each card shows the score, badges such as `1v3 clutch`, `3K` or `peek`, the weapons, who died and the tags. Click a moment to see the details on the right: how a clutch went, the four parts of each kill's score, the movement and aim numbers, and the recording plan with a Copy button next to every block of commands.

Tick the moments you want (or press **Tick top 5**) and press **Save plan** to write a `plan.json`. That file has the same format as the one `cs2clip plan` writes, so `cs2clip record` can play it.

Set **Demo path on the PC that runs CS2** when you analyse a demo on one machine and record on another. The `playdemo` command uses that path.

## The command line

```
cs2clip players match.dem                         # players and their slots
cs2clip analyze match.dem -p YourName -n 10       # your 10 best moments
cs2clip analyze match.dem -k clutch,multikill     # only clutches and multikills
cs2clip analyze match.dem --all --json out.json   # every gun kill, also as JSON
cs2clip plan match.dem -p YourName -n 5 -o plan.json --demo-path-on-pc "C:\demos\match.dem"
cs2clip record plan.json --dry-run                # print what would go to CS2
cs2clip sharecode CSGO-xxxxx-xxxxx-xxxxx-xxxxx-xxxxx
cs2clip config > clipper.toml                     # default settings, ready to edit
cs2clip --config clipper.toml analyze match.dem
```

`-p` takes a SteamID64 or any part of a player name. `-k` (or `--kind`) takes `clutch`, `multikill`, `peek` and `kill`, comma separated, on both `analyze` and `plan`.

Output on the public Mirage test demo, trimmed:

```
map de_mirage | 64 kills | 24 moments found
3 clutches, 3 multikills, 23 peeks

#1  score  93.3  round 7   NIGHTSOUL  [peek]  ticks 41437-41824 (6.0s)
     -> povergo with ak47 | peak 215 u/s, shot at 0 u/s, stop 63ms | react 297ms | aim off 0.1° | 1 shot(s) | [wide swing, counter-strafe, one-tap, pre-aim]
        move 1.00 react 0.73 aim 1.00 finish 1.00 = 93.3  (good shot: victim POV)
     record POVs: NIGHTSOUL (Killer, 6.0s), povergo (Victim, 5.0s)

#18 score  60.0  round 5   Dog  [1v1 clutch · peek]  ticks 30651-31325 (10.5s)
     1v1 clutch from tick 30843, 1 kill while alone
     -> 123 with m4a1_silencer | ... | [peek, counter-strafe, pre-aim]
     record POVs: Dog (Killer, 10.5s)
```

## How a peek is scored

The detector looks at each gun kill from the killer's side. It finds the burst of shots that ended in the kill, counting only shots after the killer's previous kill. It finds the moment the two players first saw each other, from the game's `spotted` flags, which the server uses for the radar. It measures how the killer moved in the 0.75 s before the first shot: top speed, speed at the shot, and how long it took to slow from full speed to accurate speed (the counter strafe). And it measures the crosshair: how far it was from the victim's head when they appeared, and how far it moved before the shot.

That gives four parts, each from 0 to 1:

1. Movement: a fast swing that stops in time to shoot accurately.
2. Reaction: time from first sight to the shot. 150 ms scores full marks and 700 ms scores nothing.
3. Aim: crosshair placement, or a fast flick when the placement was off.
4. Finish: a one tap headshot scores highest, a spray to the body lowest.

The weighted sum is the score out of 100.

A kill counts as a peek when the killer reached at least 140 u/s, moved at least 24 units and was close to accurate speed when firing. Kills from holding an angle are hidden unless you ask for them (`--all`, or **Other kills** in the app).

The `spotted` flag lags behind real line of sight. Measured reactions under 120 ms come from that lag, not from the player, so they score as unknown (0.5) and get no `fast reaction` tag. The app shows them as "too fast to trust".

Tags: `peek`, `wide swing`, `counter-strafe`, `one-tap`, `headshot`, `pre-aim`, `flick`, `fast reaction`, `pre-fire`, `wallbang`, `through smoke`, `noscope`, `blind`.

All thresholds and weights live in `clipper.toml`. They were tuned on one demo, so expect to adjust them after watching your own clips.

## Multikills

Kills by the same player in the same round, each less than 4 s after the one before, form one moment. Two kills make it a multikill (`2K`, `3K`, `4K`, and `ace` for five). Knife, grenade, fire and zeus kills count toward it, though only gun kills can be peeks.

A multikill scores its best kill plus 10 points for each extra kill. That bonus shrinks to 60% when the kills are spread out and stays whole when they come 1.5 s apart or faster. A player who gets three kills across a whole round, a minute apart, does not get a multikill; raise `multikill_gap_s` if you want those.

## Clutches

When freeze time ends, the detector notes who is alive on each side. From the kills, and from the last tick each player was seen alive (for deaths with no killer, such as falls or the bomb), it follows how many are left. The moment a side is down to one player while the enemy still has someone alive, that player is in a clutch: 1v1 up to 1v5, counting the enemies alive at that tick.

The round winner decides whether the clutch was won. The app lists:

- every won clutch where the player got at least one kill (`clutch_min_kills`)
- lost clutches with at least two kills (`clutch_lost_min_kills`, 0 hides them)

A won 1v1 starts at 60 and a won 1v5 at 100 (`clutch_scores`). A lost clutch gets 60% of that. A quarter of the final score comes from the best kill of the clutch, so a 1v2 won with a clean one tap ranks above a 1v2 won with a spray. The kills a player makes while alone belong to the clutch moment and are not listed again on their own. A clutch can still carry the `peek` and `2K` badges.

The clip runs from just before the last teammate died to the end of the round, or to the clutching player's death. Clutches longer than 45 s (`clutch_max_s`) start closer to the first fight.

## The victim's view

Every moment is recorded from the killer's eyes. The victim's eyes are added only for good shots: a kill with a score of 70 or more (`victim_pov_min_score`), or one tagged `one-tap`, `flick` or `noscope` (`victim_pov_tags`). At most three victims per moment get one (`max_victim_povs`), and each victim clip covers only their own fight, from just before it to a second after they die. A spray that finishes someone off gets no victim view.

## Settings

`cs2clip config` prints every setting with its default. The app loads `clipper.toml` from its own folder or the working folder on start, and **Load clipper.toml** picks another file. A file only needs the values you change:

```toml
min_peek_speed = 180.0
reaction_floor_ms = 100.0

[weights]
aim = 0.3

[record]
settle_s = 2.0
```

## Recording (draft)

For each moment the plan gives the tick to jump to, whose eyes to watch, how long to record, the console commands, and ffmpeg commands. When a victim view is planned, one ffmpeg command puts the killer and the first victim side by side. The other plays all the views one after another.

`cs2clip record` sends those commands over TCP when CS2 runs with the launch option `-netconport 2121`. This has not been tried against the current game. The default commands are `playdemo`, `demo_gototick`, `spec_mode`, `spec_player`, `demo_resume` and `demo_pause`, and the `[record]` section of `clipper.toml` can replace any of them.

## Getting demos

[docs/demo-sources.md](docs/demo-sources.md) covers where demos come from, what each source needs and what can be automated.

## Tests

```
cargo test                       # unit tests on hand built timelines, and the app's UI tests
sh scripts/fetch-test-demo.sh    # 60 MB public Mirage demo (from the demoparser project, MIT)
cargo test                       # now also runs the end to end test on that demo
python scripts/validate_against_demoparser2.py demos/test_demo.dem   # compare the parser with demoparser2
```

The UI tests click through the app via its accessibility tree, so they need no screen or GPU. Demo files are in `.gitignore` and never go into the repository.

CI (`.github/workflows/ci.yml`) runs rustfmt, clippy with warnings as errors and every test on Linux with the Mirage demo cached, checks that the command line tool builds without the app, and builds and tests on Windows.

## Not checked yet

- Whether `spec_player` and `-netconport` still work in today's CS2.
- How far the `spotted` flag lags behind real sight. The 120 ms floor is a guess from one demo.
- The app on Windows and macOS. It builds on Windows in CI, but nobody has used it there.
- The score weights, which have seen a single demo.
- Clutch and multikill thresholds. The test demo has one won clutch (a 1v1), two lost ones and three 2Ks, so the 1v3 to 1v5 scores and anything above a 2K have only been tested on made up rounds.

## Layout

```
src/parse.rs      demo to Timeline (source2-demo)
src/model.rs      Timeline: players, tick samples, kills, shots, rounds
src/detect/       peeks, multikills and clutches, and their scores; reads only the Timeline, tested on fake data
src/plan.rs       moments to recording plan, console commands, ffmpeg
src/record.rs     sends commands to the CS2 console (draft)
src/download.rs   share codes, Steam Web API replies, demo folder (draft)
src/config.rs     clipper.toml
src/main.rs       cs2clip
src/gui/          cs2clip-gui (egui)
docs/             demo sources, screenshot
```
