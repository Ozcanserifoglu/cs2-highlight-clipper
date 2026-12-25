import { hmacHex, randomCode } from "./crypto.js";
import { ApiError } from "./error.js";
import { sendCode } from "./mail.js";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const CODE_LIVES = 10 * MINUTE;
const CODES_AN_HOUR = 5;

/** The address as it is stored, or null when it is none. */
export function cleanEmail(input) {
  if (typeof input !== "string") return null;
  const email = input.trim().toLowerCase();
  return email.length <= 254 && /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email) ? email : null;
}

const codeHash = (env, email, code) => hmacHex(env.CODE_KEY, `${email}:${code}`);

/** Mail a new code. The answer never says whether the address has an account. */
export async function requestCode(env, input, now) {
  const email = cleanEmail(input);
  if (!email) throw new ApiError(400, "bad_email");
  await env.DB.prepare("DELETE FROM codes WHERE sent_at <= ?1").bind(now - HOUR).run();

  const code = randomCode();
  // Counting and adding in one statement, so two requests at once cannot
  // both get in under the limit.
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
    const last = await env.DB.prepare("SELECT count(*) AS n FROM codes WHERE email = ?1").bind(email).first();
    throw new ApiError(429, last.n >= CODES_AN_HOUR ? "too_many" : "too_soon");
  }

  const sent = await sendCode(env, email, code);
  if (sent !== "ok") {
    // A code nobody got must not make the player wait for the next one.
    await env.DB.prepare("DELETE FROM codes WHERE id = ?1").bind(row.id).run();
    throw sent === "full" ? new ApiError(503, "mail_full") : new ApiError(502, "mail_failed");
  }
  return { ok: true };
}
