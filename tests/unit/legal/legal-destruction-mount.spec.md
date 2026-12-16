# G3 / retire.legal.destruction — mount verification

OCW767 re-verification (bounded worker, base `a9c56a619ea31648a31c0693429ea46194a2d223`
+ uncommitted diff in `retention_execution.rs` and `rust-auxiliary-postgres.test.rs`):
the mount below is now PRESENT, superseding every "still blocked" entry that
follows (each was accurate at its own HEAD). Verified at base HEAD:

- Concrete bridge: `impl PgLegalDestructionBridge for ConcreteLegalDestructionBridge`
  at `platform/composition/src/legal_destruction_worker.rs:60` (manifest bridge
  `:305`); `run_once_with_files_root` calls the owner-local `execute_with_sources`
  at `:611`; `run_once_file` pools `max_connections: 2` (`:680`).
- CLI mount: `legal-destruction-worker --once [--holding <h>]`
  (`platform/composition/src/main.rs:70-100`, feature `legal-document-worker`),
  plus `legal-destruction-dispatch` for manifest/validate/mutation reads.
- TS worker deleted: `modules/legal/server/src/adapters/legal/destruction-worker.ts`
  and `.../application/destruction-worker.ts` are absent; `drainLegalDestruction`
  references outside this spec file are 0.
- Rehearsal migrated: `scripts/testing/fixtures/legal-isolated-destruction-uat.ts:49`
  spawns the native binary (`legal-destruction-worker --once --runtime-config …
  --holding h001`) and parses its `runtime-destruction` result (`:52`).
- Oracles migrated to native seeding: `seeded()` in
  `tests/integration/legal/legal-retention-sources.test.ts:26-30` asserts the
  approved row is seeded for the native worker with bytes/ledger intact.

Owner-local defect fixed this pass: `execute_with_sources`
(`modules/legal/server/src/adapters/retention_execution.rs`) held the journal
pool connection through the execution phase, so an execution-phase failure
needed a third concurrent connection for `require_review` while the
composition pool is 2 — the review write would stall on the 5s acquire timeout
and silently not persist. Phase connections are now dropped before the next
acquire and before `require_review` on every phase-error/commit arm (peak 1
plus the review transaction). The two begin-failure arms cannot drop inside
the match (E0505: the `Result<Transaction>` scrutinee temporary's destructor
may still use the borrow; tried and reverted) — peak 2 there, within the
composition pool. New pool-1 PostgreSQL oracles in
`tests/integration/legal/rust-auxiliary-postgres.test.rs`:
`destruction::execute_with_sources_drains_on_single_connection_pool` and
`destruction::execute_with_sources_without_authority_persists_review_on_single_connection_pool`.
Checks this pass: `cargo check -p erpx-legal-server --lib` passed;
`--lib retention_execution` 3/3 and `--lib destruction` 30/30 passed;
`--test auxiliary_postgres --no-run` compiled and `destruction::` lists 9
tests; the pool-1 run is env-absent here (`ERPX_TEST_ADMIN_URL` NotPresent,
fixture panic at `tests/support/rust-postgres.rs:14` — lead leased-DB rerun
owed); `cargo check -p erpx-platform-composition --lib --features
legal-document-worker` passed; `tsc --noEmit -p modules/legal/server/tsconfig.json`
passed; rustfmt clean on both touched Rust files. Next (lead): leased-DB
rerun of `destruction::` (9 tests), then record the KPI pair and close the
task in the ledger. Acceptance remains deferred.

Re-verified by follow-up worker (`run-20261211-g5-lead-r16`, `g5-qwen-worker`)
at HEAD `c9f2af6d983428e4236281ece77b75f9c4bfc07f` + uncommitted allowed-paths
diff: recount confirms 11 `require_review(pool, …)` sites
(345/355/377/384/393/400/408/418/440/447/460), `drop(tx)` only in phase-Err
arms 399/459 (none on commit paths, E0382 stands), remaining `?`s only inside
the two phase async blocks; TS catch at `application/destruction-worker.ts:76-78`
confirmed. Checks: `cargo check -p erpx-legal-server --lib` passed;
`--lib destruction` 6/6, `--lib retention_execution` 3/3 passed;
`--test auxiliary_postgres --no-run` compiled, 7 `destruction::` discovered
(run env-absent: `ERPX_TEST_ADMIN_URL` unset — lead leased-DB rerun owed);
`rustfmt --edition 2024 --check` clean on both touched Rust files;
`tsc --noEmit --project modules/legal/server/tsconfig.json` passed.
`PgLegalDestructionBridge` still 0 hits in `platform/composition/src/`;
TS `drainLegalDestruction` retained (uat fixture + legal integration tests).
No code change this pass — mount remains lead-owned composition work.

