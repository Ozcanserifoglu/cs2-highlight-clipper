import { REPO_URL } from "../data.jsx";

export default function Privacy() {
  return (
    <section className="band privacy" id="privacy">
      <div className="wrap">
        <h2>Your demos and clips stay on your PC</h2>
        <p>
          You can use CS Clipper without an account. Your Steam details and settings are then cleared each time you close
          it. The app never uploads your demos or clips.
        </p>
        <div className="cols">
          <div>
            <h3>Steam details</h3>
            <p>
              To find your matches the app needs your SteamID and a match history code. Without an account it keeps
              them in memory until you close it. With one they are saved in <code>account.toml</code> in your own app
              folder (<code>%APPDATA%\cs2clip</code>) and in your account. The app never prints the code and strips it
              from error messages. You can revoke it on Steam at any time.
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
            <h3>Your account</h3>
            <p>
              An account is optional and has no password: you sign in with a code sent to your e-mail. We store your
              e-mail address and, encrypted, your SteamID, match history code, last share code and clip settings. That
              is what brings them back when you open the app again or use another PC.
            </p>
            <p>
              The data is kept at Cloudflare, in the EU, and Resend sends the e-mails with the codes. When you ask for a
              code we keep a hash of your network address for a day, to stop abuse, and not the address itself.
            </p>
            <p>
              News about new versions is a separate choice. It is off until you turn it on, and you can turn it off again
              in the app.
            </p>
            <p>
              <b>Delete account</b> in the app deletes your e-mail and everything stored with it. A backup of the
              database can hold it for a short time after that. The{" "}
              <a href={`${REPO_URL}/tree/main/account`}>server's code is public</a>.
            </p>
          </div>
          <div>
            <h3>What it connects to</h3>
            <p>
              Steam, that small server and Valve's demo servers, to find and download your matches. GitHub, once at
              start, to see if there is a newer version, and once more to download ffmpeg before your first recording.
              The account server, only if you sign in with your e-mail. When you sign in through Steam, your browser
              comes back by way of csclipper.com, which passes your SteamID on to the app and does not save it. That is the whole list, and the{" "}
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
