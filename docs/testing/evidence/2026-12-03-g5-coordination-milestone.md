# G5 coordination milestone — run-20261203-g5 (2026-12-03)

Recorded by the lead under `docs/production-plan.md#rust-migration-current`. No production traffic
switch, no PR, no staging access, no deployment, no new worktree. All pushes are direct, non-force
pushes to `origin/codex/rust-backend-migration`.

## Verified remote SHA

```
ebd21fafb4b7f88426bafa7eb238ec4a824fafbd  first milestone (fixture transport)
fcfd4090c  POS same-unit rollback witness
bdc8e84b3  Records bind dialect drift guard
ef42dbb12  this record
b222ffae7ea6d8c15bd85f20b7db9fb97ba520b8  current remote tip
```

`git ls-remote origin refs/heads/codex/rust-backend-migration` returns `b222ffae7…`, and
`git rev-parse HEAD` matches it. `bun scripts/testing/rust-migration-work.ts validate` → `{"valid": true}`.

## Ledger facts at this milestone

- Run `run-20261203-g5`, lead `codex-lead`, generation 266+; recovered from the stale
  `run-20261202-withdraw-verified` whose heartbeat had expired, with WIP reviewed and preserved.
- Task counts before this run: pending 21, in_progress 7, ready_for_integration 27, migrated 1992,
  blocked 660, deferred 8, done 330 (revision 26076).
- Tasks added by this run: `coordination.g4.account-profile-native-transport`,
  `cutover.identity.account-profile-command`, `cutover.records.legal-attachment-caller-binding`.
- `retire.*` open at this run's start: 564 task IDs (see `status --json` `retirement.openRetireTasks`).

## Global retirement KPI (`bun scripts/testing/ts-execution-kpi.ts`)

```
TOTAL  5589 tsFiles  0 importFiles  0 callFiles  0 callSites  0  0
TS_EXECUTION_KPI_JSON:{... "totals":{"owners":39,"tsFiles":5589,"importFiles":0,"callFiles":0,
  "callSites":0,"calls":{"executeCommand":0,"nativeExecuteCommand":0}}}
```

`executeCommand` call sites = **0** and `nativeExecuteCommand` call sites = **0** on the pushed
candidate, which satisfies the G5 `migrationGate.retirementKpi.targetValue` of 0.

## Strict SQL execution audit (`bun scripts/testing/ts-sql-execution-audit.ts`)

```
TS_SQL_EXECUTION_AUDIT:4370 (static call-site inventory; reachability requires entrypoint analysis)
```

Findings by owner: finance 1060, people-payroll 851, identity-access 373, commerce 231, files 218,
legal 194, organization 174, inventory 137, collaboration 124, pms 107, procurement 77.
Findings by kind: json-renderer 2474, literal 1781, sql-value 115.

This is the remaining G5 blocker: `audit.runtime` and `integration.final` stay blocked until no
reachable TypeScript business SQL remains. The number is unchanged by this milestone's slices and is
tracked as the standing measure.

## Next route inventory

```
git ls-files 'apps/*/src/app/api/**/route.ts' \
             'platform/workplace/src/routes/api/**/route.ts' \
             'products/*/ui/src/routes/api/**/route.ts' | wc -l
→ 1020
```

Matches the plan's recorded baseline of 1,020 tracked route files at `68f27682f`. No route file was
deleted by this milestone (both integrated slices were Rust-side), so the count is unchanged.

## Checks run on this tree (lead-owned integration checks)

| Command | Result |
| --- | --- |
| `bun scripts/testing/test.ts --check` | `TEST_CATALOGUE_VALID:33 modules, 2474 suites` |
| `bun scripts/testing/layout.ts` | `Repository layout passed: test lanes/owners, providers and support categories.` |
| `bun scripts/docs/check-documentation.ts` | 292 Markdown files, 1673 local references, 213 ledger files checked |
| `bun scripts/architecture/check.ts` | `Architecture boundaries passed; 0 exact legacy edges remain.` |
| `cargo test -p erpx-pos-server --test pos_commands_postgres` | 26 passed, 0 failed |
| `cargo test -p erpx-records-server --lib` | 99 passed, 0 failed |
| `cargo test -p erpx-records-server --test legal_attachment_source_read_postgres` | 3 passed, 0 failed |
| `cargo test -p erpx-files-server --test business_evidence_postgres` | 5 passed, 0 failed (was 4/1 before the repair) |
| `cargo test -p erpx-files-server --lib` | 133 passed, 0 failed |
| `cargo test -p erpx-files-server --test attachment_command_postgres` | 10 passed, 0 failed |

Note: every `cargo test -p erpx-files-server …` must be run with
`ERPX_BUN_BIN=~/.bun/bin/bun` exported, otherwise the harness reports
`pinned Bun required: NotPresent` and one case fails. This is a pre-existing harness prerequisite,
not a defect introduced here.