Re-verified by the next `run-20261211-g5-lead-r16` follow-up worker at HEAD
`c9f2af6d983428e4236281ece77b75f9c4bfc07f` + uncommitted allowed-paths diff:
recount confirms the 11 `require_review` sites (345/355/377/384/393/400/408/
418/440/447/460) each return the original error; `drop(tx)` only in phase-Err
arms 399/459, none on commit paths (E0382 stands); remaining `?`s only inside
the two phase async blocks; TS catch confirmed at
`application/destruction-worker.ts:76-78`. Fresh checks: `cargo check -p
erpx-legal-server --lib` passed; `--lib destruction` 6/6 and `--lib
retention_execution` 3/3 passed; PG `--no-run` compiled, 7 `destruction::`
discovered, run attempted and failed only on absent `ERPX_TEST_ADMIN_URL`
(lead leased rerun still owed); rustfmt clean on both touched files; tsc
legal passed. Bridge still 0 hits in `platform/composition/src/`; TS
`drainLegalDestruction` + its 3 callers retained. Pool refinement for mount:
peak is 3 concurrent (idle `journal_connection` held through execution +
execution connection + `require_review` on begin-failure) — default 5 fine,
or drop `journal_connection` after the journal match. No code change this pass.

Re-verified by the next `run-20261211-g5-lead-r16` follow-up worker
(`g5-qwen-worker`) at HEAD `c9f2af6d983428e4236281ece77b75f9c4bfc07f` +
the uncommitted diff above: independent recount confirms all 11
`require_review(pool, …)` sites in `execute_with_sources` (lines
345/355/377/384/393/400/408/418/440/447/460) return the original error
(`Err(error.into())`, or `Err(error)` in the two phase-Err arms whose
`drop(tx)` precedes the call); no `drop(tx)` on commit paths (E0382
finding stands); the only remaining `?`s are inside the two phase async
blocks. Checks this pass: `cargo check -p erpx-legal-server --lib`
passed; `--lib destruction` 6/6 and `--lib retention_execution` 3/3
passed; `--test auxiliary_postgres --no-run` compiled with 7
`destruction::` tests discovered (run still env-absent —
`ERPX_TEST_ADMIN_URL` unset; lead leased-DB rerun of the 2 new oracles
still owed); `rustfmt --edition 2024 --check` on both touched Rust
files clean; `tsc --noEmit --project modules/legal/server/tsconfig.json`
passed. Mount blocker unchanged: `PgLegalDestructionBridge` still 0
hits in `platform/composition/src/`, so the TS worker stays retained.
Note for the lead mount: every `require_review` site runs while the
phase connection variable is still checked out, so the mount pool must
allow a second concurrent connection (runtime default is 5 — fine).


Owner-local recovery fix (`run-20261211-g5-lead-r16` follow-up worker, HEAD
`c9f2af6d983428e4236281ece77b75f9c4bfc07f` + uncommitted diff): auditing
`execute_with_sources`
(`modules/legal/server/src/adapters/retention_execution.rs`) against the TS
two-phase driver found two recovery gaps, now fixed owner-locally. (1) A
row already left `executing` by a committed journal reported journal
`NoChange` and the driver returned `Blocked` without ever reaching the
execution phase, so a crash-after-journal (or after byte deletion) could
never resume through the native path; `NoChange` now proceeds to execution
(`NoCandidate` only when the resumed row is no longer `executing`), matching
the TS `approvedDestruction`-null → executing-phase shape. (2) Same-unit
authority reads (`LegalRetentionUnit::read`/`require_current`) and phase
commits returned before the journal match, bypassing `require_review`, so a
missing/stale queued authority would spin in `approved` with attempts
unchanged; every phase failure now persists the durable review state
(`failed` pre-journal, frozen `executing` post-journal) in a separate
transaction, as the TS catch-around-both-phases did. New native PG oracles in
`tests/integration/legal/rust-auxiliary-postgres.test.rs`:
`destruction::execute_with_sources_resumes_committed_journal_and_second_drain_is_no_candidate`
(pre-seeded `executing`+`started_at` resumes to `Completed` with exactly one
delete, no duplicate `retention.started`; a second drain is `NoCandidate`)
and `destruction::execute_with_sources_without_queued_authority_persists_review_and_deletes_nothing`
(`LEGAL_RETENTION_SOURCE_CHANGED`, state `failed` /
`DESTRUCTION_REQUIRES_REVIEW` / attempts 1, zero deletes). Checks this pass:
`cargo check -p erpx-legal-server --lib` passed; `cargo test -p
erpx-legal-server --lib destruction` passed 6/6 and `--lib
retention_execution` passed 3/3; `cargo test -p erpx-legal-server --test
auxiliary_postgres --no-run` compiled the new oracles; `rustfmt --edition
2024 --check` on both touched files clean. The two new PG tests were
discovered but could not run here (`ERPX_TEST_ADMIN_URL` absent in this
worker shell — the lead must re-run `destruction::` on a leased database);
the r15 leased-database 5/5 result for the prior suite stands unrebutted.
`PgLegalDestructionBridge` occurrences in `platform/composition/src/` remain
0, so the TS `drainLegalDestruction` path and its fixture/oracle callers are
still retained unchanged and the mount blocker below is unchanged.

