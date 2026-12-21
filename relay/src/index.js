// CS Clipper Steam relay.
//
// The app needs Steam's GetNextMatchSharingCode to find new matches, and that
// call needs a Steam Web API key. This worker holds the key (the STEAM_API_KEY
// secret) so players do not have to make one. It passes the player's SteamID,
// match history code and last share code to Steam and returns Steam's answer
// as it is. It stores and logs nothing.
//
// Steam answers 403 both for a wrong match history code and for a wrong API
// key. When it does, the worker checks its own key with a call that needs
// only the key, and answers 502 with {"error":"relay_key"} if that is the
// problem, so the app does not blame the player's code.

const STEAM =
  "https://api.steampowered.com/ICSGOPlayers_730/GetNextMatchSharingCode/v1";
const KEY_CHECK = "https://api.steampowered.com/ISteamUser/GetPlayerSummaries/v2";

const STEAMID = /^7656119\d{10}$/;
const AUTH_CODE = /^[A-Z0-9]{4}-[A-Z0-9]{5}-[A-Z0-9]{4}$/i;
const SHARE_CODE = /^CSGO(-[A-Za-z0-9]{5}){5}$/;

function reply(status, body) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", "cache-control": "no-store" },
  });
}

function steamKey(env) {
  return String(env.STEAM_API_KEY || "").trim();
}

// "ok", "rejected", or Steam's status as text.
async function checkKey(key, steamid) {
  const q = new URLSearchParams({ key, steamids: steamid });
  const r = await fetch(`${KEY_CHECK}?${q}`, { cf: { cacheTtl: 0 } });
  if (r.ok) return "ok";
  if (r.status === 401 || r.status === 403) return "rejected";
  return `steam_${r.status}`;
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (request.method !== "GET") return reply(405, { error: "GET only" });
    if (url.pathname === "/health") return reply(200, { ok: true });

    const key = steamKey(env);
    if (url.pathname === "/v1/key-check") {
      if (!key) return reply(503, { key: "missing" });
      return reply(200, { key: await checkKey(key, "76561197960287930") });
    }
    if (url.pathname !== "/v1/next-code") return reply(404, { error: "not found" });

    const steamid = url.searchParams.get("steamid") || "";
    const authcode = (url.searchParams.get("steamidkey") || "").trim();
    const known = (url.searchParams.get("knowncode") || "").trim();
    if (!STEAMID.test(steamid) || !AUTH_CODE.test(authcode) || !SHARE_CODE.test(known)) {
      return reply(400, { error: "steamid, steamidkey or knowncode is not valid" });
    }
    if (!key) return reply(503, { error: "the relay has no Steam key" });

    const q = new URLSearchParams({ key, steamid, steamidkey: authcode, knowncode: known });
    const steam = await fetch(`${STEAM}?${q}`, { cf: { cacheTtl: 0 } });
    if (steam.status === 403 && (await checkKey(key, steamid)) === "rejected") {
      return reply(502, { error: "relay_key" });
    }
    return new Response(await steam.text(), {
      status: steam.status,
      headers: { "content-type": "application/json", "cache-control": "no-store" },
    });
  },
};
