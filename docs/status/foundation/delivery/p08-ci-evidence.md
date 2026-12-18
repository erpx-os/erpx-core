# P08 CI evidence · Final CI gate inventory: workflows, linters, tests, session runs, deferred scope

Lane: P08 evidence only (CI gate inventory). This file inventories the final P08 CI gate
from live sources: the hosted workflow, configured linters and test commands, checks this
worker lane actually ran, and verification deferred by policy to the final gate. It records
the exact final-gate commands in order. It edits no code, queue, manifest, or workflow.
Development readiness never implies release approval; see also
[p08-gates-evidence.md](p08-gates-evidence.md) for the per-gate proven/unproven register.

## Overall result

- **Final CI has not been entered and no final-gate check has passed.**
  Entry conditions fail today: the tree is dirty, HEAD is a `[skip ci]` milestone,
  implementation through P08 is not integrated (queue below), and writers have not returned.
- Nothing in this lane upgrades any deferred check to passed. Prior lanes' dirty-tree
  diagnostics (for example catalog filters at `6777bc0f` in
  [p08-upgrade-evidence.md](p08-upgrade-evidence.md)) are not this session's runs and earn
  no candidate credit; every gate must re-run on one clean candidate SHA.

## Evidence header

```text
candidate_sha (HEAD at extraction): 53a1f03d6eb84423a740f0fd9fa22b44de0564f0
  (docs(foundation): acceptance reconciliation checkpoint [skip ci])
branch: codex/erpx-dioxus-foundation
remote (git ls-remote): 53a1f03d6eb84423a740f0fd9fa22b44de0564f0 — equals HEAD, but HEAD
  carries [skip ci] and the tree is dirty, so it is not a final candidate
git_status_porcelain_count: 25 at final extraction (recheck before quoting; other
  writers were active during this lane)
open_pr (gh pr list, read-only): #60 headRefOid 53a1f03d6eb84423a740f0fd9fa22b44de0564f0
gh pr checks 60: no checks reported on the 'codex/erpx-dioxus-foundation' branch
queue_live (queue.json recomputed read-only): version 1.5, baseline
  d1f9fee6ee1be2b888a6421271c0c0aa555f23da, 141 tasks — 60 done / 66 review /
  7 in_progress / 6 planned / 1 blocked (P03-QUALITY) / 1 waived
P08 queue: P08-MATRIX review · P08-UPGRADE in_progress (muse-lead) ·
  P08-NOTES review · P08-RELEASE planned · P05-EXIT-NEXT-VERIFY planned
execution: Docker context colima-erpx-foundation, ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1,
  docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace in
  /workspace/erpx; ERPX_BUN_BIN=/usr/local/bin/bun, CARGO_BUILD_JOBS=1.
  No cargo ran on the host in this lane; no cargo ran at all (see session runs).
tester: P08 CI evidence worker lane   reviewer: foundation lead (pending)   tested_at: 2026-12-18
```

In-container toolchain probe this lane (escalated retry; first sandboxed exec denied the
Docker socket, `permission denied ... docker.sock`):

```text
colima-erpx-foundation
/workspace/erpx
rustc 1.99.1 (58cf8f9c3 2026-10-13)
cargo 1.99.1 (5f94df478 2026-08-27)
1.4.3
v26.11.1
pg_dump:absent
pg_restore:absent
psql:absent
```

Sources read: [GOAL.md](../../../../GOAL.md) (Dev Container first; Parallel work and final
CI policy; Checkpoint and recovery), [AGENTS.md](../../../../AGENTS.md),
[.github/workflows/nextjs.yml](../../../../.github/workflows/nextjs.yml),
[.github/actions/test-runtime/action.yml](../../../../.github/actions/test-runtime/action.yml),
[package.json](../../../../package.json), [Cargo.toml](../../../../Cargo.toml),
[rust-toolchain.toml](../../../../rust-toolchain.toml),
[eslint.config.mjs](../../../../eslint.config.mjs), [.cargo/config.toml](../../../../.cargo/config.toml),
[compose.yaml](../../../../.devcontainer/foundation/compose.yaml),
[Dockerfile](../../../../.devcontainer/foundation/Dockerfile),
[verification.md](verification.md) Reproduce set, [p08-gates-evidence.md](p08-gates-evidence.md),
[queue.json](../queue.json), and the runner bodies
[scoped.ts](../../../../scripts/testing/scoped.ts),
[full.ts](../../../../scripts/testing/full.ts),
[cargo.ts](../../../../scripts/testing/cargo.ts),
[rust-unit.ts](../../../../scripts/testing/rust-unit.ts),
[test.ts](../../../../scripts/testing/test.ts),
[native-worker-toolchain.ts](../../../../scripts/testing/native-worker-toolchain.ts),
[release-acceptance.ts](../../../../scripts/testing/release-acceptance.ts).

