import articles from "../articles/index.js";

export function GuideCards({ list, level: H = "h3" }) {
  return (
    <ul className="guides">
      {list.map((a) => (
        <li key={a.slug}>
          <a href={`/guides/${a.slug}/`}>
            <H>{a.h1}</H>
            <p>{a.card}</p>
          </a>
        </li>
      ))}
    </ul>
  );
}

export default function GuideLinks() {
  if (!articles.length) return null;
  return (
    <section className="band alt" id="guides">
      <div className="wrap">
        <h2>Guides for CS2 demos and clips</h2>
        <p>
          Written while building the app, and useful without it. <a href="/guides/">All guides</a>
        </p>
        <GuideCards list={articles.slice(0, 6)} />
      </div>
    </section>
  );
}
