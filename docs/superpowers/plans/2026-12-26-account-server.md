# Account Server Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** E-posta koduyla giriş yapılan, ayarları şifreli saklayan küçük bir Cloudflare Worker.

**Architecture:** `account/` altında, `relay/`'den bağımsız tek bir Worker. Veriler D1'de durur, kodlar Resend ile gönderilir. İki planın ilki budur; uygulama planı ([2026-12-26-account-app.md](2026-12-26-account-app.md)) buradaki API sözleşmesini kullanır.

**Tech Stack:** JavaScript (çalışma zamanı bağımlılığı yok), D1, Web Crypto, Resend HTTP API, testler için `node:test` + Miniflare, Wrangler 4.

**Spec:** [docs/superpowers/specs/2026-12-26-email-account-design.md](../specs/2026-12-26-email-account-design.md)

## Global Constraints

- Kod 6 haneli, 10 dakika geçerli, tek kullanımlık, 5 yanlış denemede iptal.
- Adres başına dakikada 1, saatte 5 kod. Ağ (IPv4 adresi veya IPv6 /64) başına günde 20 kod; ağın yalnızca HMAC özeti bir gün saklanır. IP başına `/v1/code` ve `/v1/login` için dakikada 20 istek.
- `/v1/code`, adres kayıtlı olsa da olmasa da aynı yanıtı verir.
- E-posta, kod, Steam ID, maç kodu ve oturum anahtarı hiçbir zaman loglanmaz.
- Kodlar HMAC-SHA-256, oturum anahtarları SHA-256 özetiyle, ayarlar AES-GCM ile şifreli saklanır.
- `relay/` değişmez; hiçbir şey saklamaz.
- Commit mesajları küçük harfle ve kısa; `Co-Authored-By` satırı eklenmez.
- Bütün iş `email-account` dalında yapılır. `main`'e birleştirme uygulama planının son görevindedir.
- Node 22 gerekir ve bu bilgisayarda kurulu değildir. Kurmadan önce sahibine sorulur.

## Review Focus

- Büyük harfli veya başında/sonunda boşluk olan e-posta: aynı hesap açılmalı (Görev 1 ve 2).
- Resend hata verince: kullanıcı bir dakika beklemeden yeniden deneyebilmeli (Görev 1).
- Aynı kodla aynı anda iki giriş: yalnızca biri başarılı olmalı (Görev 2).
- Eski kod, yeni kod istendikten sonra yazılınca: reddedilmeli (Görev 2).
- Bozuk JSON veya çok büyük ayar: 500 değil, anlaşılır 4xx dönmeli (Görev 3).

## API sözleşmesi

Gövdeler JSON'dur. Oturum isteyenler `Authorization: Bearer <token>` alır. Hatalar `{"error":"<kod>"}` biçimindedir.

| İstek | Gövde | Başarı | Hatalar |
|---|---|---|---|
| `GET /health` | | 200 `{ok:true}` | |
| `POST /v1/code` | `{email}` | 200 `{ok:true}` | 400 `bad_email`, 429 `too_soon`, 429 `too_many`, 429 `network_full`, 502 `mail_failed`, 503 `mail_full` |
| `POST /v1/login` | `{email, code, news}` | 200 `{token, email, news, revision, settings}` | 401 `wrong_code`, 429 `too_many` |
| `GET /v1/settings` | | 200 `{revision, settings, news}` | 401 `signed_out`, 500 `settings_unreadable` |
| `PUT /v1/settings` | `{settings}` | 200 `{revision}` | 400 `bad_request`, 401, 413 `too_large` |
| `PUT /v1/news` | `{news}` | 200 `{news}` | 400, 401 |
| `POST /v1/logout` | | 200 `{ok:true}` | 401 |
| `DELETE /v1/account` | | 200 `{ok:true}` | 401 |

- `settings`: sunucunun içine bakmadığı bir JSON nesnesi; kayıt yoksa `null`. En çok 32 KiB.
- `revision`: kayıt yoksa 0, her `PUT`'ta 1 artar.
- `news: true` izni açar. Girişte `news: false` var olan izni kapatmaz; kapatmak için `PUT /v1/news` kullanılır.
- Tanınmayan yol 404 `not_found`, gövdesi okunamayan istek 400 `bad_request`.

## Dosyalar

| Dosya | Görevi |
|---|---|
| `account/src/index.js` | Yönlendirme, istek okuma, yanıt ve hata biçimi |
| `account/src/login.js` | Kod gönderme, giriş, oturum bulma, çıkış |
| `account/src/data.js` | Ayarlar, duyuru izni, hesap silme |
| `account/src/crypto.js` | HMAC, SHA-256, AES-GCM, rastgele değerler |
| `account/src/mail.js` | Resend'e tek çağrı |
| `account/migrations/0001_init.sql` | Tablolar |
| `account/test/helpers.js`, `account/test/*.test.js` | Miniflare kurulumu ve testler |
| `account/wrangler.toml`, `account/package.json`, `account/README.md` | Kurulum |
| `.github/workflows/account.yml` | Test ve yayın |