Re-verified by the next `run-20261211-g5-lead-r16` follow-up worker at the
same HEAD + uncommitted diff: `cargo check -p erpx-legal-server --lib`
passed; `--lib destruction` passed 6/6; `--lib retention_execution` passed
3/3; `--test auxiliary_postgres --no-run` compiled; `destruction::` run
again env-absent (7/7 discovered, fixture panics `ERPX_TEST_ADMIN_URL`
required — lead leased-DB rerun still owed). One residual hardening landed
owner-locally: pool-acquire / phase-begin failures in `execute_with_sources`
now also persist `require_review` before returning the original error,
matching the TS catch around both transactions (previously those two
entry `?`s bypassed it; post-journal begin failure would have left the
`executing` row without attempts/error). Audit notes: the queued-authority
source image excludes destruction `state`/`started_at`/row `version`
(`i.state`/`i.version` only), so the resume oracle's pre-seeded `executing`
row and the second-drain `NoCandidate` path keep a current authority; the
missing-authority oracle's `LEGAL_RETENTION_SOURCE_CHANGED` is the exact
`changed()` code for an absent authorization row.

Re-audited by the next `run-20261211-g5-lead-r16` follow-up worker at HEAD
`c9f2af6d983428e4236281ece77b75f9c4bfc07f` + the uncommitted pool-acquire
diff: `execute_with_sources` now has 11 `require_review(pool, …)` sites
(2 pool-acquire, 2 phase-begin, 5 phase-commit, 2 journal/execution Err
arms), each returning the original error after persisting review state,
matching the TS catch-around-both-phases in
`application/destruction-worker.ts:76-78`; the only remaining `?`s are
inside the two phase async blocks whose `Err` arms drop the transaction
and call `require_review`. A `drop(tx)`-before-`require_review` hardening
on commit failures was tried and reverted: sqlx `commit()` consumes the
transaction, so the slot is already released on return and an explicit
drop does not compile (E0382); on begin failures the idle connection is
likewise released when the match scope returns the original error.
Checks this pass: `cargo check -p erpx-legal-server --lib` passed;
`rustfmt --edition 2024 --check` on `retention_execution.rs` clean;
`--lib destruction` passed 6/6; `--lib retention_execution` passed 3/3;
`--test auxiliary_postgres --no-run` compiled and `destruction::` lists
7 tests (run still env-absent: `ERPX_TEST_ADMIN_URL` unset — lead
leased-DB rerun still owed). No code change beyond this note in this
pass; the mount blocker (`PgLegalDestructionBridge` 0 hits in
`platform/composition/src/`) is unchanged.

