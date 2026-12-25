# P03-QUALITY local evidence

This is the local half of `P03-QUALITY` from the [queue](../queue.json). The [P03 record](p03.md) and the [verification record](verification.md) remain the cited sources for caller suites and live checks. This file records only commands run in this task at the HEAD below, plus the read-only inspections named in the task.

- HEAD: `c0a5b0f86d3515ed43a9ae2eaa616629d5074242` (`git rev-parse HEAD`)
- Queue title checked: code quality, shared Rust reuse, no added comments, caller test results, contracts, documentation, Markdown sync with GitHub Projects, dependency direction, adapter swapping, and the change in maintenance points.
- Worktree caution: the runs below were made in the checkout as found, which had pre-existing uncommitted changes in `Cargo.lock`, `modules/identity-access/server/src/application/work_context.rs`, `modules/identity-access/server/src/domain/work_context.rs`, `platform/client/Cargo.toml`, `platform/client/src/http.rs`, `platform/client/src/lib.rs`, `platform/client/tests/http_inbox.rs`, and `tests/integration/shared.foundation/rust-catalog-verify-http.test.rs`. Cargo metadata therefore reflects that dirty tree. Where a dirty-only effect is identified below, it is marked as such and checked against `git show HEAD:`.

## Verdicts by queue clause

| Clause | Verdict | Evidence in this file |
| --- | --- | --- |
| Code quality | Failed with evidence | 5 of 6 required commands pass; `foundation-crates.py --check` fails on a stale `crates.csv` |
| Shared Rust reuse | Proven (name/owner scan) | 6 manifests added since `d1f9fee6ee`; no duplicate crate name or owner+layer |
| No added comments | Failed with evidence | 84 added line-start comment lines in the last 10 commits, all outside the five Foundation crates; the five crates themselves pass |
| Caller test results | Proven by citation | Cited from [verification.md](verification.md); broad suites were not rerun |
| Contracts | Proven (local inventories) | Trace and mounts checks pass with the counts below |
| Documentation | Proven (local inventories) | Progress check passes; the full Markdown pass is cited, not rerun |
| Markdown sync with GitHub Projects | Externally blocked | Token scopes are `read:project` only; no project write scope |
| Dependency direction | Proven | No edge-to-server or ui-to-composition edge among the five focus crates |
| Adapter swapping | Externally blocked (live) | Crate boundaries prove the swap seams; live real-service swapping is the open item in [p03.md](p03.md) |
| Maintenance points | Failed with evidence | Change is quantified (+5 workspace crates, +1 detached fixture); the generated crate inventory drifted |

## Required commands

All six commands were run from the repository root. Exit codes are the command's own.

```text
$ python3 scripts/testing/foundation/check.py --self-test
self-test: 12 cases passed
EXIT:0

$ python3 scripts/testing/foundation/check.py
inspected=erpx-ui,erpx-client,erpx-catalog,erpx-edge,erpx-launcher findings=0 source=cargo
PASS
EXIT:0

$ python3 scripts/docs/foundation-progress.py
141 tasks, handoff and collision checks passed
EXIT:0

$ python3 scripts/docs/foundation-crates.py --check
Traceback (most recent call last):
  File "/Users/fluke/Desktop/Work/erpx/scripts/docs/foundation-crates.py", line 139, in <module>
    main()
    ~~~~^^
  File "/Users/fluke/Desktop/Work/erpx/scripts/docs/foundation-crates.py", line 125, in main
    raise ValueError("crates.csv differs from Cargo metadata")
ValueError: crates.csv differs from Cargo metadata
EXIT:1

$ python3 scripts/docs/foundation-trace.py --check
trace check ok: 1681 cases, 427 alias groups
EXIT:0

$ python3 scripts/docs/foundation-mounts.py --check
routes=1897 jobs=72 -> docs/status/foundation/mounts/inventory.json
EXIT:0
```

The mounts check rewrote its inventory path with identical content: `git status` showed no change to `docs/status/foundation/mounts/inventory.json` after the run.

### `crates.csv` drift detail

`foundation-crates.py` compares `docs/status/foundation/delivery/crates.csv` row-for-row against `cargo metadata --locked --no-deps --offline`. Recomputing its `rows()` in memory (no file written) gave 47 rows on both sides, no added or removed crate, and 3 changed crates:

