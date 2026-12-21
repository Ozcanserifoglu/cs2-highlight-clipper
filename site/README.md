# Website

The product page, written in React and built with Vite. The build renders the page to HTML ahead of time, so the text is there before any script runs.

```
cd site
npm install
npm run dev      # local preview with live reload
npm run build    # static files in site/dist
```

`.github/workflows/pages.yml` builds it and publishes `site/dist` to GitHub Pages on every push to main that touches `site/`. Any other static host works too: point it at `site`, run `npm run build` and serve `dist`. Set `SITE_URL` to the address it will live at, ending in a slash, so the preview tags and the sitemap use it.

Page text lives in `src/data.jsx` and in the components under `src/components`. The app screenshot comes from `docs/screenshot.png`.
