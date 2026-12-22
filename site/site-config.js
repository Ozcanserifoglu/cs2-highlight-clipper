// SITE_URL is the address the site is served at, ending in a slash. It ends up
// in the canonical links, the share tags, robots.txt and sitemap.xml.
let url = process.env.SITE_URL || "https://csclipper.com/";
if (!url.endsWith("/")) url += "/";
export const siteUrl = url;

// Not a secret: IndexNow (Bing, Yandex and others) reads it back from
// https://csclipper.com/<key>.txt to see that the ping comes from the site.
export const INDEXNOW_KEY = "6f7f8d517beca9a9a1cbdf64b6cd64b6";
