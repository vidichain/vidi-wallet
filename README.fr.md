# vidi-wallet — portefeuille post-quantique pour VIDI

**Langues :** [English](README.md) · [العربية](README.ar.md) · [Deutsch](README.de.md) · [Ελληνικά](README.el.md) · [Español](README.es.md) · [Français](README.fr.md) · [עברית](README.he.md) · [Hrvatski](README.hr.md) · [Bahasa Indonesia](README.id.md) · [Italiano](README.it.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Português](README.pt.md) · [Română](README.ro.md) · [Русский](README.ru.md) · [Slovenčina](README.sk.md) · [Svenska](README.sv.md) · [Türkçe](README.tr.md) · [简体中文](README.zh.md)

> Base de traduction : synchronisée avec [README.md](README.md) le 2026-12-17 ; le texte anglais fait autorité.

**Conservez et déplacez VIDI avec des clés ML-DSA-87 (FIPS 204)** — il n'y a
d'ECDSA nulle part dans la pile. C'est l'application portefeuille du projet de
lancement équitable VIDI ; le nœud avec lequel elle parle vit dans le dépôt frère
[`vidi-node`](https://github.com/vidichain/vidi-node).

C'est un petit outil en ligne de commande auditable : génération et garde des
clés, consultation du solde, transferts, verrouillage/déverrouillage de stake, et
les trois verbes de gouvernance (proposer, voter, contester). Chaque transaction
est construite, signée et auto-vérifiée localement avant qu'un seul octet
n'atteigne le nœud.

---

## 1. Concepts

| terme | signification |
|---|---|
| **fichier de clé** | une clé secrète ML-DSA-87 de 4896 octets sur disque, privée du propriétaire (`0600` sous Unix, une ACL réservée à l'utilisateur sous Windows) |
| **adresse** | `vidi1` + 66 hex = octet de version `0x01` + 32 premiers octets de `sha256(clé publique)` ; 33 octets sur le fil |
| **tVIDI / atoms** | unité d'affichage vs unité de base entière : `1 tVIDI = 10^9 atoms`. Toute l'arithmétique est entière ; les montants sont analysés exactement |
| **nonce** | compteur par compte de la v0.3. Une tx n'est valide que lorsque `tx.nonce` égale le **nonce utilisé** du compte (compté depuis `acct`) |
| **enregistré** | si le compte a déjà envoyé. La **première dépense d'un compte non enregistré doit porter sa clé publique** (le « témoin ») |
| **lock / unlock** | transactions de verrouillage/déverrouillage de stake (sans champ destinataire) |
| **gouvernance** | proposer un changement de paramètre, voter sur une proposition, ou soumettre une preuve d'équivoque de vouch. Valide sur le fil dès le premier jour, mais le nœud les refuse jusqu'à ce que la hauteur d'activation de la gouvernance soit fixée |
| **vouch** | la signature d'un validateur sur l'en-tête d'un bloc (la preuve d'équivoque engage deux en-têtes contradictoires + leurs vouch) |

Les adresses ne portent pas de checksum, donc une faute d'un caractère n'est pas
détectable localement. `send` répercute le destinataire sur stderr avant de
toucher le réseau — comparez-le avec la source depuis laquelle vous avez copié.

---

## 2. Démarrage rapide — de la clé à la première dépense puis à la gouvernance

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

Les fichiers de clé sont des secrets — ne les committez jamais (le `.gitignore`
exclut `*.key`).

Se connecter à un nœud hors de votre machine passe par un TLS épinglé sur le mainnet — définissez `TN_NODE_PIN` avant de pointer le portefeuille vers un nœud distant (voir §10).

---

## 3. Commandes

| commande | ce qu'elle fait |
|---|---|
| `keygen <key-file>` | génère une clé (refuse d'écraser ; durcit le fichier avant que les octets de la clé existent) |
| `show <key-file>` | affiche l'adresse `vidi1…` et l'empreinte de la clé publique |
| `balance <key-file> <node>` | sommet de chaîne + solde / verrouillé / nonce utilisé / enregistré, via le RPC `acct` du nœud |
| `send <key-file> <node> <to> <tVIDI>` | transfère vers une adresse `vidi1…` |
| `lock <key-file> <node> <tVIDI>` | soumet une transaction de verrouillage de stake |
| `unlock <key-file> <node> <tVIDI>` | soumet une transaction de déverrouillage de stake |
| `gov-propose <key-file> <node> <param> <bps>` | propose un changement de paramètre de gouvernance (`param` = `vouch-slash-bps` / `challenger-share-bps` / `missed-vouch-penalty-bps`, ou id `0`/`1`/`2`) |
| `gov-vote <key-file> <node> <proposal-hex32> <yes\|no>` | vote sur une proposition ouverte (l'id de proposition est l'id de la tx de proposition) |
| `gov-challenge <key-file> <node> <evidence.json>` | soumet une preuve d'équivoque de vouch |
| `sign-file <key-file> <file>` | signature ML-DSA-87 détachée sur les octets du fichier (base64) |

Grammaire des arguments : chaque emplacement après le verbe est **positionnel** ;
les jetons en forme de drapeau sont refusés bruyamment plutôt que d'atterrir dans
un emplacement. Les verbes en ligne vérifient aussi l'**arité exacte** — les
arguments en surplus sont une erreur, jamais silencieusement abandonnés.

`sign-file` affiche `signer_pk_sha256_16=` et `signature_b64=`. Il est destiné aux
manifestes de publication et aux artefacts d'audit (il lit tout le fichier en
mémoire).

---

## 4. Modèle de garde des clés

1. **Graine** issue du CSPRNG du système d'exploitation (`getrandom`) ; la graine
   est remise à zéro juste après l'expansion de la clé, et la clé secrète voyage
   dans un tampon `Zeroizing` sur chaque chemin.
2. **Création exclusive** — `keygen` crée le fichier avec `create_new` ; une clé
   existante (ou un keygen concurrent) reçoit un refus bruyant, jamais un
   écrasement.
3. **Durcir, puis prouver** — l'ACL du fichier vide est durcie (`icacls` sous
   Windows, `0600` sous Unix) puis vérifiée via la même porte de permissions
   qu'utilise chaque commande ultérieure. Une clé fraîche qui n'est pas privée du
   propriétaire est supprimée et keygen échoue ; le message est honnête si la
   suppression elle-même échoue.
