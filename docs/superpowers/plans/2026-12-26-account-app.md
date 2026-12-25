# Account in the App Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Steam bilgileri ve ayarlar yalnızca e-posta hesabı olanlarda kalır; hesapsızda uygulama kapanınca gider.

**Architecture:** Bütün okuma ve yazmalar yeni `AccountStore` katmanından geçer. Katman hesapsızken bilgileri bellekte, hesaplıyken `account.toml` ve `session.toml` içinde tutar. Sunucuyla konuşan kod (`cloud.rs`) ve eşitleme kuralları (`cloud_sync.rs`) arayüzden ayrıdır; hem uygulama hem komut satırı bunları kullanır.

**Tech Stack:** Rust 2024, eframe/egui 0.38, ureq 3, serde, toml, egui_kittest. Yeni bağımlılık yok.

**Spec:** [docs/superpowers/specs/2026-12-26-email-account-design.md](../specs/2026-12-26-email-account-design.md). Sunucu sözleşmesi: [2026-12-26-account-server.md](2026-12-26-account-server.md), "API sözleşmesi" bölümü.

## Global Constraints

- Hesapsızken Steam ID, maç kodu, son paylaşım kodu, API anahtarı, overlay, HUD, kesme, otomatik klip ve konsol adresi diske yazılmaz.
- Hesapsızda da kalanlar: `demos_dir`, `watch_dir`, `clips_dir`, `install_hidden`, `close_told`; ayrıca demolar, klipler, `library.json`, `.moments.json`.
- Yedeklenenler: `steamid`, `auth_code`, `last_share_code`, `hud`, `cut`, `overlay`. Overlay'in filigran resim yolu yedeklenmez.
- Sunucuya ulaşılamaması uygulamayı durdurmaz; oturumun geçersiz olması dosya silmez.
- E-posta, kod, token, maç kodu ve API anahtarı loglara, hata metinlerine ve `Debug` çıktısına girmez.
- Hesapsız kullanımda uygulama hesap sunucusuna hiç istek atmaz.
- Arayüz metinleri İngilizcedir.
- Her görev sonunda: `cargo fmt --all --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-features`, `cargo check --no-default-features --bins`.
- Commit mesajları küçük harfle ve kısa; `Co-Authored-By` satırı eklenmez.
- Dal `email-account`. `site/` değişiklikleri `main`'e girince hemen yayımlandığı için birleştirme sürümle aynı anda yapılır.

## Review Focus

- Kaydedilirken yeni bir değişiklik yapılması: ikinci değişiklik de sunucuya gitmeli (Görev 5).
- Çevrimdışıyken **Sign out**: gönderilmemiş değişiklik sessizce kaybolmamalı (Görev 5 ve 6).
- Başka bilgisayarda olmayan filigran resmi: bu bilgisayarın resim yolu silinmemeli (Görev 1).
- Bozuk `account.toml` veya `session.toml`: üstüne yazılmamalı, uygulama açılmalı (Görev 2).
- Hesapsızken arka planda biten Steam kontrolü: bellekteki paylaşım kodunu ilerletmeli, diske yazmamalı (Görev 3).

## Dosyalar

| Dosya | Görevi |
|---|---|
| `src/fetch/account.rs` | `Account`; yerel ve yedeklenen alanların ayrımı |
| `src/fetch/store.rs` (yeni) | `AccountStore`, `Session`: neyin nerede durduğu |
| `src/fetch/net.rs` | `Http`'ye JSON isteği |
| `src/fetch/cloud.rs` (yeni) | Hesap sunucusunun istemcisi |
| `src/fetch/cloud_sync.rs` (yeni) | Giriş sonrası, eşitleme, çıkış ve silme kuralları |
| `src/gui/account.rs` (yeni) | Hesap bölümü, giriş penceresi, sorular |
| `src/gui/{app,matches,mod,updater}.rs`, `src/cli.rs`, `src/auto.rs`, `src/fetch/sync.rs` | Yeni katmanı kullanma |

---

### Task 1: Yerel ve yedeklenen alanları ayır

