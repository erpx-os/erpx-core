# P03-QUALITY evidence

Worker evidence lane for `P03-QUALITY` (queue status `blocked`, evidence `delivery/p03-quality.md`). This file records only fresh read-only verification at the HEAD below. It supersedes the command results and GitHub permission snapshot in [p03-quality.md](p03-quality.md) where they differ; it does not edit that file, the queue, or any code.

- HEAD: `6777bc0fd500ca4a67e1f903b378ca71992503be` (`git rev-parse HEAD`)
- Execution: Docker context `colima-erpx-foundation`, `ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`, `docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace` in `/workspace/erpx` for every Cargo invocation; `ERPX_BUN_BIN=/usr/local/bin/bun` and `CARGO_BUILD_JOBS=1` set inside the exec. Container `erpx-foundation-checkout-arch-rust1991-workspace-1` was up; `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `cargo 1.99.1 (5f94df478 2026-08-27)`. No Cargo ran on the host. Host use was limited to read-only `git show`/`git log`/`git diff` inspection and read-only `gh` probes (credential transport); no GitHub mutation, no Git writes.
- Worktree caution: the checkout was dirty with other lanes' uncommitted changes (100+ paths) when the container checks ran through the bind mount. `Cargo.lock` and four manifests carried uncommitted edits (`modules/manufacturing/server/Cargo.toml`, `modules/platform-administration/server/Cargo.toml`, `modules/quality/server/Cargo.toml`, `modules/work-projection/server/Cargo.toml`). Dirty-only effects on inventory rows are marked below and were checked against `git show HEAD:` manifests. `crates.csv` and the mounts inventory were unmodified before and after (`git status` clean for both paths; mounts SHA-256 `792a906ee86c36405d32aebfeee4248e237df714296741b9218c82d38dddd086` identical before and after its check).

## Verdicts by queue clause

| Clause | Verdict | Gate |
| --- | --- | --- |
| Code quality | Failed with evidence | G1: 5 of 6 required commands pass; `foundation-crates.py --check` exits 1 |
| Shared Rust reuse | Proven (name/owner scan) | 72 metadata rows: 0 duplicate names, 0 duplicate owner+layer pairs |
| No added comments | Pass on the five-crate gate; open on a repo-wide reading | G2 |
| Caller test results | Cited, not rerun | G3 |
| Contracts | Proven (local) | Trace and mounts checks pass (counts below) |
| Documentation | Proven (local) | Progress check passes; full Markdown pass cited, not rerun |
| Markdown sync with GitHub Projects | Prior blocker stale; read-only plan clean | G5 lead steps only |
| Dependency direction | Proven under the encoded `check.py` rules | Edge now depends on the shared-server crate (note below) |
| Adapter swapping | Open live limb | G4 |
| Maintenance points | Failed with evidence (quantified) | G1: workspace 47 → 72 members since `crates.csv` regen |

## Required commands (container, `/workspace/erpx`)

```text
$ python3 scripts/testing/foundation/check.py --self-test
self-test: 12 cases passed
EXIT:0

$ python3 scripts/testing/foundation/check.py
inspected=erpx-ui,erpx-client,erpx-catalog,erpx-edge,erpx-launcher findings=0 source=cargo
PASS
EXIT:0

$ python3 scripts/docs/foundation-progress.py
weighted overall 35.89% (35.8889/100) normalized 31.96% (29.7222/93) raw 38.93% (51/131)
141 tasks, handoff and collision checks passed
EXIT:0

$ python3 scripts/docs/foundation-crates.py --check
ValueError: crates.csv differs from Cargo metadata
EXIT:1

$ python3 scripts/docs/foundation-trace.py --check
trace check ok: 1681 cases, 427 alias groups
EXIT:0

