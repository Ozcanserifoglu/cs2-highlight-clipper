# CS2 demolarını otomatik indirme: kaynaklar ve öneri

Araştırma tarihi: 21 Aralık 2026. Hesap açılmadı, hiçbir yere giriş yapılmadı, kod yazılmadı.

## Kısa özet

| Kaynak | Özcan'dan gereken | Otomatik çalışan | Sınırlar |
|---|---|---|---|
| Valve MM / Premier (resmi Web API + Game Coordinator) | Steam Web API anahtarı, maç geçmişi kimlik doğrulama kodu, son maçının paylaşım kodu; GC adımı için Steam'in açık olduğu PC ya da ayrı bir bot Steam hesabı | Yeni maçların paylaşım kodları → demo linki → indirme | Demolar yaklaşık 30 gün (bazı kaynaklar 1 ay) duruyor; Web API'nin hız sınırı sıkı; GC'den "son maçlar" listesi sadece son 8 maç |
| FACEIT | Data API anahtarı (Developer Portal'dan) yalnızca maç listesi için | Maç listesi ve maçın demo kaynak adresi | Asıl indirme için gereken Downloads API onaylı erişim istiyor ve başvurular şu an kapalı. Yani FACEIT demosu indirmek bugün elle (Watch Demo butonu) |
| Leetify Public API | Leetify anahtarı | İstatistik verisi | Demo dosyası vermiyor görünüyor; arşiv tutmak kurallarına aykırı. Bu iş için uygun değil |

**Önerim (ilk prototip):** Valve tarafı, Windows oyun PC'sinde, Steam açıkken. Şifre ya da bot hesap gerekmiyor. FACEIT için şimdilik "yarı otomatik": program İndirilenler klasörünü izler, Özcan Watch Demo'ya bastığında demoyu kendisi alıp işler.

---

## 1. Valve (resmi matchmaking, Premier, competitive)

### 1a. Yeni maçları bulmak: Steam Web API
Kaynak: Valve Developer Wiki, "Counter-Strike: Global Offensive Access Match History"
https://developer.valvesoftware.com/wiki/Counter-Strike:_Global_Offensive_Access_Match_History

- Uç nokta: `GET https://api.steampowered.com/ICSGOPlayers_730/GetNextMatchSharingCode/v1`
- Parametreler: `key` (geliştiricinin Steam Web API anahtarı), `steamid`, `steamidkey` (oyuncunun "game authentication code"u), `knowncode` (bilinen son paylaşım kodu).
- Yanıtlar: 200 → `result.nextcode` bir sonraki maçın kodu; 202 → zaten en güncel maç (`n/a`); 403 → geçersiz auth code; 412 → knowncode geçersiz, kullanıcı yeni kod verene kadar durulmalı; 429/503 → yavaşla.
- Hız sınırı sayı olarak verilmiyor; "sıkı ve geliştiriciler arasında paylaşımlı" deniyor.
- Auth code'u kullanıcı Steam Yardım sitesinden oluşturuyor ve istediği zaman iptal edebiliyor. Geliştiricinin Steam Web API Kullanım Koşulları'na uyması gerekiyor.
- Not: Sayfa CS:GO döneminden kalma ve CS2'den hiç bahsetmiyor. Ama aşağıdaki cs-demo-downloader projesi aynı yöntemle CS2'de Premier, competitive ve wingman demolarını indirdiğini söylüyor. Wingman'in bu yolla geldiğini resmi kaynakta doğrulayamadım.

Özcan'dan gereken: kendi Steam hesabıyla alınan ücretsiz bir Steam Web API anahtarı, auth code ve son maçının paylaşım kodu (CS2'de maç detayında görünüyor).

### 1b. Paylaşım kodundan demo linkine: Game Coordinator (GC)
Web API sadece paylaşım kodu veriyor, demo linki vermiyor. Link Steam Game Coordinator'dan alınıyor:

- Paylaşım kodu çözülünce `matchId`, `outcomeId`, `token` çıkıyor (csgo.readthedocs.io, `request_full_match_info`).
- GC'ye `CMsgGCCStrike15_v2_MatchListRequestFullGameInfo` gönderiliyor, yanıt `CMsgGCCStrike15_v2_MatchList`.
- Demo adresi `roundstatsall` dizisinin son elemanının `map` alanında. Kaynak: claabs/cs-demo-downloader, `src/steam-gc.ts`: `url: match.roundstatsall.at(-1)?.map`.
- Adresin `replayNNN.valve.net/730/....dem.bz2` biçiminde olduğunu biliyorum ama bu araştırmada okuduğum bir kaynakta doğrulayamadım. İlk prototipte gerçek bir yanıta bakıp teyit etmek gerekiyor.

GC'ye bağlanmanın iki yolu var:

**Yol A: Özcan'ın PC'sindeki açık Steam üzerinden (önerdiğim)**
- akiver/boiler-writter (MIT lisanslı, Windows/macOS/Linux için hazır sürümler var): Steamworks SDK ile GC'den `CMsgGCCStrike15_v2_MatchList` mesajını alıp dosyaya yazıyor. Argümansız çalışınca son maçları, `matchId outcomeId token` verilince tek bir maçı yazıyor. https://github.com/akiver/boiler-writter
- CS Demo Manager bu aracı kullanıyor. Belgelerine göre Steam açık ve hesaba bağlı olmalı, CS2 arka planda kısa süre açılıyor, "son maçlar" listesi GC'nin verdiği son 8 maçla sınırlı ve demo linki maçtan 1 ay sonra geçersiz oluyor. CS Demo Manager Steam şifresi istemiyor. https://cs-demo-manager.com/docs/guides/downloads
- Artısı: şifre, bot hesap yok. Kayıt da zaten aynı PC'de CS2 + OBS ile yapılacak.
- Eksisi: PC açık ve Steam girişli olmalı. CS2 açıkken çalışıp çalışmadığını (CS2 zaten açıksa çakışma) denemek gerekiyor; okuduğum sayfalar bunu söylemiyor.

**Yol B: Bulutta ayrı bir bot Steam hesabıyla**
- claabs/cs-demo-downloader (Docker, Node): "auth code mode" ikinci bir bot hesabı + Steam Web API anahtarı + her kullanıcı için authCode, steamId64, oldestShareCode istiyor; bot hesap CS2'yi kısa süre "başlatıp" GC'den maç verisini çekiyor. https://github.com/claabs/cs-demo-downloader
- Kütüphane: DoctorMcKay/node-globaloffensive, `requestGame(shareCode)` ile; giriş yapılmış bir steam-user oturumu gerekiyor. https://www.npmjs.com/package/globaloffensive
- Aynı projenin "GCPD mode"u ise Özcan'ın kendi Steam kullanıcı adı ve şifresini (ve isteğe bağlı Steam Guard shared_secret'ını) istiyor. Ana hesabın şifresini bir programa vermek riskli; bunu önermiyorum.
- Koşullar: Bot hesapla otomatik GC erişimi Leetify gibi servislerin de kullandığı bir yöntem, ama Steam Abone Sözleşmesi'nin bu konuda ne dediğini bu araştırmada okumadım. Gri alan sayılır.

### 1c. Saklama süresi
- csdb.gg: competitive ve Premier demoları yaklaşık 30 gün duruyor. https://csdb.gg/guides/demo-guide/
- CS Demo Manager: demo linki maçtan 1 ay sonra geçersiz oluyor.
- Yani program en az ayda bir (tercihen her maçtan sonra) çalışmalı.

## 2. FACEIT

### 2a. Maç listesi: Data API (erişilebilir)
- Anahtar Developer Portal'daki App Studio'dan oluşturuluyor; `Authorization: Bearer <api_key>`. Server side / client side seçimi var. https://docs.faceit.com/docs/data-api/
- Ücretsiz olup olmadığı ve hız sınırları okuduğum sayfalarda yazmıyor.
- Maç detayında `demo_url` alanı var (dizi). Kaynak: Rust `faceit` crate'inin tip tanımı, `demo_url: Option<Vec<String>>`. https://docs.rs/crate/faceit/latest/source/src/types.rs
- Ama bu adres "private by default" bir bulut kaynağı; doğrudan indirilemiyor.