## 1. Hosted CI workflows

One workflow file exists: [.github/workflows/nextjs.yml](../../../../.github/workflows/nextjs.yml)
(name `nextjs`). There is no second workflow and no Foundation-branch CI workflow.

Triggers: `push` to `development` only; `pull_request`; `merge_group`
(`checks_requested`); `workflow_dispatch` with required `candidate` input.
Consequence: pushes to `codex/erpx-dioxus-foundation` trigger nothing. The open
Foundation PR head (`pull_request` / `merge_group`) is the hosted surface, and only
when the head commit carries no `[skip ci]` marker. Current proof: PR #60 head equals
HEAD `53a1f03d…` above and `gh pr checks 60` reports no checks — pending, never pass.
Required Node `26.11.1`, Bun `1.4.3`, Rust `1.99.1` (`rustfmt`, `clippy`) throughout.

| Job | Runs when | Timeout | Verbatim run commands (after setup) |
| --- | --- | --- | --- |
| `native-worker` | every trigger | 30 min | `bun scripts/testing/provision-native-worker.ts --prefix="$ERPX_NATIVE_VIPS_PREFIX"`; `bun scripts/testing/native-worker-toolchain.ts export-env`; `... check`; `... clippy`; `... build`; `... inspect-linked` |
| `verification` | not `workflow_dispatch` | 180 min | `bun scripts/testing/native-worker-plan.ts --base="$ERPX_CI_BASE" --head="$ERPX_CI_HEAD"`; `bun scripts/testing/ci-postgres-resource.ts -- bun run test:ci --base="$ERPX_CI_BASE" --head="$ERPX_CI_HEAD"` |
| `acceptance` | `workflow_dispatch` only | 360 min | `bun scripts/testing/ci-postgres-resource.ts -- bun run release:acceptance --candidate="$CANDIDATE"` — never dispatch to obtain a CI result |

Job notes, verbatim semantics from the workflow body:

- `native-worker` (ubuntu-24.04, `CARGO_BUILD_JOBS=2`, compact profile, incremental
  off): installs `sccache` plus native libraries, builds the hash-pinned private
  libvips 8.18.7 prefix, then check → strict Clippy → build of the actual preview
  executable (`erpx-files-server` / `erpx-render-preview`) → ELF RUNPATH and isolated
  startup inspection. Receipts upload from `.scratch/dev/test-suites/native-worker/`.
- `verification`: service PostgreSQL `18.6` with predicate-capacity initdb args;
  resolves exact base/head from the event (`pull_request` base SHA, `merge_group`
  base SHA, `push` before SHA; empty or all-zero base fails); runs the affected
  runner `test:ci` (section 3). Receipts upload workspaces/cargo/browser/ci-postgres.
- `acceptance`: checks out the dispatched `candidate` and runs `release:acceptance`.
  That runner currently throws by design (see section 3), so this job cannot pass
  until the reviewed workspace-v2 adapter exists. Production acceptance must never
  be dispatched merely to obtain a CI result ([GOAL.md](../../../../GOAL.md)).

Composite setup [.github/actions/test-runtime/action.yml](../../../../.github/actions/test-runtime/action.yml)
(used by `verification` and `acceptance`): pins `ERPX_NODE_BIN` / `ERPX_BUN_BIN`,
`bun install --frozen-lockfile`, PostgreSQL 18 client plus ClamAV/heif/poppler tools,
provisions disposable role `erpx_test_admin`, probes
`bun scripts/testing/ci-postgres-resource.ts --probe-only`, starts isolated `clamd`,
provisions the preview libvips prefix, preflights and links the preview executable,
proves attachment prerequisites, and installs Chromium when `browser: 'true'`.

## 2. Configured linters and static gates

