# Where CS2 demos come from

Notes on getting demos onto the PC without clicking through each match by hand. Researched in December 2026 from public documentation and open source projects; nothing here was tested against a live account. Services change their rules, so check the linked pages before you build on any of this.

## Summary

| Source | What the user provides | What can run on its own | Limits |
|---|---|---|---|
| Valve matchmaking and Premier (Steam Web API plus the Game Coordinator) | A Steam Web API key, the match history authentication code, the share code of one recent match; for the Game Coordinator step, a PC with Steam signed in or a separate bot account | New share codes, then the demo link, then the download | Demos stay up for about 30 days; the Web API rate limit is strict; the Game Coordinator's recent match list holds only the last 8 matches |
| FACEIT | A Data API key from the Developer Portal, only for the match list | The match list and each match's demo resource address | The Downloads API needs approved access and applications are closed, so FACEIT demos are downloaded by hand today |
| Leetify Public API | A Leetify key | Statistics | No demo files that we could find, and its rules forbid keeping an archive. Not useful here |

The plan for cs2clip: Valve demos through the Steam client that is already running on the PC that plays CS2, which needs no password and no bot account. FACEIT stays half manual: you press Watch Demo in the match room, and the program picks the `.dem.gz` up from the Downloads folder.

## 1. Valve (matchmaking, Premier, competitive)

### 1a. Finding new matches: Steam Web API

Source: Valve Developer Wiki, "Counter-Strike: Global Offensive Access Match History",
<https://developer.valvesoftware.com/wiki/Counter-Strike:_Global_Offensive_Access_Match_History>

- Endpoint: `GET https://api.steampowered.com/ICSGOPlayers_730/GetNextMatchSharingCode/v1`
- Parameters: `key` (the developer's Steam Web API key), `steamid`, `steamidkey` (the player's game authentication code), `knowncode` (the last known share code).
- Replies: 200 gives the next match's code in `result.nextcode`; 202 means you have the newest match (`n/a`); 403 means a bad authentication code; 412 means `knowncode` is invalid and you must wait for the user to supply a new one; 429 and 503 mean slow down.
- The page gives no number for the rate limit, only that it is strict and shared between developers.
- Players create the authentication code on the Steam Support site and can revoke it at any time. Developers must follow the Steam Web API Terms of Use.
- The page dates from CS:GO and never mentions CS2. The cs-demo-downloader project (below) says the same method downloads CS2 Premier, competitive and wingman demos. We found no official source that confirms wingman.

From the player: a free Steam Web API key from their own account, the authentication code, and the share code of a recent match (shown in the match details in CS2).

### 1b. From share code to demo link: the Game Coordinator

The Web API returns share codes, not demo links. The link comes from the Steam Game Coordinator:

- A share code decodes to `matchId`, `outcomeId` and `token` (csgo.readthedocs.io, `request_full_match_info`). `cs2clip sharecode` does this step.
- `CMsgGCCStrike15_v2_MatchListRequestRecentUserGames` with the account id gives the player's last 8 matches at most, in the same kind of reply. There is no way to ask for older ones.
- A `CMsgClientHello` needs the game's version. node-globaloffensive 3.0.1 fixed "connecting to GC due to not sending version number in ClientHello message" (<https://github.com/DoctorMcKay/node-globaloffensive/releases>). boiler-writter sends no hello: it waits a second, asks, and waits 10 seconds for the answer.
- Send `CMsgGCCStrike15_v2_MatchListRequestFullGameInfo`; the reply is a `CMsgGCCStrike15_v2_MatchList`.
- The reply has no map name. The last round's `reservation.game_type` holds the mode in its lowest byte and one bit per map above it. `reservation.account_ids` has ten places, five per team, and `kills`, `deaths`, `assists` follow that order; `team_scores` has the first five's rounds first, and `match_result` is 1 when they won, 2 when the others did, 0 for a draw. Checked on the sample replies in akiver/cs-demo-manager, `src/node/valve-match/fixtures`.
- The demo address sits in the `map` field of the last entry in `roundstatsall`. Source: claabs/cs-demo-downloader, `src/steam-gc.ts`: `url: match.roundstatsall.at(-1)?.map`.
- The address is said to look like `replayNNN.valve.net/730/....dem.bz2`, but none of the sources we read shows one. Check this against a real reply first.

There are two ways to reach the Game Coordinator.

**Through the Steam client on the player's PC.** akiver/boiler-writter (MIT, releases for Windows, macOS and Linux) uses the Steamworks SDK to fetch `CMsgGCCStrike15_v2_MatchList` and write it to a file. With no arguments it writes the recent matches; given `matchId outcomeId token` it writes one match. <https://github.com/akiver/boiler-writter>

CS Demo Manager uses this tool. Its documentation says Steam must be running and signed in, CS2 starts in the background for a moment, the recent match list stops at the last 8 matches, and the demo link expires a month after the match. It never asks for a Steam password. <https://cs-demo-manager.com/docs/guides/downloads>

This path needs no password and no bot account, and the recording happens on the same PC anyway. The PC has to be on with Steam signed in, and nobody has checked whether boiler-writter works while CS2 is already open.

**From a server with a separate bot account.** claabs/cs-demo-downloader (Docker, Node) has an "auth code mode" that needs a second Steam account, a Steam Web API key, and an authentication code, SteamID64 and oldest share code for every player it follows. The bot account briefly "launches" CS2 to ask the Game Coordinator. <https://github.com/claabs/cs-demo-downloader>

