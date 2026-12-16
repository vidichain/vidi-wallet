# vidi-wallet — portafoglio post-quantistico per VIDI

**Lingue:** [English](README.md) · [العربية](README.ar.md) · [Deutsch](README.de.md) · [Ελληνικά](README.el.md) · [Español](README.es.md) · [Français](README.fr.md) · [עברית](README.he.md) · [Hrvatski](README.hr.md) · [Bahasa Indonesia](README.id.md) · [Italiano](README.it.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Português](README.pt.md) · [Română](README.ro.md) · [Русский](README.ru.md) · [Slovenčina](README.sk.md) · [Svenska](README.sv.md) · [Türkçe](README.tr.md) · [简体中文](README.zh.md)

> Base di traduzione: sincronizzata con [README.md](README.md) il 2026-12-17; il testo canonico in inglese è l'autorità.

**Conserva e muovi VIDI con chiavi ML-DSA-87 (FIPS 204)** — non c'è ECDSA da
nessuna parte nello stack. Questa è l'applicazione portafoglio del progetto di
lancio equo VIDI; il nodo con cui parla vive nel repository gemello
[`vidi-node`](https://github.com/vidichain/vidi-node).

È un piccolo strumento da riga di comando verificabile: generazione e custodia
delle chiavi, consultazione del saldo, trasferimenti, blocco/sblocco dello stake e
i tre verbi di governance (proporre, votare, contestare). Ogni transazione viene
costruita, firmata e autoverificata localmente prima che un solo byte raggiunga il
nodo.

---

## 1. Concetti

| termine | significato |
|---|---|
| **file di chiave** | una chiave segreta ML-DSA-87 di 4896 byte su disco, privata del proprietario (`0600` su Unix, una ACL solo utente su Windows) |
| **indirizzo** | `vidi1` + 66 hex = byte di versione `0x01` + primi 32 byte di `sha256(chiave pubblica)`; 33 byte sul filo |
| **tVIDI / atoms** | unità di visualizzazione vs unità base intera: `1 tVIDI = 10^9 atoms`. Tutta l'aritmetica è intera; gli importi vengono analizzati esattamente |
| **nonce** | contatore per account della v0.3. Una tx è valida solo quando `tx.nonce` è uguale al **nonce usato** dell'account (contato da `acct`) |
| **registrato** | se l'account ha mai inviato. La **prima spesa di un account non registrato deve portare la sua chiave pubblica** (il "testimone") |
| **lock / unlock** | transazioni di blocco/sblocco dello stake (senza campo destinatario) |
| **governance** | proporre un cambio di parametro, votare una proposta o inviare prova di equivocazione di vouch. Valida sul filo dal primo giorno, ma il nodo le rifiuta finché non viene fissata l'altezza di attivazione della governance |
| **vouch** | la firma di un validatore sull'intestazione di un blocco (la prova di equivocazione impegna due intestazioni in conflitto + i loro vouch) |

Gli indirizzi non portano checksum, quindi un errore di un carattere non è
rilevabile localmente. `send` ripete il destinatario su stderr prima di toccare la
rete — confrontalo con la fonte da cui hai copiato.

---

## 2. Avvio rapido — dalla chiave alla prima spesa e alla governance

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

I file di chiave sono segreti — non committarli mai (il `.gitignore` esclude
`*.key`).

Connettersi a un nodo fuori dal proprio computer usa TLS appuntato (pinned) sul mainnet — impostate `TN_NODE_PIN` prima di puntare il portafoglio a un nodo remoto (vedi §10).

---

## 3. Comandi

| comando | cosa fa |
|---|---|
| `keygen <key-file>` | genera una chiave (rifiuta di sovrascrivere; irrobustisce il file prima che esistano i byte della chiave) |
| `show <key-file>` | stampa l'indirizzo `vidi1…` e l'impronta della chiave pubblica |
| `balance <key-file> <node>` | punta della catena + saldo / bloccato / nonce usato / registrato, via l'RPC `acct` del nodo |
| `send <key-file> <node> <to> <tVIDI>` | trasferisce a un indirizzo `vidi1…` |
| `lock <key-file> <node> <tVIDI>` | invia una transazione di blocco dello stake |
| `unlock <key-file> <node> <tVIDI>` | invia una transazione di sblocco dello stake |
| `gov-propose <key-file> <node> <param> <bps>` | propone un cambio di parametro di governance (`param` = `vouch-slash-bps` / `challenger-share-bps` / `missed-vouch-penalty-bps`, o id `0`/`1`/`2`) |
| `gov-vote <key-file> <node> <proposal-hex32> <yes\|no>` | vota una proposta aperta (l'id della proposta è l'id della tx di proposta) |
| `gov-challenge <key-file> <node> <evidence.json>` | invia prova di equivocazione di vouch |
| `sign-file <key-file> <file>` | firma ML-DSA-87 separata sui byte del file (base64) |

Grammatica degli argomenti: ogni slot dopo il verbo è **posizionale**; i token a
forma di flag vengono rifiutati rumorosamente invece di finire in uno slot. I verbi
online controllano anche l'**arietà esatta** — gli argomenti in eccesso sono un
errore, mai scartati in silenzio.

`sign-file` stampa `signer_pk_sha256_16=` e `signature_b64=`. È pensato per
manifest di release e artefatti di audit (legge l'intero file in memoria).

---

## 4. Modello di custodia delle chiavi

1. **Seme** dal CSPRNG del sistema operativo (`getrandom`); il seme viene azzerato
   subito dopo l'espansione della chiave, e la chiave segreta viaggia in un buffer
   `Zeroizing` su ogni percorso.
2. **Creazione esclusiva** — `keygen` crea il file con `create_new`; una chiave
   esistente (o un keygen in gara) riceve un rifiuto rumoroso, mai una
   sovrascrittura.
3. **Irrobustisci, poi dimostra** — l'ACL del file vuoto viene irrobustita
   (`icacls` su Windows, `0600` su Unix) e poi controllata attraverso lo stesso
   cancello di permessi che usa ogni comando successivo. Una chiave appena creata
   che non sia privata del proprietario viene eliminata e keygen fallisce; il
   messaggio è onesto se l'eliminazione stessa fallisce.
4. **Solo allora** i byte della chiave toccano il disco (scrittura atomica sul file
   esclusivo).
5. **Ogni caricamento ricontrolla i permessi** (`require_private`) prima di
   analizzare.
6. `show` stampa solo l'indirizzo e un'impronta di 8 byte della chiave pubblica —
   mai materiale della chiave.

`TN_WALLET_PARANOID` (qualsiasi valore) attiva un secondo controllo indipendente:
le transazioni di valore vengono rifirmate e le firme devono coincidere byte per
byte; le transazioni di governance vengono ricostruite e le codifiche devono
coincidere. Qualsiasi divergenza è uscita 3 e nulla viene inviato.

---

## 5. Il flusso di invio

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

- **Semantica del nonce**: un nonce obsoleto verrebbe messo nel pool e poi
  avvelenerebbe il blocco che lo include. Ecco perché un campo `nonce` o
  `registered` mancante o digitato male è un rifiuto fatale invece di un valore
  predefinito.
- **Testimone della prima spesa**: la chiave pubblica accompagna la transazione
  solo finché l'account non è registrato; un account registrato la omette.
- **Le commissioni** vengono lette dalla faccia `status` del nodo; finché la
  tabella delle commissioni della catena non si attiva sono zero. Il portafoglio
  non inventa mai una formula di commissione.

Il pipeline completo — facce RPC, scostamento del nonce, regola del testimone,
preimmagine di firma e la tabella degli esiti di invio — è in
[`docs/TX-FLOW.md`](docs/TX-FLOW.md).

---

## 6. Importi

`tVIDI` è testo decimale, analizzato **esattamente** in atoms mediante aritmetica
intera:

- al massimo 9 cifre frazionarie (`1.000000001` è l'unità più piccola); di più
  viene rifiutato, mai arrotondato;
- la sintassi esponente / float (`1e30`, `NaN`, `inf`, `-1`) viene rifiutata;
- un importo zero viene rifiutato localmente (il nodo lo accetterebbe e brucerebbe
  un nonce);
- qualsiasi cosa oltre l'offerta di atoms `u64` viene rifiutata, mai saturata.

La visualizzazione (`balance`, avvisi) è formattata a due decimali, troncata — solo
una comodità di visualizzazione; le transazioni portano sempre atoms esatti.

---

## 7. Governance

- `gov-propose <param> <bps>`: i nomi dei parametri vengono tradotti negli id di
  filo della catena; un id numerico (`0`/`1`/`2`) passa **senza giudizio** —
  validità e intervallo sono giudizio della catena stessa (tramite il costruttore
  dell'SDK), e un rifiuto viene stampato alla lettera.
- `gov-vote <proposal-hex32> <yes|no>`: esattamente 32 byte di hex; qualsiasi altra
  cosa è un rifiuto locale.
- `gov-challenge <evidence.json>`: il file deve essere un oggetto JSON con
  **esattamente** queste quattro chiavi stringa, ciascuna una faccia canonica
  codificata in hex:

  ```json
  { "header_a": "<hex>", "vouch_a": "<hex>",
    "header_b": "<hex>", "vouch_b": "<hex>" }
  ```

  Chiavi mancanti, chiavi in più, hex errato e facce che non si decodificano
  muoiono tutte localmente, prima di qualsiasi rete o firma.
- Gli argomenti malformati vengono rifiutati **prima del primo RPC**, anche quando
  il nodo è irraggiungibile. Ciò che il nodo decide — altezza di attivazione,
  deposito della proposta, regole delle proposte aperte, il verdetto di
  equivocazione — viene stampato parola per parola, e un rifiuto esce con codice
  diverso da zero.

---

## 8. Codici di uscita

| codice | innesco |
|---|---|
| 0 | successo (implicito — il comando stampa il suo risultato e ritorna); la nota "nessuna risposta acct" di `balance` è un esito in sola lettura con faccia di successo |
| 1 | keygen che rifiuta di sovrascrivere; nessuna risposta `acct` utilizzabile durante la costruzione di una tx; nodo irraggiungibile all'invio; una transazione rifiutata dal nodo |
| 2 | errori di uso / argomenti — comando sconosciuto, arietà errata, un flag in uno slot posizionale, un importo malformato, un indirizzo errato, un parametro di governance sconosciuto, un id di proposta errato, JSON di prova non analizzabile; anche un fallimento di firma che non sia un fallimento di autoverifica, e un fallimento di acquisizione della commissione, e il rifiuto di composizione senza pin su rete solo-TLS (`TN_NODE_PIN` non impostato su una rete non di test) |
| 3 | autoverifica fallita (non spediamo mai una firma che non abbiamo potuto verificare); divergenza nella doppia firma paranoica / ricostruzione |
| 4 | fallimenti della faccia chiave — cancello dei permessi, file di chiave illeggibile, contenuto della chiave non valido, file di chiave non scrivibile, file di input illeggibile, CSPRNG non disponibile |

Le uscite diverse da zero significano ciò che dice questa tabella — un comando
fallito non stampa mai successo. Invocare `--help` (o qualsiasi invocazione non
riconosciuta) stampa la tabella dei comandi su stderr ed esce con 2.

---

## 9. Ambiente

| var | predefinito | significato |
|---|---|---|
| `TN_WALLET_PARANOID` | non impostata | impostala a qualsiasi valore per abilitare i doppi controlli paranoici (rifirmare le tx di valore / ricostruire le tx di governance; qualsiasi divergenza esce con 3, nulla viene inviato) |
| `TN_NODE_TLS` | automatico | trasporto per l'RPC del nodo: non impostato significa TLS su ogni rete non di test e testo in chiaro su `vidi/test`; `1` forza TLS, `0` forza il testo in chiaro (un nodo mainnet rifiuta il testo in chiaro — non esiste alcun fallback silenzioso) |
| `TN_NODE_PIN` | vuoto | impronte dei certificati di cui il portafoglio si fida, separate da virgole — i primi 16 caratteri esadecimali dello SHA-256 sul DER completo del certificato del nodo. Obbligatorio sul mainnet: senza di esso ogni comando online rifiuta di comporre (exit 2) |

## 10. Compatibilità con il nodo

- **Il mainnet è solo TLS, e il portafoglio compone con il pin o non compone affatto.** Un nodo non di test rifiuta dialer RPC in chiaro, e il portafoglio rifiuta di comporre senza pin: senza `TN_NODE_PIN`, ogni comando online esce con 2 e `network vidi/mainnet is TLS-only and TN_NODE_PIN is empty — refusing to dial the node unpinned`. Quel rifiuto è il design fail-closed che funziona, non un errore da aggirare — impostate il pin. Ogni nodo stampa la propria impronta nella sua riga di avvio; il valore è stabile attraverso i riavvii. Per il relay RPC pubblico (`relay.vidichain.com:9211`) il pin è pubblicato nella pagina dei download di vidi-node sotto «Mainnet identity — gossip and RPC pins». La GUI porta la stessa regola — incollate l'impronta nel suo campo pin TLS.
- Superficie delle transazioni: **solo la faccia v0.3** (`TxV03` — trasferimenti,
  `lock`/`unlock` dello stake, governance). I nodi più vecchi rifiutano la faccia
  v0.3 per progetto — fail-closed. La faccia di filo v0.2 è sparita, taglio netto,
  nessuna doppia lettura.
- Il portafoglio parla RPC newline-JSON con il nodo (`acct`, `pool`, `status`,
  `submit`) e limita ogni riga di risposta; una risposta malformata è un errore
  tipizzato, mai un panic.
- Le facce offline (`keygen`, `show`, `sign-file`) non richiedono un nodo.

## 11. Condizioni al contorno e limitazioni note

- L'arietà esatta si applica a ogni verbo: `keygen` e `show` rifiutano gli
  argomenti in eccesso con la faccia d'uso (uscita 2), come i verbi online.
- I nomi di dispositivo riservati di Windows (`con`, `nul`, `com1`, …) vengono
  rifiutati come percorsi di chiave sul codice di uscita della faccia chiave (4) —
  una chiave "scritta" in NUL svanirebbe.
- `sign-file` carica l'intero file in memoria — non pensato per pacchetti da molti
  GB (usa `vidi-models` per quelli).
- `balance` tronca la visualizzazione a due decimali; riporta anche "note: node
  gave no acct answer" ed esce con **0** per un indirizzo per cui il nodo non ha
  risposta — il cancello fatale acct con uscita 1 si applica alla costruzione delle
  transazioni, non alla visualizzazione.
- Lo scostamento del nonce in volo è best-effort: se l'RPC del pool non è
  disponibile, il portafoglio avvisa e invia con il nonce usato nudo (una collisione
  è allora decisione del nodo). Qualsiasi voce di pool non decodificabile è fatale
  per progetto.
- L'irrobustimento delle chiavi su Windows richiede `USERNAME` e un filesystem che
  supporti le ACL; le condivisioni di rete possono rifiutare.
- Il nodo rifiuta le transazioni di governance alla lettera finché non viene
  fissata l'altezza di attivazione della governance — il portafoglio le costruisce
  e le invia comunque.

---

## 12. Struttura e organizzazione del codice

`crates/vidi-wallet/src/main.rs` (un unico file verificabile, ~1600 righe):

| area | ancore | responsabilità |
|---|---|---|
| cancello CLI | `main`, `flag_in_positional`, `usage` | cancello Unicode di `args_os`; posizionali a forma di flag rifiutati; arietà per verbo |
| custodia delle chiavi | `harden_key_acl`, `birth_harden_and_check`, `cmd_keygen`, `cmd_show`, `cmd_sign_file` | CSPRNG, creazione esclusiva, ACL-poi-scrittura, zeroize, cancello dei permessi |
| pipeline tx | `cmd_online`, `acct_state`, `pool_pending`, `submit_tx`, `submit_signed_tx` | nonce/testimone, acquisizione commissione, firma + autoverifica, classificazione dell'esito di invio |
| governance | `cmd_gov`, `gov_param_id`, `parse_proposal_id`, `parse_yes_no`, `parse_evidence_file`, `build_gov_tx` | cancelli di forma locali; i costruttori dell'SDK possiedono ogni giudizio della catena |
| codifica/matematica | `parse_addr33`, `parse_amount`, `fmt_atoms`, `pk_fingerprint` | decodifica dell'indirizzo v0.3, matematica esatta degli atoms, impronte |
| trasporto | `rpc` | RPC newline-JSON limitato; i fallimenti di trasporto degradano in modo tipizzato |

Nota tra workspace: dipende da `tnet-core` del workspace gemello `vidi-node` tramite
un percorso relativo (valido in questo monorepo), e da `vidi-sdk` per i costruttori
di commissioni e governance.

## 13. Test

`cargo test -p vidi-wallet` esegue i pin unitari (importi, indirizzi, cancello di
nascita, parsing della governance), le regressioni di audit (facce acct/pool
ostili, argomenti in eccesso, importi zero), le famiglie di fuzz deterministico
(argomenti CLI, facce del decodificatore) e i pin di rifiuto del nodo finto.

I due test end-to-end inoltre guidano un nodo reale: richiedono il binario
`vidid-genesis` costruito dal repository
[`vidi-node`](https://github.com/vidichain/vidi-node)
(`cargo build -p tnet-node --bin vidid-genesis`), fornito tramite
`VIDID_GENESIS_EXE=<path>`. Senza quella variabile d'ambiente, i due test e2e
falliscono per progetto con istruzioni di build — non sono mai un salto silenzioso.

## 14. Pacchetti di release

`tools/make_release_packages.ps1` (Windows) e
`tools/make_release_packages.sh` (Linux) producono ciascuno un installer da una
build di release semplice:

- `vidi-wallet-<version>-x64.msi` — database di Windows Installer (x64), installa
  in `Program Files\vidi-wallet` tramite una procedura guidata standard.
- `vidi-wallet_<version>-1_amd64.deb` — pacchetto Debian (amd64), installa
  `/usr/bin/vidi-wallet` più la documentazione sotto `/usr/share/doc/vidi-wallet/`.

Ogni installer include un `BUILD-INFO.txt` (commit git, versioni della toolchain)
così ogni download può essere ricondotto all'albero esatto che l'ha costruito. Il
binario del portafoglio è completamente autosufficiente per le sue facce offline
(`keygen`, `show`, `sign-file`); le facce supportate dal nodo (`balance`, `send`,
`lock`, `unlock`, governance) richiedono inoltre un nodo almeno v0.3 da
[`vidi-node`](../vidi-node/), che deliberatamente non è incluso.

I token del testnet non hanno valore.

## Licenza

Apache-2.0 — vedi [`LICENSE`](LICENSE).

**Se usi questo codice**, Apache-2.0 ti consente di usarlo, modificarlo e
ridistribuirlo — anche in prodotti closed-source e commerciali — senza pubblicare
le tue modifiche. In cambio, mantieni visibile l'attribuzione: distribuisci il
[`LICENSE`](LICENSE) insieme al codice, conserva gli avvisi di copyright/SPDX nei
file sorgente e contrassegna i file che hai modificato. Non devi accreditare VIDI
nell'interfaccia o nel marketing del tuo prodotto; l'obbligo si applica al codice
distribuito. Non puoi usare il nome o il logo VIDI come se il tuo prodotto fosse
ufficiale.
