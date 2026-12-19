# P08 gates evidence · Every release gate: proven or unproven, and the final CI gate commands

Lane: P08 evidence only (gates inventory). This file lists every release gate named in
[GOAL.md](../../../../GOAL.md) P08 row, `P08-MATRIX` / `P08-UPGRADE` / `P08-NOTES` /
`P08-RELEASE` in [queue.json](../queue.json), the five cell sub-results in
[p08-matrix.md](p08-matrix.md) section 1.2, and the final-CI policy in
[GOAL.md](../../../../GOAL.md) "Parallel work and final CI policy", and records each gate's
status as `proven` or `unproven` against live evidence. It edits no code, queue state, or
release material. Development readiness never implies release approval.

## Overall result

- **No release gate is proven at gate level. Every gate below is `unproven`.**
  0 of 216 matrix cells pass, all 18 approvals are `not-submitted`, and the final CI gate
  has not been entered. Nothing unverified is marked passed.
- What *is* proven is narrower and must not be read upward: catalog-plane diagnostics
  (14 exact-filter conformance runs plus trust/signing/seal suites) passed in-container at
  `6777bc0fd500ca4a67e1f903b378ca71992503be` on a dirty tree
  ([p08-upgrade-evidence.md](p08-upgrade-evidence.md) container run record). Diagnostics on
  a dirty tree earn no cell credit and no gate pass; they must be re-run on a clean
  candidate SHA before any sub-result is recorded.
- This lane ran no cargo command and started no service, database, or port. Its statuses
  rest on that prior receipted lane, live static reads at the HEAD below, and one
  read-only in-container queue/toolchain recompute (header).

## Evidence header

```text
candidate_sha (HEAD at extraction): ee4e02b6b775ee8760a0e4841eb204d8bd49ec27
  (feat(foundation): rendered DOM tests, live round-trip pilots and offline authority gate [skip ci];
   HEAD moved during this lane: ba215d1d107644ac6cf8fdc855ede27072797c16 at first read, then
   a9ff7fe501e28a20796d0f03b418a403ce705b91 [skip ci] before this lane returned; queue
   recompute below binds to ee4e02b6 — recheck counts at the candidate before quoting)
branch: codex/erpx-dioxus-foundation
git_status_short: 10 entries at final extraction (dirty; count fell 41 -> 10 as the lead
  landed milestones during this lane — recheck before quoting any SHA as a candidate)
queue_live (recomputed in-container): version 1.5, 141 tasks —
  60 done / 66 review / 7 in_progress / 6 planned / 1 blocked (P03-QUALITY) / 1 waived
weighted reviewed completion (GOAL.md weights, same distribution as
  p08-matrix-evidence.md): 35.89% — cannot trigger the final CI gate
execution: Docker context colima-erpx-foundation, ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1,
  docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace in
  /workspace/erpx; ERPX_BUN_BIN=/usr/local/bin/bun, CARGO_BUILD_JOBS=1.
  In-container output: rustc 1.99.1 (58cf8f9c3 2026-10-13), cargo 1.99.1 (5f94df478 2026-08-27),
  bun 1.4.3; pg_dump / pg_restore / psql all absent (None) — reconfirmed, see G-RST-1.
  First sandboxed exec was denied the Docker socket; the escalated retry succeeded.
  No cargo ran on the host in this lane.
tester: P08 gates evidence worker lane   reviewer: foundation lead (pending)   tested_at: 2026-12-18
```

Sources read: [GOAL.md](../../../../GOAL.md); [AGENTS.md](../../../../AGENTS.md);
[queue.json](../queue.json) (recomputed in-container, above);
[p08-matrix.md](p08-matrix.md); [p08-matrix-evidence.md](p08-matrix-evidence.md);
[p08-upgrade.md](p08-upgrade.md); [p08-upgrade-evidence.md](p08-upgrade-evidence.md);
[p08-notes.md](p08-notes.md); [p08-notes-evidence.md](p08-notes-evidence.md);
[p08-relnotes-draft.md](p08-relnotes-draft.md); [verification.md](verification.md);
[app.md](../contracts/app.md); [operations.md](../contracts/operations.md);
[testing.md](../contracts/testing.md); [nextjs.yml](../../../../.github/workflows/nextjs.yml);
`package.json` scripts; `ops/macos/install-local-api.sh` usage (lines 111–123, 219–230);
`scripts/testing/release-acceptance.ts` header; `scripts/local/build-release.ts` header.

