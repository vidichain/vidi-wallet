# vidi-wallet — VIDI のポスト量子ウォレット

**言語：** [English](README.md) · [العربية](README.ar.md) · [Deutsch](README.de.md) · [Ελληνικά](README.el.md) · [Español](README.es.md) · [Français](README.fr.md) · [עברית](README.he.md) · [Hrvatski](README.hr.md) · [Bahasa Indonesia](README.id.md) · [Italiano](README.it.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Português](README.pt.md) · [Română](README.ro.md) · [Русский](README.ru.md) · [Slovenčina](README.sk.md) · [Svenska](README.sv.md) · [Türkçe](README.tr.md) · [简体中文](README.zh.md)

> 翻訳ベースライン：2026-12-17 に [README.md](README.md) と同期済み。英語の正典が優先です。

**ML-DSA-87（FIPS 204）鍵で VIDI を保管し、移動する**——スタックのどこにも  
ECDSA はありません。これは VIDI フェアローンチプロジェクトのウォレットアプリケーションです。通信する  
ノードは兄弟リポジトリ  
[`vidi-node`](https://github.com/vidichain/vidi-node) にあ  
ります。

小さく監査可能なコマンドラインツールです。鍵生成と保管、残高照会、送金、ステークのロック/アンロック、そして三つ  
のガバナンス動詞（提案、投票、異議申し立て）を提供します。すべてのトランザクションは、1 バイトでもノードに届く  
前に、ローカルで構築・署名・自己検証されます。

---

## 1. 概念

| 用語 | 意味 |
|---|---|
| **key file** | ディスク上の 4896 バイトの ML-DSA-87 秘密鍵。所有者専用（Unix では `0600`、Windows ではユーザー専用 ACL） |
| **address** | `vidi1` + 66 桁の 16 進 = バージョンバイト `0x01` + `sha256(public key)` の先頭 32 バイト。ワイヤ上では 33 バイト |
| **tVIDI / atoms** | 表示単位と整数基本単位：`1 tVIDI = 10^9 atoms`。すべての演算は整数で、金額は正確にパースされる |
| **nonce** | v0.3 のアカウントごとのカウンター。`tx.nonce` がアカウントの**使用済み nonce**（`acct` から数える）と等しい場合にのみ tx は有効 |
| **registered** | アカウントがこれまでに送信したことがあるか。未登録アカウントの**最初の支出は公開鍵（「ウィットネス」）を携帯しなければならない** |
| **lock / unlock** | ステークロック / ステークアンロックのトランザクション（受取人フィールドなし） |
| **governance** | パラメータ変更の提案、提案への投票、または vouch 二重署名証拠の提出。初日からワイヤ上有効だが、ノードはガバナンス有効化高が設定されるまで拒否する |
| **vouch** | バリデータによるブロックヘッダーへの署名（二重署名証拠は二つの矛盾するヘッダーとその vouch をコミットする） |

アドレスはチェックサムを持たないため、1 文字の誤字はローカルで検出できません。`send` はネットワークに触  
れる前に受取人を stderr にエコーします——コピー元と比較してください。

---

## 2. クイックスタート — 鍵から最初の支出、そしてガバナンスへ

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

鍵ファイルは秘密です——決してコミットしないでください（`.gitignore` が `*.key` を除外しま  
す）。

マシンの外にあるノードへの接続は、メインネットではピン留めされた TLS に頼ります——ウォレットをリモートノードに向ける前に `TN_NODE_PIN` を設定してください（§10 を参照）。

---

## 3. コマンド

| コマンド | 内容 |
|---|---|
| `keygen <key-file>` | 鍵を生成する（上書きを拒否し、鍵バイトが存在する前にファイルを強化する） |
| `show <key-file>` | `vidi1…` アドレスと公開鍵フィンガープリントを表示する |
| `balance <key-file> <node>` | ノードの `acct` RPC 経由でチェーン先端 + 残高 / ロック中 / 使用済み nonce / 登録状態を取得する |
| `send <key-file> <node> <to> <tVIDI>` | `vidi1…` アドレスへ送金する |
| `lock <key-file> <node> <tVIDI>` | ステークロックトランザクションを提出する |
| `unlock <key-file> <node> <tVIDI>` | ステークアンロックトランザクションを提出する |
| `gov-propose <key-file> <node> <param> <bps>` | ガバナンスパラメータ変更を提案する（`param` = `vouch-slash-bps` / `challenger-share-bps` / `missed-vouch-penalty-bps`、または id `0`/`1`/`2`） |
| `gov-vote <key-file> <node> <proposal-hex32> <yes\|no>` | オープンな提案に投票する（提案 id は propose tx id） |
| `gov-challenge <key-file> <node> <evidence.json>` | vouch 二重署名証拠を提出する |
| `sign-file <key-file> <file>` | ファイルのバイトに対する分離型 ML-DSA-87 署名（base64） |

引数の文法：動詞以降の各スロットは**位置引数**です。フラグ状のトークンはスロットに落ちるのではなく、明示的に  
拒否されます。オンライン動詞は**正確なアリティ**も検査します——余分な引数はエラーであり、決して黙って捨てら  
れません。

`sign-file` は `signer_pk_sha256_16=` と `signature_b64=`  
を出力します。リリースマニフェストと監査成果物向けです（ファイル全体をメモリに読み込みます）。

---

## 4. 鍵の保管モデル

1. **シード**は OS の CSPRNG（`getrandom`）から取得します。シードは鍵拡張の直後にゼ  
   ロ化され、秘密鍵はすべての経路で `Zeroizing` バッファに載ります。  
2. **排他的作成**——`keygen` は `create_new` でファイルを作成します。既存の鍵（ま  
   たは競合する keygen）は明示的に拒否され、決して上書きされません。  
3. **まず強化し、次に証明する**——空ファイルの ACL を強化し（Windows `icacls`  
   、Unix `0600`）、その後、以降のすべてのコマンドが使う同じ権限ゲートで検査します。所有者専用でな  
   い新しい鍵は削除され、keygen は失敗します。削除自体が失敗した場合、メッセージは正直です。  
4. **その後に初めて**鍵バイトがディスクに触れます（排他ファイルへのアトミック書き込み）。  
5. **すべてのロードはパース前に権限を再検査します**（`require_private`）。  
6. `show` はアドレスと公開鍵の 8 バイトフィンガープリントのみを出力します——鍵素材は決して出力しま  
   せん。

`TN_WALLET_PARANOID`（任意の値）は第二の独立した検査を有効にします。価値トランザクションは再  
署名され、署名はバイト単位で一致しなければなりません。ガバナンストランザクションは再構築され、エンコーディングは  
一致しなければなりません。相違は終了コード 3 で、何も提出されません。

---

## 5. 送信パイプライン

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

注記：

- **nonce の意味**：古い nonce はプールされ、それを含むブロックを汚染します。だからこそ、欠落  
  または誤入力の `nonce` / `registered` フィールドはデフォルトではなく致命的な拒否なの  
  です。  
- **初回支出のウィットネス**：公開鍵はアカウントが未登録の間だけトランザクションに載ります。登録済みアカウ  
  ントは省略します。  
- **手数料**はノードの `status` 面から読み取ります。チェーンの手数料表が有効になるまでゼロです。  
  ウォレットが独自に手数料式を発明することはありません。

完全なパイプライン——RPC 面、nonce オフセット、ウィットネス規則、署名プリイメージ、提出結果表——は  
[`docs/TX-FLOW.md`](docs/TX-FLOW.md) にあります。

---

## 6. 金額

`tVIDI` は 10 進テキストで、整数演算によって**正確に** atoms にパースされます。

- 小数は最大 9 桁（`1.000000001` が最小単位）。それ以上は拒否され、決して丸められません。  
- 指数 / 浮動小数点構文（`1e30`、`NaN`、`inf`、`-1`）は拒否されます。  
- ゼロ金額はローカルで拒否されます（ノードは受け入れて nonce を焼却してしまうため）。  
- `u64` の atom 供給量を超えるものは拒否され、決して飽和しません。

表示（`balance`、警告）は小数 2 桁に切り捨てて整形されます——表示上の便宜にすぎません。トランザクシ  
ョンは常に正確な atoms を運びます。

---

## 7. ガバナンス

- `gov-propose <param> <bps>`：パラメータ名はチェーンのワイヤ id に変換されます  
  。数値 id（`0`/`1`/`2`）は**判定されずに**通過します——有効性と範囲はチェーン自身の判断で  
  あり（SDK ビルダー経由）、拒否はそのまま出力されます。  
- `gov-vote <proposal-hex32> <yes|no>`：ちょうど 32 バイトの 16 進  
  。それ以外はローカル拒否です。  
- `gov-challenge <evidence.json>`：ファイルは、**ちょうど**次の四つの文字列  
  キーを持つ JSON オブジェクトでなければならず、それぞれが 16 進エンコードされた正規面です。

  ```json
  { "header_a": "<hex>", "vouch_a": "<hex>",
    "header_b": "<hex>", "vouch_b": "<hex>" }
  ```

キーの欠落、余分なキー、不正な 16 進、デコードできない面はすべて、ネットワークや署名の前にローカルで失敗しま  
す。  
- 不正な引数は、ノードが到達不能な場合でも、**最初の RPC の前に**拒否されます。ノードが決定するもの  
  ——有効化高、提案デポジット、オープン提案ルール、二重署名の評決——は一言一句そのまま出力され、拒否は非ゼロ  
  で終了します。

---

## 8. 終了コード

| コード | トリガー |
|---|---|
| 0 | 成功（暗黙——コマンドは結果を出力して戻る）。`balance` の「acct 応答なし」注記は成功面の読み取り専用結果 |
| 1 | keygen の上書き拒否。tx 構築時に使用可能な `acct` 応答がない。提出時にノードへ到達不能。ノードに拒否されたトランザクション |
| 2 | 使用法 / 引数エラー——未知のコマンド、誤ったアリティ、位置スロット内のフラグ、不正な金額、不正なアドレス、未知のガバナンスパラメータ、不正な提案 id、パース不能な証拠 JSON。さらに自己検証失敗ではない署名失敗、および手数料取り込み失敗、および TLS 専用ネットワークでのピンなしダイヤル拒否（非テストネットワークで `TN_NODE_PIN` が未設定） |
| 3 | 自己検証の失敗（検証できない署名は決して出荷しない）。偏執的な二重署名 / 再構築の不一致 |
| 4 | 鍵面の失敗——権限ゲート、読めない鍵ファイル、不正な鍵内容、書き込めない鍵ファイル、読めない入力ファイル、CSPRNG 利用不可 |

非ゼロの終了はこの表が示すとおりです——失敗したコマンドが成功を出力することは決してありません。`--help`  
（または認識できない呼び出し）はコマンド表を stderr に出力し、終了コード 2 で終わります。

---

## 9. 環境

| 変数 | デフォルト | 意味 |
|---|---|---|
| `TN_WALLET_PARANOID` | 未設定 | 任意の値に設定すると偏執的な二重チェックを有効化（価値 tx の再署名 / ガバナンス tx の再構築。相違は終了コード 3、何も提出されない） |
| `TN_NODE_TLS` | 自動 | ノード RPC のトランスポート：未設定なら非テストネットワークはすべて TLS、`vidi/test` は平文。`1` は TLS を強制、`0` は平文を強制（メインネットのノードは平文を拒否します——静かなフォールバックは存在しません） |
| `TN_NODE_PIN` | 空 | ウォレットが信頼する証明書フィンガープリントのカンマ区切りリスト——ノード証明書の完全な DER に対する SHA-256 の先頭 16 桁の 16 進文字。メインネットでは必須：未設定ならすべてのオンラインコマンドはダイヤルを拒否します（終了コード 2） |

## 10. ノード互換性

- **メインネットは TLS のみ、ウォレットはピン留めでダイヤルするか、まったくダイヤルしません。** 非テストノードは平文 RPC ダイヤラを拒否し、ウォレットもピンなしのダイヤルを拒否します：`TN_NODE_PIN` がなければ、すべてのオンラインコマンドは終了コード 2 で `network vidi/mainnet is TLS-only and TN_NODE_PIN is empty — refusing to dial the node unpinned` を出して終了します。この拒否は fail-closed 設計が正しく働いているのであって、回避すべきエラーではありません——ピンを設定してください。各ノードは起動行に自分のフィンガープリントを印字し、その値は再起動しても変わりません。公開 RPC リレー（`relay.vidichain.com:9211`）のピンは、vidi-node のダウンロードページの「Mainnet identity — gossip and RPC pins」に掲載されています。GUI も同じ規則に従います——フィンガープリントを GUI の TLS ピン欄に貼り付けてください。
- トランザクション面：**v0.3 面のみ**（`TxV03`——送金、ステーク `lock`/  
  `unlock`、ガバナンス）。古いノードは設計上 v0.3 面を拒否します——フェイルクローズド。v0.2  
  ワイヤ面は廃止され、ハードカットで、デュアルリードはありません。  
- ウォレットはノードと改行 JSON RPC（`acct`、`pool`、`status`、`submit`）  
  で話し、すべての応答行を有界にします。不正な応答は型付きエラーであり、決してパニックではありません。  
- オフライン面（`keygen`、`show`、`sign-file`）はノードを必要としません。

## 11. 境界条件と既知の制限

- 正確なアリティはすべての動詞に適用されます。`keygen` と `show` は、オンライン動詞と同様に、余分な引数を使用法面（終了コード 2）で拒否します。
- Windows の予約デバイス名（`con`、`nul`、`com1`、…）は鍵パスとして鍵面の終了コード（4）で拒否されます——NUL に「書き込まれた」鍵は消えてしまうからです。
- `sign-file` はファイル全体をメモリに読み込みます——数 GB のパック向けではありません（それら  
  には `vidi-models` を使用してください）。  
- `balance` は表示を小数 2 桁に切り捨てます。また、ノードに答えがないアドレスについては  
  "note: node gave no acct answer" を報告し、**0** で終了します——致命  
  的な exit-1 acct ゲートはトランザクション構築に適用され、表示には適用されません。  
- 進行中 nonce オフセットはベストエフォートです。プール RPC が利用できない場合、ウォレットは警告し  
  、裸の使用済み nonce で提出します（その場合の衝突はノードの判断です）。デコードできないプールエントリ  
  は設計上致命的です。  
- Windows の鍵強化には `USERNAME` と ACL をサポートするファイルシステムが必要です。ネ  
  ットワーク共有は拒否する場合があります。  
- ガバナンストランザクションは、ガバナンス有効化高が設定されるまでノードによってそのまま拒否されます——ウォレ  
  ットはそれでも同じように構築して提出します。

---

## 12. レイアウトとコード構成

`crates/vidi-wallet/src/main.rs`（監査可能な単一ファイル、約 1600 行）：

| 領域 | アンカー | 責務 |
|---|---|---|
| CLI ゲート | `main`, `flag_in_positional`, `usage` | `args_os` Unicode ゲート。フラグ状の位置引数を拒否。動詞ごとのアリティ |
| 鍵保管 | `harden_key_acl`, `birth_harden_and_check`, `cmd_keygen`, `cmd_show`, `cmd_sign_file` | CSPRNG、排他作成、ACL 後に書き込み、ゼロ化、権限ゲート |
| tx パイプライン | `cmd_online`, `acct_state`, `pool_pending`, `submit_tx`, `submit_signed_tx` | nonce/ウィットネス、手数料取り込み、署名 + 自己検証、提出結果の分類 |
| ガバナンス | `cmd_gov`, `gov_param_id`, `parse_proposal_id`, `parse_yes_no`, `parse_evidence_file`, `build_gov_tx` | ローカル形状ゲート。チェーン判断はすべて SDK ビルダーが担う |
| エンコード/数学 | `parse_addr33`, `parse_amount`, `fmt_atoms`, `pk_fingerprint` | v0.3 アドレスデコード、正確な atom 演算、フィンガープリント |
| トランスポート | `rpc` | 有界の改行 JSON RPC。トランスポート失敗は型付きで降格 |

クロスワークスペース注記：兄弟 `vidi-node` ワークスペースの `tnet-core` に相対パスで依  
存し（このモノレポ内で有効）、手数料とガバナンスのビルダーのために `vidi-sdk` に依存します。

## 13. テスト

`cargo test -p vidi-wallet` はユニットピン（金額、アドレス、誕生ゲート、ガバナンスパ  
ース）、監査リグレッション（敵対的 acct/pool 面、余分な引数、ゼロ金額）、決定論的ファズファミリー（  
CLI 引数、デコーダ面）、およびフェイクノード拒否ピンを実行します。

二つのエンドツーエンドテストはさらに実際のノードを駆動します。  
[`vidi-node`](https://github.com/vidichain/vidi-node) リポ  
ジトリからビルドした `vidid-genesis` バイナリ（  
`cargo build -p tnet-node --bin vidid-genesis`）が必要で、  
`VIDID_GENESIS_EXE=<path>` 経由で提供します。この環境変数がない場合、二つの e2e  
テストはビルド手順を示して設計上失敗します——決して静かなスキップにはなりません。

## 14. リリースパッケージ

`tools/make_release_packages.ps1`（Windows）と  
`tools/make_release_packages.sh`（Linux）はそれぞれ、通常のリリースビルドか  
ら一つのインストーラーを生成します。

- `vidi-wallet-<version>-x64.msi` — Windows Installer デー  
  タベース（x64）。標準ウィザードで `Program Files\vidi-wallet` にインストール  
  します。  
- `vidi-wallet_<version>-1_amd64.deb` — Debian パッケージ（  
  amd64）。`/usr/bin/vidi-wallet` と  
  `/usr/share/doc/vidi-wallet/` 以下のドキュメントをインストールします。

すべてのインストーラーは `BUILD-INFO.txt`（git コミット、ツールチェーンのバージョン）を同梱  
し、各ダウンロードをそれをビルドした正確なツリーに追跡できるようにします。ウォレットバイナリはオフライン面（  
`keygen`、`show`、`sign-file`）については完全に自己完結しています。ノード支援の面（  
`balance`、`send`、`lock`、`unlock`、ガバナンス）はさらに  
[`vidi-node`](../vidi-node/) の少なくとも v0.3 のノードを必要とし、これは意図  
的に同梱されていません。

テストネットのトークンには価値がありません。

## ライセンス

Apache-2.0——[`LICENSE`](LICENSE) を参照。

**このコードを使用する場合**、Apache-2.0 はあなたに使用、変更、再配布を許可します——クローズドソ  
ースや商用製品での利用も含み——あなた自身の変更を公開する必要はありません。その代わりに、帰属表示を可視のまま保  
ってください。コードとともに [`LICENSE`](LICENSE) を配布し、ソースファイル内の著作権  
/SPDX 表示を保持し、変更したファイルを明示してください。製品 UI やマーケティングで VIDI にクレジ  
ットする必要はありません。義務は配布されるコードに付随します。あなたの製品が公式であるかのように VIDI の名  
称やロゴを使用してはなりません。
