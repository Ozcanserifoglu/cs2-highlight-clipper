import { Cmd, Ext, G, T } from "./parts.jsx";

export default {
  slug: "cs2-demo-folder",
  title: "CS2 Demo Folder: Location, Downloads and playdemo",
  h1: "Where CS2 saves demos, and how to open one",
  description:
    "The CS2 demo folder on Windows and Linux, how to download Premier and FACEIT demos into it, the playdemo path that works, and a fix for each common error.",
  card: "The folder path, the download steps, and what each error message means.",
  published: "2026-12-22",
  updated: "2026-12-22",
  intro: (
    <>
      <p>Demos you download inside CS2 land here:</p>
      <Cmd>{`C:\\Program Files (x86)\\Steam\\steamapps\\common\\Counter-Strike Global Offensive\\game\\csgo\\replays`}</Cmd>
      <p>
        Yes, the folder still says Global Offensive. If Steam keeps CS2 on another drive, the part after{" "}
        <code>steamapps</code> is the same, for example under <code>D:\SteamLibrary\steamapps</code>. On Linux, look in{" "}
        <code>~/.steam/steam/steamapps/common/Counter-Strike Global Offensive/game/csgo/replays</code>. There is no CS2
        for Mac, so there is no Mac path.{" "}
      </p>{" "}
      <p>
        {" "}
        Demos from FACEIT or the Steam website don't go there by themselves. You unpack those and move them to{" "}
        <code>game\csgo</code>.{" "}
      </p>
    </>
  ),
  sections: [
    {
      id: "fast",
      h: "Get there without typing the path",
      body: (
        <>
          <p>
            In your Steam library, right click Counter-Strike 2, then Manage, then Browse local files. Open{" "}
            <code>game</code>, <code>csgo</code>, <code>replays</code>.
          </p>
          <p>
            Files from Valve start with <code>match730_</code>. Next to each you may see a tiny <code>.dem.info</code>{" "}
            file. It holds details about the match, so keep the two together. An empty folder is normal: CS2 saves
            nothing until you press Download on a match.
          </p>
        </>
      ),
    },
    {
      id: "download",
      h: "Download a demo",
      body: (
        <>
          <h3>From the game</h3>
          <p>
            Open Watch, then Your Matches, pick the match and press Download. When it finishes, the button turns into
            Watch. The list only goes back a few matches.
          </p>
          <h3>From the Steam website</h3>
          <p>
            For older matches, open your Steam profile, then Games, Counter-Strike 2, Personal Game Data, or go straight
            to <Ext href="https://steamcommunity.com/my/gcpd/730">steamcommunity.com/my/gcpd/730</Ext>. Each match has a
            Download GOTV Replay link while Valve still has the file. You get a <code>.dem.bz2</code>. Unpack it with
            7-Zip and put the <code>.dem</code> in <code>game\csgo</code>.
          </p>
          <h3>From FACEIT</h3>
          <p>
            Open the match room and press Watch Demo. FACEIT keeps demos for 30 days. The file arrives packed, today
            mostly as <code>.dem.zst</code> and sometimes <code>.dem.gz</code>. Unpack it (a current 7-Zip should open
            both) and move the <code>.dem</code> to <code>game\csgo</code>. Renaming .zst to .dem doesn't work.
          </p>
          <p>
            Download soon after you play. We looked for an official number for how long Valve keeps demos and found
            none.
          </p>
        </>
      ),
    },
    {
      id: "open",
      h: "Open it with playdemo",
      body: (
        <>
          <p>
            Turn on the console in Settings, Game, Enable Developer Console. The path you type starts at{" "}
            <code>game\csgo</code>, so a file in <code>replays</code> needs that word in front and a file you moved in
            yourself doesn't:
          </p>
          <Cmd>{`playdemo replays/match730_003712345678901234567_0123456789_123
playdemo mydemo`}</Cmd>
          <p>
            You can leave off <code>.dem</code>. If you rename the file, keep to small letters and numbers. To start in
            the middle, <code>playdemo mydemo start=50000</code> takes a tick, according to the help text in the game.
          </p>
          <p>
            Once it plays, <kbd>Shift</kbd>+<kbd>F2</kbd> opens the controls. The{" "}
            <G to="cs2-demo-commands">command list</G> covers the rest.
          </p>
        </>
      ),
    },
    {
      id: "errors",
      h: "When it won't open",
      body: (
        <>
          <T
            label="Demo errors and fixes"
            head={["What you see", "Why", "What to try"]}
            rows={[
              [
                "File not found, or a line about pathid",
                "Wrong folder, or replays/ is missing from the command",
                "Move the file to game\\csgo and type the bare name",
              ],
              [
                "The demo isn't in Your Matches",
                "That page lists matches on your account, not files on your disk",
                "Use playdemo",
              ],
              [
                "Match demo has expired, right after a match",
                "The file may not be ready yet",
                "Wait and try again later",
              ],
              [
                "The same words on a match from a few days ago",
                "Valve has probably deleted it",
                "Ask the others in the match whether they saved the file",
              ],
              [
                "Demo file is incompatible with this game version",
                "CS2 was updated since the match",
                "In Steam, CS2, Properties, Game Versions & Betas, pick a build near the match date if one is listed. It is a big download, and you have to switch back to play",
              ],
              [
                "Failed to parse message",
                "Often a demo that is older than your CS2",
                <>
                  See <G to="faceit-demo-crash">the crash guide</G>
                </>,
              ],
              [
                "CS2 closes a few seconds in",
                "A bug that hit many FACEIT demos in autumn 2026",
                <>
                  See <G to="faceit-demo-crash">the crash guide</G>
                </>,
              ],
              [
                "A very old demo does nothing",
                "It's from CS:GO. Open it in a text editor: HL2DEMO is CS:GO, PBDEMS2 is CS2",
                "CS2 can't play CS:GO demos",
              ],
            ]}
          />
        </>
      ),
    },
    {
      id: "auto",
      h: "Get them inside an app",
      body: (
        <>
          <p>
            <a href="/">CS Clipper</a> lists your last 8 Valve matches when you press Check for new matches, and downloads
            the demos you pick. You sign in through Steam once and paste your <G to="cs2-match-history-code">match history code</G>.
          </p>
          <p>
            FACEIT takes no new apps for its download API, so there you press Watch Demo yourself. With the watched
            folder switched on, CS Clipper then unpacks what lands in Downloads.
          </p>
        </>
      ),
    },
  ],
  related: ["cs2-match-history-code", "faceit-demo-crash", "cs2-demo-to-mp4"],
  sources: [
    [
      "How to download and watch a CS2 demo (FACEIT Support)",
      "https://support.faceit.com/hc/en-us/articles/10622392832412-How-to-download-and-watch-a-CS2-demo",
    ],
  ],
};
