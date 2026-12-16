# vidi-wallet — dompet pasca-kuantum untuk VIDI

**Bahasa:** [English](README.md) · [العربية](README.ar.md) · [Deutsch](README.de.md) · [Ελληνικά](README.el.md) · [Español](README.es.md) · [Français](README.fr.md) · [עברית](README.he.md) · [Hrvatski](README.hr.md) · [Bahasa Indonesia](README.id.md) · [Italiano](README.it.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Português](README.pt.md) · [Română](README.ro.md) · [Русский](README.ru.md) · [Slovenčina](README.sk.md) · [Svenska](README.sv.md) · [Türkçe](README.tr.md) · [简体中文](README.zh.md)

> Dasar terjemahan: disinkronkan dengan [README.md](README.md) pada 2026-12-17; versi kanonis bahasa Inggris adalah yang berlaku.

**Simpan dan pindahkan VIDI dengan kunci ML-DSA-87 (FIPS 204)** — tidak
ada ECDSA di mana pun dalam tumpukan. Ini adalah aplikasi dompet dari
proyek peluncuran adil VIDI; node yang diajak bicara berada di
repositori saudara [`vidi-node`](https://github.com/vidichain/vidi-node)
.

Ini adalah alat baris perintah yang kecil dan dapat diaudit: pembuatan
dan penyimpanan kunci, penelusuran saldo, transfer, kunci/buka kunci
stake, dan tiga kata kerja tata kelola (usul, pilih, tantang). Setiap
transaksi dibangun, ditandatangani, dan diverifikasi sendiri secara
lokal sebelum satu byte pun mencapai node.

---

## 1. Konsep

| istilah | arti |
|---|---|
| **key file** | kunci rahasia ML-DSA-87 sebesar 4896 byte di disk, milik-pribadi pemilik (`0600` di Unix, ACL khusus pengguna di Windows) |
| **address** | `vidi1` + 66 hex = byte versi `0x01` + 32 byte pertama `sha256(public key)`; 33 byte di kabel |
| **tVIDI / atoms** | unit tampilan vs unit dasar bilangan bulat: `1 tVIDI = 10^9 atoms`. Semua aritmetika adalah bilangan bulat; jumlah diurai dengan tepat |
| **nonce** | penghitung per-akun v0.3. Sebuah tx hanya valid bila `tx.nonce` sama dengan **nonce terpakai** akun (dihitung dari `acct`) |
| **registered** | apakah akun pernah mengirim. **Pengeluaran pertama akun yang belum terdaftar harus membawa kunci publiknya** ("saksi") |
| **lock / unlock** | transaksi kunci-stake / buka-stake (tanpa bidang penerima) |
| **governance** | mengusulkan perubahan parameter, memilih pada proposal, atau menyerahkan bukti double-sign vouch. Valid di kabel sejak hari pertama, tetapi node menolaknya sampai tinggi aktivasi tata kelola ditetapkan |
| **vouch** | tanda tangan validator atas header blok (bukti double-sign mengikat dua header yang bertentangan + vouch keduanya) |

Alamat tidak membawa checksum, sehingga salah ketik satu karakter tidak
dapat dideteksi secara lokal. `send` menggemakan penerima ke stderr
sebelum menyentuh jaringan — bandingkan dengan sumber yang Anda salin.

---

## 2. Mulai cepat — dari kunci ke pengeluaran pertama hingga tata kelola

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

File kunci adalah rahasia — jangan pernah commit (`.gitignore`
mengecualikan `*.key`).

Terhubung ke node di luar mesin Anda menggunakan TLS yang dipin di mainnet — atur `TN_NODE_PIN` sebelum mengarahkan dompet ke node jarak jauh (lihat §10).

---

## 3. Perintah

| perintah | apa yang dilakukannya |
|---|---|
| `keygen <key-file>` | menghasilkan kunci (menolak menimpa; memperkuat file sebelum byte kunci ada) |
| `show <key-file>` | mencetak alamat `vidi1…` dan sidik jari kunci publik |
| `balance <key-file> <node>` | ujung rantai + saldo / terkunci / nonce terpakai / terdaftar, via RPC `acct` node |
| `send <key-file> <node> <to> <tVIDI>` | transfer ke alamat `vidi1…` |
| `lock <key-file> <node> <tVIDI>` | menyerahkan transaksi kunci-stake |
| `unlock <key-file> <node> <tVIDI>` | menyerahkan transaksi buka-stake |
| `gov-propose <key-file> <node> <param> <bps>` | mengusulkan perubahan parameter tata kelola (`param` = `vouch-slash-bps` / `challenger-share-bps` / `missed-vouch-penalty-bps`, atau id `0`/`1`/`2`) |
| `gov-vote <key-file> <node> <proposal-hex32> <yes\|no>` | memilih pada proposal terbuka (id proposal adalah id tx propose) |
| `gov-challenge <key-file> <node> <evidence.json>` | menyerahkan bukti double-sign vouch |
| `sign-file <key-file> <file>` | tanda tangan ML-DSA-87 terpisah atas byte file (base64) |

Tata bahasa argumen: setiap slot setelah kata kerja bersifat
**posisional**; token berbentuk flag ditolak dengan lantang alih-alih
jatuh ke slot. Kata kerja online juga memeriksa **aritas yang tepat** —
argumen berlebih adalah kesalahan, tidak pernah dibuang diam-diam.

`sign-file` mencetak `signer_pk_sha256_16=` dan `signature_b64=`. Ini
ditujukan untuk manifes rilis dan artefak audit (ia membaca seluruh file
ke memori).

---

## 4. Model penyimpanan kunci

1. **Seed** dari CSPRNG OS (`getrandom`); seed dinolkan tepat setelah
   ekspansi kunci, dan kunci rahasia menumpang pada buffer `Zeroizing`
   di setiap jalur.
2. **Pembuatan eksklusif** — `keygen` membuat file dengan `create_new`;
   kunci yang sudah ada (atau keygen yang berlomba) mendapat penolakan
   lantang, tidak pernah ditimpa.
3. **Perkuat, lalu buktikan** — ACL file kosong diperkuat (Windows
   `icacls`, Unix `0600`) lalu diperiksa melalui gerbang izin yang sama
   yang digunakan setiap perintah berikutnya. Kunci baru yang bukan
   milik-pribadi dihapus dan keygen gagal; pesannya jujur jika
   penghapusan itu sendiri gagal.
4. **Baru setelah itu** byte kunci menyentuh disk (penulisan atomik ke
   file eksklusif).
5. **Setiap pemuatan memeriksa ulang izin** (`require_private`) sebelum
   parsing.
6. `show` hanya mencetak alamat dan sidik jari 8-byte dari kunci publik
   — tidak pernah materi kunci.

`TN_WALLET_PARANOID` (nilai apa pun) mengaktifkan pemeriksaan kedua yang
independen: transaksi nilai ditandatangani ulang dan tanda tangannya
harus cocok byte demi byte; transaksi tata kelola dibangun ulang dan
pengodeannya harus cocok. Perbedaan apa pun adalah exit 3 dan tidak ada
yang dikirim.

---

## 5. Alur pengiriman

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

Catatan:

- **Semantik nonce**: nonce basi akan masuk pool lalu meracuni blok yang
  memuatnya. Itulah sebabnya bidang `nonce` atau `registered` yang
  hilang/salah ketik merupakan penolakan fatal alih-alih default.
- **Saksi pengeluaran pertama**: kunci publik menumpang transaksi hanya
  selama akun belum terdaftar; akun terdaftar menghilangkannya.
- **Biaya** dibaca dari wajah `status` node; sampai tabel biaya rantai
  aktif, biayanya nol. Dompet tidak pernah mengarang rumus biaya.

Pipeline lengkap — wajah RPC, offset nonce, aturan saksi, preimage
penandatanganan, dan tabel hasil pengiriman — ada di
[`docs/TX-FLOW.md`](docs/TX-FLOW.md).

---

## 6. Jumlah

`tVIDI` adalah teks desimal, diurai **tepat** menjadi atoms dengan
aritmetika bilangan bulat:

- paling banyak 9 digit pecahan (`1.000000001` adalah unit terkecil);
  lebih dari itu ditolak, tidak pernah dibulatkan;
- sintaks eksponen / float (`1e30`, `NaN`, `inf`, `-1`) ditolak;
- jumlah nol ditolak secara lokal (node akan menerimanya dan membakar
  nonce);
- apa pun di luar pasokan atom `u64` ditolak, tidak pernah dijenuhkan.

Tampilan (`balance`, peringatan) diformat ke dua desimal, terpotong —
hanya kenyamanan tampilan; transaksi selalu membawa atoms yang tepat.

---

## 7. Tata kelola

- `gov-propose <param> <bps>`: nama parameter diterjemahkan ke id kabel
  rantai; id numerik (`0`/`1`/`2`) lewat **tanpa dihakimi** — validitas
  dan rentang adalah penilaian rantai itu sendiri (via pembangun SDK),
  dan penolakan dicetak apa adanya.
- `gov-vote <proposal-hex32> <yes|no>`: tepat 32 byte hex; apa pun
  selain itu adalah penolakan lokal.
- `gov-challenge <evidence.json>`: file harus berupa objek JSON dengan
  **tepat** empat kunci string ini, masing-masing wajah kanonis
  terenkode hex:

  ```json
  { "header_a": "<hex>", "vouch_a": "<hex>",
    "header_b": "<hex>", "vouch_b": "<hex>" }
  ```

Kunci yang hilang, kunci berlebih, hex buruk, dan wajah yang tidak
terdekode semuanya mati secara lokal, sebelum jaringan atau
penandatanganan apa pun.
- Argumen cacat ditolak **sebelum RPC pertama**, bahkan ketika node
  tidak dapat dijangkau. Apa yang diputuskan node — tinggi aktivasi,
  deposit proposal, aturan proposal terbuka, putusan double-sign —
  dicetak kata demi kata, dan penolakan keluar non-nol.

---

## 8. Kode keluar

| kode | pemicu |
|---|---|
| 0 | sukses (implisit — perintah mencetak hasilnya dan kembali); catatan "no acct answer" dari `balance` adalah hasil baca-saja pada wajah sukses |
| 1 | keygen menolak menimpa; tidak ada jawaban `acct` yang dapat digunakan saat membangun tx; node tidak dapat dijangkau saat pengiriman; transaksi ditolak oleh node |
| 2 | kesalahan penggunaan / argumen — perintah tidak dikenal, aritas salah, flag di slot posisional, jumlah cacat, alamat buruk, parameter tata kelola tidak dikenal, id proposal buruk, JSON bukti tidak dapat diurai; juga kegagalan penandatanganan yang bukan kegagalan verifikasi-sendiri, dan kegagalan penyerapan biaya, dan penolakan dial tanpa pin pada jaringan hanya-TLS (`TN_NODE_PIN` tidak disetel pada jaringan non-test) |
| 3 | verifikasi-sendiri gagal (jangan pernah mengirim tanda tangan yang tidak dapat kami verifikasi); ketidakcocokan double-sign / pembangunan ulang paranoid |
| 4 | kegagalan wajah kunci — gerbang izin, file kunci tidak terbaca, isi kunci tidak valid, file kunci tidak dapat ditulis, file masukan tidak terbaca, CSPRNG tidak tersedia |

Exit non-nol berarti seperti yang dikatakan tabel ini — perintah yang
gagal tidak pernah mencetak sukses. Memanggil `--help` (atau pemanggilan
apa pun yang tidak dikenali) mencetak tabel perintah ke stderr dan
keluar 2.

---

## 9. Lingkungan

| var | default | arti |
|---|---|---|
| `TN_WALLET_PARANOID` | tidak disetel | setel ke nilai apa pun untuk mengaktifkan pemeriksaan ganda paranoid (tanda tangani ulang tx nilai / bangun ulang tx tata kelola; perbedaan apa pun keluar 3, tidak ada yang dikirim) |
| `TN_NODE_TLS` | otomatis | transport untuk RPC node: tidak disetel berarti TLS di setiap jaringan non-test dan plaintext di `vidi/test`; `1` memaksa TLS, `0` memaksa plaintext (node mainnet menolak plaintext — tidak ada fallback senyap) |
| `TN_NODE_PIN` | kosong | sidik jari sertifikat yang dipercaya dompet, dipisahkan koma — 16 karakter heksadesimal pertama dari SHA-256 atas DER lengkap sertifikat node. Wajib di mainnet: tanpanya setiap perintah online menolak melakukan dial (exit 2) |

## 10. Kompatibilitas node

- **Mainnet hanya-TLS, dan dompet melakukan dial dengan pin atau tidak sama sekali.** Node non-test menolak dialer RPC plaintext, dan dompet menolak dial tanpa pin: tanpa `TN_NODE_PIN`, setiap perintah online keluar dengan 2 dan pesan `network vidi/mainnet is TLS-only and TN_NODE_PIN is empty — refusing to dial the node unpinned`. Penolakan itu adalah desain fail-closed yang bekerja, bukan kesalahan untuk diakali — atur pinnya. Setiap node mencetak sidik jarinya sendiri di baris startup-nya; nilainya stabil di antara restart. Untuk relay RPC publik (`relay.vidichain.com:9211`) pinnya dipublikasikan di halaman unduhan vidi-node di bawah «Mainnet identity — gossip and RPC pins». GUI membawa aturan yang sama — tempel sidik jari ke bidang pin TLS-nya.
- Permukaan transaksi: **hanya wajah v0.3** (`TxV03` — transfer, stake
  `lock`/`unlock`, tata kelola). Node lama menolak wajah v0.3 secara
  desain — fail-closed. Wajah kabel v0.2 sudah hilang, potong keras,
  tanpa baca ganda.
- Dompet berbicara RPC JSON baris-baru ke node (`acct`, `pool`, `status`
  , `submit`) dan membatasi setiap baris respons; respons cacat adalah
  kesalahan bertipe, tidak pernah panic.
- Wajah offline (`keygen`, `show`, `sign-file`) tidak memerlukan node.

## 11. Kondisi batas dan batasan yang diketahui

- Jumlah argumen yang tepat berlaku untuk setiap kata kerja: `keygen` dan `show` menolak argumen berlebih dengan wajah penggunaan (exit 2), seperti kata kerja online.
- Nama perangkat cadangan Windows (`con`, `nul`, `com1`, …) ditolak sebagai path kunci pada kode keluar wajah kunci (4) — kunci yang "ditulis" ke NUL akan lenyap.
- `sign-file` memuat seluruh file ke memori — tidak dimaksudkan untuk
  paket multi-GB (gunakan `vidi-models` untuk itu).
- `balance` memotong tampilan ke dua desimal; ia juga melaporkan "note:
  node gave no acct answer" dan keluar **0** untuk alamat yang tidak
  memiliki jawaban node — gerbang acct exit-1 yang fatal berlaku untuk
  pembangunan transaksi, bukan tampilan.
- Offset nonce dalam penerbangan bersifat upaya terbaik: jika RPC pool
  tidak tersedia, dompet memperingatkan dan mengirim dengan nonce
  terpakai telanjang (tabrakan kemudian menjadi keputusan node). Entri
  pool yang tidak dapat didekode bersifat fatal secara desain.
- Pengerasan kunci Windows memerlukan `USERNAME` dan sistem file yang
  mendukung ACL; berbagi jaringan mungkin menolak.
- Transaksi tata kelola ditolak oleh node apa adanya sampai tinggi
  aktivasi tata kelola ditetapkan — dompet tetap membangun dan
  mengirimkannya.

---

## 12. Tata letak dan bagaimana kode diorganisasi

`crates/vidi-wallet/src/main.rs` (satu file yang dapat diaudit, ~1600
baris):

| area | anchor | tanggung jawab |
|---|---|---|
| gerbang CLI | `main`, `flag_in_positional`, `usage` | gerbang Unicode `args_os`; posisional berbentuk flag ditolak; aritas per kata kerja |
| penyimpanan kunci | `harden_key_acl`, `birth_harden_and_check`, `cmd_keygen`, `cmd_show`, `cmd_sign_file` | CSPRNG, pembuatan eksklusif, ACL-lalu-tulis, zeroize, gerbang izin |
| pipeline tx | `cmd_online`, `acct_state`, `pool_pending`, `submit_tx`, `submit_signed_tx` | nonce/saksi, penyerapan biaya, tanda tangan + verifikasi-sendiri, klasifikasi hasil pengiriman |
| tata kelola | `cmd_gov`, `gov_param_id`, `parse_proposal_id`, `parse_yes_no`, `parse_evidence_file`, `build_gov_tx` | gerbang bentuk lokal; pembangun SDK memiliki setiap penilaian rantai |
| pengodean/matematika | `parse_addr33`, `parse_amount`, `fmt_atoms`, `pk_fingerprint` | dekode alamat v0.3, matematika atom tepat, sidik jari |
| transportasi | `rpc` | RPC JSON baris-baru terbatas; kegagalan transportasi merosot secara bertipe |

Catatan lintas-workspace: bergantung pada `tnet-core` dari workspace
saudara `vidi-node` melalui path relatif (valid di dalam monorepo ini),
dan pada `vidi-sdk` untuk pembangun biaya dan tata kelola.

## 13. Pengujian

`cargo test -p vidi-wallet` menjalankan pin unit (jumlah, alamat,
gerbang kelahiran, parsing tata kelola), regresi audit (wajah acct/pool
bermusuhan, argumen berlebih, jumlah nol), keluarga fuzz deterministik
(argumen CLI, wajah dekoder), dan pin penolakan node palsu.

Dua pengujian end-to-end juga menggerakkan node sungguhan: keduanya
memerlukan biner `vidid-genesis` yang dibangun dari repositori
[`vidi-node`](https://github.com/vidichain/vidi-node) (
`cargo build -p tnet-node --bin vidid-genesis`), disediakan melalui
`VIDID_GENESIS_EXE=<path>`. Tanpa variabel lingkungan itu, kedua
pengujian e2e gagal secara desain dengan instruksi build — keduanya
tidak pernah menjadi lewatan diam-diam.

## 14. Paket rilis

`tools/make_release_packages.ps1` (Windows) dan
`tools/make_release_packages.sh` (Linux) masing-masing menghasilkan satu
installer dari build rilis biasa:

- `vidi-wallet-<version>-x64.msi` — basis data Windows Installer (x64),
  memasang ke `Program Files\vidi-wallet` melalui wizard standar.
- `vidi-wallet_<version>-1_amd64.deb` — paket Debian (amd64), memasang
  `/usr/bin/vidi-wallet` plus dokumen di bawah
  `/usr/share/doc/vidi-wallet/`.

Setiap installer mengirimkan `BUILD-INFO.txt` (commit git, versi
toolchain) sehingga setiap unduhan dapat dilacak ke pohon persis yang
membangunnya. Biner dompet sepenuhnya mandiri untuk wajah offline-nya (
`keygen`, `show`, `sign-file`); wajah berbasis node (`balance`, `send`,
`lock`, `unlock`, tata kelola) juga memerlukan node minimal v0.3 dari
[`vidi-node`](../vidi-node/), yang sengaja tidak dibundel.

Token testnet tidak memiliki nilai.

## Lisensi

Apache-2.0 — lihat [`LICENSE`](LICENSE).

**Jika Anda menggunakan kode ini**, Apache-2.0 mengizinkan Anda
menggunakan, memodifikasi, dan mendistribusikan ulang kode ini —
termasuk dalam produk sumber tertutup dan komersial — tanpa menerbitkan
perubahan Anda sendiri. Sebagai imbalannya, jaga atribusi tetap
terlihat: sertakan [`LICENSE`](LICENSE) bersama kode, pertahankan
pemberitahuan hak cipta/SPDX di file sumber, dan tandai file yang Anda
ubah. Anda tidak perlu mencantumkan VIDI di UI produk atau pemasaran
Anda; kewajiban melekat pada kode yang didistribusikan. Anda tidak boleh
menggunakan nama atau logo VIDI seolah-olah produk Anda resmi.
