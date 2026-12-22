import { REPO_URL } from "../data.jsx";

// The build writes the app screenshot in these widths (vite.config.js).
const SHOT_WIDTHS = [480, 760, 1180, 1360];
const SHOT_SIZES = "(min-width: 1300px) 1180px, 92vw";
const shotSet = (ext) => SHOT_WIDTHS.map((w) => `/shots/screenshot-${w}.${ext} ${w}w`).join(", ");

function WindowsMark() {
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <path
        d="M3 4.5l7.5-1v8H3zM11.5 3.4L21 2v9.5h-9.5zM3 12.5h7.5v8L3 19.5zM11.5 12.5H21V22l-9.5-1.4z"
        fill="currentColor"
      />
    </svg>
  );
}

export function DownloadButton({ release, children = "Download for Windows", icon = false }) {
  return (
    <a className="btn main" href={release.href}>
      {icon && <WindowsMark />}
      {children}
    </a>
  );
}

export default function Hero({ release }) {
  const meta = release.version
    ? `Version ${release.version}, ${release.mb} MB. Free and open source. Windows 10 and 11, no installer.`
    : "Free and open source. Windows 10 and 11. One file, no installer.";
  return (
    <section className="band hero">
      <div className="wrap">
        <div className="hero-text">
          <h1>Your best CS2 rounds, found in the demo and cut into clips</h1>
          <p className="lead">
            CS Clipper is a free CS2 clip maker for Windows. It reads your match demos and ranks every clutch, multikill
            and clean peek by how well you played it. Then it records the ones you pick from your eyes, and good shots from the victim's side too, and hands you finished videos. It all runs on your own PC, with nothing uploaded and no limit on
            clips.
          </p>
          <div className="actions">
            <DownloadButton release={release} icon />
            <a className="btn ghost" href={REPO_URL}>
              Source on GitHub
            </a>
          </div>
          <p className="meta">{meta}</p>
        </div>
        <div className="hero-shot">
          <div className="window">
            <div className="window-bar" aria-hidden="true">
              <i />
              <i />
              <i />
              <span>CS Clipper</span>
            </div>
            <picture>
              <source type="image/avif" srcSet={shotSet("avif")} sizes={SHOT_SIZES} />
              <source type="image/webp" srcSet={shotSet("webp")} sizes={SHOT_SIZES} />
              <img
                src="/shots/screenshot-1360.png"
                width="1360"
                height="860"
                fetchPriority="high"
                decoding="async"
                alt="CS Clipper with a Mirage demo open: players on the left, 24 ranked moments in the middle, and the score breakdown of the best one on the right"
              />
            </picture>
          </div>
        </div>
      </div>
    </section>
  );
}
