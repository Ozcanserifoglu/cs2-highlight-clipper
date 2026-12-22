// Text and numbers shown on the page, kept apart from the layout.

export const REPO = "Ozcanserifoglu/cs2-highlight-clipper";
export const REPO_URL = `https://github.com/${REPO}`;
export const LATEST_URL = `${REPO_URL}/releases/latest`;

export const strip = [
  {
    title: "Both sides of the fight",
    text: "Clips come from the demo, so the camera can follow anyone. A good shot also gets the victim's view.",
  },
  {
    title: "A score you can check",
    text: "Each peek is rated on movement, reaction, aim and finish. All four numbers are on screen.",
  },
  {
    title: "Ready for TikTok",
    text: "Every moment also comes out as a 1080x1920 video with the player, the moment and the score written on it.",
  },
  {
    title: "Nothing while you play",
    text: "No overlay and no background recorder eating frames in a match. The work starts after you close the game.",
  },
];

export const moments = [
  {
    score: 93,
    title: "Peek with the AK, one tap",
    detail: "Shot at 0 u/s after a 63 ms stop, reaction 297 ms",
    tags: ["peek", "wide swing", "counter strafe", "pre aim"],
  },
  {
    score: 78,
    title: "1v2 clutch, won",
    detail: "Two kills while alone, round 11",
    tags: ["clutch", "2K", "headshot"],
  },
  {
    score: 64,
    title: "3K in four seconds",
    detail: "M4A1-S, kills 1.2 s and 2.6 s apart",
    tags: ["multikill", "3K"],
  },
];

// Score parts of the first moment, from the public Mirage test demo.
export const parts = [
  ["Movement", 1.0],
  ["Reaction", 0.73],
  ["Aim", 1.0],
  ["Finish", 1.0],
];

export const steps = [
  {
    title: "Get the demo",
    text: (
      <>
        Connect Steam once and new Premier and matchmaking demos download on their own. FACEIT or any other{" "}
        <code>.dem</code> file can be dropped on the window.
      </>
    ),
  },
  {
    title: "Pick moments",
    text: "The app lists every moment, best first, for any player in the match. Tick the ones you want, or the top five.",
  },
  {
    title: "Press Record",
    text: "The app starts its own CS2, plays the demo, switches to the right player at each moment and records the screen. It closes the game when the last clip is done.",
  },
  {
    title: "Post it",
    text: "ffmpeg turns the recordings into finished files, ready for YouTube, TikTok or your team chat.",
  },
];

export const compare = {
  columns: ["Cloud clip services", "Live recorders", "CS Clipper"],
  short: ["Cloud", "Live", "CS Clipper"],
  rows: [
    [
      "Where it runs",
      "Their servers, after you link your account",
      "Your PC, during the match",
      "Your PC, after the match",
    ],
    [
      "Whose view",
      "Usually yours; some also offer the enemy's",
      "Only what was on your screen",
      "Any player in the match, killer and victim",
    ],
    ["Free clips", "A handful a week or a month on free plans", "No limit", "No limit, at the resolution you record"],
    [
      "How it picks",
      "Their own rules, often kill counts",
      "Fixed triggers like 3K or headshot",
      "Scored peeks, clutches and multikills",
    ],
    ["Cost in game", "None", "CPU, GPU and memory while you play", "None, it is closed while you play"],
  ],
};