| Crate | Field | `crates.csv` | Cargo metadata |
| --- | --- | --- | --- |
| `erpx-catalog` | `local_consumers` | empty | `erpx-platform-composition` |
| `erpx-platform-composition` | `dependencies` | without `erpx-catalog` | with `erpx-catalog` |
| `erpx-client` | `dependencies` | empty | `web-sys` |

The first two rows are stale at clean HEAD: `git show HEAD:platform/composition/Cargo.toml` contains `erpx-catalog = { workspace = true, optional = true }` and the `existing-business` feature entry `dep:erpx-catalog`, added in `5b9d7ee15a`, while `crates.csv` was last regenerated in `97ac29791e`. The third row is dirty-tree only: `git show HEAD:platform/client/Cargo.toml` has no dependencies, and the `web-sys` dependency comes from the pre-existing uncommitted `platform/client/Cargo.toml` change (`[target.'cfg(target_arch = "wasm32")'.dependencies] web-sys = { version = "=0.3.104", features = ["XmlHttpRequest"] }`). On a clean tree the check would still fail on the first two rows. Regenerating `crates.csv` is lead work and was not done here.

## (a) No added comments, last 10 commits

Method: net diff and per-commit diff over the same range, restricted to Rust and TypeScript sources, counting only added lines (`+` lines, excluding `+++` headers) whose first non-space token is `//`, `///`, `//!`, or `/*`. Inline occurrences were counted separately with a preceding-character rule that excludes URLs (`://`).

```bash
git diff HEAD~10 HEAD -- '*.rs' '*.ts' '*.tsx' '*.mts' '*.cts'
git log -10 -p --no-merges -- '*.rs' '*.ts' '*.tsx' '*.mts' '*.cts'
```

Both scans agree: 84 added line-start comment lines, 0 inline comment hits, 0 block-comment (`/*`) line starts, in 25 files, all Rust (`*.rs`); no TypeScript file appears. By kind: `///` doc comments 54, `//!` inner-doc comments 16, `//` line comments 14. By commit: all 84 are in `f03745603399ec2f76c1393f3aa45926d1eb24df` ("Integrate native composition and owners, talent attachment lease, test gate fixes"); the other 9 of the last 10 commits added 0 line-start comment lines by this method.

| Added lines | Path |
| --- | --- |
| 26 | `modules/work-projection/server/src/domain/native_r3_staff.rs` |
| 7 | `modules/finance/server/src/adapters/native_r3_posting_prereq_pg.rs` |
| 6 | `platform/composition/src/files_object_store.rs` |
| 6 | `platform/composition/src/records.rs` |
| 5 | `modules/finance/server/src/application/finance_statement_package.rs` |
| 4 | `modules/inventory/server/src/public/landed_cost_attachment_purchase.rs` |
| 4 | `platform/composition/src/procurement.rs` |
| 3 | `modules/finance/server/src/adapters/finance_bank_match_command.rs` |
| 3 | `modules/finance/server/src/adapters/hospitality_tax_documents_http.rs` |
| 2 | `modules/collaboration/server/src/domain/calendar_command.rs` |
| 2 | `modules/finance/server/src/adapters/finance_payment_command.rs` |
| 2 | `modules/finance/server/src/adapters/finance_statement_package.rs` |
| 2 | `modules/procurement/server/src/adapters/mod.rs` |
| 1 | `modules/collaboration/server/src/adapters/push_session_backend.rs` |
| 1 | `modules/collaboration/server/src/domain/web_push_codec.rs` |
| 1 | `modules/files/server/src/application/attachment_bind_assembly.rs` |
| 1 | `modules/files/server/src/domain/current_attachment_actor.rs` |
| 1 | `modules/finance/server/src/adapters/asset_accounting_postgres.rs` |
| 1 | `modules/finance/server/src/adapters/finance_ai_loop.rs` |
| 1 | `modules/finance/server/src/adapters/finance_year_closing_command.rs` |
| 1 | `modules/sales/server/src/adapters/native_lane_30/read_execute.rs` |
| 1 | `modules/work-projection/server/src/adapters/staff_presentation.rs` |
| 1 | `modules/work-projection/server/src/domain/front_catchall.rs` |
| 1 | `platform/composition/src/pms_import_http.rs` |
| 1 | `platform/composition/src/pos_images.rs` |

