# Other CS2 clip tools, and what they leave out

Checked in December 2026. Prices and limits move, so read the source before quoting any of them.

There are three kinds of tool. Cloud services read your match data on their servers and send you a clip later. Live recorders run next to the game and save the last few seconds when something happens. Demo tools open a demo you already have and leave most of the work to you.

## Cloud services

| Tool | What it does | Price | What players run into |
|---|---|---|---|
| [Allstar](https://allstar.gg/upgrade) | Makes clips from your matches on its servers, with an editor, montages, enemy POV and a mobile app | Free tier is 5 clips a month at 720p30, 10 stored; Pro is $2.12 a month on the yearly plan during its Christmas 2026 sale, Unlimited $9.56 | Clips take about 30 minutes ([FAQ](https://help.allstar.gg/hc/en-us/articles/17552790931735-CS2-FAQ)); its [match history FAQ](https://help.allstar.gg/hc/en-us/articles/17179323907351-Match-History-FAQ) lists Competitive and FACEIT; downloads and no watermark are in the paid plans |
| [Leetify](https://leetify.com) | Stats site; asks for a clip when a play beats your own average highlight score | Automatic highlights are part of Pro ([blog](https://leetify.com/blog/improved-highlight-selection)) | The score behind a clip is not shown; no clips without paying |
| [Scope.gg](https://scope.gg/guides/scope_clips_en) | Clips of kills, deaths and mistakes, 1080p60 downloads | Free: one clip, then one "best clip" a week; everything else needs a subscription | You must link Steam or FACEIT; a [review](https://nz.trustpilot.com/review/scope.gg?page=2) says old clips became a problem after the subscription ended |
| [Demo Slap](https://demo-slap.net/) | Web service that films Premier, Competitive, Wingman, FACEIT and uploaded demos, with montages and a coaching video that shows both views | 17 free credits a day during its beta, 1 to read a match and 5 per clip; 100 credits for €2.99 | Steam sign in or an upload; clips are deleted after 90 days |
| [Rankacy Highlights API](https://highlights-api.rankacy.com/) | Upload a `.dem`, get an `.mp4` back, 720p to 4K | Paid credits | Built for platforms, not players |

What they share: your demos and your account go to someone else's server, a free user gets a handful of clips, and you wait for the render.

## Live recorders

| Tool | What it does | Price | What players run into |
|---|---|---|---|
| [Medal](https://medal.tv/developer/counter-strike-2) | Records in the background, saves kills, aces and clutches, editor and social feed | Free, Premium adds cloud storage | Records only what was on your screen |
| [Outplayed](https://medal.tv/compare/medal-vs-outplayed) | Overwolf app with event based capture and a match timeline | Free with ads, paid tier | Needs Overwolf too; free uploads are deleted after 3 months; Overwolf's own [support page](https://support.overwolf.com/support/solutions/articles/9000184425-performance-issues-fps-cpu-memory-) says capture uses RAM, CPU and GPU and can cause FPS drops |
| SteelSeries GG Moments | Auto clips for 3K rounds, headshots and knife kills ([Insider Gaming](https://insider-gaming.com/best-clipping-software-for-creating-cs2-highlights/)) | Free with the SteelSeries app | Simple triggers, no sense of how good the shot was |
| Steam Game Recording | Keeps the last two hours, trim and export | Free | Manual: you find the moment yourself |
| [DOR](https://clip.dor.gg/en/blog/best-cs2-clipping-software) | Records kills and best moments while you play | Free | Same limits as any live recorder |
| [Eklipse](https://eklipse.gg/use-case/counter-strike-2-highlights) | Finds moments in stream recordings with AI, not in demos | Paid; the free clipping plan [ended in June 2026](https://blog.eklipse.gg/eklipse-news-and-guide/is-eklipse-free-pricing-and-features-explained.html) | [Reviews](https://www.trustpilot.com/review/eklipse.gg?page=2) say it cuts random clips and misses kills |

A live recorder costs frames while you play, and it can only film your own screen. A great shot from your teammate, or the view from the player you killed, is gone.

## Demo tools

| Tool | What it does | Price | What players run into |
|---|---|---|---|
| [CS Demo Manager](https://github.com/akiver/cs-demo-manager) | Demo library, stats and video export | Free, open source | You pick the moments by hand |
| [FragLight](https://github.com/BeanDx/FragLight), and [clipforge](https://github.com/BeanDx/clipforge) by the same author | Scores and tags the rounds of every player in a demo, films them through HLAE with sound, victim replay, slow motion and effects | Free | The closest thing to this app, and ahead of it on sound and effects. No Workshop maps |
| HLAE and frag movie editors | Full camera control for frag movies | Free, or paid editors on Fiverr | Hours of manual work per video |
| [EZClips](https://github.com/corp14x3/EZClips) | Finds kill feed icons in a video you already recorded | Free | Needs a recording first; image matching, no game data |

## Where cs2clip stands

It works from the demo, so it can film any player in the match and needs nothing running while you play. It scores how good a peek was from movement, reaction, aim and finish, and shows the four parts. It runs on your own PC with no upload and no clip limit. It fetches your Valve demos and picks up FACEIT downloads.

Before this round it stopped short of a video. It wrote a plan with console and ffmpeg commands, and the user had to start and stop the recording by hand. That was the largest gap against every tool on this page.

## What we picked

1. Record the clips. The app opens the demo in CS2, records the screen around each POV with ffmpeg, which it downloads by itself, and then puts the views together. There is no second program to install or set up. Every cloud service above ends with an `.mp4`, and now this app does too.
2. Vertical video. TikTok, Shorts and Reels want 9:16. Each moment gets a vertical cut with the killer's view on top and the victim's below when there is one, plus a caption with the player, the moment and the score. Allstar charges for formats like this; live recorders leave the crop to you.
3. Your best across matches. Leetify only clips plays that beat your own average. `cs2clip best` ranks every moment in your library, marks the ones above your usual level, and writes one plan for a montage of them.

Left for later: lowlights (deaths worth reviewing, as Scope.gg shows), a side by side coaching view, music sync, and a mobile app. None of them is a reason to pick this app over another today; the three above are.
