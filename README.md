# cs2-highlight-clipper

CS2 demosundaki hızlı, güzel peek'leri bulur, puanlar ve her an için hem öldürenin
hem de ölenin gözünden kayıt planı çıkarır. Tamamen Rust, tek bir `cs2clip` programı.

## Ne çalışıyor (v0.1)

| Parça | Durum |
|---|---|
| Demo okuma (`.dem`, `.dem.gz`, `.dem.bz2`) | Çalışıyor. Pozisyon, bakış açısı, spotted maskesi demoparser2 ile birebir aynı (2986 örnekte sıfır fark) |
| Peek bulma ve puanlama | Çalışıyor, test edildi |
| Kayıt planı (tick aralığı, POV'lar, CS2 konsol komutları, ffmpeg) | Çalışıyor, komutlar oyunda henüz denenmedi |
| CS2'yi konsoldan sürme (`-netconport`) | Taslak |
| OBS kontrolü | Yok, şimdilik elle ya da kısayol tuşuyla |
| Valve demo indirme | Paylaşım kodu çözme hazır; Steam Web API ve boiler-writter bağlantısı yapılacak |
| FACEIT | Otomatik indirme API'si kapalı; İndirilenler klasörünü okuma yardımcısı hazır |

## Kurulum

Rust kurulu olmalı (<https://rustup.rs>). Sonra:

```
cargo build --release
```

Program `target/release/cs2clip` (Windows'ta `cs2clip.exe`).

## Kullanım

```
cs2clip players maç.dem                    # oyuncular ve slotları
cs2clip analyze maç.dem -p Özcan -n 10     # Özcan'ın en iyi 10 peek'i
cs2clip analyze maç.dem --all --json a.json  # peek olmayan kill'ler dahil, JSON'a da yaz
cs2clip plan maç.dem -p Özcan -n 5 -o plan.json --demo-path-on-pc "C:\demos\maç.dem"
cs2clip record plan.json --dry-run         # CS2'ye gidecek komutları yazdırır
cs2clip sharecode CSGO-xxxxx-xxxxx-xxxxx-xxxxx-xxxxx
cs2clip config > clipper.toml              # ayarları düzenlemek için
cs2clip --config clipper.toml analyze maç.dem
```

`-p` steamid ya da isimden bir parça alır.

Örnek çıktı (herkese açık test demosu, de_mirage):

```
#1  score  93.3  round 7   NIGHTSOUL  ticks 41437-41824 (6.0s)
     -> povergo with ak47 | peak 215 u/s, shot at 0 u/s, stop 63ms | react 297ms | aim off 0.1° | 1 shot(s) | [wide swing, counter-strafe, one-tap, pre-aim]
        move 1.00 react 0.73 aim 1.00 finish 1.00 = 93.3
     record POVs: NIGHTSOUL (Killer), povergo (Victim)
```

## "Güzel hızlı peek"i nasıl anlıyor

Her silahlı kill için dövüşü öldürenin tarafından yeniden kurar:

1. **Atış serisi**: kill'e giden atışlar (önceki kill'den sonrakiler).
2. **Görünme anı**: kurbanın öldürene ilk göründüğü tick. Oyunun kendi görüş kontrolü
   olan `spotted` maskesinden geliyor (radar için kullanılan, birkaç tick'te bir güncelleniyor).
3. **Hareket**: ilk atıştan önceki 0,75 saniyedeki en yüksek hız, atış anındaki hız ve
   tam hızdan isabetli hıza ne kadar sürede düştüğü (counter-strafe).
4. **Nişan**: kurban göründüğünde nişangahın kafasına kaç derece uzak olduğu (pre-aim)
   ve atışa kadar ne kadar flick yapıldığı.

Bunlardan dört puan çıkar (0-1): **hareket**, **reaksiyon**, **nişan**, **bitiriş**
(tek mermi headshot en yüksek). Ağırlıklı toplam 0-100 puan. Aynı oyuncunun 3 saniye
içindeki kill'leri tek an olur, her ekstra kill +8 puan.

Peek sayılması için: en az 140 u/s hız, en az 24 birim yol ve atışta isabetli hıza yakın
olmak. Durup açı tutarak alınan kill'ler varsayılan olarak listelenmez (`--all` ile gelir).

Etiketler: `peek`, `wide swing`, `counter-strafe`, `one-tap`, `headshot`, `pre-aim`,
`flick`, `fast reaction`, `pre-fire`, `wallbang`, `through smoke`, `noscope`, `blind`.

Tüm eşikler `clipper.toml` ile değişir. Gerçek kliplere bakıp ayarlamak gerekecek.

## Kayıt (taslak)

Plan her an için şunları verir: CS2'de gidilecek tick, kimin gözünden izleneceği, süre,
konsol komutları ve iki POV'u yan yana ya da arka arkaya birleştiren ffmpeg komutu.

`cs2clip record`, CS2 `-netconport 2121` başlatma seçeneğiyle açıldığında komutları
TCP üzerinden gönderecek şekilde yazıldı, ama oyunda denenmedi. Varsayılan komutlar:
`playdemo`, `demo_gototick`, `spec_mode`, `spec_player`, `demo_resume`, `demo_pause`.
Bunlar `clipper.toml` içindeki `[record]` bölümünden değiştirilebilir.

## Test

```
cargo test                       # sahte verilerle birim testleri
sh scripts/fetch-test-demo.sh    # 60 MB herkese açık Mirage demosu (demoparser projesi, MIT)
cargo test --release             # gerçek demoyla uçtan uca test de çalışır
python scripts/validate_against_demoparser2.py demos/test_demo.dem   # demoparser2 ile karşılaştırma
```

Demo dosyaları `.gitignore`'da, repoya girmez.

## Henüz doğrulanmayanlar

- CS2 konsol komutlarının (özellikle `spec_player` ve `-netconport`) bugünkü CS2'de çalışıp çalışmadığı.
- `spotted` maskesinin gerçek görüşe göre ne kadar geciktiği; reaksiyon süreleri yaklaşık.
- Windows'ta derleme: `source2-demo` derlenirken `aws-lc-sys` de derleniyor; MSVC ile sorun çıkarsa
  ilk bakılacak yer orası.
- Puan ağırlıkları tek bir demoyla denendi.

## Mimari

```
src/parse.rs      demo -> Timeline (source2-demo)
src/model.rs      Timeline: oyuncular, tick örnekleri, kill, atış, raunt
src/detect/       peek bulma ve puanlama (sadece Timeline'a bakar, sahte veriyle test edilir)
src/plan.rs       anlar -> kayıt planı, konsol komutları, ffmpeg
src/record.rs     CS2 konsolunu sürme (taslak)
src/download.rs   paylaşım kodu, Steam Web API yanıtları, demo klasörü (taslak)
docs/demo-sources.md  demoları nereden ve nasıl indirebileceğimiz
```