Scope note: `scripts/testing/foundation/check.py` enforces the comment ban only inside the five Foundation crates (`erpx-ui`, `erpx-client`, `erpx-catalog`, `erpx-edge`, `erpx-launcher`) and reported `findings=0` there. Every hit above is outside those five crates, in `modules/*/server` or `platform/composition`. Against the repository-wide "add no comments" rule the last-10 record fails; against the five-crate Foundation gate it passes. This scan counts added lines only, so a comment moved within a file still counts as added, and comments added and removed again inside the range would appear only in the per-commit scan (the two scans agree here, so none did).

## (b) Shared Rust reuse since baseline `d1f9fee6ee`

```bash
git log --diff-filter=A --name-only --pretty=format:'COMMIT %H %s' d1f9fee6ee..HEAD -- '**Cargo.toml' 'Cargo.toml'
```

Result: 6 manifests added on this branch, in 2 commits (`9ec3755239` and `032d25f17f`):

| Manifest | Crate | Role |
| --- | --- | --- |
| `apps/launcher/Cargo.toml` | `erpx-launcher` | Workspace member |
| `platform/catalog/Cargo.toml` | `erpx-catalog` | Workspace member |
| `platform/client/Cargo.toml` | `erpx-client` | Workspace member |
| `platform/edge/Cargo.toml` | `erpx-edge` | Workspace member |
| `platform/ui/Cargo.toml` | `erpx-ui` | Workspace member |
| `fixtures/external-product/Cargo.toml` | `erpx-external-product-fixture` | Detached fixture (`[workspace]` of its own, depends on `erpx-catalog` by path; absent from the 47-row `crates.csv`) |

The workspace grew from 42 members to 47. Duplicate-owner scan over the 47 `crates.csv` rows: 0 duplicate crate names, 0 duplicate owner+layer pairs, and each added name token (`catalog`, `client`, `edge`, `ui`, `launcher`) matches exactly one crate. No obvious duplicate-owner implementation is visible by crate name. Limit: this is a name/owner scan only; it cannot prove that two differently named crates do not implement the same behavior.

## (c) Dependency direction

Method: `cargo metadata --locked --no-deps --offline --format-version 1`, then direct and transitive local-dependency walks for the five focus crates. `check.py` independently reported the same five packages with `findings=0` (including its server-dependency, renderer-ownership, and workspace-inherit rules).

| Crate | Direct dependencies | Transitive local | Violations |
| --- | --- | --- | --- |
| `erpx-edge` | `axum, tokio, tower, url` | none | none |
| `erpx-client` | `web-sys` (dirty tree only; empty at clean HEAD) | none | none |
| `erpx-catalog` | `hex, ring, serde, serde_json` | none | none |
| `erpx-ui` | `dioxus, erpx-client` | `erpx-client` | no composition, no `*-server` |
| `erpx-launcher` | `dioxus, erpx-ui, web-sys` | `erpx-ui, erpx-client` | no composition, no `*-server` |

No `erpx-edge` → server edge and no `erpx-ui` → composition edge exists, directly or transitively. The inward composition edge does exist as designed: `erpx-platform-composition` depends on `erpx-catalog`. Adapter seams visible at this level: the edge has no local crate dependency, the UI depends only on the client crate, and only `erpx-launcher` selects a renderer (enforced by `check.py`).

## (d) Caller test results (cited, not rerun)

Broad suites were not rerun in this task, per instructions. The [verification record](verification.md) already records, among others:

- Batch C: the reproduce set (`erpx-edge`, `erpx-catalog`, `erpx-client`, `erpx-ui`) passed 118 tests with strict Clippy clean, and `catalog_verify_http` passed 11/11 through the real composition route.
- Batch C: composition lib/binary checks with `existing-business` passed, root `tsc --noEmit` passed, suite catalogue counted 2,736 suites, and Foundation self-checks were 12 cases with 0 findings.
- Batch D: the P03-CUT shadow matrix behind the edge proxy on `127.0.0.1:3310` passed for the recorded host, sanitization, and refusal cases, with the signed-in cookie matrix still open.
- Earlier sections: 1,662 tests passed across nine selected Rust test targets, and the PostgreSQL portal/purchase/approval suites passed with the counts recorded there.

These citations are exactly as recorded; this task did not reproduce them, and the dirty worktree noted above means a clean-tree rerun belongs to the lead's gate.

