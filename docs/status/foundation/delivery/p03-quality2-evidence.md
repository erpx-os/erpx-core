# P03-QUALITY follow-up evidence (p03-quality2)

Worker evidence lane for `P03-QUALITY` (queue status `blocked`, evidence `delivery/p03-quality.md`). This file rechecks each blocker gate G1–G5 from [p03-quality-evidence.md](p03-quality-evidence.md) against the current tree. It supersedes that file's counts where they differ; it does not edit that file, [p03-quality.md](p03-quality.md), the queue, or any code.

- Prior evidence HEAD: `6777bc0fd500ca4a67e1f903b378ca71992503be`. Container checks below ran at `a9ff7fe501e28a20796d0f03b418a403ce705b91`; comment/GitHub scans ran through `b3926c56c35501901650fce3b8f7237c7afa6a12`; HEAD at writing is `4baf066290e05977bc8379a02c78bc1dae8d30e8` (9 commits since the prior HEAD; the last, `4baf066290`, is docs-only and its diff touches no source, manifest, `crates.csv`, or queue path).
- Commits since the prior HEAD: `ba03f20a00` product UI screens/server backends/sessions workspace, `8dfb3b73d0` family release reviews and phase evidence, `9613e33251` field masking/supplementary menu/receipt lookup, `0307efa8e7` field-sharing API, `ba215d1d10` standalone launcher navigation, `ee4e02b6b7` rendered DOM tests/live round-trip pilots, `a9ff7fe501` composition detail/live test registration/release evidence, `b3926c56c3` P08 gates/Shell parity evidence, `4baf066290` Next.js exit census update. All carry `[skip ci]`.
- Execution: Docker context `colima-erpx-foundation`, `ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`, `docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace` in `/workspace/erpx` for every Cargo invocation; `ERPX_BUN_BIN=/usr/local/bin/bun` (bun 1.4.3) and `CARGO_BUILD_JOBS=1` set inside the exec. Container `erpx-foundation-checkout-arch-rust1991-workspace-1` was up; `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `cargo 1.99.1 (5f94df478 2026-08-27)`. No Cargo ran on the host. Host use was limited to read-only `git show`/`git log`/`git diff`/`git grep` inspection and read-only `gh` probes (credential transport); no GitHub mutation, no Git writes.
- Worktree caution: HEAD advanced three times during this lane (concurrent lead commits). At the container run the tree carried only two modified `.rs` files (`modules/agent/server/src/adapters/supplementary_menu_http.rs`, `platform/ui/src/foundation.rs`) plus untracked evidence/test files from other lanes; no manifest was dirty at the run, so the metadata rows below carry no dirty-only delta. `crates.csv` (SHA-256 `7b38c10bdbef6f68814247e33b341c780858a2c7d6ee8106bce359eb5b141e3b`) and the mounts inventory (SHA-256 `792a906ee86c36405d32aebfeee4248e237df714296741b9218c82d38dddd086`) were byte-identical before and after the container checks, and `git status` stayed clean for both paths, the queue, and `p03-quality.md`.

## Verdicts by queue clause

| Clause | Verdict | Gate |
| --- | --- | --- |
| Code quality | Failed with evidence | G1: 5 of 6 required commands pass; `foundation-crates.py --check` exits 1 (drift grew since prior) |
| Shared Rust reuse | Proven (name/owner scan) | 73 metadata rows: 0 duplicate names, 0 duplicate owner+layer pairs; 0 manifests added since prior HEAD |
| No added comments | Pass on the five-crate gate; fail repo-wide, worsened | G2: +21 lines in `ba03f20a00`; prior `a78379e53e` line persists |
| Caller test results | Cited, not rerun | G3: `verification.md` unchanged since prior HEAD; no `cargo test` in this lane |
| Contracts | Proven (local) | Trace and mounts checks pass (counts below, unchanged) |
| Documentation | Proven (local) | Progress check passes (counts unchanged); full Markdown pass cited, not rerun |
| Markdown sync with GitHub Projects | Prior correction stands; read-only plan clean | G5 lead steps only |
| Dependency direction | Proven under the encoded `check.py` rules | Focus-crate graph unchanged since prior |
| Adapter swapping | Open live limb | G4: `p03.md` item still unchecked; PR has no reported checks |
| Maintenance points | Failed with evidence (quantified) | G1: workspace 47 → 73 members since `crates.csv` regen |

## Required commands (container, `/workspace/erpx`, at `a9ff7fe501`)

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

Exit codes are each command's own. The crates checker also printed a stderr warning that profiles for the non-root `modules/ai-platform/server` package are ignored; it does not change its exit code. The mounts check left `docs/status/foundation/mounts/inventory.json` byte-identical (hash above).

## G1 — Inventory drift (`crates.csv` vs Cargo metadata): still failed, grew by one crate

`crates.csv` still holds 47 rows and was not regenerated since the prior evidence (`git log` over the path since `6777bc0fd5` is empty; hash above unchanged). Current `cargo metadata --locked --no-deps --offline` (the checker's own `rows()` recomputation, in memory, no file written) returns 73 workspace members, up from 72 at the prior HEAD. Root `Cargo.toml` parsed at HEAD lists the same 73 members (no globs).

Absent from `crates.csv` (26 crates, 0 removed; the prior 25 plus `erpx-sessions-server`): `erpx-account-product-ui`, `erpx-admin-product-ui`, `erpx-ai-platform-server`, `erpx-apps-product-ui`, `erpx-assets-product-ui`, `erpx-booking-product-ui`, `erpx-crm-product-ui`, `erpx-customer-product-ui`, `erpx-finance-product-ui`, `erpx-forms-product-ui`, `erpx-it-product-ui`, `erpx-learn-product-ui`, `erpx-legal-portal-product-ui`, `erpx-legal-product-ui`, `erpx-manufacturing-product-ui`, `erpx-people-product-ui`, `erpx-pms-product-ui`, `erpx-portal-product-ui`, `erpx-pos-product-ui`, `erpx-projects-product-ui`, `erpx-recruit-product-ui`, `erpx-sales-product-ui`, `erpx-service-product-ui`, `erpx-sessions-server`, `erpx-supply-product-ui`, `erpx-support-product-ui`.

Changed rows (19; the prior 18 names plus `erpx-platform-runtime-server`):

| Crate | Fields | Delta vs `crates.csv` |
| --- | --- | --- |
| `erpx-platform-runtime-server` | users | +`erpx-sessions-server` only (new since prior) |
| `erpx-client` | deps; users | unchanged from prior (external deps gain; users gain launcher/product UIs/ui) |
| `erpx-crm-server` | deps; users | unchanged (+`erpx-identity-access-server` in both) |
| `erpx-edge` | deps | unchanged (+`erpx-platform-shared-server`) |
| `erpx-identity-access-server` | deps; users | unchanged (+`erpx-crm-server` in both) |
| `erpx-launcher` | deps | unchanged (gains product-ui crates, `erpx-client`, `serde`, `serde_json`) |
| `erpx-platform-shared-server` | deps; users | unchanged (deps +`hex;ring`; users +`erpx-edge`) |
| `erpx-ui` | deps | unchanged (gains product-ui crates + `web-sys`) |
| `erpx-commerce-server`, `erpx-commercial-server`, `erpx-files-server`, `erpx-finance-server`, `erpx-inventory-server`, `erpx-maintenance-server`, `erpx-people-payroll-server`, `erpx-talent-server` | users/deps | unchanged single-field deltas as listed in the prior evidence |
| `erpx-manufacturing-server` | deps | now committed (+`erpx-commerce-server` in `ba03f20a00`); was dirty-only at prior |
| `erpx-platform-administration-server` | deps | now committed (+`erpx-files-server` in `ba03f20a00`); was dirty-only at prior |
| `erpx-work-projection-server` | deps | now committed (+`erpx-commercial-server` in `ba03f20a00`, plus prior committed adds); was partly dirty-only at prior |

Attribution of the growth, both parts committed in `ba03f20a00` ("sessions workspace"): that commit added `modules/sessions/server` to the root workspace members (72 → 73; the manifest pre-existed, and neither the prior root `Cargo.toml` nor `crates.csv` named sessions), which also makes `erpx-sessions-server` the sole new consumer in the runtime-server row (its deps are `erpx-platform-runtime-server;erpx-platform-shared-server;serde;serde_json;sqlx;tokio`). No manifest is dirty at the container run, so unlike the prior lane there is no dirty-only row to caveat: on a settled tree the check still fails on all 26 absent crates and 19 changed rows. Regenerating `crates.csv` (`python3 scripts/docs/foundation-crates.py` without `--check`) is lead work and was not done here.

## G2 — No added comments: five-crate gate passes; repo-wide record worsened by 21 lines

Method (host read-only `git`, commit-to-commit so the dirty tree cannot pollute it): added lines in `*.rs`/`*.ts`/`*.tsx`/`*.mts`/`*.cts` diffs whose first non-space token is `//` (covers `///` and `//!`) or `/*`, excluding `+++` headers. The encoded gate, `scripts/testing/foundation/check.py`, scans only the five Foundation crates and again reported `findings=0` in the container run above.