| Area | Configured gate | Exact command / owner |
| --- | --- | --- |
| Rust format | `rustfmt` from pinned `1.99.1` toolchain | `bun run rust:fmt` → `cargo fmt --all -- --check` |
| Rust lint | workspace `unsafe_code=forbid`, `clippy=all` warn, invoked `-D warnings` | `bun run rust:clippy`; scoped runner; native-worker `clippy` |
| Rust compile | workspace all-targets with registered feature union | `bun run rust:check` (verbatim in section 4) |
| Cargo cache | `rustc-wrapper = "sccache"` | [.cargo/config.toml](../../../../.cargo/config.toml); container sets `SCCACHE_DIR=/sccache` |
| JS/TS lint | ESLint 10.13.0 + `eslint-config-next` core-web-vitals + typescript | `bun run lint` → `eslint` ([eslint.config.mjs](../../../../eslint.config.mjs)) |
| TS types | TypeScript native `tsc --noEmit`, root + tests projects | `bun run typecheck` |
| Architecture | boundaries + guest-account terminology + structure | `bun run architecture:check` |
| Structure/layout | test placement and repository layout | `bun run structure:check` → `bun scripts/testing/layout.ts` |
| Docs | documentation sync check | `bun run docs:check` → `bun scripts/docs/check-documentation.ts` |
| Catalogue | test catalogue and workspace catalogue checks | `bun run test:catalogue`; `bun scripts/testing/workspace-catalogue.ts --check` |
| Foundation registers | progress / trace / crates / mounts checks | `python3 scripts/docs/foundation-*.py` (section 4) |
| Contracts/products | generated contract and product manifest checks | `bun run contracts:*:check`, `bun run products:check` |

Absent at repository root (checked live this lane): no `clippy.toml`, no
`rustfmt.toml`, no `deny.toml`, no `pyproject.toml`, no Ruff config, no Makefile CI
target. Rust lint therefore means Cargo.toml workspace lints plus `-D warnings` at
invocation; formatting means `rustfmt` defaults under the pinned toolchain. No
comments may be added to code to satisfy any gate (AGENTS.md; `P03-QUALITY` blocked
owns that audit and is not discharged by this inventory).

## 3. Configured test commands

All commands below are registered in [package.json](../../../../package.json) scripts
unless shown as direct runner invocations. Catalogue lanes are `unit`, `integration`,
`provider`, `e2e`, `journeys`, `uat` ([test.ts](../../../../scripts/testing/test.ts)).

| Command | Runner | Meaning |
| --- | --- | --- |
| `bun run test:dev [--app=<id>] [--watch]` | `scoped.ts dev` | Affected development verification; focused only |
| `bun run test:ci --base=<sha> --head=<sha>` | `scoped.ts ci` | Affected CI verification; exact clean candidate required |
| `bun run build:affected` | `scoped.ts build` | Affected Turbo builds only |
| `bun run test:full` | `full.ts` | Internal regression (phases below); provider lane excluded |
| `bun run test` / `test:unit` / `test:integration` | `test.ts <lane>` | Catalogue lane dispatcher (Vitest + Cargo suites) |
| `bun run test:e2e` / `test:journeys` / `test:uat` / `test:provider` | `test.ts <lane>` | Browser/provider lanes; provider is explicit opt-in |
| `bun run rust:test` | `rust-unit.ts` | All Cargo `unit` suites via exact-target dispatcher |
| `bun run release:acceptance --candidate=<clean-sha>` | `release-acceptance.ts` | Deferred by design; throws `WORKSPACE_V2_ACCEPTANCE_ADAPTER_REQUIRED` |

Scoped runner order ([scoped.ts](../../../../scripts/testing/scoped.ts), `dev`/`ci` modes):
catalogue `--check` → layout → conditional changed-script `tsc` + ESLint →
conditional architecture → conditional documentation → workspace task refresh →
conditional app `lint`+`typecheck` (Turbo) → `cargo fmt --check` + workspace Clippy
with the full registered feature union (`-D warnings`, `--locked`) → conditional
contract checks → selected-typecheck → unit suites → integration suites (always
executed, never cache-reused) → browser development smoke. `ci` mode additionally
requires `--base` and `--head`, and `requireCleanScopedCandidate` fails on a dirty
tree or HEAD mismatch (`CI_REQUIRES_CLEAN_CHECKED_OUT_CANDIDATE`). Receipts write to
`.scratch/dev/test-suites/workspaces/<run>/receipt.json` with `acceptance:false`.

Full regression order ([full.ts](../../../../scripts/testing/full.ts), `bun run test:full`):
architecture acceptance → unit → integration → `bun run lint` → `bun run typecheck` →
isolated release (`bun run deploy:build`, or verify a prebuilt
`ERPX_TEST_FULL_RELEASE_DIR`) → synthetic rollback case → browser isolation
(`e2e`/`journeys`/`uat`, forward + reverse, required cases asserted). Provider suites
are listed `selected:false` with no live-provider acceptance claim. Any candidate or
source-fingerprint change aborts the run.