Status of this worker pass (`run-20261211-g5-lead-r16` / `g5-qwen-worker`):
re-verified at HEAD `9c0ddbdf2cf9e7a8e1794a937512457af982b8e9` that the native
authority exists and compiles, but the lead-owned composition mount is still
ABSENT (`PgLegalDestructionBridge` occurrences in `platform/composition/src/`
= 0; `legal.rs` still has only the seven `execute_with_sources_deferred`
mounts). The TS worker and its two remaining oracle callers
(`scripts/testing/fixtures/legal-isolated-destruction-uat.ts`,
`tests/integration/legal/legal-retention-sources.test.ts`,
`tests/integration/legal/legal.test.ts`) therefore stay in place; deleting
them before the mount would remove the only execution path. One missing piece
of the native oracle migration was landed owner-locally: the hold-block cases
(journal `Blocked` with `HOLD_OR_RETENTION_POLICY_CHANGED` and execution
`LEGAL_HOLD`, both with zero byte deletions) now have a native PostgreSQL
test in `tests/integration/legal/rust-auxiliary-postgres.test.rs`
(`destruction::hold_blocks_journal_and_execution_before_any_byte_deletion`),
joining the existing journal/retry, independent-reviewer and queued-authority
drift cases. No production code, ledger or remote was mutated. Acceptance
stays deferred. The three lead prerequisites and the ready worker slice below
are unchanged; this pass supersedes the `worker-legalD4` note that follows.
Replacement-worker re-verification at the same HEAD: `cargo check -p
erpx-legal-server --lib` passed; `cargo test -p erpx-legal-server --lib
destruction` passed 6/6; `cargo test -p erpx-legal-server --test
auxiliary_postgres destruction:: -- --test-threads=1` passed 5/5 on a leased
`erpx_dev_rust_*` database (including the hold-block case above);
`node_modules/.bin/tsc --noEmit --project modules/legal/server/tsconfig.json`
passed. `PgLegalDestructionBridge` occurrences in `platform/composition/src/`
remain 0, so the TS `drainLegalDestruction` path and its fixture/oracle
callers are retained unchanged.

r16 worker re-verification at the same HEAD (no production changes): fresh
`PgLegalDestructionBridge` count in `platform/composition/src/` is still 0 and
`legal.rs` still has only the seven `execute_with_sources_deferred` mounts;
`cargo check -p erpx-legal-server --lib` passed, `cargo test -p
erpx-legal-server --lib destruction` passed 6/6, and `tsc --noEmit
--project modules/legal/server/tsconfig.json` passed. The auxiliary-postgres
destruction suite (5 tests, incl. the hold-block case) compiled and was
discovered but could not run in this worker shell (`ERPX_TEST_ADMIN_URL`
absent); the r15 leased-database 5/5 result above stands unrebutted. TS
`drainLegalDestruction` remains the sole execution path and its fixture/oracle
callers are retained unchanged; blocker and next action for the lead are
unchanged.

## Verified state (re-checked this pass, worker-legalD4)

- Working copy: branch `codex/rust-backend-migration`, HEAD
  `68c78f50d93c748e245b53a72848e203d22ebfb1`; claim is held by
  `worker-legalD4` (generation 155). `validate` returns `{"valid": true}`;
  `status --task=retire.legal.destruction --json` returns revision 6128 with the
  claim active and `baseSha` `4b1723460963f08f7c236e7fb223b3c1d56d269f`.
  Working tree has NO diff in any of this packet's `allowedPaths` (Legal source,
  feature-legal, the isolated rehearsal fixture, or legal tests).
- No Legal-behavior commit since the earlier spec HEAD `9e63520b...`; the only
  commit touching these paths is `68c78f50d` (this spec file itself).
- Checks re-run on current HEAD (passed): `cargo check -p erpx-legal-server --lib`
  (Legal crate clean; only pre-existing warnings in
  `erpx-server-identity-access` / `erpx-server-collaboration`);
  `bunx tsc --noEmit --project modules/legal/server/tsconfig.json` (exit 0).
  The instruction's `-p legal` is not a package name; the crate is
  `erpx-server-legal`.
- Scoped KPI unchanged at current HEAD: 0 INSERT/UPDATE/DELETE write statements
  and 350 total SQL verbs under `modules/legal/server/src/**/*.ts`; the
  destruction worker holds 8 SELECTs and 0 writes.

## Historical verification (worker-legalD3, re-checked for context)
- Earlier spec HEAD `cb6d2d22e86b5f4dd603ba953b2ca3b48758dc90` and the native
  authority commit `ef6639fa6ed7b0765a352ab204b6b8045cb7faf9` are both ancestors
  of current HEAD; no later commit touches Legal composition sources.