## GitHub Projects sync (read-only probe)

`gh` 2.107.0 is installed. Read-only probes only; nothing was created or modified:

```bash
gh auth status
gh api user --jq '{login:.login}'
gh api -i user   # X-Oauth-Scopes header
gh api orgs/erpx-os/projects
```

Observed: the active account is `fluke-jesadakorn`; `gh api user` returned `{"login":"fluke-jesadakorn"}` with exit 0. Token scopes from both `gh auth status` and the `X-Oauth-Scopes` response header are `gist, read:org, read:project, repo, workflow` — `read:project` only, with no project write scope. `gh api orgs/erpx-os/projects` exited 1 with `{"message":"Not Found","status":"404"}`. This matches the recorded state in [p03.md](p03.md) and [verification.md](verification.md) (Batch A: token carries `read:project` only, no `erpx-os` organization project exists yet, personal board untouched). Verdict: externally blocked until a token with project write access is granted; the Git queue stays authoritative.

## Remaining open items

- Regenerate `crates.csv` on a clean tree and rerun `python3 scripts/docs/foundation-crates.py --check` until it passes; the `erpx-catalog`/`erpx-platform-composition` drift is already present at HEAD.
- Decide the repository-wide comment record (84 added lines in `f037456033`) against the five-crate gate that passes; fixes to those files are outside this task's single-file scope.
- Platform matrix, release bundle size, and live real-service adapter swapping remain as recorded open in [p03.md](p03.md); no CI was run here.
- GitHub Projects publication remains blocked on token project-write scope; see the probe above.

## P03-QUALITY comment-policy limb — worker result, 2026-12-16

- HEAD: `6d7fa66fd3fa6ba360e10c817563ddf168ee3a4b` (`git rev-parse HEAD`, clean tree at start).
- Method: `git show f03745603399ec2f76c1393f3aa45926d1eb24df -- '*.rs'` enumerated per file; added lines whose first non-space token is `//` were removed from the working tree. This reproduces the table above exactly: 84 lines in 25 files (`///` 54, `//!` 16, `//` 14). No added `/*` block-comment lines exist in that commit, and no true trailing comments were added: the only 13 added non-line-start lines containing `//` are URLs inside string literals (`https://…`, `postgres://…`), left untouched.
- Removed: 66 lines in 20 files (`///` 42, `//!` 16, `//` 8), all still present verbatim at HEAD before removal. Two bare `//!` lines were ambiguous (each file holds a second pre-existing bare `//!`); those were removed by their f037 hunk context (`web_push_codec.rs` after the UTF-16-units line; `finance_year_closing_command.rs` after the `(FIND-2 / W-YC-MONEY).` line), leaving the pre-existing bare `//!` in each file.

Removed lines by tree:

| Lines | Tree | Files |
| --- | --- | --- |
| 4 | `modules/collaboration/server` | `adapters/push_session_backend.rs` 1, `domain/calendar_command.rs` 2, `domain/web_push_codec.rs` 1 |
| 2 | `modules/files/server` | `application/attachment_bind_assembly.rs` 1, `domain/current_attachment_actor.rs` 1 |
| 25 | `modules/finance/server` | `adapters/asset_accounting_postgres.rs` 1, `adapters/finance_ai_loop.rs` 1, `adapters/finance_bank_match_command.rs` 3, `adapters/finance_payment_command.rs` 2, `adapters/finance_statement_package.rs` 2, `adapters/finance_year_closing_command.rs` 1, `adapters/hospitality_tax_documents_http.rs` 3, `adapters/native_r3_posting_prereq_pg.rs` 7, `application/finance_statement_package.rs` 5 |
| 4 | `modules/inventory/server` | `public/landed_cost_attachment_purchase.rs` 4 |
| 2 | `modules/procurement/server` | `adapters/mod.rs` 2 |
| 1 | `modules/sales/server` | `adapters/native_lane_30/read_execute.rs` 1 |
| 28 | `modules/work-projection/server` | `adapters/staff_presentation.rs` 1, `domain/front_catchall.rs` 1, `domain/native_r3_staff.rs` 26 |

Skipped (remaining f037-added comment lines not removed here):

