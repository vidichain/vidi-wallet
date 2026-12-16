# vidi-wallet — portofel post-cuantic pentru VIDI

**Limbi:** [English](README.md) · [العربية](README.ar.md) · [Deutsch](README.de.md) · [Ελληνικά](README.el.md) · [Español](README.es.md) · [Français](README.fr.md) · [עברית](README.he.md) · [Hrvatski](README.hr.md) · [Bahasa Indonesia](README.id.md) · [Italiano](README.it.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Português](README.pt.md) · [Română](README.ro.md) · [Русский](README.ru.md) · [Slovenčina](README.sk.md) · [Svenska](README.sv.md) · [Türkçe](README.tr.md) · [简体中文](README.zh.md)

> Linie de bază a traducerii: sincronizat cu [README.md](README.md) la 2026-12-17; originalul englez canonic este autoritar.

**Păstrați și mutați VIDI cu chei ML-DSA-87 (FIPS 204)** — nu există ECDSA
nicăieri în stivă. Aceasta este aplicația de portofel a proiectului de lansare
echitabilă VIDI; nodul cu care vorbește se află în depozitul frate
[`vidi-node`](https://github.com/vidichain/vidi-node).

Este un instrument de linie de comandă mic și auditabil: generarea și custodierea
cheilor, interogarea soldului, transferuri, blocarea/deblocarea mizei și cele trei
verbe de guvernanță (propune, votează, contestă). Fiecare tranzacție este
construită, semnată și auto-verificată local înainte ca un singur octet să ajungă
la nod.

---

## 1. Concepte

| termen | semnificație |
|---|---|
| **fișier de cheie** | o cheie secretă ML-DSA-87 de 4896 de octeți pe disc, privată pentru proprietar (`0600` pe Unix, un ACL doar pentru utilizator pe Windows) |
| **adresă** | `vidi1` + 66 hex = octet de versiune `0x01` + primii 32 de octeți din `sha256(cheie publică)`; 33 de octeți pe fir |
| **tVIDI / atoms** | unitate de afișare vs unitate de bază întreagă: `1 tVIDI = 10^9 atoms`. Toată aritmetica este întreagă; sumele se parsează exact |
| **nonce** | contor v0.3 per cont. Un tx este valid numai când `tx.nonce` este egal cu **nonce-ul utilizat** al contului (numărat din `acct`) |
| **înregistrat** | dacă contul a trimis vreodată. **Prima cheltuială** a unui cont neînregistrat **trebuie să poarte cheia sa publică** („martorul") |
| **lock / unlock** | tranzacții de blocare/deblocare a mizei (fără câmp destinatar) |
| **guvernanță** | propune o modificare de parametru, votează o propunere sau trimite dovezi de echivocație vouch. Valabil pe fir din prima zi, dar nodul le refuză până când este stabilită înălțimea de activare a guvernanței |
| **vouch** | semnătura unui validator peste un antet de bloc (dovada de echivocație angajează două antete conflictuale + vouch-urile lor) |

Adresele nu poartă sumă de control, așa că o greșeală de un caracter nu este
detectabilă local. `send` ecouă destinatarul pe stderr înainte de a atinge
rețeaua — comparați-l cu sursa din care ați copiat.

---

## 2. Pornire rapidă — de la cheie la prima cheltuială la guvernanță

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

Fișierele de cheie sunt secrete — nu le confirmați niciodată în git (`.gitignore`
exclude `*.key`).

Conectarea la un nod în afara mașinii tale rulează pe TLS fixat (pinned) pe mainnet — setează `TN_NODE_PIN` înainte să îndrepți portofelul către un nod la distanță (vezi §10).

---

## 3. Comenzi

| comandă | ce face |
|---|---|
| `keygen <key-file>` | generează o cheie (refuză să suprascrie; întărește fișierul înainte ca octeții cheii să existe) |
| `show <key-file>` | afișează adresa `vidi1…` și amprenta cheii publice |
| `balance <key-file> <node>` | vârful lanțului + sold / blocat / nonce utilizat / înregistrat, prin RPC-ul `acct` al nodului |
| `send <key-file> <node> <to> <tVIDI>` | transfer către o adresă `vidi1…` |
| `lock <key-file> <node> <tVIDI>` | trimite o tranzacție de blocare a mizei |
| `unlock <key-file> <node> <tVIDI>` | trimite o tranzacție de deblocare a mizei |
| `gov-propose <key-file> <node> <param> <bps>` | propune o modificare de parametru de guvernanță (`param` = `vouch-slash-bps` / `challenger-share-bps` / `missed-vouch-penalty-bps`, sau id `0`/`1`/`2`) |
| `gov-vote <key-file> <node> <proposal-hex32> <yes\|no>` | votează o propunere deschisă (id-ul propunerii este id-ul tx-ului de propunere) |
| `gov-challenge <key-file> <node> <evidence.json>` | trimite dovezi de echivocație vouch |
| `sign-file <key-file> <file>` | semnătură ML-DSA-87 detașată peste octeții fișierului (base64) |

Gramatica argumentelor: fiecare slot după verb este **pozițional**; tokenurile în
formă de steag sunt refuzate zgomotos în loc să aterizeze într-un slot. Verbele
online verifică de asemenea **aritatea exactă** — argumentele în surplus sunt o
eroare, niciodată aruncate în tăcere.

`sign-file` afișează `signer_pk_sha256_16=` și `signature_b64=`. Este destinat
manifestelor de versiune și artefactelor de audit (citește întregul fișier în
memorie).

---

## 4. Modelul de custodiere a cheilor

1. **Seed** din CSPRNG-ul sistemului de operare (`getrandom`); seed-ul este
   zeroizat imediat după expansiunea cheii, iar cheia secretă călătorește într-un
   buffer `Zeroizing` pe fiecare cale.
2. **Creare exclusivă** — `keygen` creează fișierul cu `create_new`; o cheie
   existentă (sau un keygen concurent) primește un refuz zgomotos, niciodată o
   suprascriere.
3. **Întărește, apoi dovedește** — ACL-ul fișierului gol este întărit (Windows
   `icacls`, Unix `0600`) și apoi verificat prin aceeași poartă de permisiuni pe
   care o folosește fiecare comandă ulterioară. O cheie proaspătă care nu este
   privată pentru proprietar este ștearsă și keygen eșuează; mesajul este onest
   dacă ștergerea însăși eșuează.
4. **Abia apoi** octeții cheii ating discul (scriere atomică în fișierul
   exclusiv).
5. **Fiecare încărcare reverifică permisiunile** (`require_private`) înainte de
   parsare.
6. `show` afișează doar adresa și o amprentă de 8 octeți a cheii publice —
   niciodată materialul cheii.

`TN_WALLET_PARANOID` (orice valoare) activează o a doua verificare independentă:
tranzacțiile de valoare sunt re-semnate și semnăturile trebuie să coincidă octet
cu octet; tranzacțiile de guvernanță sunt reconstruite și codificările trebuie să
coincidă. Orice divergență este exit 3 și nimic nu este trimis.

---

## 5. Fluxul de trimitere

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

Note:

- **Semantica nonce**: un nonce învechit ar fi pus în pool și apoi ar otrăvi
  blocul care îl include. De aceea un câmp `nonce` sau `registered` lipsă/greșit
  tastat este un refuz fatal, nu o valoare implicită.
- **Martorul primei cheltuieli**: cheia publică călătorește în tranzacție numai
  cât timp contul este neînregistrat; un cont înregistrat o omite.
- **Comisioanele** sunt citite din fața `status` a nodului; până când tabelul de
  comisioane al lanțului se activează, ele sunt zero. Portofelul nu inventează
  niciodată o formulă de comision.

Pipeline-ul complet — fețele RPC, decalajul nonce, regula martorului, preimaginea
de semnare și tabelul rezultatelor trimiterii — este în
[`docs/TX-FLOW.md`](docs/TX-FLOW.md).

---

## 6. Sume

`tVIDI` este text zecimal, parsat **exact** în atoms prin aritmetică întreagă:

- cel mult 9 cifre fracționare (`1.000000001` este cea mai mică unitate); mai
  multe sunt refuzate, niciodată rotunjite;
- sintaxa de exponent/float (`1e30`, `NaN`, `inf`, `-1`) este refuzată;
- o sumă zero este refuzată local (nodul ar accepta-o și ar arde un nonce);
- orice depășește provizia de atoms `u64` este refuzat, niciodată saturat.

Afișarea (`balance`, avertismente) este formatată cu două zecimale, trunchiată —
doar o comoditate de afișare; tranzacțiile poartă întotdeauna atoms exacți.

---

## 7. Guvernanță

- `gov-propose <param> <bps>`: numele parametrilor sunt traduși în id-urile de
  fir ale lanțului; un id numeric (`0`/`1`/`2`) trece **nejudecat** — validitatea
  și intervalul sunt judecata proprie a lanțului (prin builder-ul SDK), iar un
  refuz este afișat verbatim.
- `gov-vote <proposal-hex32> <yes|no>`: exact 32 de octeți de hex; orice altceva
  este un refuz local.
- `gov-challenge <evidence.json>`: fișierul trebuie să fie un obiect JSON cu
  **exact** aceste patru chei string, fiecare o față canonică codificată hex:

  ```json
  { "header_a": "<hex>", "vouch_a": "<hex>",
    "header_b": "<hex>", "vouch_b": "<hex>" }
  ```

  Cheile lipsă, cheile suplimentare, hex-ul prost și fețele care nu se decodează
  mor toate local, înainte de orice rețea sau semnare.
- Argumentele malformate sunt refuzate **înainte de primul RPC**, chiar și când
  nodul este inaccesibil. Ce decide nodul — înălțimea de activare, depozitul
  propunerii, regulile propunerilor deschise, verdictul de echivocație — este
  afișat cuvânt cu cuvânt, iar un refuz iese cu cod nenul.

---

## 8. Coduri de ieșire

| cod | declanșator |
|---|---|
| 0 | succes (implicit — comanda își afișează rezultatul și revine); nota „no acct answer" a `balance` este un rezultat de succes doar-citire |
| 1 | keygen refuză să suprascrie; niciun răspuns `acct` utilizabil la construirea unui tx; nod inaccesibil la trimitere; o tranzacție refuzată de nod |
| 2 | erori de utilizare/argumente — comandă necunoscută, aritate greșită, un steag într-un slot pozițional, o sumă malformată, o adresă proastă, un parametru de guvernanță necunoscut, un id de propunere prost, JSON de dovezi neparsabil; de asemenea un eșec de semnare care nu este un eșec de auto-verificare și un eșec de preluare a comisionului, și refuzul apelului fără pin pe rețea doar-TLS (`TN_NODE_PIN` nesetat pe o rețea care nu este de test) |
| 3 | auto-verificarea a eșuat (nu livrați niciodată o semnătură pe care nu ați putut-o verifica); nepotrivire de dublă-semnare/Reconstruire paranoică |
| 4 | eșecuri ale feței cheii — poarta de permisiuni, fișier de cheie ilizibil, conținut de cheie invalid, fișier de cheie nescriibil, fișier de intrare ilizibil, CSPRNG indisponibil |

Ieșirile nenule înseamnă ce spune acest tabel — o comandă eșuată nu afișează
niciodată succes. Invocarea `--help` (sau orice invocare nerecunoscută) afișează
tabelul de comenzi pe stderr și iese cu 2.

---

## 9. Mediu

| variabilă | implicit | semnificație |
|---|---|---|
| `TN_WALLET_PARANOID` | nesetată | setați la orice valoare pentru a activa duble verificări paranoice (re-semna tx de valoare / reconstrui tx de guvernanță; orice divergență iese cu 3, nimic trimis) |
| `TN_NODE_TLS` | automat | transport pentru RPC-ul nodului: nesetat înseamnă TLS pe fiecare rețea care nu este de test și text clar pe `vidi/test`; `1` forțează TLS, `0` forțează textul clar (un nod mainnet refuză textul clar — nu există fallback silențios) |
| `TN_NODE_PIN` | gol | amprente de certificate în care portofelul are încredere, separate prin virgule — primele 16 caractere hexazecimale ale SHA-256 peste DER-ul complet al certificatului nodului. Obligatoriu pe mainnet: fără el, fiecare comandă online refuză să sune (exit 2) |

## 10. Compatibilitate cu nodul

- **Mainnet-ul este doar-TLS, iar portofelul sună cu pin sau deloc.** Un nod care nu este de test refuză dialere RPC în text clar, iar portofelul refuză să sune fără pin: fără `TN_NODE_PIN`, fiecare comandă online iese cu 2 și `network vidi/mainnet is TLS-only and TN_NODE_PIN is empty — refusing to dial the node unpinned`. Acel refuz este design-ul fail-closed funcționând, nu o eroare de ocolit — setează pin-ul. Fiecare nod își tipărește propria amprentă în linia sa de pornire; valoarea este stabilă între reporniri. Pentru releul RPC public (`relay.vidichain.com:9211`) pin-ul este publicat pe pagina de descărcări vidi-node sub «Mainnet identity — gossip and RPC pins». GUI poartă aceeași regulă — lipește amprenta în câmpul său de pin TLS.
- Suprafața de tranzacții: **doar fața v0.3** (`TxV03` — transferuri, miză
  `lock`/`unlock`, guvernanță). Nodurile mai vechi refuză fața v0.3 prin design —
  fail-closed. Fața de fir v0.2 a dispărut, tăiere dură, fără citire dublă.
- Portofelul vorbește newline-JSON RPC cu nodul (`acct`, `pool`, `status`,
  `submit`) și mărginește fiecare linie de răspuns; un răspuns malformat este o
  eroare tipizată, niciodată panică.
- Fețele offline (`keygen`, `show`, `sign-file`) nu au nevoie de nod.

## 11. Condiții de limită și limitări cunoscute

- Aritatea exactă se aplică fiecărui verb: `keygen` și `show` refuză
  argumentele în surplus cu fața de utilizare (exit 2), la fel ca verbele online.
- Numele de dispozitiv rezervate Windows (`con`, `nul`, `com1`, …) sunt refuzate
  ca path-uri de cheie pe codul de ieșire al feței cheii (4) — o cheie „scrisă"
  în NUL ar dispărea.
- `sign-file` încarcă întregul fișier în memorie — nu este destinat pachetelor de
  mulți GB (folosiți `vidi-models` pentru acelea).
- `balance` trunchiază afișarea la două zecimale; raportează de asemenea „note:
  node gave no acct answer" și iese cu **0** pentru o adresă pentru care nodul nu
  are răspuns — poarta fatală acct exit-1 se aplică construirii tranzacțiilor, nu
  afișării.
- Decalajul nonce pentru tranzacțiile în zbor este best-effort: dacă RPC-ul pool
  este indisponibil, portofelul avertizează și trimite cu nonce-ul utilizat gol
  (o coliziune devine atunci decizia nodului). Orice intrare de pool
  nedecodabilă este fatală prin design.
- Întărirea cheilor pe Windows necesită `USERNAME` și un sistem de fișiere care
  suportă ACL-uri; partajările de rețea pot refuza.
- Tranzacțiile de guvernanță sunt refuzate de nod verbatim până când este
  stabilită înălțimea de activare a guvernanței — portofelul le construiește și
  le trimite totuși.

---

## 12. Aspect și cum este organizat codul

`crates/vidi-wallet/src/main.rs` (un singur fișier auditabil, ~1600 de linii):

| zonă | ancore | responsabilitate |
|---|---|---|
| poarta CLI | `main`, `flag_in_positional`, `usage` | poartă Unicode `args_os`; poziționalele în formă de steag refuzate; aritate per verb |
| custodierea cheilor | `harden_key_acl`, `birth_harden_and_check`, `cmd_keygen`, `cmd_show`, `cmd_sign_file` | CSPRNG, creare exclusivă, ACL-apoi-scriere, zeroizare, poarta de permisiuni |
| pipeline tx | `cmd_online`, `acct_state`, `pool_pending`, `submit_tx`, `submit_signed_tx` | nonce/martor, preluare comision, semnare + auto-verificare, clasificarea rezultatului trimiterii |
| guvernanță | `cmd_gov`, `gov_param_id`, `parse_proposal_id`, `parse_yes_no`, `parse_evidence_file`, `build_gov_tx` | porți locale de formă; builder-ele SDK dețin fiecare judecată a lanțului |
| codificare/matematică | `parse_addr33`, `parse_amount`, `fmt_atoms`, `pk_fingerprint` | decodare adresă v0.3, matematică exactă de atoms, amprente |
| transport | `rpc` | newline-JSON RPC mărginit; eșecurile de transport degradează tipizat |

Notă cross-workspace: depinde de `tnet-core` din workspace-ul frate `vidi-node`
printr-un path relativ (valid în acest monorepo) și de `vidi-sdk` pentru
builder-ele de comision și guvernanță.

## 13. Teste

`cargo test -p vidi-wallet` rulează pin-urile unitare (sume, adrese, poarta de
naștere, parsarea guvernanței), regresiile de audit (fețe acct/pool ostile,
argumente în surplus, sume zero), familiile de fuzz determinist (argumente CLI,
fețe de decodor) și pin-urile de refuz ale nodului fals.

Cele două teste end-to-end conduc suplimentar un nod real: necesită binarul
`vidid-genesis` construit din depozitul
[`vidi-node`](https://github.com/vidichain/vidi-node)
(`cargo build -p tnet-node --bin vidid-genesis`), furnizat prin
`VIDID_GENESIS_EXE=<path>`. Fără acea variabilă de mediu, cele două teste e2e
eșuează prin design cu instrucțiuni de compilare — nu sunt niciodată o sărire
tăcută.

## 14. Pachete de versiune

`tools/make_release_packages.ps1` (Windows) și
`tools/make_release_packages.sh` (Linux) produc fiecare câte un installer dintr-un
build de versiune simplu:

- `vidi-wallet-<version>-x64.msi` — baza de date Windows Installer (x64),
  instalează în `Program Files\vidi-wallet` printr-un wizard standard.
- `vidi-wallet_<version>-1_amd64.deb` — pachet Debian (amd64), instalează
  `/usr/bin/vidi-wallet` plus documentație sub `/usr/share/doc/vidi-wallet/`.

Fiecare installer livrează un `BUILD-INFO.txt` (commit git, versiuni de
toolchain) astfel încât fiecare descărcare să poată fi urmărită până la arborele
exact care a construit-o. Binarul portofelului este complet autonom pentru fețele
sale offline (`keygen`, `show`, `sign-file`); fețele bazate pe nod (`balance`,
`send`, `lock`, `unlock`, guvernanță) au nevoie suplimentar de un nod de cel puțin
v0.3 din [`vidi-node`](../vidi-node/), care în mod deliberat nu este inclus.

Tokenurile de testnet nu au valoare.

## Licență

Apache-2.0 — vezi [`LICENSE`](LICENSE).

**Dacă utilizați acest cod**, Apache-2.0 vă permite să îl utilizați, modificați și
redistribuiți — inclusiv în produse cu sursă închisă și comerciale — fără a
publica propriile modificări. În schimb, păstrați atribuirea vizibilă: livrați
[`LICENSE`](LICENSE) împreună cu codul, păstrați notificările de drept de autor/
SPDX în fișierele sursă și marcați fișierele pe care le-ați modificat. Nu
trebuie să menționați VIDI în UI-ul sau marketingul produsului dumneavoastră;
obligația se atașează codului distribuit. Nu puteți folosi numele sau logo-ul
VIDI ca și cum produsul dumneavoastră ar fi oficial.