Status vocabulary, per [p08-matrix.md](p08-matrix.md) section 1.4 and
[testing.md](../contracts/testing.md) sections 2 and 7: `proven` means gate-level evidence
bound to one clean candidate SHA with tester and a different reviewer. Everything else is
`unproven`, with the live sub-state (`diagnostic-proven`, `blocked-not-run`,
`contradicted-as-written`, `draft-only`) named beside it. `review` and `in_progress` earn
no credit ([GOAL.md](../../../../GOAL.md): no credit for dispatch or pending review).

## Gate inventory: proven / unproven

| Gate | Required proof (source) | Status | Live evidence / blocker |
| --- | --- | --- | --- |
| G-INST-1 macOS Local installer | Live `--load` on a clean Mac: owned cluster, plist lint-before-publish, agent bootstrap, first-admin → sign-in → save → quit → relaunch round trip ([p04-local.md](p04-local.md) C9; [p08-notes.md](p08-notes.md) K2) | **unproven** | Only `--dry-run`/`--verify` previews exist (read-only, mutually exclusive, script lines 227/230); no `--load` receipt anywhere; K2 blocker stands. Predecessor blocker: no clean-tree build receipt for the `erpx-server` binary behind the guide (notes-evidence N2: composition check failed with 12 lib errors on the dirty tree at its HEAD) |
| G-INST-2 Signed-package installer (catalog) | Operator path installs a signed package as a user action ([app.md](../contracts/app.md) "Installation, Enabling, and Uninstalling") | **unproven** | No operator CLI exists: `platform/catalog` is library-only, no `fn main` under its `src/` (re-grepped live: 0). The executable harness is the test suite. Legacy [build-release.ts](../../../../scripts/local/build-release.ts) proves only the retained Next runtime builds; retired before any Foundation install evidence ([p08-matrix.md](p08-matrix.md) section 3.4) |
| G-UPG-1 N/N−1 range and compatibility | N assumed 3; N and N−1 allowed per manifest; N−2 and N+1 rejected even when signed; N consumer vs N−1 provider rejected before enabling ([app.md](../contracts/app.md) "Compatibility Rules for N and N−1") | **unproven** (function diagnostic-proven) | `supported` [registry.rs:72](../../../../platform/catalog/src/registry.rs) / `compatible` [:76](../../../../platform/catalog/src/registry.rs) confirmed live; filter f04 passed at `6777bc0f` on dirty tree. No clean-candidate, per-cell consumer×provider receipt exists |
| G-UPG-2 N−1 → N upgrade, interrupted upgrade, rollback | Stage N, keep N−1 active/openable, enable re-checks then switches; interrupted upgrade keeps previous version and data; rollback re-verifies ([p08-upgrade.md](p08-upgrade.md) section 4) | **unproven** (committed tests diagnostic-proven) | f01/f02/f08/f09–f14 passed at `6777bc0f` on dirty tree. Lane duties in no committed test remain unrun: pre-enable `NotEnabled`/byte-identical digest assertions, kill-after-install reload, rollback gate cases (upgrade-evidence section 4). No rehearsal on a clean SHA |
| G-UPG-3 Executed product data migration on upgrade | Upgrade succeeds only after complete migration runs ([app.md](../contracts/app.md) allowed case 5) | **unproven** | By design absent: catalog `enable` stages and switches versions; it does not run migrations. Manifest carries migration id + reversibility only ([manifest.rs:149](../../../../platform/catalog/src/manifest.rs)). A cell whose product declares a migration cannot pass `upgrade_result` on catalog evidence alone |
| G-RST-1 Backup / restore after failed upgrade | Schema-plus-files backup taken before upgrade verifies restore works; restore into new empty destination; read-only verification before writes resume; no skipped version ([operations.md](../contracts/operations.md) "Recovery from a failed upgrade") | **unproven**, blocked-not-run | Data plane never executed ([p08-upgrade.md](p08-upgrade.md) section 7 steps 1–8). No pinned PostgreSQL tools service, isolated project, or lead grant exists; this lane reconfirmed in-container: `pg_dump`/`pg_restore`/`psql` absent from `workspace`. Revocation non-resurrection probe additionally gated on `P06-REVOKE` (`in_progress`) |
| G-SIG-1 Signing and digest primitives | Ed25519 signing, `package_digest`, seal gating over exact package bytes ([signing.rs](../../../../platform/catalog/src/signing.rs); [seal.rs](../../../../platform/catalog/src/seal.rs)) | **unproven** (diagnostic-proven) | Primitives live at HEAD (`sign`/`package_digest` re-exported [lib.rs:26](../../../../platform/catalog/src/lib.rs)); signing 7 / trust 27 / seal 6 passed at `6777bc0f` on dirty tree. No production publisher key has signed a rehearsed release package |
| G-SIG-2 Trust enforcement at install/enable | Unsigned, unknown-signer, expired, revoked, digest-mismatched packages and missing/out-of-range dependencies rejected before activation with verifiable reasons ([app.md](../contracts/app.md) "Cases That Must Be Rejected") | **unproven** (catalog-plane diagnostic-proven) | f05/f06/f07 typed outcomes confirmed at `6777bc0f` (dirty tree). Suites mostly use a fake trust port; real Ed25519 path covered only by f09/f14 plus trust/signing/seal suites. No clean-candidate denial-probe receipts per cell |
| G-SIG-3 HTTP verify plane + live trust supply | `POST /api/v1/catalog/verify` verdicts over HTTP; trust keys supplied to a running host with freshness/revocation ([catalog_verify.rs](../../../../platform/composition/src/catalog_verify.rs)) | **unproven**, contradicted as written | Guide's anonymous probe sequence cannot work: default `router()` returns deny-all `503 CATALOG_VERIFY_LEGACY_UNAVAILABLE` ([catalog_verify.rs:85](../../../../platform/composition/src/catalog_verify.rs)); verdicts exist only behind the authenticated Holding-bound `router_for_holdings` (:303). No HTTP probe has been run. Live trust-key supply to a running host and Shell launch of a catalog-installed product remain unproven ([app.md](../contracts/app.md) Limitations) |
| G-NOTE-1 Upgrade / release notes, install guide, known issues, support | Per product on the exact candidate: release notes, install guide, known issues seeded from cell limitations, issue reporting with owner/publisher channel ([p08-notes.md](p08-notes.md); [p08-matrix.md](p08-matrix.md) gap G12) | **unproven**, draft-only | [p08-notes.md](p08-notes.md) is an unreleased draft whose base `70f30863` is stale (263+ commits behind already at its evidence lane); [p08-relnotes-draft.md](p08-relnotes-draft.md) is a worker draft. `P08-NOTES` is `review`, not `done`. Promotion checklist items 1–4 in the draft are all unmet (no matrix rows, K1–K3 open, no final CI, no decisions) |
| G-DATA-1 Data verification | Before/after comparison from the data owner reconciles one-to-one per command ID; revoked values do not return via cache, late events, index, or restore ([testing.md](../contracts/testing.md) sections 2–3, 7) | **unproven** | No rehearsal has produced before/after counts. Blocked by G-RST-1 (no data plane) and `P06-LINK`/`P06-RETRY`/`P06-REVOKE`/`P06-EXIT` (`in_progress`/`review`/`planned` mix) |
| G-MTX-1 Readiness matrix register | 216 cells (18 products × N/N−1 × macOS/Linux/WSL2 × standalone/Shell), five sub-results each on one candidate SHA, CSV register per [p08-matrix.md](p08-matrix.md) section 2 | **unproven** | Schema/spec exist; no register file and no rows exist. Live accounting: `pass` 0, `fail` 0, `blocked`/`unrun` 216 ([p08-matrix-evidence.md](p08-matrix-evidence.md) section 3, recomputed in-container this lane) |
| G-CORE-1 Certified shared base (P04-READY) | Reviewed `P04-READY` evidence before product dispatch ([GOAL.md](../../../../GOAL.md) P04 row) | **unproven** | `P04-READY` `review`. Strict same-HEAD lane: 2 PASS / 1 FAIL (C10 web-from-Local leg code-absent) / 8 UNVERIFIED ([p08-notes-evidence.md](p08-notes-evidence.md) section B2 K1) — supersedes the draft's "3 proven / 8 partial / 0 open" |
| G-REL-1 Per-product release approval | Separate recorded decision per product (`approved`/`rejected`/`waived`); readiness never auto-approves ([p08-matrix.md](p08-matrix.md) section 1.3) | **unproven** | `P08-RELEASE` `planned`; all 18 products `not-submitted`. No decision record exists |
| G-CI-1 Final CI entry | All implementation through P08 integrated locally; writers returned; exact candidate SHA named ([GOAL.md](../../../../GOAL.md) "Final CI entry") | **unproven**, entry not met | 80 open tasks (141 − 60 done − 1 waived); 7 `in_progress` claims stand; no candidate SHA exists — HEAD `ee4e02b6` carries `[skip ci]` and the tree is dirty. Percentage (35.89%) cannot trigger entry |
| G-CI-2 Final local CI equivalent | Full local equivalent once on the candidate: workspace, architecture, catalogue, documentation, structure, application, platform checks (commands in next section) | **unproven**, deferred by policy | Not run. During implementation CI stays deferred; intermediate milestones push with `[skip ci]` ([GOAL.md](../../../../GOAL.md) "Parallel work and final CI policy") |
| G-CI-3 Hosted PR CI on the final candidate | Fresh commit without skip marker, ancestry verified, fast-forward push, open Foundation PR actually runs CI for that head; skipped/missing = pending | **unproven** | No unmarked candidate exists. Per [nextjs.yml](../../../../.github/workflows/nextjs.yml), Foundation-branch pushes trigger nothing; the PR head (`pull_request`/`merge_group`) is the surface. Production acceptance must never be dispatched to obtain a CI result |
| G-EXIT-1 Clean Web/macOS build + installation | `P05-EXIT-NEXT-VERIFY`: verify clean Web and macOS builds and installation at the final gate ([p08-matrix.md](p08-matrix.md) section 5) | **unproven** | `P05-EXIT-NEXT-VERIFY` `planned` (recomputed in-container); `-MAP` `in_progress`, `-RUNTIME`/`-DEPS`/`-BUILD` `planned`. Runs only at the final gate, as part of G-CI-2, never pulled forward |

