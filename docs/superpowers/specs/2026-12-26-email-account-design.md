# E-posta hesabı: tasarım

Tarih: 26 Aralık 2026. Durum: onay bekliyor.

## Amaç

CS Clipper hesapsız da çalışır, ama Steam bilgileri ve ayarlar yalnızca e-postayla hesap açanlarda kalır. Hesapsız kullananın bilgileri uygulama her kapandığında gider. Böylece insanların hesap açmak için bir sebebi olur ve sahibinin elinde, izin verenlere yeni sürümleri duyurabileceği bir liste oluşur.

**Hedefler**

- Hesapsız kullanımda hiçbir özellik kilitli değildir. Tek fark, bilgilerin kapanışta gitmesidir.
- Hesap açmak bir dakikadan kısa sürer ve şifre istemez.
- Hesabı olan, yeni bir bilgisayarda girişten sonra kaldığı yerden devam eder.
- Kimse neyin ne zaman silineceğini sonradan öğrenmez; uygulama bunu önceden söyler.

**Bu işin dışında kalanlar**

- Duyuru mailini göndermek. Burada yalnızca izin toplanır.
- Şifreyle, Google'la veya Steam'le hesap açmak.
- Demo ve klipleri buluta yüklemek.

**Olmaması gerekenler**

- Demoların, kliplerin veya kurgu düzenlemelerinin silinmesi.
- Güncellemeyi alan mevcut kullanıcının bilgilerinin haber verilmeden gitmesi.
- Sunucuya ulaşılamadığı için uygulamanın açılmaması.

## Kararlar

"Sahibi" işaretli olanlar sahibinin kararıdır, "öneri" işaretli olanlar onay bekler.

| Konu | Karar | Kimden |
|---|---|---|
| Hesapsız kullanımda bilgiler | Her kapanışta gider | Sahibi |
| Hesap türü | E-posta | Sahibi |
| Giriş | Maille gelen 6 haneli kod, şifre yok | Öneri |
| Hesabın ayarları | Sunucuda şifreli yedeklenir | Öneri |
| Klasör seçimleri | Hesapsızda da kalır | Öneri |
| Mevcut kullanıcılar | Silmeden önce bir kez sorulur | Öneri |
| Mail servisi | Resend, ücretsiz plan | Öneri |

## Hesapsız kullanım

Steam bilgileri ve ayarlar yalnızca bellekte durur, diske hiç yazılmaz. Bu yüzden uygulama çökse veya bilgisayar kapansa da bunlar geride kalmaz. Maç listesi kalır; içinde oyuncu adı ve maçların paylaşım kodları vardır. Demoların yanındaki analiz dosyalarında (`.moments.json`) da oynayanların Steam ID'si geçer. Bunlar demoya ait olduğu için silinmez; uygulama onlardan giriş bilgisi doldurmaz.

| Kapanınca gider | Kalır |
|---|---|
| Steam ID, maç geçmişi kodu, son paylaşım kodu | Demolar, klipler ve kurgu düzenlemeleri |
| Kişisel Steam API anahtarı | Maç listesi (`library.json`) |
| Overlay, HUD ve kesme ayarları | Demo, izleme ve klip klasörü seçimleri |
| Otomatik klip anahtarı, CS2 konsol adresi | "Kurulum: Not now" seçimi |

Klasör seçimleri kalır, çünkü giderse başka klasöre kaydedilmiş klipler uygulamada kaybolmuş gibi görünür. `clipper.toml` kullanıcının kendi dosyasıdır, ona dokunulmaz.

**Kapanış sayılmayanlar:** Uygulama içi güncellemenin ve "Install" düğmesinin yaptığı yeniden başlatma. Eski program bilgileri yeni programa diske yazmadan devreder (standart girdi üzerinden).

**Kullanıcının gördükleri** (uygulama İngilizce olduğu için metinler İngilizce):

Steam bölümünde, şimdiki "Kept in ... on this PC only" satırının yerinde:

```
Not saved. Your Steam details and settings are cleared when you
close CS Clipper.                         [ Keep them with your e-mail ]
```

Girilmiş bir bilgi varken uygulama ilk kez kapatılırken, bilgisayar başına bir kez:

```
Close and clear your details?
Without an account, your Steam details and settings are cleared now.
Your demos and clips stay.
            [ Keep them with your e-mail ]   [ Close ]
```

## Hesap açma ve giriş

Hesap açmak ile giriş yapmak aynı adımdır.