**Files:** Modify and test: `src/fetch/account.rs`

**Interfaces:**
- Produces:
  - `Account.close_told: bool` (yeni alan)
  - `#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)] #[serde(default)] pub struct Synced { steamid, auth_code, last_share_code, hud: String, cut: Option<bool>, overlay: Option<Overlay> }`; `Debug` maç kodunu gizler
  - `Account::synced(&self) -> Synced`, `Account::apply(&mut self, s: &Synced)`
  - `Account::local_only(&self) -> Account`, `Account::has_details(&self) -> bool` (`*self != self.local_only()`)

- [ ] **Step 1: Düşen testleri yaz**

```rust
#[test]
fn local_only_keeps_folders_and_nothing_private() {
    let l = full().local_only(); // full(): her alanı dolu bir hesap
    assert_eq!((l.demos_dir.as_str(), l.watch_dir.as_str(), l.clips_dir.as_str()), ("d", "w", "c"));
    assert!(l.install_hidden && l.close_told);
    let text = toml::to_string(&l).unwrap();
    for private in ["76561198000000001", "ABCD-EFGHI-JKLM", "CSGO-", "APIKEY"] {
        assert!(!text.contains(private));
    }
    assert!(!l.has_details() && full().has_details());
    assert!(!l.auto_clips && l.overlay.is_none() && l.cs2_console.is_empty());
}
#[test]
fn synced_leaves_out_what_belongs_to_this_pc() {
    // JSON'da API anahtarı, klasörler, konsol adresi ve filigran resim yolu yok.
}
#[test]
fn applying_keeps_this_pcs_picture_and_folders() {
    // apply sonrası steamid yeni; clips_dir, steam_api_key ve watermark.image eski değerinde.
}
#[test]
fn a_newer_overlay_does_not_break_the_rest() {
    // overlay'i tanınmayan bir JSON: steamid okunur, overlay None (mevcut `lenient` davranışı).
}
```

- [ ] **Step 2: Düştüklerini gör.** Run: `cargo test --lib account`. Expected: FAIL
- [ ] **Step 3: Kodu yaz.** `lenient` bugün `toml::Value` okuyor; JSON'dan da okuyabilmesi için genel hale getirilir.
- [ ] **Step 4: Testler geçsin.** Run: `cargo test --lib account`. Expected: PASS
- [ ] **Step 5: Commit:** `git commit -am "tell apart what stays on the pc and what an account keeps"`

### Task 2: `AccountStore`

**Files:** Create and test: `src/fetch/store.rs`; Modify: `src/fetch/mod.rs`

**Interfaces:**
- Consumes: Görev 1
- Produces:

```rust
pub enum Mode { SignedIn, SignedOut, Undecided }
pub struct Session { pub token: String, pub email: String, pub news: bool,
                     pub revision: u64, pub pending: bool, pub expired: bool } // Debug token'ı gizler
#[derive(Clone)] pub struct AccountStore { /* dir + Arc<Mutex<State>> */ }
impl AccountStore {
    pub fn open(dir: &Path) -> AccountStore;
    pub fn mode(&self) -> Mode;
    pub fn load(&self) -> Result<Account>;
    pub fn save(&self, a: &Account) -> Result<()>;
    pub fn update(&self, f: impl FnOnce(&mut Account)) -> Result<Account>;
    pub fn session(&self) -> Option<Session>;
    pub fn set_session(&self, s: &Session) -> Result<()>;
    pub fn sign_in(&self, s: Session, a: &Account) -> Result<()>;
    pub fn sign_out(&self, keep_until_close: bool) -> Result<()>;
}
```

Kurallar:
- `open`: `session.toml` varsa `SignedIn`. Yoksa ve `account.toml` `has_details()` ise veya okunamıyorsa `Undecided`. Yoksa `SignedOut`.
- `SignedIn` ve `Undecided`: bugünkü gibi dosyadan okur, dosyaya yazar. `SignedIn`'de `synced()` değiştiyse `pending = true` olur.
- `SignedOut`: bellekten okur, belleğe yazar. Dosyaya yalnızca `local_only()` değişince ve yalnızca o yazılır.
- `sign_out(true)`: dosyada `local_only()` kalır, `session.toml` silinir, bilgiler bellekte sürer. `sign_out(false)`: bellektekiler de silinir. `Undecided` için "Continue without" `sign_out(true)` çağırır.
- `session.toml` `write_private` ile yazılır.