## The five named gates, in detail

### Installer (G-INST-1, G-INST-2) — unproven

Two different installers must not be conflated. The macOS Local installer
([install-local-api.sh](../../../../ops/macos/install-local-api.sh)) has read-only
`--dry-run` and `--verify` modes (lines 121–123) that refuse to combine with `--load`
(lines 227, 230); sibling lanes receipted dry-run behaviour and ran `bash -n` syntax
only. No live `--load` on a clean Mac, no launchd supervision receipt, and no
first-admin → sign-in → save → quit → relaunch round trip exist — blocker K2 in
[p08-notes.md](p08-notes.md), confirmed in [p08-notes-evidence.md](p08-notes-evidence.md)
section B2. The catalog signed-package path has no operator CLI at all (library-only
crate, re-grepped live); its harness is the `erpx-catalog` test suite. The legacy Next
builder ([build-release.ts](../../../../scripts/local/build-release.ts)) bundles the
retained runtime with `next build --webpack` and proves nothing about a Foundation
install. Smallest unblock: lead lands a clean candidate with green `--locked`
composition build, then one receipted `--load` on a clean Mac plus one rehearsed
cell's catalog install/enable receipts under the same SHA.

### Upgrade N/N−1 (G-UPG-1, G-UPG-2, G-UPG-3) — unproven

