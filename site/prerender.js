// Finishes dist/ after the two Vite builds:
// - puts the rendered page into index.html, so the text is there before any
//   script runs and React only takes over the markup in the browser
// - inlines the stylesheet, so nothing holds back the first paint
// - moves the script to the end of <body> and preloads the headline font
// - writes 404.html, which GitHub Pages serves with a real 404 status
import { readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";

const dist = (p) => new URL(`./dist/${p}`, import.meta.url);
const { render, renderNotFound } = await import(new URL("./dist-ssr/entry-server.js", import.meta.url));

let html = readFileSync(dist("index.html"), "utf8");
if (!html.includes("<!--app-->")) throw new Error("dist/index.html has no <!--app--> marker");

// Inline the CSS.
const cssLink = html.match(/<link rel="stylesheet"[^>]*href="(\/assets\/[^"]+\.css)"[^>]*>/);
if (!cssLink) throw new Error("no stylesheet link in dist/index.html");
const css = readFileSync(dist(cssLink[1].slice(1)), "utf8");
html = html.replace(cssLink[0], () => `<style>${css}</style>`);

// Preload the self hosted font that the headline uses.
const font = readdirSync(dist("assets")).find((f) => f.endsWith(".woff2"));
if (font) {
  html = html.replace("</title>", `</title>\n<link rel="preload" href="/assets/${font}" as="font" type="font/woff2" crossorigin>`);
}

// Move the module script from <head> to the end of <body>.
const script = html.match(/<script type="module" crossorigin src="[^"]+"><\/script>/);
if (script) html = html.replace(script[0], "").replace("</body>", `${script[0]}\n</body>`);

const page = html.replace("<!--app-->", () => render());
writeFileSync(dist("index.html"), page);

// 404 page: same head and styles, no script, not indexed.
let missing = html
  .replace(/<title>[^<]*<\/title>/, "<title>Page not found | CS Clipper</title>")
  .replace(/<meta name="description"[^>]*>/, '<meta name="robots" content="noindex">')
  .replace(/<link rel="canonical"[^>]*>\n?/, "")
  .replace(/<meta (property="og:|name="twitter:)[^>]*>\n?/g, "")
  .replace(/<script type="application\/ld\+json">[\s\S]*?<\/script>\n?/, "")
  .replace(/<script type="module"[^>]*><\/script>\n?/, "")
  .replace("<!--app-->", () => renderNotFound());
writeFileSync(dist("404.html"), missing);

rmSync(new URL("./dist-ssr", import.meta.url), { recursive: true });
console.log("prerendered dist/index.html and dist/404.html");