| Lines | Path | Reason |
| --- | --- | --- |
| 6 | `platform/composition/src/files_object_store.rs` | `platform/` out of scope / do-not-touch |
| 6 | `platform/composition/src/records.rs` | `platform/` out of scope / do-not-touch |
| 4 | `platform/composition/src/procurement.rs` | `platform/` out of scope / do-not-touch |
| 1 | `platform/composition/src/pms_import_http.rs` | `platform/` out of scope / do-not-touch |
| 1 | `platform/composition/src/pos_images.rs` | `platform/` out of scope / do-not-touch |

`modules/identity-access/**`, `tests/**`, and the `legal`, `maintenance`, `operations`, `pms`, and `talent` server trees each contributed 0 f037-added comment lines, so there was nothing to skip there; the identity tree remains another lane's exclusive scope regardless.

Diff verification: `git diff` after editing shows 20 files changed, 66 deletions, 0 insertions; every deleted line is a line-start comment and every hunk sits in genuine comment context (no signature, SQL, string-literal, or attribute change). Several removals are single lines from the middle of older comment blocks; those pre-existing surrounding comment lines remain, per the exactly-the-f037-lines brief.

Workspace check (`RUSTC_WRAPPER=""`, `PKG_CONFIG_PATH=/opt/homebrew/opt/libarchive/lib/pkgconfig`):

```text
cargo check --locked --workspace --all-targets --keep-going --message-format short
EXIT:101
```

