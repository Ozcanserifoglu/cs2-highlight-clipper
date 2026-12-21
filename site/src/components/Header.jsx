import Logo from "./Logo.jsx";

const links = [
  ["#features", "Features"],
  ["#how", "How it works"],
  ["#privacy", "Privacy"],
  ["#faq", "FAQ"],
];

export default function Header({ release }) {
  return (
    <header className="top">
      <div className="wrap">
        <a className="logo" href="#top" aria-label="cs2clip home">
          <Logo />
          cs2clip
        </a>
        <nav aria-label="Sections">
          {links.map(([href, label]) => (
            <a key={href} className="hide-s" href={href}>
              {label}
            </a>
          ))}
          <a className="btn main small" href={release.href}>
            Download
          </a>
        </nav>
      </div>
    </header>
  );
}
