// Finishes dist/ after the two Vite builds:
// - writes one HTML file per page, with the text and the <head> already in it.
//   Nothing on the site needs React in the browser, so the pages are plain
//   HTML and the script that the dev server uses is left out
// - adds the few lines that play the clips to the page that has them
// - inlines the stylesheet, so nothing holds back the first paint
// - preloads the headline font
// - writes 404.html, which GitHub Pages serves with a real 404 status
// - writes robots.txt, sitemap.xml, llms.txt and the share image of each guide
import { execFileSync } from "node:child_process";
import { mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { llmsText } from "./llms.js";
import { shareImage } from "./share-image.js";
import { INDEXNOW_KEY, siteUrl } from "./site-config.js";
import { playClips } from "./src/clips.js";

const dist = (p) => new URL(`./dist/${p}`, import.meta.url);
const { pages } = await import(new URL("./dist-ssr/entry-server.js", import.meta.url));

let html = readFileSync(dist("index.html"), "utf8");
for (const mark of ["<!--app-->", "<!--head-->"]) {
  if (!html.includes(mark)) throw new Error(`dist/index.html has no ${mark} marker`);
}

// Inline the CSS.
const cssLink = html.match(/<link rel="stylesheet"[^>]*href="(\/assets\/[^"]+\.css)"[^>]*>/);
if (!cssLink) throw new Error("no stylesheet link in dist/index.html");
const css = readFileSync(dist(cssLink[1].slice(1)), "utf8");
html = html.replace(cssLink[0], () => `<style>${css}</style>`);

// Preload the self hosted font that the headline uses.
const font = readdirSync(dist("assets")).find((f) => f.endsWith(".woff2"));
const preload = font ? `\n<link rel="preload" href="/assets/${font}" as="font" type="font/woff2" crossorigin>` : "";

// Leave the script out.
const script = html.match(/<script type="module" crossorigin src="(\/assets\/[^"]+)"><\/script>\n?/);
if (!script) throw new Error("no script tag in dist/index.html");
html = html.replace(script[0], "");
rmSync(dist(script[1].slice(1)));

const withClips = (body) => (body.includes("data-clip") ? `${body}<script>(${playClips})()</script>` : body);

const list = pages(siteUrl);
for (const p of list) {
  const file = p.path === "" || p.path.endsWith("/") ? `${p.path}index.html` : p.path;
  mkdirSync(new URL(".", dist(file)), { recursive: true });
  writeFileSync(
    dist(file),
    html
      .replace("<!--head-->", () => p.head + preload)
      .replace("<!--app-->", () => withClips(p.body)),
  );
  if (p.og) await shareImage(p.og.text, dist(`og/${p.og.slug}.png`));
}

// Date of the last commit that changed the home page. Left out when git
// cannot tell (for example a shallow clone).
function homeChanged() {
  try {
    const root = new URL("..", import.meta.url).pathname;
    const paths = [
      "site/index.html",
      "site/src/App.jsx",
      "site/src/data.jsx",
      "site/src/seo.js",
      "site/src/articles/index.js",
      "site/src/components",
      ":(exclude)site/src/components/Article.jsx",
      ":(exclude)site/src/components/GuidesIndex.jsx",
      ":(exclude)site/src/components/NotFound.jsx",
      "site/screenshot",
      "site/public/clips",
    ];
    return execFileSync("git", ["log", "-1", "--format=%cs", "--", ...paths], { cwd: root }).toString().trim();
  } catch {
    return "";
  }
}

const urls = list
  .filter((p) => !p.hidden)
  .map((p) => {
    const day = p.lastmod || homeChanged();
    return `  <url><loc>${siteUrl}${p.path}</loc>${day ? `<lastmod>${day}</lastmod>` : ""}</url>`;
  });
writeFileSync(
  dist("sitemap.xml"),
  `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${urls.join("\n")}\n</urlset>\n`,
);
writeFileSync(dist("robots.txt"), `User-agent: *\nAllow: /\n\nSitemap: ${siteUrl}sitemap.xml\n`);
writeFileSync(dist("llms.txt"), llmsText(siteUrl, list));
writeFileSync(dist(`${INDEXNOW_KEY}.txt`), INDEXNOW_KEY);

rmSync(new URL("./dist-ssr", import.meta.url), { recursive: true });
console.log(`prerendered ${list.length} pages`);
