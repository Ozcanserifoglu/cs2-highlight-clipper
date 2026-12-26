# CS Clipper

<https://csclipper.com>

Finds the moments worth clipping in a Counter-Strike 2 demo: clutches, multikills and good peeks. Each one gets a score from 0 to 100, all three kinds share one ranked list, and every moment is filmed from the killer's eyes, and from the victim's eyes too when the shot was good enough to watch twice.

It then turns them into videos. A demo is match data, not video, so the app opens it in CS2, records the screen while each view plays, and ffmpeg makes the finished videos: the full clip, killer and victim side by side, and a 9:16 cut for TikTok, Shorts and Reels with the player, the moment and its score written on it. Across all your matches it picks your best moments, marks the ones above your usual level, and joins them into a montage.

Everything runs on your own PC. Your demos and clips are never uploaded and there is no limit on clips. An account is optional: sign in with your e-mail and the app keeps your Steam details and settings; without one they are cleared when you close it.

It can also fetch the demos for you. Your last 8 Competitive and Premier matches are listed from Steam with their scores, you download the ones you want, and FACEIT demos are picked up from your Downloads folder once you press Watch Demo.

CS Clipper is written in Rust and ships as one Windows program, `cs2clip.exe`. Started with no command it opens the desktop app; started with a command (`cs2clip analyze match.dem`) it works on the command line. It also keeps itself up to date from the Releases page.

![CS Clipper with the public Mirage test demo open, players renamed to made-up names](docs/screenshot.png)

## What works today

| Part | State |
|---|---|
| Reading `.dem`, `.dem.gz`, `.dem.zst` and `.dem.bz2` | Works. Positions, view angles and the spotted mask match demoparser2 on 2986 samples with zero difference |
| Finding and scoring peeks | Works, covered by unit tests and one real demo |
| Clutches (1v1 to 1v5) and multikills | Works on the same tests and demo. Round winners come from the demo's `round_end` event |
| Desktop app | Works on Windows and Linux |
| Recording plan (ticks, POVs, CS2 console commands, ffmpeg) | Works. The console commands have recorded real matches in CS2 (December 2026) |
| Sending commands to CS2 (`-netconport`) | Works in today's CS2 (December 2026) |
| Recording the CS2 window (ffmpeg `gfxcapture`, fetched on first use) | Recording and sound work in the real game. Recording only the window is new and has not been tried there yet |
| Finished videos with ffmpeg (full, side by side, vertical, captions, watermark, montage) | Works on recordings from the real game. The tests run the real ffmpeg on generated video |
| Your best across matches, usual level, montage plan | Works, tested on the public demo |
| Downloading Valve demos | In 0.11.0 a real Steam client answered and a demo started downloading (December 2026). Scores and maps are read the way real replies in CS Demo Manager's tests are laid out, and have not been compared with a live one yet |
| Updates from inside the app | Written and tested with canned GitHub replies. The repository is public, so the app can see new releases |
| FACEIT | FACEIT has closed its download API. The app watches your Downloads folder and imports each demo you download from the match room |

## Download

Get it from <https://csclipper.com>, or from the [Releases page](https://github.com/Ozcanserifoglu/cs2-highlight-clipper/releases): download `cs2clip-<version>-windows-x64.exe` and run it. There is nothing else to download. The first time it runs from Downloads, a bar offers to install it: it copies itself to `%LOCALAPPDATA%\Programs\CS Clipper` and adds a desktop shortcut and a Start menu entry, if you leave those ticked. My matches has switches for both shortcuts later on.

The program is not signed yet, so Windows SmartScreen may say it comes from an unknown publisher the first time. [docs/signing.md](docs/signing.md) explains what signing would take and how the release workflow uses a certificate once there is one.

### Updates

When the app starts, it asks GitHub for the latest release, and **Check for updates** at the bottom of the sidebar asks again at any time. If there is a newer one, a bar at the top offers **Update**: the app downloads the new program, checks it against the `.sha256` file published with it, puts it in place of the old one and asks you to restart. From the command line, `cs2clip update` does the same and `cs2clip update --check` only reports. Builds made with `cargo build` (debug) never check, and setting `CS2CLIP_NO_UPDATE` turns the check off. If GitHub cannot be reached, or the repository is private, the app says nothing.

