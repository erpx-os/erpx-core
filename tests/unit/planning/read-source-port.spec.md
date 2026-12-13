# Planning read-source native port — G4 / migrate.planning.read-source-port

Source task: `G4 / migrate.planning.read-source-port` (run `run-20261123-i`, agent `wGC3pln`).
This is a **port + parity** deliverable, not a consumer cutover. Acceptance stays deferred.

## Coverage

The two blocked TypeScript read sources contain 23 SELECT tokens:

| Retained source | Tokens | Registered plans |
| --- | --- | --- |
| `modules/planning/server/src/adapters/production-command-sources-read.ts` | 16 | 15 |
| `modules/planning/server/src/adapters/resources-read.ts` | 7 | 7 |

Each executive projection folds its lateral shortage SELECT into the single
statement the caller executes; the recommendation's runtime eligibility branch
is registered as two variants. After W304 those sources register the 16
caller-unit plans of the 47-kind registry (16 + 30 tail + 1 write); the tail
includes the 18 executive-metric variants and 5 bindless source fragments.

## Deliverables

- `modules/planning/server/src/public/read_source.rs` — owner-local registry.
  Every plan carries the exact retained SQL, ordered bind fields, caller,
  authority and disclosed cross-owner fragments. `include_str!` unit tests bind
  each literal to the retained TypeScript file; cross-owner fragments are bound
  to their owner projection sources.
- `modules/planning/server/src/adapters/read_source.rs` — bind adapter. Maps
  caller scope to ordered binds on the caller's own transaction; a `None`
  branch scope binds SQL NULL and keeps the unscoped predicate. Tail kinds
  bind their dedicated department/assignment/role/full/now facts, falling
  back to the acting-user/minutes/version oracles for callers that carry
  only those. No connection, commit, lock or status marker. Its bind test
  iterates all 47 registered kinds (16 caller-unit + 30 tail + 1 write),
  pinning order uniqueness, the enforced-metric
  department/assignment/user/role prefix with distinct facts, and the
  fallback binds.
- `tests/integration/planning/rust-planning-read-source-parity-postgres.test.rs`
  — same-transaction PG parity for all 16 caller-unit plans, including the
  unscoped-branch form and an uncommitted write, plus all 30 tail plans
  (attachment descriptor/operational/version-guard, capacity
  operations/calendar/allocated-minutes, package obligations, the 18
  open/enforced executive-metric variants and the 5 bindless attachment/
  purchase source fragments) on the purchase-source fixture (assignments,
  package grants/history, specification lines/orders and IAM stub functions),
  plus execution of the final kind, the attachment version-step write, on the
  same transaction. Enforced metrics bind a distinct department fact against
  the fixture's planner assignment/user/role. Guard cases bind the fixture's
  actual resource/calendar versions and every guard is locked to its true
  row, so a false==false parity cannot pass.
  `sum(bigint)` numeric cells are decoded from the PG wire format
  (`numeric_text`, with corrupt/truncated/negative-scale cases pinned), so
  allocated-minutes parity cannot pass as None==None. Nothing commits; no
  caller is switched.

No TypeScript reader is deleted by this slice.

## Authority facts that must survive cutover

- `records.read` plus the `planning` module; resource guard reads also require
  `records.write`/`records.review` and the native owner-write flush.
- Company isolation via `company_id = actor.companyId`.
- Branch scoping via `(?::text IS NULL OR branch_id = ?)`; retained callers pass
  their single `branchId` into both positions.
- All reads run on the caller's already-open serializable Holding transaction.
- Cross-owner joins (Manufacturing specification, Commerce product/warehouse,
  Organization branch) stay inlined until their own owner exposes a native
  subquery.

## Next action for a later slice

1. Add an additive owner-native HTTP transport for a closed `RD_*` kind.
2. Move one caller at a time onto the parity harness; smallest first
   (`scenarios`, `scenario`, `resources`), guards last because they are atomic
   assertions inside the native Workflow unit.
3. Delete each replaced TypeScript method only after its parity gate passes,
   then record a strictly lower `retirement:ts-statements` count for owner
   `planning` (no writer is removed by this read-only slice).
4. Re-run scoped tsc, the owner Rust suites and the affected Holding page;
   acceptance (`A1`) remains deferred.
