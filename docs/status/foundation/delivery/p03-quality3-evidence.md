# P03-QUALITY evidence, third lane (p03-quality3)

Worker evidence lane for `P03-QUALITY` (queue status `blocked`, evidence `delivery/p03-quality.md`). This file rechecks gates G1–G5 from [p03-quality-evidence.md](p03-quality-evidence.md) and [p03-quality2-evidence.md](p03-quality2-evidence.md) against the live tree, and records for every queue clause what remains unproven, what evidence would close it, and the smallest next step. It supersedes those files' counts where they differ; it does not edit them, the queue, or any code.

- HEAD: `53a1f03d6eb84423a740f0fd9fa22b44de0564f0` (`git rev-parse HEAD`), equal to [PR #60](https://github.com/erpx-os/erpx-core/pull/60) head at probe time. Prior writing HEAD was `4baf066290e05977bc8379a02c78bc1dae8d30e8`; the 4 commits since are `283d8a7baa` and `e17cdbbf49` (live round-trip pilots), `a359776eeb` and `53a1f03d6e` (docs). Their combined diff touches only docs, five `[[test]]` registrations in `platform/composition/Cargo.toml`, and six new integration test files; no source, dependency manifest, `crates.csv`, queue, `p03.md`, or `verification.md` path changed.
- Execution: Docker context `colima-erpx-foundation`, `ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`, `docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace` in `/workspace/erpx` for every Cargo invocation (the Python checkers reach Cargo only inside that exec); `ERPX_BUN_BIN=/usr/local/bin/bun` (bun 1.4.3) and `CARGO_BUILD_JOBS=1` set inside the exec. Container `erpx-foundation-checkout-arch-rust1991-workspace-1` was up; `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `cargo 1.99.1 (5f94df478 2026-08-27)`. No Cargo ran on the host. Host exceptions, both read-only: `git` inspection, and `gh` probes run unsandboxed after the sandboxed runs timed out on `api.github.com` (credential transport only; no GitHub mutation, no Git writes).
- Worktree caution: the bind-mounted tree was dirty (other lanes' `.rs` edits plus two uncommitted `[[test]]` blocks in `platform/composition/Cargo.toml`). No dirty manifest changes any dependency, so `rows()` output carries no dirty-only delta this lane; the dirty `.rs` diff adds 0 line-start comment lines. `crates.csv` (SHA-256 `7b38c10bdbef6f68814247e33b341c780858a2c7d6ee8106bce359eb5b141e3b`) and the mounts inventory (SHA-256 `792a906ee86c36405d32aebfeee4248e237df714296741b9218c82d38dddd086`) were byte-identical before and after the container checks.

## Verdicts by queue clause

| Clause | Verdict | Gate |
| --- | --- | --- |
| Code quality | Failed with evidence | G1: 5 of 6 required commands pass; crates check exits 1 |
| Shared Rust reuse | Proven (name/owner scan) | 73 rows: 0 duplicate names or owner+layer pairs |
| No added comments | Pass on five-crate gate; open repo-wide | G2: 0 new since prior HEAD; net 266 stands |
| Caller test results | Cited, not rerun | G3: verification record unchanged; no `cargo test` here |
| Contracts | Proven (local) | Trace and mounts checks pass (counts below) |
| Documentation | Proven (local) | Progress check passes; full Markdown pass cited |
| Markdown sync with GitHub Projects | Read-only plan clean | G5 lead steps only |
| Dependency direction | Proven under encoded rules | `check.py` findings=0; quality layering intact |
| Adapter swapping | Open live limb | G4: `p03.md` item still unchecked |
| Maintenance points | Failed with evidence | G1: workspace 47 → 73 since `crates.csv` regen |

## Acceptance criteria: status, closing evidence, smallest next step

| Criterion | Status | Evidence that closes it | Smallest next step |
| --- | --- | --- | --- |
| Code quality gates | Unproven (1 of 6 red) | All six required commands exit 0 on a settled tree | Lead regenerates `crates.csv`, reruns `--check` (G1) |
| Shared Rust reuse | Proven by scan only | Behavioral duplicate audit, or lead acceptance of scan limit | Lead records scan-limit acceptance; no code step |
| No added comments | Five-crate pass; repo-wide unproven | Lead scope ruling, plus 0 added lines repo-wide if repo-wide | Ruling first; then remove newest 23 lines (G2) |
| Caller tests | Unproven (cited only) | Fresh container `cargo test` counts at HEAD | Focused rerun of the four focus crates (G3) |
| Contracts | Proven (local) | Already closed locally; final-CI rerun at P08 | None before final gate |
| Documentation | Proven (local) | Already closed locally; full Markdown pass at final gate | None before final gate |
| GitHub Projects sync | Lead ritual open | Sync batch on next delta + independent remote verify | Run one batch when a delta exists (G5) |
| Dependency direction | Proven under `check.py` | Already closed under encoded rules | None; keep gate in final CI |
| Adapter swapping (live) | Unproven | Live real-service swap + platform matrix + bundle at HEAD | One swap exercise + matrix run (G4) |
| Maintenance points | Unproven (drift quantified) | `crates.csv` regenerated; drift 0 | Same regeneration as G1 |

## Required commands (container, `/workspace/erpx`, at `53a1f03d6e`)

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

Exit codes are each command's own. The crates checker also printed the standing stderr warning that profiles for the non-root `modules/ai-platform/server` package are ignored; it does not change its exit code. The mounts check left `docs/status/foundation/mounts/inventory.json` byte-identical (hash above).

## G1 — Inventory and maintenance points: still failed, identical drift

`crates.csv` still holds 47 rows (hash above; last regenerated in `806486f27b`, no commit since the prior lane). The checker's own `rows()` recomputation inside the container returns 73 workspace members, root `Cargo.toml` lists the same 73, and the dirty composition manifest adds only `[[test]]` targets, which `rows()` ignores. Drift is therefore exactly the prior lane's, all committed at HEAD: 26 crates absent, 0 removed, 19 rows changed.

Absent from `crates.csv`: `erpx-account-product-ui`, `erpx-admin-product-ui`, `erpx-ai-platform-server`, `erpx-apps-product-ui`, `erpx-assets-product-ui`, `erpx-booking-product-ui`, `erpx-crm-product-ui`, `erpx-customer-product-ui`, `erpx-finance-product-ui`, `erpx-forms-product-ui`, `erpx-it-product-ui`, `erpx-learn-product-ui`, `erpx-legal-portal-product-ui`, `erpx-legal-product-ui`, `erpx-manufacturing-product-ui`, `erpx-people-product-ui`, `erpx-pms-product-ui`, `erpx-portal-product-ui`, `erpx-pos-product-ui`, `erpx-projects-product-ui`, `erpx-recruit-product-ui`, `erpx-sales-product-ui`, `erpx-service-product-ui`, `erpx-sessions-server`, `erpx-supply-product-ui`, `erpx-support-product-ui`.

Changed rows (19) and deltas vs `crates.csv` (`deps` = `dependencies`, `users` = `local_consumers`): `erpx-client` deps gain `getrandom;hex;percent-encoding;serde_json;sha2`, users gain launcher/product UIs/ui; `erpx-commerce-server` users +`erpx-manufacturing-server`; `erpx-commercial-server` users +`erpx-work-projection-server`; `erpx-crm-server` deps/users +`erpx-identity-access-server`; `erpx-edge` deps +`erpx-platform-shared-server`; `erpx-files-server` users +`erpx-platform-administration-server`, +`erpx-work-projection-server`; `erpx-finance-server` users +`erpx-talent-server`; `erpx-identity-access-server` deps/users +`erpx-crm-server`; `erpx-inventory-server` users +`erpx-maintenance-server`; `erpx-launcher` deps gain product-ui crates, `erpx-client`, `serde`, `serde_json`; `erpx-maintenance-server` deps +`erpx-inventory-server`; `erpx-manufacturing-server` deps +`erpx-commerce-server`; `erpx-people-payroll-server` users +`erpx-work-projection-server`; `erpx-platform-administration-server` deps +`erpx-files-server`; `erpx-platform-runtime-server` users +`erpx-sessions-server`; `erpx-platform-shared-server` deps +`hex;ring`, users +`erpx-edge`; `erpx-talent-server` deps +`erpx-finance-server`; `erpx-ui` deps gain product-ui crates + `web-sys`; `erpx-work-projection-server` deps +`erpx-commercial-server`, +`erpx-files-server`, +`erpx-manufacturing-server`.

Live quality check: the `erpx-quality-server` row is byte-identical in metadata and `crates.csv` (owner `quality`, layer `server`; consumers `erpx-collaboration-server;erpx-inventory-server;erpx-platform-composition;erpx-work-projection-server`). Its manifest changed in `ba03f20a00` only by adding a `[[test]]` target, which is why the row did not drift. Closing evidence: lead runs `python3 scripts/docs/foundation-crates.py` (no `--check`) on a settled tree and reruns `--check` to exit 0. Smallest next step: that single regeneration; no manifest edit is needed first.

## G2 — No added comments: clean since prior HEAD; repo-wide record unchanged at 266

Method (host read-only `git`, commit-to-commit so the dirty tree cannot pollute it): added lines in `*.rs`/`*.ts`/`*.tsx`/`*.mts`/`*.cts` diffs whose first non-space token is `//` (covers `///` and `//!`) or `/*`, excluding `+++` headers. The encoded gate, `scripts/testing/foundation/check.py`, scans only the five Foundation crates and again reported `findings=0` in the container run above.

- Since the prior HEAD (`4baf066290..HEAD`, 4 commits) and over the last-10 window: exactly 0 added line-start comment lines (per-commit: `283d8a7baa` 0, `e17cdbbf49` 0, `a359776eeb` 0, `53a1f03d6e` 0). The prior lane's 21 lines in `ba03f20a00` have aged out of the last-10 window but remain in the net count below. The dirty working-tree diff also adds 0.
- Net `f037456033^..HEAD` repo-wide still adds 266 such lines in 65 files. The rename caveat is unchanged: 83 are `platform/composition/src/private_development_api.rs`, which entered `platform/` by rename in `d44d6e25ec`, so a net diff counts its pre-existing comments as additions.
- The `f037456033` remediation still holds: net over the original 25 files recomputes to 0.
- Persisted newest lines outside the five-crate gate: `a78379e53e`, `modules/commercial/server/src/adapters/platform_overview.rs:59` (`/// both reads on its per-Holding pool.`); the four `ba03f20a00` files (`modules/records/server/src/adapters/request_access.rs` 12, `modules/marketing/server/src/adapters/native_r3_marketing.rs` 5, `modules/platform-administration/server/src/adapters/native_system_evidence/postgres.rs` 2, `modules/learning/server/src/lib.rs` 2); and one quality-tree line, `modules/quality/server/src/domain/quality.rs:440` (`/// Trimmed text length counted in Unicode scalars.`). For scale: the quality crate holds 927 pre-existing line-start comment lines across 69 `.rs` files at HEAD; only the 1 line above counts as added since `f037456033^`.

Verdict: the five-crate gate passes and no new violation landed since the prior lane, but a repo-wide reading still fails (266 net, 183 after the rename caveat). Closing evidence: a lead ruling that the rule is five-crate-scoped (then this gate closes with `findings=0`), or repo-wide 0 after removals. Smallest next step: the ruling; if repo-wide, the first removal slice is the 23 newest lines (21 + persisted `a78379e53e` + quality `:440`), each deletable without code change.

## Shared Rust reuse

`git log --diff-filter=A` over `**Cargo.toml` since the prior HEAD lists no added manifest; the only committed manifest change is the five `[[test]]` registrations in `platform/composition/Cargo.toml`, and the dirty tree adds two more of the same kind. The container scan over all 73 metadata rows found 0 duplicate crate names and 0 duplicate owner+layer pairs, and `rows()` reported no UI forbidden dependencies. Limit, unchanged: a name/owner scan cannot prove two differently named crates do not implement the same behavior. Closing evidence for full proof would be a behavioral duplicate audit; smallest next step is lead acceptance of the scan limit (or scoping such an audit), since no duplicate is visible to justify code work.

## Dependency direction and adapter seams (live quality/platform code)

Encoded rules (`check.py`): `NO_SERVER = {erpx-ui, erpx-client, erpx-catalog}` may not depend on `axum`/`sqlx` or any `*-server` crate; only `erpx-launcher` may select a renderer. Findings were 0 again. The focus graph is unchanged: `erpx-edge` → `erpx-platform-shared-server` (committed `edge-identity` feature; edge sits outside `NO_SERVER`); `erpx-client` and `erpx-catalog` have no local deps; `erpx-ui` depends on the product-ui crates plus `erpx-client` with no composition or `*-server` edge; `erpx-launcher` depends on the same set plus `erpx-ui` and remains sole renderer selector. The inward `erpx-platform-composition` → `erpx-catalog` edge stands as designed.

Live quality code (`modules/quality/server`, crate `erpx-quality-server`) follows the same inward pattern: `domain/` (`quality`, `quality_alert_queue`, `quality_evidence`) ← `application/` ← `adapters/` (Postgres and HTTP, mostly `pub(crate)`) with `public/` re-exporting the consumer surface. Its dependencies are `serde`, `serde_json`, `futures-util`, `hex`, `sha2`, `time`, `url`, `sqlx`, `erpx-platform-shared-server`, `erpx-platform-runtime-server`, and `erpx-files-server`; consumers (`erpx-collaboration-server`, `erpx-inventory-server`, `erpx-work-projection-server`, and optionally `erpx-platform-composition`) bind the `public` exports. Fourteen `[[test]]` targets are registered (unit, HTTP, and Postgres integration). This proves seams exist; it does not prove a live swap was exercised (G4).

## G3 — Caller test results: still cited, not rerun

No `cargo test` was invoked in this lane, so no fresh pass count is claimed here. `verification.md` and `p03.md` are unchanged since the prior HEAD (empty `git log` over both paths in `4baf066290..HEAD`), so the Batch C/D citations stand exactly as recorded. [p03-render-evidence.md](p03-render-evidence.md) is likewise unchanged since `8dfb3b73d0`: its `erpx-ui` 236-pass recount at the prior SHA stands, with client/wasm/`dx`/browser re-runs still marked pending or unverified in its own text.

One new artifact landed since the prior lane without closing G3: commits `283d8a7baa`/`e17cdbbf49` added six live round-trip Postgres pilot files and five composition registrations (two more registrations sit dirty in other lanes' trees). [p05-exit-live-evidence.md](p05-exit-live-evidence.md) maps those files to families and registrations but states it "claims no test pass: file existence and Cargo registration are mapped, execution is not re-proven here." Registration is not execution, so G3's closing evidence remains a fresh container run. Smallest next step: clean-tree `cargo test --locked -p erpx-edge -p erpx-catalog -p erpx-client -p erpx-ui` in the workspace container by the lead, recording per-crate counts; broad suites stay deferred to the final P08 CI gate per [GOAL.md](../../../../GOAL.md).

## G4 — Live adapter proof: still open; bundle limb partly narrowed in `p03.md`

`p03.md` is unchanged since the prior HEAD, so P03-QUALITY item "Verify the remaining platform matrix, release bundle size and real service adapters" still carries `[ ]`. Two partial narrowings are recorded inside `p03.md` itself and should not be overstated: the P03-RENDER section records a 2026-12-16 headless-Chrome fallback run with release bundle sizes (Blitz web 19,541,901 B, DOM web 20,239,359 B) and the container-rollout section records L11b release builds exiting 0 on 2026-12-17 at `ea65301c18`. Those are dated receipts at older SHAs, not a HEAD measurement, and the QUALITY item above them remains unchecked. Still unproven: the platform matrix (macOS/Linux/WSL 2 × ARM64/AMD64), a HEAD bundle-size measurement, screen-reader/native-keyboard/long-session checks (the last P03-RENDER item, `[ ]`), and any live real-service adapter swap. The render evidence file's own browser/`dx`/macOS re-runs remain pending or unverified in its text. [PR #60](https://github.com/erpx-os/erpx-core/pull/60) is open at HEAD with no reported checks, so final-CI certification remains owed at the P08 gate. Closing evidence: one live swap exercise through a real port (for example `Transport`/`InboxPort` memory↔HTTP, or a catalog store swap), a matrix run record, and bundle sizes measured at the candidate SHA. Smallest next step: the single swap exercise with before/after counts recorded; matrix and bundle follow under their owning tasks.

## G5 — GitHub sync: unchanged, clean read-only plan

Fresh read-only probes this run (`gh`, account `fluke-jesadakorn`; sandboxed attempts timed out on `api.github.com`, so these ran unsandboxed as credential transport):

- Token scopes (`gh auth status` and `X-Oauth-Scopes` agree): `gist, project, read:org, repo, workflow`. The `project` write scope is present; `read:project` does not appear.
- The organization project exists: `gh project view 1 --owner erpx-os` reports "ERPX Community Roadmap", public, at [project 1](https://github.com/orgs/erpx-os/projects/1).
- Dry run `python3 scripts/community/sync.py plan` exited 0 with `summary: skip=40`; zero pending creates or updates, identical to both prior probes.
- `docs/community/views.md` is unchanged since the prior HEAD and still records itself as procedure only (state at `553be661c8`: whether any of the fifteen UI-only views exists is unknown until a maintainer creates and verifies them); this lane did not inspect the views.
- [PR #60](https://github.com/erpx-os/erpx-core/pull/60) is OPEN with head `53a1f03d6eb84423a740f0fd9fa22b44de0564f0` (equal to local HEAD); `gh pr checks` reports no checks on the branch, consistent with `[skip ci]` milestone pushes and the deferred final-CI gate.

No GitHub write of any kind was made in this lane. Outstanding items are lead-only per [AGENTS.md](../../../../AGENTS.md): execute a sync batch when a delta exists (`sync.py plan` shows none), verify remote state independently afterward, and maintainer configuration of the fifteen UI-only views. No external blocker remains on this clause; the queue in this repository remains authoritative and GitHub status alone never certifies completion.

## Exact unmet gates

- G1 — Inventory/maintenance points (blocks Code quality). `foundation-crates.py --check` exits 1: `crates.csv` (47 rows, regen `806486f27b`) vs 73 metadata members; 26 absent, 19 changed, all committed and identical to the prior lane. Closing evidence: regeneration on a settled tree plus `--check` exit 0. Smallest next step: lead regeneration (single command).
- G2 — No-added-comments, repo-wide reading. Five-crate gate passes; 0 lines added since the prior HEAD; original-25 net 0. Open residue: net 266 since `f037456033^` (83 rename-inflated), newest slice 23 lines (`ba03f20a00` 21 across 4 files, `platform_overview.rs:59`, quality `domain/quality.rs:440`). Closing evidence: lead scope ruling, then 0 repo-wide if ruled repo-wide. Smallest next step: ruling, then the 23-line removal slice.
- G3 — Caller suites. `verification.md` results cited, not rerun (file unchanged); new live pilots are registered but explicitly not execution-proven. Closing evidence: fresh per-crate counts at HEAD. Smallest next step: clean-tree focused rerun of the four focus crates in the container.
- G4 — Live adapter proof. Platform matrix, HEAD bundle sizes, and real-service swapping unproven; `p03.md` item still `[ ]`; PR has no reported checks. Closing evidence: live swap record + matrix record + HEAD bundle measurement. Smallest next step: one swap exercise through a real port.
- G5 — GitHub sync ritual (lead-owned remainder only). Scopes, project, and dry-run plan pass with 0 pending. Closing evidence: executed batch on next delta + independent remote verification + maintainer-created views. Smallest next step: batch on next delta; views need a maintainer UI session.

## Method limits

Container results ran at HEAD `53a1f03d6e` on the dirty bind mount; inventory numbers carry no dirty-only caveat because the only dirty manifest adds `[[test]]` targets (verified by diff), but a settled-tree rerun after any future dependency edit will shift `rows()` accordingly. Comment counts use net/per-commit diffs over `*.rs`/`*.ts`/`*.tsx`/`*.mts`/`*.cts` added lines only; moved files inflate net counts (noted at `private_development_api.rs`), and uncommitted lane work is excluded by construction (its current diff adds 0 such lines). Reuse evidence is a name/owner scan, not a behavioral equivalence proof. GitHub evidence is read-only (auth scopes, project view, sync dry-run plan, PR head/checks); no sync mutation and no view inspection were performed, and the sandboxed `gh` timeout that forced unsandboxed probes is recorded above. caller-test and bundle claims are citations of dated receipts, not reruns. Nothing outside this file was written; `crates.csv` and the mounts inventory were hash-guarded and left byte-identical.