Version arithmetic is confirmed in code at HEAD: host major 3, `supported` accepts
only `major == host` or `host − 1`
([registry.rs:72](../../../../platform/catalog/src/registry.rs)), `compatible` adds
equal-majors or N−1-consumer/N-provider with original semantics retained (:76).
Function truth table (3×3 and 2×3 allowed; 3×2, 1×3, 3×4 rejected before enabling,
the 3×2 case as `ChangeDenied(IncompatibleApiMajors)`) and the catalog
install/enable/rollback/replay/persistence filters all passed as diagnostics at
`6777bc0f` on a dirty tree — recorded verbatim in
[p08-upgrade-evidence.md](p08-upgrade-evidence.md). Three things keep the gate
unproven: the tree was dirty, so no run binds to a candidate; lane duties no
committed test covers (kill-after-install reload, pre-enable assertions) are unrun;
and executed product data migration is absent by design — catalog `enable` never
runs the migrations the manifest declares. Smallest unblock: clean candidate, lead
claims one cell, re-run the filters with `--locked` (exact filter must report
`1 passed`), then execute the data plane below under the same SHA.

### Restore (G-RST-1, G-DATA-1) — unproven, blocked-not-run

The contract exists ([operations.md](../contracts/operations.md) "Recovery from a
failed upgrade": matching schema-plus-files backup, verified restore, read-only
verification before writes resume, no skipped versions) and the executable procedure
is written ([p08-upgrade.md](p08-upgrade.md) section 7, steps 1–8). No step has ever
run: there is no pinned PostgreSQL tools service or isolated rehearsal project in
the base compose (only `workspace`), the workspace container provably lacks
`pg_dump`/`pg_restore`/`psql` (reconfirmed in-container this lane), and no lead
grant for an isolated project exists in any evidence lane. Data verification and
the revocation non-resurrection probe ride on the same missing plane plus
`P06-REVOKE`/`P06-EXIT`. Smallest unblock: lead provisions the isolated tools
service per [p08-upgrade.md](p08-upgrade.md) section 3 and grants one cell.