Cargo suites ([cargo.ts](../../../../scripts/testing/cargo.ts)): exact declared
`--test` targets only, `--locked`, stable libtest summary must show every case `ok`
with zero failed/ignored/filtered; empty or filtered selections fail. Provider Cargo
suites fail before spawning Cargo when prerequisites are missing.

Direct browser commands also registered: `bun run test:e2e:local`, `test:e2e:dev`,
`test:e2e:smoke`, `test:e2e:work`, `test:e2e:uat` (Playwright,
`tests/config/playwright.config.ts`). These are lane subsets, not substitutes for
`test:ci` or `test:full` at the final gate.

## 4. What has actually run this session

Scope of "this session": this worker lane only, from its first read to final extraction.
Earlier lanes and earlier receipts are cited as history, never as this lane's runs.

Ran in this lane:

- Host read-only file reads: GOAL.md, AGENTS.md, workflow, composite action,
  `package.json`, `Cargo.toml`, `rust-toolchain.toml`, ESLint and Cargo configs,
  Foundation compose/Dockerfile/README, `verification.md` Reproduce set,
  `p08-gates-evidence.md`, and runner bodies listed in the header sources.
- Host read-only Git: `git status --short --branch`, `git rev-parse HEAD`
  (`53a1f03d6eb84423a740f0fd9fa22b44de0564f0`), `git log -5 --oneline`,
  `git ls-remote origin refs/heads/codex/erpx-dioxus-foundation` (equals HEAD),
  `git diff --check` (no output at extraction). No Git write of any kind.