$ python3 scripts/docs/foundation-mounts.py --check
routes=1897 jobs=72 -> docs/status/foundation/mounts/inventory.json
EXIT:0
```

Exit codes are each command's own, run in one container exec with `CARGO_BUILD_JOBS=1`. The mounts check left `docs/status/foundation/mounts/inventory.json` byte-identical (hash above, `MOUNTS_UNCHANGED`).

## Inventory drift (`crates.csv` vs Cargo metadata)

`crates.csv` holds 47 rows; current `cargo metadata --locked --no-deps --offline` (via the checker's own `rows()` recomputation, in memory, no file written) returns 72 workspace members. `crates.csv` was last regenerated in `806486f27b4bdfd2abb5e3045df8733202d937ee` (2026-12-16). HEAD `Cargo.toml` lists 72 members (parsed with `tomllib`, no globs), so the growth is committed, not dirty-tree only.

Absent from `crates.csv` (25 crates, 0 removed): `erpx-account-product-ui`, `erpx-admin-product-ui`, `erpx-ai-platform-server`, `erpx-apps-product-ui`, `erpx-assets-product-ui`, `erpx-booking-product-ui`, `erpx-crm-product-ui`, `erpx-customer-product-ui`, `erpx-finance-product-ui`, `erpx-forms-product-ui`, `erpx-it-product-ui`, `erpx-learn-product-ui`, `erpx-legal-portal-product-ui`, `erpx-legal-product-ui`, `erpx-manufacturing-product-ui`, `erpx-people-product-ui`, `erpx-pms-product-ui`, `erpx-portal-product-ui`, `erpx-pos-product-ui`, `erpx-projects-product-ui`, `erpx-recruit-product-ui`, `erpx-sales-product-ui`, `erpx-service-product-ui`, `erpx-supply-product-ui`, `erpx-support-product-ui`.

Changed rows (18). `deps` = `dependencies`, `users` = `local_consumers`. Deltas are metadata minus `crates.csv`.

| Crate | Fields | Delta |
| --- | --- | --- |
| `erpx-client` | deps; users | deps gain `getrandom;hex;percent-encoding;serde_json;sha2` (`web-sys` already in csv); users `erpx-ui` → launcher + product UIs + ui |
| `erpx-commerce-server` | users | +`erpx-manufacturing-server` (dirty knock-on) |
| `erpx-commercial-server` | users | +`erpx-work-projection-server` (dirty knock-on) |
| `erpx-crm-server` | deps; users | +`erpx-identity-access-server` in both |
| `erpx-edge` | deps | +`erpx-platform-shared-server` |
| `erpx-files-server` | users | +`erpx-platform-administration-server`; +`erpx-work-projection-server` (dirty knock-on) |
| `erpx-finance-server` | users | +`erpx-talent-server` |
| `erpx-identity-access-server` | deps; users | +`erpx-crm-server` in both |
| `erpx-inventory-server` | users | +`erpx-maintenance-server` |
| `erpx-launcher` | deps | gains product-ui crates, `erpx-client`, `serde`, `serde_json` |
| `erpx-maintenance-server` | deps | +`erpx-inventory-server` |
| `erpx-manufacturing-server` | deps | +`erpx-commerce-server` (dirty-only) |
| `erpx-people-payroll-server` | users | +`erpx-work-projection-server` |
| `erpx-platform-administration-server` | deps | +`erpx-files-server` (dirty-only) |
| `erpx-platform-shared-server` | deps; users | deps +`hex;ring`; users +`erpx-edge` |
| `erpx-talent-server` | deps | +`erpx-finance-server` |
| `erpx-ui` | deps | gains product-ui crates + `web-sys` |
| `erpx-work-projection-server` | deps | +`erpx-commercial-server` (dirty), +`erpx-manufacturing-server`, +`erpx-people-payroll-server` |

Attribution: the three dirty-only dependency adds match the uncommitted manifest diffs exactly (`manufacturing` +`erpx-commerce-server`, `platform-administration` +`erpx-files-server`, `work-projection` +`erpx-commercial-server`; the dirty `quality` manifest adds only a `[[test]]` target and changes no row). Every other delta is present at clean HEAD: `git show HEAD:platform/edge/Cargo.toml` carries `erpx-platform-shared-server = { workspace = true, features = ["edge-identity"] }`, and the focus-crate manifests with expanded deps (`platform/client`, `platform/ui`, `apps/launcher`) are unmodified in the dirty tree. On a settled tree the check still fails on the 25 absent crates and the remaining changed rows. Regenerating `crates.csv` (`python3 scripts/docs/foundation-crates.py` without `--check`) is lead work and was not done here.

## Code policy: no added comments

Method (host read-only `git`, commit-to-commit so the dirty tree cannot pollute it): added lines in `*.rs`/`*.ts`/`*.tsx`/`*.mts`/`*.cts` diffs whose first non-space token is `//` (covers `///` and `//!`) or `/*`, excluding `+++` headers. The encoded gate, `scripts/testing/foundation/check.py`, scans only the five Foundation crates (`erpx-ui`, `erpx-client`, `erpx-catalog`, `erpx-edge`, `erpx-launcher`) and reported `findings=0` in the container run above.

