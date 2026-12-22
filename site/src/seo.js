// Everything that goes into <head>, for every page of the site. The build
// (prerender.js) and the dev server (vite.config.js) both use it.

export const BRAND = "CS Clipper";
const REPO_URL = "https://github.com/Ozcanserifoglu/cs2-highlight-clipper";

export const home = {
  title: "Free CS2 Clip Maker for Your Match Demos | CS Clipper",
  description:
    "CS Clipper is a free CS2 clip maker for Windows. It reads your match demos, ranks every clutch, multikill and clean peek, and records the best ones as videos.",
  social: "Finds your clutches, multikills and clean peeks, films them from both sides and makes the videos. Free, on your own PC.",
};

export const guidesIndex = {
  title: "CS2 Demo and Clip Guides | CS Clipper",
  description:
    "Guides for getting clips out of Counter-Strike 2: demo commands, where demos are saved, turning a .dem into an MP4, FACEIT demo crashes and vertical video.",
};

const esc = (s) => s.replaceAll("&", "&amp;").replaceAll('"', "&quot;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
const ld = (graph) =>
  `<script type="application/ld+json">\n${JSON.stringify({ "@context": "https://schema.org", "@graph": graph }).replaceAll("<", "\\u003c")}\n</script>`;

const org = (site) => ({
  "@type": "Organization",
  "@id": `${site}#org`,
  name: BRAND,
  url: site,
  logo: `${site}apple-touch-icon.png`,
  sameAs: [REPO_URL],
});

function tags({ title, description, url, type, socialTitle, socialText, image, imageAlt, extra = "" }) {
  return `<title>${esc(title)}</title>
<meta name="description" content="${esc(description)}">
<link rel="canonical" href="${url}">
<meta property="og:type" content="${type}">
<meta property="og:site_name" content="${BRAND}">
<meta property="og:title" content="${esc(socialTitle)}">
<meta property="og:description" content="${esc(socialText)}">
<meta property="og:url" content="${url}">
<meta property="og:image" content="${image}">
<meta property="og:image:type" content="image/png">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="${esc(imageAlt)}">
<meta property="og:locale" content="en_US">
${extra}<meta name="twitter:card" content="summary_large_image">
<meta name="twitter:title" content="${esc(socialTitle)}">
<meta name="twitter:description" content="${esc(socialText)}">
<meta name="twitter:image" content="${image}">
<meta name="twitter:image:alt" content="${esc(imageAlt)}">`;
}

export function homeHead(site) {
  return `${tags({
    title: home.title,
    description: home.description,
    url: site,
    type: "website",
    socialTitle: "CS Clipper: CS2 highlight clips from your demos",
    socialText: home.social,
    image: `${site}og.png`,
    imageAlt: "CS Clipper with a demo open and its moments ranked by score",
  })}
${ld([
  org(site),
  {
    "@type": "WebSite",
    "@id": `${site}#website`,
    name: BRAND,
    alternateName: ["CSClipper", "csclipper.com"],
    url: site,
    inLanguage: "en",
    publisher: { "@id": `${site}#org` },
  },
  {
    "@type": "SoftwareApplication",
    "@id": `${site}#app`,
    name: BRAND,
    description: home.description,
    url: site,
    applicationCategory: "MultimediaApplication",
    operatingSystem: "Windows 10, Windows 11",
    downloadUrl: `${REPO_URL}/releases/latest`,
    screenshot: `${site}shots/screenshot-1360.png`,
    license: "https://opensource.org/licenses/MIT",
    isAccessibleForFree: true,
    offers: { "@type": "Offer", price: "0", priceCurrency: "USD" },
    publisher: { "@id": `${site}#org` },
  },
])}`;
}

const crumbs = (site, trail) => ({
  "@type": "BreadcrumbList",
  itemListElement: trail.map(([name, path], i) => ({
    "@type": "ListItem",
    position: i + 1,
    name,
    item: `${site}${path}`,
  })),
});

export function guidesHead(site) {
  return `${tags({
    title: guidesIndex.title,
    description: guidesIndex.description,
    url: `${site}guides/`,
    type: "website",
    socialTitle: "CS2 demo and clip guides",
    socialText: guidesIndex.description,
    image: `${site}og.png`,
    imageAlt: "CS Clipper with a demo open and its moments ranked by score",
  })}
${ld([org(site), crumbs(site, [["Home", ""], ["Guides", "guides/"]])])}`;
}

export function articleHead(site, a) {
  const url = `${site}guides/${a.slug}/`;
  const image = `${site}og/${a.slug}.png`;
  return `${tags({
    title: `${a.title} | ${BRAND}`,
    description: a.description,
    url,
    type: "article",
    socialTitle: a.h1,
    socialText: a.description,
    image,
    imageAlt: a.h1,
    extra: `<meta property="article:published_time" content="${a.published}">\n<meta property="article:modified_time" content="${a.updated}">\n`,
  })}
${ld([
  org(site),
  {
    "@type": "BlogPosting",
    "@id": `${url}#article`,
    headline: a.h1,
    description: a.description,
    image: [image],
    datePublished: a.published,
    dateModified: a.updated,
    inLanguage: "en",
    mainEntityOfPage: url,
    author: { "@id": `${site}#org` },
    publisher: { "@id": `${site}#org` },
  },
  crumbs(site, [["Home", ""], ["Guides", "guides/"], [a.h1, `guides/${a.slug}/`]]),
])}`;
}

// llms.txt: the site in short, for AI tools that look for it. `list` is the
// same page list that the sitemap is made from.
export function llmsText(site, list) {
  const line = (p) => `- [${p.name}](${site}${p.path}): ${p.about}`;
  const shown = list.filter((p) => !p.hidden);
  const guides = shown.filter((p) => p.path.startsWith("guides/"));
  return `# ${BRAND}

> ${home.description}

The app runs on Windows 10 and 11, on your own PC. It is free and open source under the MIT license, and it uploads no demos or clips. Clips have no sound yet, and CS2 has to stay on screen while it records. ${BRAND} is not affiliated with Valve.

## Site

${shown.filter((p) => !guides.includes(p)).map(line).join("\n")}
- [Source code and manual](${REPO_URL}): the code, the readme and how moments are scored.
- [Download](${REPO_URL}/releases/latest): the latest Windows version.
${guides.length ? `\n## Guides\n\n${guides.map(line).join("\n")}\n` : ""}`;
}

export const notFoundHead = `<title>Page not found | ${BRAND}</title>\n<meta name="robots" content="noindex">`;
