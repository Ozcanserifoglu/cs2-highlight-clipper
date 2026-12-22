import { REPO_URL } from "../data.jsx";

export default function Privacy() {
  return (
    <section className="band privacy" id="privacy">
      <div className="wrap">
        <h2>Your demos and clips stay on your PC</h2>
        <p>There is no CS Clipper account, and the app does not upload your demos, clips or settings.</p>
        <div className="cols">
          <div>
            <h3>Steam details</h3>
            <p>
              To find your matches the app needs your SteamID and a match history code. Both are saved in{" "}
              <code>account.toml</code> in your own app folder (<code>%APPDATA%\cs2clip</code>). The app never prints
              the code and strips it from error messages. You can revoke it on Steam at any time.
            </p>
            <p>
              Steam only answers these match lookups if they carry a Web API key. A small CS Clipper server holds one so
              that you do not have to make your own. It passes your SteamID, match history code and last share code to
              Steam, returns the answer and stores nothing. Its{" "}
              <a href={`${REPO_URL}/tree/main/relay`}>code is public</a> too.
            </p>
            <p>It never asks for your Steam password and does not need a second Steam account.</p>
          </div>
          <div>
            <h3>What it connects to</h3>
            <p>
              Steam, that small server and Valve's demo servers, to find and download your matches. GitHub, once at
              start, to see if there is a newer version, and once more to download ffmpeg before your first recording.
              That is the whole list, and the <a href={REPO_URL}>source code</a> is public if you want to check.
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
