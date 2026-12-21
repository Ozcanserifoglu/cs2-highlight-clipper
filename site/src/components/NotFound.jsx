import Logo from "./Logo.jsx";
import { LATEST_URL } from "../data.jsx";

export default function NotFound() {
  return (
    <>
      <header className="top">
        <div className="wrap">
          <a className="logo" href="/" aria-label="CS Clipper home">
            <Logo />
            CS Clipper
          </a>
        </div>
      </header>
      <main className="band missing">
        <div className="wrap">
          <h1>There is no page at this address</h1>
          <p className="lead">The link may be old or mistyped. Everything about CS Clipper is on the main page.</p>
          <div className="actions">
            <a className="btn main" href="/">
              Go to the main page
            </a>
            <a className="btn ghost" href={LATEST_URL}>
              Download for Windows
            </a>
          </div>
        </div>
      </main>
    </>
  );
}
