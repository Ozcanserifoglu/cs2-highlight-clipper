# Website

The product page for CS Clipper at https://csclipper.com, written in React and built with Vite. The build renders the page to HTML ahead of time, so the text is there before any script runs.

```
cd site
npm install
npm run dev      # local preview with live reload
npm run build    # static files in site/dist
```

`.github/workflows/pages.yml` builds it and publishes `site/dist` to GitHub Pages on every push to main that touches `site/`. Any other static host works too: point it at `site`, run `npm run build` and serve `dist`. `SITE_URL` (default `https://csclipper.com/`) is the address the preview tags and the sitemap use. `public/CNAME` names the domain for hosts that read it.

Page text lives in `src/data.jsx` and in the components under `src/components`. The app screenshot is `screenshot/app.png`, taken from the public test demo with made-up player names so no real player appears on the site; each build writes it to `public/shots/` as AVIF and WebP in four widths. The build also asks GitHub for the latest release once, so the page itself never calls GitHub, and the workflow builds again after every release. `prerender.js` inlines the CSS and writes `404.html`.
