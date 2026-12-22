# Website

The product page for CS Clipper at https://csclipper.com, written in React and built with Vite. The build renders every page to plain HTML, so nothing on the site needs React in the browser.

```
cd site
npm install
npm run dev      # local preview with live reload
npm run build    # static files in site/dist
```

`.github/workflows/pages.yml` builds it and publishes `site/dist` to GitHub Pages on every push to main that touches `site/`. Any other static host works too: point it at `site`, run `npm run build` and serve `dist`. `SITE_URL` (default `https://csclipper.com/`, see `site-config.js`) is the address the canonical links, preview tags and sitemap use. `public/CNAME` names the domain for hosts that read it.

Page text lives in `src/data.jsx` and in the components under `src/components`. The app screenshot is `screenshot/app.png`, taken from the public test demo with made-up player names so no real player appears on the site; each build writes it to `public/shots/` as AVIF and WebP in four widths. The clips on the home page are in `public/clips/`: one real peek, finished by `cs2clip finish` with made-up player names, then shrunk for the web. `src/clips.js` plays them while they are on screen. The build also asks GitHub for the latest release once, so the page itself never calls GitHub, and the workflow builds again after every release. `prerender.js` inlines the CSS and writes `404.html`, `robots.txt`, `sitemap.xml` and `llms.txt`.

`src/seo.js` holds the titles, descriptions and structured data. Guides live in `src/articles`, one file each, and `src/articles/index.js` lists the ones that are published: a guide on that list gets its page under `/guides/`, a line in the sitemap, a share image (`share-image.js`) and a card on the home page. With an empty list the site has no guides section at all. Change `updated` in a guide only when its text really changed, because the sitemap repeats that date.

After each deploy the workflow tells IndexNow (Bing and others) which pages carry today's date. The key in `site-config.js` is public by design; the build writes it to a text file at the root of the site.