- Native authority is additive and exported:
  `modules/legal/server/src/adapters/retention_execution.rs:324` defines
  `execute_with_sources<B: PgLegalDestructionBridge>(pool, bridge, company,
  destruction, now, identifiers: &mut impl IdentifierSource) ->
  Result<LegalDestructionExecution, Error>`;
  `modules/legal/server/src/public/mod.rs:126-134` re-exports it with
  `LegalRetentionUnit`, `AuthorizedLegalDestructionBridge`,
  `PgIndependentReview`, `LegalDestructionExecution` and the journal/manifest
  functions. `LegalDestructionExecution` variants are `NoCandidate`, `Blocked`,
  `Journaled`, `Completed` (`:299`).
- Mount is ABSENT: `platform/composition/src/legal.rs` has NO destruction port and NO
  non-deferred `execute_with_sources` call — only seven unrelated
  `execute_with_sources_deferred` mounts (lines 337, 382, 428, 476, 532, 740,
  869). `platform/composition/src/legal.rs:84-90` still has the no-op `LegalSources`
  (`prepare` returns `Ok(())`), with no destruction source lease.
- Real bridge is ABSENT: the ONLY implementation of `PgLegalDestructionBridge`
  in the repo is a test fake at
  `tests/integration/legal/rust-auxiliary-postgres.test.rs:1016` (and
  `PgLegalDestructionManifestBridge` at `:1096`). The trait
  (`modules/legal/server/src/adapters/postgres_destruction.rs:26-87`) requires
  transaction-bound `prepare`, `assert_current`, `locked_source`, `link_current`,
  `source_shared`, `retained_ledger`, `object_shared`, `destroy`, `seal`. Stored
  actor/manifest JSON is never an authority witness (trait doc `:19-21`).
- Rehearsal still uses the TS writer:
  `scripts/testing/fixtures/legal-isolated-destruction-uat.ts:7,49` imports and
  calls `drainLegalDestruction` via
  `modules/legal/server/src/public/legal/retention.ts:1` →
  `modules/legal/server/src/adapters/legal/retention.ts:17` →
  `modules/legal/server/src/adapters/legal/destruction-worker.ts:46`. The same
  oracle is used by `tests/integration/legal/legal-retention-sources.test.ts:9,43,45,48,73,126`
  and `tests/integration/legal/legal.test.ts:745,837`.
- The former `@erpx/collaboration-server/adapters/native-legal-destruction-worker`
  TS helper (29 lines wrapping `nativeSystemNotificationStatement`) is retired:
  file, public re-export, and both `package.json` exports deleted with zero code
  consumers. The Rust successor is
  `platform/composition/src/legal_destruction_worker.rs` (`pub mod` gated by the
  `legal-document-worker` feature in `platform/composition/src/lib.rs`, CLI
  `legal-destruction-worker` in `platform/composition/src/main.rs`).
- `destruction` is deliberately not a recurring TS job
  (`platform/runtime/server/src/adapters/runtime/jobs.ts:207-208`); it is invoked
  explicitly by isolated rehearsals. The native `legal-worker` CLI
  (`platform/composition/src/main.rs:19-69`,
  `platform/composition/src/legal_runtime_worker.rs:436`) currently owns only
  processing/OCR, not destruction.
- Scoped KPI at the D3 pass HEAD: 0 INSERT/UPDATE/DELETE write statements and 350 total SQL
  verbs under `modules/legal/server/src/**/*.ts`; the destruction worker itself
  holds 8 SELECTs and 0 writes. Legal writes already reached 0 at
  `retire.legal.destruction-worker` / `c0a24c8136`; this packet's delta is the
  deletion of those 8 SELECT/orchestration statements and the 81-line
  application driver.

## Lead prerequisite (lead-owned; outside this packet's allowedPaths)

1. Implement a real composition `PgLegalDestructionBridge` (and
   `PgLegalDestructionManifestBridge` where manifest minting is needed) supplying
   current IAM (`iam_same_person` and assignment/role authority), Commercial
   purchase/history checks, and Files destroy/seal with the same transaction-bound
   authorization the TS path uses
   (`modules/legal/server/src/adapters/legal/destruction-worker.ts:1-44`, trait
   contract `postgres_destruction.rs:19-112`). Stored actor/manifest JSON alone
   must never be an authority witness; `destroy` must revalidate within the unit
   and be replay-safe after partial deletion.