- [ ] **Step 1: Düşen testleri yaz**

```rust
#[test]
fn signed_out_details_never_touch_the_disk() {
    let dir = tempfile::tempdir().unwrap();
    let s = AccountStore::open(dir.path());
    assert!(matches!(s.mode(), Mode::SignedOut));
    s.save(&full()).unwrap();
    assert_eq!(s.load().unwrap(), full());
    assert_eq!(s.clone().load().unwrap(), full()); // arka plan işleri aynı belleği görür
    for f in std::fs::read_dir(dir.path()).unwrap() {
        let text = std::fs::read_to_string(f.unwrap().path()).unwrap();
        assert!(!text.contains("76561198000000001") && !text.contains("ABCD-EFGHI-JKLM"));
    }
    let next = AccountStore::open(dir.path()).load().unwrap();
    assert_eq!(next, full().local_only());
}
#[test] fn an_old_file_waits_for_a_choice() {
    // account.toml dolu, oturum yok: Undecided; dosya değişmez; yeniden open: yine Undecided.
    // sign_out(true): load() == full(), dosyada yalnızca yerel alanlar; yeniden open: SignedOut.
}
#[test] fn signed_in_keeps_everything_and_marks_changes() {
    // sign_in sonrası yeniden open: SignedIn, load() == full().
    // hud değişince pending true; yalnızca clips_dir değişince pending false.
}
#[test] fn sign_out_empties_the_app_unless_told() { /* false: load() == local_only(); true: full() */ }
#[test] fn broken_files_are_left_alone() {
    // Bozuk account.toml: Undecided, load() Err, dosya baytı baytına aynı.
    // Bozuk session.toml: SignedIn, session() None, account.toml okunur, iki dosya da aynı.
}
#[cfg(unix)] #[test] fn session_file_is_private() { /* izinler 0600 */ }
```

- [ ] **Step 2: Düştüklerini gör.** Run: `cargo test --lib store`. Expected: FAIL
- [ ] **Step 3: Kodu yaz**
- [ ] **Step 4: Testler geçsin.** Run: `cargo test --lib store`. Expected: PASS
- [ ] **Step 5: Commit:** `git add src/fetch && git commit -m "keep signed out details in memory only"`

### Task 3: Herkes yeni katmanı kullansın

**Files:** Modify: `src/fetch/sync.rs`, `src/auto.rs`, `src/gui/matches.rs`, `src/gui/app.rs`, `src/gui/mod.rs`, `src/cli.rs`; Test: `src/fetch/sync.rs`, `src/gui/app/tests.rs`

**Interfaces:**
- Consumes: `AccountStore`
- Produces: `Ctx.store: &'a AccountStore` (yeni alan; `dir` kütüphane için kalır); `auto::run(home, store, settings, cancel, log)`; `refresh_analyses(dir, store, settings, log)`; `MatchesView.store: AccountStore`

- [ ] **Step 1: Düşen testleri yaz**

```rust
#[test] fn a_check_without_an_account_moves_the_code_in_memory() {
    // Hesapsız store, bellekte START: check_steam sonrası store.load().last_share_code == NEW,
    // klasördeki hiçbir dosyada auth_code ve steamid yok (library.json'daki paylaşım kodları serbest).
}
#[test] fn saving_the_form_without_an_account_writes_no_details() {
    // GUI: matches_app(boş klasör), form doldurulur, "Save": alanlar durur, account.toml yok.
}
```

