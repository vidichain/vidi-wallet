# vidi-wallet — cartera poscuántica para VIDI

**Idiomas:** [English](README.md) · [العربية](README.ar.md) · [Deutsch](README.de.md) · [Ελληνικά](README.el.md) · [Español](README.es.md) · [Français](README.fr.md) · [עברית](README.he.md) · [Hrvatski](README.hr.md) · [Bahasa Indonesia](README.id.md) · [Italiano](README.it.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Português](README.pt.md) · [Română](README.ro.md) · [Русский](README.ru.md) · [Slovenčina](README.sk.md) · [Svenska](README.sv.md) · [Türkçe](README.tr.md) · [简体中文](README.zh.md)

> Línea base de traducción: sincronizada con [README.md](README.md) el 2026-12-17; el texto canónico en inglés es la autoridad.

**Guarda y mueve VIDI con claves ML-DSA-87 (FIPS 204)** — no hay ECDSA en
ninguna parte de la pila. Esta es la aplicación de cartera del proyecto de
lanzamiento justo VIDI; el nodo con el que habla vive en el repositorio hermano
[`vidi-node`](https://github.com/vidichain/vidi-node).

Es una herramienta de línea de comandos pequeña y auditable: generación y
custodia de claves, consulta de saldo, transferencias, bloqueo/desbloqueo de
stake y los tres verbos de gobernanza (proponer, votar, impugnar). Cada
transacción se construye, firma y autoverifica localmente antes de que un solo
byte llegue al nodo.

---

## 1. Conceptos

| término | significado |
|---|---|
| **archivo de clave** | una clave secreta ML-DSA-87 de 4896 bytes en disco, privada del propietario (`0600` en Unix, una ACL solo para el usuario en Windows) |
| **dirección** | `vidi1` + 66 hex = byte de versión `0x01` + primeros 32 bytes de `sha256(clave pública)`; 33 bytes en el cable |
| **tVIDI / atoms** | unidad de visualización vs unidad base entera: `1 tVIDI = 10^9 atoms`. Toda la aritmética es entera; los importes se analizan exactamente |
| **nonce** | contador por cuenta de v0.3. Una tx solo es válida cuando `tx.nonce` es igual al **nonce usado** de la cuenta (contado desde `acct`) |
| **registrada** | si la cuenta ha enviado alguna vez. El **primer gasto de una cuenta no registrada debe llevar su clave pública** (el "testigo") |
| **lock / unlock** | transacciones de bloqueo/desbloqueo de stake (sin campo de destinatario) |
| **gobernanza** | proponer un cambio de parámetro, votar una propuesta o enviar prueba de equivocación de vouch. Válido en el cable desde el primer día, pero el nodo los rechaza hasta que se fije la altura de activación de la gobernanza |
| **vouch** | la firma de un validador sobre la cabecera de un bloque (la prueba de equivocación compromete dos cabeceras en conflicto + sus vouch) |

Las direcciones no llevan checksum, así que un error de un carácter no es
detectable localmente. `send` repite el destinatario en stderr antes de tocar la
red — compáralo con la fuente de la que copiaste.

---

## 2. Inicio rápido — de la clave al primer gasto y a la gobernanza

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

Los archivos de clave son secretos — nunca los confirmes (el `.gitignore` excluye
`*.key`).

Conectarse a un nodo fuera de su máquina usa TLS fijado (pinned) en mainnet — defina `TN_NODE_PIN` antes de apuntar la cartera a un nodo remoto (véase §10).

---

## 3. Comandos

| comando | qué hace |
|---|---|
| `keygen <key-file>` | genera una clave (se niega a sobrescribir; endurece el archivo antes de que existan los bytes de la clave) |
| `show <key-file>` | imprime la dirección `vidi1…` y la huella de la clave pública |
| `balance <key-file> <node>` | punta de la cadena + saldo / bloqueado / nonce usado / registrada, vía el RPC `acct` del nodo |
| `send <key-file> <node> <to> <tVIDI>` | transfiere a una dirección `vidi1…` |
| `lock <key-file> <node> <tVIDI>` | envía una transacción de bloqueo de stake |
| `unlock <key-file> <node> <tVIDI>` | envía una transacción de desbloqueo de stake |
| `gov-propose <key-file> <node> <param> <bps>` | propone un cambio de parámetro de gobernanza (`param` = `vouch-slash-bps` / `challenger-share-bps` / `missed-vouch-penalty-bps`, o id `0`/`1`/`2`) |
| `gov-vote <key-file> <node> <proposal-hex32> <yes\|no>` | vota una propuesta abierta (el id de la propuesta es el id de la tx de propuesta) |
| `gov-challenge <key-file> <node> <evidence.json>` | envía prueba de equivocación de vouch |
| `sign-file <key-file> <file>` | firma ML-DSA-87 separada sobre los bytes del archivo (base64) |

Gramática de argumentos: cada ranura después del verbo es **posicional**; los
tokens con forma de bandera se rechazan de forma ruidosa en vez de acabar en una
ranura. Los verbos en línea también comprueban la **aridad exacta** — los
argumentos sobrantes son un error, nunca se descartan en silencio.

`sign-file` imprime `signer_pk_sha256_16=` y `signature_b64=`. Está pensado para
manifiestos de release y artefactos de auditoría (lee todo el archivo en
memoria).

---

## 4. Modelo de custodia de claves

1. **Semilla** desde el CSPRNG del sistema operativo (`getrandom`); la semilla se
   pone a cero justo después de la expansión de la clave, y la clave secreta viaja
   en un búfer `Zeroizing` en cada ruta.
2. **Creación exclusiva** — `keygen` crea el archivo con `create_new`; una clave
   existente (o un keygen en carrera) recibe un rechazo ruidoso, nunca se pisa.
3. **Endurecer, luego probar** — la ACL del archivo vacío se endurece (`icacls` en
   Windows, `0600` en Unix) y luego se comprueba a través de la misma puerta de
   permisos que usa cada comando posterior. Una clave recién creada que no sea
   privada del propietario se borra y keygen falla; el mensaje es honesto si el
   propio borrado falla.
4. **Solo entonces** los bytes de la clave tocan el disco (escritura atómica al
   archivo exclusivo).
5. **Cada carga vuelve a comprobar los permisos** (`require_private`) antes de
   analizar.
6. `show` imprime solo la dirección y una huella de 8 bytes de la clave pública —
   nunca material de clave.

`TN_WALLET_PARANOID` (cualquier valor) activa una segunda comprobación
independiente: las transacciones de valor se vuelven a firmar y las firmas deben
coincidir byte a byte; las transacciones de gobernanza se reconstruyen y las
codificaciones deben coincidir. Cualquier divergencia es salida 3 y no se envía
nada.

---

## 5. El flujo de envío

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

Notas:

- **Semántica del nonce**: un nonce obsoleto se pondría en el pool y luego
  envenenaría el bloque que lo incluya. Por eso un campo `nonce` o `registered`
  ausente o mal escrito es un rechazo fatal en vez de un valor por defecto.
- **Testigo del primer gasto**: la clave pública viaja en la transacción solo
  mientras la cuenta no está registrada; una cuenta registrada lo omite.
- **Las comisiones** se leen de la cara `status` del nodo; hasta que se active la
  tabla de comisiones de la cadena son cero. La cartera nunca inventa una fórmula
  de comisión.

El pipeline completo — caras RPC, desplazamiento del nonce, regla del testigo,
preimagen de firma y la tabla de resultados de envío — está en
[`docs/TX-FLOW.md`](docs/TX-FLOW.md).

---

## 6. Importes

`tVIDI` es texto decimal, analizado **exactamente** a atoms mediante aritmética
entera:

- como máximo 9 dígitos fraccionarios (`1.000000001` es la unidad más pequeña);
  más se rechaza, nunca se redondea;
- la sintaxis de exponente / flotante (`1e30`, `NaN`, `inf`, `-1`) se rechaza;
- un importe cero se rechaza localmente (el nodo lo aceptaría y quemaría un
  nonce);
- todo lo que supere el suministro de atoms `u64` se rechaza, nunca se satura.

La visualización (`balance`, advertencias) se formatea a dos decimales, truncada —
solo una comodidad de visualización; las transacciones siempre llevan atoms
exactos.

---

## 7. Gobernanza

- `gov-propose <param> <bps>`: los nombres de parámetro se traducen a los ids de
  cable de la cadena; un id numérico (`0`/`1`/`2`) pasa **sin juzgar** — la validez
  y el rango son juicio de la propia cadena (mediante el constructor del SDK), y un
  rechazo se imprime literalmente.
- `gov-vote <proposal-hex32> <yes|no>`: exactamente 32 bytes de hex; cualquier otra
  cosa es un rechazo local.
- `gov-challenge <evidence.json>`: el archivo debe ser un objeto JSON con
  **exactamente** estas cuatro claves de cadena, cada una una cara canónica
  codificada en hex:

  ```json
  { "header_a": "<hex>", "vouch_a": "<hex>",
    "header_b": "<hex>", "vouch_b": "<hex>" }
  ```

  Las claves faltantes, las claves extra, el hex incorrecto y las caras que no se
  decodifican mueren todas localmente, antes de cualquier red o firma.
- Los argumentos malformados se rechazan **antes del primer RPC**, incluso cuando
  el nodo es inalcanzable. Lo que decide el nodo — altura de activación, depósito
  de la propuesta, reglas de propuestas abiertas, el veredicto de equivocación — se
  imprime palabra por palabra, y un rechazo sale con código distinto de cero.

---

## 8. Códigos de salida

| código | disparador |
|---|---|
| 0 | éxito (implícito — el comando imprime su resultado y retorna); la nota «sin respuesta de acct» de `balance` es un resultado de solo lectura con cara de éxito |
| 1 | keygen se niega a sobrescribir; ninguna respuesta `acct` utilizable al construir una tx; nodo inalcanzable al enviar; una transacción rechazada por el nodo |
| 2 | errores de uso / argumentos — comando desconocido, aridad incorrecta, una bandera en una ranura posicional, un importe malformado, una dirección incorrecta, un parámetro de gobernanza desconocido, un id de propuesta incorrecto, JSON de prueba no analizable; también un fallo de firma que no sea un fallo de autoverificación, y un fallo de ingesta de comisión, y la negativa de marcado sin pin por ser solo-TLS (`TN_NODE_PIN` sin definir en una red que no sea de prueba) |
| 3 | falló la autoverificación (nunca enviamos una firma que no pudimos verificar); discrepancia en la doble firma paranoica / reconstrucción |
| 4 | fallos de cara de clave — puerta de permisos, archivo de clave ilegible, contenido de clave inválido, archivo de clave no escribible, archivo de entrada ilegible, CSPRNG no disponible |

Las salidas distintas de cero significan lo que dice esta tabla — un comando
fallido nunca imprime éxito. Invocar `--help` (o cualquier invocación no
reconocida) imprime la tabla de comandos en stderr y sale con 2.

---

## 9. Entorno

| var | por defecto | significado |
|---|---|---|
| `TN_WALLET_PARANOID` | sin definir | se define con cualquier valor para habilitar las dobles comprobaciones paranoicas (refirmar txs de valor / reconstruir txs de gobernanza; cualquier divergencia sale con 3, no se envía nada) |
| `TN_NODE_TLS` | automático | transporte para el RPC del nodo: sin definir significa TLS en toda red que no sea de prueba y texto plano en `vidi/test`; `1` fuerza TLS, `0` fuerza texto plano (un nodo de mainnet rechaza el texto plano — no existe ninguna reserva silenciosa) |
| `TN_NODE_PIN` | vacío | huellas de certificado separadas por comas en las que confía la cartera — los primeros 16 caracteres hexadecimales del SHA-256 sobre el DER completo del certificado del nodo. Obligatorio en mainnet: sin él, todo comando en línea se niega a marcar (exit 2) |

## 10. Compatibilidad con el nodo

- **Mainnet es solo TLS, y la cartera marca con pin o no marca en absoluto.** Un nodo que no es de prueba rechaza dialers RPC en texto plano, y la cartera se niega a marcar sin pin: sin `TN_NODE_PIN`, todo comando en línea sale con 2 y `network vidi/mainnet is TLS-only and TN_NODE_PIN is empty — refusing to dial the node unpinned`. Esa negativa es el diseño fail-closed funcionando, no un error que sortear — defina el pin. Cada nodo imprime su propia huella en su línea de arranque; el valor es estable entre reinicios. Para el relé RPC público (`relay.vidichain.com:9211`) el pin se publica en la página de descargas de vidi-node bajo «Mainnet identity — gossip and RPC pins». La GUI aplica la misma regla — pegue la huella en su campo de pin TLS.
- Superficie de transacciones: **solo la cara v0.3** (`TxV03` — transferencias,
  `lock`/`unlock` de stake, gobernanza). Los nodos más antiguos rechazan la cara
  v0.3 por diseño — fail-closed. La cara de cable v0.2 desapareció, corte duro, sin
  lectura doble.
- La cartera habla RPC newline-JSON con el nodo (`acct`, `pool`, `status`,
  `submit`) y acota cada línea de respuesta; una respuesta malformada es un error
  tipado, nunca un panic.
- Las caras sin conexión (`keygen`, `show`, `sign-file`) no necesitan nodo.

## 11. Condiciones límite y limitaciones conocidas

- La aridad exacta se aplica a todos los verbos: `keygen` y `show` rechazan los
  argumentos sobrantes con la cara de uso (salida 2), igual que los verbos en
  línea.
- Los nombres de dispositivo reservados de Windows (`con`, `nul`, `com1`, …) se
  rechazan como rutas de clave con el código de salida de cara de clave (4) — una
  clave «escrita» en NUL desaparecería.
- `sign-file` carga todo el archivo en memoria — no está pensado para paquetes de
  varios GB (usa `vidi-models` para esos).
- `balance` trunca la visualización a dos decimales; también informa "note: node
  gave no acct answer" y sale con **0** para una dirección para la que el nodo no
  tiene respuesta — la puerta fatal de acct con salida 1 se aplica a la
  construcción de transacciones, no a la visualización.
- El desplazamiento de nonce en vuelo es de mejor esfuerzo: si el RPC del pool no
  está disponible, la cartera avisa y envía con el nonce usado desnudo (una
  colisión es entonces decisión del nodo). Cualquier entrada de pool no
  decodificable es fatal por diseño.
- El endurecimiento de claves en Windows necesita `USERNAME` y un sistema de
  archivos que soporte ACL; los recursos compartidos de red pueden rechazarlo.
- El nodo rechaza las transacciones de gobernanza literalmente hasta que se fije la
  altura de activación de la gobernanza — la cartera las construye y envía de todos
  modos.

---

## 12. Disposición y cómo está organizado el código

`crates/vidi-wallet/src/main.rs` (un archivo auditable, ~1600 líneas):

| área | anclas | responsabilidad |
|---|---|---|
| puerta de CLI | `main`, `flag_in_positional`, `usage` | puerta Unicode de `args_os`; posicionales con forma de bandera rechazados; aridad por verbo |
| custodia de claves | `harden_key_acl`, `birth_harden_and_check`, `cmd_keygen`, `cmd_show`, `cmd_sign_file` | CSPRNG, creación exclusiva, ACL-luego-escritura, zeroize, puerta de permisos |
| pipeline de tx | `cmd_online`, `acct_state`, `pool_pending`, `submit_tx`, `submit_signed_tx` | nonce/testigo, ingesta de comisión, firma + autoverificación, clasificación del resultado de envío |
| gobernanza | `cmd_gov`, `gov_param_id`, `parse_proposal_id`, `parse_yes_no`, `parse_evidence_file`, `build_gov_tx` | puertas de forma locales; los constructores del SDK poseen todo juicio de la cadena |
| codificación/matemática | `parse_addr33`, `parse_amount`, `fmt_atoms`, `pk_fingerprint` | decodificación de dirección v0.3, matemática exacta de atoms, huellas |
| transporte | `rpc` | RPC newline-JSON acotado; los fallos de transporte degradan de forma tipada |

Nota entre workspaces: depende de `tnet-core` del workspace hermano `vidi-node`
mediante una ruta relativa (válida dentro de este monorepo), y de `vidi-sdk` para
los constructores de comisión y gobernanza.

## 13. Pruebas

`cargo test -p vidi-wallet` ejecuta los pins unitarios (importes, direcciones,
puerta de nacimiento, análisis de gobernanza), las regresiones de auditoría (caras
acct/pool hostiles, argumentos sobrantes, importes cero), las familias de fuzz
determinista (argumentos de CLI, caras del decodificador) y los pins de rechazo del
nodo falso.

Las dos pruebas de extremo a extremo además conducen un nodo real: requieren el
binario `vidid-genesis` construido desde el repositorio
[`vidi-node`](https://github.com/vidichain/vidi-node)
(`cargo build -p tnet-node --bin vidid-genesis`), proporcionado mediante
`VIDID_GENESIS_EXE=<path>`. Sin esa variable de entorno, las dos pruebas e2e fallan
por diseño con instrucciones de compilación — nunca son un salto silencioso.

## 14. Paquetes de release

`tools/make_release_packages.ps1` (Windows) y `tools/make_release_packages.sh`
(Linux) producen cada uno un instalador a partir de una compilación de release
simple:

- `vidi-wallet-<version>-x64.msi` — base de datos de Windows Installer (x64),
  instala en `Program Files\vidi-wallet` mediante un asistente estándar.
- `vidi-wallet_<version>-1_amd64.deb` — paquete Debian (amd64), instala
  `/usr/bin/vidi-wallet` más la documentación bajo `/usr/share/doc/vidi-wallet/`.

Cada instalador incluye un `BUILD-INFO.txt` (commit de git, versiones de la
toolchain) para que cada descarga pueda rastrearse hasta el árbol exacto que la
construyó. El binario de la cartera es totalmente autónomo para sus caras sin
conexión (`keygen`, `show`, `sign-file`); las caras respaldadas por el nodo
(`balance`, `send`, `lock`, `unlock`, gobernanza) además necesitan un nodo de al
menos v0.3 de [`vidi-node`](../vidi-node/), que deliberadamente no se incluye.

Los tokens del testnet no tienen valor.

## Licencia

Apache-2.0 — ver [`LICENSE`](LICENSE).

**Si usas este código**, Apache-2.0 te permite usarlo, modificarlo y
redistribuirlo — incluso en productos de código cerrado y comerciales — sin
publicar tus propios cambios. A cambio, mantén la atribución visible: distribuye
el [`LICENSE`](LICENSE) junto con el código, conserva los avisos de
copyright/SPDX en los archivos fuente y marca los archivos que cambiaste. No
tienes que acreditar a VIDI en la interfaz o el marketing de tu producto; la
obligación recae sobre el código distribuido. No puedes usar el nombre o el logo
de VIDI como si tu producto fuera oficial.
