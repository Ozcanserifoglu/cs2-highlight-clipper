import { REPO_URL } from "../data.jsx";

export default function Privacy() {
  return (
    <section className="band privacy" id="privacy">
      <div className="wrap">
        <h2>Your keys stay on your PC</h2>
        <p>CS Clipper has no server and no account. It does not send your demos, clips or settings anywhere.</p>
        <div className="cols">
          <div>
            <h3>Steam details</h3>
            <p>
              To fetch your matches the app needs a Steam Web API key and a match history code. Both are saved in{" "}
              <code>account.toml</code> in your own app folder (<code>%APPDATA%\cs2clip</code>) and sent only to Steam. The app
              never prints them and strips them from error messages. You can revoke either one on Steam at any time.
            </p>
            <p>It never asks for your Steam password and does not need a second Steam account.</p>
          </div>
          <div>
            <h3>What it connects to</h3>
            <p>
              Steam's Web API and Valve's demo servers, to find and download your matches. GitHub, once at start, to see if
              there is a newer version, and once more to download ffmpeg before your first recording. That is the whole list, and the{" "}
              <a href={REPO_URL}>source code</a> is public if you want to check.
            </p>
            <p>
              This website uses Google Analytics, loaded through Google Tag Manager, to count visits and see where
              visitors come from. Google sets cookies for that. The app itself sends nothing to Google.
            </p>
          </div>
        </div>
      </div>
    </section>
  );
}