- The `f037456033` episode (84 added lines in 25 files, recorded in [p03-quality.md](p03-quality.md)) is remediated at HEAD: removal commits `ebe192a951` (owner crates) and `603ff528ec` (composition cleanup) are ancestors of HEAD, and net `git diff f037456033^..HEAD` over those same 25 files contains 0 added line-start comment lines.
- Last 10 commits at HEAD add exactly 1 such line: `a78379e53e` ("commercial platform overview"), `modules/commercial/server/src/adapters/platform_overview.rs`, `/// both reads on its per-Holding pool.` The other 9 commits add 0. That file is outside the five gated crates.
- Net `f037456033^..HEAD` repo-wide adds 245 line-start comment lines. The largest share (83) is `platform/composition/src/private_development_api.rs`, which entered `platform/` by rename in `d44d6e25ec` (`rename {src => platform}/composition/src/private_development_api.rs (95%)`); a net diff counts a moved file's pre-existing comments as additions, so 83 overstates newly authored comments. Every other file contributes at most 10.

Verdict: the five-crate gate passes and the original 84-line failure is closed. A repo-wide reading of "no added comments" still fails by the 1 last-10 line (and by the 245 net count with the move caveat). See G2.

## Shared Rust reuse

`git log --diff-filter=A --name-only --pretty=format: d1f9fee6ee..HEAD -- '**Cargo.toml' 'Cargo.toml'` (unique paths) lists 32 manifests added since the baseline: the 5 Foundation crates, `fixtures/external-product` (detached), `modules/ai-platform/server`, `modules/sessions/server`, and 24 product UIs under `products/`. The container name/owner scan over all 72 metadata rows found 0 duplicate crate names and 0 duplicate owner+layer pairs. Limit, unchanged from the prior note: a name/owner scan cannot prove two differently named crates do not implement the same behavior. `check.py` (`findings=0`) additionally pins workspace-inherit settings and renderer ownership for the five focus crates.

## Dependency direction and adapter seams

Encoded rules (`check.py`): `NO_SERVER = {erpx-ui, erpx-client, erpx-catalog}` may not depend on `axum`/`sqlx` or any `*-server` crate; only `erpx-launcher` may select a renderer. The container run reported `findings=0`. Current focus-crate graph (dirty tree; direct local = workspace-member deps):

| Crate | Direct local | Transitive local | Note |
| --- | --- | --- | --- |
| `erpx-edge` | `erpx-platform-shared-server` | same | Shared-server dep is committed at HEAD (`edge-identity` feature); edge is outside `NO_SERVER`, so the gate permits it. The prior note's "edge has no local dep" no longer holds. |
| `erpx-client` | none | none | External deps only (`getrandom`, `hex`, `percent-encoding`, `serde_json`, `sha2`, `web-sys`) |
| `erpx-catalog` | none | none | External deps only (`hex`, `ring`, `serde`, `serde_json`) |
| `erpx-ui` | product-ui crates + `erpx-client` | same set | No composition edge, no `*-server` edge |
| `erpx-launcher` | product-ui crates + `erpx-client` + `erpx-ui` | same set | No composition edge, no `*-server` edge; sole renderer selector |

The inward `erpx-platform-composition` → `erpx-catalog` edge stands as designed. Swap seams remain as recorded in [p03.md](p03.md) (edge upstream port, `Transport`/`InboxPort` ports, catalog verify/store ports); crate boundaries prove the seams exist, not that a live swap was exercised. See G4.

## Caller test results (cited, not rerun)

