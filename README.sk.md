# vidi-wallet — postkvantová peňaženka pre VIDI

**Jazyky:** [English](README.md) · [العربية](README.ar.md) · [Deutsch](README.de.md) · [Ελληνικά](README.el.md) · [Español](README.es.md) · [Français](README.fr.md) · [עברית](README.he.md) · [Hrvatski](README.hr.md) · [Bahasa Indonesia](README.id.md) · [Italiano](README.it.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Português](README.pt.md) · [Română](README.ro.md) · [Русский](README.ru.md) · [Slovenčina](README.sk.md) · [Svenska](README.sv.md) · [Türkçe](README.tr.md) · [简体中文](README.zh.md)

> Základ prekladu: zosynchronizované s [README.md](README.md) dňa 2026-12-17; anglický kanonický text je autoritatívny.

**Uchovávajte a presúvajte VIDI s kľúčmi ML-DSA-87 (FIPS 204)** — v celom
zásobníku nie je nikde ECDSA. Toto je peňaženková aplikácia projektu
spravodlivého spustenia VIDI; uzol, s ktorým komunikuje, sa nachádza v susednom
úložisku [`vidi-node`](https://github.com/vidichain/vidi-node).

Je to malý, auditovateľný nástroj príkazového riadka: generovanie a úschova
kľúčov, zistenie zostatku, prevody, uzamknutie/odomknutie podielu a tri
governance slovesá (navrhnúť, hlasovať, namietať). Každá transakcia sa zostaví,
podpíše a samooverí lokálne skôr, než sa jediný bajt dostane k uzlu.

---

## 1. Pojmy

| pojem | význam |
|---|---|
| **súbor kľúča** | 4896-bajtový tajný kľúč ML-DSA-87 na disku, súkromný pre vlastníka (`0600` na Unixe, ACL len pre používateľa na Windows) |
| **adresa** | `vidi1` + 66 hex = bajt verzie `0x01` + prvých 32 bajtov `sha256(verejný kľúč)`; 33 bajtov na linke |
| **tVIDI / atoms** | zobrazovacia jednotka vs celočíselná základná jednotka: `1 tVIDI = 10^9 atoms`. Všetka aritmetika je celočíselná; sumy sa parsujú presne |
| **nonce** | počítadlo v0.3 na účet. Tx je platný len vtedy, keď `tx.nonce` sa rovná **použitému nonce** účtu (počítanému z `acct`) |
| **registered** | či účet niekedy odoslal. **Prvý výdavok** neregistrovaného účtu **musí niesť jeho verejný kľúč** („svedok") |
| **lock / unlock** | transakcie uzamknutia/odomknutia podielu (bez poľa príjemcu) |
| **governance** | navrhnúť zmenu parametra, hlasovať o návrhu alebo predložiť dôkaz o ekvivokácii vouch. Na linke platné od prvého dňa, ale uzol ich odmieta, kým nie je nastavená aktivačná výška governance |
| **vouch** | podpis validátora nad hlavičkou bloku (dôkaz o ekvivokácii zaväzuje dve konfliktné hlavičky + ich vouch) |

Adresy nenesú kontrolný súčet, takže preklep o jeden znak nie je lokálne
zistiteľný. `send` pred dotykom siete zopakuje príjemcu na stderr — porovnajte ho
so zdrojom, z ktorého ste ho skopírovali.

---

## 2. Rýchly štart — od kľúča k prvému výdavku ku governance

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

Súbory kľúčov sú tajné — nikdy ich necommitujte (`.gitignore` vylučuje `*.key`).

Pripájanie k uzlu mimo vášho stroja jazdí na mainnete na pripnutom TLS — nastavte `TN_NODE_PIN`, predtým než navediete peňaženku na vzdialený uzol (pozri §10).

---

## 3. Príkazy

| príkaz | čo robí |
|---|---|
| `keygen <key-file>` | vygeneruje kľúč (odmietne prepísať; spevní súbor skôr, než bajty kľúča existujú) |
| `show <key-file>` | vypíše adresu `vidi1…` a odtlačok verejného kľúča |
| `balance <key-file> <node>` | hrot reťazca + zostatok / uzamknuté / použitý nonce / registered, cez RPC `acct` uzla |
| `send <key-file> <node> <to> <tVIDI>` | prevod na adresu `vidi1…` |
| `lock <key-file> <node> <tVIDI>` | odošle transakciu uzamknutia podielu |
| `unlock <key-file> <node> <tVIDI>` | odošle transakciu odomknutia podielu |
| `gov-propose <key-file> <node> <param> <bps>` | navrhne zmenu parametra governance (`param` = `vouch-slash-bps` / `challenger-share-bps` / `missed-vouch-penalty-bps`, alebo id `0`/`1`/`2`) |
| `gov-vote <key-file> <node> <proposal-hex32> <yes\|no>` | hlasuje o otvorenom návrhu (id návrhu je id tx návrhu) |
| `gov-challenge <key-file> <node> <evidence.json>` | predloží dôkaz o ekvivokácii vouch |
| `sign-file <key-file> <file>` | oddelený podpis ML-DSA-87 nad bajtmi súboru (base64) |

Gramatika argumentov: každý slot za slovesom je **pozičný**; tokeny v tvare
prepínača sú hlasno odmietnuté namiesto toho, aby pristáli v slote. Online
slovesá tiež kontrolujú **presnú aritu** — nadbytočné argumenty sú chyba, nikdy
nie sú ticho zahodené.

`sign-file` vypisuje `signer_pk_sha256_16=` a `signature_b64=`. Je určený pre
manifesty vydania a auditné artefakty (číta celý súbor do pamäte).

---

## 4. Model úschovy kľúčov

1. **Seed** z CSPRNG operačného systému (`getrandom`); seed sa vynuluje hneď po
   expanzii kľúča a tajný kľúč ide v bufferi `Zeroizing` na každej ceste.
2. **Exkluzívne vytvorenie** — `keygen` vytvorí súbor cez `create_new`;
   existujúci kľúč (alebo preteky keygen) dostane hlasné odmietnutie, nikdy
   prepísanie.
3. **Spevni, potom dokáž** — ACL prázdneho súboru sa spevní (Windows `icacls`,
   Unix `0600`) a potom sa skontroluje tou istou bránou povolení, ktorú používa
   každý neskorší príkaz. Čerstvý kľúč, ktorý nie je súkromný pre vlastníka, sa
   zmaže a keygen zlyhá; správa je čestná, ak zlyhá samotné mazanie.
4. **Až potom** sa bajty kľúča dotknú disku (atomický zápis do exkluzívneho
   súboru).
5. **Každé načítanie znova skontroluje povolenia** (`require_private`) pred
   parsovaním.
6. `show` vypisuje len adresu a 8-bajtový odtlačok verejného kľúča — nikdy
   kľúčový materiál.

`TN_WALLET_PARANOID` (akákoľvek hodnota) zapína druhú, nezávislú kontrolu:
hodnotové transakcie sa znova podpíšu a podpisy sa musia zhodovať bajt po bajte;
governance transakcie sa znova zostavia a kódovania sa musia zhodovať. Akákoľvek
odchýlka je exit 3 a nič sa neodošle.

---

## 5. Priebeh odosielania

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

Poznámky:

- **Sémantika nonce**: zastaraný nonce by sa dostal do poolu a potom by otrávil
  blok, ktorý ho zahŕňa. Preto chýbajúce/nesprávne napísané pole `nonce` alebo
  `registered` je fatálne odmietnutie, nie predvolená hodnota.
- **Svedok prvého výdavku**: verejný kľúč ide v transakcii len dovtedy, kým je
  účet neregistrovaný; registrovaný účet ho vynechá.
- **Poplatky** sa čítajú z `status` strany uzla; kým sa tabuľka poplatkov reťazca
  neaktivuje, sú nulové. Peňaženka nikdy nevymýšľa vzorec poplatku.

Úplný pipeline — RPC strany, posun nonce, pravidlo svedka, preimage podpisu a
tabuľka výsledkov odoslania — je v [`docs/TX-FLOW.md`](docs/TX-FLOW.md).

---

## 6. Sumy

`tVIDI` je desiatkový text, parsovaný **presne** do atoms celočíselnou
aritmetikou:

- najviac 9 zlomkových číslic (`1.000000001` je najmenšia jednotka); viac sa
  odmietne, nikdy sa nezaokrúhli;
- exponentová/float syntax (`1e30`, `NaN`, `inf`, `-1`) sa odmietne;
- nulová suma sa odmietne lokálne (uzol by ju prijal a spálil nonce);
- čokoľvek nad zásobou atoms `u64` sa odmietne, nikdy sa nenasýti.

Zobrazenie (`balance`, varovania) je formátované na dve desatinné miesta,
skrátené — len pohodlie zobrazenia; transakcie vždy nesú presné atoms.

---

## 7. Governance

- `gov-propose <param> <bps>`: názvy parametrov sa prekladajú na drôtové id
  reťazca; číselné id (`0`/`1`/`2`) prechádza **nesúdené** — platnosť a rozsah
  sú vlastným úsudkom reťazca (cez SDK builder) a odmietnutie sa vypíše doslovne.
- `gov-vote <proposal-hex32> <yes|no>`: presne 32 bajtov hex; čokoľvek iné je
  lokálne odmietnutie.
- `gov-challenge <evidence.json>`: súbor musí byť JSON objekt s **presne** týmito
  štyrmi reťazcovými kľúčmi, každý hex-kódovaná kanonická strana:

  ```json
  { "header_a": "<hex>", "vouch_a": "<hex>",
    "header_b": "<hex>", "vouch_b": "<hex>" }
  ```

  Chýbajúce kľúče, nadbytočné kľúče, zlý hex a strany, ktoré sa nedekódujú,
  všetky zomrú lokálne, pred akoukoľvek sieťou alebo podpisom.
- Zle tvarované argumenty sa odmietnu **pred prvým RPC**, aj keď je uzol
  nedostupný. Čo rozhodne uzol — aktivačná výška, depozit návrhu, pravidlá
  otvorených návrhov, verdikt o ekvivokácii — sa vypíše slovo za slovom a
  odmietnutie skončí s nenulovým kódom.

---

## 8. Návratové kódy

| kód | spúšťač |
|---|---|
| 0 | úspech (implicitný — príkaz vypíše svoj výsledok a vráti sa); poznámka `balance` „no acct answer" je úspešný výsledok len na čítanie |
| 1 | keygen odmieta prepísať; žiadna použiteľná odpoveď `acct` pri zostavovaní tx; uzol nedostupný pri odoslaní; transakcia odmietnutá uzlom |
| 2 | chyby používania/argumentov — neznámy príkaz, nesprávna arita, prepínač v pozičnom slote, zle tvarovaná suma, zlá adresa, neznámy governance parameter, zlé id návrhu, neparsovateľný JSON dôkazov; tiež zlyhanie podpisu, ktoré nie je zlyhaním samooverenia, a zlyhanie prijatia poplatku, a odmietnutie vytáčania bez pinu v sieti len-TLS (`TN_NODE_PIN` nenastavené v netestovej sieti) |
| 3 | samooverenie zlyhalo (nikdy neodosielajte podpis, ktorý ste nedokázali overiť); nezhoda paranoidného dvojitého podpisu / prestavby |
| 4 | zlyhania kľúčovej strany — brána povolení, nečitateľný súbor kľúča, neplatný obsah kľúča, nezapisovateľný súbor kľúča, nečitateľný vstupný súbor, CSPRNG nedostupné |

Nenulové výstupy znamenajú to, čo hovorí táto tabuľka — zlyhaný príkaz nikdy
nevypíše úspech. Vyvolanie `--help` (alebo akékoľvek nerozpoznané vyvolanie)
vypíše tabuľku príkazov na stderr a skončí s 2.

---

## 9. Prostredie

| premenná | predvolené | význam |
|---|---|---|
| `TN_WALLET_PARANOID` | nenastavená | nastavte na akúkoľvek hodnotu na zapnutie paranoidných dvojitých kontrol (znova podpísať hodnotové tx / prestavať governance tx; akákoľvek odchýlka skončí s 3, nič sa neodošle) |
| `TN_NODE_TLS` | automaticky | prenos pre RPC uzla: nenastavené znamená TLS v každej netestovej sieti a otvorený text v `vidi/test`; `1` vynucuje TLS, `0` vynucuje otvorený text (uzol mainnetu odmieta otvorený text — žiadny tichý pád na nižšie neexistuje) |
| `TN_NODE_PIN` | prázdny | odtlačky certifikátov, ktorým peňaženka verí, oddelené čiarkami — prvých 16 hexadecimálnych znakov SHA-256 nad plným DER certifikátu uzla. Povinné na mainnete: bez neho každý online príkaz odmieta vytočiť (exit 2) |

## 10. Kompatibilita s uzlom

- **Mainnet je len-TLS a peňaženka vytočí s pinom alebo nevytočí vôbec.** Netestový uzol odmieta plaintext RPC dialery a peňaženka odmieta vytočiť bez pinu: bez `TN_NODE_PIN` každý online príkaz skončí s 2 a správou `network vidi/mainnet is TLS-only and TN_NODE_PIN is empty — refusing to dial the node unpinned`. Toto odmietnutie je fail-closed dizajn v práci, nie chyba na obídenie — nastavte pin. Každý uzol vypisuje svoj odtlačok v svojom štartovacom riadku; hodnota je stabilná medzi reštartmi. Pre verejný RPC relay (`relay.vidichain.com:9211`) je pin zverejnený na stránke sťahovania vidi-node pod «Mainnet identity — gossip and RPC pins». GUI nesie to isté pravidlo — prilepte odtlačok do jeho poľa pin TLS.
- Transakčná plocha: **len strana v0.3** (`TxV03` — prevody, podiel
  `lock`/`unlock`, governance). Staršie uzly odmietajú stranu v0.3 podľa dizajnu
  — fail-closed. Drôtová strana v0.2 zmizla, tvrdý rez, žiadne dvojité čítanie.
- Peňaženka hovorí s uzlom newline-JSON RPC (`acct`, `pool`, `status`, `submit`)
  a ohraničuje každý riadok odpovede; zle tvarovaná odpoveď je typovaná chyba,
  nikdy panic.
- Offline strany (`keygen`, `show`, `sign-file`) nepotrebujú uzol.

## 11. Hraničné podmienky a známe obmedzenia

- Presná arita platí pre každé sloveso: `keygen` a `show` odmietajú nadbytočné
  argumenty používateľskou stranou (exit 2), rovnako ako online slovesá.
- Rezervované názvy zariadení Windows (`con`, `nul`, `com1`, …) sú odmietnuté
  ako cesty kľúčov na návratovom kóde kľúčovej strany (4) — kľúč „zapísaný" do
  NUL by zmizol.
- `sign-file` načíta celý súbor do pamäte — nie je určený pre mnohogigabajtové
  balíky (na tie použite `vidi-models`).
- `balance` skracuje zobrazenie na dve desatinné miesta; tiež hlási „note: node
  gave no acct answer" a skončí s **0** pre adresu, na ktorú uzol nemá odpoveď —
  fatálna brána acct exit-1 sa vzťahuje na zostavovanie transakcií, nie na
  zobrazenie.
- Posun nonce pre transakcie v lete je best-effort: ak je RPC poolu nedostupné,
  peňaženka varuje a odošle s holým použitým nonce (kolízia sa potom stane
  rozhodnutím uzla). Akýkoľvek nedekódovateľný záznam poolu je fatálny podľa
  dizajnu.
- Spevnenie kľúčov na Windows potrebuje `USERNAME` a súborový systém s podporou
  ACL; sieťové zdieľania môžu odmietnuť.
- Governance transakcie uzol odmieta doslovne, kým nie je nastavená aktivačná
  výška governance — peňaženka ich napriek tomu zostaví a odošle.

---

## 12. Usporiadanie a ako je organizovaný kód

`crates/vidi-wallet/src/main.rs` (jeden auditovateľný súbor, ~1600 riadkov):

| oblasť | kotvy | zodpovednosť |
|---|---|---|
| CLI brána | `main`, `flag_in_positional`, `usage` | Unicode brána `args_os`; pozičné v tvare prepínača odmietnuté; arita na sloveso |
| úschova kľúčov | `harden_key_acl`, `birth_harden_and_check`, `cmd_keygen`, `cmd_show`, `cmd_sign_file` | CSPRNG, exkluzívne vytvorenie, ACL-a-potom-zápis, vynulovanie, brána povolení |
| tx pipeline | `cmd_online`, `acct_state`, `pool_pending`, `submit_tx`, `submit_signed_tx` | nonce/svedok, prijatie poplatku, podpis + samooverenie, klasifikácia výsledku odoslania |
| governance | `cmd_gov`, `gov_param_id`, `parse_proposal_id`, `parse_yes_no`, `parse_evidence_file`, `build_gov_tx` | lokálne tvarové brány; SDK buildery vlastnia každý úsudok reťazca |
| kódovanie/matematika | `parse_addr33`, `parse_amount`, `fmt_atoms`, `pk_fingerprint` | dekódovanie adresy v0.3, presná aritmetika atoms, odtlačky |
| transport | `rpc` | ohraničený newline-JSON RPC; zlyhania transportu degradujú typovane |

Poznámka naprieč pracovným priestorom: závisí od `tnet-core` zo susedného
pracovného priestoru `vidi-node` cez relatívnu cestu (platné v tomto monorepe)
a od `vidi-sdk` pre buildery poplatkov a governance.

## 13. Testy

`cargo test -p vidi-wallet` spúšťa unit pin-y (sumy, adresy, brána narodenia,
parsovanie governance), auditné regresie (nepriateľské acct/pool strany,
nadbytočné argumenty, nulové sumy), deterministické fuzz rodiny (CLI argumenty,
strany dekodéra) a pin-y odmietnutia falošného uzla.

Dva end-to-end testy navyše poháňajú skutočný uzol: vyžadujú binárku
`vidid-genesis` zostavenú z úložiska
[`vidi-node`](https://github.com/vidichain/vidi-node)
(`cargo build -p tnet-node --bin vidid-genesis`), poskytnutú cez
`VIDID_GENESIS_EXE=<path>`. Bez tejto premennej prostredia dva e2e testy zlyhajú
podľa dizajnu s inštrukciami na zostavenie — nikdy nie sú tichým preskočením.

## 14. Balíky vydania

`tools/make_release_packages.ps1` (Windows) a
`tools/make_release_packages.sh` (Linux) každý vytvoria jeden inštalátor z
obyčajného release buildu:

- `vidi-wallet-<version>-x64.msi` — databáza Windows Installer (x64), inštaluje
  do `Program Files\vidi-wallet` cez štandardného sprievodcu.
- `vidi-wallet_<version>-1_amd64.deb` — balík Debian (amd64), inštaluje
  `/usr/bin/vidi-wallet` plus dokumentáciu pod `/usr/share/doc/vidi-wallet/`.

Každý inštalátor dodáva `BUILD-INFO.txt` (git commit, verzie toolchainu), aby sa
každé stiahnutie dalo vystopovať k presnému stromu, ktorý ho zostavil. Binárka
peňaženky je plne sebestačná pre svoje offline strany (`keygen`, `show`,
`sign-file`); strany podporované uzlom (`balance`, `send`, `lock`, `unlock`,
governance) navyše potrebujú uzol aspoň v0.3 z [`vidi-node`](../vidi-node/),
ktorý sa zámerne nepribaľuje.

Tokeny testnetu nemajú žiadnu hodnotu.

## Licencia

Apache-2.0 — pozri [`LICENSE`](LICENSE).

**Ak používate tento kód**, Apache-2.0 vám umožňuje používať ho, upravovať a
ďalej šíriť — vrátane v uzavretých a komerčných produktoch — bez zverejnenia
vašich vlastných zmien. Na oplátku zachovajte viditeľné uvedenie autorstva:
dodávajte [`LICENSE`](LICENSE) spolu s kódom, zachovajte upozornenia na autorské
práva/SPDX v zdrojových súboroch a označte súbory, ktoré ste zmenili. Nemusíte
uvádzať VIDI v UI ani marketingu svojho produktu; povinnosť sa viaže na
distribuovaný kód. Nesmiete používať názov alebo logo VIDI tak, ako keby bol váš
produkt oficiálny.