- [ ] **Step 2: Düştüklerini gör.** Run: `cargo test --all-features`. Expected: FAIL (derlenmez)
- [ ] **Step 3: Çağrıları taşı.** `src/` içinde test dışındaki her `Account::load` ve `.save(` çağrısı store üzerinden geçer; `Account::load/save` yalnızca `store.rs` ve testlerden çağrılır. `steam_sign_in` ve `matches.rs`'teki iş bitişi `store.update` / `store.load` kullanır.
- [ ] **Step 4: Kontrol et**

Run: `cargo test --all-features`; ardından `grep -rn "Account::load" src --include=*.rs`
Expected: PASS; `store.rs` ve test modülleri dışında eşleşme yok

- [ ] **Step 5: Commit:** `git commit -am "send every read and save through the account store"`

### Task 4: Sunucu istemcisi

**Files:** Create and test: `src/fetch/cloud.rs`; Modify: `src/fetch/net.rs`, `src/fetch/mod.rs`

**Interfaces:**
- Consumes: `Synced`, sunucu planındaki sözleşme
- Produces:

```rust
// net.rs, Http içinde; varsayılanı post_form gibi hata döner
fn send_json(&self, method: &str, url: &str, token: Option<&str>, body: Option<&str>) -> Result<(u16, Body)>;
// cloud.rs
pub const DEFAULT_ACCOUNT_SERVER: &str = "https://account.csclipper.com";
pub fn account_server() -> String; // CS2CLIP_ACCOUNT_SERVER kazanır; https:// veya http://127.0.0.1
pub struct Cloud<'a> { pub http: &'a dyn Http, pub base: String }
pub struct Remote { pub revision: u64, pub settings: Option<Synced>, pub news: bool }
pub struct Login { pub token: String, pub email: String, pub remote: Remote } // Debug token'ı gizler
pub enum CloudError { BadEmail, TooSoon, TooMany, NetworkFull, MailFull, WrongCode, SignedOut, Offline, Server(u16) }
// send_code(email), login(email, code, news) -> Login, settings(token) -> Remote,
// put_settings(token, &Synced) -> u64, set_news(token, bool) -> bool, logout(token), delete_account(token)
```

`CloudError` metinleri (`Display`):

| Değer | Metin |
|---|---|
| `BadEmail` | That does not look like an e-mail address. |
| `TooSoon` | Wait a minute before asking for another code. |
| `TooMany` | Too many tries. Try again in an hour. |
| `NetworkFull` | Too many codes were sent to your network today. Try again tomorrow; the app works without an account. |
| `MailFull` | No more codes can be sent today. Try again tomorrow; the app works without an account. |
| `WrongCode` | That code is wrong or has expired. |
| `SignedOut` | You are signed out. Sign in again. |
| `Offline` | Could not reach the account server. Check your connection. |
| `Server` | The account server had a problem (HTTP {0}). Try again later. |

- [ ] **Step 1: Düşen testleri yaz.** Yöntemi, adresi, token'ı ve gövdeyi kaydedip hazır yanıt dönen bir `FakeHttp` ile: her çağrının yöntemi, yolu ve gövdesi sözleşmeye uyar; her hata kodu doğru `CloudError` olur; ağ hatası `Offline`, JSON olmayan 200 `Server(200)` olur; hiçbir `Display` ve `Debug` çıktısında e-posta, kod veya token geçmez; `account_server()` `http://example.com` değerini yok sayıp varsayılanı döner.
- [ ] **Step 2: Düştüklerini gör.** Run: `cargo test --lib cloud`. Expected: FAIL
- [ ] **Step 3: Kodu yaz.** `UreqHttp::send_json`, `agent.run` ile `Content-Type: application/json` gönderir.
- [ ] **Step 4: Testler geçsin.** Run: `cargo test --lib cloud`. Expected: PASS
- [ ] **Step 5: Commit:** `git add src/fetch && git commit -m "talk to the account server"`

### Task 5: Eşitleme kuralları

**Files:** Create and test: `src/fetch/cloud_sync.rs`; Modify: `src/fetch/mod.rs`

**Interfaces:**
- Consumes: `AccountStore`, `Cloud`
- Produces:

```rust
pub enum AfterLogin { Done, Choose(Login) }
pub enum Keep { ThisPc, Account }
pub fn finish_login(store: &AccountStore, login: Login) -> Result<AfterLogin>;
pub fn choose(store: &AccountStore, login: Login, keep: Keep) -> Result<()>;
pub enum SyncDone { Nothing, Sent, Received }
pub fn sync(store: &AccountStore, cloud: &Cloud) -> Result<SyncDone, CloudError>;
pub enum SignOutError { Unsent, Other(String) }
pub fn sign_out(store: &AccountStore, cloud: &Cloud, anyway: bool) -> Result<(), SignOutError>;
pub fn delete_account(store: &AccountStore, cloud: &Cloud) -> Result<(), CloudError>;
```

Kurallar:
- `finish_login`: hesap boşsa buradakiler kalır ve `pending` olur. Burası boşsa (`Synced::default()`) hesaptakiler uygulanır. İkisi aynıysa bir şey olmaz. Farklıysa `Choose` döner ve seçime kadar diske hiçbir şey yazılmaz.
- `sync`: `pending` ise gönderir; değilse sunucunun `revision`'ı büyükse uygular. `SignedOut` yanıtı `expired = true` yapar, dosyalara dokunmaz.
- `sign_out`: önce bekleyeni gönderir. Gönderemezse ve `anyway` değilse `Unsent` döner. Sonra sunucudaki oturumu kapatmayı dener (başarısızlığı yok sayılır) ve `store.sign_out(false)` çağırır.
- `delete_account`: yalnızca sunucu 200 dönerse `store.sign_out(true)` çağırır.

- [ ] **Step 1: Düşen testleri yaz**

```rust
#[test] fn first_login_sends_what_is_here() {}          // hesap boş: pending, sync -> Sent, sunucuda aynı Synced
#[test] fn login_on_a_new_pc_brings_everything_back() {} // burası boş: steamid gelir, clips_dir durur
#[test] fn two_different_sets_ask_and_write_nothing() {} // Choose; session.toml yok; Keep'in iki hali de denenir
#[test] fn a_change_during_the_upload_is_sent_next() {
    // Sahte sunucu PUT sırasında store'da hud'ı değiştirir: sync sonrası pending hâlâ true,
    // ikinci sync yeni hud'ı gönderir, sonra pending false.
}
#[test] fn newer_settings_arrive_and_older_do_not() {}   // revision 3 > 2: Received; 2 == 2: Nothing
#[test] fn offline_changes_wait() {}                     // Offline; pending true, dosyalar aynı
#[test] fn an_ended_session_deletes_nothing() {}         // 401: expired true, account.toml aynı
#[test] fn signing_out_offline_warns_first() {}          // Unsent; anyway=true: load() == local_only()
#[test] fn deleting_offline_changes_nothing() {}         // Offline: hâlâ SignedIn
#[test] fn deleting_keeps_details_until_close() {}       // 200: load() dolu, diskte yalnızca yerel alanlar
```

Her testin gövdesi, yanındaki yorumdaki koşulu `assert` eder.

- [ ] **Step 2: Düştüklerini gör.** Run: `cargo test --lib cloud_sync`. Expected: FAIL
- [ ] **Step 3: Kodu yaz.** Gönderim sonrası `pending`, yalnızca `store.load()?.synced()` gönderilenle hâlâ aynıysa kapanır.
- [ ] **Step 4: Testler geçsin.** Run: `cargo test --lib cloud_sync`. Expected: PASS
- [ ] **Step 5: Commit:** `git add src/fetch && git commit -m "keep an account's settings in step"`

### Task 6: Uygulamada giriş ve hesap bölümü

**Files:** Create: `src/gui/account.rs`; Modify: `src/gui/mod.rs`, `src/gui/app.rs`, `src/gui/matches.rs`; Test: `src/gui/app/tests.rs`

