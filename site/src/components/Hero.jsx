import { REPO_URL } from "../data.jsx";

function WindowsMark() {
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <path d="M3 4.5l7.5-1v8H3zM11.5 3.4L21 2v9.5h-9.5zM3 12.5h7.5v8L3 19.5zM11.5 12.5H21V22l-9.5-1.4z" fill="currentColor" />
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
            CS Clipper reads your match demos and ranks every clutch, multikill and clean peek by how well you played it. Then
            it records each one from your eyes and from the player you killed, and hands you finished videos. It all runs on
            your own PC, with nothing uploaded and no limit on clips.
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
            <img
              src="./screenshot.png"
              width="1360"
              height="860"
              alt="CS Clipper with a Mirage demo open: players on the left, 24 ranked moments in the middle, and the score breakdown of the best one on the right"
            />
          </div>
        </div>
      </div>
    </section>
  );
}