4. **Ce n'est qu'ensuite** que les octets de la clé touchent le disque (écriture
   atomique dans le fichier exclusif).
5. **Chaque chargement revérifie les permissions** (`require_private`) avant
   l'analyse.
6. `show` n'affiche que l'adresse et une empreinte de 8 octets de la clé publique
   — jamais de matériel de clé.

`TN_WALLET_PARANOID` (n'importe quelle valeur) active une seconde vérification
indépendante : les transactions de valeur sont re-signées et les signatures
doivent correspondre octet pour octet ; les transactions de gouvernance sont
reconstruites et les encodages doivent correspondre. Toute divergence est une
sortie 3 et rien n'est soumis.

---

## 5. Le flux d'envoi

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

Remarques :

- **Sémantique du nonce** : un nonce périmé serait mis en pool puis empoisonnerait
  le bloc qui l'inclut. C'est pourquoi un champ `nonce` ou `registered` manquant ou
  mal saisi est un refus fatal plutôt qu'une valeur par défaut.
- **Témoin de première dépense** : la clé publique accompagne la transaction
  seulement tant que le compte n'est pas enregistré ; un compte enregistré l'omet.
- **Les frais** sont lus depuis la face `status` du nœud ; jusqu'à l'activation de
  la table de frais de la chaîne, ils sont nuls. Le portefeuille n'invente jamais
  de formule de frais.

Le pipeline complet — faces RPC, décalage de nonce, règle du témoin, préimage de
signature et la table des issues de soumission — se trouve dans
[`docs/TX-FLOW.md`](docs/TX-FLOW.md).

---

## 6. Montants

`tVIDI` est du texte décimal, analysé **exactement** en atoms par arithmétique
entière :

- au plus 9 chiffres fractionnaires (`1.000000001` est la plus petite unité) ;
  au-delà c'est refusé, jamais arrondi ;
- la syntaxe exposant / flottant (`1e30`, `NaN`, `inf`, `-1`) est refusée ;
- un montant nul est refusé localement (le nœud l'accepterait et brûlerait un
  nonce) ;
- tout ce qui dépasse l'offre d'atoms `u64` est refusé, jamais saturé.

L'affichage (`balance`, avertissements) est formaté à deux décimales, tronqué —
une simple commodité d'affichage ; les transactions portent toujours des atoms
exacts.

---

## 7. Gouvernance

- `gov-propose <param> <bps>` : les noms de paramètre sont traduits en ids de fil
  de la chaîne ; un id numérique (`0`/`1`/`2`) passe **sans jugement** — la
  validité et la plage relèvent du jugement de la chaîne elle-même (via le
  constructeur du SDK), et un refus est affiché mot pour mot.
- `gov-vote <proposal-hex32> <yes|no>` : exactement 32 octets d'hex ; tout le reste
  est un refus local.
- `gov-challenge <evidence.json>` : le fichier doit être un objet JSON avec
  **exactement** ces quatre clés de chaîne, chacune une face canonique encodée en
  hex :

  ```json
  { "header_a": "<hex>", "vouch_a": "<hex>",
    "header_b": "<hex>", "vouch_b": "<hex>" }
  ```

  Les clés manquantes, les clés en trop, l'hex incorrect et les faces qui ne se
  décodent pas meurent toutes localement, avant tout réseau ou signature.
- Les arguments malformés sont refusés **avant le premier RPC**, même quand le
  nœud est injoignable. Ce que le nœud décide — hauteur d'activation, dépôt de
  proposition, règles de propositions ouvertes, le verdict d'équivoque — est
  affiché mot pour mot, et un refus sort avec un code non nul.

---

## 8. Codes de sortie

| code | déclencheur |
|---|---|
| 0 | succès (implicite — la commande affiche son résultat et retourne) ; la note « pas de réponse acct » de `balance` est une issue en lecture seule à face de succès |
| 1 | keygen refusant d'écraser ; aucune réponse `acct` utilisable lors de la construction d'une tx ; nœud injoignable à la soumission ; une transaction refusée par le nœud |
| 2 | erreurs d'usage / d'arguments — commande inconnue, mauvaise arité, un drapeau dans un emplacement positionnel, un montant malformé, une adresse incorrecte, un paramètre de gouvernance inconnu, un id de proposition incorrect, un JSON de preuve non analysable ; aussi un échec de signature qui n'est pas un échec d'auto-vérification, et un échec d'ingestion de frais, et le refus de composition sans pin sur un réseau TLS-only (`TN_NODE_PIN` non défini sur un réseau non-test) |
| 3 | l'auto-vérification a échoué (jamais de signature que nous n'avons pu vérifier) ; divergence de double signature paranoïaque / reconstruction |
| 4 | échecs de face de clé — porte de permissions, fichier de clé illisible, contenu de clé invalide, fichier de clé non inscriptible, fichier d'entrée illisible, CSPRNG indisponible |