```
E-mail  [ you@example.com            ]
[ ] E-mail me about new versions
We store your e-mail, and your Steam ID, match history code and
clip settings encrypted. Privacy
                                    [ Send code ]

Code    [ 4 8 1 _ _ _ ]   Sent to you@example.com. Send again in 0:52
```

- Duyuru kutusu işaretsiz gelir. İşaretlenmese de hesap açılır.
- Kod 10 dakika geçerlidir, bir kez kullanılır ve 5 yanlış denemede iptal olur.
- Sunucu, adres kayıtlı olsa da olmasa da aynı yanıtı verir.
- Hesapta kayıt yoksa uygulamadaki bilgiler hesaba yazılır. Uygulama boşsa hesaptakiler gelir. İkisi de doluysa hangisinin kalacağı bir kez sorulur.

Hesap bölümünde e-posta, duyuru anahtarı, **Sign out** ve **Delete account** bulunur.

- **Sign out:** Bu bilgisayardaki kayıtlı bilgiler silinir, hesaptakiler durur.
- **Delete account:** Sunucudaki her şey silinir. D1 geri alma için eski kopyayı kısa bir süre daha tutar; gizlilik metni bunu söyler. Bu bilgisayardaki bilgiler, hesapsız kullanımdaki gibi, uygulama kapanınca gider.

## Hesaplı kullanım

`account.toml` bugünkü gibi bilgisayarda durur, yanına oturum anahtarını tutan `session.toml` gelir. Oturum dosyası da yalnızca kullanıcının okuyabileceği izinlerle yazılır.

- **Yedeklenen:** Steam ID, maç geçmişi kodu, son paylaşım kodu, overlay, HUD ve kesme ayarları.
- **Bu bilgisayarda kalan:** klasörler, kişisel Steam API anahtarı, CS2 konsol adresi, otomatik klip anahtarı.
- **Ne zaman:** Kaydedince ve son paylaşım kodu ilerleyince yüklenir. Açılışta sunucudaki sürüm daha yeniyse indirilir. İki bilgisayar çakışırsa son kaydeden kazanır.
- **Sunucuya ulaşılamazsa:** Uygulama bilgisayardaki kopyayla çalışır, yüklemeyi sonra yeniden dener.
- **Oturum sunucuda geçersizse:** Dosya silinmez, yeniden giriş istenir. Sunucudaki bir hata kimsenin bilgisini silmemelidir.

## Mevcut kullanıcılar

Yeni sürüm açıldığında `account.toml` var ama oturum yoksa bir kez sorulur:

```
CS Clipper now keeps your details only with an account
        [ Keep them with your e-mail ]   [ Continue without ]
```

- **Continue without:** Dosyadaki klasör seçimleri kalır, gerisi diskten silinir ve o oturum boyunca bellekte kullanılır.
- **Seçim yapılmazsa:** Dosyaya dokunulmaz, sonraki açılışta yeniden sorulur.

## Komut satırı

- Yeni komutlar: `cs2clip account login`, `cs2clip account logout`.
- Hesap varken her şey bugünkü gibi çalışır.
- Hesap yokken `cs2clip account set` ve `cs2clip account signin` kaydetmez, girişe yönlendirir. `cs2clip fetch` Steam bilgilerini o çalıştırma için sorar. Soramayacağı bir ortamdaysa ne yapılacağını yazıp hata koduyla çıkar.
- `account.toml` var ama seçim henüz yapılmamışsa komutlar dosyayı kullanmaya devam eder ve bir satır uyarı yazar.

## Sunucu

Steam relay'inden ayrı bir Cloudflare Worker (`account/`) ve bir D1 veritabanı. Relay böylece "hiçbir şey saklamaz" sözünü korur. Alan adının DNS'i zaten Cloudflare'de olduğu için adres `account.csclipper.com` olabilir.

| Tablo | İçerik |
|---|---|
| `users` | kimlik, e-posta, açılış zamanı, duyuru izninin zamanı ve onaylanan metnin sürümü |
| `codes` | e-posta, kodun HMAC özeti, son geçerlilik, deneme sayısı |
| `sends` | gönderilen her kod için zaman ve isteyen ağın HMAC özeti; bir gün sonra silinir |
| `sessions` | anahtarın özeti, kullanıcı, son kullanım |
| `settings` | kullanıcı, sürüm numarası, AES-GCM ile şifreli ayarlar |

