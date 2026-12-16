# vidi-wallet — postkvantni novčanik za VIDI

**Jezici:** [English](README.md) · [العربية](README.ar.md) · [Deutsch](README.de.md) · [Ελληνικά](README.el.md) · [Español](README.es.md) · [Français](README.fr.md) · [עברית](README.he.md) · [Hrvatski](README.hr.md) · [Bahasa Indonesia](README.id.md) · [Italiano](README.it.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Português](README.pt.md) · [Română](README.ro.md) · [Русский](README.ru.md) · [Slovenčina](README.sk.md) · [Svenska](README.sv.md) · [Türkçe](README.tr.md) · [简体中文](README.zh.md)

> Osnova prijevoda: usklađeno s [README.md](README.md) 2026-12-17; engleski kanonski tekst je mjerodavan.

**Držite i prenosite VIDI s ML-DSA-87 (FIPS 204) ključevima** — ECDSA ne postoji
nigdje u stacku. Ovo je aplikacija novčanika projekta poštenog lansiranja VIDI;
čvor s kojim razgovara nalazi se u sestrinskom repozitoriju
[`vidi-node`](https://github.com/vidichain/vidi-node).

To je mali, revidirljiv alat naredbenog retka: generiranje i čuvanje ključeva,
provjera stanja, prijenosi, zaključavanje/otključavanje uloga i tri glagola
upravljanja (predloži, glasaj, ospori). Svaka transakcija se gradi, potpisuje i
samo-provjerava lokalno prije nego ijedan bajt stigne do čvora.

---

## 1. Koncepti

| pojam | značenje |
|---|---|
| **datoteka ključa** | 4896-bajtni ML-DSA-87 tajni ključ na disku, privatan vlasniku (`0600` na Unixu, ACL samo za korisnika na Windowsima) |
| **adresa** | `vidi1` + 66 hex = bajt verzije `0x01` + prvih 32 bajta `sha256(public key)`; 33 bajta na žici |
| **tVIDI / atoms** | jedinica prikaza vs. cjelobrojna osnovna jedinica: `1 tVIDI = 10^9 atoms`. Sva aritmetika je cjelobrojna; iznosi se parsiraju točno |
| **nonce** | v0.3 brojač po računu. Tx je valjan samo kada je `tx.nonce` jednak **iskorištenom nonceu** računa (brojenom iz `acct`) |
| **registriran** | je li račun ikada poslao. **Prvo trošenje** neregistriranog računa mora nositi njegov javni ključ („witness") |
| **lock / unlock** | transakcije stake-lock / stake-unlock (bez polja primatelja) |
| **upravljanje** | predložiti promjenu parametra, glasati o prijedlogu ili podnijeti vouch-equivocation dokaz. Wire-valjano od prvog dana, ali čvor ih odbija dok se ne postavi visina aktivacije upravljanja |
| **vouch** | potpis validatora nad zaglavljem bloka (dokaz equivocationa obuhvaća dva proturječna zaglavlja + njihove voucheve) |

Adrese ne nose kontrolni zbroj, pa tipfeler od jednog znaka nije lokalno uočljiv.
`send` odjekuje primatelja na stderr prije nego dotakne mrežu — usporedite ga s
izvorom s kojeg ste kopirali.

---

## 2. Brzi početak — od ključa do prvog trošenja do upravljanja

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

Datoteke ključeva su tajne — nikada ih ne commitajte (`.gitignore` isključuje
`*.key`).

Povezivanje s čvorom izvan vašeg računala na mainnetu ide preko pinned TLS-a — postavite `TN_NODE_PIN` prije nego usmjerite novčanik na udaljeni čvor (vidi §10).

---

## 3. Naredbe

| naredba | što radi |
|---|---|
| `keygen <key-file>` | generira ključ (odbija prepisivanje; učvršćuje datoteku prije nego bajtovi ključa postoje) |
| `show <key-file>` | ispisuje adresu `vidi1…` i fingerprint javnog ključa |
| `balance <key-file> <node>` | vrh lanca + stanje / zaključano / iskorišteni nonce / registriran, preko `acct` RPC-a čvora |
| `send <key-file> <node> <to> <tVIDI>` | prijenos na adresu `vidi1…` |
| `lock <key-file> <node> <tVIDI>` | podnosi transakciju stake-lock |
| `unlock <key-file> <node> <tVIDI>` | podnosi transakciju stake-unlock |
| `gov-propose <key-file> <node> <param> <bps>` | predlaže promjenu parametra upravljanja (`param` = `vouch-slash-bps` / `challenger-share-bps` / `missed-vouch-penalty-bps`, ili id `0`/`1`/`2`) |
| `gov-vote <key-file> <node> <proposal-hex32> <yes\|no>` | glasa o otvorenom prijedlogu (id prijedloga je id propose tx-a) |
| `gov-challenge <key-file> <node> <evidence.json>` | podnosi vouch-equivocation dokaz |
| `sign-file <key-file> <file>` | odvojeni ML-DSA-87 potpis nad bajtovima datoteke (base64) |

Gramatika argumenata: svako mjesto nakon glagola je **pozicijsko**; tokeni u
obliku zastavice glasno se odbijaju umjesto da slete u mjesto. Online glagoli
također provjeravaju **točan broj argumenata** — suvišni argumenti su pogreška,
nikada se tiho ne odbacuju.

`sign-file` ispisuje `signer_pk_sha256_16=` i `signature_b64=`. Namijenjen je
manifestima izdanja i revizijskim artefaktima (učitava cijelu datoteku u
memoriju).

---

## 4. Model čuvanja ključeva

1. **Seed** iz OS CSPRNG-a (`getrandom`); seed se nulira odmah nakon ekspanzije
   ključa, a tajni ključ putuje u `Zeroizing` međuspremniku na svakoj putanji.
2. **Ekskluzivno stvaranje** — `keygen` stvara datoteku s `create_new`; postojeći
   ključ (ili keygen koji se utrkuje) dobiva glasno odbijanje, nikada
   prebrisavanje.
3. **Učvrsti, zatim dokaži** — ACL prazne datoteke se učvršćuje (Windows
   `icacls`, Unix `0600`) i zatim provjerava kroz isti gate dopuštenja koji
   koristi svaka kasnija naredba. Svježi ključ koji nije privatan vlasniku briše
   se i keygen pada; poruka je iskrena ako samo brisanje ne uspije.
4. **Tek tada** bajtovi ključa dotiču disk (atomski zapis u ekskluzivnu
   datoteku).
5. **Svako učitavanje ponovno provjerava dopuštenja** (`require_private`) prije
   parsiranja.
6. `show` ispisuje samo adresu i 8-bajtni fingerprint javnog ključa — nikada
   ključni materijal.

`TN_WALLET_PARANOID` (bilo koja vrijednost) uključuje drugu, neovisnu provjeru:
transakcije vrijednosti se ponovno potpisuju i potpisi se moraju podudarati bajt
po bajt; transakcije upravljanja se ponovno grade i kodiranja se moraju
podudarati. Svako odstupanje je izlaz 3 i ništa se ne podnosi.

---

## 5. Postupak slanja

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

Bilješke:

- **Nonce semantika**: zastarjeli nonce bio bi stavljen u pool i zatim otrovao
  blok koji ga uključuje. Zato je nedostajuće/pogrešno otipkano polje `nonce`
  ili `registered` fatalno odbijanje umjesto zadane vrijednosti.
- **First-spend witness**: javni ključ putuje s transakcijom samo dok je račun
  neregistriran; registrirani račun ga izostavlja.
- **Naknade** se čitaju s `status` facea čvora; dok se tablica naknada lanca ne
  aktivira, one su nula. Novčanik nikada ne izmišlja formulu naknade.

Puni pipeline — RPC faceovi, nonce offset, witness pravilo, preimage potpisivanja
i tablica ishoda submita — nalazi se u
[`docs/TX-FLOW.md`](docs/TX-FLOW.md).

---

## 6. Iznosi

`tVIDI` je decimalni tekst, **točno** parsiran u atoms cjelobrojnom aritmetikom:

- najviše 9 decimalnih znamenki (`1.000000001` je najmanja jedinica); više se
  odbija, nikada zaokružuje;
- eksponentna / float sintaksa (`1e30`, `NaN`, `inf`, `-1`) se odbija;
- iznos nula odbija se lokalno (čvor bi ga prihvatio i spalio nonce);
- sve iznad `u64` zaliha atoma odbija se, nikada se ne zasićuje.

Prikaz (`balance`, upozorenja) formatira se na dvije decimale, odrezano — samo
pogodnost prikaza; transakcije uvijek nose točne atome.

---

## 7. Upravljanje

- `gov-propose <param> <bps>`: nazivi parametara prevode se u wire idove lanca;
  numerički id (`0`/`1`/`2`) prolazi **neprocijenjen** — valjanost i raspon
  vlastita su prosudba lanca (preko SDK buildera), a odbijanje se ispisuje
  doslovno.
- `gov-vote <proposal-hex32> <yes|no>`: točno 32 bajta heksadecimalno; sve
  drugo je lokalno odbijanje.
- `gov-challenge <evidence.json>`: datoteka mora biti JSON objekt s **točno**
  ova četiri string ključa, svaki heksadecimalno kodiran kanonski face:

  ```json
  { "header_a": "<hex>", "vouch_a": "<hex>",
    "header_b": "<hex>", "vouch_b": "<hex>" }
  ```

  Nedostajući ključevi, dodatni ključevi, loš hex i faceovi koji se ne dekodiraju
  svi umiru lokalno, prije ikakve mreže ili potpisivanja.
- Nepravilni argumenti odbijaju se **prije prvog RPC-a**, čak i kada je čvor
  nedostupan. Što čvor odluči — visina aktivacije, depozit prijedloga, pravila
  otvorenih prijedloga, presuda o equivocationu — ispisuje se riječ po riječ, a
  odbijanje izlazi s ne-nul kodom.

---

## 8. Izlazni kodovi

| kod | okidač |
|---|---|
| 0 | uspjeh (implicitan — naredba ispisuje svoj rezultat i vraća se); napomena „no acct answer" u `balance` je ishod samo za čitanje na faceu uspjeha |
| 1 | keygen odbija prepisivanje; nema upotrebljivog `acct` odgovora pri gradnji tx-a; čvor nedostupan pri submit; transakcija koju je čvor odbio |
| 2 | usage / pogreške argumenata — nepoznata naredba, pogrešan broj argumenata, zastavica u pozicijskom mjestu, neispravan iznos, loša adresa, nepoznat parametar upravljanja, loš id prijedloga, neparsabilan JSON dokaza; također neuspjeh potpisivanja koji nije neuspjeh self-verifyja, i neuspjeh prihvata naknade, te odbij spajanja bez pina na mreži koja je samo-TLS (`TN_NODE_PIN` nepostavljen na mreži koja nije test) |
| 3 | self-verify nije uspio (nikada ne isporučiti potpis koji nismo mogli provjeriti); neslaganje paranoičnog dvostrukog potpisa / ponovne gradnje |
| 4 | neuspjesi facea ključa — gate dopuštenja, nečitljiva datoteka ključa, nevaljan sadržaj ključa, nezapisiva datoteka ključa, nečitljiva ulazna datoteka, CSPRNG nedostupan |

Ne-nul izlazi znače ono što kaže ova tablica — neuspjela naredba nikada ne
ispisuje uspjeh. Pozivanje `--help` (ili bilo kojeg neprepoznatog poziva)
ispisuje tablicu naredbi na stderr i izlazi s 2.

---

## 9. Okruženje

| varijabla | zadano | značenje |
|---|---|---|
| `TN_WALLET_PARANOID` | nepostavljena | postavite na bilo koju vrijednost da omogućite paranoične dvostruke provjere (ponovno potpisivanje tx-ova vrijednosti / ponovna gradnja tx-ova upravljanja; svako odstupanje izlazi s 3, ništa se ne podnosi) |
| `TN_NODE_TLS` | automatski | prijenos za RPC čvora: nepostavljeno znači TLS na svakoj mreži koja nije test i običan tekst na `vidi/test`; `1` forsira TLS, `0` forsira običan tekst (čvor na mainnetu odbija običan tekst — nema tihog pada na niže) |
| `TN_NODE_PIN` | prazno | fingerprinti certifikata kojima novčanik vjeruje, odvojeni zarezima — prvih 16 heksadekadskih znakova SHA-256 nad punim DER-om certifikata čvora. Obvezno na mainnetu: bez njega svaka online naredba odbija se spojiti (exit 2) |

## 10. Kompatibilnost s čvorom

- **Mainnet je samo-TLS, a novčanik se spaja s pinom ili uopće ne spaja.** Čvor koji nije test odbija plaintext RPC dialere, i novčanik odbija spajanje bez pina: bez `TN_NODE_PIN` svaka online naredba izlazi s 2 i porukom `network vidi/mainnet is TLS-only and TN_NODE_PIN is empty — refusing to dial the node unpinned`. Taj odbij je fail-closed dizajn na djelu, a ne greška za zaobići — postavite pin. Svaki čvor ispisuje svoj fingerprint u retku pokretanja; vrijednost je stabilna kroz ponovna pokretanja. Za javni RPC relej (`relay.vidichain.com:9211`) pin je objavljen na stranici za preuzimanje vidi-nodea pod «Mainnet identity — gossip and RPC pins». GUI nosi isto pravilo — zalijepite fingerprint u njegovo TLS pin polje.
- Transakcijski face: **samo v0.3 face** (`TxV03` — prijenosi, stake
  `lock`/`unlock`, upravljanje). Stariji čvorovi odbijaju v0.3 face po dizajnu —
  fail-closed. v0.2 wire face je nestao, tvrdi rez, bez dual-reada.
- Novčanik govori newline-JSON RPC s čvorom (`acct`, `pool`, `status`, `submit`)
  i ograničava svaki redak odgovora; nepravilan odgovor je tipizirana pogreška,
  nikada panic.
- Offline faceovi (`keygen`, `show`, `sign-file`) ne trebaju čvor.

## 11. Rubni uvjeti i poznata ograničenja

- Točan broj argumenata vrijedi za svaki glagol: `keygen` i `show` odbijaju
  suvišne argumente usage faceom (izlaz 2), kao i online glagoli.
- Rezervirani nazivi uređaja u Windowsima (`con`, `nul`, `com1`, …) odbijaju se
  kao putanje ključeva na izlaznom kodu facea ključa (4) — ključ „zapisan" u NUL
  bi nestao.
- `sign-file` učitava cijelu datoteku u memoriju — nije namijenjen za multi-GB
  pakete (za njih koristite `vidi-models`).
- `balance` odrezuje prikaz na dvije decimale; također prijavljuje „note: node
  gave no acct answer" i izlazi s **0** za adresu za koju čvor nema odgovora —
  fatalni exit-1 acct gate primjenjuje se na gradnju transakcija, ne na prikaz.
- In-flight nonce offset je best-effort: ako pool RPC nije dostupan, novčanik
  upozorava i podnosi s golim iskorištenim nonceom (sudar je tada odluka čvora).
  Svaki nedekodirajući pool unos fatalan je po dizajnu.
- Windows učvršćivanje ključa treba `USERNAME` i datotečni sustav koji podržava
  ACL-ove; mrežni dijelovi mogu odbiti.
- Transakcije upravljanja čvor odbija doslovno dok se ne postavi visina
  aktivacije upravljanja — novčanik ih svejedno sve gradi i podnosi.

---

## 12. Izgled i kako je kod organiziran

`crates/vidi-wallet/src/main.rs` (jedna revidirljiva datoteka, ~1600 redaka):

| područje | anchori | odgovornost |
|---|---|---|
| CLI gate | `main`, `flag_in_positional`, `usage` | `args_os` Unicode gate; pozicijski u obliku zastavice odbijeni; broj argumenata po glagolu |
| čuvanje ključeva | `harden_key_acl`, `birth_harden_and_check`, `cmd_keygen`, `cmd_show`, `cmd_sign_file` | CSPRNG, ekskluzivno stvaranje, ACL-pa-zapis, zeroize, gate dopuštenja |
| tx pipeline | `cmd_online`, `acct_state`, `pool_pending`, `submit_tx`, `submit_signed_tx` | nonce/witness, prihvat naknade, potpis + self-verify, klasifikacija ishoda submita |
| upravljanje | `cmd_gov`, `gov_param_id`, `parse_proposal_id`, `parse_yes_no`, `parse_evidence_file`, `build_gov_tx` | lokalni gateovi oblika; SDK builderi posjeduju svaku prosudbu lanca |
| kodiranje/matematika | `parse_addr33`, `parse_amount`, `fmt_atoms`, `pk_fingerprint` | dekodiranje adrese v0.3, točna matematika atoma, fingerprinti |
| transport | `rpc` | ograničeni newline-JSON RPC; neuspjesi transporta degradiraju tipizirano |

Napomena o cross-workspaceu: ovisi o `tnet-core` iz sestrinskog `vidi-node`
workspacea preko relativne putanje (valjano unutar ovog monorepa), i o `vidi-sdk`
za buildere naknada i upravljanja.

## 13. Testovi

`cargo test -p vidi-wallet` pokreće unit pinove (iznosi, adrese, birth gate,
parsiranje upravljanja), revizijske regresije (neprijateljski acct/pool faceovi,
suvišni argumenti, nulti iznosi), determinističke fuzz obitelji (CLI argumenti,
decoder faceovi) i fake-node pinove odbijanja.

Dva end-to-end testa dodatno pokreću pravi čvor: zahtijevaju `vidid-genesis`
binarij izgrađen iz repozitorija
[`vidi-node`](https://github.com/vidichain/vidi-node)
(`cargo build -p tnet-node --bin vidid-genesis`), dostavljen preko
`VIDID_GENESIS_EXE=<path>`. Bez te varijable okruženja dva e2e testa padaju po
dizajnu s uputama za gradnju — nikada nisu tihi skip.

## 14. Paketi izdanja

`tools/make_release_packages.ps1` (Windows) i
`tools/make_release_packages.sh` (Linux) svaki proizvode jedan installer iz
obične release gradnje:

- `vidi-wallet-<version>-x64.msi` — Windows Installer baza podataka (x64),
  instalira u `Program Files\vidi-wallet` preko standardnog čarobnjaka.
- `vidi-wallet_<version>-1_amd64.deb` — Debian paket (amd64), instalira
  `/usr/bin/vidi-wallet` plus dokumentaciju pod `/usr/share/doc/vidi-wallet/`.

Svaki installer isporučuje `BUILD-INFO.txt` (git commit, verzije toolchaina) kako
bi se svako preuzimanje moglo pratiti do točnog stabla koje ga je izgradilo.
Binarij novčanika potpuno je samostalan za svoje offline faceove (`keygen`,
`show`, `sign-file`); faceovi podržani čvorom (`balance`, `send`, `lock`,
`unlock`, upravljanje) dodatno trebaju čvor barem v0.3 iz
[`vidi-node`](../vidi-node/), koji se namjerno ne pakira.

Testnet tokeni nemaju vrijednost.

## Licenca

Apache-2.0 — vidi [`LICENSE`](LICENSE).

**Ako koristite ovaj kod**, Apache-2.0 vam dopušta da ga koristite, mijenjate i
redistribuirate — uključujući u zatvorenim i komercijalnim proizvodima — bez
objavljivanja vlastitih izmjena. Zauzvrat zadržite atribuciju vidljivom:
isporučite [`LICENSE`](LICENSE) uz kod, zadržite obavijesti o autorskim
pravima/SPDX u izvornim datotekama i označite datoteke koje ste izmijenili. Ne
morate navesti VIDI u korisničkom sučelju proizvoda ni u marketingu; obveza se
veže na distribuirani kod. Ne smijete koristiti ime ili logo VIDI kao da je vaš
proizvod služben.
