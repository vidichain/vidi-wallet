# vidi-wallet — VIDI의 포스트 양자 지갑

**언어:** [English](README.md) · [العربية](README.ar.md) · [Deutsch](README.de.md) · [Ελληνικά](README.el.md) · [Español](README.es.md) · [Français](README.fr.md) · [עברית](README.he.md) · [Hrvatski](README.hr.md) · [Bahasa Indonesia](README.id.md) · [Italiano](README.it.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Português](README.pt.md) · [Română](README.ro.md) · [Русский](README.ru.md) · [Slovenčina](README.sk.md) · [Svenska](README.sv.md) · [Türkçe](README.tr.md) · [简体中文](README.zh.md)

> 번역 기준선: 2026-12-17에 [README.md](README.md)와 동기화되었으며, 영어 정본이 우선합니다.

**ML-DSA-87(FIPS 204) 키로 VIDI를 보관하고 이동합니다** — 스택 어디에도  
ECDSA는 없습니다. 이것은 VIDI 공정 출시 프로젝트의 지갑 애플리케이션입니다. 통신하는 노드는  
형제 저장소  
[`vidi-node`](https://github.com/vidichain/vidi-node)에 있  
습니다.

작고 감사 가능한 명령줄 도구입니다. 키 생성과 보관, 잔액 조회, 송금, 스테이크 잠금/해제, 그리  
고 세 가지 거버넌스 동사(제안, 투표, 이의 제기)를 제공합니다. 모든 트랜잭션은 단 1바이트라도  
노드에 도달하기 전에 로컬에서 구축·서명·자체 검증됩니다.

---

## 1. 개념

| 용어 | 의미 |
|---|---|
| **key file** | 디스크상의 4896바이트 ML-DSA-87 비밀 키, 소유자 전용(Unix에서 `0600`, Windows에서 사용자 전용 ACL) |
| **address** | `vidi1` + 66자리 16진수 = 버전 바이트 `0x01` + `sha256(public key)`의 처음 32바이트, 와이어상 33바이트 |
| **tVIDI / atoms** | 표시 단위 대 정수 기본 단위: `1 tVIDI = 10^9 atoms`. 모든 산술은 정수이며 금액은 정확히 파싱됩니다 |
| **nonce** | v0.3의 계정별 카운터. `tx.nonce`가 계정의 **사용된 nonce**(`acct`에서 계산)와 같을 때만 tx가 유효합니다 |
| **registered** | 계정이 지금까지 전송한 적이 있는지 여부. 미등록 계정의 **첫 지출은 공개 키("증인")를 반드시 지녀야 합니다** |
| **lock / unlock** | 스테이크 잠금 / 스테이크 해제 트랜잭션(수신자 필드 없음) |
| **governance** | 매개변수 변경 제안, 제안 투표, 또는 vouch 이중 서명 증거 제출. 첫날부터 와이어상 유효하지만, 노드는 거버넌스 활성화 높이가 설정될 때까지 이를 거부합니다 |
| **vouch** | 검증자가 블록 헤더에 대한 서명(이중 서명 증거는 두 개의 충돌하는 헤더와 그 vouch를 커밋합니다) |

주소에는 체크섬이 없으므로 한 글자 오타는 로컬에서 감지할 수 없습니다. `send`는 네트워크에 닿  
기 전에 수신자를 stderr로 에코합니다 — 복사한 출처와 비교하십시오.

---

## 2. 빠른 시작 — 키에서 첫 지출, 그리고 거버넌스까지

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

키 파일은 비밀입니다 — 절대 커밋하지 마십시오(`.gitignore`가 `*.key`를 제외합니다  
).

머신 밖의 노드에 연결할 때는 메인넷에서 핀으로 고정된 TLS를 사용합니다 — 지갑을 원격 노드에 향하게 하기 전에 `TN_NODE_PIN`을 설정하십시오(§10 참조).

---

## 3. 명령

| 명령 | 하는 일 |
|---|---|
| `keygen <key-file>` | 키 생성(덮어쓰기를 거부하며, 키 바이트가 존재하기 전에 파일을 강화) |
| `show <key-file>` | `vidi1…` 주소와 공개 키 지문을 출력 |
| `balance <key-file> <node>` | 노드 `acct` RPC를 통해 체인 선단 + 잔액 / 잠금 / 사용된 nonce / 등록 상태 |
| `send <key-file> <node> <to> <tVIDI>` | `vidi1…` 주소로 송금 |
| `lock <key-file> <node> <tVIDI>` | 스테이크 잠금 트랜잭션 제출 |
| `unlock <key-file> <node> <tVIDI>` | 스테이크 해제 트랜잭션 제출 |
| `gov-propose <key-file> <node> <param> <bps>` | 거버넌스 매개변수 변경 제안(`param` = `vouch-slash-bps` / `challenger-share-bps` / `missed-vouch-penalty-bps`, 또는 id `0`/`1`/`2`) |
| `gov-vote <key-file> <node> <proposal-hex32> <yes\|no>` | 공개 제안에 투표(제안 id는 propose tx id) |
| `gov-challenge <key-file> <node> <evidence.json>` | vouch 이중 서명 증거 제출 |
| `sign-file <key-file> <file>` | 파일 바이트에 대한 분리형 ML-DSA-87 서명(base64) |

인자 문법: 동사 뒤의 모든 슬롯은 **위치 인자**입니다. 플래그 형태의 토큰은 슬롯에 들어가지 않  
고 명시적으로 거부됩니다. 온라인 동사는 **정확한 인자 수**도 검사합니다 — 초과 인자는 오류이며  
결코 조용히 버려지지 않습니다.

`sign-file`은 `signer_pk_sha256_16=`과 `signature_b64=`를 출  
력합니다. 릴리스 매니페스트와 감사 아티팩트를 위한 것입니다(파일 전체를 메모리로 읽습니다).

---

## 4. 키 보관 모델

1. **시드**는 OS CSPRNG(`getrandom`)에서 가져옵니다. 시드는 키 확장 직후 제  
   로화되고, 비밀 키는 모든 경로에서 `Zeroizing` 버퍼에 실립니다.  
2. **배타적 생성** — `keygen`은 `create_new`로 파일을 생성합니다. 기존 키(  
   또는 경쟁하는 keygen)는 명시적으로 거부되며 결코 덮어쓰지 않습니다.  
3. **먼저 강화하고, 그다음 증명** — 빈 파일의 ACL을 강화하고(Windows  
   `icacls`, Unix `0600`), 이후 모든 명령이 사용하는 동일한 권한 게이트로 검사  
   합니다. 소유자 전용이 아닌 새 키는 삭제되고 keygen은 실패합니다. 삭제 자체가 실패하면  
   메시지는 사실대로 알립니다.  
4. **그 후에만** 키 바이트가 디스크에 닿습니다(배타적 파일에 원자적 쓰기).  
5. **모든 로드는 파싱 전에 권한을 다시 검사합니다**(`require_private`).  
6. `show`는 주소와 공개 키의 8바이트 지문만 출력합니다 — 키 자료는 결코 출력하지 않습니다  
   .

`TN_WALLET_PARANOID`(임의의 값)는 두 번째 독립 검사를 켭니다. 가치 트랜잭션은 다  
시 서명되고 서명은 바이트 단위로 일치해야 합니다. 거버넌스 트랜잭션은 재구축되고 인코딩이 일치해야  
합니다. 어떤 차이든 종료 코드 3이며 아무것도 제출되지 않습니다.

---

## 5. 전송 파이프라인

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

참고:

- **nonce 의미**: 오래된 nonce는 풀에 들어간 뒤 그것을 포함하는 블록을 오염시킵니다.  
  그래서 누락되거나 잘못 입력된 `nonce` 또는 `registered` 필드는 기본값이 아니라  
  치명적 거부입니다.  
- **첫 지출 증인**: 공개 키는 계정이 미등록 상태일 때만 트랜잭션에 실립니다. 등록된 계정은  
  생략합니다.  
- **수수료**는 노드의 `status` 면에서 읽습니다. 체인의 수수료 표가 활성화되기 전까지는  
  0입니다. 지갑은 수수료 공식을 스스로 만들어내지 않습니다.

전체 파이프라인 — RPC 면, nonce 오프셋, 증인 규칙, 서명 프리이미지, 제출 결과 표 —  
은 [`docs/TX-FLOW.md`](docs/TX-FLOW.md)에 있습니다.

---

## 6. 금액

`tVIDI`는 십진 텍스트이며 정수 연산으로 **정확히** atoms로 파싱됩니다.

- 소수점 이하 최대 9자리(`1.000000001`이 최소 단위), 그 이상은 거부되며 결코 반올림  
  되지 않습니다.  
- 지수/부동소수점 문법(`1e30`, `NaN`, `inf`, `-1`)은 거부됩니다.  
- 0 금액은 로컬에서 거부됩니다(노드는 이를 받아들이고 nonce를 태워버리기 때문입니다).  
- `u64` atom 공급량을 초과하는 것은 거부되며 결코 포화되지 않습니다.

표시(`balance`, 경고)는 소수점 두 자리로 잘려 형식화됩니다 — 표시 편의일 뿐입니다. 트랜  
잭션은 항상 정확한 atoms를 운반합니다.

---

## 7. 거버넌스

- `gov-propose <param> <bps>`: 매개변수 이름은 체인의 와이어 id로 변환됩니  
  다. 숫자 id(`0`/`1`/`2`)는 **판정 없이** 통과합니다 — 유효성과 범위는 체인 자  
  체의 판단이며(SDK 빌더 경유), 거부는 그대로 출력됩니다.  
- `gov-vote <proposal-hex32> <yes|no>`: 정확히 32바이트의 16진수,  
  그 외는 로컬 거부입니다.  
- `gov-challenge <evidence.json>`: 파일은 **정확히** 다음 네 개의 문  
  자열 키를 가진 JSON 객체여야 하며, 각각 16진수로 인코딩된 정규 면입니다.

  ```json
  { "header_a": "<hex>", "vouch_a": "<hex>",
    "header_b": "<hex>", "vouch_b": "<hex>" }
  ```

키 누락, 추가 키, 잘못된 16진수, 디코드되지 않는 면은 모두 네트워크나 서명 전에 로컬에서 실패  
합니다.  
- 잘못된 인자는 노드가 도달 불가능하더라도 **첫 RPC 전에** 거부됩니다. 노드가 결정하는 것  
  — 활성화 높이, 제안 보증금, 공개 제안 규칙, 이중 서명 평결 — 은 한 글자 그대로 출력되며  
  , 거부는 0이 아닌 값으로 종료합니다.

---

## 8. 종료 코드

| 코드 | 트리거 |
|---|---|
| 0 | 성공(암묵적 — 명령이 결과를 출력하고 반환). `balance`의 "acct 응답 없음" 안내는 성공 면의 읽기 전용 결과 |
| 1 | keygen의 덮어쓰기 거부, tx 구축 시 사용 가능한 `acct` 응답 없음, 제출 시 노드 도달 불가, 노드가 거부한 트랜잭션 |
| 2 | 사용법/인자 오류 — 알 수 없는 명령, 잘못된 인자 수, 위치 슬롯의 플래그, 잘못된 금액, 잘못된 주소, 알 수 없는 거버넌스 매개변수, 잘못된 제안 id, 파싱 불가능한 증거 JSON. 또한 자체 검증 실패가 아닌 서명 실패, 그리고 수수료 섭취 실패, TLS 전용 네트워크의 핀 없는 다이얼 거부(테스트가 아닌 네트워크에서 `TN_NODE_PIN` 미설정) |
| 3 | 자체 검증 실패(검증할 수 없는 서명은 결코 내보내지 않음), 편집증적 이중 서명/재구축 불일치 |
| 4 | 키 면 실패 — 권한 게이트, 읽을 수 없는 키 파일, 잘못된 키 내용, 쓸 수 없는 키 파일, 읽을 수 없는 입력 파일, CSPRNG 사용 불가 |

비영 종료는 이 표가 말하는 그대로입니다 — 실패한 명령은 결코 성공을 출력하지 않습니다.  
`--help`(또는 인식되지 않는 호출)는 명령 표를 stderr에 출력하고 2로 종료합니다.

---

## 9. 환경

| 변수 | 기본값 | 의미 |
|---|---|---|
| `TN_WALLET_PARANOID` | 미설정 | 임의의 값으로 설정하면 편집증적 이중 검사 활성화(가치 tx 재서명 / 거버넌스 tx 재구축, 어떤 차이든 종료 코드 3, 아무것도 제출되지 않음) |
| `TN_NODE_TLS` | 자동 | 노드 RPC의 전송 방식: 미설정이면 테스트가 아닌 네트워크는 모두 TLS, `vidi/test`는 평문입니다. `1`은 TLS 강제, `0`은 평문 강제(메인넷 노드는 평문을 거부합니다 — 조용한 폴백은 존재하지 않습니다) |
| `TN_NODE_PIN` | 빈 값 | 지갑이 신뢰하는 인증서 지문 목록(쉼표 구분) — 노드 인증서 전체 DER에 대한 SHA-256의 처음 16자리 16진수. 메인넷에서는 필수입니다: 미설정이면 모든 온라인 명령이 다이얼을 거부합니다(종료 코드 2) |

## 10. 노드 호환성

- **메인넷은 TLS 전용이며, 지갑은 핀을 맞춰 다이얼하거나 아예 다이얼하지 않습니다.** 테스트가 아닌 노드는 평문 RPC 다이얼러를 거부하고, 지갑도 핀 없는 다이얼을 거부합니다: `TN_NODE_PIN`이 없으면 모든 온라인 명령이 종료 코드 2로 `network vidi/mainnet is TLS-only and TN_NODE_PIN is empty — refusing to dial the node unpinned`를 출력하며 끝납니다. 이 거부는 fail-closed 설계가 제대로 작동하는 것이지, 우회해야 할 오류가 아닙니다 — 핀을 설정하십시오. 각 노드는 시작 줄에 자신의 지문을 출력하며, 그 값은 재시작해도 동일합니다. 공개 RPC 릴레이(`relay.vidichain.com:9211`)의 핀은 vidi-node 다운로드 페이지의 「Mainnet identity — gossip and RPC pins」에 게시되어 있습니다. GUI도 같은 규칙을 따릅니다 — 지문을 GUI의 TLS 핀 필드에 붙여 넣으십시오.
- 트랜잭션 면: **v0.3 면만**(`TxV03` — 송금, 스테이크 `lock`/`unlock`  
  , 거버넌스). 구형 노드는 설계상 v0.3 면을 거부합니다 — fail-closed. v0.2  
  와이어 면은 사라졌고, 하드 컷이며, 이중 읽기가 없습니다.  
- 지갑은 노드와 개행 JSON RPC(`acct`, `pool`, `status`, `submit`  
  )로 대화하고 모든 응답 줄을 유계로 합니다. 잘못된 응답은 타입 지정 오류이며 결코 패닉이 아닙  
  니다.  
- 오프라인 면(`keygen`, `show`, `sign-file`)은 노드가 필요 없습니다.

## 11. 경계 조건과 알려진 제한

- 정확한 인자 수는 모든 동사에 적용됩니다. `keygen`과 `show`는 온라인 동사와 마찬가지로 초과 인자를 사용법 면(종료 2)으로 거부합니다.
- Windows 예약 장치 이름(`con`, `nul`, `com1`, …)은 키 경로로 사용될 때 키 면 종료 코드(4)로 거부됩니다 — NUL에 "기록된" 키는 사라지기 때문입니다.
- `sign-file`은 파일 전체를 메모리로 읽습니다 — 수 GB 팩에는 적합하지 않습니다(그런  
  것은 `vidi-models`를 사용하십시오).  
- `balance`는 표시를 소수점 두 자리로 자릅니다. 또한 노드에 답이 없는 주소에 대해서는  
  "note: node gave no acct answer"를 보고하고 **0**으로 종료합니다 —  
  치명적 exit-1 acct 게이트는 트랜잭션 구축에 적용되며 표시에는 적용되지 않습니다.  
- 진행 중 nonce 오프셋은 최선 노력입니다. 풀 RPC를 사용할 수 없으면 지갑은 경고하고 맨  
  사용된 nonce로 제출합니다(그때의 충돌은 노드의 결정입니다). 디코드할 수 없는 풀 항목은 설  
  계상 치명적입니다.  
- Windows 키 강화에는 `USERNAME`과 ACL을 지원하는 파일 시스템이 필요합니다. 네트  
  워크 공유는 거부할 수 있습니다.  
- 거버넌스 트랜잭션은 거버넌스 활성화 높이가 설정될 때까지 노드에 의해 그대로 거부됩니다 — 지갑은  
  그래도 동일하게 구축하고 제출합니다.

---

## 12. 레이아웃과 코드 구성

`crates/vidi-wallet/src/main.rs`(감사 가능한 단일 파일, 약 1600줄):

| 영역 | 앵커 | 책임 |
|---|---|---|
| CLI 게이트 | `main`, `flag_in_positional`, `usage` | `args_os` 유니코드 게이트, 플래그 형태 위치 인자 거부, 동사별 인자 수 |
| 키 보관 | `harden_key_acl`, `birth_harden_and_check`, `cmd_keygen`, `cmd_show`, `cmd_sign_file` | CSPRNG, 배타적 생성, ACL 후 쓰기, 제로화, 권한 게이트 |
| tx 파이프라인 | `cmd_online`, `acct_state`, `pool_pending`, `submit_tx`, `submit_signed_tx` | nonce/증인, 수수료 섭취, 서명 + 자체 검증, 제출 결과 분류 |
| 거버넌스 | `cmd_gov`, `gov_param_id`, `parse_proposal_id`, `parse_yes_no`, `parse_evidence_file`, `build_gov_tx` | 로컬 형상 게이트, 체인 판단은 모두 SDK 빌더가 담당 |
| 인코딩/수학 | `parse_addr33`, `parse_amount`, `fmt_atoms`, `pk_fingerprint` | v0.3 주소 디코드, 정확한 atom 산술, 지문 |
| 전송 | `rpc` | 유계 개행 JSON RPC, 전송 실패는 타입 지정으로 강등 |

크로스 워크스페이스 참고: 형제 `vidi-node` 워크스페이스의 `tnet-core`에 상대 경로  
로 의존하며(이 모노레포 내에서 유효), 수수료와 거버넌스 빌더를 위해 `vidi-sdk`에 의존합니  
다.

## 13. 테스트

`cargo test -p vidi-wallet`은 단위 핀(금액, 주소, 탄생 게이트, 거버넌스 파  
싱), 감사 회귀(적대적 acct/pool 면, 초과 인자, 0 금액), 결정론적 퍼즈 패밀리(CLI  
인자, 디코더 면), 그리고 가짜 노드 거부 핀을 실행합니다.

두 개의 엔드투엔드 테스트는 추가로 실제 노드를 구동합니다.  
[`vidi-node`](https://github.com/vidichain/vidi-node) 저장  
소에서 빌드한 `vidid-genesis` 바이너리(  
`cargo build -p tnet-node --bin vidid-genesis`)가 필요하며,  
`VIDID_GENESIS_EXE=<path>`로 제공합니다. 그 환경 변수가 없으면 두 e2e 테스  
트는 빌드 지침과 함께 설계상 실패합니다 — 결코 조용한 건너뛰기가 아닙니다.

## 14. 릴리스 패키지

`tools/make_release_packages.ps1`(Windows)과  
`tools/make_release_packages.sh`(Linux)는 각각 일반 릴리스 빌드에서  
설치 프로그램 하나를 생성합니다.

- `vidi-wallet-<version>-x64.msi` — Windows Installer 데이  
  터베이스(x64), 표준 마법사로 `Program Files\vidi-wallet`에 설치합니다.  
- `vidi-wallet_<version>-1_amd64.deb` — Debian 패키지  
  (amd64), `/usr/bin/vidi-wallet`과  
  `/usr/share/doc/vidi-wallet/` 아래 문서를 설치합니다.

모든 설치 프로그램은 `BUILD-INFO.txt`(git 커밋, 툴체인 버전)를 동봉하여 각 다운로  
드가 그것을 빌드한 정확한 트리로 추적될 수 있게 합니다. 지갑 바이너리는 오프라인 면(  
`keygen`, `show`, `sign-file`)에 대해 완전히 자체 포함됩니다. 노드 지원 면  
(`balance`, `send`, `lock`, `unlock`, 거버넌스)은 추가로  
[`vidi-node`](../vidi-node/)의 최소 v0.3 노드가 필요하며, 이는 의도적으로  
번들되지 않습니다.

테스트넷 토큰은 아무 가치가 없습니다.

## 라이선스

Apache-2.0 — [`LICENSE`](LICENSE) 참조.

**이 코드를 사용하는 경우**, Apache-2.0은 사용, 수정, 재배포를 허용합니다 — 폐쇄 소  
스 및 상용 제품에서의 사용을 포함하며 — 자신의 변경 사항을 공개할 필요가 없습니다. 반대급부로,  
저작자 표시를 보이게 유지하십시오: 코드와 함께 [`LICENSE`](LICENSE)를 배포하고, 소  
스 파일의 저작권/SPDX 고지를 유지하며, 변경한 파일을 표시하십시오. 제품 UI나 마케팅에서  
VIDI를 표기할 필요는 없습니다. 의무는 배포되는 코드에 붙습니다. 귀하의 제품이 공식인 것처럼  
VIDI 이름이나 로고를 사용해서는 안 됩니다.