No broad suite was rerun in this lane, per the focused-checks policy in [GOAL.md](../../../../GOAL.md). The citations in [p03-quality.md](p03-quality.md) section (d) from [verification.md](verification.md) stand as recorded (Batch C reproduce set, `catalog_verify_http` 11/11, composition/root checks, Batch D shadow matrix). A clean-tree rerun is outstanding; see G3. No `cargo test` was invoked here, so no fresh pass count is claimed.

## GitHub permission and sync claims (correction)

The prior snapshot in [p03-quality.md](p03-quality.md) ("token scopes are `read:project` only; no project write scope"; "no `erpx-os` organization project exists yet") is stale on both points. Fresh read-only probes this run (`gh` 2.107.0, account `fluke-jesadakorn`):

- `gh auth status` and the `X-Oauth-Scopes` response header agree: `gist, project, read:org, repo, workflow`. The token now carries the `project` write scope; `read:project` no longer appears.
- The organization project exists: GraphQL `organization(login:"erpx-os").projectsV2` returns `totalCount: 1`, node number 1 "ERPX Community Roadmap" (`https://github.com/orgs/erpx-os/projects/1`); `gh project view 1 --owner erpx-os` reports 29 fields and 29 items, public, not closed.
- `gh api orgs/erpx-os/projects` still returns HTTP 404, but that is the retired Projects Classic REST endpoint; it is not evidence of absence now that GraphQL lists the v2 project.
- Dry run `python3 scripts/community/sync.py plan` exited 0 with `summary: skip=40` (milestones M00/P00–P08/P00-COMMUNITY and their 29 managed issues all "remote unchanged"); zero pending creates or updates at probe time.
- Live pull request checked per [p03.md](p03.md): [PR #60](https://github.com/erpx-os/erpx-core/pull/60) is OPEN with head `6777bc0fd500ca4a67e1f903b378ca71992503be` (equal to local HEAD); `gh pr checks` reports no checks on the branch, consistent with `[skip ci]` milestone pushes and the deferred final-CI gate. No rollup was captured beyond that line.

No GitHub write of any kind was made in this lane. The queue in this repository remains authoritative; GitHub status alone never certifies completion.

## Exact unmet gates

- G1 — Inventory/maintenance points (blocks Code quality). `python3 scripts/docs/foundation-crates.py --check` exits 1: `crates.csv` (47 rows, regen `806486f27b`) vs 72 metadata members; 25 crates absent, 18 rows changed (3 dependency adds dirty-only, the rest at clean HEAD). Unblock: lead regenerates `crates.csv` on a settled tree and reruns `--check` to exit 0. Not done here (single-file scope).
- G2 — No-added-comments, repo-wide reading. Five-crate gate passes; `f037456033` files net 0. Still open: 1 added line in the last 10 commits (`a78379e53e`, `modules/commercial/server/src/adapters/platform_overview.rs`), and 245 net adds since `f037456033^` (83 attributable to the `d44d6e25ec` rename of `private_development_api.rs`). Unblock: lead ruling on scope (five-crate vs repo-wide) and, if repo-wide, a removal assignment. Not done here.
- G3 — Caller suites. Verification.md results are cited, not rerun; no fresh `cargo test` evidence in this lane. Unblock: clean-tree focused rerun by the lead, with broad suites deferred to the final P08 CI gate per [GOAL.md](../../../../GOAL.md).
- G4 — Live adapter proof. Real-service adapter swapping, the remaining platform matrix, and release bundle size stay unchecked in [p03.md](p03.md) (P03-QUALITY item 2); [PR #60](https://github.com/erpx-os/erpx-core/pull/60) is open at HEAD with no reported checks, so final-CI certification remains owed at the P08 gate. Unblock: live swap exercise and matrix/bundle evidence under their owning tasks.
- G5 — GitHub sync ritual (lead-owned remainder only). Permission and project existence now pass and `sync.py plan` shows 0 pending; outstanding are the lead-only steps per [AGENTS.md](../../../../AGENTS.md): execute a sync batch when a delta exists, verify remote state independently afterward, and maintainer configuration of the fifteen UI-only views in `docs/community/views.md` (not inspected in this lane). No external blocker remains on this clause.

## Method limits

Inventory and graph numbers come from the dirty bind-mounted tree; dirty-only deltas are marked and cross-checked at HEAD, but a settled-tree rerun may still shift the three dirty rows. Comment counts use net/per-commit diffs over `*.rs`/`*.ts`/`*.tsx`/`*.mts`/`*.cts` added lines only; moved files inflate net counts (noted at `private_development_api.rs`). Reuse evidence is a name/owner scan, not a behavioral equivalence proof. GitHub evidence is read-only (auth scopes, GraphQL project list/view, sync dry-run plan, PR head/checks line); no sync mutation and no view inspection were performed. Nothing outside this file was written; the mounts inventory was hash-guarded and left byte-identical.

## 2026-12-19 — L-A dx/wasm completion at `f32ce06aad` (lane 207)

Lane 204 closed the caller-test limb at `83e14572b3` (`cargo test --locked -p erpx-edge -p erpx-catalog -p erpx-client -p erpx-ui`, 571 passed / 0 failed: catalog 81, client 158, edge 54, ui 278; lane 195 edge red closed under `038912a130`); that count is cited, not rerun, and is at `83e14572b3`. This lane ran the remaining L-A limbs at HEAD `f32ce06aadf8f2226ff5612ce0017e19885730e8` (launcher slug delegation) in container workspace A (`colima-erpx-foundation`, `erpx-foundation-checkout-arch-rust1991-workspace-1`; rustc 1.99.1, dx 0.8.0-alpha.4), serialized per `apps/launcher/FALLBACK.md` with the lane 206 staged runners retargeted to lane 207. Blitz: `dx build -r -p erpx-launcher --web --renderer native --base-path /blitz/` EXIT 0 in 66s, copied to `dist/blitz`. DOM: `dx build -r -p erpx-launcher --web --renderer web --no-default-features --features web --base-path /dom/` EXIT 0 in 110s, copied to `dist/dom`, with `dist/index.html` as the loader stub (byte-identical to the DOM `index.html`). Actual dx 0.8.0-alpha.4 output uses hashed `assets/` names; both `index.html` files reference their own prefix (`/blitz/assets/…js`, `/dom/assets/…js`).

| Bundle | wasm bytes | wasm SHA-256 | JS entry bytes | JS SHA-256 | index bytes | Bundle total |
| --- | --- | --- | --- | --- | --- | --- |
| blitz (`erpx-launcher_bg-dxh3aed57297fd539a5.wasm`, `erpx-launcher-dxh968261383ad9c97.js`) | 50068021 | `b5eba9141d5bd128b13b46fe84fb8fcba118218a244eb31eeb5ac8892dce9c6c` | 50678 | `addddff501d76d3d47b5dc18f3510a2437c17653507933e14001c7dded185d6d` | 3976 | 50122675 |
| dom (`erpx-launcher_bg-dxh73e6e6e964e76061.wasm`, `erpx-launcher-dxh9e657d952850355.js`) | 41205819 | `e31dcb5d0728b536767f9533aeb5008dbcceaac0d28d9bd00cc4b7dfd9e6256d` | 55351 | `18b8dacc1c4b773c4206d010af06423fada85faec041d12177e7056a63429971` | 3972 | 41265142 |

Combined unique bundle bytes 91387817 (91391789 on disk including the loader copy). Wasm32 checks both pass: `cargo check --locked -p erpx-launcher --target wasm32-unknown-unknown` EXIT 0 (1m 21s), and the recorded form `cargo check --locked -p erpx-ui -p erpx-client --target wasm32-unknown-unknown` EXIT 0 (32.74s). G4 adapter-swap inputs are unchanged from lanes 173/179/186 via `p03-render-evidence.md` (Browser transport: context 409 → 200, finance stamps 0/5 → 4/5, roving FAIL → PASS; invoices/journals 409 residual R3, drawer R4); the platform matrix remains the open G4 limb. Evidence: `.scratch/dev/ember-native/lane207/REPORT.md` (logs: `dx-blitz.log`, `dx-dom.log`, `artifacts.txt`, `shasum.txt`, `wasm-launcher.log`, `wasm-ui-client.log`).

## 2026-12-19 — L-B gateway cookie matrix + direct-finance stamps at `915b479d3b` (lane 208)

HEAD `915b479d3b1887afe86e4b1e54fee98a1a6396ec`; host PDA pid 81241 verified running (`schemaVersion 480`, no restart), pre-existing gateway :3100 untouched. Topology as lanes 173/186/198: scratch static :3320, lane-186 `erpx-edge` :3310 (web→static, native→PDA :3197, fallback→gateway :3100), scratch TLS proxy :3321; ports 3310/3320/3321 verified free before launch and after exact-pid teardown. DOM bundle is the lane-207 workspace-A build at `f32ce06aad` (wasm SHA-256 `e31dcb5d0728b536767f9533aeb5008dbcceaac0d28d9bd00cc4b7dfd9e6256d`, JS `18b8dacc1c4b773c4206d010af06423fada85faec041d12177e7056a63429971`): the lane-186 dist predates the lane-187 fix, a workspace-A rebuild was unavailable (Docker daemon unreachable), and `f32ce06aad..915b479d3b` differs only in this evidence file, so the bundle is code-identical to HEAD. Fresh ephemeral browser profiles; host credential profile only, no secrets printed.

Gateway cookie matrix PASS with the known residual, proven three ways (browser through edge, gateway-direct HTTP, PDA-native HTTP): sign-in `200` (account host; holding-host sign-in stays audience-denied), SSO `303` chain issuing `__Host-erpx-product`, company/assignment selects `200` (beacon-co auditor), stamped inbox `200` items[], account sign-out `200`, replay with the same cookies and stamps `401 UNAUTHENTICATED` (inbox and context). Denials: wrong-audience `/sso/authorize` on the holding host `404` (plain `Not Found` from edge/PDA, gateway JSON `NOT_FOUND` direct) and unknown-host generic `404` on every surface. Residual reproduced verbatim at HEAD and retained, not hidden: direct holding-host sign-out through the gateway (edge fallback and gateway-direct) returns `404 {"error":{"code":"NOT_FOUND","message":"Not found."}}` and the session stays alive (stamped inbox still `200`); PDA-native holding-host sign-out returns `200 {"status":true}`, so the residual is the gateway bootstrap gate only. (PDA-native probe inbox `409`s along the way were a probe stamp omission — missing `x-erpx-context-company` — not a server residual: the browser's four-stamp request to the same PDA handler returns `200`.)

Direct-finance stamps FAIL at HEAD: a cold `/dom/?product=finance` goto after select, and the same goto after a held home load (context `200`, selector stored), both issue zero `work-roles/context` requests and send no held-context stamps on any tile — invoices `409`, journals `409`, refunds `403`, payments `403`, bank `404`, identical to lane 186's pre-fix direct goto. Root cause by code inspection, independently re-verified by the lead (grep: definition `platform/ui/src/foundation.rs:2960`, sole caller its unit test at `:18568`, `#[allow(dead_code)]`): the lane-187 bootstrap (`standalone_finance_port`, `f265204faf`) has no live caller; the live standalone path still mounts through `live_finance_port` (`foundation.rs:15299`) with empty held state, so tiles fire before any bootstrap. The `409`s here are unstamped context-changed responses, distinct from lane 186's stamped in-page `409` finance-resolver residual, which this lane did not re-drive. Unauthenticated denial PASS for the product goto: a fresh profile renders sign-in-required tiles (invoices/journals/bank `401` "Sign-in required — your session has expired", refunds/payments `403`) with no data; the unauthenticated Shell home renders blank with no prompt and no data. Evidence: `.scratch/dev/ember-native/lane208/REPORT.md` (logs `drive-events.jsonl`, `driveb-events.jsonl`, `probe208.log`; 11 screenshots). Fix lane dispatched: wire `standalone_finance_port` into the launcher standalone-finance entry, then re-drive leg 2.

### L-B leg-2 fix at `a7ca2bf9e4`+ (lane 215, 2026-12-19)

Premise correction to the root-cause paragraph above: a direct goto does not mount through `live_finance_port` (`foundation.rs:15299`). The builtin catalog path routes `Product::Finance` to the launcher's `FinanceStandalone` via `ProductRoot`, and that component built `HttpFinancePort` directly with only an env context (always `None` on wasm) and never bootstrapped — which is why zero `work-roles/context` requests were issued. Fix (lane 215): `apps/launcher/src/finance.rs:354` now builds its port once via `standalone_finance_port(...)` held in `use_signal` (env context survives as fallback, native path preserved); `#[allow(dead_code)]` removed at `foundation.rs:2959`; one-line re-export at `platform/ui/src/lib.rs:21`; mount-level test at `finance.rs:720`. Shell behavior unchanged (`live_finance_port`/`live_inbox` untouched). Lead rerun in workspace A: `standalone_finance_port_holds_context_before_its_first_fetch` ok (1 passed), `standalone_mount_bootstraps_its_port_before_rendering_tiles` ok (1 passed). Browser re-drive of leg 2 still owed; the lane-186 stamped in-page 409 resolver residual remains untouched and unclassified against the newly stamped direct goto.

### L-B leg-2 re-drive at `87d8856d26` (lane 216): wiring PASS

DOM bundle rebuilt fresh in workspace A at HEAD (wasm 41,206,720 B, SHA-256 `4befe9cc…5889b`); lane-207 bundle not reused (predates wiring). Both direct variants now issue one `work-roles/context` `200` before the first finance request and all five tiles carry the four held-context stamps (company `beacon-co`, assignment `dev_usr_jesadakorn_beacon-co_auditor`, revision 1, version 2): invoices `409`, journals `409`, refunds `200`, payments `200`, bank `403` — versus lane 208's unstamped 409/409/403/403/404 with zero context requests. In-Shell drive reproduces the identical stamped result, proving the direct-goto `409`s are the lane-186 stamped finance-resolver residual for a beacon-co auditor with no acme-co finance assignment, not client wiring; bank `403` is the real Company Finance permission. Lane 208's leg-2 FAIL is closed as a wiring defect; the stamped resolver residual remains open under the finance-resolver item. Evidence: `.scratch/dev/ember-native/lane216/REPORT.md`.

### Finance stamped-409 diagnosis (lane 220, 2026-12-19): verdict (c) + semantics defect

Read-only diagnosis of the lane-186/216 stamped invoices/journals `409 WORK_CONTEXT_CHANGED` for the beacon-co auditor. Verdict: (c) companion PDA config row absent, with a secondary (b) error-semantics defect — not (a) correct rejection. Chain: finance-journal read targets are built per configured company (`private_development_api.rs:13653-13673`, `:14903-14907`); dev PDA config has only `{h001, acme-co}`, no `beacon-co` (tracked generators `dev-container-bootstrap.ts:169`, `browser-simulation.ts:680` hardcode the same shape). `selected_company_target` (`http_scope.rs:24-50`) falls through with a single candidate and returns the `acme-co` target even for a `beacon-co` stamp; `resolve_read` (`account_inbound_http.rs:139-141`) then errors `changed()` 409 on company mismatch — before revision/version are ever evaluated. Refunds/payments take company from the stamp header with no configured-company gate (200); bank maps the identical mismatch to semantically correct `403 COMPANY_FINANCE_REQUIRED` (`finance_bank_workspace.rs:306-312`), proving the invoices/journals 409 mapping inconsistent. Wire probe verbatim confirms (PDA-native, stamps beacon-co/auditor/1/2): invoices+journals 409, refunds+payments 200, bank 403. Recommended proof step: add `{holdingId:"h001", companyId:"beacon-co"}` to `financeJournalReads` in the dev PDA config source (`scripts/local/dev-native-api.ts:95-102` derivation) and restart PDA — no code change; next gate may be Enforced `finance.accounting` purchase checks for beacon-co (unverified, would be a second companion gap). Code-lane alternative (header-company resolution, drop configured rechecks) recorded but not needed to prove (c). Dispatch: finance-config lane 223.

### Finance beacon-co config attempt (lane 223, 2026-12-19): startup refusal by vintage PDA binary, rolled back

Derivation edit landed in `scripts/local/dev-native-api.ts` (append `{holdingId:"h001", companyId:"beacon-co"}` to `financeJournalReads` when absent; sanctioned spawner run; generated config differs in exactly that one key). Restart with the beacon target was REFUSED at startup by the running lane-186-vintage PDA binary (`598e9f5ee1`): `PRIVATE_API_FINANCE_CONFIGURATION_INVALID`, process exited pre-listen. Lane executed the mandated rollback: prior config restored byte-for-byte, PDA relaunched healthy (new pid 57194, schema 480, health 200), post-rollback stamped probe byte-identical to pre-change (invoices/journals 409, refunds/payments 200, bank 403). Cause (inferred, not isolated): a per-company finance builder in the vintage binary validates the new target at router construction; sampled HEAD constructors are infallible, so a HEAD-built PDA binary likely accepts it — the Enforced `finance.accounting` purchase gate at request time remains unprobed either way. Next step (sequenced after lane 224 to avoid shared-target build races): rebuild PDA at HEAD (carries lane 218 stamps too), restart on beacon config, re-probe; if HEAD binary also refuses, bisect the exact builder before any further config change.

### Finance beacon-config attempt on HEAD binary (lane 229, 2026-12-19): refused at HEAD too, rolled back

HEAD binary built on host at `0a03e8532` (`--features private-development-api`, sha256 `bd6e4d0b…`, dispatch-probed before touching the incumbent) refuses the beacon-derived config at startup exactly like the vintage binary: `PRIVATE_API_FINANCE_CONFIGURATION_INVALID`, exited pre-listen. Lane 224's vintage-only inference is refuted — the failing per-company finance builder exists at HEAD (exact builder not isolated; inferred catalogue/package validation). Rollback executed and proven: baseline config restored byte-for-byte, lane-186 binary relaunched (pid 74526), health 200/480, pre/post stamped probes byte-identical (invoices/journals 409, refunds/payments 200, bank 403), sign-out/replay checks pass both runs. Scanner recovered mid-lane (owner TCC allow) with no clamd action by the lane. Consequences: (1) deriving the beacon target now bricks PDA startup on both binaries until the builder is fixed — isolation lane 230 dispatched; (2) lane 218 stamps are not live (HEAD binary built but not running), so R1 rerun first restarts PDA on the HEAD binary with the BASELINE config (beacon target not required for R1) — lane 231. Evidence: `.scratch/dev/ember-native/lane229/REPORT.md`.

### Finance builder isolated (lane 230, 2026-12-19): duplicate (host,slug) target rejection, class-wide

Proven at HEAD (byte-identical to the lane-229 binary source): the failing builder is `revenue_recognition_router`, the first `(host, holding_slug)`-keyed finance router fed by the per-company loop (`private_development_api.rs:13653`). Derived config gives h001 two `financeJournalReads` companies `{acme-co, beacon-co}` (parse accepts; multi-company guard at `:13662` doesn't fire — no create/edit/reversal scope keys). The loop pushes one `revenue_targets` entry per company capturing that company's `journal_service`; `RevenueRecognitionHttpTarget` has no company field, so insert at `revenue_recognition_http.rs:120` collides → `FINANCE_REVENUE_CONFIGURATION_INVALID` → mapped to the observed `PRIVATE_API_FINANCE_CONFIGURATION_INVALID` pre-listen. No DB/catalogue/config-key gap exists — the missing artifact is architectural: every `(host, slug)`-keyed router fed from the loop assumes exactly one finance company per holding. Class scope: 41 finance target vectors merged at `private_development_api.rs:16136–16906`, plus `brand_identity_router` (`:16950`) and billing routers (`:17205`). Company-keyed routers (journal-read, due-draft, generic-payment, bank, bank-workspace, root) already dispatch per company correctly. Lead decision: class-wide code fix, no narrowing — hoist company-agnostic pushes to once-per-holding and company-key the four genuine per-company `journal_service` routers (revenue, report, sales-workspace, money) mirroring `finance_journal_detail_http.rs:73`; excluding beacon from those four was considered and rejected (inconsistent surface). Fix lane 233 dispatched (one writer, composition + four finance adapters + brand/billing audit), followed by a scratch-config startup probe lane before any PDA restart. Note: startup success still doesn't prove request success — the Enforced purchase gate leg remains to probe after restart.
