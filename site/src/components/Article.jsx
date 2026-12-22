import articles from "../articles/index.js";
import { useLatestRelease } from "../release.js";
import { Footer } from "./Closing.jsx";
import { GuideCards } from "./GuideLinks.jsx";
import Header from "./Header.jsx";

const day = (iso) =>
  new Date(`${iso}T00:00:00Z`).toLocaleDateString("en-GB", {
    day: "numeric",
    month: "long",
    year: "numeric",
    timeZone: "UTC",
  });

export default function Article({ article: a }) {
  const release = useLatestRelease();
  const related = a.related.map((slug) => articles.find((x) => x.slug === slug)).filter(Boolean);
  return (
    <>
      <Header release={release} />
      <main className="band">
        <div className="wrap doc">
          <nav className="crumbs" aria-label="Breadcrumb">
            <a href="/">Home</a> / <a href="/guides/">Guides</a>
          </nav>
          <article>
            <h1>{a.h1}</h1>
            <p className="meta">
              By the maker of CS Clipper. <time dateTime={a.published}>{day(a.published)}</time>
              {a.updated !== a.published && (
                <>
                  , updated <time dateTime={a.updated}>{day(a.updated)}</time>
                </>
              )}
              .
            </p>
            {a.intro}
            {a.sections.length > 3 && (
              <nav className="toc" aria-label="On this page">
                <b>On this page</b>
                <ul>
                  {a.sections.map((s) => (
                    <li key={s.id}>
                      <a href={`#${s.id}`}>{s.h}</a>
                    </li>
                  ))}
                </ul>
              </nav>
            )}
            {a.sections.map((s) => (
              <section key={s.id} id={s.id}>
                <h2>{s.h}</h2>
                {s.body}
              </section>
            ))}
            {a.sources && (
              <section className="sources">
                <h2>Sources</h2>
                <ul>
                  {a.sources.map(([label, href]) => (
                    <li key={href}>
                      <a href={href} rel="noopener">
                        {label}
                      </a>
                    </li>
                  ))}
                </ul>
              </section>
            )}
          </article>
          {related.length > 0 && (
            <aside>
              <h2>Read next</h2>
              <GuideCards list={related} />
            </aside>
          )}
        </div>
      </main>
      <Footer />
    </>
  );
}