- Host read-only queue recompute: 141 tasks counted from `queue.json` (header).
- Host read-only GitHub reads: `gh pr list --head codex/erpx-dioxus-foundation`
  (PR #60 at HEAD) and `gh pr checks 60` (`no checks reported`). No GitHub mutation.
- Container exec (one escalated retry after sandboxed socket denial): version probe
  quoted in the header — `rustc`/`cargo` 1.99.1, Bun 1.4.3, Node v26.11.1 in
  `/workspace/erpx`; `pg_dump`/`pg_restore`/`psql` absent. No build was triggered.

Explicitly not run in this lane: no `cargo` build/check/test/clippy/fmt (host or
container), no `bun run` lint/typecheck/test of any lane, no Playwright, no database,
no service or port, no `foundation-progress.py --write`, no deployment, no staging.
This lane also ran no broad suite, correctly: evidence inventory is read-only and the
grant forbids code edits. The only file written is this evidence file.

## 5. What remains deferred

Deferred by policy ([GOAL.md](../../../../GOAL.md) "Parallel work and final CI policy";
[verification.md](verification.md) push policy): broad workspace sweeps, E2E,
TypeScript parity, comprehensive database checks, local CI pipelines, affected CI
runners, and GitHub Actions all stay deferred until late P08. During implementation
only focused compilation, focused tests for changed crates, affected-caller checks,
and targeted UI verification run; milestones push with `[skip ci]`. Security and
data-integrity gates are never deferred — deferred never means passed.

Final-gate entry terms, all currently unmet:

| Term | Live state |
| --- | --- |
| All implementation through P08 integrated locally | Not met — 80 open tasks (141 − 60 done − 1 waived); `P08-RELEASE` planned, `P05-EXIT-NEXT-VERIFY` planned |
| All writers returned | Not met — 7 `in_progress` claims stand; tree dirty during this lane |
| Exact candidate SHA identified | Not met — HEAD `53a1f03d…` is `[skip ci]` on a dirty tree |
| Percentage cannot trigger CI | Binding — queue counts recorded only to forbid early entry |

Also deferred or blocked at the gate: `release:acceptance` has no workspace-v2 adapter
(fail-by-design throw in [release-acceptance.ts](../../../../scripts/testing/release-acceptance.ts));
clean Web/macOS build and installation (`P05-EXIT-NEXT-VERIFY`) runs only at the final
gate; restore/data rehearsal has no PostgreSQL tools in the Foundation workspace
(probe above: all absent); `P03-QUALITY` is `blocked`. Hosted `verification` has not
run on any Foundation candidate (branch pushes trigger nothing; PR head is `[skip ci]`).

## 6. Exact final-gate commands, in order

Lead-only from step 4 onward. Workers never commit, push, dispatch, or mutate GitHub.
Every `cargo` command runs inside the Foundation container, never on the host. Run
the full local equivalent once on the single candidate; fix failures locally and
revalidate only affected checks; repeat only for necessary candidate fixes.

Step 0 — Entry preconditions (verify, do not assume):

```sh
git status --short   # must be empty in rehearsed paths, including Cargo.lock
git rev-parse HEAD   # the one exact candidate SHA; all writers returned
```

Step 1 — Container environment (host shell, then exec prefix for every command):

```sh
export DOCKER_CONTEXT=colima-erpx-foundation
export ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1
docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace sh -c \
  'cd /workspace/erpx && export ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1; <command>'
```

Step 2 — Checkpoint / register regeneration ([GOAL.md](../../../../GOAL.md)):

```sh
python3 scripts/docs/foundation-progress.py --write
python3 scripts/docs/foundation-progress.py
git diff --check
```

Step 3 — Full local CI equivalent, Reproduce set ([verification.md](verification.md)):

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

Named `package.json` equivalents for the same checks (prefer the registered script
over a divergent re-typing): `bun run architecture:check`, `bun run docs:check`,
`bun run test:catalogue`, `bun run typecheck`, `bun run rust:fmt`, and verbatim:

```sh
bun run rust:check
bun run rust:clippy
bun run rust:test
bun run build:affected
bun run test:ci --base=<base-sha> --head=<candidate-sha>
bun run test:full
```

`bun run rust:check` expands to `cargo check --workspace --all-targets --features
erpx-legal-server/pdf-verifier,erpx-identity-access-server/contracts,erpx-platform-composition/legal-pdf-worker,erpx-platform-composition/legal-document-worker,erpx-platform-composition/legal-queue,erpx-legal-server/document-provider,erpx-identity-access-server/mail-providers,erpx-identity-access-server/directory-ldaps,erpx-platform-composition/business-http,erpx-platform-composition/directory-ldaps,erpx-platform-composition/private-development-api,erpx-platform-composition/contracts,erpx-platform-runtime-server/owned-process --locked`;
`bun run rust:clippy` is the same invocation with `cargo clippy … -- -D warnings`.
`test:ci` fails closed on a dirty tree, so step 0 cleanliness is a hard precondition.
`test:full` excludes provider suites and makes no live-provider claim. Do not run
`bun run release:acceptance` as a CI substitute; it throws by design until the
workspace-v2 adapter is reviewed.

Step 4 — Unmarked candidate commit and fast-forward push (lead only):

```sh
git rev-parse HEAD   # fresh candidate WITHOUT any [skip ci] marker; verify ancestry
git push origin HEAD:refs/heads/codex/erpx-dioxus-foundation   # fast-forward only
git ls-remote origin refs/heads/codex/erpx-dioxus-foundation   # must equal candidate
```

Step 5 — Confirm hosted CI actually ran for that head (lead only): the open
Foundation PR must show `native-worker` and `verification` checks for the candidate
head. Branch pushes alone trigger nothing; a skipped or missing check is `pending`.
Never dispatch the `acceptance` job to obtain a CI result. Record remote results
separately from local evidence against the tested SHA.

Step 6 — Community sync at the same reviewed milestone (lead only, after remote SHA
verifies): `python3 scripts/community/sync.py plan`, review the dry run, sync in one
batch, verify remote project/milestone/issue state independently. Sync is reporting,
never a pass mark.

## Blockers and next executable step (lead-owned)

Blockers in order: (1) no clean candidate — dirty tree plus `[skip ci]` HEAD;
(2) 80 open tasks with `P08-UPGRADE` `in_progress` and `P08-RELEASE` planned;
(3) `P03-QUALITY` blocked; (4) no PostgreSQL tools service in the Foundation
workspace for restore/data rehearsal; (5) acceptance adapter absent by design.

Next executable step once the lead lands or shelves the tree at one chosen candidate
SHA (empty `git status --short`), claims one cell, and provisions the isolated tools
service — one focused diagnostic only, not gate credit:

```sh
export DOCKER_CONTEXT=colima-erpx-foundation ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1
docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace sh -c \
  'cd /workspace/erpx && export ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1; \
   cargo test --locked -p erpx-catalog --test catalog -- --exact failed_upgrade_keeps_previous_version_and_rollback_restores_it'
```

Expected on the clean candidate: exit `0` with `1 passed`. Until steps 0–6 above run
on one unmarked clean candidate: **final CI deferred by policy, not entered; no
hosted check reported on the current PR head; nothing unverified marked passed.**