2. Add a destruction source-preparation type beside `LegalSources` in
   `platform/composition/src/legal.rs` that acquires the exact same-unit lease used by
   the native tests (Control + Legal/Files sources, modeled on `StatusSources`
   at `platform/composition/src/legal_processing_status.rs:32-40`), then mount
   `execute_with_sources` with `WorkAuthorizationRequest` permission
   `legal.destroy`, module `legal`, destination `legal/retention`, `api: true`,
   mirroring `legal_processing_status.rs:58-82`. Supply a real `IdentifierSource`
   (`platform/shared/server/src/application/ports.rs:9`) for journal/event IDs.
3. Expose exactly ONE native invocation path for the isolated rehearsal: either
   a `legal-worker --destruction` one-shot CLI using the existing private runtime
   config, or an authorized native route with a full native client in
   `modules/legal/ui/**`. Fail closed when bridge/config is absent; no TS
   fallback. Report the exact command/route and payload plus the resulting new
   source SHA so the oracle can be repointed.

## Worker slice to execute immediately after the mount lands

All paths below are already in this packet's `allowedPaths`; no split is needed.

1. Repoint `scripts/testing/fixtures/legal-isolated-destruction-uat.ts` from
   `drainLegalDestruction` to the native invocation, preserving the frozen
   attestation/fingerprint/enrollment gates (lines 12-22), the exact queue-head
   check (line 39), and the fault/resume/hold assertions (lines 34-56). The native
   path must produce the same evidence JSON shape at lines 33 and 58.
2. Move the destruction oracles in
   `tests/integration/legal/legal-retention-sources.test.ts` (crash/retry/hold/
   compat cases at lines 43, 45, 48, 73, 126) and
   `tests/integration/legal/legal.test.ts:745,837` to native seeding/execution,
   keeping the injected post-byte-deletion fault and replay assertions.
3. Delete `modules/legal/server/src/adapters/legal/destruction-worker.ts` and
   `modules/legal/server/src/application/destruction-worker.ts`; remove the
   re-exports at `modules/legal/server/src/adapters/legal/retention.ts:17` and
   `modules/legal/server/src/public/legal/retention.ts:1`. Keep shared source
   validation/manifest helpers, which native paths still consume. Confirm no live
   TS caller remains (`drainLegalDestruction` references must reach zero, and the
   retired `@erpx/collaboration-server/adapters/native-legal-destruction-worker`
   import must remain zero; use the Rust successor
   `platform/composition/src/legal_destruction_worker.rs` under the
   `legal-document-worker` feature instead).
4. Record `retirement:ts-writes` before/after for owner legal (0 -> 0) and a
   `retirement:ts-statements` pair (350 -> 342, strictly lower) for the 8 removed
   SELECT/orchestration statements plus the 81-line driver. Clear the
   `retainedLegacy` entry once the file is gone.
5. Checks on the resulting source: `cargo check -p erpx-legal-server --lib`,
   `cargo test -p erpx-legal-server --lib`, native destruction PostgreSQL tests
   (`--test auxiliary_postgres destruction:: -- --test-threads=1`), scoped
   `bunx tsc --noEmit --project modules/legal/server/tsconfig.json`, and the
   burn-in TS legal suites. Do not flip catalogue certification; acceptance
   remains deferred.

## Next action

Lead: land the three prerequisites in composition (`platform/composition/src/**`,
outside this claim) and report the exact native invocation plus the new source
SHA. Then re-dispatch this packet to a successor worker; the worker
slice above is ready to execute without further scope refinement. As of the
`run-20261211-g5-lead-r16` re-verification the mount is still absent, so no
production code or ledger was changed and no migration gate was passed (the
native hold-block oracle cases above are the only oracle movement). Workers
must NOT mutate the ledger or push — only the lead records the
handoff/release and integrates.

Retire-first audit pass (`run-20261211-g5-lead-r16`, `g5-qwen-worker`, HEAD
`c9f2af6d983428e4236281ece77b75f9c4bfc07f` + uncommitted allowed-paths WIP):
grep audit proves zero deletable TS this slice, TS LOC delta 0. Evidence:
`PgLegalDestructionBridge` hits in `platform/composition/src/` = 0 and
production `impl … PgLegalDestructionBridge for` in `modules`+`platform` = 0
(only test impls in `tests/integration/legal/rust-auxiliary-postgres.test.rs`),
so no native runtime mount owns destruction yet. The 323 LOC of TS
destruction code is all live: `drainLegalDestruction` (adapters +
application workers, 131 LOC) is the sole execution path, called by the
uat fixture and `tests/integration/legal/{legal,legal-retention-sources}.test.ts`;
destruction-sources validate/seal/manifest (119 LOC) is also consumed by
`runtimePreservationAuthority`, which the files owner uses from
`modules/files/server/src/adapters/messaging-upload-rollback.ts:25`.
Deleting any of it before the lead composition mount would remove the only
execution path and break the files-owner authority. Fresh checks this pass:
`cargo check -p erpx-legal-server --lib` passed; `--lib destruction` 6/6 and
`--lib retention_execution` 3/3 passed; `tsc --noEmit --project
modules/legal/server/tsconfig.json` passed. Next action unchanged (lead):
land the composition bridge+mount, then re-dispatch to delete the TS worker,
its barrels/exports, and migrate the fixture/oracles to native seeding.