### Package signature (G-SIG-1, G-SIG-2, G-SIG-3) — unproven

Signing primitives are real and live: Ed25519 seal/sign over the signing domain,
`package_digest` over exact bytes
([signing.rs:6](../../../../platform/catalog/src/signing.rs),
[trust.rs:202](../../../../platform/catalog/src/trust.rs)), and catalog-plane trust
enforcement rejects unsigned (`Trust(Unsigned)`), unknown, expired, revoked, and
digest-mismatched packages before activation. As diagnostics this passed
(signing 7, trust 27, seal 6, catalog filters f05–f07 at `6777bc0f`, dirty tree).
Two layers stay unproven. The HTTP verify plane as documented in
[p08-upgrade.md](p08-upgrade.md) section 6.1 is contradicted: the default routers
deny every anonymous request (`503 CATALOG_VERIFY_LEGACY_UNAVAILABLE`,
[catalog_verify.rs:100](../../../../platform/composition/src/catalog_verify.rs)) and
verdicts require the authenticated Holding-bound router; no HTTP probe against it
has been run. And the production layer — live publisher keys supplied to a running
host, snapshot freshness enforced in the running Shell, opening a catalog-installed
product from that Shell — is explicitly unproven in
[app.md](../contracts/app.md) Limitations, with a queue/doc divergence on `P03-CAT`
(queue `done`, doc item unchecked) that the lead must adjudicate
([p08-notes-evidence.md](p08-notes-evidence.md) gaps N3, N8). Smallest unblock:
authenticated verify probes (valid/tampered/unknown/revoked/expired/malformed/
oversized/missing-config/stale-snapshot) receipted on the clean candidate.

### Upgrade notes (G-NOTE-1) — unproven, draft-only

Release material exists only as drafts: [p08-notes.md](p08-notes.md) (install guide,
K1–K8 known issues, issue template, draft release notes — all at stale base
`70f30863`) and the worker companion [p08-relnotes-draft.md](p08-relnotes-draft.md).
The evidence lane found the draft's safety posture correct but its inventory stale
and materially incomplete: per-family NO-GO remainders, standalone/Shell
reachability limits, section-id entitlement surprises, the verify-plane
authentication change, and the composition build state never reach the draft
([p08-notes-evidence.md](p08-notes-evidence.md) sections A–C). No upgrade notes can
be written honestly until rehearsals exist to describe: the draft's own promotion
checklist requires evidence-complete matrix rows first, K1–K3 closed or waived
visibly, final CI passed, and one approval decision per product recorded outside
the notes. `P08-NOTES` is `review`; `P08-RELEASE` is `planned`.

## Final CI gate: entry conditions and exact commands

