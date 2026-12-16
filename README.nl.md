# vidi-wallet — post-kwantumwallet voor VIDI

**Talen:** [English](README.md) · [العربية](README.ar.md) · [Deutsch](README.de.md) · [Ελληνικά](README.el.md) · [Español](README.es.md) · [Français](README.fr.md) · [עברית](README.he.md) · [Hrvatski](README.hr.md) · [Bahasa Indonesia](README.id.md) · [Italiano](README.it.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Português](README.pt.md) · [Română](README.ro.md) · [Русский](README.ru.md) · [Slovenčina](README.sk.md) · [Svenska](README.sv.md) · [Türkçe](README.tr.md) · [简体中文](README.zh.md)

> Vertaalbasis: afgestemd op [README.md](README.md) op 2026-12-17; de Engelse canonieke versie is gezaghebbend.

**Bewaar en verplaats VIDI met ML-DSA-87-sleutels (FIPS 204)** — er is nergens in
de stack ECDSA. Dit is de wallet-applicatie van het fair-launch-project VIDI; de
node waarmee hij praat, staat in de zusterrepository
[`vidi-node`](https://github.com/vidichain/vidi-node).

Het is een klein, auditbaar opdrachtregelprogramma: sleutelgeneratie en
-bewaring, saldo-opvraag, overdrachten, stake-lock/unlock en de drie
governance-werkwoorden (voorstellen, stemmen, betwisten). Elke transactie wordt
lokaal gebouwd, ondertekend en zelf-geverifieerd voordat er één byte de node
bereikt.

---

## 1. Concepten

| term | betekenis |
|---|---|
| **sleutelbestand** | een 4896-byte ML-DSA-87-geheime sleutel op schijf, eigenaar-privé (`0600` op Unix, een alleen-voor-de-gebruiker-ACL op Windows) |
| **adres** | `vidi1` + 66 hex = versiebyte `0x01` + eerste 32 bytes van `sha256(public key)`; 33 bytes op de lijn |
| **tVIDI / atoms** | weergave-eenheid vs. gehele basiseenheid: `1 tVIDI = 10^9 atoms`. Alle rekenkunde is geheel getal; bedragen worden exact geparseerd |
| **nonce** | v0.3-teller per account. Een tx is alleen geldig wanneer `tx.nonce` gelijk is aan de **verbruikte nonce** van het account (geteld uit `acct`) |
| **geregistreerd** | of het account ooit heeft verzonden. De **eerste uitgave** van een niet-geregistreerd account moet zijn openbare sleutel meedragen (de "witness") |
| **lock / unlock** | stake-lock-/stake-unlock-transacties (geen ontvangerveld) |
| **governance** | een parameterwijziging voorstellen, over een voorstel stemmen of vouch-equivocation-bewijs indienen. Wire-geldig vanaf dag één, maar de node weigert ze tot de governance-activeringshoogte is ingesteld |
| **vouch** | de handtekening van een validator over een blockheader (het equivocation-bewijs legt twee tegenstrijdige headers + hun vouches vast) |

Adressen dragen geen checksum, dus een typefout van één teken is lokaal niet
detecteerbaar. `send` echoot de ontvanger naar stderr voordat het netwerk wordt
aangeraakt — vergelijk hem met de bron waaruit u hebt gekopieerd.

---

## 2. Snelstart — van sleutel naar eerste uitgave naar governance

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

Sleutelbestanden zijn geheimen — commit ze nooit (de `.gitignore` sluit `*.key`
uit).

Verbinding maken met een node buiten uw machine rijdt op gepinde TLS op mainnet — zet `TN_NODE_PIN` voordat u de wallet op een externe node richt (zie §10).

---

## 3. Commando's

| commando | wat het doet |
|---|---|
| `keygen <key-file>` | een sleutel genereren (weigert te overschrijven; hardt het bestand voordat de sleutelbytes bestaan) |
| `show <key-file>` | het `vidi1…`-adres en de public-key-vingerafdruk afdrukken |
| `balance <key-file> <node>` | chain-tip + saldo / vergrendeld / verbruikte nonce / geregistreerd, via de `acct`-RPC van de node |
| `send <key-file> <node> <to> <tVIDI>` | overdracht naar een `vidi1…`-adres |
| `lock <key-file> <node> <tVIDI>` | een stake-lock-transactie indienen |
| `unlock <key-file> <node> <tVIDI>` | een stake-unlock-transactie indienen |
| `gov-propose <key-file> <node> <param> <bps>` | een governance-parameterwijziging voorstellen (`param` = `vouch-slash-bps` / `challenger-share-bps` / `missed-vouch-penalty-bps`, of id `0`/`1`/`2`) |
| `gov-vote <key-file> <node> <proposal-hex32> <yes\|no>` | over een open voorstel stemmen (de voorstel-id is de id van de propose-tx) |
| `gov-challenge <key-file> <node> <evidence.json>` | vouch-equivocation-bewijs indienen |
| `sign-file <key-file> <file>` | losstaande ML-DSA-87-handtekening over de bytes van het bestand (base64) |

Argumentgrammatica: elke slot na het werkwoord is **positioneel**; vlagvormige
tokens worden luid geweigerd in plaats van in een slot te belanden. De
online-werkwoorden controleren ook de **exacte ariteit** — overtollige argumenten
zijn een fout, worden nooit stilzwijgend weggegooid.

`sign-file` drukt `signer_pk_sha256_16=` en `signature_b64=` af. Het is bedoeld
voor release-manifesten en audit-artefacten (het leest het hele bestand in het
geheugen).

---

## 4. Sleutelbewaringsmodel

1. **Seed** uit de OS-CSPRNG (`getrandom`); de seed wordt direct na
   sleutelexpansie genuld, en de geheime sleutel rijdt op elk pad in een
   `Zeroizing`-buffer.
2. **Exclusief aanmaken** — `keygen` maakt het bestand met `create_new`; een
   bestaande sleutel (of een concurrerende keygen) krijgt een luide weigering,
   nooit een overschrijving.
3. **Harden, dan bewijzen** — de ACL van het lege bestand wordt gehard (Windows
   `icacls`, Unix `0600`) en daarna gecontroleerd via dezelfde toestemmingspoort
   die elk later commando gebruikt. Een verse sleutel die niet eigenaar-privé is,
   wordt verwijderd en keygen faalt; de melding is eerlijk als de verwijdering
   zelf faalt.
4. **Pas dan** raken sleutelbytes de schijf (atomaire schrijfactie naar het
   exclusieve bestand).
5. **Elke lading controleert de toestemmingen opnieuw** (`require_private`) vóór
   het parsen.
6. `show` drukt alleen het adres en een 8-byte-vingerafdruk van de openbare
   sleutel af — nooit sleutelmateriaal.

`TN_WALLET_PARANOID` (elke waarde) schakelt een tweede, onafhankelijke controle
in: waardetransacties worden opnieuw ondertekend en de handtekeningen moeten byte
voor byte overeenkomen; governance-transacties worden opnieuw gebouwd en de
encodings moeten overeenkomen. Elke afwijking is exit 3 en niets wordt ingediend.

---

## 5. Het verzendproces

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

Notities:

- **Nonce-semantiek**: een verouderde nonce zou worden gepoold en dan het blok
  vergiftigen dat hem bevat. Daarom is een ontbrekend/verkeerd getypt
  `nonce`- of `registered`-veld een fatale weigering in plaats van een standaard.
- **First-spend-witness**: de openbare sleutel rijdt alleen mee met de transactie
  zolang het account niet-geregistreerd is; een geregistreerd account laat hem
  weg.
- **Kosten** worden gelezen van het `status`-face van de node; tot de
  kostentabel van de chain activeert, zijn ze nul. De wallet verzint nooit een
  kostenformule.

De volledige pijplijn — RPC-faces, nonce-offset, witness-regel,
ondertekenings-preimage en de submit-uitkomsttabel — staat in
[`docs/TX-FLOW.md`](docs/TX-FLOW.md).

---

## 6. Bedragen

`tVIDI` is decimale tekst, **exact** in atoms geparseerd door gehele rekenkunde:

- hoogstens 9 cijfers na de komma (`1.000000001` is de kleinste eenheid); meer
  wordt geweigerd, nooit afgerond;
- exponent-/float-syntaxis (`1e30`, `NaN`, `inf`, `-1`) wordt geweigerd;
- een bedrag van nul wordt lokaal geweigerd (de node zou het accepteren en een
  nonce verbranden);
- alles voorbij het `u64`-atom-aanbod wordt geweigerd, nooit verzadigd.

Weergave (`balance`, waarschuwingen) wordt geformatteerd op twee decimalen,
afgekapt — alleen een weergavegemak; transacties dragen altijd exacte atoms.

---

## 7. Governance

- `gov-propose <param> <bps>`: parameternamen worden vertaald naar de wire-ids
  van de chain; een numerieke id (`0`/`1`/`2`) gaat **onbeoordeeld** door —
  geldigheid en bereik zijn het eigen oordeel van de chain (via de SDK-builder),
  en een weigering wordt woordelijk afgedrukt.
- `gov-vote <proposal-hex32> <yes|no>`: precies 32 bytes hex; al het andere is
  een lokale weigering.
- `gov-challenge <evidence.json>`: het bestand moet een JSON-object zijn met
  **precies** deze vier string-sleutels, elk een hex-gecodeerd canoniek face:

  ```json
  { "header_a": "<hex>", "vouch_a": "<hex>",
    "header_b": "<hex>", "vouch_b": "<hex>" }
  ```

  Ontbrekende sleutels, extra sleutels, slechte hex en faces die niet decoderen
  sterven allemaal lokaal, vóór elk netwerk of ondertekenen.
- Misvormde argumenten worden **vóór de eerste RPC** geweigerd, zelfs wanneer de
  node onbereikbaar is. Wat de node beslist — activeringshoogte, voorsteldepot,
  regels voor open voorstellen, het equivocation-oordeel — wordt woord voor woord
  afgedrukt, en een weigering eindigt met een niet-nul exit.

---

## 8. Exitcodes

| code | trigger |
|---|---|
| 0 | succes (impliciet — het commando drukt zijn resultaat af en keert terug); de "no acct answer"-notitie van `balance` is een succes-face-read-only-uitkomst |
| 1 | keygen weigert te overschrijven; geen bruikbaar `acct`-antwoord bij het bouwen van een tx; node onbereikbaar bij submit; een door de node geweigerde transactie |
| 2 | usage-/argumentfouten — onbekend commando, verkeerde ariteit, een vlag in een positionele slot, een misvormd bedrag, een slecht adres, een onbekende governance-parameter, een slechte voorstel-id, niet-parseerbare evidence-JSON; ook een ondertekeningsfout die geen self-verify-fout is, en een fout bij de kosteninname, en de TLS-only-weigering van een ongepinde belopdracht (`TN_NODE_PIN` niet gezet op een niet-testnetwerk) |
| 3 | self-verify mislukt (nooit een handtekening leveren die we niet konden verifiëren); paranoïde dubbel-ondertekening-/rebuild-mismatch |
| 4 | key-face-fouten — toestemmingspoort, onleesbaar sleutelbestand, ongeldige sleutelinhoud, onschrijfbaar sleutelbestand, onleesbaar invoerbestand, CSPRNG niet beschikbaar |

Niet-nul-exits betekenen wat deze tabel zegt — een mislukt commando drukt nooit
succes af. Het aanroepen van `--help` (of een willekeurige niet-herkende
aanroep) drukt de commandotabel op stderr af en sluit af met 2.

---

## 9. Omgeving

| var | standaard | betekenis |
|---|---|---|
| `TN_WALLET_PARANOID` | niet gezet | op elke waarde zetten om paranoïde dubbelcontroles in te schakelen (waarde-txs opnieuw ondertekenen / governance-txs opnieuw bouwen; elke afwijking sluit af met exit 3, niets ingediend) |
| `TN_NODE_TLS` | automatisch | transport voor de node-RPC: niet gezet betekent TLS op elk niet-testnetwerk en platte tekst op `vidi/test`; `1` forceert TLS, `0` forceert platte tekst (een mainnet-node weigert platte tekst — geen stille fallback bestaat) |
| `TN_NODE_PIN` | leeg | door komma's gescheiden certificaatvingerafdrukken die de wallet vertrouwt — de eerste 16 hexadecimale tekens van de SHA-256 over de volledige DER van het nodecertificaat. Verplicht op mainnet: zonder komt elke online opdracht niet op (exit 2) |

## 10. Node-compatibiliteit

- **Mainnet is TLS-only, en de wallet belt gepind of helemaal niet.** Een niet-testnode weigert plaintext-RPC-dialers, en de wallet weigert ongepin te bellen: zonder `TN_NODE_PIN` sluit elke online opdracht af met 2 en `network vidi/mainnet is TLS-only and TN_NODE_PIN is empty — refusing to dial the node unpinned`. Die weigering is het fail-closed-ontwerp aan het werk, geen fout om te omzeilen — zet de pin. Elke node print zijn eigen vingerafdruk op zijn startregel; de waarde is stabiel over herstarts. Voor de openbare RPC-relay (`relay.vidichain.com:9211`) staat de pin op de vidi-node-downloadpagina onder «Mainnet identity — gossip and RPC pins». De GUI draagt dezelfde regel — plak de vingerafdruk in zijn TLS-pin-veld.
- Transactieoppervlak: **alleen het v0.3-face** (`TxV03` — overdrachten, stake-
  `lock`/`unlock`, governance). Oudere nodes weigeren het v0.3-face by design —
  fail-closed. Het v0.2-wire-face is weg, harde knip, geen dual-read.
- De wallet spreekt newline-JSON-RPC met de node (`acct`, `pool`, `status`,
  `submit`) en begrenst elke responsregel; een misvormde respons is een
  getypeerde fout, nooit een panic.
- De offline-faces (`keygen`, `show`, `sign-file`) hebben geen node nodig.

## 11. Randvoorwaarden en bekende beperkingen

- Exacte ariteit geldt voor elk werkwoord: `keygen` en `show` weigeren
  overtollige argumenten met het usage-face (exit 2), net als de
  online-werkwoorden.
- Windows-gereserveerde apparaatnamen (`con`, `nul`, `com1`, …) worden als
  sleutelpaden geweigerd op de key-face-exitcode (4) — een sleutel die naar NUL
  wordt "geschreven", zou verdwijnen.
- `sign-file` laadt het hele bestand in het geheugen — niet bedoeld voor
  multi-GB-pakketten (gebruik `vidi-models` daarvoor).
- `balance` kapt de weergave af op twee decimalen; het meldt ook "note: node gave
  no acct answer" en sluit af met **0** voor een adres waarvoor de node geen
  antwoord heeft — de fatale exit-1-acct-poort geldt voor het bouwen van
  transacties, niet voor de weergave.
- De in-flight nonce-offset is best-effort: als het pool-RPC niet beschikbaar is,
  waarschuwt de wallet en dient in met de kale verbruikte nonce (een botsing is
  dan de beslissing van de node). Elk niet-decodeerbaar pool-item is by design
  fataal.
- Windows-sleutelhardening vereist `USERNAME` en een bestandssysteem dat ACL's
  ondersteunt; netwerkshares kunnen weigeren.
- Governance-transacties worden door de node woordelijk geweigerd tot de
  governance-activeringshoogte is ingesteld — de wallet bouwt en dient ze
  evengoed allemaal in.

---

## 12. Indeling en hoe de code is georganiseerd

`crates/vidi-wallet/src/main.rs` (één auditbaar bestand, ~1600 regels):

| gebied | ankers | verantwoordelijkheid |
|---|---|---|
| CLI-poort | `main`, `flag_in_positional`, `usage` | `args_os`-Unicode-poort; vlagvormige positionals geweigerd; ariteit per werkwoord |
| sleutelbewaring | `harden_key_acl`, `birth_harden_and_check`, `cmd_keygen`, `cmd_show`, `cmd_sign_file` | CSPRNG, exclusief aanmaken, ACL-dan-schrijven, zeroize, toestemmingspoort |
| tx-pijplijn | `cmd_online`, `acct_state`, `pool_pending`, `submit_tx`, `submit_signed_tx` | nonce/witness, kosteninname, ondertekenen + self-verify, classificatie van de submit-uitkomst |
| governance | `cmd_gov`, `gov_param_id`, `parse_proposal_id`, `parse_yes_no`, `parse_evidence_file`, `build_gov_tx` | lokale vorm-poorten; SDK-builders bezitten elk chain-oordeel |
| codering/wiskunde | `parse_addr33`, `parse_amount`, `fmt_atoms`, `pk_fingerprint` | v0.3-adresdecodering, exacte atom-wiskunde, vingerafdrukken |
| transport | `rpc` | begrensde newline-JSON-RPC; transportfouten degraderen getypeerd |

Cross-workspace-notitie: is afhankelijk van `tnet-core` uit de
zuster-`vidi-node`-workspace via een relatief pad (geldig binnen deze monorepo),
en van `vidi-sdk` voor de kosten- en governance-builders.

## 13. Tests

`cargo test -p vidi-wallet` voert de unit-pins (bedragen, adressen, birth-poort,
governance-parsing), de audit-regressies (vijandige acct/pool-faces, overtollige
args, nulbedragen), de deterministische fuzz-families (CLI-args, decoder-faces)
en de fake-node-weigeringspins uit.

De twee end-to-end-tests drijven bovendien een echte node: ze vereisen het
`vidid-genesis`-binair bestand, gebouwd uit de
[`vidi-node`](https://github.com/vidichain/vidi-node)-repository
(`cargo build -p tnet-node --bin vidid-genesis`), geleverd via
`VIDID_GENESIS_EXE=<path>`. Zonder die omgevingsvariabele falen de twee
e2e-tests by design met bouwinstructies — ze zijn nooit een stille skip.

## 14. Release-pakketten

`tools/make_release_packages.ps1` (Windows) en
`tools/make_release_packages.sh` (Linux) produceren elk één installer uit een
gewone release-build:

- `vidi-wallet-<version>-x64.msi` — Windows Installer-database (x64), installeert
  naar `Program Files\vidi-wallet` via een standaardwizard.
- `vidi-wallet_<version>-1_amd64.deb` — Debian-pakket (amd64), installeert
  `/usr/bin/vidi-wallet` plus documentatie onder `/usr/share/doc/vidi-wallet/`.

Elke installer levert een `BUILD-INFO.txt` (git-commit, toolchain-versies) mee,
zodat elke download kan worden herleid tot de exacte boom die hem heeft gebouwd.
Het wallet-binair bestand is volledig zelfstandig voor zijn offline-faces
(`keygen`, `show`, `sign-file`); de door de node ondersteunde faces (`balance`,
`send`, `lock`, `unlock`, governance) hebben bovendien een node van minstens v0.3
uit [`vidi-node`](../vidi-node/) nodig, die bewust niet wordt meegebundeld.

Testnet-tokens hebben geen waarde.

## Licentie

Apache-2.0 — zie [`LICENSE`](LICENSE).

**Als u deze code gebruikt**, staat Apache-2.0 u toe om hem te gebruiken, te
wijzigen en te herdistribueren — ook in closed-source- en commerciële producten —
zonder uw eigen wijzigingen te publiceren. In ruil daarvoor houdt u de
naamsvermelding zichtbaar: lever de [`LICENSE`](LICENSE) mee met de code, behoud
de copyright-/SPDX-vermeldingen in de bronbestanden en markeer bestanden die u
hebt gewijzigd. U hoeft VIDI niet te vermelden in uw product-UI of marketing; de
verplichting kleeft aan de gedistribueerde code. U mag de naam of het logo van
VIDI niet gebruiken alsof uw product officieel is.
