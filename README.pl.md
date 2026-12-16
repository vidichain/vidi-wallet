# vidi-wallet — portfel postkwantowy dla VIDI

**Języki:** [English](README.md) · [العربية](README.ar.md) · [Deutsch](README.de.md) · [Ελληνικά](README.el.md) · [Español](README.es.md) · [Français](README.fr.md) · [עברית](README.he.md) · [Hrvatski](README.hr.md) · [Bahasa Indonesia](README.id.md) · [Italiano](README.it.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Português](README.pt.md) · [Română](README.ro.md) · [Русский](README.ru.md) · [Slovenčina](README.sk.md) · [Svenska](README.sv.md) · [Türkçe](README.tr.md) · [简体中文](README.zh.md)

> Podstawa tłumaczenia: zsynchronizowane z [README.md](README.md) w dniu 2026-12-17; kanoniczna wersja angielska jest rozstrzygająca.

**Przechowuj i przenoś VIDI za pomocą kluczy ML-DSA-87 (FIPS 204)** — nigdzie w
stosie nie ma ECDSA. To aplikacja portfela projektu fair launch VIDI; węzeł, z
którym rozmawia, znajduje się w siostrzanym repozytorium
[`vidi-node`](https://github.com/vidichain/vidi-node).

To małe, audytowalne narzędzie wiersza poleceń: generowanie i przechowywanie
kluczy, sprawdzanie salda, przelewy, blokowanie/odblokowywanie stawki oraz trzy
czasowniki zarządzania (zaproponuj, zagłosuj, zakwestionuj). Każda transakcja
jest budowana, podpisywana i samoweryfikowana lokalnie, zanim choćby jeden bajt
dotrze do węzła.

---

## 1. Pojęcia

| termin | znaczenie |
|---|---|
| **plik klucza** | 4896-bajtowy klucz tajny ML-DSA-87 na dysku, prywatny dla właściciela (`0600` w Unixie, ACL tylko dla użytkownika w Windows) |
| **adres** | `vidi1` + 66 hex = bajt wersji `0x01` + pierwsze 32 bajty `sha256(public key)`; 33 bajty w transmisji |
| **tVIDI / atoms** | jednostka wyświetlania vs. całkowita jednostka bazowa: `1 tVIDI = 10^9 atoms`. Cała arytmetyka jest całkowita; kwoty są parsowane dokładnie |
| **nonce** | licznik v0.3 na konto. Tx jest ważny tylko wtedy, gdy `tx.nonce` równa się **zużytemu nonce'owi** konta (liczonemu z `acct`) |
| **zarejestrowany** | czy konto kiedykolwiek wysłało. **Pierwsze wydanie** niezarejestrowanego konta musi nieść jego klucz publiczny („witness") |
| **lock / unlock** | transakcje stake-lock / stake-unlock (bez pola odbiorcy) |
| **zarządzanie** | zaproponowanie zmiany parametru, głosowanie nad propozycją lub zgłoszenie dowodu vouch-equivocation. Ważne na poziomie wire od pierwszego dnia, ale węzeł je odrzuca, dopóki nie zostanie ustawiona wysokość aktywacji zarządzania |
| **vouch** | podpis walidatora nad nagłówkiem bloku (dowód equivocation obejmuje dwa sprzeczne nagłówki + ich vouche) |

Adresy nie niosą sumy kontrolnej, więc literówka jednego znaku nie jest wykrywalna
lokalnie. `send` echo wysyła odbiorcę na stderr, zanim dotknie sieci — należy go
porównać ze źródłem, z którego został skopiowany.

---

## 2. Szybki start — od klucza do pierwszego wydania do zarządzania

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

Pliki kluczy to tajemnice — nigdy ich nie commitować (`.gitignore` wyklucza
`*.key`).

Łączenie się z węzłem poza własną maszyną na mainnecie jeździ na przypiętym TLS — ustaw `TN_NODE_PIN`, zanim skierujesz portfel na zdalny węzeł (zob. §10).

---

## 3. Polecenia

| polecenie | co robi |
|---|---|
| `keygen <key-file>` | generuje klucz (odmawia nadpisania; utwardza plik, zanim powstaną bajty klucza) |
| `show <key-file>` | wypisuje adres `vidi1…` i odcisk klucza publicznego |
| `balance <key-file> <node>` | tip łańcucha + saldo / zablokowane / zużyty nonce / zarejestrowany, przez RPC `acct` węzła |
| `send <key-file> <node> <to> <tVIDI>` | przelew na adres `vidi1…` |
| `lock <key-file> <node> <tVIDI>` | zgłasza transakcję stake-lock |
| `unlock <key-file> <node> <tVIDI>` | zgłasza transakcję stake-unlock |
| `gov-propose <key-file> <node> <param> <bps>` | proponuje zmianę parametru zarządzania (`param` = `vouch-slash-bps` / `challenger-share-bps` / `missed-vouch-penalty-bps`, lub id `0`/`1`/`2`) |
| `gov-vote <key-file> <node> <proposal-hex32> <yes\|no>` | głosuje nad otwartą propozycją (id propozycji to id tx propose) |
| `gov-challenge <key-file> <node> <evidence.json>` | zgłasza dowód vouch-equivocation |
| `sign-file <key-file> <file>` | odłączony podpis ML-DSA-87 nad bajtami pliku (base64) |

Gramatyka argumentów: każde miejsce po czasowniku jest **pozycyjne**; tokeny w
kształcie flagi są głośno odrzucane, zamiast trafiać do miejsca. Czasowniki
online sprawdzają także **dokładną liczbę argumentów** — nadmiarowe argumenty są
błędem, nigdy nie są po cichu odrzucane.

`sign-file` wypisuje `signer_pk_sha256_16=` i `signature_b64=`. Jest
przeznaczony do manifestów wydania i artefaktów audytu (wczytuje cały plik do
pamięci).

---

## 4. Model przechowywania kluczy

1. **Seed** z CSPRNG systemu (`getrandom`); seed jest zerowany zaraz po
   ekspansji klucza, a klucz tajny jedzie w buforze `Zeroizing` na każdej
   ścieżce.
2. **Wyłączne tworzenie** — `keygen` tworzy plik przez `create_new`; istniejący
   klucz (lub konkurujący keygen) otrzymuje głośną odmowę, nigdy nadpisanie.
3. **Utwardź, potem udowodnij** — ACL pustego pliku jest utwardzany (Windows
   `icacls`, Unix `0600`), a następnie sprawdzany przez tę samą bramkę
   uprawnień, której używa każde późniejsze polecenie. Świeży klucz, który nie
   jest prywatny dla właściciela, jest usuwany i keygen kończy się
   niepowodzeniem; komunikat jest uczciwy, jeśli samo usunięcie się nie powiedzie.
4. **Dopiero wtedy** bajty klucza dotykają dysku (atomowy zapis do wyłącznego
   pliku).
5. **Każde wczytanie ponownie sprawdza uprawnienia** (`require_private`) przed
   parsowaniem.
6. `show` wypisuje tylko adres i 8-bajtowy odcisk klucza publicznego — nigdy
   materiał klucza.

`TN_WALLET_PARANOID` (dowolna wartość) włącza drugą, niezależną kontrolę:
transakcje wartości są ponownie podpisywane i podpisy muszą się zgadzać bajt po
bajcie; transakcje zarządzania są odbudowywane i kodowania muszą się zgadzać.
Każde odstępstwo to exit 3 i nic nie jest zgłaszane.

---

## 5. Przebieg wysyłania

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

Uwagi:

- **Semantyka nonce**: przestarzały nonce zostałby wpoolowany, a następnie
  zatruł blok, który go zawiera. Dlatego brakujące/błędnie wpisane pole `nonce`
  lub `registered` jest fatalną odmową, a nie wartością domyślną.
- **First-spend witness**: klucz publiczny jedzie z transakcją tylko dopóki
  konto jest niezarejestrowane; zarejestrowane konto go pomija.
- **Opłaty** są czytane z fejsu `status` węzła; dopóki tabela opłat łańcucha się
  nie aktywuje, są zerowe. Portfel nigdy nie wymyśla formuły opłaty.

Pełny pipeline — fejsy RPC, offset nonce, reguła witness, preimage podpisywania
i tabela wyników submit — znajduje się w
[`docs/TX-FLOW.md`](docs/TX-FLOW.md).

---

## 6. Kwoty

`tVIDI` to tekst dziesiętny, parsowany **dokładnie** do atoms przez arytmetykę
całkowitą:

- najwyżej 9 cyfr po przecinku (`1.000000001` to najmniejsza jednostka); więcej
  jest odrzucane, nigdy zaokrąglane;
- składnia wykładnicza / float (`1e30`, `NaN`, `inf`, `-1`) jest odrzucana;
- kwota zerowa jest odrzucana lokalnie (węzeł by ją przyjął i spalił nonce);
- wszystko powyżej podaży atomów `u64` jest odrzucane, nigdy nasycane.

Wyświetlanie (`balance`, ostrzeżenia) jest formatowane do dwóch miejsc po
przecinku, obcinane — tylko wygoda wyświetlania; transakcje zawsze niosą
dokładne atomy.

---

## 7. Zarządzanie

- `gov-propose <param> <bps>`: nazwy parametrów są tłumaczone na id wire
  łańcucha; numeryczne id (`0`/`1`/`2`) przechodzi **nieocenione** — ważność i
  zakres to własny osąd łańcucha (przez builder SDK), a odmowa jest wypisywana
  dosłownie.
- `gov-vote <proposal-hex32> <yes|no>`: dokładnie 32 bajty hex; wszystko inne to
  lokalna odmowa.
- `gov-challenge <evidence.json>`: plik musi być obiektem JSON z **dokładnie**
  tymi czterema kluczami tekstowymi, każdy jako szesnastkowo zakodowany
  kanoniczny fejs:

  ```json
  { "header_a": "<hex>", "vouch_a": "<hex>",
    "header_b": "<hex>", "vouch_b": "<hex>" }
  ```

  Brakujące klucze, dodatkowe klucze, zły hex i fejsy, które się nie dekodują,
  giną lokalnie, przed jakąkolwiek siecią lub podpisywaniem.
- Zniekształcone argumenty są odrzucane **przed pierwszym RPC**, nawet gdy węzeł
  jest nieosiągalny. To, co decyduje węzeł — wysokość aktywacji, depozyt
  propozycji, reguły otwartych propozycji, werdykt equivocation — jest
  wypisywane słowo w słowo, a odmowa kończy się kodem niezerowym.

---

## 8. Kody wyjścia

| kod | wyzwalacz |
|---|---|
| 0 | sukces (domniemany — polecenie wypisuje wynik i wraca); notatka „no acct answer" w `balance` to wynik tylko do odczytu na fejsie sukcesu |
| 1 | keygen odmawia nadpisania; brak użytecznej odpowiedzi `acct` przy budowaniu tx; węzeł nieosiągalny przy submit; transakcja odrzucona przez węzeł |
| 2 | błędy usage/argumentów — nieznane polecenie, zła liczba argumentów, flaga w miejscu pozycyjnym, zniekształcona kwota, zły adres, nieznany parametr zarządzania, złe id propozycji, nieparsowalny JSON dowodu; także błąd podpisywania, który nie jest błędem self-verify, oraz błąd pobrania opłaty, oraz odmowę połączenia bez pinu w sieci tylko-TLS (`TN_NODE_PIN` nieustawione w sieci nie-testowej) |
| 3 | self-verify nie powiodło się (nigdy nie dostarczać podpisu, którego nie mogliśmy zweryfikować); niezgodność paranoicznego podwójnego podpisu / odbudowy |
| 4 | błędy fejsu klucza — bramka uprawnień, nieczytelny plik klucza, nieprawidłowa zawartość klucza, niezapisywalny plik klucza, nieczytelny plik wejściowy, CSPRNG niedostępny |

Niezerowe kody wyjścia znaczą to, co mówi ta tabela — nieudane polecenie nigdy
nie wypisuje sukcesu. Wywołanie `--help` (lub dowolne nierozpoznane wywołanie)
wypisuje tabelę poleceń na stderr i kończy z kodem 2.

---

## 9. Środowisko

| zmienna | domyślnie | znaczenie |
|---|---|---|
| `TN_WALLET_PARANOID` | nieustawiona | ustaw na dowolną wartość, aby włączyć paranoiczne podwójne kontrole (ponowne podpisywanie tx wartości / odbudowa tx zarządzania; każde odstępstwo kończy exit 3, nic nie zgłoszone) |
| `TN_NODE_TLS` | automatyczny | transport dla RPC węzła: nieustawione oznacza TLS w każdej sieci nie-testowej i plaintext w `vidi/test`; `1` wymusza TLS, `0` wymusza plaintext (węzeł mainnetu odrzuca plaintext — nie istnieje cicha prewersja) |
| `TN_NODE_PIN` | pusty | odciski certyfikatów, którym portfel ufa, rozdzielone przecinkami — pierwsze 16 znaków szesnastkowych SHA-256 nad pełnym DER-em certyfikatu węzła. Obowiązkowe na mainnecie: bez niego każde polecenie online odmawia połączenia (exit 2) |

## 10. Zgodność z węzłem

- **Mainnet jest tylko-TLS, a portfel dzwoni z pinem albo wcale.** Węzeł nie-testowy odrzuca dialery RPC w plaintext, a portfel odmawia dzwonienia bez pinu: bez `TN_NODE_PIN` każde polecenie online kończy kodem 2 i komunikatem `network vidi/mainnet is TLS-only and TN_NODE_PIN is empty — refusing to dial the node unpinned`. Ta odmowa to działający projekt fail-closed, a nie błąd do obejścia — ustaw pin. Każdy węzeł wypisuje własny odcisk w swoim wierszu startowym; wartość jest stabilna między restartami. Dla publicznego przekaźnika RPC (`relay.vidichain.com:9211`) pin jest opublikowany na stronie pobierania vidi-node pod «Mainnet identity — gossip and RPC pins». GUI niesie tę samą zasadę — wklej odcisk w jej pole pinu TLS.
- Powierzchnia transakcji: **tylko fejs v0.3** (`TxV03` — przelewy, stake
  `lock`/`unlock`, zarządzanie). Starsze węzły odrzucają fejs v0.3 z założenia —
  fail-closed. Fejs wire v0.2 zniknął, twarde cięcie, bez dual-read.
- Portfel mówi newline-JSON RPC z węzłem (`acct`, `pool`, `status`, `submit`) i
  ogranicza każdą linię odpowiedzi; zniekształcona odpowiedź to typowany błąd,
  nigdy panic.
- Fejsy offline (`keygen`, `show`, `sign-file`) nie potrzebują węzła.

## 11. Warunki brzegowe i znane ograniczenia

- Dokładna liczba argumentów dotyczy każdego czasownika: `keygen` i `show`
  odrzucają nadmiarowe argumenty fejsem usage (exit 2), podobnie jak czasowniki
  online.
- Zarezerwowane nazwy urządzeń Windows (`con`, `nul`, `com1`, …) są odrzucane
  jako ścieżki kluczy na kodzie wyjścia fejsu klucza (4) — klucz „zapisany" do
  NUL zniknąłby.
- `sign-file` wczytuje cały plik do pamięci — nie jest przeznaczony do pakietów
  wielogigabajtowych (do nich należy użyć `vidi-models`).
- `balance` obcina wyświetlanie do dwóch miejsc po przecinku; zgłasza też
  „note: node gave no acct answer" i kończy z **0** dla adresu, dla którego
  węzeł nie ma odpowiedzi — fatalna bramka exit-1 acct dotyczy budowania
  transakcji, nie wyświetlania.
- Offset nonce w locie jest best-effort: jeśli RPC pool jest niedostępne,
  portfel ostrzega i zgłasza z gołym zużytym nonce'em (kolizja jest wtedy decyzją
  węzła). Każdy niedekodowalny wpis pool jest z założenia fatalny.
- Utwardzanie klucza w Windows wymaga `USERNAME` i systemu plików obsługującego
  ACL; udziały sieciowe mogą odmówić.
- Transakcje zarządzania są przez węzeł odrzucane dosłownie, dopóki nie zostanie
  ustawiona wysokość aktywacji zarządzania — portfel i tak je wszystkie buduje i
  zgłasza.

---

## 12. Układ i organizacja kodu

`crates/vidi-wallet/src/main.rs` (jeden audytowalny plik, ~1600 linii):

| obszar | kotwice | odpowiedzialność |
|---|---|---|
| bramka CLI | `main`, `flag_in_positional`, `usage` | bramka Unicode `args_os`; pozycyjne w kształcie flagi odrzucane; liczba argumentów na czasownik |
| przechowywanie kluczy | `harden_key_acl`, `birth_harden_and_check`, `cmd_keygen`, `cmd_show`, `cmd_sign_file` | CSPRNG, wyłączne tworzenie, ACL-potem-zapis, zeroize, bramka uprawnień |
| pipeline tx | `cmd_online`, `acct_state`, `pool_pending`, `submit_tx`, `submit_signed_tx` | nonce/witness, pobranie opłaty, podpis + self-verify, klasyfikacja wyniku submit |
| zarządzanie | `cmd_gov`, `gov_param_id`, `parse_proposal_id`, `parse_yes_no`, `parse_evidence_file`, `build_gov_tx` | lokalne bramki kształtu; buildery SDK posiadają każdy osąd łańcucha |
| kodowanie/matematyka | `parse_addr33`, `parse_amount`, `fmt_atoms`, `pk_fingerprint` | dekodowanie adresu v0.3, dokładna matematyka atomów, odciski |
| transport | `rpc` | ograniczone newline-JSON RPC; błędy transportu degradują typowo |

Uwaga o cross-workspace: zależy od `tnet-core` z siostrzanego workspace'a
`vidi-node` przez ścieżkę względną (ważne w tym monorepo) oraz od `vidi-sdk` dla
builderów opłat i zarządzania.

## 13. Testy

`cargo test -p vidi-wallet` uruchamia piny jednostkowe (kwoty, adresy, bramka
birth, parsowanie zarządzania), regresje audytu (wrogie fejsy acct/pool,
nadmiarowe argumenty, kwoty zerowe), deterministyczne rodziny fuzz (argumenty
CLI, fejsy dekodera) oraz piny odmowy fake-node.

Dwa testy end-to-end dodatkowo napędzają prawdziwy węzeł: wymagają binarki
`vidid-genesis` zbudowanej z repozytorium
[`vidi-node`](https://github.com/vidichain/vidi-node)
(`cargo build -p tnet-node --bin vidid-genesis`), dostarczonej przez
`VIDID_GENESIS_EXE=<path>`. Bez tej zmiennej środowiskowej dwa testy e2e
z założenia kończą się niepowodzeniem z instrukcjami budowania — nigdy nie są
cichym skipem.

## 14. Pakiety wydania

`tools/make_release_packages.ps1` (Windows) i `tools/make_release_packages.sh`
(Linux) każdy produkuje jeden installer ze zwykłej kompilacji release:

- `vidi-wallet-<version>-x64.msi` — baza danych Windows Installer (x64),
  instaluje do `Program Files\vidi-wallet` przez standardowego kreatora.
- `vidi-wallet_<version>-1_amd64.deb` — pakiet Debiana (amd64), instaluje
  `/usr/bin/vidi-wallet` plus dokumentację w `/usr/share/doc/vidi-wallet/`.

Każdy installer dostarcza `BUILD-INFO.txt` (commit gita, wersje toolchaina),
dzięki czemu każde pobranie można prześledzić do dokładnego drzewa, które je
zbudowało. Binarka portfela jest w pełni samowystarczalna dla swoich fejsów
offline (`keygen`, `show`, `sign-file`); fejsy oparte na węźle (`balance`,
`send`, `lock`, `unlock`, zarządzanie) dodatkowo potrzebują węzła co najmniej
v0.3 z [`vidi-node`](../vidi-node/), który celowo nie jest dołączany.

Tokeny testnetowe nie mają wartości.

## Licencja

Apache-2.0 — patrz [`LICENSE`](LICENSE).

**Jeśli używają Państwo tego kodu**, Apache-2.0 pozwala go używać, modyfikować i
redystrybuować — także w produktach zamkniętoźródłowych i komercyjnych — bez
publikowania własnych zmian. W zamian należy utrzymywać widoczne oznaczenie
autorstwa: dostarczać [`LICENSE`](LICENSE) razem z kodem, zachowywać noty praw
autorskich/SPDX w plikach źródłowych i oznaczać zmienione pliki. Nie ma potrzeby
wymieniać VIDI w interfejsie produktu ani w marketingu; obowiązek wiąże się z
dystrybuowanym kodem. Nie wolno używać nazwy ani logo VIDI tak, jakby produkt
był oficjalny.
