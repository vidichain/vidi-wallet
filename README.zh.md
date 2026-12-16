# vidi-wallet — VIDI 的后量子钱包

**语言：** [English](README.md) · [العربية](README.ar.md) · [Deutsch](README.de.md) · [Ελληνικά](README.el.md) · [Español](README.es.md) · [Français](README.fr.md) · [עברית](README.he.md) · [Hrvatski](README.hr.md) · [Bahasa Indonesia](README.id.md) · [Italiano](README.it.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Português](README.pt.md) · [Română](README.ro.md) · [Русский](README.ru.md) · [Slovenčina](README.sk.md) · [Svenska](README.sv.md) · [Türkçe](README.tr.md) · [简体中文](README.zh.md)

> 翻译基线：已于 2026-12-17 与 [README.md](README.md) 同步；以英文正典为准。

**用 ML-DSA-87（FIPS 204）密钥持有和转移 VIDI**——整个技术栈中没有任何  
ECDSA。这是 VIDI 公平发射项目的钱包应用；它所通信的节点位于兄弟仓库  
[`vidi-node`](https://github.com/vidichain/vidi-node)  
。

它是一个小巧、可审计的命令行工具：密钥生成与保管、余额查询、转账、质押锁仓/解锁，以及三个治理动词（提案  
、投票、质疑）。每笔交易都会在哪怕一个字节到达节点之前，先在本地构建、签名并自校验。

---

## 1. 概念

| 术语 | 含义 |
|---|---|
| **key file** | 磁盘上 4896 字节的 ML-DSA-87 私钥，所有者私有（Unix 上 `0600`，Windows 上仅用户可用的 ACL） |
| **address** | `vidi1` + 66 个十六进制字符 = 版本字节 `0x01` + `sha256(public key)` 的前 32 字节；线上为 33 字节 |
| **tVIDI / atoms** | 显示单位与整数基本单位：`1 tVIDI = 10^9 atoms`。所有算术均为整数；金额精确解析 |
| **nonce** | v0.3 的每账户计数器。仅当 `tx.nonce` 等于账户的**已用 nonce**（从 `acct` 计数）时交易才有效 |
| **registered** | 账户是否曾经发送过。未注册账户的**首次花费必须携带其公钥**（“见证”） |
| **lock / unlock** | 质押锁仓 / 质押解锁交易（无收款方字段） |
| **governance** | 提议参数变更、对提案投票，或提交 vouch 双签证据。从第一天起线上格式即有效，但节点在治理激活高度设定之前会拒绝它们 |
| **vouch** | 验证者对区块头的签名（双签证据提交两个冲突的区块头 + 它们的 vouch） |

地址不带校验和，因此单字符笔误无法在本地检测。`send` 在接触网络之前会把收款方回显到  
stderr——请与你复制来源进行比对。

---

## 2. 快速开始——从密钥到首次花费再到治理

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

密钥文件是机密——永远不要提交它们（`.gitignore` 排除了 `*.key`）。

在本机之外连接节点时，主网走的是钉扎 TLS——先把 `TN_NODE_PIN` 设好，再把钱包指向远程节点（参见 §10）。

---

## 3. 命令

| 命令 | 作用 |
|---|---|
| `keygen <key-file>` | 生成密钥（拒绝覆盖；在密钥字节存在之前先加固文件） |
| `show <key-file>` | 打印 `vidi1…` 地址和公钥指纹 |
| `balance <key-file> <node>` | 通过节点的 `acct` RPC 获取链尖 + 余额 / 锁仓 / 已用 nonce / 注册状态 |
| `send <key-file> <node> <to> <tVIDI>` | 转账到 `vidi1…` 地址 |
| `lock <key-file> <node> <tVIDI>` | 提交质押锁仓交易 |
| `unlock <key-file> <node> <tVIDI>` | 提交质押解锁交易 |
| `gov-propose <key-file> <node> <param> <bps>` | 提议治理参数变更（`param` = `vouch-slash-bps` / `challenger-share-bps` / `missed-vouch-penalty-bps`，或 id `0`/`1`/`2`） |
| `gov-vote <key-file> <node> <proposal-hex32> <yes\|no>` | 对开放提案投票（提案 id 即 propose 交易 id） |
| `gov-challenge <key-file> <node> <evidence.json>` | 提交 vouch 双签证据 |
| `sign-file <key-file> <file>` | 对文件字节的分离式 ML-DSA-87 签名（base64） |

参数语法：动词之后的每个槽位都是**位置参数**；形似标志的 token 会被大声拒绝，而不会落进槽位。  
在线动词还会检查**精确元数**——多余的参数是错误，绝不会被静默丢弃。

`sign-file` 打印 `signer_pk_sha256_16=` 和  
`signature_b64=`。它面向发布清单和审计制品（它会将整个文件读入内存）。

---

## 4. 密钥保管模型

1. **种子**来自 OS CSPRNG（`getrandom`）；种子在密钥扩展后立即清零，私钥在每  
   条路径上都搭载于 `Zeroizing` 缓冲区。  
2. **排他创建**——`keygen` 用 `create_new` 创建文件；已存在的密钥（或竞争  
   的 keygen）会得到大声拒绝，绝不会被覆盖。  
3. **先加固，再证明**——空文件的 ACL 被加固（Windows `icacls`，Unix  
   `0600`），然后通过之后每条命令都会使用的同一权限闸门检查。不是所有者私有的新密钥会被删除，  
   keygen 失败；如果删除本身失败，消息会如实说明。  
4. **只有到这时**密钥字节才接触磁盘（原子写入排他文件）。  
5. **每次加载都会在解析前重新检查权限**（`require_private`）。  
6. `show` 只打印地址和公钥的 8 字节指纹——绝不打印密钥材料。

`TN_WALLET_PARANOID`（任意值）会开启第二个独立检查：价值交易会被重新签名，且签名必须  
逐字节匹配；治理交易会被重建，且编码必须匹配。任何分歧都是退出 3，且不会提交任何内容。

---

## 5. 发送流程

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

说明：

- **Nonce 语义**：陈旧的 nonce 会被放进内存池，然后毒化包含它的区块。这就是为什么缺失  
  或拼错的 `nonce` 或 `registered` 字段是致命拒绝，而不是默认值。  
- **首次花费见证**：公钥仅在账户未注册时随交易携带；已注册账户会省略它。  
- **费用**从节点的 `status` 面读取；在链的费用表激活之前，费用为零。钱包从不自行发明费用  
  公式。

完整管线——RPC 面、nonce 偏移、见证规则、签名预像和提交结果表——见  
[`docs/TX-FLOW.md`](docs/TX-FLOW.md)。

---

## 6. 金额

`tVIDI` 是十进制文本，通过整数运算**精确**解析为 atoms：

- 最多 9 位小数（`1.000000001` 是最小单位）；更多位会被拒绝，绝不四舍五入；  
- 指数 / 浮点语法（`1e30`、`NaN`、`inf`、`-1`）会被拒绝；  
- 零金额在本地被拒绝（节点会接受它并烧掉一个 nonce）；  
- 超出 `u64` atom 供应量的任何值都会被拒绝，绝不饱和。

显示（`balance`、警告）格式化为两位小数，截断——仅是显示便利；交易始终携带精确 atoms。

---

## 7. 治理

- `gov-propose <param> <bps>`：参数名会被翻译为链的线格式 id；数字 id  
  （`0`/`1`/`2`）会**不加评判**地通过——有效性与范围是链自身的判断（经由 SDK 构建  
  器），拒绝会逐字打印。  
- `gov-vote <proposal-hex32> <yes|no>`：恰好 32 字节的十六进制  
  ；其他任何内容都是本地拒绝。  
- `gov-challenge <evidence.json>`：文件必须是 JSON 对象，  
  **恰好**包含这四个字符串键，每个都是十六进制编码的规范面：

  ```json
  { "header_a": "<hex>", "vouch_a": "<hex>",
    "header_b": "<hex>", "vouch_b": "<hex>" }
  ```

缺失键、多余键、坏十六进制以及无法解码的面都会在本地失败，先于任何网络或签名。  
- 格式错误的参数会在**第一次 RPC 之前**被拒绝，即使节点不可达。节点决定的内容——激活高度、提  
  案押金、开放提案规则、双签裁决——会逐字打印，拒绝以非零退出。

---

## 8. 退出码

| 码 | 触发条件 |
|---|---|
| 0 | 成功（隐式——命令打印结果并返回）；`balance` 的“无 acct 应答”提示是成功面的只读结果 |
| 1 | keygen 拒绝覆盖；构建交易时没有可用的 `acct` 应答；提交时节点不可达；交易被节点拒绝 |
| 2 | 用法 / 参数错误——未知命令、元数错误、位置槽中出现标志、金额格式错误、地址错误、未知治理参数、提案 id 错误、证据 JSON 无法解析；还有非自校验失败的签名失败，以及费用摄入失败；以及仅 TLS 网络对未带 pin 拨号的拒绝（非测试网络上未设置 `TN_NODE_PIN`） |
| 3 | 自校验失败（绝不交付我们无法验证的签名）；偏执双重签名 / 重建不匹配 |
| 4 | 密钥面失败——权限闸门、密钥文件不可读、密钥内容无效、密钥文件不可写、输入文件不可读、CSPRNG 不可用 |

非零退出意味着此表所述——失败的命令绝不会打印成功。调用 `--help`（或任何无法识别的调用）会把命  
令表打印到 stderr 并以 2 退出。

---

## 9. 环境

| 变量 | 默认 | 含义 |
|---|---|---|
| `TN_WALLET_PARANOID` | 未设置 | 设为任意值以启用偏执双重检查（重新签名价值交易 / 重建治理交易；任何分歧以 3 退出，不提交任何内容） |
| `TN_NODE_TLS` | 自动 | 节点 RPC 的传输方式：不设置时，所有非测试网络一律 TLS，`vidi/test` 走明文；`1` 强制 TLS，`0` 强制明文（主网节点拒绝明文——没有静默回退） |
| `TN_NODE_PIN` | 空 | 钱包信任的证书指纹列表，逗号分隔——即节点证书完整 DER 的 SHA-256 的前 16 个十六进制字符。主网上必填：不设置时，所有在线命令都拒绝拨号（退出码 2） |

## 10. 节点兼容性

- **主网只走 TLS，钱包要么带 pin 拨号、要么直接拒绝。** 非测试节点拒绝明文 RPC 拨号，钱包也拒绝无 pin 拨号：没有 `TN_NODE_PIN` 时，所有在线命令都以 2 退出，报错 `network vidi/mainnet is TLS-only and TN_NODE_PIN is empty — refusing to dial the node unpinned`。这个拒绝是 fail-closed 设计在起作用，不是可以绕过的错误——去设置 pin。每个节点会在启动行打印自己的指纹，该值跨重启保持稳定。公共 RPC 中继（`relay.vidichain.com:9211`）的 pin 发布在 vidi-node 下载页的「Mainnet identity — gossip and RPC pins」条目下。GUI 遵循同样的规则——把指纹粘贴进它的 TLS pin 输入框。
- 交易面：**仅 v0.3 面**（`TxV03`——转账、质押 `lock`/`unlock`、治理  
  ）。旧节点按设计拒绝 v0.3 面——fail-closed。v0.2 线格式面已移除，硬切换，无双  
  重读取。  
- 钱包与节点使用换行 JSON RPC（`acct`、`pool`、`status`、`submit`  
  ），并对每个响应行设定上限；格式错误的响应是类型化错误，绝不是 panic。  
- 离线的面（`keygen`、`show`、`sign-file`）不需要节点。

## 11. 边界条件与已知限制

- 精确元数适用于每个动词：`keygen` 和 `show` 会以用法面（退出 2）拒绝多余参数，与在线动词一样。
- Windows 保留设备名（`con`、`nul`、`com1`、……）作为密钥路径会以密钥面退出码（4）被拒绝——一把“写入”NUL 的密钥会消失。
- `sign-file` 会把整个文件加载进内存——不适用于多 GB 的包（那些请用  
  `vidi-models`）。  
- `balance` 将显示截断为两位小数；对于节点没有答案的地址，它还会报告 "note: node  
  gave no acct answer" 并以 **0** 退出——致命的 exit-1 acct  
  闸门适用于交易构建，而不是显示。  
- 在途 nonce 偏移是尽力而为的：如果 pool RPC 不可用，钱包会警告并用裸的已用  
  nonce 提交（此时冲突是节点的决定）。任何无法解码的 pool 条目按设计是致命的。  
- Windows 密钥加固需要 `USERNAME` 和支持 ACL 的文件系统；网络共享可能会拒绝。  
- 治理交易在治理激活高度设定之前会被节点逐字拒绝——钱包仍然会照常构建并提交它们。

---

## 12. 布局与代码组织

`crates/vidi-wallet/src/main.rs`（一个可审计的文件，约 1600 行）：

| 区域 | 锚点 | 职责 |
|---|---|---|
| CLI 闸门 | `main`, `flag_in_positional`, `usage` | `args_os` Unicode 闸门；形似标志的位置参数被拒绝；每动词元数 |
| 密钥保管 | `harden_key_acl`, `birth_harden_and_check`, `cmd_keygen`, `cmd_show`, `cmd_sign_file` | CSPRNG、排他创建、先 ACL 后写入、清零、权限闸门 |
| tx 管线 | `cmd_online`, `acct_state`, `pool_pending`, `submit_tx`, `submit_signed_tx` | nonce/见证、费用摄入、签名 + 自校验、提交结果分类 |
| 治理 | `cmd_gov`, `gov_param_id`, `parse_proposal_id`, `parse_yes_no`, `parse_evidence_file`, `build_gov_tx` | 本地形状闸门；SDK 构建器拥有每一项链判断 |
| 编码/数学 | `parse_addr33`, `parse_amount`, `fmt_atoms`, `pk_fingerprint` | v0.3 地址解码、精确 atom 数学、指纹 |
| 传输 | `rpc` | 有界换行 JSON RPC；传输失败以类型化方式降级 |

跨工作区说明：通过相对路径依赖兄弟 `vidi-node` 工作区中的 `tnet-core`（在此  
monorepo 内有效），并在费用和治理构建器上依赖 `vidi-sdk`。

## 13. 测试

`cargo test -p vidi-wallet` 运行单元钉（金额、地址、诞生闸门、治理解析）、审  
计回归（敌意 acct/pool 面、多余参数、零金额）、确定性模糊家族（CLI 参数、解码器面）以及假  
节点拒绝钉。

两个端到端测试还会驱动真实节点：它们需要从  
[`vidi-node`](https://github.com/vidichain/vidi-node)  
仓库构建的 `vidid-genesis` 二进制（  
`cargo build -p tnet-node --bin vidid-genesis`），并通过  
`VIDID_GENESIS_EXE=<path>` 提供。没有该环境变量时，两个 e2e 测试会按设计  
失败并给出构建说明——它们绝不会被静默跳过。

## 14. 发布包

`tools/make_release_packages.ps1`（Windows）和  
`tools/make_release_packages.sh`（Linux）各自从普通发布构建生成一个  
安装程序：

- `vidi-wallet-<version>-x64.msi` — Windows  
  Installer 数据库（x64），通过标准向导安装到  
  `Program Files\vidi-wallet`。  
- `vidi-wallet_<version>-1_amd64.deb` — Debian 包（  
  amd64），安装 `/usr/bin/vidi-wallet` 以及  
  `/usr/share/doc/vidi-wallet/` 下的文档。

每个安装程序都附带 `BUILD-INFO.txt`（git 提交、工具链版本），以便每次下载都能追溯到  
构建它的确切源码树。钱包二进制对其离线面（`keygen`、`show`、`sign-file`）完全自  
包含；节点支持的面（`balance`、`send`、`lock`、`unlock`、治理）额外需要来自  
[`vidi-node`](../vidi-node/) 的至少 v0.3 节点，该节点故意不打包。

测试网代币没有任何价值。

## 许可证

Apache-2.0——见 [`LICENSE`](LICENSE)。

**如果你使用本代码**，Apache-2.0 允许你使用、修改和再分发它——包括在闭源和商业产品中——  
而无需公开你自己的改动。作为回报，请保持署名可见：随代码附带 [`LICENSE`](LICENSE)，  
在源文件中保留版权/SPDX 声明，并标注你改动的文件。你不必在产品 UI 或营销中致谢 VIDI；义务  
附着于被分发的代码。你不得使用 VIDI 名称或标志，仿佛你的产品是官方的。
