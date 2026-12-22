import { Cmd, Ext, G } from "./parts.jsx";

export default {
  slug: "cs2-montage",
  title: "How to Make a CS2 Montage From Your Own Demos",
  h1: "How to make a CS2 montage from your demos",
  description:
    "Make a CS2 montage for free: find the rounds in your demos, film them clean, join them with ffmpeg or the Windows 11 editor, and pick music that stays up.",
  card: "From old demos to a finished montage with free tools, including the music rules that get videos blocked.",
  published: "2026-12-22",
  updated: "2026-12-22",
  intro: (
    <p className="lead">
      Pick eight or ten rounds from your demos, film them all with the same settings, then join them with one ffmpeg
      command or the editor in Windows 11. This works even if you never recorded a match.
    </p>
  ),
  sections: [
    {
      id: "collect",
      h: "Collect more rounds than you need",
      body: (
        <>
          <p>
            Save your demos every week. Valve removes them, and nobody outside Valve knows exactly when.{" "}
            <G to="cs2-demo-folder">Where CS2 saves demos</G> has the folder and the download steps. A month of matches
            is plenty for a first montage.
          </p>
          <p>
            Then look for variety. Three AWP holds in a row bore people, however good each one is. A clutch, a fast
            entry, a silly knife kill and an ace give you something to cut between. Watch each round once from the
            player's view and write down the tick where it starts and where it stops being interesting. Most rounds run
            too long at the end.
          </p>
          <p>
            <a href="/">CS Clipper</a> can do the searching. Its Your best card ranks the moments of every match it has
            read, and Record a montage is made to film the top five and join them, best one last. It has no sound, so
            you lose the shots.
          </p>
        </>
      ),
    },
    {
      id: "film",
      h: "Film them all the same way",
      body: (
        <>
          <p>
            Decide on one resolution and frame rate now, 1920x1080 at 60 for example, and keep to it for every clip. For
            the look:
          </p>
          <Cmd>{`demo_ui_mode 0
cl_draw_only_deathnotices 1
spec_show_xray 0
cl_trueview_show_status 0`}</Cmd>
          <p>
            Want a slow kill? Slow the demo itself with <code>demo_timescale 0.25</code> while you record, because
            stretching a 60 fps clip later only repeats frames. Do that for one or two kills in the whole video.
          </p>
          <p>
            Start each clip two seconds early and stop two seconds late. You need those spare seconds when you cut to
            the music. <G to="cs2-demo-to-mp4">CS2 demo to MP4</G> covers the recording itself.
          </p>
        </>
      ),
    },
    {
      id: "join",
      h: "Join the clips with ffmpeg",
      body: (
        <>
          <p>
            For a straight run of clips you need no editor. Put the names in a text file called <code>list.txt</code>,
            in order:
          </p>
          <Cmd>{`file 'clip1.mp4'
file 'clip2.mp4'
file 'clip3.mp4'`}</Cmd>
          <Cmd>ffmpeg -f concat -safe 0 -i list.txt -c copy montage.mp4</Cmd>
          <p>
            That takes a second and loses no quality, if every clip has the same size, frame rate and codec. If one
            differs, ffmpeg doesn't complain. We joined a wide and a tall clip this way to see, and got a file that
            claims to be wide and turns tall halfway through.
          </p>
          <p>
            Then add a track, with a one second fade at the end of a 60 second video. This replaces the game sound, so
            use an editor if you want both:
          </p>
          <Cmd>
            ffmpeg -i montage.mp4 -i music.mp3 -map 0:v -map 1:a -c:v copy -c:a aac -b:a 192k -af
            "afade=t=out:st=59:d=1" -shortest final.mp4
          </Cmd>
        </>
      ),
    },
    {
      id: "editor",
      h: "Or use the editor in Windows 11",
      body: (
        <>
          <p>
            Windows 11 has Clipchamp, Microsoft's own video editor. Exports up to 1080p are free. Microsoft says its
            standard exports are 30 fps, so half of your 60 fps frames go, which you notice in fast flicks. If you want
            to keep 60, stay with ffmpeg or use an editor that exports at 60.
          </p>
          <p>
            In the edit, put the best round last and the second best first. Cut on kills, let some of them miss the
            beat, and keep footsteps and the last shot audible under the music. Stop when you run out of good rounds.
          </p>
        </>
      ),
    },
    {
      id: "music",
      h: "Music that won't get it blocked",
      body: (
        <>
          <p>
            YouTube says that music from its own{" "}
            <Ext href="https://support.google.com/youtube/answer/3376882?hl=en">Audio Library</Ext> is copyright safe.
            With other songs the owner can block the video, take the ad money or just watch the numbers. This is called
            a claim, and it does not count as a strike.
          </p>
          <p>
            Shorts have a trap. If one runs between one and three minutes and has an active claim, YouTube{" "}
            <Ext href="https://support.google.com/youtube/answer/15424877?hl=en">blocks it everywhere</Ext>, whatever
            the owner wanted. Under a minute that rule doesn't apply, so keep vertical cuts short.
          </p>
          <p>
            As for the game itself, <Ext href="https://store.steampowered.com/video_policy">Valve allows</Ext> videos of
            its games and lets you earn from them through programs like YouTube's, as long as you don't charge people to
            watch.
          </p>
        </>
      ),
    },
    {
      id: "post",
      h: "One montage, several posts",
      body: (
        <p>
          Upload the wide version to YouTube. Then take the single best round, cut it to under a minute and make it{" "}
          <G to="vertical-cs2-clips">vertical</G>.
        </p>
      ),
    },
  ],
  related: ["cs2-demo-to-mp4", "vertical-cs2-clips", "cs2-demo-commands"],
  sources: [
    ["Joining files (ffmpeg FAQ)", "https://ffmpeg.org/faq.html"],
    ["YouTube Audio Library", "https://support.google.com/youtube/answer/3376882?hl=en"],
    ["Content ID claims (YouTube)", "https://support.google.com/youtube/answer/6013276?hl=en"],
    ["Shorts up to three minutes (YouTube)", "https://support.google.com/youtube/answer/15424877?hl=en"],
    [
      "Clipchamp export format (Microsoft)",
      "https://support.microsoft.com/en-us/clipchamp/what-format-is-my-video-exported-in",
    ],
    ["Valve video policy", "https://store.steampowered.com/video_policy"],
  ],
};
