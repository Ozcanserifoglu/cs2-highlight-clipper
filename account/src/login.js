import { hmacHex, randomCode, randomToken, sha256Hex } from "./crypto.js";
import { NEWS_TEXT, readSettings } from "./data.js";
import { ApiError } from "./error.js";
import { sendCode } from "./mail.js";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
const CODE_LIVES = 10 * MINUTE;
const CODES_AN_HOUR = 5;
const NETWORK_CODES_A_DAY = 20;
const TRIES = 5;

// Plain addresses only. Forms like "name <a@b.c>", a dot at the end or letters
// that only look like ASCII could reach one mailbox under many names, and so
// get past the limit on codes.
const ADDRESS = /^[a-z0-9.!#$%&'*+/=?^_`{|}~-]+@[a-z0-9-]+(\.[a-z0-9-]+)+$/;

/** The address as it is stored, or null when it is none. */
export function cleanEmail(input) {
  if (typeof input !== "string") return null;
  const email = input.trim().toLowerCase();
  return email.length <= 254 && ADDRESS.test(email) ? email : null;
}

const codeHash = (env, email, code) => hmacHex(env.CODE_KEY, `${email}:${code}`);

/** Drop what is only kept for the limits, once it no longer counts. */
export async function forgetOld(env, now) {
  await env.DB.batch([
    env.DB.prepare("DELETE FROM codes WHERE sent_at <= ?1").bind(now - HOUR),
    env.DB.prepare("DELETE FROM sends WHERE sent_at <= ?1").bind(now - DAY),
  ]);
}

/** Mail a new code. The answer never says whether the address has an account. */
export async function requestCode(env, input, network, now) {
  const email = cleanEmail(input);
  if (!email) throw new ApiError(400, "bad_email");
  await forgetOld(env, now);

  // Without this, one person could use up the day's mail for everybody.
  // Here and below, counting and adding is one statement, so two requests at
  // once cannot both get in under the limit.
  const send = await env.DB.prepare(
    `INSERT INTO sends (network_hash, sent_at)
     SELECT ?1, ?2 WHERE (SELECT count(*) FROM sends WHERE network_hash = ?1) < ?3
     RETURNING id`,
  )
    .bind(await hmacHex(env.CODE_KEY, `network:${network}`), now, NETWORK_CODES_A_DAY)
    .first();
  if (!send) throw new ApiError(429, "network_full");
  const unsend = env.DB.prepare("DELETE FROM sends WHERE id = ?1").bind(send.id);

  const code = randomCode();
  const row = await env.DB.prepare(
    `INSERT INTO codes (email, code_hash, sent_at, expires_at)
     SELECT ?1, ?2, ?3, ?4
      WHERE NOT EXISTS (SELECT 1 FROM codes WHERE email = ?1 AND sent_at > ?5)
        AND (SELECT count(*) FROM codes WHERE email = ?1) < ?6
     RETURNING id`,
  )
    .bind(email, await codeHash(env, email, code), now, now + CODE_LIVES, now - MINUTE, CODES_AN_HOUR)
    .first();
  if (!row) {
    await unsend.run();
    const last = await env.DB.prepare("SELECT count(*) AS n FROM codes WHERE email = ?1").bind(email).first();
    throw new ApiError(429, last.n >= CODES_AN_HOUR ? "too_many" : "too_soon");
  }

  const sent = await sendCode(env, email, code);
  if (sent !== "ok") {
    // A code nobody got must not make the player wait for the next one.
    await env.DB.batch([env.DB.prepare("DELETE FROM codes WHERE id = ?1").bind(row.id), unsend]);
    throw sent === "full" ? new ApiError(503, "mail_full") : new ApiError(502, "mail_failed");
  }
  return { ok: true };
}

/** Spend the newest code of `email`. False when it is wrong, old or used up. */
async function spendCode(env, email, code, now) {
  // The try is counted before the code is compared, so tries at the same
  // moment cannot get past the limit.
  const row = await env.DB.prepare(
    `UPDATE codes SET tries = tries + 1
      WHERE id = (SELECT id FROM codes WHERE email = ?1 ORDER BY id DESC LIMIT 1)
        AND used = 0 AND tries < ?2 AND expires_at > ?3
     RETURNING id, code_hash`,
  )
    .bind(email, TRIES, now)
    .first();
  if (!row || row.code_hash !== (await codeHash(env, email, code))) return false;
  // Of two right answers at once, only the first still finds it unused.
  const spent = await env.DB.prepare("UPDATE codes SET used = 1 WHERE id = ?1 AND used = 0 RETURNING id")
    .bind(row.id)
    .first();
  return spent !== null;
}

/** Sign in, making the account when the address has none. */
export async function login(env, input, now) {
  const email = cleanEmail(input.email);
  const code = typeof input.code === "string" ? input.code.trim() : "";
  if (!email || !/^\d{6}$/.test(code) || !(await spendCode(env, email, code, now))) {
    throw new ApiError(401, "wrong_code");
  }
  const news = input.news === true;
  // Agreeing earlier stays agreed; an empty box here does not take it back.
  const user = await env.DB.prepare(
    `INSERT INTO users (id, email, created_at, news_at, news_text) VALUES (?1, ?2, ?3, ?4, ?5)
     ON CONFLICT (email) DO UPDATE SET
       news_text = CASE WHEN news_at IS NULL THEN excluded.news_text ELSE news_text END,
       news_at = coalesce(news_at, excluded.news_at)
     RETURNING id, news_at`,
  )
    .bind(crypto.randomUUID(), email, now, news ? now : null, news ? NEWS_TEXT : null)
    .first();
  const token = randomToken();
  await env.DB.prepare("INSERT INTO sessions (token_hash, user_id, created_at, used_at) VALUES (?1, ?2, ?3, ?3)")
    .bind(await sha256Hex(token), user.id, now)
    .run();
  // Settings that cannot be read must not keep the player out.
  const { revision, settings } = await readSettings(env, user.id);
  return { token, email, news: user.news_at !== null, revision, settings };
}

async function tokenHash(request) {
  const token = (request.headers.get("Authorization") ?? "").match(/^Bearer ([A-Za-z0-9_-]{43})$/)?.[1];
  if (!token) throw new ApiError(401, "signed_out");
  return sha256Hex(token);
}

/** Whose request this is. */
export async function sessionUser(env, request, now) {
  const hash = await tokenHash(request);
  const row = await env.DB.prepare(
    `SELECT users.id, users.email, users.news_at, sessions.used_at
       FROM sessions JOIN users ON users.id = sessions.user_id WHERE token_hash = ?1`,
  )
    .bind(hash)
    .first();
  if (!row) throw new ApiError(401, "signed_out");
  if (now - row.used_at > DAY) {
    await env.DB.prepare("UPDATE sessions SET used_at = ?2 WHERE token_hash = ?1").bind(hash, now).run();
  }
  return { id: row.id, email: row.email, news_at: row.news_at };
}

export async function logout(env, request) {
  const gone = await env.DB.prepare("DELETE FROM sessions WHERE token_hash = ?1 RETURNING user_id")
    .bind(await tokenHash(request))
    .first();
  if (!gone) throw new ApiError(401, "signed_out");
  return { ok: true };
}
