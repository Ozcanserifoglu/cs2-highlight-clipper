// Runs the real worker, with its wrangler.toml and migrations, on a local
// database. Mail goes to `mails` instead of Resend.
import { createTestHarness } from "wrangler";

const key = (byte) => Buffer.alloc(32, byte).toString("base64");

export async function start() {
  const server = createTestHarness({
    workers: [
      {
        configPath: new URL("../wrangler.toml", import.meta.url),
        secrets: { RESEND_API_KEY: "re_test", CODE_KEY: key(1), SETTINGS_KEY: key(2) },
      },
    ],
  });
  const realFetch = globalThis.fetch;
  const s = {
    mails: [],
    /** What Resend answers: a status, or "down" for no answer at all. */
    mailStatus: 200,
    async call(method, path, { body, token, ip } = {}) {
      calls += 1;
      const headers = { "CF-Connecting-IP": ip ?? `10.0.${calls >> 8}.${calls & 255}` };
      if (token) headers.Authorization = `Bearer ${token}`;
      const text = body === undefined || typeof body === "string" ? body : JSON.stringify(body);
      if (text !== undefined) headers["Content-Type"] = "application/json";
      const r = await worker.fetch(`http://account.csclipper.com${path}`, { method, headers, body: text });
      const answer = await r.text();
      return { status: r.status, json: JSON.parse(answer), text: answer };
    },
    rows: async (sql, ...args) => (await s.db.prepare(sql).bind(...args).all()).results,
    /** The code in the newest mail. */
    code: () => s.mails.at(-1).text.match(/\b\d{6}\b/)[0],
    logs: () => JSON.stringify(server.getLogs()),
    /** Run what the worker does every hour. */
    tick: () => worker.scheduled({ cron: "0 * * * *" }),
    async clear() {
      for (const t of ["users", "codes", "sessions", "settings", "sends"]) await s.db.prepare(`DELETE FROM ${t}`).run();
      s.mails.length = 0;
      s.mailStatus = 200;
    },
    async stop() {
      globalThis.fetch = realFetch;
      await server.close();
    },
  };
  let calls = 0;
  globalThis.fetch = async (input, init) => {
    const request = new Request(input, init);
    if (request.url !== "https://api.resend.com/emails") throw new Error(`unexpected request to ${request.url}`);
    if (s.mailStatus === "down") throw new Error("no answer");
    s.mails.push({ ...(await request.json()), auth: request.headers.get("Authorization") });
    return Response.json({ id: "1" }, { status: s.mailStatus });
  };
  await server.listen();
  const worker = server.getWorker();
  await worker.applyD1Migrations("DB");
  s.db = (await worker.getEnv()).DB;
  return s;
}

/** Ask for a code and sign in with it. Gives the answer of /v1/login. */
export async function signIn(s, email, news = false) {
  // A second sign in would have to wait a minute for its code.
  await s.db.prepare("DELETE FROM codes").run();
  await s.call("POST", "/v1/code", { body: { email } });
  return s.call("POST", "/v1/login", { body: { email, code: s.code(), news } });
}
