import { renderToStaticMarkup } from "react-dom/server";
import App from "./App.jsx";
import articles from "./articles/index.js";
import Article from "./components/Article.jsx";
import GuidesIndex from "./components/GuidesIndex.jsx";
import NotFound from "./components/NotFound.jsx";
import { articleHead, guidesHead, guidesIndex, home, homeHead, notFoundHead } from "./seo.js";

// Every page of the site, as plain HTML.
export function pages(site) {
  const list = [
    { path: "", name: "Home page", about: home.description, head: homeHead(site), body: renderToStaticMarkup(<App />) },
    { path: "404.html", head: notFoundHead, hidden: true, body: renderToStaticMarkup(<NotFound />) },
  ];
  if (articles.length) {
    const newest = articles.map((a) => a.updated).sort().at(-1);
    list.push({
      path: "guides/",
      name: "All guides",
      about: guidesIndex.description,
      head: guidesHead(site),
      lastmod: newest,
      body: renderToStaticMarkup(<GuidesIndex />),
    });
    for (const a of articles) {
      list.push({
        path: `guides/${a.slug}/`,
        name: a.h1,
        about: a.description,
        head: articleHead(site, a),
        lastmod: a.updated,
        og: { slug: a.slug, text: a.og || a.h1 },
        body: renderToStaticMarkup(<Article article={a} />),
      });
    }
  }
  return list;
}
