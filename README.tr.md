# vidi-wallet — VIDI için kuantum sonrası cüzdan

**Diller:** [English](README.md) · [العربية](README.ar.md) · [Deutsch](README.de.md) · [Ελληνικά](README.el.md) · [Español](README.es.md) · [Français](README.fr.md) · [עברית](README.he.md) · [Hrvatski](README.hr.md) · [Bahasa Indonesia](README.id.md) · [Italiano](README.it.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Português](README.pt.md) · [Română](README.ro.md) · [Русский](README.ru.md) · [Slovenčina](README.sk.md) · [Svenska](README.sv.md) · [Türkçe](README.tr.md) · [简体中文](README.zh.md)

> **Çeviri temeli:** 2026-12-17 tarihinde [README.md](README.md) ile eşitlendi; İngilizce özgün metin bağlayıcıdır.

**VIDI'yi ML-DSA-87 (FIPS 204) anahtarlarla tutun ve taşıyın** — yığında
hiçbir yerde ECDSA yok. Bu, VIDI adil lansman projesinin cüzdan uygulamasıdır;
konuştuğu düğüm kardeş depoda
[`vidi-node`](https://github.com/vidichain/vidi-node) yaşar.

Küçük, denetlenebilir bir komut satırı aracıdır: anahtar üretimi ve saklaması, bakiye
sorgulama, transferler, stake kilitleme/kilit açma ve üç yönetişim fiili (öner,
oyla, itiraz et). Her işlem, düğüme tek bir bayt ulaşmadan önce yerelde
kurulur, imzalanır ve kendi kendine doğrulanır.

---

## 1. Kavramlar

| terim | anlamı |
|---|---|
| **anahtar dosyası** | diskte 4896 baytlık ML-DSA-87 gizli anahtarı, sahibine özel (Unix'te `0600`, Windows'ta yalnızca kullanıcıya ait ACL) |
| **adres** | `vidi1` + 66 onaltılık = sürüm baytı `0x01` + `sha256(public key)`'in ilk 32 baytı; tel üzerinde 33 bayt |
| **tVIDI / atoms** | görüntüleme birimi ile tamsayı temel birim: `1 tVIDI = 10^9 atoms`. Tüm aritmetik tamsayıdır; tutarlar tam olarak ayrıştırılır |
| **nonce** | v0.3 hesap başına sayaç. Bir işlem yalnızca `tx.nonce` hesabın **kullanılmış nonce** değerine eşitse geçerlidir (`acct`'ten sayılır) |
| **kayıtlı** | hesabın hiç gönderip göndermediği. Kayıtlı olmayan bir hesabın **ilk harcaması**, **ortak anahtarını** ("tanık") taşımak zorundadır |
| **lock / unlock** | stake kilitleme / kilit açma işlemleri (alıcı alanı yok) |
| **yönetişim** | bir parametre değişikliği önerme, bir öneriye oy verme veya vouch çelişki kanıtı sunma. İlk günden wire-geçerli, ancak düğüm yönetişim etkinleştirme yüksekliği ayarlanana kadar bunları reddeder |
| **vouch** | bir doğrulayıcının blok başlığı üzerindeki imzası (çelişki kanıtı iki çelişkili başlığı + vouch'larını taahhüt eder) |

Adresler sağlama toplamı taşımaz, bu yüzden tek karakterlik bir yazım hatası yerelde saptanamaz.
`send`, ağa dokunmadan önce alıcıyı stderr'e yansıtır — kopyaladığınız
kaynakla karşılaştırın.

---

## 2. Hızlı başlangıç — anahtardan ilk harcamaya, oradan yönetişime

```sh
# 0. build once (the node side lives in the vidi-node repository):
#    cargo build -p tnet-node --bin vidid-genesis
#    TN_TEST_SKIP_GPU=1 vidid-genesis --mode ordering --data <dir> \
#        --rpc 127.0.0.1:9211 --gossip 127.0.0.1:9212   # CPU-only test gate

# 1. a key and its address:
cargo run --release -- keygen my.key
cargo run --release -- show my.key

# 2. fund it — from the faucet (`vidi-faucet`), or by mining a block to the
#    address above, then check it landed:
cargo run --release -- balance my.key 127.0.0.1:9211

# 3. first spend (testnet tokens have no value):
cargo run --release -- send my.key 127.0.0.1:9211 vidi1… 1.0

# 4. governance: propose a parameter change, vote on it, or submit
#    equivocation evidence:
cargo run --release -- gov-propose my.key 127.0.0.1:9211 vouch-slash-bps 100
cargo run --release -- gov-vote my.key 127.0.0.1:9211 <propose-tx-id> yes
cargo run --release -- gov-challenge my.key 127.0.0.1:9211 evidence.json
```

Anahtar dosyaları sırdır — asla commit etmeyin (`.gitignore` `*.key` dosyalarını hariç tutar).

Makinenizin dışındaki bir düğüme bağlanmak mainnet'te sabitlenmiş (pinned) TLS üzerine biner — cüzdanı uzak bir düğüme yönlendirmeden önce `TN_NODE_PIN` ayarlayın (bkz. §10).

---

## 3. Komutlar

| komut | ne yapar |
|---|---|
| `keygen <key-file>` | bir anahtar üretir (üzerine yazmayı reddeder; dosyayı anahtar baytları var olmadan önce sağlamlaştırır) |
| `show <key-file>` | `vidi1…` adresini ve ortak anahtar parmak izini yazdırır |
| `balance <key-file> <node>` | zincir ucu + bakiye / kilitli / kullanılmış nonce / kayıtlı, düğümün `acct` RPC'si üzerinden |
| `send <key-file> <node> <to> <tVIDI>` | bir `vidi1…` adresine transfer |
| `lock <key-file> <node> <tVIDI>` | bir stake kilitleme işlemi gönderir |
| `unlock <key-file> <node> <tVIDI>` | bir stake kilit açma işlemi gönderir |
| `gov-propose <key-file> <node> <param> <bps>` | bir yönetişim parametresi değişikliği önerir (`param` = `vouch-slash-bps` / `challenger-share-bps` / `missed-vouch-penalty-bps` veya id `0`/`1`/`2`) |
| `gov-vote <key-file> <node> <proposal-hex32> <yes\|no>` | açık bir öneriye oy verir (öneri id'si, öneri işleminin id'sidir) |
| `gov-challenge <key-file> <node> <evidence.json>` | vouch çelişki kanıtı sunar |
| `sign-file <key-file> <file>` | dosyanın baytları üzerinde ayrık ML-DSA-87 imzası (base64) |

Argüman dilbilgisi: fiilden sonraki her yuva **konumsaldır**; bayrak biçimli token'lar
bir yuvaya inmek yerine yüksek sesle reddedilir. Çevrimiçi fiiller ayrıca
**tam arity** denetler — fazla argümanlar hatadır, asla sessizce düşürülmez.

`sign-file`, `signer_pk_sha256_16=` ve `signature_b64=` yazdırır. Sürüm
manifestleri ve denetim artifact'ları içindir (dosyanın tamamını belleğe okur).

---

## 4. Anahtar saklama modeli

1. **Tohum**, işletim sisteminin CSPRNG'sinden (`getrandom`); tohum anahtar
   genişletmesinden hemen sonra sıfırlanır ve gizli anahtar her yolda bir `Zeroizing` tamponunda taşınır.
2. **Özel oluşturma** — `keygen` dosyayı `create_new` ile oluşturur; mevcut
   bir anahtar (veya yarışan bir keygen) yüksek sesli bir ret alır, asla ezilmez.
3. **Sağlamlaştır, sonra kanıtla** — boş dosyanın ACL'si sağlamlaştırılır (Windows `icacls`,
   Unix `0600`) ve ardından sonraki her komutun kullandığı aynı izin kapısından
   denetlenir. Sahibine özel olmayan taze bir anahtar silinir ve keygen
   başarısız olur; silme işleminin kendisi başarısız olursa mesaj dürüsttür.
4. **Ancak o zaman** anahtar baytları diske dokunur (özel dosyaya atomik yazma).
5. **Her yükleme izinleri yeniden denetler** (`require_private`) ayrıştırmadan önce.
6. `show` yalnızca adresi ve ortak anahtarın 8 baytlık bir parmak izini yazdırır —
   asla anahtar malzemesi.

`TN_WALLET_PARANOID` (herhangi bir değer) ikinci, bağımsız bir denetimi açar: değer
işlemleri yeniden imzalanır ve imzalar bayt bayt eşleşmelidir;
yönetişim işlemleri yeniden kurulur ve kodlamalar eşleşmelidir. Herhangi bir sapma
çıkış 3'tür ve hiçbir şey gönderilmez.

---

## 5. Gönderim akışı

```
acct RPC ──► used nonce + registered (+ balance, informational)
pool RPC ──► count this address's in-flight txs; nonce += that count
        │      (pool face unavailable → loud warning, bare used nonce;
        │       undecodable pool entry → typed fatal, never a guessed nonce)
        ▼
build TxV03 (kind/from/to/amount/fee 0, first_pk iff unregistered)
        ▼
status RPC ──► fee from the node's fee schedule (2 blocks headroom)
        ▼
sign tx_sign_msg (chain_id ‖ DOMAIN_TX ‖ body) + mandatory self-verify
        ▼
submit RPC (hex-encoded canonical tx)
        ▼
ok=true      → "accepted: …"                       exit 0
err=duplicate→ "already in mempool: …"             exit 0
err=<reason> → "rejected: … err=<reason>"          exit 1
unreachable  → "node unreachable: …"               exit 1
```

Notlar:

- **Nonce semantiği**: eski bir nonce havuza girer ve sonra onu içeren bloğu
  zehirler. Bu yüzden eksik/yanlış yazılmış bir `nonce` veya `registered` alanı
  varsayılan değil, ölümcül bir rettir.
- **İlk harcama tanığı**: ortak anahtar işleme yalnızca hesap kayıtlı değilken
  eşlik eder; kayıtlı bir hesap onu atlar.
- **Ücretler** düğümün `status` yüzünden okunur; zincirin ücret tablosu
  etkinleşene kadar sıfırdır. Cüzdan asla bir ücret formülü uydurmaz.

Tam boru hattı — RPC yüzleri, nonce ofseti, tanık kuralı, imza ön görüntüsü
ve gönderim sonuç tablosu — [`docs/TX-FLOW.md`](docs/TX-FLOW.md) içindedir.

---

## 6. Tutarlar

`tVIDI` ondalık metindir ve tamsayı aritmetiğiyle **tam olarak** atoms'a ayrıştırılır:

- en fazla 9 kesirli basamak (`1.000000001` en küçük birimdir); fazlası
  reddedilir, asla yuvarlanmaz;
- üs / float sözdizimi (`1e30`, `NaN`, `inf`, `-1`) reddedilir;
- sıfır tutar yerelde reddedilir (düğüm kabul eder ve bir nonce yakardı);
- `u64` atoms arzının ötesindeki her şey reddedilir, asla doyurulmaz.

Görüntüleme (`balance`, uyarılar) iki ondalığa biçimlendirilir, kırpılır — yalnızca
bir görüntüleme kolaylığı; işlemler her zaman tam atoms taşır.

---

## 7. Yönetişim

- `gov-propose <param> <bps>`: parametre adları zincirin wire
  id'lerine çevrilir; sayısal bir id (`0`/`1`/`2`) **yargılanmadan** geçer — geçerlilik ve
  aralık zincirin kendi yargısıdır (SDK builder'ı üzerinden) ve bir ret
  kelimesi kelimesine yazdırılır.
- `gov-vote <proposal-hex32> <yes|no>`: tam olarak 32 bayt hex; başka her şey
  yerel bir rettir.
- `gov-challenge <evidence.json>`: dosya, **tam olarak** şu dört dize anahtarını taşıyan
  bir JSON nesnesi olmalıdır; her biri hex-kodlu kanonik bir yüz:

  ```json
  { "header_a": "<hex>", "vouch_a": "<hex>",
    "header_b": "<hex>", "vouch_b": "<hex>" }
  ```

  Eksik anahtarlar, fazla anahtarlar, kötü hex ve çözülemeyen yüzler — hepsi
  herhangi bir ağ veya imzalamadan önce yerelde ölür.
- Bozuk argümanlar **ilk RPC'den önce** reddedilir, düğüm
  erişilemez olsa bile. Düğümün karar verdiği şey — etkinleştirme yüksekliği, öneri depozitosu,
  açık öneri kuralları, çelişki hükmü — kelimesi kelimesine yazdırılır ve
  bir ret sıfır olmayan kodla çıkar.

---

## 8. Çıkış kodları

| kod | tetikleyici |
|---|---|
| 0 | başarı (örtük — komut sonucunu yazdırır ve döner); `balance`'ın "acct yanıtı yok" notu bir başarı-yüzü salt-okunur sonucudur |
| 1 | keygen üzerine yazmayı reddediyor; işlem kurarken kullanılabilir `acct` yanıtı yok; gönderimde düğüm erişilemez; düğümün reddettiği bir işlem |
| 2 | kullanım / argüman hataları — bilinmeyen komut, yanlış arity, konumsal yuvada bir bayrak, bozuk tutar, kötü adres, bilinmeyen yönetişim parametresi, kötü öneri id'si, ayrıştırılamayan kanıt JSON'u; ayrıca kendi kendine doğrulama hatası olmayan bir imzalama hatası ve ücret alımı hatası, ve yalnızca-TLS ağda pinsiz aramanın reddi (test olmayan bir ağda `TN_NODE_PIN` ayarlanmamış) |
| 3 | kendi kendine doğrulama başarısız oldu (doğrulayamadığımız bir imzayı asla göndermeyiz); paranoyak çift imza / yeniden kurma uyuşmazlığı |
| 4 | anahtar-yüzü hataları — izin kapısı, okunamayan anahtar dosyası, geçersiz anahtar içeriği, yazılamayan anahtar dosyası, okunamayan girdi dosyası, CSPRNG kullanılamıyor |

Sıfır olmayan çıkışlar bu tablonun söylediği anlama gelir — başarısız bir komut asla
başarı yazdırmaz. `--help` (veya tanınmayan herhangi bir çağrı) komut
tablosunu stderr'e yazdırır ve 2 ile çıkar.

---

## 9. Ortam

| değişken | varsayılan | anlamı |
|---|---|---|
| `TN_WALLET_PARANOID` | ayarlanmamış | paranoyak çift denetimleri açmak için herhangi bir değere ayarlayın (değer işlemlerini yeniden imzala / yönetişim işlemlerini yeniden kur; herhangi bir sapma 3 ile çıkar, hiçbir şey gönderilmez) |
| `TN_NODE_TLS` | otomatik | düğüm RPC'si için taşıma: ayarlanmamış, test olmayan her ağda TLS ve `vidi/test` üzerinde düz metin demektir; `1` TLS zorlar, `0` düz metin zorlar (bir mainnet düğümü düz metni reddeder — sessiz bir düşme yoktur) |
| `TN_NODE_PIN` | boş | cüzdanın güvendiği sertifika parmak izleri, virgülle ayrılmış — düğüm sertifikatının tam DER'i üzerinden SHA-256'nın ilk 16 onaltılık karakteri. Mainnet'te zorunlu: onsuz her çevrimiçi komut aramayı reddeder (exit 2) |

## 10. Düğüm uyumluluğu

- **Mainnet yalnızca TLS'dir ve cüzdan ya pinli arar ya da hiç aramaz.** Test olmayan bir düğüm düz metin RPC arayıcılarını reddeder ve cüzdan pinsiz aramayı reddeder: `TN_NODE_PIN` olmadan her çevrimiçi komut 2 ile çıkar ve `network vidi/mainnet is TLS-only and TN_NODE_PIN is empty — refusing to dial the node unpinned` iletisini verir. O red, fail-closed tasarımın iş başında olmasıdır, aşılanacak bir hata değildir — pini ayarlayın. Her düğüm kendi parmak izini başlangıç satırında yazdırır; değer yeniden başlatmalar boyunca kararlıdır. Genel RPC aktarıcısı (`relay.vidichain.com:9211`) için pin, vidi-node indirme sayfasında «Mainnet identity — gossip and RPC pins» altında yayımlanır. GUI aynı kuralı taşır — parmak izini onun TLS pin alanına yapıştırın.
- İşlem yüzeyi: **yalnızca v0.3 yüzü** (`TxV03` — transferler, stake
  `lock`/`unlock`, yönetişim). Daha eski düğümler v0.3 yüzünü tasarım gereği reddeder —
  fail-closed. v0.2 wire yüzü gitti, sert kesim, çift okuma yok.
- Cüzdan düğümle newline-JSON RPC konuşur (`acct`, `pool`, `status`,
  `submit`) ve her yanıt satırını sınırlar; bozuk bir yanıt tipli bir
  hatadır, asla panik değil.
- Çevrimdışı yüzler (`keygen`, `show`, `sign-file`) düğüm gerektirmez.

## 11. Sınır koşulları ve bilinen sınırlamalar

- Tam arity her fiil için geçerlidir: `keygen` ve `show`, fazla argümanları çevrimiçi fiiller
  gibi kullanım yüzüyle (çıkış 2) reddeder.
- Windows'un ayrılmış aygıt adları (`con`, `nul`, `com1`, …) anahtar yolları olarak
  anahtar-yüzü çıkış kodunda (4) reddedilir — NUL'a "yazılan" bir anahtar yok olurdu.
- `sign-file` dosyanın tamamını belleğe yükler — çok GB'lık paketler için
  tasarlanmamıştır (onlar için `vidi-models` kullanın).
- `balance` görüntülemeyi iki ondalığa kırpar; ayrıca düğümün yanıtı olmayan bir adres için
  "not: düğüm acct yanıtı vermedi" bildirir ve **0** ile çıkar —
  ölümcül çıkış-1 acct kapısı işlem kurmaya uygulanır, görüntülemeye değil.
- Uçuştaki nonce ofseti en-iyi-çabadır: pool RPC kullanılamıyorsa
  cüzdan uyarır ve çıplak kullanılmış nonce ile gönderir (çakışma o zaman
  düğümün kararıdır). Çözülemeyen herhangi bir pool girdisi tasarım gereği ölümcüldür.
- Windows anahtar sağlamlaştırması `USERNAME` ve ACL'leri destekleyen bir dosya sistemi gerektirir;
  ağ paylaşımları reddedebilir.
- Yönetişim işlemleri, yönetişim etkinleştirme yüksekliği ayarlanana kadar düğüm tarafından
  kelimesi kelimesine reddedilir — cüzdan onları yine de kurar ve gönderir.

---

## 12. Düzen ve kod nasıl düzenlenmiştir

`crates/vidi-wallet/src/main.rs` (tek denetlenebilir dosya, ~1600 satır):

| alan | çapalar | sorumluluk |
|---|---|---|
| CLI kapısı | `main`, `flag_in_positional`, `usage` | `args_os` Unicode kapısı; bayrak biçimli konumsallar reddedilir; fiil başına arity |
| anahtar saklama | `harden_key_acl`, `birth_harden_and_check`, `cmd_keygen`, `cmd_show`, `cmd_sign_file` | CSPRNG, özel oluşturma, ACL-sonra-yazma, sıfırlama, izin kapısı |
| işlem boru hattı | `cmd_online`, `acct_state`, `pool_pending`, `submit_tx`, `submit_signed_tx` | nonce/tanık, ücret alımı, imzala + kendi kendine doğrula, gönderim sonucu sınıflandırması |
| yönetişim | `cmd_gov`, `gov_param_id`, `parse_proposal_id`, `parse_yes_no`, `parse_evidence_file`, `build_gov_tx` | yerel şekil kapıları; SDK builder'ları her zincir yargısına sahiptir |
| kodlama/matematik | `parse_addr33`, `parse_amount`, `fmt_atoms`, `pk_fingerprint` | v0.3 adres çözme, tam atoms matematiği, parmak izleri |
| taşıma | `rpc` | sınırlı newline-JSON RPC; taşıma hataları tipli biçimde bozulur |

Çalışma alanları arası not: kardeş `vidi-node` çalışma alanından `tnet-core`'a
göreli bir yol ile bağımlıdır (bu monorepo içinde geçerlidir) ve ücret ile
yönetişim builder'ları için `vidi-sdk`'ya bağımlıdır.

## 13. Testler

`cargo test -p vidi-wallet` birim pinlerini (tutarlar, adresler, doğum kapısı,
yönetişim ayrıştırma), denetim regresyonlarını (düşmanca acct/pool yüzleri, fazla
argümanlar, sıfır tutarlar), deterministik fuzz ailelerini (CLI argümanları, çözücü yüzleri)
ve sahte-düğüm ret pinlerini çalıştırır.

İki uçtan uca test ayrıca gerçek bir düğüm sürer: bunlar
[`vidi-node`](https://github.com/vidichain/vidi-node) deposundan derlenen
`vidid-genesis` ikili dosyasını gerektirir
(`cargo build -p tnet-node --bin vidid-genesis`), `VIDID_GENESIS_EXE=<path>`
üzerinden sağlanır. Bu ortam değişkeni olmadan iki e2e testi derleme talimatlarıyla
tasarım gereği başarısız olur — asla sessiz bir atlama değildir.

## 14. Sürüm paketleri

`tools/make_release_packages.ps1` (Windows) ve
`tools/make_release_packages.sh` (Linux) her biri düz bir sürüm derlemesinden
bir yükleyici üretir:

- `vidi-wallet-<version>-x64.msi` — Windows Installer veritabanı (x64), standart bir
  sihirbaz aracılığıyla `Program Files\vidi-wallet` konumuna kurar.
- `vidi-wallet_<version>-1_amd64.deb` — Debian paketi (amd64),
  `/usr/bin/vidi-wallet` ile birlikte `/usr/share/doc/vidi-wallet/` altına belgeler kurar.

Her yükleyici bir `BUILD-INFO.txt` (git commit, araç zinciri sürümleri) gönderir, böylece
her indirme onu derleyen tam ağaca kadar izlenebilir. Cüzdan ikili dosyası
çevrimdışı yüzleri (`keygen`, `show`, `sign-file`) için tamamen kendi kendine yeterlidir;
düğüm destekli yüzler (`balance`, `send`, `lock`, `unlock`, yönetişim)
ek olarak [`vidi-node`](../vidi-node/) deposundan en az v0.3 bir düğüm gerektirir
ve bu kasıtlı olarak paketlenmez.

Test ağı token'larının değeri yoktur.

## Lisans

Apache-2.0 — bkz. [`LICENSE`](LICENSE).

**Bu kodu kullanırsanız**, Apache-2.0 onu kullanmanıza, değiştirmenize ve yeniden dağıtmanıza izin verir
— kapalı kaynaklı ve ticari ürünlerde bile — kendi değişikliklerinizi yayımlamadan.
Karşılığında, atfı görünür tutun: [`LICENSE`](LICENSE) dosyasını kodla birlikte gönderin,
kaynak dosyalardaki telif hakkı/SPDX bildirimlerini koruyun ve değiştirdiğiniz dosyaları işaretleyin.
Ürün arayüzünüzde veya pazarlamanızda VIDI'ye kredi vermek zorunda değilsiniz; yükümlülük
dağıtılan koda bağlıdır. VIDI adını veya logosunu ürününüz resmiymiş gibi
kullanamazsınız.