8 targets failed, none with a missing-docs error and none caused by the comment removals (all are unresolved-name or signature-mismatch errors in files outside this diff; the worktree also carried other lanes' uncommitted edits during the run):

| Crate (target) | Errors | First error |
| --- | --- | --- |
| `erpx-legal-server` (lib test) | 1 | `native_r3_legal_portal/postgres.rs:2694` E0425 `PURCHASE_PREDICATE_OPEN` not found |
| `erpx-collaboration-server` (lib test) | 2 | `tests/unit/collaboration/rust-support-notifications-oracle.rs:128` E0599 no `from_str` on `SupportNotificationEffect` |
| `erpx-collaboration-server` (test `collaboration_pg_postgres`) | 1 | `rust-collaboration-pg-postgres.test.rs:524` E0061 method takes 1 argument, 7 supplied |
| `erpx-collaboration-server` (test `social_source_postgres`) | 1 | `rust-social-source-postgres.test.rs:547` E0061 function takes 2 arguments, 9 supplied |
| `erpx-operations-server` (test `guided_intake_postgres`) | 1 | `rust-guided-intake-postgres.test.rs:135` E0050 `complete` has 9 parameters, trait declares 2 |
| `erpx-finance-server` (lib test) | 50 | `attachment_command_boundary.rs:680` E0425 `FinanceCapabilityPurpose` not found |
| `erpx-inventory-server` (lib test) | 8 | `lot_attachment_purchase.rs:190` E0425 `InventoryPurchasedAccessCodes` not found |
| `erpx-files-server` (lib test) | 3 | `generic_attachment_bind.rs:598` E0425 `target_type` not found |

Attribution check: one of the 50 finance errors falls in a touched file (`hospitality_tax_documents_http.rs:476` E0433 `HeaderName` not found), but HEAD already uses `HeaderName` at line 479 with no import, so that failure pre-dates this change and is unchanged by it except for the 3-line shift. No error references any other touched file.

Remaining: the 18 `platform/composition` lines above still stand against a repository-wide reading of the no-added-comments rule and need their own assignment if that reading is intended; the workspace check should be rerun on a settled tree once the concurrent lanes finish.

## P03-QUALITY composition comment limb — worker result, 2026-12-16

- HEAD at start: `737d7599cc2c69b385f5c0bad26d6e508aa2df9d` (`git rev-parse HEAD`, matching the assignment). HEAD advanced during the task to `5cfe81d2d964942ead0b88a1121fb11afead78d9` (identity-access fixtures only; none of the five files below), so the edits and check were made on the current tree.
- Method: `git show f037456033 -- <files>` enumerated the added line-start comment lines per file; exactly those lines were removed, including the single middle line of a pre-existing doc block in `pos_images.rs`. No bare `//!` lines and no trailing comments were added by that commit in these files. All pre-existing comments and code are untouched.
- Removed: 18 lines — `platform/composition/src/files_object_store.rs` 6, `platform/composition/src/records.rs` 6, `platform/composition/src/procurement.rs` 4, `platform/composition/src/pms_import_http.rs` 1, `platform/composition/src/pos_images.rs` 1.
- Diff verification: `git diff` shows 5 files changed, 18 deletions, 0 insertions in the `.rs` files; every deleted line is one of the enumerated f037-added comment lines.
- Check (`RUSTC_WRAPPER=""`, `PKG_CONFIG_PATH=/opt/homebrew/opt/libarchive/lib/pkgconfig`): `cargo check --locked -p erpx-platform-composition --lib --features existing-business --message-format short` passed (`Finished dev profile in 8.30s`, no errors).

## Wave-1 blocker entry — 2026-12-19 (base `6687c2ac535b40c0028b29cef151e57b2c691161`)

- First remaining blocker (Code quality clause): `docs/status/foundation/delivery/crates.csv` differs from Cargo metadata. Gate not waived and not marked passed; no fix applied in this lane.
- Reproduction (single container check per wave-1 discipline; no cargo build run):

```text
$ export DOCKER_CONTEXT=colima-erpx-foundation ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1
$ docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace python3 scripts/docs/foundation-crates.py --check
warning: profiles for the non root package will be ignored, specify profiles at the workspace root:
package:   /workspace/erpx/modules/ai-platform/server/Cargo.toml
workspace: /workspace/erpx/Cargo.toml
Traceback (most recent call last):
  File "/workspace/erpx/scripts/docs/foundation-crates.py", line 139, in <module>
    main()
    ~~~~^^
  File "/workspace/erpx/scripts/docs/foundation-crates.py", line 125, in main
    raise ValueError("crates.csv differs from Cargo metadata")
ValueError: crates.csv differs from Cargo metadata
EXIT:1
```

- Attribution: HEAD `77af4dae352a1af58009784b743aaba91b053e4a` is one queue commit above the stated base and is identical to it for this file, `crates.csv`, and the manifests below. Clean-tree drift is proven by committed rows alone: `erpx-client` row lists dependencies `web-sys` only, while committed `platform/client/Cargo.toml` also declares `getrandom`, `hex`, `percent-encoding`, `serde_json`, `sha2`; `erpx-ui` row lists `dioxus;erpx-client`, while committed `platform/ui/Cargo.toml` also declares 21 `erpx-*-product-ui` path dependencies and target `web-sys`. The original `erpx-catalog`/`erpx-platform-composition` drift above is already reflected in the committed rows. Dirty-tree addition: the working tree also carries another lane's uncommitted `erpx-legal-portal-product-ui` dependency in `platform/ui/Cargo.toml` (and one `Cargo.lock` line), so regenerating here would bake in uncommitted work.
- Owning path and smallest unblock: `crates.csv` is generated by `scripts/docs/foundation-crates.py` and its regeneration is lead work on a clean tree (see above). Smallest unblock: on a settled clean tree, the lead runs `python3 scripts/docs/foundation-crates.py` in the workspace container, then reruns the `--check` command above until it passes. Do not hand-edit `crates.csv`.

Ember lead update — 2026-12-19: `crates.csv` regenerated from Cargo metadata in the Foundation container (`python3 scripts/docs/foundation-crates.py`, then `--check` passes; members=73, ui_crates=25). The Code quality clause's first blocker above is cleared on the regenerated file; the f037 comment limb (25 files), GitHub Projects write scope, and final-CI gate remain open. P03-QUALITY stays blocked; no waiver.

Ember lead update — 2026-12-25 (takeover26): `crates.csv` regenerated at commit `24d81e65a0d0c00133034264f083a26c85ea541e` via `python3 scripts/docs/foundation-crates.py` (`members=76 ui_crates=27 ui_forbidden=0`); `--check` passes with `EXIT:0`; the `erpx-contracts` row (absent since `c72bcf8d3a`) is restored and 11 drifted rows updated. Five-crate added-comment gate: `python3 scripts/testing/foundation/check.py` reports `findings=0` / `PASS`. Card boxes .01 (regen) and .02 (zero added comments, five-crate scope) are proven at this vintage and ticked on Project #1. P03-QUALITY remains Blocked: .03 platform matrix (fresh one-HEAD bundle sizes and per-variant adapter swaps) and .04 card/milestone link-back remain open; no acceptance is inferred.