Entry rules are owned by [GOAL.md](../../../../GOAL.md) "Parallel work and final CI
policy" and mapped row-for-row in [p08-matrix.md](p08-matrix.md) section 5. Live state
against that checklist, recomputed in-container this lane:

| # | Entry term | Live state |
| --- | --- | --- |
| 1 | All planned implementation through P08 integrated locally | **Not met** — 80 open tasks (`P08-MATRIX`/`P08-NOTES` `review`, `P08-UPGRADE` `in_progress`, `P08-RELEASE` `planned`; `P03-QUALITY` `blocked`) |
| 2 | All writers returned | **Not met** — 7 `in_progress` claims stand, including this lane's scope owner |
| 3 | Exact candidate SHA identified | **Not met** — HEAD `ee4e02b6b775ee8760a0e4841eb204d8bd49ec27` is a `[skip ci]` milestone on a dirty tree (10 entries at extraction), not a candidate |
| 4 | Percentage / phase / worker result cannot trigger CI | Binding — 35.89% weighted completion is recorded here only to forbid early entry |

Only when rows 1–3 hold does the lead execute rows 5–11 of the matrix checklist once,
in order, on the single candidate. The commands below are that future run, transcribed
from [GOAL.md](../../../../GOAL.md), the "Reproduce" set in
[verification.md](verification.md), `package.json`, and
[nextjs.yml](../../../../.github/workflows/nextjs.yml). **None has been run for the
final gate in this lane**; during implementation CI stays deferred and milestones push
with `[skip ci]`. Every cargo command runs inside the Foundation container — never on
the host:

```sh
export DOCKER_CONTEXT=colima-erpx-foundation
export ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1
# run inside: docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace
# in /workspace/erpx, with ERPX_BUN_BIN=/usr/local/bin/bun and CARGO_BUILD_JOBS=1
```

### 1. Checkpoint / register regeneration ([GOAL.md](../../../../GOAL.md) "Checkpoint and recovery")

```sh
python3 scripts/docs/foundation-progress.py --write
python3 scripts/docs/foundation-progress.py
git diff --check
```

### 2. Full local CI equivalent, once on the candidate ([GOAL.md](../../../../GOAL.md) "Final CI")

Workspace, architecture, catalogue, documentation, structure, application, and
platform checks — the "Reproduce" set in [verification.md](verification.md), which is
the repository's current local equivalent:

```sh
python3 scripts/docs/foundation-progress.py
python3 scripts/docs/foundation-trace.py --check
python3 scripts/docs/foundation-crates.py --check
python3 scripts/docs/foundation-mounts.py --check
bun scripts/testing/workspace-catalogue.ts --check
bun scripts/architecture/check.ts
bun scripts/docs/check-documentation.ts
bun run structure:check
node node_modules/@typescript/native/bin/tsc --noEmit --project tsconfig.json
node node_modules/@typescript/native/bin/tsc --noEmit --project tests/config/tsconfig.json
cargo check --workspace --all-targets --locked --keep-going
cargo clippy --locked -p erpx-platform-composition --all-targets --features files-scan-worker,contracts -- -D warnings
ERPX_NODE_BIN="$(command -v node)" cargo test --locked -p erpx-commercial-server -p erpx-workflow-server --test portal_purchase_postgres --test purchase_postgres --test approval_planning_postgres --test staff_approval_postgres -- --test-threads=2
```

Named `package.json` equivalents for the same checks (use the registered script, not
a divergent re-typing): `bun run architecture:check` (architecture + terminology +
`structure:check`), `bun run docs:check`, `bun run test:catalogue`,
`bun run typecheck`, `bun run rust:check`, `bun run rust:clippy`, `bun run rust:fmt`,
`bun run build:affected`, and the affected-selection runner
`bun run test:ci --base=<sha> --head=<sha>`
([scoped.ts](../../../../scripts/testing/scoped.ts)). G-EXIT-1 (clean Web and macOS
builds and installation) is part of this step, not a preliminary to it. Fix failures
locally and revalidate only the affected checks.

### 3. Unmarked candidate commit and hosted PR CI ([GOAL.md](../../../../GOAL.md) "Final CI")

