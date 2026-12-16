# vidi-wallet — carteira pós-quântica para VIDI

**Idiomas:** [English](README.md) · [العربية](README.ar.md) · [Deutsch](README.de.md) · [Ελληνικά](README.el.md) · [Español](README.es.md) · [Français](README.fr.md) · [עברית](README.he.md) · [Hrvatski](README.hr.md) · [Bahasa Indonesia](README.id.md) · [Italiano](README.it.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Português](README.pt.md) · [Română](README.ro.md) · [Русский](README.ru.md) · [Slovenčina](README.sk.md) · [Svenska](README.sv.md) · [Türkçe](README.tr.md) · [简体中文](README.zh.md)

> Linha de base da tradução: sincronizada com [README.md](README.md) em 2026-12-17; o texto canônico em inglês é a autoridade.

**Guarde e mova VIDI com chaves ML-DSA-87 (FIPS 204)** — não há ECDSA em
lugar nenhum da pilha. Esta é a aplicação de carteira do projeto de lançamento
justo VIDI; o nó com o qual ela fala vive no repositório irmão
[`vidi-node`](https://github.com/vidichain/vidi-node).

É uma ferramenta de linha de comando pequena e auditável: geração e custódia de
chaves, consulta de saldo, transferências, bloqueio/desbloqueio de stake e os três
verbos de governança (propor, votar, contestar). Cada transação é montada,
assinada e autoverificada localmente antes que um único byte chegue ao nó.

---

## 1. Conceitos

| termo | significado |
|---|---|
| **arquivo de chave** | uma chave secreta ML-DSA-87 de 4896 bytes em disco, privada do dono (`0600` no Unix, uma ACL só do usuário no Windows) |
| **endereço** | `vidi1` + 66 hex = byte de versão `0x01` + primeiros 32 bytes de `sha256(chave pública)`; 33 bytes no fio |
| **tVIDI / atoms** | unidade de exibição vs unidade base inteira: `1 tVIDI = 10^9 atoms`. Toda a aritmética é inteira; os valores são analisados exatamente |
| **nonce** | contador por conta da v0.3. Uma tx só é válida quando `tx.nonce` é igual ao **nonce usado** da conta (contado a partir de `acct`) |
| **registrada** | se a conta já enviou alguma vez. O **primeiro gasto de uma conta não registrada precisa carregar sua chave pública** (a "testemunha") |
| **lock / unlock** | transações de bloqueio/desbloqueio de stake (sem campo de destinatário) |
| **governança** | propor uma mudança de parâmetro, votar numa proposta ou enviar prova de equivocação de vouch. Válida no fio desde o primeiro dia, mas o nó as recusa até que a altura de ativação da governança seja definida |
| **vouch** | a assinatura de um validador sobre o cabeçalho de um bloco (a prova de equivocação compromete dois cabeçalhos conflitantes + seus vouch) |

Os endereços não carregam checksum, então um erro de um caractere não é
detectável localmente. `send` ecoa o destinatário no stderr antes de tocar a rede
— compare-o com a fonte de onde você copiou.

---

## 2. Início rápido — da chave ao primeiro gasto e à governança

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

Os arquivos de chave são segredos — nunca os commite (o `.gitignore` exclui
`*.key`).

Conectar-se a um nó fora da sua máquina usa TLS fixado (pinned) no mainnet — defina `TN_NODE_PIN` antes de apontar a carteira para um nó remoto (ver §10).

---

## 3. Comandos

| comando | o que faz |
|---|---|
| `keygen <key-file>` | gera uma chave (recusa sobrescrever; endurece o arquivo antes que os bytes da chave existam) |
| `show <key-file>` | imprime o endereço `vidi1…` e a impressão digital da chave pública |
| `balance <key-file> <node>` | ponta da cadeia + saldo / bloqueado / nonce usado / registrada, via o RPC `acct` do nó |
| `send <key-file> <node> <to> <tVIDI>` | transfere para um endereço `vidi1…` |
| `lock <key-file> <node> <tVIDI>` | envia uma transação de bloqueio de stake |
| `unlock <key-file> <node> <tVIDI>` | envia uma transação de desbloqueio de stake |
| `gov-propose <key-file> <node> <param> <bps>` | propõe uma mudança de parâmetro de governança (`param` = `vouch-slash-bps` / `challenger-share-bps` / `missed-vouch-penalty-bps`, ou id `0`/`1`/`2`) |
| `gov-vote <key-file> <node> <proposal-hex32> <yes\|no>` | vota numa proposta aberta (o id da proposta é o id da tx de proposta) |
| `gov-challenge <key-file> <node> <evidence.json>` | envia prova de equivocação de vouch |
| `sign-file <key-file> <file>` | assinatura ML-DSA-87 separada sobre os bytes do arquivo (base64) |

Gramática de argumentos: cada slot após o verbo é **posicional**; tokens em
formato de flag são recusados ruidosamente em vez de cair num slot. Os verbos
online também verificam a **aridade exata** — argumentos excedentes são um erro,
nunca descartados em silêncio.

`sign-file` imprime `signer_pk_sha256_16=` e `signature_b64=`. Ele é destinado a
manifestos de release e artefatos de auditoria (lê o arquivo inteiro na memória).

---

## 4. Modelo de custódia de chaves

1. **Semente** do CSPRNG do sistema operacional (`getrandom`); a semente é zerada
   logo após a expansão da chave, e a chave secreta viaja num buffer `Zeroizing`
   em cada caminho.
2. **Criação exclusiva** — `keygen` cria o arquivo com `create_new`; uma chave
   existente (ou um keygen concorrente) recebe uma recusa ruidosa, nunca é
   sobrescrita.
3. **Endurecer, depois provar** — a ACL do arquivo vazio é endurecida (`icacls` no
   Windows, `0600` no Unix) e então verificada pelo mesmo portão de permissões que
   cada comando posterior usa. Uma chave recém-criada que não seja privada do dono
   é apagada e o keygen falha; a mensagem é honesta se a própria exclusão falhar.
4. **Só então** os bytes da chave tocam o disco (escrita atômica no arquivo
   exclusivo).
5. **Cada carga recheca as permissões** (`require_private`) antes de analisar.
6. `show` imprime apenas o endereço e uma impressão digital de 8 bytes da chave
   pública — nunca material de chave.

`TN_WALLET_PARANOID` (qualquer valor) ativa uma segunda verificação independente:
transações de valor são reassinadas e as assinaturas devem coincidir byte a byte;
transações de governança são reconstruídas e as codificações devem coincidir.
Qualquer divergência é saída 3 e nada é enviado.

---

## 5. O fluxo de envio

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

- **Semântica de nonce**: um nonce obsoleto seria posto no pool e então
  envenenaria o bloco que o inclui. É por isso que um campo `nonce` ou `registered`
  ausente ou digitado errado é uma recusa fatal em vez de um padrão.
- **Testemunha do primeiro gasto**: a chave pública acompanha a transação apenas
  enquanto a conta não está registrada; uma conta registrada a omite.
- **As taxas** são lidas da face `status` do nó; até que a tabela de taxas da
  cadeia seja ativada, são zero. A carteira nunca inventa uma fórmula de taxa.

O pipeline completo — faces RPC, deslocamento de nonce, regra da testemunha,
preimagem de assinatura e a tabela de desfechos de envio — está em
[`docs/TX-FLOW.md`](docs/TX-FLOW.md).

---

## 6. Valores

`tVIDI` é texto decimal, analisado **exatamente** em atoms por aritmética inteira:

- no máximo 9 dígitos fracionários (`1.000000001` é a menor unidade); mais é
  recusado, nunca arredondado;
- sintaxe de expoente / float (`1e30`, `NaN`, `inf`, `-1`) é recusada;
- um valor zero é recusado localmente (o nó o aceitaria e queimaria um nonce);
- qualquer coisa além do suprimento de atoms `u64` é recusada, nunca saturada.

A exibição (`balance`, avisos) é formatada com duas casas decimais, truncada —
apenas uma conveniência de exibição; as transações sempre carregam atoms exatos.

---

## 7. Governança

- `gov-propose <param> <bps>`: os nomes de parâmetro são traduzidos para os ids de
  fio da cadeia; um id numérico (`0`/`1`/`2`) passa **sem julgamento** — validade e
  faixa são julgamento da própria cadeia (via o construtor do SDK), e uma recusa é
  impressa literalmente.
- `gov-vote <proposal-hex32> <yes|no>`: exatamente 32 bytes de hex; qualquer outra
  coisa é uma recusa local.
- `gov-challenge <evidence.json>`: o arquivo deve ser um objeto JSON com
  **exatamente** estas quatro chaves de string, cada uma uma face canônica
  codificada em hex:

  ```json
  { "header_a": "<hex>", "vouch_a": "<hex>",
    "header_b": "<hex>", "vouch_b": "<hex>" }
  ```

  Chaves faltando, chaves extras, hex ruim e faces que não decodificam morrem
  todas localmente, antes de qualquer rede ou assinatura.
- Argumentos malformados são recusados **antes do primeiro RPC**, mesmo quando o
  nó está inalcançável. O que o nó decide — altura de ativação, depósito da
  proposta, regras de propostas abertas, o veredito de equivocação — é impresso
  palavra por palavra, e uma recusa sai com código diferente de zero.

---

## 8. Códigos de saída

| código | gatilho |
|---|---|
| 0 | sucesso (implícito — o comando imprime seu resultado e retorna); a nota "sem resposta de acct" do `balance` é um desfecho de leitura com face de sucesso |
| 1 | keygen recusando sobrescrever; nenhuma resposta `acct` utilizável ao montar uma tx; nó inalcançável no envio; uma transação recusada pelo nó |
| 2 | erros de uso / argumentos — comando desconhecido, aridade errada, uma flag num slot posicional, um valor malformado, um endereço ruim, um parâmetro de governança desconhecido, um id de proposta ruim, JSON de prova não analisável; também uma falha de assinatura que não seja falha de autoverificação, e falha de ingestão de taxa, e a recusa de discagem sem pin em rede somente-TLS (`TN_NODE_PIN` não definido em uma rede que não seja de teste) |
| 3 | a autoverificação falhou (nunca enviamos uma assinatura que não pudemos verificar); divergência na reassinatura paranoica / reconstrução |
| 4 | falhas de face de chave — portão de permissões, arquivo de chave ilegível, conteúdo de chave inválido, arquivo de chave não gravável, arquivo de entrada ilegível, CSPRNG indisponível |

Saídas diferentes de zero significam o que esta tabela diz — um comando falho nunca
imprime sucesso. Invocar `--help` (ou qualquer invocação não reconhecida) imprime a
tabela de comandos no stderr e sai com 2.

---

## 9. Ambiente

| var | padrão | significado |
|---|---|---|
| `TN_WALLET_PARANOID` | não definido | defina com qualquer valor para habilitar as verificações duplas paranoicas (reassinar txs de valor / reconstruir txs de governança; qualquer divergência sai com 3, nada é enviado) |
| `TN_NODE_TLS` | automático | transporte para o RPC do nó: não definido significa TLS em toda rede que não seja de teste e texto plano em `vidi/test`; `1` força TLS, `0` força texto plano (um nó de mainnet recusa texto plano — não existe fallback silencioso) |
| `TN_NODE_PIN` | vazio | impressões digitais de certificado em que a carteira confia, separadas por vírgulas — os primeiros 16 caracteres hexadecimais do SHA-256 sobre o DER completo do certificado do nó. Obrigatório no mainnet: sem ele, todo comando online se recusa a discar (exit 2) |

## 10. Compatibilidade com o nó

- **O mainnet é somente TLS, e a carteira disca com pin ou não disca de forma alguma.** Um nó que não é de teste recusa dialers RPC em texto plano, e a carteira se recusa a discar sem pin: sem `TN_NODE_PIN`, todo comando online sai com 2 e `network vidi/mainnet is TLS-only and TN_NODE_PIN is empty — refusing to dial the node unpinned`. Essa recusa é o design fail-closed funcionando, não um erro para contornar — defina o pin. Cada nó imprime a própria impressão digital na sua linha de inicialização; o valor é estável entre reinícios. Para o relé RPC público (`relay.vidichain.com:9211`) o pin é publicado na página de downloads do vidi-node sob «Mainnet identity — gossip and RPC pins». A GUI carrega a mesma regra — cole a impressão digital no seu campo de pin TLS.
- Superfície de transação: **apenas a face v0.3** (`TxV03` — transferências,
  `lock`/`unlock` de stake, governança). Nós mais antigos recusam a face v0.3 por
  design — fail-closed. A face de fio v0.2 sumiu, corte duro, sem leitura dupla.
- A carteira fala RPC newline-JSON com o nó (`acct`, `pool`, `status`, `submit`) e
  limita cada linha de resposta; uma resposta malformada é um erro tipado, nunca um
  panic.
- As faces offline (`keygen`, `show`, `sign-file`) não precisam de nó.

## 11. Condições de contorno e limitações conhecidas

- A aridade exata se aplica a todos os verbos: `keygen` e `show` recusam
  argumentos excedentes com a face de uso (saída 2), como os verbos online.
- Nomes de dispositivo reservados do Windows (`con`, `nul`, `com1`, …) são
  recusados como caminhos de chave no código de saída da face de chave (4) — uma
  chave "escrita" em NUL desapareceria.
- `sign-file` carrega o arquivo inteiro na memória — não é destinado a pacotes de
  vários GB (use `vidi-models` para esses).
- `balance` trunca a exibição para duas casas decimais; ele também informa
  "note: node gave no acct answer" e sai com **0** para um endereço para o qual o
  nó não tem resposta — o portão fatal de acct com saída 1 se aplica à montagem de
  transações, não à exibição.
- O deslocamento de nonce em voo é de melhor esforço: se o RPC do pool estiver
  indisponível, a carteira avisa e envia com o nonce usado puro (uma colisão é
  então decisão do nó). Qualquer entrada de pool não decodificável é fatal por
  design.
- O endurecimento de chaves no Windows precisa de `USERNAME` e de um sistema de
  arquivos que suporte ACLs; compartilhamentos de rede podem recusar.
- O nó recusa as transações de governança literalmente até que a altura de ativação
  da governança seja definida — a carteira as monta e envia de qualquer forma.

---

## 12. Layout e como o código está organizado

`crates/vidi-wallet/src/main.rs` (um arquivo auditável, ~1600 linhas):

| área | âncoras | responsabilidade |
|---|---|---|
| portão de CLI | `main`, `flag_in_positional`, `usage` | portão Unicode de `args_os`; posicionais em formato de flag recusados; aridade por verbo |
| custódia de chaves | `harden_key_acl`, `birth_harden_and_check`, `cmd_keygen`, `cmd_show`, `cmd_sign_file` | CSPRNG, criação exclusiva, ACL-depois-escrita, zeroize, portão de permissões |
| pipeline de tx | `cmd_online`, `acct_state`, `pool_pending`, `submit_tx`, `submit_signed_tx` | nonce/testemunha, ingestão de taxa, assinatura + autoverificação, classificação do desfecho de envio |
| governança | `cmd_gov`, `gov_param_id`, `parse_proposal_id`, `parse_yes_no`, `parse_evidence_file`, `build_gov_tx` | portões de forma locais; os construtores do SDK detêm todo julgamento da cadeia |
| codificação/matemática | `parse_addr33`, `parse_amount`, `fmt_atoms`, `pk_fingerprint` | decodificação de endereço v0.3, matemática exata de atoms, impressões digitais |
| transporte | `rpc` | RPC newline-JSON limitado; falhas de transporte degradam de forma tipada |

Nota entre workspaces: depende de `tnet-core` do workspace irmão `vidi-node` via um
caminho relativo (válido dentro deste monorepo), e de `vidi-sdk` para os
construtores de taxa e governança.

## 13. Testes

`cargo test -p vidi-wallet` executa os pins unitários (valores, endereços, portão
de nascimento, análise de governança), as regressões de auditoria (faces acct/pool
hostis, argumentos excedentes, valores zero), as famílias de fuzz determinístico
(argumentos de CLI, faces do decodificador) e os pins de recusa do nó falso.

Os dois testes de ponta a ponta adicionalmente conduzem um nó real: eles exigem o
binário `vidid-genesis` construído a partir do repositório
[`vidi-node`](https://github.com/vidichain/vidi-node)
(`cargo build -p tnet-node --bin vidid-genesis`), fornecido via
`VIDID_GENESIS_EXE=<path>`. Sem essa variável de ambiente, os dois testes e2e
falham por design com instruções de build — eles nunca são um pulo silencioso.

## 14. Pacotes de release

`tools/make_release_packages.ps1` (Windows) e `tools/make_release_packages.sh`
(Linux) produzem cada um um instalador a partir de um build de release simples:

- `vidi-wallet-<version>-x64.msi` — banco de dados do Windows Installer (x64),
  instala em `Program Files\vidi-wallet` via um assistente padrão.
- `vidi-wallet_<version>-1_amd64.deb` — pacote Debian (amd64), instala
  `/usr/bin/vidi-wallet` mais a documentação em `/usr/share/doc/vidi-wallet/`.

Cada instalador inclui um `BUILD-INFO.txt` (commit do git, versões da toolchain)
para que cada download possa ser rastreado até a árvore exata que o construiu. O
binário da carteira é totalmente autossuficiente para suas faces offline (`keygen`,
`show`, `sign-file`); as faces respaldadas pelo nó (`balance`, `send`, `lock`,
`unlock`, governança) adicionalmente precisam de um nó de pelo menos v0.3 do
[`vidi-node`](../vidi-node/), que deliberadamente não é empacotado.

Os tokens da testnet não têm valor.

## Licença

Apache-2.0 — ver [`LICENSE`](LICENSE).

**Se você usar este código**, a Apache-2.0 permite usá-lo, modificá-lo e
redistribuí-lo — inclusive em produtos de código fechado e comerciais — sem
publicar suas próprias mudanças. Em troca, mantenha a atribuição visível:
distribua o [`LICENSE`](LICENSE) junto com o código, conserve os avisos de
copyright/SPDX nos arquivos-fonte e marque os arquivos que você alterou. Você não
precisa creditar o VIDI na interface ou no marketing do seu produto; a obrigação
recai sobre o código distribuído. Você não pode usar o nome ou o logo do VIDI como
se seu produto fosse oficial.
