import react from "@vitejs/plugin-react";
import { mkdirSync } from "node:fs";
import sharp from "sharp";
import { defineConfig } from "vite";
import { siteUrl } from "./site-config.js";
import { homeHead } from "./src/seo.js";

const REPO = "Ozcanserifoglu/cs2-highlight-clipper";
const SHOT_WIDTHS = [480, 760, 1180, 1360];

// The site keeps its own app screenshot (screenshot/app.png), taken from the
// public test demo with made-up player names, so no real player shows on the
// page. Before each build it is written into public/shots/ (ignored by git) as
// AVIF and WebP in a few widths, plus a PNG for browsers that take neither.
async function writeScreenshots() {
  const src = new URL("./screenshot/app.png", import.meta.url).pathname;
  const dir = new URL("./public/shots/", import.meta.url).pathname;
  mkdirSync(dir, { recursive: true });
  await Promise.all(
    SHOT_WIDTHS.flatMap((w) => {
      const img = () => sharp(src).resize({ width: w, withoutEnlargement: true });
      return [
        img().avif({ quality: 55 }).toFile(`${dir}screenshot-${w}.avif`),
        img().webp({ quality: 78 }).toFile(`${dir}screenshot-${w}.webp`),
        ...(w === 1360 ? [img().png({ compressionLevel: 9, palette: true }).toFile(`${dir}screenshot-${w}.png`)] : []),
      ];
    }),
  );
}

// The latest release, asked for once per build so the page itself never calls
// GitHub. A failed lookup leaves the buttons on the releases page.
async function latestRelease() {
  try {
    const url = `https://api.github.com/repos/${REPO}/releases/latest`;
    const headers = { Accept: "application/vnd.github+json" };
    let r = process.env.GITHUB_TOKEN
      ? await fetch(url, { headers: { ...headers, Authorization: `Bearer ${process.env.GITHUB_TOKEN}` } })
      : null;
    if (!r || r.status === 401) r = await fetch(url, { headers });
    if (!r.ok) throw new Error(`GitHub answered ${r.status}`);
    const rel = await r.json();
    const exe = (rel.assets || []).find((a) => /\.exe$/i.test(a.name));
    if (!exe) throw new Error("no .exe in the latest release");
    return { href: exe.browser_download_url, version: String(rel.tag_name).replace(/^v/, ""), mb: Math.round(exe.size / 1048576) };
  } catch (e) {
    console.warn(`latest release not found, linking the releases page instead (${e.message})`);
    return null;
  }
}

// The dev server shows the home page only, so it gets that page's <head>. In
// a build prerender.js fills the marker, once per page.
const devHead = { name: "dev-head", apply: "serve", transformIndexHtml: (html) => html.replace("<!--head-->", homeHead(siteUrl)) };

export default defineConfig(async ({ isSsrBuild }) => {
  if (!isSsrBuild) await writeScreenshots();
  const release = await latestRelease();
  return {
    // The site lives at the root of its own domain.
    base: "/",
    define: { __LATEST_RELEASE__: JSON.stringify(release) },
    plugins: [react(), devHead],
  };
});
