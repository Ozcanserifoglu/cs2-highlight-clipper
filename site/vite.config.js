import react from "@vitejs/plugin-react";
import { copyFileSync } from "node:fs";
import { defineConfig } from "vite";

// SITE_URL is the address the site is served at, ending in a slash. The Pages
// workflow takes it from the repository's Pages settings, so it follows a
// custom domain once one is set there. It ends up in the canonical link, the
// social preview tags, robots.txt and sitemap.xml.
let siteUrl = process.env.SITE_URL || "https://ozcanserifoglu.github.io/cs2-highlight-clipper/";
if (!siteUrl.endsWith("/")) siteUrl += "/";

// The screenshot is the one the README shows, so the two never drift apart.
// It is copied into public/ (and ignored by git there) before each build.
function appScreenshot() {
  return {
    name: "app-screenshot",
    config() {
      copyFileSync(new URL("../docs/screenshot.png", import.meta.url), new URL("./public/screenshot.png", import.meta.url));
    },
  };
}

function siteAddress() {
  return {
    name: "site-address",
    transformIndexHtml: (html) => html.replaceAll("{{SITE_URL}}", siteUrl),
    generateBundle(options) {
      if (options.dir && options.dir.endsWith("dist-ssr")) return;
      this.emitFile({
        type: "asset",
        fileName: "robots.txt",
        source: `User-agent: *\nAllow: /\n\nSitemap: ${siteUrl}sitemap.xml\n`,
      });
      this.emitFile({
        type: "asset",
        fileName: "sitemap.xml",
        source: `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n  <url><loc>${siteUrl}</loc></url>\n</urlset>\n`,
      });
    },
  };
}

export default defineConfig({
  // Relative paths, so the same build works under /cs2-highlight-clipper/ on
  // github.io and at the root of a custom domain.
  base: "./",
  plugins: [react(), appScreenshot(), siteAddress()],
});
