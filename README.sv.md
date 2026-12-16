# vidi-wallet — postkvantplånbok för VIDI

**Språk:** [English](README.md) · [العربية](README.ar.md) · [Deutsch](README.de.md) · [Ελληνικά](README.el.md) · [Español](README.es.md) · [Français](README.fr.md) · [עברית](README.he.md) · [Hrvatski](README.hr.md) · [Bahasa Indonesia](README.id.md) · [Italiano](README.it.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Português](README.pt.md) · [Română](README.ro.md) · [Русский](README.ru.md) · [Slovenčina](README.sk.md) · [Svenska](README.sv.md) · [Türkçe](README.tr.md) · [简体中文](README.zh.md)

> Översättningsbas: synkroniserad med [README.md](README.md) 2026-12-17; den engelska kanoniska texten är auktoritativ.

**Håll och flytta VIDI med ML-DSA-87-nycklar (FIPS 204)** — det finns ingen ECDSA
någonstans i stacken. Detta är plånboksapplikationen i VIDI-projektet för rättvis
lansering; noden den talar med finns i systerarkivet
[`vidi-node`](https://github.com/vidichain/vidi-node).

Det är ett litet, granskningsbart kommandoradsverktyg: nyckelgenerering och
nyckelförvaring, saldokontroll, överföringar, stake-låsning/upplåsning och de tre
styrningsverben (föreslå, rösta, utmana). Varje transaktion byggs, signeras och
självverifieras lokalt innan en enda byte når noden.

---

## 1. Begrepp

| term | betydelse |
|---|---|
| **nyckelfil** | en 4896-byte ML-DSA-87-hemlig nyckel på disk, ägarens privata (`0600` på Unix, en ACL endast för användaren på Windows) |
| **adress** | `vidi1` + 66 hex = versionsbyte `0x01` + första 32 byten av `sha256(publik nyckel)`; 33 byten på tråden |
| **tVIDI / atoms** | visningsenhet vs heltalsbasenhet: `1 tVIDI = 10^9 atoms`. All aritmetik är heltal; belopp tolkas exakt |
| **nonce** | v0.3-räknare per konto. En tx är giltig endast när `tx.nonce` är lika med kontots **använda nonce** (räknad från `acct`) |
| **registered** | huruvida kontot någonsin sänt. Ett oregistrerat kontos **första utgift måste bära dess publika nyckel** (”vittnet”) |
| **lock / unlock** | stake-låsnings-/stake-upplåsningstransaktioner (inget mottagarfält) |
| **styrning** | föreslå en parameterändring, rösta om ett förslag eller lämna bevis om vouch-ekvivokation. Trådgiligt från dag ett, men noden avvisar dem tills styrningens aktiveringshöjd är satt |
| **vouch** | en validerares signatur över ett blockhuvud (ekvivokationsbeviset binder två motstridiga huvuden + deras vouches) |

Adresser bär ingen kontrollsumma, så ett enbokstavsfel kan inte upptäckas lokalt.
`send` ekar mottagaren på stderr innan den rör nätverket — jämför den med källan
du kopierade från.

---

## 2. Snabbstart — från nyckel till första utgift till styrning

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

Nyckelfiler är hemligheter — committa dem aldrig (`.gitignore` utesluter
`*.key`).

Att ansluta till en nod utanför din maskin kör på mainnet på pinad TLS — sätt `TN_NODE_PIN` innan du riktar plånboken mot en fjärrnod (se §10).

---

## 3. Kommandon

| kommando | vad det gör |
|---|---|
| `keygen <key-file>` | genererar en nyckel (vägrar skriva över; härdar filen innan nyckelbyten finns) |
| `show <key-file>` | skriver ut `vidi1…`-adressen och den publika nyckelns fingeravtryck |
| `balance <key-file> <node>` | kedjetopp + saldo / låst / använd nonce / registered, via nodens `acct`-RPC |
| `send <key-file> <node> <to> <tVIDI>` | överföring till en `vidi1…`-adress |
| `lock <key-file> <node> <tVIDI>` | skickar en stake-låsningstransaktion |
| `unlock <key-file> <node> <tVIDI>` | skickar en stake-upplåsningstransaktion |
| `gov-propose <key-file> <node> <param> <bps>` | föreslår en styrningsparameterändring (`param` = `vouch-slash-bps` / `challenger-share-bps` / `missed-vouch-penalty-bps`, eller id `0`/`1`/`2`) |
| `gov-vote <key-file> <node> <proposal-hex32> <yes\|no>` | röstar om ett öppet förslag (förslags-id:t är propose-tx:ens id) |
| `gov-challenge <key-file> <node> <evidence.json>` | lämnar bevis om vouch-ekvivokation |
| `sign-file <key-file> <file>` | fristående ML-DSA-87-signatur över filens byten (base64) |

Argumentgrammatik: varje plats efter verbet är **positionell**; flaggformade
token avvisas högljutt i stället för att hamna i en plats. Online-verben
kontrollerar också **exakt aritet** — överskottsargument är ett fel, aldrig tyst
borttagna.

`sign-file` skriver ut `signer_pk_sha256_16=` och `signature_b64=`. Det är avsett
för release-manifest och granskningsartefakter (det läser hela filen i minnet).

---

## 4. Nyckelförvaringsmodell

1. **Seed** från OS:ets CSPRNG (`getrandom`); seeden nollas direkt efter
   nyckelexpansionen, och den hemliga nyckeln färdas i en `Zeroizing`-buffer på
   varje väg.
2. **Exklusiv skapelse** — `keygen` skapar filen med `create_new`; en befintlig
   nyckel (eller en samtidig keygen) får en högljudd vägran, aldrig en
   överskrivning.
3. **Härda, bevisa sedan** — den tomma filens ACL härdas (Windows `icacls`, Unix
   `0600`) och kontrolleras sedan genom samma behörighetsgrind som varje senare
   kommando använder. En färsk nyckel som inte är ägarprivat raderas och keygen
   misslyckas; meddelandet är ärligt om själva raderingen misslyckas.
4. **Först därefter** rör nyckelbyten disken (atomisk skrivning till den
   exklusiva filen).
5. **Varje laddning återkontrollerar behörigheter** (`require_private`) före
   tolkning.
6. `show` skriver endast ut adressen och ett 8-byte fingeravtryck av den publika
   nyckeln — aldrig nyckelmaterial.

`TN_WALLET_PARANOID` (vilket värde som helst) slår på en andra, oberoende
kontroll: värdetransaktioner signeras om och signaturerna måste matcha byte för
byte; styrningstransaktioner byggs om och kodningarna måste matcha. Varje avvikelse
är exit 3 och inget skickas.

---

## 5. Sändningsflödet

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

Anmärkningar:

- **Nonce-semantik**: en inaktuell nonce skulle läggas i poolen och sedan förgifta
  blocket som inkluderar den. Därför är ett saknat/felstavat `nonce`- eller
  `registered`-fält en fatal vägran i stället för en standard.
- **Första-utgiftens vittne**: den publika nyckeln färdas i transaktionen endast
  medan kontot är oregistrerat; ett registrerat konto utelämnar den.
- **Avgifter** läses från nodens `status`-yta; tills kedjans avgiftstabell
  aktiveras är de noll. Plånboken hittar aldrig på en avgiftsformel.

Hela pipelinen — RPC-ytor, nonce-förskjutning, vittnesregeln, signeringspreimage
och tabellen över insändningsutfall — finns i
[`docs/TX-FLOW.md`](docs/TX-FLOW.md).

---

## 6. Belopp

`tVIDI` är decimaltext som tolkas **exakt** till atoms med heltalsaritmetik:

- högst 9 bråkdelssiffror (`1.000000001` är den minsta enheten); fler avvisas,
  aldrig avrundade;
- exponent-/float-syntax (`1e30`, `NaN`, `inf`, `-1`) avvisas;
- ett nollbelopp avvisas lokalt (noden skulle acceptera det och bränna en nonce);
- allt utöver `u64`-atomtillgången avvisas, aldrig mättat.

Visning (`balance`, varningar) formateras med två decimaler, trunkerad — endast
en visningsbekvämlighet; transaktioner bär alltid exakta atoms.

---

## 7. Styrning

- `gov-propose <param> <bps>`: parameternamn översätts till kedjans tråd-id:n; ett
  numeriskt id (`0`/`1`/`2`) passerar **obedömt** — giltighet och intervall är
  kedjans egen bedömning (via SDK-byggaren), och en vägran skrivs ut ordagrant.
- `gov-vote <proposal-hex32> <yes|no>`: exakt 32 byten hex; allt annat är en
  lokal vägran.
- `gov-challenge <evidence.json>`: filen måste vara ett JSON-objekt med **exakt**
  dessa fyra strängnycklar, var och en en hex-kodad kanonisk yta:

  ```json
  { "header_a": "<hex>", "vouch_a": "<hex>",
    "header_b": "<hex>", "vouch_b": "<hex>" }
  ```

  Saknade nycklar, extra nycklar, fel hex och ytor som inte avkodas dör alla
  lokalt, före varje nätverk eller signering.
- Felformade argument avvisas **före den första RPC:n**, även när noden är
  onåbar. Vad noden beslutar — aktiveringshöjd, förslagsdeposition, regler för
  öppna förslag, ekvivokationsdomen — skrivs ut ord för ord, och en vägran
  avslutar med nollskilt värde.

---

## 8. Exitkoder

| kod | utlösare |
|---|---|
| 0 | framgång (implicit — kommandot skriver ut sitt resultat och återvänder); `balance`s ”no acct answer”-not är ett framgångsutfall för skrivskyddad läsning |
| 1 | keygen vägrar skriva över; inget användbart `acct`-svar vid bygge av en tx; noden onåbar vid insändning; en transaktion avvisad av noden |
| 2 | användnings-/argumentfel — okänt kommando, fel aritet, en flagga i en positionell plats, ett felformat belopp, en dålig adress, en okänd styrningsparameter, ett dåligt förslags-id, otolkbar bevis-JSON; även ett signeringsfel som inte är ett självverifieringsfel och ett avgiftsintagsfel, samt vägran att ringa opinat på ett TLS-only-nätverk (`TN_NODE_PIN` oavsatt på ett icke-testnätverk) |
| 3 | självverifiering misslyckades (leverera aldrig en signatur vi inte kunde verifiera); paranoid dubbelsignering / ombyggnadsavvikelse |
| 4 | nyckelytans fel — behörighetsgrinden, oläsbar nyckelfil, ogiltigt nyckel-innehåll, oskrivbar nyckelfil, oläsbar indatafil, CSPRNG otillgänglig |

Nollskilda utgångar betyder vad tabellen säger — ett misslyckat kommando skriver
aldrig ut framgång. Att anropa `--help` (eller varje okänt anrop) skriver ut
kommandotabellen på stderr och avslutar med 2.

---

## 9. Miljö

| variabel | standard | betydelse |
|---|---|---|
| `TN_WALLET_PARANOID` | oaven | sätt till valfritt värde för att aktivera paranoida dubbelkontroller (signera om värdetx / bygg om styrningstx; varje avvikelse avslutar med 3, inget skickas) |
| `TN_NODE_TLS` | automatiskt | transport för nodens RPC: oavsatt betyder TLS på varje icke-testnätverk och klartext på `vidi/test`; `1` tvingar TLS, `0` tvingar klartext (en mainnet-nod vägrar klartext — ingen tyst fallback finns) |
| `TN_NODE_PIN` | tom | certifikatfingeravtryck som plånboken litar på, kommaseparerade — de första 16 hexadecimala tecknen av SHA-256 över nodcertifikatets fullständiga DER. Obligatoriskt på mainnet: utan det vägrar varje online-kommando att ringa (exit 2) |

## 10. Nodkompatibilitet

- **Mainnet är TLS-only, och plånboken ringer pinad eller inte alls.** En icke-testnod vägrar plaintext-RPC-dialers, och plånboken vägrar ringa opinad: utan `TN_NODE_PIN` avslutar varje online-kommando med 2 och `network vidi/mainnet is TLS-only and TN_NODE_PIN is empty — refusing to dial the node unpinned`. Den vägran är fail-closed-designen i arbete, inte ett fel att kringgå — sätt pinen. Varje nod skriver ut sitt eget fingeravtryck på sin startrad; värdet är stabilt över omstarter. För den offentliga RPC-relän (`relay.vidichain.com:9211`) är pinen publicerad på vidi-nodes nedladdningssida under «Mainnet identity — gossip and RPC pins». GUI bär samma regel — klistra in fingeravtrycket i dess TLS-pin-fält.
- Transaktionsyta: **endast v0.3-ytan** (`TxV03` — överföringar, stake
  `lock`/`unlock`, styrning). Äldre noder avvisar v0.3-ytan enligt design —
  fail-closed. v0.2-trådytan är borta, hård brytning, ingen dubbelläsning.
- Plånboken talar newline-JSON RPC med noden (`acct`, `pool`, `status`, `submit`)
  och begränsar varje svarsrad; ett felformat svar är ett typat fel, aldrig en
  panic.
- Offline-ytorna (`keygen`, `show`, `sign-file`) behöver ingen nod.

## 11. Gränsvillkor och kända begränsningar

- Exakt aritet gäller för varje verb: `keygen` och `show` avvisar
  överskottsargument med användningsytan (exit 2), precis som online-verben.
- Windows reserverade enhetsnamn (`con`, `nul`, `com1`, …) avvisas som
  nyckelsökvägar på nyckelytans exitkod (4) — en nyckel ”skriven” till NUL
  skulle försvinna.
- `sign-file` laddar hela filen i minnet — inte avsett för flera GB stora paket
  (använd `vidi-models` för dem).
- `balance` trunkerar visningen till två decimaler; det rapporterar också ”note:
  node gave no acct answer” och avslutar med **0** för en adress som noden inte
  har något svar för — den fatala exit-1-acct-grinden gäller transaktionsbygge,
  inte visning.
- Nonce-förskjutningen för transaktioner i flykt är best-effort: om pool-RPC:n är
  otillgänglig varnar plånboken och skickar med den bara använda noncen (en
  kollision blir då nodens beslut). Varje oavkodbar pool-post är fatal enligt
  design.
- Windows-nyckelhärdning kräver `USERNAME` och ett filsystem som stöder ACL:er;
  nätverksdelningar kan vägra.
- Styrningstransaktioner avvisas av noden ordagrant tills styrningens
  aktiveringshöjd är satt — plånboken bygger och skickar dem ändå.

---

## 12. Layout och hur koden är organiserad

`crates/vidi-wallet/src/main.rs` (en granskningsbar fil, ~1600 rader):

| område | ankare | ansvar |
|---|---|---|
| CLI-grind | `main`, `flag_in_positional`, `usage` | Unicode-grind `args_os`; flaggformade positionella avvisas; aritet per verb |
| nyckelförvaring | `harden_key_acl`, `birth_harden_and_check`, `cmd_keygen`, `cmd_show`, `cmd_sign_file` | CSPRNG, exklusiv skapelse, ACL-sedan-skrivning, nollning, behörighetsgrind |
| tx-pipeline | `cmd_online`, `acct_state`, `pool_pending`, `submit_tx`, `submit_signed_tx` | nonce/vittne, avgiftsintag, signering + självverifiering, klassificering av insändningsutfall |
| styrning | `cmd_gov`, `gov_param_id`, `parse_proposal_id`, `parse_yes_no`, `parse_evidence_file`, `build_gov_tx` | lokala formgrindar; SDK-byggarna äger varje kedjebedömning |
| kodning/matte | `parse_addr33`, `parse_amount`, `fmt_atoms`, `pk_fingerprint` | v0.3-adressavkodning, exakt atommatematik, fingeravtryck |
| transport | `rpc` | avgränsad newline-JSON RPC; transportfel degraderar typat |

Notis över arbetsytor: beror på `tnet-core` från den närliggande
`vidi-node`-arbetsytan via en relativ sökväg (giltig i denna monorepo) samt på
`vidi-sdk` för avgifts- och styrningsbyggarna.

## 13. Tester

`cargo test -p vidi-wallet` kör unit-pinnarna (belopp, adresser, födelsegrinden,
styrningstolkning), granskningsregressionerna (fientliga acct/pool-ytor,
överskottsargument, nollbelopp), de deterministiska fuzz-familjerna (CLI-argument,
avkodarytor) och den falska nodens vägranpinnar.

De två end-to-end-testen driver dessutom en riktig nod: de kräver binären
`vidid-genesis` byggd från
[`vidi-node`](https://github.com/vidichain/vidi-node)-arkivet
(`cargo build -p tnet-node --bin vidid-genesis`), tillhandahållen via
`VIDID_GENESIS_EXE=<path>`. Utan den miljövariabeln misslyckas de två e2e-testen
enligt design med bygginstruktioner — de är aldrig en tyst överhoppning.

## 14. Release-paket

`tools/make_release_packages.ps1` (Windows) och
`tools/make_release_packages.sh` (Linux) producerar vardera en installerare från
ett vanligt release-bygge:

- `vidi-wallet-<version>-x64.msi` — Windows Installer-databas (x64), installerar
  till `Program Files\vidi-wallet` via en standardguide.
- `vidi-wallet_<version>-1_amd64.deb` — Debian-paket (amd64), installerar
  `/usr/bin/vidi-wallet` plus dokumentation under `/usr/share/doc/vidi-wallet/`.

Varje installerare levererar en `BUILD-INFO.txt` (git-commit,
toolchain-versioner) så att varje nedladdning kan spåras till det exakta träd som
byggde den. Plånboksbinären är helt självförsörjande för sina offline-ytor
(`keygen`, `show`, `sign-file`); de nodbackade ytorna (`balance`, `send`, `lock`,
`unlock`, styrning) behöver dessutom en nod på minst v0.3 från
[`vidi-node`](../vidi-node/), som medvetet inte paketeras.

Testnätstoken har inget värde.

## Licens

Apache-2.0 — se [`LICENSE`](LICENSE).

**Om du använder den här koden** låter Apache-2.0 dig använda, ändra och
vidaredistribuera den — även i slutna och kommersiella produkter — utan att
publicera dina egna ändringar. I gengäld ska du hålla erkännandet av
upphovsmannaskapet synligt:
leverera [`LICENSE`](LICENSE) tillsammans med koden, behåll
upphovsrätts-/SPDX-notiserna i källfilerna och markera filer du ändrat. Du
behöver inte nämna VIDI i din produkt-UI eller marknadsföring; skyldigheten
följer den distribuerade koden. Du får inte använda VIDI-namnet eller logotypen
som om din produkt vore officiell.
