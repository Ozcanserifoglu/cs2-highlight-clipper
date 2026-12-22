// Videos the app made from one real kill, one for each format. They sit in
// public/clips/ with a still each (see the README). src/clips.js plays them
// while they are on screen and runs the button.
const clips = [
  {
    file: "full",
    width: 1280,
    height: 720,
    label: "Full clip: the killer swings out and hits the shot, then the same kill from the victim's view",
    caption: "Full clip in 1920x1080: your view, then each victim's",
  },
  {
    file: "side-by-side",
    width: 1440,
    height: 540,
    label: "Side by side clip: the killer's view on the left, the victim's on the right",
    caption: "Side by side, lined up by tick so both halves show the same instant",
  },
  {
    file: "vertical",
    width: 720,
    height: 1280,
    label: "Vertical clip: the killer's view on top, the victim's below",
    caption: "Vertical in 1080x1920 for TikTok, Shorts and Reels",
  },
];

export default function Clips() {
  return (
    <>
      <div className="outs-head">
        <div>
          <h3>One kill, three videos</h3>
          <p>CS Clipper cut these from a single peek on Dust 2. The player names are made up.</p>
        </div>
        <button className="btn ghost small" type="button" data-clip-toggle hidden>
          Pause clips
        </button>
      </div>
      <div className="outs">
        {clips.map((c) => (
          <figure key={c.file} className={`out-${c.file}`}>
            <video
              src={`/clips/${c.file}.mp4`}
              poster={`/clips/${c.file}.webp`}
              width={c.width}
              height={c.height}
              aria-label={c.label}
              preload="none"
              data-clip
              controls
              muted
              loop
              playsInline
            />
            <figcaption>{c.caption}</figcaption>
          </figure>
        ))}
      </div>
    </>
  );
}
