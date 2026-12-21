// Puts the rendered page into dist/index.html, so the text is there before any
// script runs: search engines and link previews read it, and React only takes
// over the markup in the browser.
import { readFileSync, rmSync, writeFileSync } from "node:fs";

const dist = new URL("./dist/index.html", import.meta.url);
const { render } = await import(new URL("./dist-ssr/entry-server.js", import.meta.url));

const html = readFileSync(dist, "utf8");
if (!html.includes("<!--app-->")) throw new Error("dist/index.html has no <!--app--> marker");
writeFileSync(dist, html.replace("<!--app-->", render()));
rmSync(new URL("./dist-ssr", import.meta.url), { recursive: true });
console.log("prerendered dist/index.html");