Retire-first re-audit (`run-20261211-g5-lead-r16`, `g5-qwen-worker`, HEAD
`c9f2af6d983428e4236281ece77b75f9c4bfc07f` + pre-existing allowed-paths WIP):
`PgLegalDestructionBridge` hits in `platform/composition/src/` = 0 and
production `impl … PgLegalDestructionBridge for` in
`modules/legal/server/src`+`platform/composition/src` = 0 (only test fake in
`tests/integration/legal/rust-auxiliary-postgres.test.rs:1277`), so the bridge
has not appeared. TS `drainLegalDestruction` remains the sole execution path
(adapters worker 50 LOC + application worker 81 LOC = 131 LOC, plus barrels in
`adapters/legal/retention.ts:19` / `public/legal/retention.ts:1`), called by
`scripts/testing/fixtures/legal-isolated-destruction-uat.ts:7,49` and
`tests/integration/legal/{legal,legal-retention-sources}.test.ts`. Zero
deletable TS proven; TS LOC delta 0. Fresh checks: `cargo check -p
erpx-legal-server --lib` passed; `--lib destruction` 6/6 and `--lib
retention_execution` 3/3 passed; `tsc --noEmit --project
modules/legal/server/tsconfig.json` passed. Next (lead): land composition
`PgLegalDestructionBridge` + mount, then re-dispatch deletion of TS
worker/barrels/exports and fixture/oracle migration.

