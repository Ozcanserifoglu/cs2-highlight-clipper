import { open, seal } from "./crypto.js";
import { ApiError } from "./error.js";

const MAX_SETTINGS = 32 * 1024;

/** Which text next to the news box the player agreed to. */
export const NEWS_TEXT = "2026-12";

/** The player's settings, and `unreadable` when they cannot be decrypted. */
export async function readSettings(env, userId) {
  const row = await env.DB.prepare("SELECT revision, data FROM settings WHERE user_id = ?1").bind(userId).first();
  if (!row) return { revision: 0, settings: null, unreadable: false };
  try {
    const settings = JSON.parse(await open(env.SETTINGS_KEY, userId, row.data));
    return { revision: row.revision, settings, unreadable: false };
  } catch {
    console.error("settings could not be decrypted");
    return { revision: row.revision, settings: null, unreadable: true };
  }
}

export async function writeSettings(env, userId, settings, now) {
  if (typeof settings !== "object" || settings === null || Array.isArray(settings)) {
    throw new ApiError(400, "bad_request");
  }
  const json = JSON.stringify(settings);
  if (new TextEncoder().encode(json).length > MAX_SETTINGS) throw new ApiError(413, "too_large");
  // The account can be deleted while this request is under way, and nothing
  // of it may come back.
  const row = await env.DB.prepare(
    `INSERT INTO settings (user_id, revision, data, updated_at)
     SELECT ?1, 1, ?2, ?3 WHERE EXISTS (SELECT 1 FROM users WHERE id = ?1)
     ON CONFLICT (user_id) DO UPDATE SET
       revision = revision + 1, data = excluded.data, updated_at = excluded.updated_at
     RETURNING revision`,
  )
    .bind(userId, await seal(env.SETTINGS_KEY, userId, json), now)
    .first();
  if (!row) throw new ApiError(401, "signed_out");
  return { revision: row.revision };
}

export async function setNews(env, userId, news, now) {
  if (typeof news !== "boolean") throw new ApiError(400, "bad_request");
  await env.DB.prepare("UPDATE users SET news_at = ?2, news_text = ?3 WHERE id = ?1")
    .bind(userId, news ? now : null, news ? NEWS_TEXT : null)
    .run();
  return { news };
}

export async function deleteAccount(env, user) {
  await env.DB.batch([
    env.DB.prepare("DELETE FROM settings WHERE user_id = ?1").bind(user.id),
    env.DB.prepare("DELETE FROM sessions WHERE user_id = ?1").bind(user.id),
    env.DB.prepare("DELETE FROM codes WHERE email = ?1").bind(user.email),
    env.DB.prepare("DELETE FROM users WHERE id = ?1").bind(user.id),
  ]);
  return { ok: true };
}
