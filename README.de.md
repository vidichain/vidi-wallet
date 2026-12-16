# vidi-wallet — Post-Quanten-Wallet für VIDI

**Sprachen:** [English](README.md) · [العربية](README.ar.md) · [Deutsch](README.de.md) · [Ελληνικά](README.el.md) · [Español](README.es.md) · [Français](README.fr.md) · [עברית](README.he.md) · [Hrvatski](README.hr.md) · [Bahasa Indonesia](README.id.md) · [Italiano](README.it.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Português](README.pt.md) · [Română](README.ro.md) · [Русский](README.ru.md) · [Slovenčina](README.sk.md) · [Svenska](README.sv.md) · [Türkçe](README.tr.md) · [简体中文](README.zh.md)

> Übersetzungsbasis: abgeglichen mit [README.md](README.md) am 2026-12-17; der englische Originaltext ist maßgeblich.

**Halten und bewegen Sie VIDI mit ML-DSA-87-Schlüsseln (FIPS 204)** — nirgendwo
im Stack gibt es ECDSA. Dies ist die Wallet-Anwendung des Fair-Launch-Projekts
VIDI; der Knoten, mit dem sie spricht, liegt im Schwester-Repository
[`vidi-node`](https://github.com/vidichain/vidi-node).

Es ist ein kleines, auditierbares Kommandozeilen-Werkzeug: Schlüsselerzeugung und
-verwahrung, Kontostandsabfrage, Transfers, Stake-Lock/Unlock und die drei
Governance-Verben (Vorschlagen, Abstimmen, Anfechten). Jede Transaktion wird
lokal gebaut, signiert und selbst verifiziert, bevor ein einziges Byte den
Knoten erreicht.

---

## 1. Konzepte

| Begriff | Bedeutung |
|---|---|
| **Schlüsseldatei** | ein 4896-Byte-ML-DSA-87-Geheimschlüssel auf der Platte, eigentümerprivat (`0600` unter Unix, eine nur dem Benutzer zugängliche ACL unter Windows) |
| **Adresse** | `vidi1` + 66 Hex = Versionsbyte `0x01` + erste 32 Bytes von `sha256(public key)`; 33 Bytes auf der Leitung |
| **tVIDI / atoms** | Anzeigeeinheit vs. ganzzahlige Basiseinheit: `1 tVIDI = 10^9 atoms`. Alle Arithmetik ist ganzzahlig; Beträge werden exakt geparst |
| **nonce** | v0.3-Zähler pro Konto. Eine Tx ist nur gültig, wenn `tx.nonce` gleich der **verbrauchten Nonce** des Kontos ist (gezählt aus `acct`) |
| **registriert** | ob das Konto jemals gesendet hat. Die **erste Ausgabe** eines unregistrierten Kontos muss seinen öffentlichen Schlüssel tragen (den „Witness") |
| **lock / unlock** | Stake-Lock-/Stake-Unlock-Transaktionen (kein Empfängerfeld) |
| **Governance** | eine Parameteränderung vorschlagen, über einen Vorschlag abstimmen oder Vouch-Equivocation-Evidenz einreichen. Wire-gültig ab Tag eins, aber der Knoten lehnt sie ab, bis die Governance-Aktivierungshöhe gesetzt ist |
| **vouch** | die Signatur eines Validators über einen Block-Header (die Equivocation-Evidenz committet zwei widersprüchliche Header + ihre Vouches) |

Adressen tragen keine Prüfsumme, daher ist ein Tippfehler von einem Zeichen
lokal nicht erkennbar. `send` gibt den Empfänger vor dem Netzwerkzugriff auf
stderr aus — vergleichen Sie ihn mit der Quelle, aus der Sie kopiert haben.

---

## 2. Schnellstart — vom Schlüssel zur ersten Ausgabe zur Governance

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

Schlüsseldateien sind Geheimnisse — committen Sie sie niemals (die `.gitignore`
schließt `*.key` aus).

Verbindungen zu einem Knoten außerhalb Ihres Rechners fahren auf dem Mainnet mit gepinntem TLS — setzen Sie `TN_NODE_PIN`, bevor Sie die Wallet auf einen Remote-Knoten richten (siehe §10).

---

## 3. Befehle

| Befehl | was er tut |
|---|---|
| `keygen <key-file>` | einen Schlüssel erzeugen (weigert sich zu überschreiben; härtet die Datei, bevor die Schlüsselbytes existieren) |
| `show <key-file>` | die `vidi1…`-Adresse und den Public-Key-Fingerprint ausgeben |
| `balance <key-file> <node>` | Chain-Tip + Guthaben / gesperrt / verbrauchte Nonce / registriert, über das `acct`-RPC des Knotens |
| `send <key-file> <node> <to> <tVIDI>` | Transfer an eine `vidi1…`-Adresse |
| `lock <key-file> <node> <tVIDI>` | eine Stake-Lock-Transaktion einreichen |
| `unlock <key-file> <node> <tVIDI>` | eine Stake-Unlock-Transaktion einreichen |
| `gov-propose <key-file> <node> <param> <bps>` | eine Governance-Parameteränderung vorschlagen (`param` = `vouch-slash-bps` / `challenger-share-bps` / `missed-vouch-penalty-bps`, oder ID `0`/`1`/`2`) |
| `gov-vote <key-file> <node> <proposal-hex32> <yes\|no>` | über einen offenen Vorschlag abstimmen (die Vorschlags-ID ist die ID der Propose-Tx) |
| `gov-challenge <key-file> <node> <evidence.json>` | Vouch-Equivocation-Evidenz einreichen |
| `sign-file <key-file> <file>` | abgelöste ML-DSA-87-Signatur über die Bytes der Datei (base64) |

Argumentgrammatik: Jeder Slot nach dem Verb ist **positional**; flag-förmige
Tokens werden lautstark abgelehnt, statt in einem Slot zu landen. Die
Online-Verben prüfen außerdem die **exakte Stelligkeit** — überzählige Argumente
sind ein Fehler, werden niemals stillschweigend verworfen.

`sign-file` gibt `signer_pk_sha256_16=` und `signature_b64=` aus. Es ist für
Release-Manifeste und Audit-Artefakte gedacht (es liest die ganze Datei in den
Speicher).

---

## 4. Schlüsselverwahrungsmodell

1. **Seed** aus dem OS-CSPRNG (`getrandom`); der Seed wird direkt nach der
   Schlüsselexpansion genullt, und der Geheimschlüssel fährt auf jedem Pfad in
   einem `Zeroizing`-Puffer.
2. **Exklusives Erzeugen** — `keygen` erzeugt die Datei mit `create_new`; ein
   vorhandener Schlüssel (oder ein konkurrierender keygen) erhält eine laute
   Ablehnung, niemals ein Überschreiben.
3. **Härten, dann beweisen** — die ACL der leeren Datei wird gehärtet (Windows
   `icacls`, Unix `0600`) und dann durch dasselbe Berechtigungs-Gate geprüft, das
   jeder spätere Befehl nutzt. Ein frischer Schlüssel, der nicht eigentümerprivat
   ist, wird gelöscht und keygen scheitert; die Meldung ist ehrlich, wenn die
   Löschung selbst scheitert.
4. **Erst dann** berühren Schlüsselbytes die Platte (atomares Schreiben in die
   exklusive Datei).
5. **Jedes Laden prüft die Berechtigungen erneut** (`require_private`) vor dem
   Parsen.
6. `show` gibt nur die Adresse und einen 8-Byte-Fingerprint des öffentlichen
   Schlüssels aus — niemals Schlüsselmaterial.

`TN_WALLET_PARANOID` (jeder Wert) aktiviert eine zweite, unabhängige Prüfung:
Werttransaktionen werden erneut signiert und die Signaturen müssen Byte für Byte
übereinstimmen; Governance-Transaktionen werden neu gebaut und die Encodings
müssen übereinstimmen. Jede Abweichung ist Exit 3 und nichts wird eingereicht.

---

## 5. Die Sende-Pipeline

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

Anmerkungen:

- **Nonce-Semantik**: Eine veraltete Nonce würde gepoolt und dann den Block
  vergiften, der sie enthält. Deshalb ist ein fehlendes/falsch getipptes
  `nonce`- oder `registered`-Feld eine fatale Ablehnung statt eines Standards.
- **First-Spend-Witness**: Der öffentliche Schlüssel fährt nur mit der
  Transaktion, solange das Konto unregistriert ist; ein registriertes Konto
  lässt ihn weg.
- **Gebühren** werden vom `status`-Face des Knotens gelesen; bis die
  Gebührentabelle der Chain aktiviert wird, sind sie null. Die Wallet erfindet
  niemals eine Gebührenformel.

Die vollständige Pipeline — RPC-Faces, Nonce-Offset, Witness-Regel,
Signatur-Präimage und die Submit-Ergebnistabelle — steht in
[`docs/TX-FLOW.md`](docs/TX-FLOW.md).

---

## 6. Beträge

`tVIDI` ist Dezimaltext, **exakt** durch Ganzzahlarithmetik in Atoms geparst:

- höchstens 9 Nachkommastellen (`1.000000001` ist die kleinste Einheit); mehr
  wird abgelehnt, niemals gerundet;
- Exponent-/Float-Syntax (`1e30`, `NaN`, `inf`, `-1`) wird abgelehnt;
- ein Betrag von null wird lokal abgelehnt (der Knoten würde ihn akzeptieren und
  eine Nonce verbrennen);
- alles jenseits des `u64`-Atomangebots wird abgelehnt, niemals gesättigt.

Die Anzeige (`balance`, Warnungen) wird auf zwei Nachkommastellen formatiert,
abgeschnitten — nur eine Anzeigekonvenienz; Transaktionen tragen immer exakte
Atoms.

---

## 7. Governance

- `gov-propose <param> <bps>`: Parameternamen werden in die Wire-IDs der Chain
  übersetzt; eine numerische ID (`0`/`1`/`2`) geht **unbeurteilt** durch —
  Gültigkeit und Bereich sind das eigene Urteil der Chain (über den SDK-Builder),
  und eine Ablehnung wird wortwörtlich ausgegeben.
- `gov-vote <proposal-hex32> <yes|no>`: exakt 32 Bytes Hex; alles andere ist eine
  lokale Ablehnung.
- `gov-challenge <evidence.json>`: Die Datei muss ein JSON-Objekt mit **genau**
  diesen vier String-Schlüsseln sein, jeder ein hex-kodiertes kanonisches Face:

  ```json
  { "header_a": "<hex>", "vouch_a": "<hex>",
    "header_b": "<hex>", "vouch_b": "<hex>" }
  ```

  Fehlende Schlüssel, zusätzliche Schlüssel, schlechtes Hex und Faces, die nicht
  dekodieren, sterben alle lokal, vor jedem Netzwerk oder Signieren.
- Fehlerhafte Argumente werden **vor dem ersten RPC** abgelehnt, selbst wenn der
  Knoten unerreichbar ist. Was der Knoten entscheidet — Aktivierungshöhe,
  Vorschlagseinlage, Regeln für offene Vorschläge, das Equivocation-Urteil —,
  wird Wort für Wort ausgegeben, und eine Ablehnung endet mit einem
  Nicht-Null-Exit.

---

## 8. Exit-Codes

| Code | Auslöser |
|---|---|
| 0 | Erfolg (implizit — der Befehl gibt sein Ergebnis aus und kehrt zurück); der „no acct answer"-Hinweis von `balance` ist ein Erfolgs-Face-Read-only-Ergebnis |
| 1 | keygen weigert sich zu überschreiben; keine brauchbare `acct`-Antwort beim Bauen einer Tx; Knoten beim Submit unerreichbar; eine vom Knoten abgelehnte Transaktion |
| 2 | Usage-/Argumentfehler — unbekannter Befehl, falsche Stelligkeit, ein Flag in einem positionalen Slot, ein fehlerhafter Betrag, eine schlechte Adresse, ein unbekannter Governance-Parameter, eine schlechte Vorschlags-ID, nicht parsierbares Evidenz-JSON; außerdem ein Signaturfehler, der kein Self-Verify-Fehler ist, und ein Fehler bei der Gebührenaufnahme sowie die TLS-only-Verweigerung eines ungepinnten Verbindungsaufbaus (`TN_NODE_PIN` in einem Nicht-Testnetzwerk nicht gesetzt) |
| 3 | Self-Verify fehlgeschlagen (niemals eine Signatur ausliefern, die wir nicht verifizieren konnten); paranoid-Doppelsignatur-/Rebuild-Mismatch |
| 4 | Key-Face-Fehler — Berechtigungs-Gate, unlesbare Schlüsseldatei, ungültiger Schlüsselinhalt, nicht schreibbare Schlüsseldatei, unlesbare Eingabedatei, CSPRNG nicht verfügbar |

Nicht-Null-Exits bedeuten das, was diese Tabelle sagt — ein fehlgeschlagener
Befehl gibt niemals Erfolg aus. Der Aufruf von `--help` (oder eine beliebige
nicht erkannte Invokation) gibt die Befehlstabelle auf stderr aus und beendet
mit 2.

---

## 9. Umgebung

| Var | Standard | Bedeutung |
|---|---|---|
| `TN_WALLET_PARANOID` | nicht gesetzt | auf jeden Wert setzen, um paranoide Doppelprüfungen zu aktivieren (Wert-Txs neu signieren / Governance-Txs neu bauen; jede Abweichung beendet mit Exit 3, nichts eingereicht) |
| `TN_NODE_TLS` | automatisch | Transport für den Knoten-RPC: nicht gesetzt bedeutet TLS auf jedem Nicht-Testnetzwerk und Klartext auf `vidi/test`; `1` erzwingt TLS, `0` erzwingt Klartext (ein Mainnet-Knoten lehnt Klartext ab — kein stiller Fallback existiert) |
| `TN_NODE_PIN` | leer | kommaseparierte Zertifikats-Fingerprints, denen die Wallet vertraut — die ersten 16 Hexzeichen des SHA-256 über den vollständigen DER des Knotenzertifikats. Auf dem Mainnet obligatorisch: ohne ihn verweigert jeder Online-Befehl den Verbindungsaufbau (Exit 2) |

## 10. Knotenkompatibilität

- **Das Mainnet ist TLS-only, und die Wallet wählt gepinnt oder gar nicht.** Ein Nicht-Testknoten lehnt Klartext-RPC-Dialer ab, und die Wallet verweigert den Aufbau ohne Pin: ohne `TN_NODE_PIN` beendet sich jeder Online-Befehl mit Exit 2 und der Meldung `network vidi/mainnet is TLS-only and TN_NODE_PIN is empty — refusing to dial the node unpinned`. Diese Verweigerung ist das Fail-closed-Design bei der Arbeit, kein zu umgehender Fehler — setzen Sie den Pin. Jeder Knoten druckt seinen eigenen Fingerprint auf seiner Startzeile; der Wert ist über Neustarts hinweg stabil. Für das öffentliche RPC-Relay (`relay.vidichain.com:9211`) ist der Pin auf der vidi-node-Downloadseite unter „Mainnet identity — gossip and RPC pins“ veröffentlicht. Die GUI trägt dieselbe Regel — fügen Sie den Fingerprint in ihr TLS-Pin-Feld ein.
- Transaktionsfläche: **nur das v0.3-Face** (`TxV03` — Transfers, Stake-
  `lock`/`unlock`, Governance). Ältere Knoten lehnen das v0.3-Face
  konstruktionsbedingt ab — fail-closed. Das v0.2-Wire-Face ist weg, harter
  Schnitt, kein Dual-Read.
- Die Wallet spricht Newline-JSON-RPC mit dem Knoten (`acct`, `pool`, `status`,
  `submit`) und begrenzt jede Antwortzeile; eine fehlerhafte Antwort ist ein
  typisierter Fehler, niemals ein Panic.
- Die Offline-Faces (`keygen`, `show`, `sign-file`) brauchen keinen Knoten.

## 11. Randbedingungen und bekannte Einschränkungen

- Die exakte Stelligkeit gilt für jedes Verb: `keygen` und `show` lehnen
  überzählige Argumente mit dem Usage-Face ab (Exit 2), wie die Online-Verben.
- Windows-reservierte Gerätenamen (`con`, `nul`, `com1`, …) werden als
  Schlüsselpfade auf dem Key-Face-Exitcode (4) abgelehnt — ein in NUL
  „geschriebener" Schlüssel würde verschwinden.
- `sign-file` lädt die ganze Datei in den Speicher — nicht für Multi-GB-Pakete
  gedacht (verwenden Sie `vidi-models` dafür).
- `balance` schneidet die Anzeige auf zwei Nachkommastellen ab; es meldet auch
  „note: node gave no acct answer" und endet mit **0** für eine Adresse, für die
  der Knoten keine Antwort hat — das fatale Exit-1-acct-Gate gilt für den
  Transaktionsaufbau, nicht für die Anzeige.
- Der In-Flight-Nonce-Offset ist Best-Effort: Wenn das Pool-RPC nicht verfügbar
  ist, warnt die Wallet und reicht mit der bloßen verbrauchten Nonce ein (eine
  Kollision ist dann die Entscheidung des Knotens). Jeder nicht dekodierbare
  Pool-Eintrag ist konstruktionsbedingt fatal.
- Windows-Schlüsselhärtung braucht `USERNAME` und ein Dateisystem, das ACLs
  unterstützt; Netzwerkfreigaben können sich weigern.
- Governance-Transaktionen werden vom Knoten wortwörtlich abgelehnt, bis die
  Governance-Aktivierungshöhe gesetzt ist — die Wallet baut und reicht sie
  trotzdem alle ein.

---

## 12. Layout und wie der Code organisiert ist

`crates/vidi-wallet/src/main.rs` (eine auditierbare Datei, ~1600 Zeilen):

| Bereich | Anker | Verantwortung |
|---|---|---|
| CLI-Gate | `main`, `flag_in_positional`, `usage` | `args_os`-Unicode-Gate; flag-förmige Positionals abgelehnt; Stelligkeit pro Verb |
| Schlüsselverwahrung | `harden_key_acl`, `birth_harden_and_check`, `cmd_keygen`, `cmd_show`, `cmd_sign_file` | CSPRNG, exklusives Erzeugen, ACL-dann-Schreiben, Zeroize, Berechtigungs-Gate |
| Tx-Pipeline | `cmd_online`, `acct_state`, `pool_pending`, `submit_tx`, `submit_signed_tx` | Nonce/Witness, Gebührenaufnahme, Signieren + Self-Verify, Klassifikation des Submit-Ergebnisses |
| Governance | `cmd_gov`, `gov_param_id`, `parse_proposal_id`, `parse_yes_no`, `parse_evidence_file`, `build_gov_tx` | lokale Form-Gates; SDK-Builder besitzen jedes Chain-Urteil |
| Kodierung/Mathematik | `parse_addr33`, `parse_amount`, `fmt_atoms`, `pk_fingerprint` | v0.3-Adressdekodierung, exakte Atom-Mathematik, Fingerprints |
| Transport | `rpc` | begrenztes Newline-JSON-RPC; Transportfehler degradieren typisiert |

Workspace-übergreifende Anmerkung: hängt von `tnet-core` aus dem
Schwester-`vidi-node`-Workspace über einen relativen Pfad ab (gültig innerhalb
dieses Monorepos) und von `vidi-sdk` für die Gebühren- und Governance-Builder.

## 13. Tests

`cargo test -p vidi-wallet` führt die Unit-Pins (Beträge, Adressen, Birth-Gate,
Governance-Parsing), die Audit-Regressionen (feindliche acct/pool-Faces,
überzählige Args, Nullbeträge), die deterministischen Fuzz-Familien (CLI-Args,
Decoder-Faces) und die Fake-Node-Ablehnungs-Pins aus.

Die beiden End-to-End-Tests treiben zusätzlich einen echten Knoten: Sie
benötigen die `vidid-genesis`-Binärdatei, gebaut aus dem
[`vidi-node`](https://github.com/vidichain/vidi-node)-Repository
(`cargo build -p tnet-node --bin vidid-genesis`), bereitgestellt über
`VIDID_GENESIS_EXE=<path>`. Ohne diese Umgebungsvariable scheitern die beiden
e2e-Tests konstruktionsbedingt mit Bauanweisungen — sie sind niemals ein stiller
Skip.

## 14. Release-Pakete

`tools/make_release_packages.ps1` (Windows) und
`tools/make_release_packages.sh` (Linux) erzeugen jeweils einen Installer aus
einem einfachen Release-Build:

- `vidi-wallet-<version>-x64.msi` — Windows Installer-Datenbank (x64),
  installiert nach `Program Files\vidi-wallet` über einen Standard-Assistenten.
- `vidi-wallet_<version>-1_amd64.deb` — Debian-Paket (amd64), installiert
  `/usr/bin/vidi-wallet` plus Dokumentation unter `/usr/share/doc/vidi-wallet/`.

Jeder Installer liefert eine `BUILD-INFO.txt` (Git-Commit,
Toolchain-Versionen) aus, sodass jeder Download auf den exakten Baum
zurückverfolgt werden kann, der ihn gebaut hat. Die Wallet-Binärdatei ist für
ihre Offline-Faces (`keygen`, `show`, `sign-file`) vollständig eigenständig; die
knotengestützten Faces (`balance`, `send`, `lock`, `unlock`, Governance) brauchen
zusätzlich einen Knoten mindestens v0.3 aus [`vidi-node`](../vidi-node/), der
bewusst nicht mitgeliefert wird.

Testnet-Token haben keinen Wert.

## Lizenz

Apache-2.0 — siehe [`LICENSE`](LICENSE).

**Wenn Sie diesen Code verwenden**, erlaubt Ihnen Apache-2.0, ihn zu nutzen, zu
ändern und weiterzuverbreiten — auch in Closed-Source- und kommerziellen
Produkten —, ohne Ihre eigenen Änderungen zu veröffentlichen. Im Gegenzug halten
Sie die Attribution sichtbar: Liefern Sie die [`LICENSE`](LICENSE) zusammen mit
dem Code aus, behalten Sie die Copyright-/SPDX-Hinweise in den Quelldateien bei
und markieren Sie geänderte Dateien. Sie müssen VIDI nicht in Ihrer Produkt-UI
oder Ihrem Marketing nennen; die Verpflichtung haftet am verteilten Code. Sie
dürfen den Namen oder das Logo von VIDI nicht so verwenden, als wäre Ihr Produkt
offiziell.
