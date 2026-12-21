#!/bin/sh
# Builds the website into one folder, ready to serve.
#
#   sh site/build.sh [out]
#
# SITE_URL is the address the site is served at, ending in a slash. The Pages
# workflow sets it from the repository's Pages settings, so it follows a custom
# domain once one is set there. It ends up in the canonical link, the social
# preview tags, robots.txt and sitemap.xml.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
out=${1:-${TMPDIR:-/tmp}/cs2clip-site}
url=${SITE_URL:-https://ozcanserifoglu.github.io/cs2-highlight-clipper/}
case "$url" in */) ;; *) url="$url/" ;; esac

mkdir -p "$out/assets"
for f in index.html style.css robots.txt sitemap.xml; do
  sed "s#{{SITE_URL}}#$url#g" "$root/site/$f" > "$out/$f"
done
cp "$root"/site/assets/* "$out/assets/"
# The app screenshot lives with the docs, so the site shows whatever the README shows.
cp "$root/docs/screenshot.png" "$out/assets/screenshot.png"
touch "$out/.nojekyll"

echo "built $out for $url"
