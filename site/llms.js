import { BRAND, home, REPO_URL } from "./src/seo.js";

// llms.txt: the site in short, for AI tools that look for it. `list` is the
// same page list that the sitemap is made from.
export function llmsText(site, list) {
  const line = (p) => `- [${p.name}](${site}${p.path}): ${p.about}`;
  const shown = list.filter((p) => !p.hidden);
  const guides = shown.filter((p) => p.path.startsWith("guides/"));
  return `# ${BRAND}

> ${home.description}

The app runs on Windows 10 and 11, on your own PC. It is free and open source under the MIT license, and it uploads no demos or clips. Clips come with CS2's own sound. CS2 has to stay on screen while it records. ${BRAND} is not affiliated with Valve.

## Site

${shown.filter((p) => !guides.includes(p)).map(line).join("\n")}
- [Source code and manual](${REPO_URL}): the code, the readme and how moments are scored.
- [Download](${REPO_URL}/releases/latest): the latest Windows version.
${guides.length ? `\n## Guides\n\n${guides.map(line).join("\n")}\n` : ""}`;
}