### Releasing

Bump `version` in `Cargo.toml`, then push a tag such as `v0.3.0`, or run the `release` workflow by hand from the Actions tab with that tag. The workflow refuses a tag that does not match `Cargo.toml`, which keeps the updater from offering the same version again and again.

## Build from source

You need Rust (<https://rustup.rs>). Then:

```
cargo build --release
```

This builds `target/release/cs2clip` (`cs2clip.exe` on Windows). To build the command line alone, without the app, add `--no-default-features`.

Every push runs CI on GitHub Actions. The Windows job also uploads the `.exe` as an artifact called `cs2clip-windows`.

## The app

Start `cs2clip` and drop a demo on the window, or press **Choose a demo file**. You can also pass a demo as the first argument, which lets you use the app as the "Open with" program for `.dem` files.

The left column lists the players with their kill count. Pick one to see only their moments. Under it, **Highlights** switches clutches, multikills and peeks on and off, with a count next to each. **Other kills** adds single kills that are none of the three.

The middle column ranks the moments, best first. Each card shows the score, badges such as `1v3 clutch`, `3K` or `peek`, the weapons, who died and the tags. Click a moment to see the details on the right: how a clutch went, the four parts of each kill's score, the movement and aim numbers, and the recording plan with a Copy button next to every block of commands.

Tick the moments you want (or press **Tick top 5**) and press **Save plan** to write a `plan.json`. That file has the same format as the one `cs2clip plan` writes, so `cs2clip record` can play it.

Set **Demo path on the PC that runs CS2** when you analyse a demo on one machine and record on another. The `playdemo` command uses that path.

## Recording the clips

A demo holds positions, aim and shots, not pictures. To get a video, the app opens the demo in CS2, jumps to each moment, switches to the right player and records the screen while it plays. You do not have to watch, but CS2 has to stay on screen while it records.

You do not set anything up in Steam. When you press **Record**, the app starts its own CS2 through Steam with `-insecure -netconport 2121` and closes it when the clips are done. `-insecure` turns VAC off for that session only; playing a demo does not need VAC, and the app never touches the game's memory or files. Nothing is added to your own launch options, so to play you start CS2 the normal way. Close CS2 before you press Record. The app refuses to record while another CS2 is open, even one with a console port, because that copy may have VAC on.

Fullscreen windowed is the safest display mode for CS2 while the app records.

There is nothing to install. The first time you record, the app downloads ffmpeg (about 200 MB, the static build from [BtbN/FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds)), checks it against the published checksum and keeps it in the app folder. **Check recording setup** in the Recording box on My matches does that ahead of time, without opening CS2. An ffmpeg you already have on PATH is used when it has the `ddagrab` grabber.

Then open a demo, tick moments and press **Record**. Progress shows in the status bar. When the last view is done, the videos are in the folder set under **Videos go to** (by default `%APPDATA%\cs2clip\clips`); **Open the videos folder** shows it in Explorer.

The app sends the demo once CS2's main menu is up, and jumps to the first moment only after CS2 says the demo has loaded. A jump during loading crashes CS2 with `CopyNewEntity: invalid class index`. Before each view it waits until CS2 reports the end of the jump, so a slow first start or a long jump does not cut a clip short. If CS2 does crash, the app stops and shows what CS2 said. Everything sent to CS2 and printed back is kept in `cs2-console.log` in the videos folder, with the app's own steps and their times in between.

A view in the last round stops 3 s before the demo runs out, because CS2 can end a demo a little early. It still shows at least 1 s after the kill. If the demo ends during a view anyway, the view stops there and the app opens the demo again for the next one. When CS2 cannot get to a moment, the app opens the demo once more, then gives up and says so. What it recorded up to then still becomes videos. A CS2 that does not close within 30 s after the last view is ended by the app, and only the one the app opened.

**My clips** in the sidebar lists every video the app has made, newest recording first, with a preview frame. Each recording run has its own folder named after the demo and the time (`match730_..._2026-12-21_22-54`). **Play** opens a video in your usual player, **Show in folder** selects it in Explorer, and **Delete clip** removes a moment's videos and raw views after a second press.

**Watch and cut** opens a video inside the app; when a clip has several videos (full, vertical, cuts) it asks which. Play and pause with the button or the space bar, and drag the position or click the bar under it to jump. Set the part to keep with **Start here** and **End here** at the playhead, or type the times, then **Save the cut**: the kept part is saved as a new video next to the clip (`<name>_trim.mp4`) and shows up on My clips as a cut. The original stays as it is. The preview has no sound; the cut keeps any sound the video has.

**Add text** in the editor's Text panel writes a title or caption on the video. Type the words, pick a colour, a font, what stands behind the letters (**Shadow**, **Outline**, **Box** or **Tag**) and a size (S to XL), and drag the words on the picture to place them, or use **Top**, **Middle** and **Bottom**. **Comes in** and **Leaves** set its animation and play it once over the picture when you pick one. Each text shows from the playhead for 3 seconds; **From here** and **To here** change that, or type the times. **Save with text** saves the kept part with the text burned in as `<name>_edit.mp4`, listed on My clips as Edited. The **Watermark** section under it puts a watermark on that copy. It starts switched off, since the clip may carry yours already.

**Overlay** in the sidebar sets what every finished video carries, with a preview on a frame of your newest clip. See [The caption, the watermark and the outro](#the-caption-the-watermark-and-the-outro).

**Cut the quiet time between kills** is on. A clutch can last 45 seconds with ten seconds of action in it, so the videos keep the 4 seconds before each kill and the 2 seconds after it, a little more at the start and the end, and leave out the rest. A gap shorter than 2 seconds stays in. If the clutch ends in another way than your last kill, with a defuse for example, that moment stays in as well. Turn it off in the Recording box to get the whole recording. On the command line it is `cut = false` under `[finish]`.

**Redo the videos** next to a recording on My clips makes its videos again from the raw views, with the settings as they are now. The raw views always hold the whole recording, so this also turns an older clip from cut to whole and back. It replaces the videos there; your cuts and edits stay. A recording made before version 0.13 can be cut as long as its demo and the `<name>.moments.json` next to it are still on this PC.

**On screen in clips** sets what CS2 draws over the game: **Kill feed only** (the default) hides the HUD and the X-ray outlines and keeps the crosshair and kill feed, **Nothing** hides those too, and **Full HUD** shows the whole HUD. The demo playback bar, the frame rate and network numbers and the TrueView line are off in all three. The app asks CS2 for your own values first and puts them back when the clips are done. The command line reads it from `hud = "kill_feed"`, `"hidden"` or `"full"` under `[capture]`.

From the command line:

```
cs2clip plan match.dem -p YourName -n 5 -o plan.json
cs2clip record plan.json
```

The recordings and videos go to a `clips` folder next to the plan, or to `--out`.

For each moment you get:

| File | What it is |
|---|---|
| `<moment>.mp4` | 1920x1080, the killer's view and then each victim's |
| `<moment>_side_by_side.mp4` | Killer left, victim right, lined up by tick so both show the same instant. With several kills the right side changes to the next victim; for a kill without a victim's view the killer gets the whole picture. Each view fills the width of its half and nothing of the game is cut off; a blurred copy of it fills what is left above and below |
| `<moment>_vertical.mp4` | 1080x1920. Killer on top and victim below, or the killer's view over a blurred copy of itself when there is no victim |

### The caption, the watermark and the outro

Each video carries a caption with the player, the moment and the score. The **Overlay** page changes it:

- Four looks. **Slice** puts the score and the name on slanted panels, **Punch** writes the moment in poster letters, **Bar** is a strip across the picture that fills as the clip plays, and **Clean** is words alone. **Off** leaves the caption out.
- Colour, size and position. **Automatic** finds a free spot in each video: a corner of the game picture, over the views side by side, between them in the vertical cut. It finds the black bars of a 4:3 game and stays inside the picture.
- How long it stays: the first 4 seconds, or the whole clip.
- Eight animations (Fade, Slide, Wipe, Cut, Pop, Rise, Type, Glitch) at three speeds, or none.
- A label when the video shows the victim's view.
- A watermark: your text, your image or the CS Clipper logo, with its own position, size, opacity and animation. It can stand still, catch the light now and then, breathe, or change corners. It is off until you pick one, and it moves out of the caption's way.

Each video ends with an outro of about two seconds. Two dark panels close over the last half second of the game while the sound fades out, and the CS Clipper logo comes together on them. A montage gets one, at its end. Switch it off under **Outro** on the same page.

The app draws all of it itself, and ffmpeg lays it over the game, so the preview and the finished video match. The fonts are Finlandica Headline and Sofia Sans Condensed, which have Turkish and Cyrillic letters; a name in another script takes those letters from a Windows font.

For the command line, or to start from other defaults, the same settings go under `[finish]` in `clipper.toml`. What you pick on the Overlay page wins in the app.

```toml
[finish]
formats = ["sequence", "vertical"]
caption = true                      # false: no caption
cut = true                          # false: keep the quiet time between kills
font = "C:/Windows/Fonts/segoeuib.ttf"  # instead of the app's fonts
crf = 18

[finish.overlay]
look = "punch"          # slice, punch, bar, clean, off
accent = [239, 122, 69]
stay = "whole"          # intro, whole
motion = "glitch"       # none, fade, slide, wipe, cut, pop, rise, type, glitch
speed = "fast"          # slow, normal, fast
score = false
outro = true            # false: end with the game

[finish.overlay.watermark]
picture = "text"        # off, text, image, logo
text = "@yourname"
place = "top_right"
opacity = 70            # percent
idle = "shine"          # still, shine, breathe, corners
```

Only the CS2 window is recorded, so Windows notifications and programs in front of the game stay out of the clip. If Windows does not hand over that window, which can happen in exclusive fullscreen, the app records the whole screen and says so. Set CS2 to fullscreen windowed if you see that message.

Steam draws friends' messages into the game's own picture, so the app keeps the Steam overlay of the CS2 it opened closed while it records. The overlay is a separate program. Steam starts it again a few seconds after it closes, and the app then closes it again, until the last view is recorded. Frame rate counters from AMD, NVIDIA or MSI Afterburner can also be drawn into the game, and the app can't remove those. Turn the counter off while you record; AMD's shortcut is Ctrl+Shift+O.

The capture settings live under `[capture]`. `window = false` records the whole screen, `monitor = 1` picks another monitor for that, and `input` can be set to other ffmpeg input arguments (for example `["-f", "gdigrab", "-framerate", "60", "-i", "desktop"]` for an ffmpeg without `ddagrab`).

Clips have CS2's own sound. The app asks Windows for what CS2 plays and nothing else, so Discord, music and other programs stay out of the clip. This needs Windows 10 version 2004 or later. Side by side and vertical videos use the killer's sound. If the sound can't be recorded, or CS2 played none, the clip is made without it and the app says why.

With `--manual`, `cs2clip record` does not record the screen. It prints when to start and stop your own recorder and the file name to save each recording under. Put the files in the clips folder and run `cs2clip finish <folder>` to make the videos. `finish` also redoes the videos after you change the settings, without recording again.

## Clips while you are away

Switch on **Make clips by itself while I'm away** in the Recording box. After 10 minutes without mouse or keyboard input, and only while CS2 is closed, the app makes clips of new matches, whose demos then download by themselves after a check: up to three moments per match that score 65 or more, in every format, joined into one video per match. Each match gets a folder of its own in the videos folder. As soon as you touch the PC it stops before the next view and closes CS2; the match is tried again the next time you are away. CS Clipper has to stay open for this. The numbers live under `[auto]` in `clipper.toml`.

## Your best across matches

Each analysed match keeps its moments next to the demo, so the app can rank all of them together. The **Your best** card on the My matches screen lists your top five and marks with a `+` the ones above your usual level, which is the score three in four of your moments stay under. It needs at least eight moments to say what usual is. **Record a montage** opens those moments in CS2, records them and joins them into one video, best one last, in both the wide and the vertical format.

From the command line:

```
cs2clip best                       # your 10 best moments so far
cs2clip best --days 30 -k clutch   # best clutches of the last month
cs2clip best -n 8 -o montage.json  # a montage plan
cs2clip record montage.json        # record it; montage.mp4 and montage_vertical.mp4 come out
```

## Downloading your matches

Valve keeps matchmaking and Premier demos for about a month. To get them in the app, open **My matches**:

1. Press **Sign in through Steam**. Steam's own sign in page opens in your browser, and the app learns your SteamID64 from it. It never sees your password. (`cs2clip account signin` does the same from the command line.)
2. Paste your match history authentication code. Make it on Steam Support: pick Counter-Strike 2, then the match history option, and create the code. You can revoke it on the same page at any time.

That is all. The share code field (`CSGO-xxxxx-...`, on the same Steam Support page) can stay empty.

To do this only once, press **Keep them with your e-mail** below the form and type the code that arrives. There is no password. Without an account the app forgets your Steam details and settings when you close it.

Release builds ask Steam through a small CS Clipper server that holds the Steam Web API key, so you need none of your own. The server passes your SteamID, match history code and last share code to Steam and keeps nothing; its code is in [relay/](relay/). If you build it yourself, `CS2CLIP_STEAM_RELAY` points it at another server.

Then press **Check for new matches**. The matches Steam keeps for you appear at once, with the map, the date, the score and your kills, deaths and assists. That is the last 8 at most, and only those from the last 30 days.

A demo is a big file, so none comes down unasked. Press the download button on a match, and the app asks Valve's Game Coordinator for the demo link, downloads and unpacks the demo, and ranks its moments; the row shows how far it is. You can press several, they download one after the other. **Open** then shows your moments. The demos land in a `demos` folder next to `account.toml` unless you pick another one.

With **Make clips by itself while I'm away** switched on, matches you played since the last check download without a press. Older ones never do. On the command line `cs2clip fetch` downloads every new match right away, and starts with your newest one.

Steam has to be open and signed in on the same PC, because the Game Coordinator only answers a running Steam client. The app talks to it the way CS2 does, through Valve's Steamworks library, which is built into the program. For the few seconds that takes, Steam shows you as playing Counter-Strike 2. You do not give the app your Steam password, and it needs no second Steam account.

For matches further back than the last 8 there are two ways. Paste the share code of an older match of yours into **Last share code**, and the check lists what you played after it, up to 30 days back. Or press **Open my match history on Steam**, download a replay there while Valve still has it, and let the watched folder (below) pick it up.

If Valve's Game Coordinator does not answer, close CS2 if it is open on your account, here or on another PC, and check again. The app writes each step to `steam/recent.log` and `steam/lookup.log` in its folder, without your SteamID or codes.

A match played a few minutes ago may not have a demo link yet. It stays in the list with a note; press the download button again later. After 31 days it shows as expired.

### FACEIT and other sites

FACEIT has closed its download API to new apps, so the app cannot fetch FACEIT demos by itself. Switch on **Pick up new demos from the watched folder** in the app (or run `cs2clip watch`), then press Watch Demo in the FACEIT match room. When the download finishes, the demo is unpacked into your demos folder, analysed, and listed under My matches. Any site works the same way, as long as the file is a `.dem`, `.dem.gz`, `.dem.zst` or `.dem.bz2`.

Demos that were already in the folder are left alone. **Import demos already there** (or `cs2clip watch --existing --once`) takes them too.

### Where things are kept

`account.toml` and `library.json` live in the app folder: `%APPDATA%\cs2clip` on Windows, `~/Library/Application Support/cs2clip` on macOS, `~/.config/cs2clip` on Linux. Set `CS2CLIP_HOME`, or pass `--home` to `cs2clip`, to use another folder.

| | Without an account | Signed in with your e-mail |
|---|---|---|
| Demos, clips, the match list, your folders | on this PC | on this PC |
| SteamID, match history code, last share code, HUD, cut and overlay settings | cleared when the app closes | in `account.toml`, and encrypted in your account |
| API key, console address, the watermark picture's place, **Make clips by itself** | cleared when the app closes | in `account.toml` on this PC only |

`session.toml` keeps you signed in. Treat it and `account.toml` like a password: do not share them or commit them anywhere. On Linux and macOS only your user can read them. The app never prints the key or the code, and they are taken out of error messages.

Another PC gets your settings when you sign in there, and changes made offline are sent the next time the server can be reached. **Sign out** clears your details from this PC and **Delete account** removes everything the server has. The server's code and what it stores are in [account/](account/README.md); `CS2CLIP_ACCOUNT_SERVER` points the app at another one. The app only talks to it once you sign in.

Each analysed demo gets a `<name>.moments.json` next to it with the full ranked list. **Open** in the app shows it with you already picked, when the app knows your SteamID.

## The command line

```
cs2clip players match.dem                         # players and their slots
cs2clip analyze match.dem -p YourName -n 10       # your 10 best moments
cs2clip analyze match.dem -k clutch,multikill     # only clutches and multikills
cs2clip analyze match.dem --all --json out.json   # every gun kill, also as JSON
cs2clip plan match.dem -p YourName -n 5 -o plan.json --demo-path-on-pc "C:\demos\match.dem"
cs2clip record plan.json --dry-run                # print what would go to CS2
cs2clip record plan.json                          # play the moments in CS2, record, make the videos
cs2clip finish clips                              # make the videos again from the recordings
cs2clip best -n 10 -o montage.json                # best moments across matches, as a montage plan
cs2clip sharecode CSGO-xxxxx-xxxxx-xxxxx-xxxxx-xxxxx
cs2clip account login                             # sign in with your e-mail, so your details are kept
cs2clip account logout                            # sign out and clear them from this PC
cs2clip account set                               # Steam details for downloads (asks for each)
cs2clip account                                   # what is set, secrets hidden
cs2clip fetch                                     # download and analyse new Valve matches
cs2clip watch                                     # import demos that land in Downloads
cs2clip watch --steam-every 15                    # same, and check Steam every 15 minutes
cs2clip library                                   # everything fetched or imported so far
cs2clip config > clipper.toml                     # default settings, ready to edit
cs2clip --config clipper.toml analyze match.dem
```

`-p` takes a SteamID64 or any part of a player name. `-k` (or `--kind`) takes `clutch`, `multikill`, `peek` and `kill`, comma separated, on both `analyze` and `plan`.

Output on the public Mirage test demo, trimmed, with the players renamed to made-up names:

```
map de_mirage | 64 kills | 24 moments found
3 clutches, 3 multikills, 23 peeks

#1  score  93.3  round 7   blinkr  [peek]  ticks 41437-41824 (6.0s)
     -> Quillon with ak47 | peak 215 u/s, shot at 0 u/s, stop 63ms | react 297ms | aim off 0.1° | 1 shot(s) | [wide swing, counter-strafe, one-tap, pre-aim]
        move 1.00 react 0.73 aim 1.00 finish 1.00 = 93.3  (good shot: victim POV)
     record POVs: blinkr (Killer, 6.0s), Quillon (Victim, 5.0s)

#18 score  60.0  round 5   fennek  [1v1 clutch · peek]  ticks 30651-31325 (10.5s)
     1v1 clutch from tick 30843, 1 kill while alone
     -> Kestrel with m4a1_silencer | ... | [peek, counter-strafe, pre-aim]
     record POVs: fennek (Killer, 10.5s)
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

The clip runs from just before the last teammate died to the end of the round, or to the clutching player's death. Clutches longer than 45 s (`clutch_max_s`) start closer to the first fight. No clip runs on for more than 45 s after its last kill, and none is longer than 2 minutes (`clip_max_s`).

Some Valve demos have no event for the end of a round. The app then reads the end from the game's own state in the demo, which has it on the same tick. Matches that an older version analysed are read again by themselves the first time you open the new one.

## The victim's view

Every moment is recorded from the killer's eyes. The victim's eyes are added only for good shots: a kill with a score of 70 or more (`victim_pov_min_score`), or one tagged `one-tap`, `flick` or `noscope` (`victim_pov_tags`). At most three victims per moment get one (`max_victim_povs`), and each victim clip covers only their own fight, from just before it to a second after they die. A spray that finishes someone off gets no victim view, unless it comes more than 6 seconds before or after every good shot in the clip. That part of the video would have nobody beside the killer.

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

## Console commands

The plan holds, for each moment, the tick to jump to, whose eyes to watch, how long to record and the console commands. The defaults are `playdemo`, `demo_gototick`, `spec_mode`, `spec_player`, `demo_resume` and `demo_pause`, and the `[record]` section of `clipper.toml` can replace any of them. The defaults worked in CS2 in December 2026. If a CS2 update changes a command, you can replace it there without waiting for a new version.

## Where demos come from

[docs/demo-sources.md](docs/demo-sources.md) covers each source, what it needs and what can be automated, with links.

## Other tools

[docs/competitors.md](docs/competitors.md) compares this app with Allstar, Leetify, Scope.gg, Medal, clipforge and others: what each costs, what players complain about, and why the three features above were built first.

## Tests

```
cargo test                       # unit tests on hand built timelines, and the app's UI tests
sh scripts/fetch-test-demo.sh    # 60 MB public Mirage demo (from the demoparser project, MIT)
cargo test                       # now also runs the end to end test on that demo
python scripts/validate_against_demoparser2.py demos/test_demo.dem   # compare the parser with demoparser2
```

The UI tests click through the app via its accessibility tree, so they need no screen or GPU. The download tests serve canned Steam and Game Coordinator replies, so they need no network and no Steam account. Demo files are in `.gitignore` and never go into the repository.

CI (`.github/workflows/ci.yml`) runs rustfmt, clippy with warnings as errors and every test on Linux with the Mirage demo cached, checks that the command line tool builds without the app, and builds and tests on Windows.

## Not checked yet

- A real run of the download flow. The Game Coordinator exchange and every step after it are tested on canned replies, but no real Steam client has answered yet. Neither has a run while CS2 is open.
- The update inside the app from one published release to the next. The tests cover it with canned GitHub replies.
- The demo link format and its host. The app accepts any `http` or `https` link that Valve's reply carries.
- Recording only the CS2 window in the real game. The recordings made there so far, with the views and the sound right, took the whole screen. Whether `gfxcapture` gets the window in every window mode is open too.
- Going on after a demo has run out. In a real recording CS2 went back to its main menu at the end of the demo. Opening the demo again from there has been tried on a stand-in only.
- Whether 2 s after `demo_gototick` is enough for the picture to settle before recording starts.
- How far the `spotted` flag lags behind real sight. The 120 ms floor is a guess from one demo.
- The app on macOS.
- The score weights, which have seen a single demo.
- Clutch and multikill thresholds. The test demo has one won clutch (a 1v1), two lost ones and three 2Ks, so the 1v3 to 1v5 scores and anything above a 2K have only been tested on made up rounds.

## Layout

```
src/parse.rs      demo to Timeline (source2-demo)
src/model.rs      Timeline: players, tick samples, kills, shots, rounds
src/detect/       peeks, multikills and clutches, and their scores; reads only the Timeline, tested on fake data
src/plan.rs       moments to recording plan, console commands, ffmpeg
src/record.rs     drives CS2 through a plan
src/sound.rs      records what CS2 plays (WASAPI process loopback)
src/capture.rs    records the CS2 window with ffmpeg
src/tools.rs      finds ffmpeg, or fetches it on Windows
src/cs2.rs        opens CS2 for a recording and closes it after
src/auto.rs       clips while the player is away
relay/            Cloudflare worker that asks Steam with one shared API key
account/          Cloudflare worker for signing in by e-mail and keeping settings
src/finish.rs     ffmpeg: full, side by side, vertical, captions, montage
src/best.rs       best moments across the library, usual level, montage plan
src/download.rs   share codes and Steam Web API replies
src/fetch/        account.toml, library.json, Steam scan, Game Coordinator, download, unpacking, folder watch
src/fetch/store.rs  what is kept: in memory without an account, on disk with one
src/fetch/cloud.rs  the account server's client; cloud_sync.rs keeps both sides in step
vendor/steam/     Valve's steam_api64.dll, built into the Windows program
src/config.rs     clipper.toml
src/main.rs       starts the app or the command line
src/cli.rs        the command line
src/gui/          the desktop app (egui)
src/update.rs     updates from GitHub Releases
docs/             demo sources, other tools, screenshot
packaging/        release notes for GitHub Releases
```

## License

CS Clipper is under the [MIT license](LICENSE). Two bundled parts are not, and keep their own terms:

- The fonts Finlandica Headline and Sofia Sans Condensed are under the SIL Open Font License. The license texts are next to them: [Finlandica Headline](assets/fonts/FinlandicaHeadline-OFL.txt) and [Sofia Sans Condensed](assets/fonts/SofiaSansCondensed-OFL.txt). The website uses Finlandica Headline too.
- `vendor/steam/steam_api64.dll` is Valve's Steamworks library. It is closed source, belongs to Valve and comes under the terms of the Steamworks SDK.

The Rust libraries listed in `Cargo.toml` and ffmpeg, which the app downloads by itself, also have licenses of their own.
