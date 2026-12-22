import { Cmd, Ext, G, T } from "./parts.jsx";

const c = (s) => <code>{s}</code>;

export default {
  slug: "cs2-demo-commands",
  title: "CS2 Demo Commands: Playback, HUD, X-Ray and Voice",
  h1: "CS2 demo commands that still work",
  description:
    "Every useful CS2 demo command, checked against the December 2026 game files: playback, HUD, x-ray, voice and binds, plus the old ones that no longer work.",
  card: "Playback, HUD, x-ray and voice, checked against the game files, with a list of what is gone.",
  published: "2026-12-22",
  updated: "2026-12-22",
  intro: (
    <>
      <p className="lead">
        Pause is <code>demo_togglepause</code>, jump is <code>demo_gototick</code>, slow motion is{" "}
        <code>demo_timescale 0.25</code>, and Shift+F2 opens the panel. The full list below was checked on 22 December
        2026 against the command list of CS2 build 1.42.0.2.
      </p>
      <p>
        The cheats column says whether a command needs <code>sv_cheats 1</code>, which you type in the console first.
      </p>
    </>
  ),
  sections: [
    {
      id: "playback",
      h: "Playback",
      body: (
        <>
          <p>
            Turn the console on first: Settings, Game, Enable Developer Console. Then load a demo with{" "}
            <code>playdemo</code>.
          </p>
          <T
            label="Playback commands"
            head={["Command", "What it does", "Cheats"]}
            rows={[
              [
                c("playdemo replays/name"),
                "Plays a demo. The path starts at game\\csgo. Also takes start=, end= and timescale=",
                "No",
              ],
              [c("demo_togglepause"), "Pause or play. The best one to bind", "No"],
              [c("demo_resume"), "Starts playing again after a pause", "No"],
              [c("demo_gototick 41437"), "Jumps to a tick", "No"],
              [c("demo_timescale 0.25"), "Speed. 1 is normal", "No"],
              [c("demo_step_tick"), "Plays one tick, then pauses. Good for finding the exact frame", "No"],
              [c("demo_marktick"), "Remembers this spot", "No"],
              [c("demo_gotomark"), "Goes back to it", "No"],
              [c("demo_info"), "Prints details of the demo that is playing", "No"],
              [c("demo_ui_mode 0"), "Panel off. 1 is minimal, 2 is full", "No"],
              [c("demo_pause_at_end 0"), "Returns to the menu at the end. By default the demo pauses there", "No"],
              [c("disconnect"), "Leaves the demo", "No"],
            ]}
          />
          <p>
            64 ticks are one second. Ten seconds is 640, a minute is 3840. If you see 128 somewhere, it dates from old
            CS:GO servers.
          </p>
          <p>
            For slow motion use <code>demo_timescale</code>. The older <code>host_timescale</code> needs cheats.
          </p>
        </>
      ),
    },
    {
      id: "panel",
      h: "Demo controls and the Shift+F2 panel",
      body: (
        <>
          <p>
            <kbd>Shift</kbd>+<kbd>F2</kbd> or <code>demoui</code> opens the panel, but only while a demo is playing. It
            has play and pause, 15 seconds back and forward, previous and next round, a player list, the camera switch
            and a time bar with kill marks. Speeds go 0.1, 0.25, 0.5, 1, 2 and 4. For anything faster, type{" "}
            <code>demo_timescale 8</code>.
          </p>
          <p>
            Two buttons are easy to miss. Next event jumps to two seconds before the next kill or death. Highlight mode
            plays only the kills and deaths of the player you are watching.
          </p>
          <p>
            Since the <Ext href="https://www.counter-strike.net/news/updates">14 October 2026 update</Ext> you hold the
            mouse button and drag to look around, and the free camera works while the demo is paused.
          </p>
          <p>
            There are no default keys such as J and L to skip; we looked in Valve's default key file and found none.
            Bind your own:
          </p>
          <Cmd>{`bind HOME "demoui"
bind END "demo_togglepause"
bind DOWNARROW "demo_timescale 0.25"
bind UPARROW "demo_timescale 1"
bind PGUP "demo_timescale 4"
bind PGDN "toggle spec_show_xray 0 1"`}</Cmd>
          <p>
            None of those six keys has a default job in CS2, according to the same file. They stay bound after the demo.
          </p>
        </>
      ),
    },
    {
      id: "camera",
      h: "Camera and players",
      body: (
        <T
          label="Camera commands"
          head={["Command", "What it does", "Cheats"]}
          rows={[
            [c("spec_next"), "Next player", "No"],
            [c("spec_prev"), "Previous player", "No"],
            [c("spec_player name"), "Goes to a player by name or slot", "No"],
            [c("spec_mode 2"), "First person. 3 is chase, 4 is the free camera", "No"],
            [c("spec_goto x y z pitch yaw"), "Puts the free camera at a point", "No"],
            [c("spec_pos"), "Prints the position and angles of the camera", "Yes"],
            [c("spec_autodirector 0"), "Stops the automatic camera", "No"],
          ]}
        />
      ),
    },
    {
      id: "hud",
      h: "HUD, x-ray and a clean picture",
      body: (
        <>
          <T
            label="HUD commands"
            head={["Command", "What it does", "Cheats"]}
            rows={[
              [
                c("cl_draw_only_deathnotices 1"),
                "Leaves the crosshair and kill feed. Valve's help text says it is for making movies",
                "No",
              ],
              [c("cl_drawhud 0"), "Hides the whole HUD", "Yes"],
              [c("cl_drawhud_force_radar -1"), "Never draws the radar. 1 draws it even with the HUD off", "No"],
              [c("cl_drawhud_force_deathnotices 1"), "Kill feed even with the HUD off", "No"],
              [c("spec_show_xray 0"), "Turns off player outlines through walls. The default is 1", "No"],
              [
                c("cl_show_observer_crosshair 2"),
                "Shows the watched player's own crosshair. 0 is off, 1 is friends and party only",
                "No",
              ],
              [c("cl_trueview_show_status 0"), "Hides the TrueView text", "No"],
              [c("cl_spec_show_bindings 0"), "Hides the key hints", "No"],
              [c("r_show_build_info 0"), "Hides the build number", "No"],
              [c("r_drawviewmodel 0"), "Hides the gun", "Yes"],
            ]}
          />
          <p>
            For a recording we use <code>demo_ui_mode 0</code>, <code>cl_draw_only_deathnotices 1</code> and{" "}
            <code>spec_show_xray 0</code>. Set <code>cl_draw_only_deathnotices</code> back to 0 before you play a match,
            or your HUD may stay hidden. CS2 remembers <code>spec_show_xray</code>, so put that back to 1 if you use it.
            The rest of the job is in <G to="cs2-demo-to-mp4">CS2 demo to MP4</G>.
          </p>
          <h3>TrueView</h3>
          <p>
            Valve added TrueView in November 2025. It replays what the player's own game predicted, so shots line up
            better with what they saw. <code>cl_demo_predict 0</code> turns it off, 1 uses it when the demo and the game
            version match, and 2 forces it. Recoil and blood can still show a frame or two late, which you notice in
            slow motion.
          </p>
        </>
      ),
    },
    {
      id: "voice",
      h: "Hearing the players",
      body: (
        <>
          <p>
            FACEIT demos carry voice chat. Valve's Premier and matchmaking demos don't, so no command will bring it back
            there.
          </p>
          <Cmd>{`tv_listen_voice_indices -1
tv_listen_voice_indices_h -1`}</Cmd>
          <p>
            That turns on everybody. For one team, put a number in place of -1 on the first line: 31 is slots 1 to 5,
            992 is slots 6 to 10. Slot 1 is worth 1, slot 2 is 2, slot 3 is 4, each next slot doubles, and you add up
            the ones you want. The slot order is not the scoreboard order, so step through <code>spec_player 1</code>,{" "}
            <code>spec_player 2</code> to see who is where. If you hear nothing, check that <code>voice_modenable</code>{" "}
            is 1.
          </p>
        </>
      ),
    },
    {
      id: "gone",
      h: "Gone, hidden or changed",
      body: (
        <>
          <T
            label="Commands that changed or are gone"
            head={["Command", "Today"]}
            rows={[
              [
                c("record"),
                "Still there, but it needs sv_cheats 1 now, so you can't use it in Premier, on FACEIT or on any normal server",
              ],
              [c("startmovie, endmovie"), "Hidden in the retail game"],
              [c("demoui2"), "Gone"],
              [c("demo_restart"), "Gone. Use demo_gototick 0"],
              [c("playcast"), "Plays a live broadcast. It does not open match share codes; csgo_download_match does"],
              [c("spec_lock_to_accountid"), "Hidden in the retail game"],
            ]}
          />
          <p>
            If you used <code>record</code> for your own matches, download them from Watch, Your Matches instead.{" "}
            <G to="cs2-demo-folder">Where CS2 saves demos</G> has the steps.
          </p>
        </>
      ),
    },
  ],
  related: ["cs2-demo-to-mp4", "cs2-demo-folder", "cs2-montage"],
  sources: [["Counter-Strike 2 update notes (Valve)", "https://www.counter-strike.net/news/updates"]],
};
