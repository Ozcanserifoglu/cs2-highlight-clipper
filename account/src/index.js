// CS Clipper accounts.
//
// Signing in with a code sent by e-mail, and the settings of players who did.
// See README.md for the requests and for what is stored. Nothing here may
// log an address, a code, a token or a player's settings.

import { deleteAccount, readSettings, setNews, writeSettings } from "./data.js";
import { ApiError } from "./error.js";
import { forgetOld, login, logout, requestCode, sessionUser } from "./login.js";
import { networkOf } from "./network.js";

function reply(status, body) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", "cache-control": "no-store" },
  });
}

/** The JSON object in the request. */
async function readBody(request) {
  let body;
  try {
    body = JSON.parse(await request.text());
  } catch {
    throw new ApiError(400, "bad_request");
  }
  if (typeof body !== "object" || body === null || Array.isArray(body)) throw new ApiError(400, "bad_request");
  return body;
}

/** Codes are asked for and tried from one place only so often. */
async function limitNetwork(env, request) {
  const key = networkOf(request);
  if (env.IP_LIMIT && !(await env.IP_LIMIT.limit({ key })).success) throw new ApiError(429, "too_many");
}

const routes = {
  "GET /health": () => ({ ok: true }),
  "POST /v1/code": async (request, env, now) => {
    await limitNetwork(env, request);
    return requestCode(env, (await readBody(request)).email, networkOf(request), now);
  },
  "POST /v1/login": async (request, env, now) => {
    await limitNetwork(env, request);
    return login(env, await readBody(request), now);
  },
  "POST /v1/logout": (request, env) => logout(env, request),
  "GET /v1/settings": async (request, env, now) => {
    const user = await sessionUser(env, request, now);
    const { revision, settings, unreadable } = await readSettings(env, user.id);
    if (unreadable) throw new ApiError(500, "settings_unreadable");
    return { revision, settings, news: user.news_at !== null };
  },
  "PUT /v1/settings": async (request, env, now) => {
    const user = await sessionUser(env, request, now);
    return writeSettings(env, user.id, (await readBody(request)).settings, now);
  },
  "PUT /v1/news": async (request, env, now) => {
    const user = await sessionUser(env, request, now);
    return setNews(env, user.id, (await readBody(request)).news, now);
  },
  "DELETE /v1/account": async (request, env, now) => deleteAccount(env, await sessionUser(env, request, now)),
};

export default {
  /** Every hour, see wrangler.toml. */
  async scheduled(_, env) {
    await forgetOld(env, Date.now());
  },

  async fetch(request, env) {
    const route = routes[`${request.method} ${new URL(request.url).pathname}`];
    if (!route) return reply(404, { error: "not_found" });
    try {
      return reply(200, await route(request, env, Date.now()));
    } catch (e) {
      if (e instanceof ApiError) return reply(e.status, { error: e.code });
      console.error(`failed: ${e?.name ?? "error"}`);
      return reply(500, { error: "server" });
    }
  },
};
