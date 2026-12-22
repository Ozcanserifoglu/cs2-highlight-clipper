import { App, Cmd, Ext, G, T } from "./parts.jsx";

export default {
  slug: "cs2-demo-to-mp4",
  title: "CS2 Demo to MP4: How to Turn a .dem Into Video",
  h1: "How to turn a CS2 demo into an MP4",
  description:
    "A CS2 .dem file holds match data, not video, so no converter can change it into an MP4. Two ways that do work, step by step, with the exact commands.",
  card: "Why no converter works on a .dem file, and two ways that do.",
  published: "2026-12-22",
  updated: "2026-12-22",
  intro: (
    <>
      <p className="lead">
        You can't convert a .dem file. It holds positions, shots and kills, and no pictures at all. To get an MP4, CS2
        has to play the demo while something records it.
      </p>
      <p>
        You can do that yourself with a screen recorder, or let a program drive CS2 for you. Nothing turns a .dem into
        an .mp4 without playing it.
      </p>
    </>
  ),
  sections: [
    {
      id: "pick",
      h: "Which way suits you",
      body: (
        <>
          <T
            label="Two ways to turn a CS2 demo into a video"
            head={["", "By hand", "With CS Clipper"]}
            rows={[
              ["Cost", "Free", "Free"],
              ["Finding the round", "You look for it in the demo", "Moments come as a list, best first"],
              ["Filming", "Console commands and your own screen recorder", "Tick the moments and press Record"],
              ["Sound", "Whatever your recorder picks up", "CS2 only, without Discord or music"],
              ["Files", "Whatever you cut", "Wide and vertical, and a side by side when the victim was filmed too"],
            ]}
          />
          <p>
            For a single clip, doing it by hand is quick enough. We make CS Clipper, so keep that in mind when you read
            its column.
          </p>
        </>
      ),
    },
    {
      id: "by-hand",
      h: "Record one clip by hand",
      body: (
        <>
          <ol>
            <li>
              Put the demo where CS2 can see it and load it. A match downloaded in the game is already in the{" "}
              <code>replays</code> folder. For anything else, see <G to="cs2-demo-folder">where CS2 keeps demos</G>.
              <Cmd>playdemo replays/match730_003712345678901234567_0123456789_123</Cmd>
            </li>
            <li>
              Find the round with the panel (<kbd>Shift</kbd>+<kbd>F2</kbd>) and note the tick a few seconds before the
              kill. CS2 demos run at 64 ticks a second, so 320 ticks is five seconds.
            </li>
            <li>
              Clear the screen. These six need no cheats:
              <Cmd>{`demo_ui_mode 0
cl_draw_only_deathnotices 1
spec_show_xray 0
cl_trueview_show_status 0
cl_spec_show_bindings 0
r_show_build_info 0`}</Cmd>
              You are left with the crosshair and the kill feed. When you are done, put these back, because CS2
              remembers the last two:
              <Cmd>{`demo_ui_mode 2
cl_draw_only_deathnotices 0
spec_show_xray 1
r_show_build_info 1`}</Cmd>
            </li>
            <li>
              Jump back, choose the player and let it run while your recorder is on.
              <Cmd>{`demo_gototick 41437
spec_player PlayerName
demo_resume`}</Cmd>
            </li>
            <li>
              Cut the file with <Ext href="https://ffmpeg.org/download.html">ffmpeg</Ext>, a free program you run from a
              terminal. This keeps eight seconds starting at 3.5 seconds, accurate to the frame:
              <Cmd>ffmpeg -ss 3.5 -i recording.mp4 -t 8 -c:v libx264 -crf 18 -pix_fmt yuv420p -c:a aac clip.mp4</Cmd>
            </li>
          </ol>
          <p>
            If your recorder saves MKV, this moves the picture and every audio track into an MP4 without touching the
            quality. Check the new file before you delete the old one:
          </p>
          <Cmd>ffmpeg -i recording.mkv -map 0 -c copy recording.mp4</Cmd>
          <p>
            More commands, including slow motion and team voice, are in{" "}
            <G to="cs2-demo-commands">the demo command list</G>.
          </p>
        </>
      ),
    },
    {
      id: "startmovie",
      h: "What happened to startmovie",
      body: (
        <>
          <p>
            Plenty of guides tell you to type <code>startmovie</code>. The command still exists, but Valve has it marked
            as hidden in the retail game, so typing it into a normal CS2 console gets you nowhere. We checked this in
            the command list of the December 2026 build.
          </p>
          <p>
            The way that works for everybody is to play the demo and record the screen, which is what the steps above
            do.
          </p>
        </>
      ),
    },
    {
      id: "cs-clipper",
      h: "Letting CS Clipper pick the moments",
      body: (
        <App>
          <p>
            We built CS Clipper for the part that takes longest: finding the round. Drop a demo on it and it lists the
            clutches, multikills and good peeks of any player, best first. Tick a few and press Record. It is built to
            open its own CS2, jump to each moment and film it. You get a 1920x1080 file and a 1080x1920 cut, plus a side
            by side when the victim was filmed too.
          </p>
          <p>
            It starts that CS2 with <code>-insecure</code>, which keeps the session off servers protected by VAC, and
            closes it when the last clip is done. Clips have the game's sound. CS2 has to stay on screen while it works.
          </p>
        </App>
      ),
    },
    {
      id: "hurry",
      h: "Don't wait too long",
      body: (
        <p>
          A demo you own can still go bad. CS2 replays it with today's game code, and an update can stop older demos
          from loading. Valve also deletes matchmaking demos after a while and gives no number for how long that is.
          Record the rounds you care about in the same week.
        </p>
      ),
    },
  ],
  related: ["cs2-demo-commands", "vertical-cs2-clips", "cs2-demo-folder"],
  sources: [["ffmpeg", "https://ffmpeg.org/ffmpeg.html"]],
};
