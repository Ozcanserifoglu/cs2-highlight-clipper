import { LATEST_URL } from "./data.jsx";

// The latest release is looked up once when the site is built (see
// vite.config.js), so the page makes no request to GitHub and the version is
// already in the HTML. The Pages workflow builds again after every release.
// Without that information the buttons open the releases page.
const built = typeof __LATEST_RELEASE__ === "object" ? __LATEST_RELEASE__ : null;

export function useLatestRelease() {
  return built ? { href: built.href, version: built.version, mb: built.mb } : { href: LATEST_URL, version: null, mb: null };
}
