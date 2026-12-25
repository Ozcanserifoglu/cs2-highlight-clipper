import assert from "node:assert/strict";
import { after, before, beforeEach, test } from "node:test";
import { writeSettings } from "../src/data.js";
import { signIn, start } from "./helpers.js";

let s;
before(async () => (s = await start()));
beforeEach(() => s.clear());
after(() => s.stop());

const mine = { steamid: "76561198000000001", auth_code: "ABCD-EFGHI-JKLM", overlay: { accent: "ğ✓" } };
const get = (token) => s.call("GET", "/v1/settings", { token });
const put = (token, settings) => s.call("PUT", "/v1/settings", { token, body: { settings } });
const tokenOf = async (email, news) => (await signIn(s, email, news)).json.token;

test("settings come back and count up", async () => {
  const token = await tokenOf("a@example.com");
  assert.deepEqual((await get(token)).json, { revision: 0, settings: null, news: false });
  const first = await put(token, { steamid: "1" });
  assert.equal(first.status, 200);
  assert.deepEqual(first.json, { revision: 1 });
  assert.deepEqual((await put(token, mine)).json, { revision: 2 });
  assert.deepEqual((await get(token)).json, { revision: 2, settings: mine, news: false });
  const again = await signIn(s, "a@example.com");
  assert.equal(again.json.revision, 2);
  assert.deepEqual(again.json.settings, mine);
});

test("settings are unreadable in the database", async () => {
  const a = await tokenOf("a@example.com");
  await put(a, mine);
  const [row] = await s.rows("SELECT * FROM settings");
  assert.ok(!row.data.includes("7656") && !atob(row.data).includes("7656"));
  await put(a, mine);
  assert.notEqual((await s.rows("SELECT data FROM settings"))[0].data, row.data);
});

test("settings moved to another player cannot be read", async () => {
  const a = await tokenOf("a@example.com");
  await put(a, mine);
  const b = await tokenOf("b@example.com");
  const [user] = await s.rows("SELECT id FROM users WHERE email = 'b@example.com'");
  await s.db.prepare("UPDATE settings SET user_id = ?1").bind(user.id).run();
  const r = await get(b);
  assert.equal(r.status, 500);
  assert.deepEqual(r.json, { error: "settings_unreadable" });
  // Signing in still works, and saving again repairs it.
  const again = await signIn(s, "b@example.com");
  assert.equal(again.status, 200);
  assert.equal(again.json.settings, null);
  assert.equal(again.json.revision, 1);
  assert.deepEqual((await put(b, mine)).json, { revision: 2 });
  assert.deepEqual((await get(b)).json.settings, mine);
});

test("one player never sees another's settings", async () => {
  await put(await tokenOf("a@example.com"), mine);
  assert.equal((await get(await tokenOf("b@example.com"))).json.settings, null);
});

test("broken and huge bodies are refused", async () => {
  const token = await tokenOf("a@example.com");
  const send = (body) => s.call("PUT", "/v1/settings", { token, body });
  for (const body of ["{", "", "[]", "null", "{}", '{"settings":null}', '{"settings":[1]}', '{"settings":"x"}']) {
    const r = await send(body);
    assert.equal(r.status, 400, body);
    assert.deepEqual(r.json, { error: "bad_request" });
  }
  const sized = (bytes) => ({ x: "a".repeat(bytes - '{"x":""}'.length) });
  assert.equal((await put(token, sized(32 * 1024))).status, 200);
  for (const settings of [sized(32 * 1024 + 1), sized(200_000), { x: "ğ".repeat(17_000) }]) {
    const r = await put(token, settings);
    assert.equal(r.status, 413);
    assert.deepEqual(r.json, { error: "too_large" });
  }
  assert.equal((await get(token)).json.revision, 1);
});

test("news can be switched off and on", async () => {
  const token = await tokenOf("a@example.com", true);
  const news = (value) => s.call("PUT", "/v1/news", { token, body: { news: value } });
  const off = await news(false);
  assert.equal(off.status, 200);
  assert.deepEqual(off.json, { news: false });
  assert.deepEqual(await s.rows("SELECT news_at, news_text FROM users"), [{ news_at: null, news_text: null }]);
  assert.equal((await get(token)).json.news, false);
  assert.deepEqual((await news(true)).json, { news: true });
  assert.equal((await s.rows("SELECT news_text FROM users"))[0].news_text, "2026-12");
  for (const value of [undefined, "false", 1]) assert.equal((await news(value)).status, 400);
  assert.equal((await get(token)).json.news, true);
});

test("deleting the account leaves no row of it", async () => {
  await put(await tokenOf("b@example.com"), mine);
  const one = await tokenOf("a@example.com", true);
  const two = await tokenOf("a@example.com");
  await put(one, mine);
  const r = await s.call("DELETE", "/v1/account", { token: one });
  assert.equal(r.status, 200);
  assert.deepEqual(r.json, { ok: true });
  assert.deepEqual(await s.rows("SELECT email FROM users"), [{ email: "b@example.com" }]);
  assert.equal((await s.rows("SELECT * FROM codes")).length, 0);
  assert.equal((await s.rows("SELECT * FROM sessions")).length, 1);
  assert.equal((await s.rows("SELECT * FROM settings")).length, 1);
  assert.equal((await get(two)).status, 401);
  const fresh = (await signIn(s, "a@example.com")).json;
  assert.deepEqual([fresh.revision, fresh.settings, fresh.news], [0, null, false]);
});

test("a save that overlaps deleting the account leaves nothing", async () => {
  await tokenOf("a@example.com");
  const [user] = await s.rows("SELECT id FROM users");
  // The save has already checked the session when the account goes.
  await s.db.prepare("DELETE FROM users").run();
  const env = { DB: s.db, SETTINGS_KEY: Buffer.alloc(32, 2).toString("base64") };
  await assert.rejects(writeSettings(env, user.id, mine, Date.now()), { status: 401, code: "signed_out" });
  assert.equal((await s.rows("SELECT * FROM settings")).length, 0);
});

test("nothing works signed out", async () => {
  for (const [method, path, body] of [
    ["GET", "/v1/settings"],
    ["PUT", "/v1/settings", { settings: mine }],
    ["PUT", "/v1/news", { news: true }],
    ["DELETE", "/v1/account"],
  ]) {
    assert.deepEqual((await s.call(method, path, { body, token: "a".repeat(43) })).json, { error: "signed_out" });
  }
});

test("nothing private is logged", async () => {
  s.mailStatus = 500;
  await s.call("POST", "/v1/code", { body: { email: "secret@example.com" } });
  s.mailStatus = 200;
  const token = await tokenOf("secret@example.com");
  const code = s.code();
  await put(token, mine);
  await s.db.prepare("UPDATE settings SET data = 'AAAA'").run();
  assert.equal((await get(token)).status, 500);
  const logs = s.logs();
  assert.match(logs, /mail not sent, status 500/); // The logs are really read.
  for (const secret of ["secret@", code, token, mine.steamid, mine.auth_code]) assert.ok(!logs.includes(secret));
});