`bun run typecheck`, `bun run lint`, `cargo check --workspace` and `bun run structure:check`
(whole-repo build/typecheck/lint slots) were **not** run; `structure:check` is covered above by its
underlying script `scripts/testing/layout.ts`.

## Slices integrated by this run

1. **`coordination.g4.account-profile-native-transport`** — `tests/support/native-account-sso.ts`
   now publishes `ERPX_NATIVE_ACCOUNT_PROFILE_CONFIG` and `ERPX_NATIVE_IDENTITY_WRITE_CONFIG` from
   `startNativeAccountSsoProxy`. Before this, the native-only Account profile read failed closed with
   503 in every integration suite because the loopback transport was never named. Measured effect on
   `identity_access.product-sso.integration`: 31 → 32 of 75 passing, with
   `GET /api/v1/account/profile` returning 200 with the exact
   `{data:{name,email,preferences}}` payload.
2. **`migrate.pos.sale-completion-table-release`** — new leased-PostgreSQL witness
   `refused_completion_keeps_the_bill_on_its_table`: a dine-in bill refused with `POS_NOT_PAID` stays
   `state='open'`, `version=1`, `table_id='table'`, proving the `table_id=NULL` release is inside the
   atomic completion transaction rather than a separate write. Verified 26/26 on the pushed tree.
3. **`retire.legal.citation-metadata-oracle-repair`** — `b222ffae7`. A **pre-existing red test on the
   pushed candidate** was found and fixed. `legal_citation_metadata_matches_legacy_sql_and_retains_absence`
   failed with `actual Legal TS predicate unavailable` for two independent reasons:
   (a) the oracle regex-extracts the template literal of `legalEvidenceDocumentAvailableSql` and
   evaluates it with `new Function` supplying only `filesProjectionSources`, but that literal was
   refactored to compose `legalAttachmentAvailableSql`, `legalDisposedGuardSql` and
   `legalActiveDestructionGuardHead` from three sibling modules, so the evaluation threw
   `ReferenceError`;
   (b) the oracle launched Bun with `current_dir(CARGO_MANIFEST_DIR/../..)`, which from
   `modules/files/server` resolves to `modules/` rather than the repository root, so the
   `Bun.file` search paths could not resolve at all.
   Both were fixed and re-verified on the pushed SHA: 5/5 for the suite, 133/133 for the
   files-server lib, 10/10 for `attachment_command_postgres`.
   Recorded honestly as a **blocked** task, not a retirement: the strict SQL audit stays at 4370 and
   the coordinator correctly refused a packet transition, with the four residual clusters classified
   in the retirement check.

## Findings that block further retirement (dispatched as follow-up tasks)

- **Caller-side lock ordering defect in the Account profile command.** The retained TypeScript
  transaction holds `SELECT … FOR UPDATE` on the `user` row and then delegates the write to the Rust
  identity owner-write router over HTTP. The native `INSERT INTO account_preferences` takes
  `FOR KEY SHARE` on the referenced user row for its FK check and the native `ACCOUNT_USER_NAME_UPDATE`
  takes `FOR NO KEY UPDATE` on the same row, so both block on the caller's held lock and abort at the
  10 s transport timeout. Proof: the assertion returns 503 `IDENTITY_OWNER_WRITE_UNAVAILABLE`
  (`AbortError: The operation was aborted` after 10 s), while the identical native call issued outside
  the transaction responds in 82 ms. Filed as `cutover.identity.account-profile-command`, which moves
  the whole command into one Rust transaction.
- **Records legal attachment source image has no caller binding.** The native port is green (3/3
  leased PostgreSQL, 99/99 lib) but `platform/composition/src/files.rs` has no employee-evidence or
  Legal-preservation content owner, so both live TypeScript callers still prepare and execute the plan
  themselves (`native-records-read.ts:211 sql-value:plan.sql`). Filed as
  `cutover.records.legal-attachment-caller-binding`.
- **`identity_access.product-sso.integration` residual: 43 of 75 failing in four clusters.**
  (1) 14 × 503 from the lock-ordering defect above; (2) 7 × `Too many attempts` from `iamThrottle` in
  `modules/identity-access/server/src/application/mfa.ts`; (3) 13 quick-control failures at
  `measureReads`; (4) 5 unverified-account 500s. Clusters 2–4 still need their own retire packets.

## Environment availability at the end of this work

```
http://127.0.0.1:3100/api/health                          → 200
http://127.0.0.1:3101/api/health                          → 200
https://console-dev-erpx.jesadakorn.com/api/health        → 200
https://acme.jesadakorn.com/                              → 307 to /sso/start?next=%2F, then 200
```

PostgreSQL 18.6 is running on `127.0.0.1:5432`; `bun` is 1.4.3.

## Deferred to A1 (`acceptance.full`)

Complete acceptance, container/Dev Container work, production preparation, performance, restore and
rollback rehearsals, and the production traffic switch are all out of scope for G0–G5 and remain
queued for the next goal.