**Interfaces:**
- Consumes: Görev 2, 4 ve 5
- Produces: `AccountView { pub open_login(&mut self), pub tick(&mut self, ctx, store), pub section(&mut self, ui, store), pub dialogs(&mut self, ctx, store) -> bool }` (`true`: hesap bilgileri değişti, form `store.load()` ile yenilenir); testler için `AccountView::with_http(Arc<dyn Http>)`; `ClipperApp.account_view`

Metinler:

| Yer | Metin |
|---|---|
| Hesapsız, eski "Kept in …" satırının yerinde | `Not saved. Your Steam details and settings are cleared when you close CS Clipper.` ve düğme `Keep them with your e-mail` |
| Hesaplı | `Saved to your account, {email}.` |
| Gönderilemeyen değişiklik | `Saved on this PC. Your account gets it when you are back online.` |
| Oturum bitti | `You are signed out of your account. Your details are still on this PC.` ve düğme `Sign in again` |
| Giriş penceresi | `E-mail`, `E-mail me about new versions` (işaretsiz), `We store your e-mail, and your Steam ID, match history code and clip settings encrypted.`, link `Privacy` (`https://csclipper.com/#privacy`), `Send code` |
| Kod adımı | `Code`, `Sent to {email}.`, `Send again` (60 sn sayaçlı), `Sign in`, `Use another e-mail` |
| Seçim | `Which settings do you want to keep?`, düğmeler `The ones on this PC`, `The ones in my account` |
| Bölüm | `E-mail me about new versions`, `Sign out`, `Delete account` |
| Gönderilmemişken çıkış | `Your last changes are not in your account yet.`, düğmeler `Sign out anyway`, `Stay signed in` |
| Silme onayı | `Delete your account? Your e-mail and everything stored with it are deleted. This cannot be undone. Your details on this PC are cleared when you close CS Clipper; demos and clips stay.`, düğmeler `Delete account`, `Cancel` |

- [ ] **Step 1: Düşen testleri yaz** (kittest, `FakeHttp` ile)

```rust
// Sahte istemci burada yeniden yazılır; kütüphanenin test kodu programdan görünmez.
#[test] fn without_an_account_the_app_says_details_are_not_saved() {}
    // "Keep them with your e-mail" görünür; FakeHttp'ye 0 istek gelir.
#[test] fn signing_in_keeps_the_details() {}
    // E-posta, "Send code", kod, "Sign in": /v1/login gövdesinde news false;
    // "Saved to your account, a@example.com." görünür; store SignedIn.
#[test] fn a_wrong_code_can_be_typed_again() {}   // 401: hata metni görünür, pencere açık, e-posta durur
#[test] fn different_settings_ask_which_to_keep() {}
#[test] fn received_settings_do_not_wipe_unsaved_typing() {}
    // Formda kaydedilmemiş değişiklik varken Received: yazılan metin durur.
#[test] fn deleting_asks_first() {}               // "Cancel": DELETE isteği gitmez
```

- [ ] **Step 2: Düştüklerini gör.** Run: `cargo test --all-features gui`. Expected: FAIL
- [ ] **Step 3: Kodu yaz.** İstekler `matches.rs`'teki `spawn` gibi ayrı iş parçacığında çalışır, arayüz beklemez. `tick`: açılışta bir kez ve `pending` iken eşitler; hatadan sonra 60 saniye bekler. Pencereler `egui::Modal`.
- [ ] **Step 4: Testler geçsin.** Run: `cargo test --all-features gui`. Expected: PASS
- [ ] **Step 5: Commit:** `git add src/gui && git commit -m "sign in with an e-mail to keep your details"`

### Task 7: Mevcut kullanıcı sorusu ve kapanış uyarısı

**Files:** Modify: `src/gui/account.rs`, `src/gui/app.rs`; Test: `src/gui/app/tests.rs`

**Interfaces:**
- Consumes: `Mode::Undecided`, `sign_out(true)`, `close_told`
- Produces: `ClipperApp.closing_for_restart: bool` (Görev 8 kullanır)