```sh
# reserve one fresh candidate commit WITHOUT any [skip ci] marker
git rev-parse HEAD   # candidate SHA; verify ancestry against the verified remote tip
git push origin HEAD:refs/heads/codex/erpx-dioxus-foundation   # fast-forward only, never force-push
git ls-remote origin refs/heads/codex/erpx-dioxus-foundation   # remote SHA must equal candidate
```

Then confirm the open Foundation PR shows CI actually running for that head. Branch
pushes to `codex/erpx-dioxus-foundation` trigger nothing in
[nextjs.yml](../../../../.github/workflows/nextjs.yml) (push is `development` only);
the `pull_request`/`merge_group` head is the surface. A skipped or missing check is
`pending`, never pass. The hosted jobs that will run on that head are:

| Job | Commands (verbatim from nextjs.yml) | Gate meaning |
| --- | --- | --- |
| `native-worker` | `bun scripts/testing/native-worker-toolchain.ts check` → `clippy` → `build` → `inspect-linked` (after `provision-native-worker.ts`) | Explicit native compilation, strict Clippy, linked-executable RUNPATH/startup inspection |
| `verification` | `bun scripts/testing/ci-postgres-resource.ts -- bun run test:ci --base="$ERPX_CI_BASE" --head="$ERPX_CI_HEAD"` | Affected development verification + smoke on the exact event candidate |
| `acceptance` | `bun scripts/testing/ci-postgres-resource.ts -- bun run release:acceptance --candidate="$CANDIDATE"` | `workflow_dispatch` only. **Never dispatch it to obtain a CI result** ([GOAL.md](../../../../GOAL.md)); it currently throws `WORKSPACE_V2_ACCEPTANCE_ADAPTER_REQUIRED` by design ([release-acceptance.ts](../../../../scripts/testing/release-acceptance.ts)) |

Record remote results separately from local evidence, both against the tested SHA.
Repeat the final run only for necessary candidate fixes, each a fresh unmarked
candidate; avoid duplicate dispatches. At the same reviewed milestone, after the
remote SHA verifies, the lead (never a worker) reconciles the Community roadmap
with `python3 scripts/community/sync.py plan`, reviews the dry run, syncs in one
batch, and verifies remote state independently ([GOAL.md](../../../../GOAL.md)
"GitHub Community synchronization") — synchronization is reporting, never a pass mark.

## Blockers and next executable step (lead-owned)

Blockers, in dependency order: (1) no clean candidate — dirty tree and `[skip ci]`
HEAD prevent binding any run to one SHA; (2) `P03-QUALITY` `blocked` plus the
`P04-READY` chain in `review` (strict lane 2 PASS / 1 FAIL / 8 UNVERIFIED);
(3) no isolated PostgreSQL tools service or authenticated verify session, so the
restore/data plane and §6.1 probes cannot execute as written — [p08-upgrade.md](p08-upgrade.md)
section 6.1 must first be corrected for the auth-gated verify route and the
assignment-fixed Compose key / standalone `docker-compose` form; (4) `P08-UPGRADE`
has produced no rows, so G-INST/G-UPG/G-RST/G-SIG/G-DATA receipts do not exist;
(5) notes remain drafts over a stale base; (6) final CI entry (above) is not met.

Next executable command, once the lead lands or shelves the tree at one chosen
candidate SHA (empty `git status --short` in rehearsed paths including
`Cargo.lock`), claims one cell, and provisions the isolated tools service:

```sh
git rev-parse HEAD && git status --short
export DOCKER_CONTEXT=colima-erpx-foundation ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1
docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace sh -c \
  'cd /workspace/erpx && export ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1; \
   cargo test --locked -p erpx-catalog --test catalog -- --exact failed_upgrade_keeps_previous_version_and_rollback_restores_it'
```

Expected on the clean candidate: exit `0` with `1 passed` — necessary diagnostics
only. No sub-result may be recorded until the same SHA also carries the
authenticated verify probes, the data-plane backup/restore/data-comparison steps
from [p08-upgrade.md](p08-upgrade.md) section 7, and lead review. Until then:
**every gate unproven; 216 cells unrun/blocked, 0 pass; approvals not-submitted;
final CI deferred by policy and not entered.**