- Since the prior HEAD (`6777bc0fd5..HEAD`, 9 commits): exactly 21 added line-start comment lines, all in `ba03f20a00`, all outside the five gated crates — `modules/records/server/src/adapters/request_access.rs` 12 (`//!` 8, `///` 4), `modules/marketing/server/src/adapters/native_r3_marketing.rs` 5 (`///`), `modules/platform-administration/server/src/adapters/native_system_evidence/postgres.rs` 2 (`//!`), `modules/learning/server/src/lib.rs` 2 (`//!`). The other 8 commits add 0. The last-10 window therefore totals 21 (all `ba03f20a00`), up from the prior lane's last-10 total of 1.
- The prior lane's single open line persists unchanged: `a78379e53e`, `modules/commercial/server/src/adapters/platform_overview.rs:59` (`/// both reads on its per-Holding pool.`, confirmed by `git grep` at HEAD).
- Net `f037456033^..HEAD` repo-wide adds 266 such lines (prior: 245; the +21 is exactly `ba03f20a00`). The rename caveat is unchanged: 83 are `platform/composition/src/private_development_api.rs`, which entered `platform/` by rename in `d44d6e25ec`, so a net diff counts its pre-existing comments as additions.
- The `f037456033` remediation still holds: net `f037456033^..HEAD` over the original 25 files recomputes to 0 added line-start comment lines (same file list as [p03-quality.md](p03-quality.md)'s table).

Verdict: the five-crate gate passes and the original 84-line failure stays closed, but the repo-wide reading now fails by 21 lines in the last-10 window (all `ba03f20a00`), with the prior `a78379e53e` line still open just outside that window, not the prior 1. See G2 below.

## Shared Rust reuse

`git log --diff-filter=A` over `**Cargo.toml` since the prior HEAD lists no added manifest path (the sessions manifest pre-existed; `ba03f20a00` only registered it as a workspace member, and `ee4e02b6b7` added only a `[[test]]` target to `products/pos/ui/Cargo.toml`). The container name/owner scan over all 73 metadata rows found 0 duplicate crate names and 0 duplicate owner+layer pairs. Limit, unchanged from the prior note: a name/owner scan cannot prove two differently named crates do not implement the same behavior. `check.py` (`findings=0`) additionally pins workspace-inherit settings and renderer ownership for the five focus crates.

## Dependency direction and adapter seams

Encoded rules (`check.py`): `NO_SERVER = {erpx-ui, erpx-client, erpx-catalog}` may not depend on `axum`/`sqlx` or any `*-server` crate; only `erpx-launcher` may select a renderer. The container run reported `findings=0`. The focus-crate graph recomputed in the container is unchanged since the prior evidence: `erpx-edge` → `erpx-platform-shared-server` (committed `edge-identity` feature; edge is outside `NO_SERVER`, so the gate permits it); `erpx-client` and `erpx-catalog` have no local deps; `erpx-ui` depends on the product-ui crates plus `erpx-client` with no composition or `*-server` edge; `erpx-launcher` depends on the same set plus `erpx-ui` and remains sole renderer selector. The inward `erpx-platform-composition` → `erpx-catalog` edge stands as designed. Crate boundaries prove the swap seams exist, not that a live swap was exercised. See G4.

## G3 — Caller test results: still cited, not rerun

No `cargo test` was invoked in this lane, so no fresh pass count is claimed here. `docs/status/foundation/delivery/verification.md` and `p03.md` are both unchanged since the prior HEAD (`git diff 6777bc0fd5..HEAD` over both paths is empty), so the Batch C/D citations recorded there stand exactly as the prior evidence cited them. One partial fresh result landed since the prior lane, in another lane's evidence committed by `8dfb3b73d0`: [p03-render-evidence.md](p03-render-evidence.md) records a container `cargo test --locked -p erpx-ui -p erpx-client` at the prior SHA exiting 0 with `erpx-ui` 236 passed, while its client subtotal, wasm32 check, `dx` re-run, and browser re-run are still marked pending/unverified in that same file. That narrows G3 for the `erpx-ui` suite at the prior SHA only; it does not rerun the verification.md Batch C set. A clean-tree rerun remains outstanding (this tree was dirty and HEAD was moving throughout the lane).

## G5 — GitHub permission and sync claims: prior correction stands, unchanged

Fresh read-only probes this run (`gh` 2.107.0, account `fluke-jesadakorn`) agree with the prior correction; nothing moved:

- `gh auth status` and the `X-Oauth-Scopes` header both list `gist, project, read:org, repo, workflow`; the token carries the `project` write scope and `read:project` does not appear.
- The organization project exists: `gh project view 1 --owner erpx-os` reports "ERPX Community Roadmap", public, 29 items, at [project 1](https://github.com/orgs/erpx-os/projects/1).
- Dry run `python3 scripts/community/sync.py plan` exited 0 with `summary: skip=40` (all milestones/issues "remote unchanged"); zero pending creates or updates, identical to the prior probe.
- `docs/community/views.md` received no commit since the prior HEAD and still records itself as procedure only (state at `553be661c8`: whether any of the fifteen UI-only views exists is unknown until a maintainer creates and verifies them); this lane did not inspect the views.
- Live pull request checked per [p03.md](p03.md): [PR #60](https://github.com/erpx-os/erpx-core/pull/60) is OPEN; at probe time its head `b3926c56c35501901650fce3b8f7237c7afa6a12` equalled local HEAD, and `gh pr checks` reported "no checks reported on the 'codex/erpx-dioxus-foundation' branch", consistent with `[skip ci]` milestone pushes and the deferred final-CI gate. Local HEAD has since advanced by one docs-only commit (`4baf066290`).

No GitHub write of any kind was made in this lane. The queue in this repository remains authoritative; GitHub status alone never certifies completion. The queue entry itself is unchanged since the prior HEAD (`P03-QUALITY` still `blocked`, evidence `delivery/p03-quality.md`; no queue commit in range).

## G4 — Live adapter proof: still open

`p03.md` is unchanged since the prior HEAD, so its P03-QUALITY item "Verify the remaining platform matrix, release bundle size and real service adapters" still carries `[ ]`, as does the release-bundle/GUI limb of P03-RENDER. The render evidence committed since the prior lane (`8dfb3b73d0`) leaves its own re-runs pending in the same file: `dx` build re-run "(Pending `dx` re-run in container)", wasm32 check pending, real-browser fallback matrix "UNVERIFIED (re-run)" with no browser driven and no release bundles present at its inspection, and macOS build "UNVERIFIED in this lane". No commit since the prior HEAD records a live real-service adapter swap, a platform-matrix run, or a fresh bundle-size measurement (searched commit subjects and the evidence files added by `a9ff7fe501`/`b3926c56c3`). [PR #60](https://github.com/erpx-os/erpx-core/pull/60) remains open with no reported checks, so final-CI certification remains owed at the P08 gate.

## Exact unmet gates

- G1 — Inventory/maintenance points (blocks Code quality). `python3 scripts/docs/foundation-crates.py --check` exits 1: `crates.csv` (47 rows, hash above, no regen since `806486f27b`) vs 73 metadata members; 26 crates absent, 19 rows changed, all committed at HEAD with no dirty-manifest component at the container run. Worsened by one absent crate and one changed row since the prior evidence, both from `ba03f20a00` registering `erpx-sessions-server`. Unblock: lead regenerates `crates.csv` on a settled tree and reruns `--check` to exit 0. Not done here (single-file scope).
- G2 — No-added-comments, repo-wide reading. Five-crate gate passes; `f037456033` files net 0. Still open, now 21 lines in the last-10 window plus the older persisted line: `ba03f20a00` adds 21 (`modules/records/server/src/adapters/request_access.rs` 12, `modules/marketing/server/src/adapters/native_r3_marketing.rs` 5, `modules/platform-administration/server/src/adapters/native_system_evidence/postgres.rs` 2, `modules/learning/server/src/lib.rs` 2) and the prior `a78379e53e` line persists at `modules/commercial/server/src/adapters/platform_overview.rs:59`; net since `f037456033^` is 266 (83 attributable to the `d44d6e25ec` rename). Unblock: lead ruling on scope (five-crate vs repo-wide) and, if repo-wide, a removal assignment for those 21 lines plus the persisted `a78379e53e` line. Not done here.
- G3 — Caller suites. `verification.md` Batch C/D results are still cited, not rerun (file unchanged since prior HEAD); the only fresh caller result since the prior lane is the render lane's `erpx-ui` 236-pass recount at the prior SHA, with client/wasm/`dx` verdicts still pending in that file. No `cargo test` was invoked here. Unblock: clean-tree focused rerun by the lead, with broad suites deferred to the final P08 CI gate per [GOAL.md](../../../../GOAL.md).
- G4 — Live adapter proof. Real-service adapter swapping, the remaining platform matrix, and release bundle size stay unchecked in [p03.md](p03.md) (P03-QUALITY item 2, `[ ]` at HEAD); the render evidence's `dx`/browser/macOS re-runs remain pending or unverified in its own text; [PR #60](https://github.com/erpx-os/erpx-core/pull/60) is open with no reported checks, so final-CI certification remains owed at the P08 gate. Unblock: live swap exercise and matrix/bundle evidence under their owning tasks.
- G5 — GitHub sync ritual (lead-owned remainder only). Permission, project existence, and the dry-run plan all still pass with 0 pending; outstanding are only the lead-only steps per [AGENTS.md](../../../../AGENTS.md): execute a sync batch when a delta exists, verify remote state independently afterward, and maintainer configuration of the fifteen UI-only views in `docs/community/views.md` (still procedure-only, not inspected in this lane). No external blocker remains on this clause.

## Method limits

Container results were captured at `a9ff7fe501` while HEAD advanced during the lane; attribution through current HEAD rests on the intervening commits being docs-only for the relevant paths (verified by diff: `b3926c56c3`..`4baf066290` touches no source, manifest, `crates.csv`, or queue path, and the comment scan through `b3926c56c3` already includes every source commit in range). With no dirty manifest at the run, the inventory numbers carry no dirty-only caveat this time, and a settled-tree rerun would shift nothing in `rows()` (dependencies only) unless a manifest changes. Comment counts use net/per-commit diffs over `*.rs`/`*.ts`/`*.tsx`/`*.mts`/`*.cts` added lines only; moved files inflate net counts (noted at `private_development_api.rs`). Reuse evidence is a name/owner scan, not a behavioral equivalence proof. GitHub evidence is read-only (auth scopes, project view, sync dry-run plan, PR head/checks); no sync mutation and no view inspection were performed. Nothing outside this file was written; the mounts inventory and `crates.csv` were hash-guarded and left byte-identical.
