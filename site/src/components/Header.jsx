import articles from "../articles/index.js";
import Logo from "./Logo.jsx";

const links = [
  ["#features", "Features"],
  ["#how", "How it works"],
  ["#privacy", "Privacy"],
  ["#faq", "FAQ"],
];

// On the home page the links jump within the page; on the guides they lead back to it.
export default function Header({ release, home = false }) {
  const base = home ? "" : "/";
  return (
    <header className="top">
      <div className="wrap">
        <a className="logo" href={home ? "#top" : "/"} aria-label="CS Clipper home">
          <Logo />
        </a>
        <nav aria-label="Main">
          {links.map(([href, label]) => (
            <a key={href} className="hide-s" href={base + href}>
              {label}
            </a>
          ))}
          {articles.length > 0 && <a href="/guides/">Guides</a>}
          <a className="btn main small" href={release.href}>
            Download
          </a>
        </nav>
      </div>
    </header>
  );
}