The library behind it is DoctorMcKay/node-globaloffensive (`requestGame(shareCode)`), which needs a signed in steam-user session. <https://www.npmjs.com/package/globaloffensive>

The same project's "GCPD mode" asks for the player's own Steam username and password, and optionally the Steam Guard shared secret. Handing a main account's password to a program is a real risk, and cs2clip will not ask for one.

Services like Leetify use bot accounts for Game Coordinator access. We did not read what the Steam Subscriber Agreement says about it, so treat it as a grey area.

### 1c. How long demos stay up

- csdb.gg: competitive and Premier demos stay for about 30 days. <https://csdb.gg/guides/demo-guide/>
- CS Demo Manager: the demo link stops working a month after the match.

So the downloader has to run at least once a month, and after every match is better.

## 2. FACEIT

### 2a. Match list: Data API (open)

- Create a key in App Studio on the Developer Portal and send it as `Authorization: Bearer <api_key>`. There are server side and client side keys. <https://docs.faceit.com/docs/data-api/>
- The pages we read do not say whether it is free or what the rate limits are.
- Match details have a `demo_url` field, a list of strings (from the type definitions of the Rust `faceit` crate). <https://docs.rs/crate/faceit/latest/source/src/types.rs>
- That address points at a cloud resource that is private by default, so you cannot download it directly.

### 2b. Demo files: Downloads API (closed)

Source: <https://docs.faceit.com/getting-started/Guides/download-api>

- `POST /download/v2/demos/download` with `{ "resource_url": "..." }` returns a signed address in `payload.download_url`. The example file is a gzipped `.dem.gz`.
- The Downloads API needs a key with a special scope, and access needs approval. **Applications are paused and the form is closed**; requests by email are not looked at either.
- A "Match Demo Ready" webhook announces new demos, which also needs an app set up.
- Background: in February 2024 FACEIT moved demo downloads to a paid model. Leetify was quoted about 270,000 euros a year and stopped its automatic FACEIT import. <https://leetify.com/blog/faceit-changes/>
- CS Demo Manager also says FACEIT limited downloads to a private API and that in app downloads have no return date.
- By hand: press "Watch Demo" in the match room. Demos stay for 30 days and come compressed. <https://support.faceit.com/hc/en-us/articles/10622392832412-How-to-download-and-watch-a-CS2-demo>

There is no fully automatic download of FACEIT demos within their rules today. Driving a signed in browser to scrape the site may break FACEIT's terms, so cs2clip does not do it.

The half manual flow: list recent FACEIT matches with the Data API, the player presses Watch Demo, and the program opens the `.dem.gz` it finds in the Downloads folder.

## 3. Other projects

- **Leetify Public API**: statistics, and no sign of demo links. Its rules allow caching replies for 8 hours at most and forbid keeping an archive. <https://leetify.com/blog/leetify-api-developer-guidelines>
- **leetify/leetify-gcpd-upload**: a Chrome extension that read demo links from Steam's GCPD pages. Archived in November 2023.
- **jakoch/csgo-cli**: from the CS:GO era. It makes share codes and uploads them to csstats.gg, and downloads no demos.
- **CS Demo Manager** (akiver): downloads Valve demos on its own while it sits in the tray with Steam running. If you want automatic downloads today, before cs2clip has them, this is the quickest way.

## 4. The download flow in cs2clip

1. The Game Coordinator is asked for the recent matches. Those from the last 30 days go on the list with map, date, score and the player's own numbers, without their demos. Then `GetNextMatchSharingCode` with the Web API key, SteamID64, authentication code and the last known code from `account.toml`. Each answer gives the next code; the run stops at `n/a`, an error, or 20 codes. Codes after the point the app itself had reached are new matches. `cs2clip fetch` downloads them; the app lists them and downloads what the player picks, or the new ones when "Make clips by itself" is on. Codes after one the player pasted are only listed.
2. Each code decodes into `matchId/outcomeId/token`. A child copy of cs2clip loads Valve's `steam_api64.dll` (built into the program) with app id 730 and asks the Game Coordinator with `MatchListRequestFullGameInfo`, as boiler-writter does, so players no longer need it. After 10 seconds without an answer it sends a `ClientHello` with the `ClientVersion` from CS2's `steam.inf` and asks again. Steam must be running and signed in.
3. The demo address is read from `roundstatsall[last].map` in the `CMsgGCCStrike15_v2_MatchList` reply. The `.dem.bz2` is downloaded, unpacked on the fly and analysed.
4. A match whose demo link is missing stays in the library as waiting and is tried again on the next run. After 31 days it counts as expired.
5. For FACEIT, the app watches a folder (Downloads by default) and imports any `.dem`, `.dem.gz`, `.dem.zst` or `.dem.bz2` once it stops growing.

The code is in `src/fetch/`. Every step is covered by tests with canned replies, step 2 included (a pretend Game Coordinator). In 0.10.0, which sent a hello without a version and waited for a welcome, a real Steam client got no answer (December 2026). With the way described here, in 0.11.0, a real one answered and a demo started downloading.

## Open questions

- The exact form of the Valve demo address (`replayNNN.valve.net/...dem.bz2`).
- Whether wingman demos show up in the Web API share code chain (cs-demo-downloader says yes; no official source).
- Whether the FACEIT Data API is free, and its rate limits.
- Whether the Game Coordinator lookup works while CS2 is open (boiler-writter had the same open question).
- What the Steam Subscriber Agreement says about bot accounts.