| İstek | İş |
|---|---|
| `POST /v1/code` | Kod gönderir |
| `POST /v1/login` | Kodu doğrular, oturum açar |
| `GET`, `PUT /v1/settings` | Ayarları okur, yazar |
| `PUT /v1/news` | Duyuru iznini açar, kapatır |
| `POST /v1/logout` | Oturumu kapatır |
| `DELETE /v1/account` | Hesaba ait her satırı siler |

- Şifreleme ve HMAC anahtarları Worker secret'ıdır. Veritabanı tek başına sızarsa Steam kodları okunamaz.
- Sınırlar: adres başına dakikada 1, saatte 5 kod; ağ başına günde 20 kod (D1'de sayılır). IP başına ayrıca Workers hız sınırı. Günlük sınır, tek kişinin 100 maillik günlük kotayı bitirmesini zorlaştırmak içindir. IP adresinin kendisi saklanmaz.
- E-posta, kod, Steam ID ve maç kodu hiçbir zaman loglanmaz.

**Mail servisi**

| | Ücret | Sınır |
|---|---|---|
| **Resend** (öneri) | Ücretsiz | Günde 100, ayda 3.000 mail |
| Cloudflare Email Sending | Workers Paid, ayda en az 5 dolar | Ayda 3.000 mail dahil |

Cloudflare'in ücretsiz planı yalnızca doğrulanmış kendi adreslerine gönderir. Başlangıçta günde 100 kod yeter. Sınır dolarsa uygulama "yarın tekrar dene" der ve hesapsız çalışmayı sürdürür. Gönderim tek bir fonksiyonda durur, servis sonradan değiştirilebilir.

## Değerlendirilen yollar

1. **Hesap yalnızca kaydetmeyi açar, sunucuda sadece e-posta durur.** En az veri budur. Ama hesap yeni bilgisayarda işe yaramaz ve hesap açmanın karşılığı zayıf kalır.
2. **Hesap kaydetmeyi açar ve ayarları yedekler (öneri).** Hesabın gerçek bir faydası olur. Karşılığında sunucuda şifreli Steam bilgisi saklanır.
3. **Hazır kimlik servisi (Clerk, Auth0 vb.).** Giriş kısmı hazır gelir, ama masaüstü uygulamasında tarayıcıya gidip dönmek gerekir ve ayarlar için yine sunucu yazılır.

Hesapsız bilgileri silmek için de iki yol vardı: diske yazıp kapanışta silmek veya hiç yazmamak. İlki çökmede bilgiyi geride bıraktığı için ikincisi seçildi.

## Metin değişiklikleri

Uygulamanın yeni sürümüyle aynı anda yayımlanır:

- Sitedeki gizlilik bölümü: "There is no CS Clipper account" kalkar. Ne saklandığı, nerede durduğu (Cloudflare, Resend) ve nasıl silineceği yazılır. Bağlanılan yerler listesine hesap sunucusu eklenir.
- README: "there is no account to make" cümlesi, `account.toml` bölümü ve komutlar.
- Sürüm notu: Hesapsız bilgilerin artık kapanışta silindiği ilk satırda yazılır.

## Sahibinin yapacakları

- Resend hesabını açmak, alan adını doğrulamak ve anahtarı GitHub secret'ı olarak girmek.
- D1 veritabanı ve Worker için Cloudflare yetkisini vermek.
- KVKK aydınlatma metnini, yurt dışına veri aktarımını ve duyuru için İYS gerekip gerekmediğini bir uzmana kontrol ettirmek. Bu belge hukuki görüş değildir.

## Sıra ve test

1. Sunucu: kod süresi, deneme sınırı, tekrar kullanılan kod, hız sınırı, başkasının ayarına erişememe, hesap silinince satır kalmaması.
2. Uygulamada kayıt katmanı: hesapsızken diske Steam bilgisi yazılmadığı, arka plan işlerinin (Steam kontrolü, otomatik klip) bellekteki bilgiyi kullandığı, klasör seçimlerinin kaldığı.
3. Uygulama ekranları ve komut satırı: mevcut kullanıcı sorusu, kapanış uyarısı, güncellemeden sonra devretme, çevrimdışı açılış.
4. Metinler ve yayın.

## Yapana bırakılanlar

- Kayıt katmanının iç yapısı. Bugün `Account::load` ve `Account::save` arka plan işlerinden (`src/auto.rs`, `src/fetch/sync.rs`) de doğrudan dosyaya gidiyor; hepsi aynı katmandan geçmelidir.
- Ekran düzeni ve kesin metinler. Yukarıdakiler taslaktır.