Metinler:
- Soru: başlık `CS Clipper now keeps your details only with an account`; metin `Until you choose, nothing changes. Without an account, your Steam details and settings are cleared when you close the app. Your demos and clips stay.`; düğmeler `Keep them with your e-mail`, `Continue without`.
- Kapanış: başlık `Close and clear your details?`; metin `Without an account, your Steam details and settings are cleared now. Your demos and clips stay.`; düğmeler `Keep them with your e-mail`, `Close`.

- [ ] **Step 1: Düşen testleri yaz**

```rust
#[test] fn an_old_file_asks_once() {}
    // "Continue without": form dolu kalır, dosyada steamid yok; yeniden açılışta soru yok.
#[test] fn no_choice_changes_nothing() {}  // Pencere kapanır: account.toml aynı, sonraki açılışta soru yine var.
#[test] fn closing_the_sign_in_brings_the_question_back() {}
#[test] fn the_first_close_warns_and_the_next_does_not() {}
    // Hesapsız ve dolu: kapanış isteği iptal edilir, uyarı görünür; "Close": kapanır, dosyada close_told = true.
#[test] fn nothing_to_lose_closes_right_away() {} // Boş, hesaplı, Undecided veya closing_for_restart: uyarı yok.
```

- [ ] **Step 2: Düştüklerini gör.** Run: `cargo test --all-features gui`. Expected: FAIL
- [ ] **Step 3: Kodu yaz.** `ViewportInfo::close_requested()` ile yakalanır, `ViewportCommand::CancelClose` ile durdurulur.
- [ ] **Step 4: Testler geçsin.** Run: `cargo test --all-features gui`. Expected: PASS
- [ ] **Step 5: Commit:** `git commit -am "say before details are cleared"`

### Task 8: Yeniden başlatmada devretme

**Files:** Create and test: `src/gui/handover.rs`; Modify: `src/gui/mod.rs`, `src/gui/updater.rs`, `src/gui/app.rs`

**Interfaces:**
- Produces: `handover::start(exe: &Path, store: &AccountStore) -> std::io::Result<()>`; `handover::take(reader: impl Read, store: &AccountStore)`; `Start.handover: bool` (`--handover` seçeneği)

- [ ] **Step 1: Düşen testleri yaz**

```rust
#[test] fn details_cross_a_restart() {}    // Yazılan metin take ile okununca load() == full(); diskte steamid yok.
#[test] fn a_broken_handover_starts_empty() {} // Boş veya bozuk girdi: hata yok, load() yerel alanlar.
#[test] fn handover_flag_opens_the_app() {}    // Start::from_args(["--handover"]) -> handover true.
#[test] fn signed_in_hands_nothing_over() {}   // SignedIn ve Undecided: --handover ve veri gönderilmez.
```

- [ ] **Step 2: Düştüklerini gör.** Run: `cargo test --all-features handover`. Expected: FAIL
- [ ] **Step 3: Kodu yaz.** Hesapsız ve doluysa çocuk `--handover` ile, `Stdio::piped()` girdiyle açılır; hesap TOML olarak yazılıp boru kapatılır, yazma hatası yok sayılır. `run` girdiyi pencere açılmadan okur. `Updater::restart` ve `install_banner` bunu kullanır ve `closing_for_restart = true` yapar.
- [ ] **Step 4: Testler geçsin.** Run: `cargo test --all-features handover`. Expected: PASS
- [ ] **Step 5: Windows'ta elle dene.** Hesapsız Steam bilgisi gir, uygulamayı İndirilenler'den çalıştırıp **Install**'a bas. Expected: açılan kopyada bilgiler durur, `%APPDATA%\cs2clip` içinde steamid yoktur.
- [ ] **Step 6: Commit:** `git add src/gui && git commit -m "keep details across an update restart"`

### Task 9: Komut satırı

**Files:** Modify and test: `src/cli.rs`

**Interfaces:**
- Consumes: Görev 2, 4 ve 5
- Produces: `AccountCmd::Login`, `AccountCmd::Logout`

Davranış:

| Komut | Hesapsız |
|---|---|
| `account set` (klasör seçenekleriyle ve `--no-prompt`) | Klasörleri kaydeder |
| `account set` (diğer her hali), `account signin` | Kaydetmez, hata: `Steam details are only kept with an account. Run "cs2clip account login" first.` |
| `fetch`, `watch --steam-every` | Terminaldeyse `prompt_account` ile o çalıştırma için sorar; değilse aynı hata, çıkış kodu 1 |
| `watch`, `library`, `best`, `record` | Değişmez |

`Undecided` iken her şey dosyayla çalışır ve stderr'e yazılır: `Open CS Clipper or run "cs2clip account login" to choose how your details are kept.` Hesaplıyken `set`, `signin` ve `fetch` sonunda `sync` denenir; başarısızlığı uyarıdır, çıkış kodunu değiştirmez. `account` çıktısına `CS Clipper account` satırı eklenir.

- [ ] **Step 1: Düşen testleri yaz.** Geçici `--home` ile tablodaki her satır; `login`/`logout` ayrıştırması; hesapsız `account set --steamid … --no-prompt` sonrası klasörde steamid olmadığı.
- [ ] **Step 2: Düştüklerini gör.** Run: `cargo test --all-features cli`. Expected: FAIL
- [ ] **Step 3: Kodu yaz.** `login` e-postayı, `E-mail me about new versions? [y/N]` sorusunu ve kodu sorar; `Choose` gelirse `Keep the settings on this PC or in your account? [pc/account]` sorar.
- [ ] **Step 4: Testler geçsin.** Run: `cargo test --all-features cli`. Expected: PASS
- [ ] **Step 5: Commit:** `git commit -am "sign in from the command line"`

### Task 10: Metinler ve sürüm 0.14.0

**Files:** Modify: `site/src/components/Privacy.jsx`, `README.md`, `packaging/release-notes.md`, `Cargo.toml`, `Cargo.lock`

- [ ] **Step 1: Gizlilik bölümü.** Başlık `Your demos and clips stay on your PC` kalır. "There is no CS Clipper account…" cümlesi şununla değişir: `You can use CS Clipper without an account. Your Steam details and settings are then cleared each time you close it. The app never uploads your demos or clips.` Yeni `Your account` bölümü şunları söyler: e-postanın saklandığı; Steam ID, maç kodu ve klip ayarlarının şifreli saklandığı; verinin Cloudflare'de durduğu, kod maillerini Resend'in gönderdiği; kod istenince ağ adresinin yalnızca özetinin bir gün tutulduğu; duyuru izninin ayrı olduğu ve kapatılabildiği; **Delete account**'ın hepsini sildiği, veritabanı yedeğinin kısa bir süre daha durabildiği. "Steam details" ve "What it connects to" bölümleri buna göre güncellenir; hesap sunucusuna yalnızca giriş yapanların bağlandığı yazılır.
- [ ] **Step 2: README.** 9. satır, "Downloading your matches", "Where things are kept", komut listesi ve dosya haritası (`account/`, `src/fetch/store.rs`, `src/fetch/cloud.rs`).
- [ ] **Step 3: Sürüm notu.** İlk cümle: `New in 0.14.0: your Steam details and settings are only kept if you sign in with your e-mail. Without an account they are cleared when you close the app; your demos, clips and folders stay.` Devamı ilk açılıştaki soruyu anlatır.
- [ ] **Step 4: Tüm kontroller.** Global Constraints'teki dört komut ve `cd site && npm ci && npm run build`. Expected: hepsi geçer; `grep -rniE "no account to make|There is no CS Clipper account" README.md site/src` boş döner.
- [ ] **Step 5: Gerçek sunucuyla dene.** Sahibi kendi adresiyle: giriş, ikinci bir `CS2CLIP_HOME` ile giriş (ayarlar gelir), çevrimdışı açılış, hesap silme.
- [ ] **Step 6: Commit:** `git commit -am "bump to 0.14.0"`
- [ ] **Step 7: Yayın (sahibinin onayıyla).** KVKK/İYS kontrolünün bittiği sorulur. Dal `main`'e birleştirilir, `v0.14.0` etiketi gönderilir; site aynı push ile güncellenir.
