// The 1200x630 picture that shows when a guide is shared: logo, headline and
// address, in the site's own colours and font.
import { mkdirSync, readFileSync } from "node:fs";
import sharp from "sharp";

const fontfile = new URL("../assets/fonts/FinlandicaHeadline-ExtraBold.ttf", import.meta.url).pathname;
const logo = readFileSync(new URL("../packaging/logo/lockup-dark.svg", import.meta.url));
const esc = (s) => s.replaceAll("&", "&amp;").replaceAll("<", "&lt;");

const words = (text, colour, size, width) =>
  sharp({
    text: { text: `<span foreground="${colour}">${esc(text)}</span>`, font: `Finlandica Headline, Ultra-Bold ${size}`, fontfile, width, rgba: true, dpi: 72, spacing: 4 },
  })
    .png()
    .toBuffer({ resolveWithObject: true });

export async function shareImage(text, file) {
  mkdirSync(new URL(".", file), { recursive: true });
  const headline = await words(text, "#f1e4cc", 78, 1040);
  const address = await words("csclipper.com", "#c3ad8f", 34, 500);
  const mark = await sharp(logo, { density: 200 }).resize({ height: 84 }).png().toBuffer();
  const back = Buffer.from(
    '<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="630"><rect width="1200" height="630" fill="#17120e"/><rect width="1200" height="12" fill="#ef7a45"/></svg>',
  );
  await sharp(back)
    .composite([
      { input: mark, left: 80, top: 70 },
      { input: headline.data, left: 80, top: Math.max(180, Math.round(340 - headline.info.height / 2)) },
      { input: address.data, left: 80, top: 540 },
    ])
    .png({ palette: true, compressionLevel: 9 })
    .toFile(file.pathname);
}
