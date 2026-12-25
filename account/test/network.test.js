import assert from "node:assert/strict";
import { after, before, beforeEach, test } from "node:test";
import { start } from "./helpers.js";

let s;
before(async () => (s = await start()));
beforeEach(() => s.clear());
after(() => s.stop());

const DAY = 86_400_000;
const ask = (name, ip) => s.call("POST", "/v1/code", { body: { email: `${name}@example.com` }, ip });
/** As if the only network so far had sent `n` codes. */
const fill = async (n) => {
  const [row] = await s.rows("SELECT * FROM sends");
  await s.db.prepare("DELETE FROM sends").run();
  const add = s.db.prepare("INSERT INTO sends (network_hash, sent_at) VALUES (?1, ?2)");
  await s.db.batch(Array.from({ length: n }, () => add.bind(row.network_hash, row.sent_at)));
};
const full = (r) => {
  assert.equal(r.status, 429);
  assert.deepEqual(r.json, { error: "network_full" });
};

test("one network gets twenty codes a day", async () => {
  assert.equal((await ask("a", "192.0.2.1")).status, 200);
  await fill(19);
  assert.equal((await ask("b", "192.0.2.1")).status, 200);
  full(await ask("c", "192.0.2.1"));
  assert.equal(s.mails.length, 2);
  assert.equal((await ask("c", "192.0.2.2")).status, 200);
  await s.db.prepare("UPDATE sends SET sent_at = sent_at - ?1").bind(DAY).run();
  assert.equal((await ask("d", "192.0.2.1")).status, 200);
});

test("two requests at once cannot both take the last code", async () => {
  await ask("a", "192.0.2.1");
  await fill(19);
  const both = await Promise.all([ask("b", "192.0.2.1"), ask("c", "192.0.2.1")]);
  assert.deepEqual(both.map((r) => r.status).sort(), [200, 429]);
});

test("a home's IPv6 addresses are one network", async () => {
  await ask("a", "2001:db8:1:2::1");
  await fill(20);
  full(await ask("b", "2001:db8:1:2:ffff:0:0:9"));
  full(await ask("b", "2001:0DB8:0001:0002::7"));
  assert.equal((await ask("b", "2001:db8:1:3::1")).status, 200);
  assert.equal((await ask("c", "2001:db8::2:0:0:1")).status, 200);
});

test("only codes that were sent count", async () => {
  await ask("a", "192.0.2.1");
  assert.equal((await ask("a", "192.0.2.1")).json.error, "too_soon");
  s.mailStatus = 500;
  assert.equal((await ask("b", "192.0.2.1")).status, 502);
  assert.equal((await s.rows("SELECT * FROM sends")).length, 1);
});

test("the network address is not stored", async () => {
  await ask("a", "192.0.2.1");
  const [row] = await s.rows("SELECT * FROM sends");
  assert.match(row.network_hash, /^[0-9a-f]{64}$/);
  assert.ok(!JSON.stringify(row).includes("192.0.2"));
  assert.ok(!s.logs().includes("192.0.2.1"));
});

test("old rows go every hour, also when nobody asks for a code", async () => {
  await ask("a", "192.0.2.1");
  await ask("b", "192.0.2.2");
  await s.db.prepare("UPDATE sends SET sent_at = sent_at - ?1 WHERE id = (SELECT min(id) FROM sends)").bind(DAY).run();
  await s.db.prepare("UPDATE codes SET sent_at = sent_at - 3600000 WHERE email = 'a@example.com'").run();
  await s.tick();
  assert.equal((await s.rows("SELECT * FROM sends")).length, 1);
  assert.deepEqual(await s.rows("SELECT email FROM codes"), [{ email: "b@example.com" }]);
});