Les sorties non nulles signifient ce que dit cette table — une commande échouée
n'affiche jamais de succès. Invoquer `--help` (ou toute invocation non reconnue)
affiche la table des commandes sur stderr et sort avec 2.

---

## 9. Environnement

| var | défaut | signification |
|---|---|---|
| `TN_WALLET_PARANOID` | non défini | défini à n'importe quelle valeur pour activer les doubles vérifications paranoïaques (re-signer les tx de valeur / reconstruire les tx de gouvernance ; toute divergence sort avec 3, rien n'est soumis) |
| `TN_NODE_TLS` | auto | transport pour le RPC du nœud : non défini signifie TLS sur tout réseau non-test et texte clair sur `vidi/test` ; `1` force TLS, `0` force le texte clair (un nœud mainnet refuse le texte clair — aucune bascule silencieuse n'existe) |
| `TN_NODE_PIN` | vide | empreintes de certificat séparées par des virgules auxquelles le portefeuille fait confiance — les 16 premiers caractères hexadécimaux du SHA-256 sur le DER complet du certificat du nœud. Obligatoire sur le mainnet : sans lui, toute commande en ligne refuse de composer (exit 2) |

## 10. Compatibilité avec le nœud

- **Le mainnet est TLS-only, et le portefeuille compose avec son pin ou pas du tout.** Un nœud non-test refuse les dialers RPC en texte clair, et le portefeuille refuse de composer sans pin : sans `TN_NODE_PIN`, toute commande en ligne sort avec le code 2 et `network vidi/mainnet is TLS-only and TN_NODE_PIN is empty — refusing to dial the node unpinned`. Ce refus est le design fail-closed qui fonctionne, pas une erreur à contourner — définissez le pin. Chaque nœud imprime sa propre empreinte sur sa ligne de démarrage ; la valeur est stable d'un redémarrage à l'autre. Pour le relais RPC public (`relay.vidichain.com:9211`), le pin est publié sur la page de téléchargements de vidi-node sous « Mainnet identity — gossip and RPC pins ». La GUI applique la même règle — collez l'empreinte dans son champ de pin TLS.
- Surface de transaction : **la face v0.3 uniquement** (`TxV03` — transferts,
  `lock`/`unlock` de stake, gouvernance). Les nœuds plus anciens refusent la face
  v0.3 par conception — fail-closed. La face fil v0.2 a disparu, coupe nette, pas de
  double lecture.
- Le portefeuille parle RPC newline-JSON au nœud (`acct`, `pool`, `status`,
  `submit`) et borne chaque ligne de réponse ; une réponse malformée est une erreur
  typée, jamais un panic.
- Les faces hors ligne (`keygen`, `show`, `sign-file`) n'ont pas besoin de nœud.

## 11. Conditions limites et limitations connues

- L'arité exacte s'applique à tous les verbes : `keygen` et `show` refusent les
  arguments en surplus avec la face d'usage (sortie 2), comme les verbes en ligne.
- Les noms de périphérique réservés de Windows (`con`, `nul`, `com1`, …) sont
  refusés comme chemins de clé sur le code de sortie de face de clé (4) — une clé
  « écrite » dans NUL disparaîtrait.
- `sign-file` charge tout le fichier en mémoire — non destiné aux packs de plusieurs
  Go (utilisez `vidi-models` pour ceux-là).
- `balance` tronque l'affichage à deux décimales ; il signale aussi "note: node
  gave no acct answer" et sort avec **0** pour une adresse pour laquelle le nœud
  n'a pas de réponse — la porte fatale acct sortie 1 s'applique à la construction
  de transactions, pas à l'affichage.
- Le décalage de nonce en vol est au mieux : si le RPC du pool est indisponible, le
  portefeuille avertit et soumet avec le nonce utilisé nu (une collision est alors
  la décision du nœud). Toute entrée de pool non décodable est fatale par
  conception.
- Le durcissement des clés sous Windows nécessite `USERNAME` et un système de
  fichiers qui prend en charge les ACL ; les partages réseau peuvent refuser.
- Le nœud refuse les transactions de gouvernance mot pour mot jusqu'à ce que la
  hauteur d'activation de la gouvernance soit fixée — le portefeuille les construit
  et les soumet quand même.

---

## 12. Agencement et organisation du code

`crates/vidi-wallet/src/main.rs` (un seul fichier auditable, ~1600 lignes) :

| zone | ancres | responsabilité |
|---|---|---|
| porte CLI | `main`, `flag_in_positional`, `usage` | porte Unicode `args_os` ; positionnels en forme de drapeau refusés ; arité par verbe |
| garde des clés | `harden_key_acl`, `birth_harden_and_check`, `cmd_keygen`, `cmd_show`, `cmd_sign_file` | CSPRNG, création exclusive, ACL-puis-écriture, zeroize, porte de permissions |
| pipeline tx | `cmd_online`, `acct_state`, `pool_pending`, `submit_tx`, `submit_signed_tx` | nonce/témoin, ingestion de frais, signature + auto-vérification, classification de l'issue de soumission |
| gouvernance | `cmd_gov`, `gov_param_id`, `parse_proposal_id`, `parse_yes_no`, `parse_evidence_file`, `build_gov_tx` | portes de forme locales ; les constructeurs du SDK possèdent tout jugement de chaîne |
| encodage/maths | `parse_addr33`, `parse_amount`, `fmt_atoms`, `pk_fingerprint` | décodage d'adresse v0.3, arithmétique exacte des atoms, empreintes |
| transport | `rpc` | RPC newline-JSON borné ; les défaillances de transport dégradent de façon typée |

Note inter-workspaces : dépend de `tnet-core` du workspace frère `vidi-node` via un
chemin relatif (valide dans ce monorepo), et de `vidi-sdk` pour les constructeurs
de frais et de gouvernance.

## 13. Tests

`cargo test -p vidi-wallet` exécute les pins unitaires (montants, adresses, porte
de naissance, analyse de gouvernance), les régressions d'audit (faces acct/pool
hostiles, arguments en surplus, montants nuls), les familles de fuzz déterministe
(arguments CLI, faces du décodeur) et les pins de refus du faux nœud.

