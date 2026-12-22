import { App, Ext, G, T } from "./parts.jsx";

const STEAM = "https://help.steampowered.com/en/faqs/view/23B7-49AD-4A28-9590";
const NVIDIA = "https://www.nvidia.com/en-us/geforce/news/nvidia-app-download-and-features/";
const AMD = "https://www.amd.com/en/resources/support-articles/faqs/DH3-023.html";
const TRUSTED = "https://help.steampowered.com/en/faqs/view/09A0-4879-4353-EF95";

export default {
  slug: "how-to-clip-cs2",
  title: "How to Clip CS2: Steam, NVIDIA, AMD and Game Bar",
  h1: "How to clip CS2, with what you already have",
  description:
    "Save the last round of CS2 with Steam, the NVIDIA App, AMD Adrenalin or Xbox Game Bar: how to switch each one on, which key saves, and what to do if you missed it.",
  card: "How to save a round with Steam, NVIDIA, AMD or Game Bar, and how to save a play you forgot to clip.",
  published: "2026-12-22",
  updated: "2026-12-22",
  intro: (
    <>
      <p className="lead">
        Start with Steam. Game Recording is already installed, it puts CS2's own events on a timeline while you play,
        and it costs nothing.
      </p>
      <p>
        Forgot to record at all? The match demo, CS2's own replay file, still has the round from every player's view.{" "}
        <a href="#missed">Skip to that part.</a>
      </p>
    </>
  ),
  sections: [
    {
      id: "compare",
      h: "Four recorders you may already have",
      body: (
        <>
          <T
            label="Live recorders for CS2"
            head={["Tool", "Save a clip with", "Goes back", "Works on"]}
            rows={[
              [
                "Steam Game Recording",
                "The Clip button on the timeline",
                "As far as the disk space you give it",
                "Any PC with Steam",
              ],
              ["NVIDIA App", "The Instant Replay key", "Up to 20 minutes", "GeForce cards"],
              ["AMD Adrenalin", "The Instant Replay key", "Up to 20 minutes", "Radeon cards"],
              ["Xbox Game Bar", "Win+Alt+G", "30 seconds by default", "Windows"],
            ]}
          />
          <p>
            All four are free. They film your screen as you play, so the clip is exactly what you saw. Only Steam marks
            what happened in the match. With the other three you have to press the key in time.
          </p>
        </>
      ),
    },
    {
      id: "steam",
      h: "Steam Game Recording",
      body: (
        <>
          <ol>
            <li>In Steam, open Settings, then Game Recording, and choose Record in Background.</li>
            <li>
              On the same page, set how much disk space it may use, the folder, and whether your voice chat is recorded
              too.
            </li>
            <li>
              Play. <kbd>Ctrl</kbd>+<kbd>F12</kbd> drops your own marker on the timeline.
            </li>
            <li>
              Afterwards, open View, Recordings & Screenshots. Click a marker, press Clip and drag the two ends to where
              you want them.
            </li>
            <li>Choose Export Video File to get an MP4.</li>
          </ol>
          <p>
            Save the clips you want to keep. Background recordings are temporary, and Steam overwrites them when the
            space is full. Valve lists CS2 among the first games with their own timeline markers. It also says that{" "}
            <Ext href={STEAM}>an NVIDIA or AMD card takes most of the recording work</Ext>. Without one your processor
            does it, and you may feel that in the game.
          </p>
        </>
      ),
    },
    {
      id: "nvidia",
      h: "NVIDIA App",
      body: (
        <>
          <ol>
            <li>
              <kbd>Alt</kbd>+<kbd>Z</kbd> opens the overlay. Turn on Instant Replay.
            </li>
            <li>Behind the settings cog, choose how long it remembers, the resolution and the frame rate.</li>
            <li>After the play, press the key that saves the replay.</li>
          </ol>
          <p>
            Check that key before your match. NVIDIA's article says <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>F10</kbd>, but
            on some PCs it is <kbd>Alt</kbd>+<kbd>F10</kbd>. The keyboard shortcuts in the overlay show what yours does.
          </p>
        </>
      ),
    },
    {
      id: "amd",
      h: "AMD Adrenalin",
      body: (
        <>
          <ol>
            <li>Open AMD Software and search for Record. In the Record & Stream settings, turn on Instant Replay.</li>
            <li>
              Set how long it remembers, in steps of 15 seconds. The High profile records at the game's resolution and
              60 fps.
            </li>
            <li>
              Search for Hotkey Settings and look under Media Hotkeys for the Instant Replay key. You can change it
              there.
            </li>
          </ol>
          <p>
            Files go to <code>Videos\Radeon ReLive</code>. If the replay won't start, switch off Xbox Game Bar's
            background recording, because the two get in each other's way.
          </p>
        </>
      ),
    },
    {
      id: "gamebar",
      h: "Xbox Game Bar",
      body: (
        <>
          <ol>
            <li>
              In Windows Settings, open Gaming, then Captures, and turn on background recording. Set the length there
              too.
            </li>
            <li>
              <kbd>Win</kbd>+<kbd>Alt</kbd>+<kbd>G</kbd> saves what just happened.
            </li>
            <li>
              The MP4 is in <code>Videos\Captures</code>.
            </li>
          </ol>
          <p>It's the plainest of the four. If you have an NVIDIA or AMD card, use theirs.</p>
        </>
      ),
    },
    {
      id: "black",
      h: "Black clips",
      body: (
        <p>
          CS2 runs in trusted mode, which <Ext href={TRUSTED}>blocks other programs from hooking into the game</Ext>. A
          recorder that works that way gets a black picture. Look for a window or screen capture option in the recorder
          first, then try CS2 in fullscreen windowed. The launch option <code>-allow_third_party_software</code> lifts
          the block, but Valve says that playing outside trusted mode may lower your Trust Factor. Leave it for last.
        </p>
      ),
    },
    {
      id: "missed",
      h: "You missed it? Use the demo",
      body: (
        <>
          <p>
            Every Premier, Competitive and FACEIT match leaves a demo behind for a while. Download it, find the round
            and film it again, as often as you like and from any player's eyes. Demos of Valve matches have no voice
            chat. A demo is also a replay, so small details can differ from what you saw.
          </p>
          <p>
            By hand this takes a few console commands: <G to="cs2-demo-to-mp4">CS2 demo to MP4</G> goes through it.
          </p>
          <App>
            <p>
              CS Clipper is made to do this without the console. It reads the demo, ranks the clutches, multikills and
              peeks, and records the ones you tick. Nothing runs while you play. The clips have the game's
              sound and nothing you said, so for reactions and comms use a live recorder.
            </p>
          </App>
        </>
      ),
    },
  ],
  related: ["cs2-demo-to-mp4", "cs2-match-history-code", "vertical-cs2-clips"],
  sources: [
    ["Steam Game Recording (Valve)", STEAM],
    ["CS2 trusted mode (Valve)", TRUSTED],
    ["NVIDIA App", NVIDIA],
    [
      "Instant Replay length (NVIDIA)",
      "https://www.nvidia.com/en-us/geforce/guides/gfecnt/geforce-experience-shadowplay-is-now-share/",
    ],
    ["Recording with AMD Software (AMD)", AMD],
  ],
};
