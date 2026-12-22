import articles from "../articles/index.js";
import { DownloadButton } from "./Hero.jsx";
import { REPO_URL } from "../data.jsx";

export function Cta({ release }) {
  return (
    <section className="band cta alt">
      <div className="wrap">
        <h2>Find out what your last match was worth</h2>
        <p>Download the program, drop in a demo and see your moments ranked.</p>
        <div className="actions">
          <DownloadButton release={release} />
          <a className="btn ghost" href={`${REPO_URL}#readme`}>
            Read the manual
          </a>
        </div>
      </div>
    </section>
  );
}

export function Footer() {
  return (
    <footer className="band foot">
      <div className="wrap">
        <p>
          CS Clipper is free software under the MIT license.{" "}
          {articles.length > 0 && (
            <>
              <a href="/guides/">Guides</a> ·{" "}
            </>
          )}
          <a href={REPO_URL}>GitHub</a> · <a href={`${REPO_URL}/releases`}>Releases</a> ·{" "}
          <a href={`${REPO_URL}/issues`}>Report a problem</a>
        </p>
        <p>Not affiliated with Valve. Counter-Strike is a trademark of Valve Corporation.</p>
      </div>
    </footer>
  );
}