Retire-first re-audit 3 (`run-20261211-g5-lead-r16`, `g5-qwen-worker`, HEAD
`c9f2af6d983428e4236281ece77b75f9c4bfc07f` + pre-existing allowed-paths WIP):
bridge still absent — `PgLegalDestructionBridge` hits in
`platform/composition/src/` = 0; concrete `impl PgLegalDestructionBridge for`
exists only as the test fake `Bridge`
(`tests/integration/legal/rust-auxiliary-postgres.test.rs:1277,1357`); the
legal `execute_with_sources` (`retention_execution.rs:334`) has no production
caller (definition + `public/mod.rs` re-export only, "caller supplies the real
IAM/Commercial/Files bridge"), and `AuthorizedLegalDestructionBridge` is a
generic delegating wrapper requiring a concrete inner `B` that composition
does not supply. Composition `legal_destruction_*_statement` staging in
`collaboration.rs` is descriptor staging, not the execution bridge/mount.
TS `drainLegalDestruction` remains sole execution path: adapters worker
50 LOC + application worker 81 LOC = 131 LOC (plus destruction-sources TS
121 LOC), barrels `adapters/legal/retention.ts:19` /
`public/legal/retention.ts:1`, callers
`scripts/testing/fixtures/legal-isolated-destruction-uat.ts:7,49` and
`tests/integration/legal/{legal,legal-retention-sources}.test.ts`. Zero
deletable TS; TS LOC delta 0. Fresh checks: `cargo check -p
erpx-legal-server --lib` passed; `--lib destruction` 6/6 and
`--lib retention_execution` 3/3 passed; `tsc --noEmit --project
modules/legal/server/tsconfig.json` passed (local `node_modules/.bin/tsc`;
`bun` not on PATH this shell). Next (lead): land composition
`PgLegalDestructionBridge`+mount+native invocation, then re-dispatch
deletion of TS worker/barrels/exports and fixture/oracle migration.

Retire-first re-audit 4 (`run-20261211-g5-lead-r16`, `g5-qwen-worker`, HEAD
`c9f2af6d983428e4236281ece77b75f9c4bfc07f` + pre-existing allowed-paths WIP):
bridge still absent — `PgLegalDestructionBridge` hits in
`platform/composition/src/` = 0; concrete production
`impl PgLegalDestructionBridge for` in `modules/legal/server/src` = 0 (only
test fake `Bridge`, `tests/integration/legal/rust-auxiliary-postgres.test.rs:1277`);
legal `execute_with_sources` (`retention_execution.rs:334`, re-export
`public/mod.rs:162`) has no production caller and `AuthorizedLegalDestructionBridge`
(`retention_execution.rs:200`) is a generic wrapper with no composition-supplied
inner `B`. TS `drainLegalDestruction` remains sole execution path: adapters
worker 50 LOC + application worker 81 LOC = 131 LOC, barrels
`adapters/legal/retention.ts:19` / `public/legal/retention.ts:1`, caller
`scripts/testing/fixtures/legal-isolated-destruction-uat.ts:7,49`. Zero
deletable TS; TS LOC delta 0. Fresh checks: `cargo check -p
erpx-legal-server --lib` passed; `--lib destruction` 6/6 and
`--lib retention_execution` 3/3 passed; `node_modules/.bin/tsc --noEmit
--project modules/legal/server/tsconfig.json` passed. Next (lead): land
composition `PgLegalDestructionBridge`+mount+native invocation, then
re-dispatch deletion of TS worker/barrels/exports and fixture/oracle migration.

Retire-first re-audit 5 (`run-20261211-g5-lead-r16`, `g5-qwen-worker`, HEAD
`c9f2af6d983428e4236281ece77b75f9c4bfc07f` + pre-existing allowed-paths WIP):
bridge still absent — `PgLegalDestructionBridge` hits in
`platform/composition/src/` = 0; production concrete impl in
`modules/legal/server/src` = 0 (only generic `AuthorizedLegalDestructionBridge<B>`
wrapper, `retention_execution.rs:200,209`, and test fake `Bridge`,
`tests/integration/legal/rust-auxiliary-postgres.test.rs:1277`); legal
`execute_with_sources` (`retention_execution.rs:334`, re-export
`public/mod.rs:162`) has no production caller. TS `drainLegalDestruction`
remains sole execution path: adapters worker 50 LOC + application worker
81 LOC = 131 LOC (HEAD=WT), barrels `adapters/legal/retention.ts:19` /
`public/legal/retention.ts:1`, callers
`scripts/testing/fixtures/legal-isolated-destruction-uat.ts:7,49` and
`tests/integration/legal/{legal,legal-retention-sources}.test.ts`. Zero
deletable TS; TS LOC delta 0 (no `.ts` diff in claimed scope). Fresh checks:
`cargo check -p erpx-legal-server --lib` passed; `--lib destruction` 6/6 and
`--lib retention_execution` 3/3 passed; `node_modules/.bin/tsc --noEmit
--project modules/legal/server/tsconfig.json` passed. Next (lead): land
composition bridge/mount, then re-dispatch TS deletion + fixture/oracle migration.

Retire-first re-audit 6 (`run-20261211-g5-lead-r16`, `g5-qwen-worker`, HEAD
`c9f2af6d983428e4236281ece77b75f9c4bfc07f` + pre-existing allowed-paths WIP):
bridge still absent — `PgLegalDestructionBridge` hits in
`platform/composition/src/` = 0; production concrete
`impl PgLegalDestructionBridge for` = 0 (only test fake `Bridge`,
`tests/integration/legal/rust-auxiliary-postgres.test.rs:1277`); legal
`execute_with_sources` (`retention_execution.rs:334`) has no production caller.
TS `drainLegalDestruction` remains sole execution path: adapters worker
50 LOC + application worker 81 LOC = 131 LOC (destruction-sources TS 121 LOC),
barrels `adapters/legal/retention.ts:19` / `public/legal/retention.ts:1`,
callers `scripts/testing/fixtures/legal-isolated-destruction-uat.ts:7,49` and
`tests/integration/legal/{legal,legal-retention-sources}.test.ts`. Zero
deletable TS; TS LOC delta 0. Fresh checks: `cargo check -p
erpx-legal-server --lib` passed; `--lib destruction` 6/6 and `--lib
retention_execution` 3/3 passed; `node_modules/.bin/tsc --noEmit --project
modules/legal/server/tsconfig.json` passed. Next (lead): land composition
`PgLegalDestructionBridge`+mount, then re-dispatch TS deletion + native seeding.
