import { Cmd, Ext, G, T } from "./parts.jsx";

const TRACKER = "https://github.com/ValveSoftware/csgo-osx-linux/issues/4672";

export default {
  slug: "faceit-demo-crash",
  title: "FACEIT Demo Crashes CS2? The Cause and the Fix",
  h1: "Your FACEIT demo crashes CS2: what to do",
  description:
    "Why FACEIT demos recorded after 22 October 2026 crash CS2 a few seconds in, the key that gets you past it, and what Failed to parse message means.",
  card: "A pet chicken broke FACEIT demos in October 2026. How to play them anyway.",
  published: "2026-12-22",
  updated: "2026-12-22",
  og: "FACEIT demo crashes CS2? Blame the chicken",
  intro: (
    <>
      <p className="lead">
        If CS2 closes about three seconds into a FACEIT demo, the likely culprit is somebody's pet chicken. Update CS2
        first and try the demo again. If it still crashes, bind this key and press it once while the demo loads:
      </p>
      <Cmd>bind F6 "demo_gototick 5461"</Cmd>
      <p>
        It jumps over the first 85 seconds, and with them the spot where the game dies. Your download isn't damaged, so
        getting the same demo again won't help.
      </p>
    </>
  ),
  sections: [
    {
      id: "which",
      h: "Which problem do you have?",
      body: (
        <T
          label="Demo problems"
          head={["What you see", "Likely cause", "Go to"]}
          rows={[
            [
              "CS2 closes as the demo starts or a few seconds in",
              "A FACEIT demo from 22 October 2026 or later",
              <a href="#chicken">The chicken crash</a>,
            ],
            [
              "Disconnected, with Failed to parse message",
              "The demo is older than your CS2",
              <a href="#parse">Failed to parse message</a>,
            ],
            [
              "CS2 can't find the file, or nothing happens",
              "Still packed, or in the wrong folder",
              <a href="#basics">The simple things</a>,
            ],
          ]}
        />
      ),
    },
    {
      id: "chicken",
      h: "The chicken crash",
      body: (
        <>
          <p>
            A player <Ext href={TRACKER}>reported the bug on Valve's tracker</Ext> on 24 October, two days after the
            update that set it off. The crash is in <code>engine2.dll</code>, and it needs a player in the match who has
            a pet equipped.
          </p>
          <p>
            Another player in the same report worked out the timing. The demo loads fine and dies about three seconds
            in, when CS2 jumps back to the start by itself. The pet appears right after the recording begins, and that
            breaks the jump. The same player says that matchmaking demos, and FACEIT demos from before 22 October, play
            normally. The first report names Ancient and Nuke, two maps without chickens of their own. On Inferno the
            same person's demo played.
          </p>
          <h3>How to get past it</h3>
          <ol>
            <li>
              Open the console and bind the key. This is the line from that report; any free key will do.
              <Cmd>bind F6 "demo_gototick 5461"</Cmd>
            </li>
            <li>
              Load the demo and close the console.
              <Cmd>playdemo mydemo</Cmd>
            </li>
            <li>Press the key once while it loads, before those three seconds are up.</li>
          </ol>
          <p>
            Tick 5461 is 85 seconds in, so you usually miss only the first round. We can't promise that going back to
            the start afterwards is safe. If you need that round, get to it last.
          </p>
          <h3>Is it fixed?</h3>
          <p>
            Perhaps. The person who reported it closed the report as completed on 8 December. Valve's{" "}
            <Ext href="https://www.counter-strike.net/news/updates">update notes</Ext> since October don't mention this
            crash. That's why updating comes first, and the key second.
          </p>
        </>
      ),
    },
    {
      id: "parse",
      h: "Failed to parse message",
      body: (
        <>
          <p>
            CS2 replays a demo with today's game code. When an update changes what the game expects, a demo from before
            it can stop loading, even if you watched it last month.
          </p>
          <p>
            What can help is an older CS2. In Steam, open CS2's Properties, then Game Versions & Betas, and pick a build
            from around the match date if one is listed. It's a big download, and you have to switch back before you can
            play.
          </p>
        </>
      ),
    },
    {
      id: "basics",
      h: "The simple things first",
      body: (
        <>
          <p>These usually give you an error instead of closing the game:</p>
          <ul>
            <li>
              The file is still packed. FACEIT gives you <code>.dem.zst</code> or <code>.dem.gz</code>. Unpack it;
              renaming it does nothing.
            </li>
            <li>
              It is in the wrong folder. Put it in <code>game\csgo</code>. <G to="cs2-demo-folder">The folder guide</G>{" "}
              has the full path.
            </li>
            <li>The download was cut off. Compare its size with another demo of similar length.</li>
          </ul>
        </>
      ),
    },
  ],
  related: ["cs2-demo-folder", "cs2-demo-commands", "cs2-match-history-code"],
  sources: [
    ["Bug report 4672, opened 24 October and closed 8 December 2026 (Valve's tracker on GitHub)", TRACKER],
    ["Counter-Strike 2 update notes (Valve)", "https://www.counter-strike.net/news/updates"],
    [
      "How to download and watch a CS2 demo (FACEIT Support)",
      "https://support.faceit.com/hc/en-us/articles/10622392832412-How-to-download-and-watch-a-CS2-demo",
    ],
  ],
};