### 2b. Demo dosyası: Downloads API (şu an kapalı)
Kaynak: https://docs.faceit.com/getting-started/Guides/download-api
- `POST /download/v2/demos/download`, gövde `{ "resource_url": "..." }`, yanıt `payload.download_url` (imzalı adres). Örnek dosya `.dem.gz` (gzip).
- Downloads API kapsamlı özel bir erişim anahtarı istiyor ve erişim onaya bağlı. **Başvurular şu an duraklatılmış, form kapalı**; e-postayla gelen talepler de değerlendirilmiyor.
- "Match Demo Ready" webhook'u ile demonun hazır olduğu haber alınabiliyor (yine uygulama kurulumu gerekiyor).
- Geçmiş: FACEIT Şubat 2024'te demo indirmeyi ücretli modele geçirdi; Leetify'a yıllık tahmini 270.000 € fiyat çıktı ve Leetify FACEIT otomatik içe aktarmayı durdurdu. https://leetify.com/blog/faceit-changes/
- CS Demo Manager da FACEIT'in indirmeyi özel bir API'ye kısıtladığını ve uygulama içi indirmenin geri geleceği tarih olmadığını söylüyor.
- Elle indirme: maç odasında "Watch Demo"; demolar 30 gün duruyor ve sıkıştırılmış geliyor. https://support.faceit.com/hc/en-us/articles/10622392832412-How-to-download-and-watch-a-CS2-demo

Sonuç: FACEIT demosunu tam otomatik ve kurallara uygun indirmenin bugün bir yolu yok. Tarayıcıyı Özcan'ın girişiyle otomatikleştirmek (scraping) FACEIT koşullarına aykırı olabilir; önermiyorum.

Yarı otomatik çözüm: Data API ile son FACEIT maçlarını listele, Özcan Watch Demo'ya bassın, program İndirilenler klasöründeki `.dem.gz` dosyasını görüp açsın ve işlemeye başlasın.

## 3. Diğerleri
- **Leetify Public API**: İstatistik veriyor; demo linki verdiğine dair bir şey bulamadım. Kuralları yanıtları en fazla 8 saat önbelleğe almaya izin veriyor, arşiv tutmayı yasaklıyor. https://leetify.com/blog/leetify-api-developer-guidelines
- **leetify/leetify-gcpd-upload**: Steam GCPD sayfalarındaki demo linklerini okuyan Chrome eklentisiydi; Kasım 2023'te arşivlenmiş.
- **jakoch/csgo-cli**: CS:GO dönemi; demo indirmiyor, paylaşım kodu üretip csstats.gg'ye yüklüyor.
- **CS Demo Manager** (akiver): Valve demolarını otomatik indirebiliyor (tray'de açık kalırsa, Steam açıkken). Kendi programımızı yazmadan önce "indirme" kısmını hemen çözmek isteyen için en hızlı yol bu.

## 4. Önerilen ilk prototip akışı (Windows oyun PC'si)
1. Rust programı `GetNextMatchSharingCode` ile yeni paylaşım kodlarını bulur (Web API anahtarı + auth code + başlangıç kodu ayar dosyasında).
2. Her kodu `matchId/outcomeId/token`a çözer, boiler-writter'ı bu üçüyle çağırır (Steam açık olmalı).
3. Çıkan protobuf'tan `roundstatsall[son].map` adresini okur, `.dem.bz2`yi indirir ve açar.
4. demoparser2 ile peek analizine geçer.
5. FACEIT için ayrıca İndirilenler klasörünü izler.



## Doğrulayamadıklarım
- Valve demo adresinin tam biçimi (`replayNNN.valve.net/...dem.bz2`).
- Wingman demolarının Web API paylaşım kodu zincirine dahil olup olmadığı (cs-demo-downloader dahil diyor, resmi kaynak yok).
- FACEIT Data API'nin ücretsiz olup olmadığı ve hız sınırları.
- boiler-writter'ın CS2 açıkken çalışıp çalışmadığı.
- Steam Abone Sözleşmesi'nin bot hesap kullanımı hakkında ne dediği.
