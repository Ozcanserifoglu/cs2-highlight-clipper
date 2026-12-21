import { useEffect, useState } from "react";
import { LATEST_URL, REPO } from "./data.jsx";

// Asks GitHub for the latest release once, so every download button points at
// the .exe itself and the page can show the version and size. Until the answer
// comes (or if it never does) the buttons open the releases page.
export function useLatestRelease() {
  const [release, setRelease] = useState({ href: LATEST_URL, version: null, mb: null });

  useEffect(() => {
    let live = true;
    fetch(`https://api.github.com/repos/${REPO}/releases/latest`, {
      headers: { Accept: "application/vnd.github+json" },
    })
      .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
      .then((rel) => {
        const exe = (rel.assets || []).find((a) => /\.exe$/i.test(a.name));
        if (!exe || !live) return;
        setRelease({
          href: exe.browser_download_url,
          version: String(rel.tag_name).replace(/^v/, ""),
          mb: Math.round(exe.size / 1048576),
        });
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, []);

  return release;
}
