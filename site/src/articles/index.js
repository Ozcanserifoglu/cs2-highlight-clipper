// The guides, in the order the index page and the home page show them. Each
// file exports one object: slug, title (search result), h1, description, card
// (index page), published, updated, intro, sections [{ id, h, body }],
// related [slugs], sources [[label, url]] and optionally og, a shorter
// headline for the share image.

import commands from "./cs2-demo-commands.jsx";
import folder from "./cs2-demo-folder.jsx";
import mp4 from "./cs2-demo-to-mp4.jsx";
import code from "./cs2-match-history-code.jsx";
import montage from "./cs2-montage.jsx";
import crash from "./faceit-demo-crash.jsx";
import clip from "./how-to-clip-cs2.jsx";
import peeks from "./measuring-cs2-peeks.jsx";
import vertical from "./vertical-cs2-clips.jsx";

export default [mp4, commands, crash, clip, folder, vertical, montage, code, peeks];
