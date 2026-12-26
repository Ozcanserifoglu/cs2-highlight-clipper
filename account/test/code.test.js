import assert from "node:assert/strict";
import { after, before, beforeEach, test } from "node:test";
import { signIn, start } from "./helpers.js";

let s;
before(async () => (s = await start()));
beforeEach(() => s.clear());
after(() => s.stop());

const ask = (email, options) => s.call("POST", "/v1/code", { body: { email }, ...options });

test("health answers", async () => {
  const r = await s.call("GET", "/health");
  assert.equal(r.status, 200);
  assert.deepEqual(r.json, { ok: true });
});

test("an unknown path is not found", async () => {
  const r = await s.call("GET", "/v2/nothing");
  assert.equal(r.status, 404);
  assert.deepEqual(r.json, { error: "not_found" });
});

test("sends a six digit code that is not stored as text", async () => {
  const r = await ask("a@example.com");
  assert.equal(r.status, 200);
  assert.deepEqual(r.json, { ok: true });
  assert.equal(s.mails.length, 1);
  assert.deepEqual(s.mails[0].to, ["a@example.com"]);
  assert.equal(s.mails[0].from, "CS Clipper <account@csclipper.com>");
  assert.equal(s.mails[0].auth, "Bearer re_test");
  assert.match(s.mails[0].text, /^Your CS Clipper code is \d{6}\.\n/);
  // The designed mail says the same as the plain one.
  const { html } = s.mails[0];
  assert.ok(html.startsWith("<!doctype html>"));
  assert.ok(html.includes(`>${s.code()}</`));
  assert.match(html, /works for 10 minutes/);
  assert.match(html, /Never share it/);
  // Pictures come from our own site only, and nothing tracks the reader.
  assert.deepEqual([...html.matchAll(/src="([^"]+)"/g)].map((m) => m[1]), ["https://csclipper.com/icon-192.png"]);
  assert.ok(!/<script|a@example\.com/.test(html));
  const [row] = await s.rows("SELECT * FROM codes");
  assert.equal(row.expires_at - row.sent_at, 600_000);
  assert.match(row.code_hash, /^[0-9a-f]{64}$/);
  assert.ok(!Object.values(row).map(String).includes(s.code()));
});

test("capitals and spaces are the same address", async () => {
  assert.equal((await ask("  A@Example.com ")).status, 200);
  assert.equal((await s.rows("SELECT email FROM codes"))[0].email, "a@example.com");
  assert.deepEqual((await ask("a@example.com")).json, { error: "too_soon" });
});

test("one code a minute, five an hour", async () => {
  const back = (ms) => s.db.prepare("UPDATE codes SET sent_at = sent_at - ?1").bind(ms).run();
  assert.equal((await ask("a@example.com")).status, 200);
  const soon = await ask("a@example.com");
  assert.equal(soon.status, 429);
  assert.deepEqual(soon.json, { error: "too_soon" });
  for (let i = 2; i <= 5; i++) {
    await back(61_000);
    assert.equal((await ask("a@example.com")).status, 200, `code ${i}`);
  }
  await back(61_000);
  const many = await ask("a@example.com");
  assert.equal(many.status, 429);
  assert.deepEqual(many.json, { error: "too_many" });
  assert.equal((await ask("b@example.com")).status, 200);
  await back(3_600_000);
  assert.equal((await ask("a@example.com")).status, 200);
  assert.equal((await s.rows("SELECT * FROM codes")).length, 1);
});

test("two requests at once send one code", async () => {
  const both = await Promise.all([ask("a@example.com"), ask("a@example.com")]);
  assert.deepEqual(both.map((r) => r.status).sort(), [200, 429]);
  assert.equal(s.mails.length, 1);
});

test("a failed mail does not make the player wait", async () => {
  for (const [status, answer, error] of [
    [500, 502, "mail_failed"],
    ["down", 502, "mail_failed"],
    [429, 503, "mail_full"],
  ]) {
    s.mailStatus = status;
    const r = await ask("a@example.com");
    assert.equal(r.status, answer);
    assert.deepEqual(r.json, { error });
    assert.equal((await s.rows("SELECT * FROM codes")).length, 0);
  }
  s.mailStatus = 200;
  assert.equal((await ask("a@example.com")).status, 200);
});

test("a bad address is refused", async () => {
  for (const email of ["", "a", "a@b", "a b@c.de", `${"a".repeat(250)}@c.de`, null, 5, ["a@c.de"]]) {
    const r = await ask(email);
    assert.equal(r.status, 400, String(email));
    assert.deepEqual(r.json, { error: "bad_email" });
  }
  assert.equal(s.mails.length, 0);
});

test("one mailbox cannot be written as another address", async () => {
  for (const email of [
    "x1<victim@example.com>",
    "victim@example.com,",
    "victim@example.com.",
    '"victim"@example.com',
    "victim(1)@example.com",
    "victim\u0000@example.com",
    "victim\u200b@example.com",
    "victim\ud800@example.com",
    "victim@\uff45xample.com",
  ]) {
    const r = await ask(email);
    assert.equal(r.status, 400, JSON.stringify(email));
    assert.deepEqual(r.json, { error: "bad_email" });
  }
  assert.equal(s.mails.length, 0);
  for (const email of ["first.last+tag@mail.example.co.uk", "o'neil_1@ex-ample.com"]) {
    assert.equal((await ask(email)).status, 200, email);
  }
});

test("the answer does not say whether the address has an account", async () => {
  await signIn(s, "a@example.com");
  await s.db.prepare("DELETE FROM codes").run();
  const known = await ask("a@example.com");
  const unknown = await ask("b@example.com");
  assert.deepEqual([known.status, known.text], [unknown.status, unknown.text]);
  const knownAgain = await ask("a@example.com");
  const unknownAgain = await ask("b@example.com");
  assert.deepEqual([knownAgain.status, knownAgain.text], [unknownAgain.status, unknownAgain.text]);
});

test("one address on the network cannot ask without end", async () => {
  const answers = [];
  for (let i = 0; i < 30; i++) answers.push(await ask(`p${i}@example.com`, { ip: "192.0.2.1" }));
  assert.deepEqual(answers.map((r) => r.status), [...Array(20).fill(200), ...Array(10).fill(429)]);
  assert.equal(s.mails.length, 20);
});