export const faq = [
  {
    q: "How do I connect my Steam account?",
    a: (
      <>
        <p>
          Open <b>My matches</b> in the app. You do this once.
        </p>
        <ol>
          <li>
            Press <b>Sign in through Steam</b>. Steam's own page opens in your browser and tells the app your SteamID64.
            The app never sees your password.
          </li>
          <li>
            Paste your match history authentication code. You make it on{" "}
            <a href="https://help.steampowered.com/en/wizard/HelpWithGameIssue/?appid=730&issueid=128" rel="noopener">
              Steam's match history page
            </a>{" "}
            and can revoke it there at any time.
          </li>
        </ol>
        <p>
          The first check asks Steam for your latest match and starts from there. If that fails, paste the share code of
          one recent match; the same Steam page shows it.
        </p>
        <p>
          Steam has to be open on the same PC while the app fetches demos. For those few seconds Steam shows you as
          playing Counter-Strike 2.
        </p>
      </>
    ),
  },
  {
    q: "Windows says the app is from an unknown publisher",
    a: (
      <>
        <p>
          The program is not code signed yet, so SmartScreen shows a warning the first time. Click <b>More info</b>,
          then <b>Run anyway</b>.
        </p>
        <p>
          Every release has a <code>.sha256</code> file next to the program. To check that your download matches it, run
          this in a terminal and compare the two values:
        </p>
        <p>
          <code>certutil -hashfile cs2clip-v0.9.1-windows-x64.exe SHA256</code>
        </p>
        <p>Put the name of the file you downloaded in place of the one above.</p>
      </>
    ),
  },
  {
    q: "Can this get me VAC banned?",
    a: (
      <>
        <p>
          CS Clipper does not run during your matches and never reads or changes the game's memory or files. It works
          with demo files after the match.
        </p>
        <p>
          To record, it starts its own copy of CS2 in insecure mode, which turns VAC off for that one session, plays the
          demo and closes the game again. Your launch options stay as they were, so the next time you start CS2 to play,
          VAC is on as usual.
        </p>
      </>
    ),
  },
  {
    q: "What do I need to record clips?",
    a: (
      <>
        <p>
          Just CS2 and Steam. There is nothing to set up in Steam: the app starts CS2 for you when you press Record and
          closes it afterwards. Close CS2 first if it is already open, because a second copy cannot start.
        </p>
        <p>
          Keep CS2 in fullscreen windowed or windowed mode on your main monitor, since that is the screen the app
          records. You do not have to watch.
        </p>
        <p>
          The first time you record, the app downloads ffmpeg (about 200 MB), checks it against its published checksum
          and keeps it in the app folder. Recordings have no sound yet.
        </p>
      </>
    ),
  },
  {
    q: "Does it work with FACEIT demos?",
    a: (
      <p>
        Yes. FACEIT has closed its download API to new apps, so CS Clipper cannot fetch the demo on its own. Turn on the
        watched folder in the app, then press Watch Demo in the FACEIT match room. The download is picked up, unpacked
        and analysed as soon as it lands. Any <code>.dem</code>, <code>.dem.gz</code>, <code>.dem.zst</code> or{" "}
        <code>.dem.bz2</code> file works the same way.
      </p>
    ),
  },
  {
    q: "How long are my matches available?",
    a: (
      <p>
        Valve gives no official number. Tool makers say about a month, and some players have lost demos after a week, so
        fetch yours soon after you play. Demos the app already downloaded stay on your disk for as long as you keep
        them.
      </p>
    ),
  },
  {
    q: "Does it run on Mac or Linux?",
    a: (
      <p>
        The download is for Windows only, because recording needs CS2 on Windows. Analysing demos works on macOS and
        Linux if you build the program from source with Rust.
      </p>
    ),
  },
  {
    q: "How finished is it?",
    a: (
      <>
        <p>
          It is a young project. Reading demos and ranking moments is tested against a second, independent demo parser.
          Recording has been tested with a stand in for the game, and the Steam download with recorded replies, so both
          may still have bugs on a real PC. If something goes wrong on your PC,{" "}
          <a href={`${REPO_URL}/issues`}>open an issue</a> with what you saw.
        </p>
        <p>The app updates itself from the releases page, so fixes reach you without a new download.</p>
      </>
    ),
  },
  {
    q: "What does it cost?",
    a: <p>Nothing. CS Clipper is free and open source under the MIT license.</p>,
  },
];