Les deux tests de bout en bout pilotent en plus un vrai nœud : ils exigent le
binaire `vidid-genesis` construit depuis le dépôt
[`vidi-node`](https://github.com/vidichain/vidi-node)
(`cargo build -p tnet-node --bin vidid-genesis`), fourni via
`VIDID_GENESIS_EXE=<path>`. Sans cette variable d'environnement, les deux tests
e2e échouent par conception avec des instructions de build — ils ne sont jamais un
saut silencieux.

## 14. Paquets de publication

`tools/make_release_packages.ps1` (Windows) et
`tools/make_release_packages.sh` (Linux) produisent chacun un installateur à partir
d'un build de publication simple :

- `vidi-wallet-<version>-x64.msi` — base de données Windows Installer (x64),
  installe dans `Program Files\vidi-wallet` via un assistant standard.
- `vidi-wallet_<version>-1_amd64.deb` — paquet Debian (amd64), installe
  `/usr/bin/vidi-wallet` plus la documentation sous `/usr/share/doc/vidi-wallet/`.

Chaque installateur livre un `BUILD-INFO.txt` (commit git, versions de la
toolchain) afin que chaque téléchargement puisse être rattaché à l'arbre exact qui
l'a construit. Le binaire du portefeuille est entièrement autonome pour ses faces
hors ligne (`keygen`, `show`, `sign-file`) ; les faces adossées au nœud
(`balance`, `send`, `lock`, `unlock`, gouvernance) ont en plus besoin d'un nœud au
moins v0.3 de [`vidi-node`](../vidi-node/), qui n'est délibérément pas empaqueté.

Les jetons de testnet n'ont aucune valeur.

## Licence

Apache-2.0 — voir [`LICENSE`](LICENSE).

**Si vous utilisez ce code**, Apache-2.0 vous permet de l'utiliser, de le modifier
et de le redistribuer — y compris dans des produits à code fermé et commerciaux —
sans publier vos propres changements. En retour, gardez l'attribution visible :
livrez le [`LICENSE`](LICENSE) avec le code, conservez les mentions de
copyright/SPDX dans les fichiers source et marquez les fichiers que vous avez
modifiés. Vous n'avez pas à créditer VIDI dans l'interface ou le marketing de votre
produit ; l'obligation s'attache au code distribué. Vous ne pouvez pas utiliser le
nom ou le logo VIDI comme si votre produit était officiel.
