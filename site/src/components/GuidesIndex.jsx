import articles from "../articles/index.js";
import { useLatestRelease } from "../release.js";
import { Footer } from "./Closing.jsx";
import { GuideCards } from "./GuideLinks.jsx";
import Header from "./Header.jsx";

export default function GuidesIndex() {
  return (
    <>
      <Header release={useLatestRelease()} />
      <main className="band">
        <div className="wrap">
          <h1>CS2 demo and clip guides</h1>
          <p className="lead">
            How Counter-Strike 2 demos work and how to get a video out of them. Commands are checked against the current
            game files, and each page says when that was.
          </p>
          <GuideCards list={articles} level="h2" />
        </div>
      </main>
      <Footer />
    </>
  );
}
