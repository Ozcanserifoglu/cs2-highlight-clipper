// CS Clipper Steam relay.
//
// The app needs Steam's GetNextMatchSharingCode to find new matches, and that
// call needs a Steam Web API key. This worker holds the key (the STEAM_API_KEY
// secret) so players do not have to make one. It passes the player's SteamID,
// match history code and last share code to Steam and returns Steam's answer
// as it is. It stores and logs nothing.

const STEAM =
  "https://api.steampowered.com/ICSGOPlayers_730/GetNextMatchSharingCode/v1";

const STEAMID = /^7656119\d{10}$/;
const AUTH_CODE = /^[A-Z0-9]{4}-[A-Z0-9]{5}-[A-Z0-9]{4}$/i;
const SHARE_CODE = /^CSGO(-[A-Za-z0-9]{5}){5}$/;

function reply(status, body) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", "cache-control": "no-store" },
  });
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (request.method !== "GET") return reply(405, { error: "GET only" });
    if (url.pathname === "/health") return reply(200, { ok: true });
    if (url.pathname !== "/v1/next-code") return reply(404, { error: "not found" });

    const steamid = url.searchParams.get("steamid") || "";
    const authcode = url.searchParams.get("steamidkey") || "";
    const known = url.searchParams.get("knowncode") || "";
    if (!STEAMID.test(steamid) || !AUTH_CODE.test(authcode) || !SHARE_CODE.test(known)) {
      return reply(400, { error: "steamid, steamidkey or knowncode is not valid" });
    }
    if (!env.STEAM_API_KEY) return reply(503, { error: "the relay has no Steam key" });

    const q = new URLSearchParams({
      key: env.STEAM_API_KEY,
      steamid,
      steamidkey: authcode,
      knowncode: known,
    });
    const steam = await fetch(`${STEAM}?${q}`, { cf: { cacheTtl: 0 } });
    return new Response(await steam.text(), {
      status: steam.status,
      headers: { "content-type": "application/json", "cache-control": "no-store" },
    });
  },
};