---

### Task 1: İskelet, tablolar ve kod gönderme

**Files:**
- Create: `account/package.json`, `account/wrangler.toml`, `account/migrations/0001_init.sql`, `account/src/{index,login,crypto,mail}.js`, `account/test/helpers.js`
- Test: `account/test/code.test.js`

**Interfaces:**
- Produces:
  - `crypto.js`: `hmacHex(keyB64, text)`, `sha256Hex(text)`, `randomCode()` (6 haneli metin, sapmasız), `randomToken()` (32 bayt, base64url)
  - `mail.js`: `sendCode(env, email, code)` → `"ok" | "full" | "failed"`
  - `login.js`: `cleanEmail(text)` → metin veya `null`; `requestCode(env, email, now)`
  - `index.js`: `class ApiError(status, code)`; `now` milisaniye cinsinden `Date.now()`
  - `helpers.js`: `start({mail})` → `{call(method, path, {body, token, ip}), db, mails, stop()}`

- [ ] **Step 1: Kurulum dosyalarını yaz**

`package.json`: `"type":"module"`, `"scripts":{"test":"node --test test/"}`, geliştirme bağımlılıkları `miniflare` ve `wrangler` (4.x; kilit dosyası commit'lenir).

`wrangler.toml`:

```toml
name = "csclipper-account"
main = "src/index.js"
compatibility_date = "2026-12-01"
workers_dev = false

[[routes]]
pattern = "account.csclipper.com"
custom_domain = true

[[d1_databases]]
binding = "DB"
database_name = "csclipper-account"
# Filled in when the database is created (Task 4).
database_id = "00000000-0000-0000-0000-000000000000"

[[ratelimits]]
name = "IP_LIMIT"
namespace_id = "7301"

  [ratelimits.simple]
  limit = 20
  period = 60

# Secrets: RESEND_API_KEY, CODE_KEY and SETTINGS_KEY (32 random bytes each, base64).
```

`0001_init.sql`:

```sql
CREATE TABLE users (
  id TEXT PRIMARY KEY, email TEXT NOT NULL UNIQUE, created_at INTEGER NOT NULL,
  news_at INTEGER, news_text TEXT
);
CREATE TABLE codes (
  id INTEGER PRIMARY KEY, email TEXT NOT NULL, code_hash TEXT NOT NULL,
  sent_at INTEGER NOT NULL, expires_at INTEGER NOT NULL,
  tries INTEGER NOT NULL DEFAULT 0, used INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX codes_email ON codes (email, sent_at);
CREATE TABLE sessions (
  token_hash TEXT PRIMARY KEY, user_id TEXT NOT NULL,
  created_at INTEGER NOT NULL, used_at INTEGER NOT NULL
);
CREATE INDEX sessions_user ON sessions (user_id);
CREATE TABLE settings (
  user_id TEXT PRIMARY KEY, revision INTEGER NOT NULL, data TEXT NOT NULL, updated_at INTEGER NOT NULL
);
```

- [ ] **Step 2: `helpers.js` yaz**

Miniflare'i `src/*.js` modülleri ve boş bir D1 ile açar, `0001_init.sql`'i uygular, sabit test anahtarları verir. Worker'ın dışarı isteklerini `outboundService` ile yakalar: `https://api.resend.com/emails` çağrılarının gövdesini `mails`'e ekler ve `mail` seçeneğindeki durumu (`200`, `429`, `500`) döner. Başka adrese istek testi düşürür. `IP_LIMIT` bağlanmaz; Worker bağ yokken sınırı atlar.

- [ ] **Step 3: Düşen testleri yaz** (`code.test.js`)

```js
test("sends a six digit code", async () => {
  const r = await s.call("POST", "/v1/code", { body: { email: "a@example.com" } });
  assert.equal(r.status, 200);
  assert.deepEqual(r.json, { ok: true });
  assert.deepEqual(s.mails[0].to, ["a@example.com"]);
  assert.match(s.mails[0].text, /\b\d{6}\b/);
  const row = await s.db.prepare("SELECT * FROM codes").first();
  assert.equal(row.expires_at - row.sent_at, 600_000);
  assert.ok(!JSON.stringify(row).includes(s.mails[0].text.match(/\b\d{6}\b/)[0]));
});
test("capitals and spaces are the same address", async () => {
  await s.call("POST", "/v1/code", { body: { email: "  A@Example.com " } });
  assert.equal((await s.db.prepare("SELECT email FROM codes").first()).email, "a@example.com");
});
test("one code a minute, five an hour", async () => {
  // Arka arkaya ikinci istek: 429 too_soon.
  // sent_at'i 61 sn geri alarak 5 kod gönder; altıncısı: 429 too_many.
  // Hepsini 61 dk geri alınca: 200.
});
test("a failed mail does not make the player wait", async () => {
  // mail: 500 -> 502 mail_failed; mail: 429 -> 503 mail_full; codes tablosu boş kalır.
});
test("a bad address is refused", async () => {
  // "", "a", "a@b", "a b@c.de", 255 karakterlik adres -> 400 bad_email, mail gitmez.
});
```

- [ ] **Step 4: Testlerin düştüğünü gör**

Run: `cd account && npm install && npm test`
Expected: FAIL (`requestCode` yok)

- [ ] **Step 5: Kodu yaz**

`requestCode` sırası: adresi temizle (trim, küçük harf, en çok 254 karakter, `/^[^\s@]+@[^\s@]+\.[^\s@]+$/`), 1 saatten eski `codes` satırlarını sil, sınırları say, satırı ekle, maili gönder, gönderilemezse satırı sil. `code_hash = hmacHex(CODE_KEY, email + ":" + code)`.

Mail: gönderen `CS Clipper <account@csclipper.com>`, konu `Your CS Clipper code`, metin:

```
Your CS Clipper code is 123456.

It works for 10 minutes. If you did not ask for it, you can ignore this e-mail.
```

- [ ] **Step 6: Testler geçsin**

Run: `npm test`
Expected: PASS

- [ ] **Step 7: Commit**

```bash
git add account && git commit -m "send sign in codes by e-mail"
```

### Task 2: Giriş, oturum ve çıkış

**Files:**
- Modify: `account/src/login.js`, `account/src/index.js`
- Test: `account/test/login.test.js`

**Interfaces:**
- Consumes: Görev 1'deki `cleanEmail`, `hmacHex`, `sha256Hex`, `randomToken`
- Produces: `login(env, {email, code, news}, now)`; `sessionUser(env, request, now)` → `{id, email, news_at}` veya `ApiError(401, "signed_out")`; `logout(env, request)`; `NEWS_TEXT = "2026-12"`; `helpers.js` içinde `signIn(s, email, {news})` → token

- [ ] **Step 1: Düşen testleri yaz**

```js
test("a code signs in once", async () => {
  // Doğru kod: 200; token 43 karakter, news false, revision 0, settings null.
  // Aynı kod yeniden: 401 wrong_code.
});
test("the same code twice at once signs in once", async () => {
  // Promise.all ile iki giriş: durumlar sıralanınca [200, 401].
});
test("five wrong tries end the code", async () => {
  // 5 yanlış denemenin her biri 401; ardından doğru kod da 401.
});
test("an expired code and an older code are refused", async () => {
  // expires_at geçmişe alınınca 401. İkinci kod istendikten sonra ilk kod 401, ikincisi 200.
});
test("signing in again finds the same account", async () => {
  // "a@example.com" ve " A@EXAMPLE.com": users tablosunda 1 satır, sessions'ta 2 satır.
});
test("news is only switched on by signing in", async () => {
  // news:true -> news_at dolu, news_text "2026-12". Sonraki giriş news:false -> yanıtta news true.
});
test("logout ends only this session", async () => {
  // İki oturumdan biri çıkar: onun GET /v1/settings isteği 401, diğeri 200.
});
test("the token is not in the database", async () => {
  // sessions satırlarının JSON'u token'ı içermez.
});
```

- [ ] **Step 2: Düştüklerini gör.** Run: `npm test`. Expected: yeni testler FAIL

- [ ] **Step 3: Kodu yaz.** Aynı anda gelen denemelerin sınırı aşmaması için sıra şudur:

```sql
-- 1. Denemeyi say ve en yeni kodun özetini al. Satır dönmezse: wrong_code.
UPDATE codes SET tries = tries + 1
 WHERE id = (SELECT id FROM codes WHERE email = ?1 ORDER BY id DESC LIMIT 1)
   AND used = 0 AND tries < 5 AND expires_at > ?2
 RETURNING id, code_hash;
-- 2. Özet tutuyorsa kodu harca. Satır dönmezse başka istek önce davranmıştır: wrong_code.
UPDATE codes SET used = 1 WHERE id = ?1 AND used = 0 RETURNING id;
```

Kullanıcı `INSERT ... ON CONFLICT(email) DO NOTHING` ile eklenir. `sessionUser`, `used_at` bir günden eskiyse günceller. IP sınırı `index.js`'te `CF-Connecting-IP` ile uygulanır, aşılırsa 429 `too_many`. Bu görevde `GET /v1/settings` yalnızca `{revision:0, settings:null, news}` döner.

- [ ] **Step 4: Testler geçsin.** Run: `npm test`. Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add account && git commit -m "sign in with a code, sign out"
```

### Task 3: Ayarlar, duyuru izni ve hesap silme

**Files:**
- Create: `account/src/data.js`
- Modify: `account/src/index.js`, `account/src/crypto.js`, `account/src/login.js`
- Test: `account/test/data.test.js`

**Interfaces:**
- Consumes: `sessionUser`, `signIn`
- Produces: `seal(keyB64, userId, text)`, `open(keyB64, userId, sealed)` (rastgele 12 bayt IV, `userId` ek doğrulama verisi); `readSettings(env, userId)` → `{revision, settings}`; `writeSettings`, `setNews`, `deleteAccount`

- [ ] **Step 1: Düşen testleri yaz**

```js
test("settings come back and count up", async () => {
  // PUT {settings:{steamid:"7656..."}} -> revision 1; ikinci PUT -> 2;
  // GET ve yeni bir giriş aynı settings ile revision 2 döner.
});
test("settings are unreadable in the database", async () => {
  // settings satırının JSON'unda "7656" ve maç kodu geçmez.
  // Satır başka kullanıcının user_id'sine kopyalanınca onun GET'i 500 settings_unreadable.
});
test("one player never sees another's settings", async () => { /* b'nin GET'i: settings null */ });
test("broken and huge bodies are refused", async () => {
  // "{" -> 400 bad_request; settings dizi veya metin -> 400; 32 KiB + 1 -> 413 too_large.
});
test("news can be switched off", async () => { /* PUT {news:false} -> news_at NULL */ });
test("deleting the account leaves no row", async () => {
  // DELETE -> 200. users, codes, sessions, settings içinde bu kullanıcıya ait 0 satır;
  // diğer oturumu da 401; aynı adresle giriş boş, yeni bir hesap açar.
});
test("nothing private is logged", async () => {
  // Bütün akış boyunca Worker çıktısında e-posta, kod, token ve steamid geçmez.
});
```

- [ ] **Step 2: Düştüklerini gör.** Run: `npm test`. Expected: yeni testler FAIL

- [ ] **Step 3: Kodu yaz.** Revizyon tek sorguda artar (`ON CONFLICT(user_id) DO UPDATE SET revision = revision + 1 ... RETURNING revision`). Silme `DB.batch` ile tek işlemdir. `login` yanıtı artık `readSettings` sonucunu taşır; kayıt çözülemezse giriş başarısız olmaz, `settings: null` ile gerçek `revision` döner.

- [ ] **Step 4: Testler geçsin.** Run: `npm test`. Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add account && git commit -m "keep settings encrypted, delete accounts"
```

### Task 4: Yayın

**Files:**
- Create: `.github/workflows/account.yml`, `account/README.md`
- Modify: `account/wrangler.toml` (`database_id`)

- [ ] **Step 1: Workflow'u yaz.** `relay.yml` örnek alınır. `account/**` değişen her push ve PR'da `npm ci && npm test` çalışır. Yalnızca `main`'de ve `CLOUDFLARE_API_TOKEN` varsa sırayla: `wrangler d1 migrations apply DB --remote`, `wrangler deploy`, dolu olan `RESEND_API_KEY`, `CODE_KEY`, `SETTINGS_KEY` için `wrangler secret put`.

- [ ] **Step 2: README'yi yaz.** API tablosu, ne saklandığı, gereken secret'lar ve şu uyarı: `SETTINGS_KEY` değişirse veya kaybolursa kayıtlı ayarlar okunamaz.

- [ ] **Step 3: Sahibinin adımları (burada durulur)**

1. Resend hesabı açılır, `csclipper.com` doğrulanır.
2. D1, AB'de kalacak şekilde oluşturulur ve kimliği `wrangler.toml`'a yazılır: `npx wrangler d1 create csclipper-account --jurisdiction eu`. Bu seçim sonradan değiştirilemez.
3. Cloudflare API anahtarına "D1: Edit" izni eklenir; "Edit Cloudflare Workers" şablonunda olmayabilir.
4. `RESEND_API_KEY`, `CODE_KEY`, `SETTINGS_KEY` GitHub secret'ı olarak girilir. Son ikisi rastgele 32 bayttır (`openssl rand -base64 32`) ve `SETTINGS_KEY`'in bir kopyası güvenli bir yerde saklanır.

- [ ] **Step 4: İlk yayın.** Sahibinin onayıyla `account/` klasöründen `npx wrangler d1 migrations apply DB --remote` ve `npx wrangler deploy` elle çalıştırılır, secret'lar girilir.

Run: `curl -s https://account.csclipper.com/health`
Expected: `{"ok":true}`

Sahibi kendi adresine kod ister, giriş yapar ve hesabı siler; D1'de satır kalmadığına bakılır.

- [ ] **Step 5: Commit**

```bash
git add account .github/workflows/account.yml && git commit -m "test and deploy the account server"
```
