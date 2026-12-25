import assert from "node:assert/strict";
import { after, before, beforeEach, test } from "node:test";
import { signIn, start } from "./helpers.js";

let s;
before(async () => (s = await start()));
beforeEach(() => s.clear());
after(() => s.stop());

const email = "a@example.com";
const ask = () => s.call("POST", "/v1/code", { body: { email } });
const login = (code, options) => s.call("POST", "/v1/login", { body: { email, code, news: false }, ...options });
const settings = (token) => s.call("GET", "/v1/settings", { token });
/** A code that is not `code`. */
const wrong = (code) => String((Number(code) + 1) % 1_000_000).padStart(6, "0");

const refused = (r) => {
  assert.equal(r.status, 401);
  assert.deepEqual(r.json, { error: "wrong_code" });
};

test("a code signs in once", async () => {
  await ask();
  const r = await login(s.code());
  assert.equal(r.status, 200);
  const { token, ...rest } = r.json;
  assert.match(token, /^[A-Za-z0-9_-]{43}$/);
  assert.deepEqual(rest, { email, news: false, revision: 0, settings: null });
  assert.equal((await settings(token)).status, 200);
  refused(await login(s.code()));
});

test("the same code twice at once signs in once", async () => {
  await ask();
  const both = await Promise.all([login(s.code()), login(s.code())]);
  assert.deepEqual(both.map((r) => r.status).sort(), [200, 401]);
  assert.equal((await s.rows("SELECT * FROM sessions")).length, 1);
});

test("spaces around a typed code do not matter", async () => {
  await ask();
  assert.equal((await login(` ${s.code()} `)).status, 200);
});

test("four wrong tries leave the code, five end it", async () => {
  await ask();
  for (let i = 0; i < 4; i++) refused(await login(wrong(s.code())));
  assert.equal((await login(s.code())).status, 200);

  await s.clear();
  await ask();
  for (let i = 0; i < 5; i++) refused(await login(wrong(s.code())));
  refused(await login(s.code()));
});

test("tries at once cannot get past the limit", async () => {
  await ask();
  await Promise.all(Array.from({ length: 12 }, () => login(wrong(s.code()))));
  assert.equal((await s.rows("SELECT tries FROM codes"))[0].tries, 5);
  refused(await login(s.code()));
});

test("an expired code is refused", async () => {
  await ask();
  await s.db.prepare("UPDATE codes SET expires_at = ?1").bind(Date.now() - 1).run();
  refused(await login(s.code()));
});

test("only the newest code works", async () => {
  await ask();
  const first = s.code();
  await s.db.prepare("UPDATE codes SET sent_at = sent_at - 61000").run();
  await ask();
  if (first !== s.code()) refused(await login(first));
  assert.equal((await login(s.code())).status, 200);
});

test("a code belongs to one address", async () => {
  await ask();
  await s.call("POST", "/v1/code", { body: { email: "b@example.com" } });
  const [mine, other] = s.mails.map((m) => m.text.match(/\b\d{6}\b/)[0]);
  if (mine !== other) refused(await login(other));
  assert.equal((await login(mine)).status, 200);
});

test("odd input is refused, not a crash", async () => {
  await ask();
  for (const code of [undefined, null, 123456, "", "12345", { a: 1 }]) refused(await login(code));
  const bad = await s.call("POST", "/v1/login", { body: { email: "nobody", code: "123456" } });
  assert.equal(bad.status, 401);
});

test("signing in again finds the same account", async () => {
  assert.equal((await signIn(s, email)).status, 200);
  assert.equal((await signIn(s, " A@EXAMPLE.com")).status, 200);
  assert.equal((await s.rows("SELECT * FROM users")).length, 1);
  assert.equal((await s.rows("SELECT * FROM sessions")).length, 2);
});

test("news is only switched on by signing in", async () => {
  assert.equal((await signIn(s, email)).json.news, false);
  assert.equal((await s.rows("SELECT news_at FROM users"))[0].news_at, null);
  assert.equal((await signIn(s, email, true)).json.news, true);
  const [user] = await s.rows("SELECT news_at, news_text FROM users");
  assert.ok(Math.abs(user.news_at - Date.now()) < 60_000);
  assert.equal(user.news_text, "2026-12");
  assert.equal((await signIn(s, email, false)).json.news, true);
  assert.equal((await signIn(s, "b@example.com", "yes")).json.news, false);
});

test("logout ends only this session", async () => {
  const one = (await signIn(s, email)).json.token;
  const two = (await signIn(s, email)).json.token;
  const out = await s.call("POST", "/v1/logout", { token: one });
  assert.equal(out.status, 200);
  assert.deepEqual(out.json, { ok: true });
  const r = await settings(one);
  assert.equal(r.status, 401);
  assert.deepEqual(r.json, { error: "signed_out" });
  assert.equal((await settings(two)).status, 200);
});

test("a request without a good token is signed out", async () => {
  await signIn(s, email);
  for (const token of [undefined, "x", "a".repeat(43)]) {
    assert.deepEqual((await settings(token)).json, { error: "signed_out" });
    assert.equal((await s.call("POST", "/v1/logout", { token })).status, 401);
  }
});

test("the token is not in the database", async () => {
  const { token } = (await signIn(s, email)).json;
  const [row] = await s.rows("SELECT * FROM sessions");
  assert.match(row.token_hash, /^[0-9a-f]{64}$/);
  assert.ok(!JSON.stringify(row).includes(token));
});

test("sign in tries are limited by network address", async () => {
  const answers = [];
  for (let i = 0; i < 30; i++) answers.push(await login("000000", { ip: "192.0.2.2" }));
  assert.equal(answers.at(-1).status, 429);
  assert.deepEqual(answers.at(-1).json, { error: "too_many" });
});
