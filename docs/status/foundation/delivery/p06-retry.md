# P06-RETRY · Single-database rollback leg proven; cross-server leg blocked on P06-LINK G6

Task baseline was `67152e08fb`. The foundation compile ran on this host checkout (HEAD `f43f43926d` plus other lanes' uncommitted WIP, none of it touched by this lane); the database run executed in the dest lane's named-volume copy (its own older tree plus its pre-existing talent WIP) after syncing exactly two files into it: this test and its `[[test]]` registration. The `PgUnitOfWork` and POS command code exercised is the committed code in both trees. Requirement source: [transactions.md §2/§4](../contracts/transactions.md) and the P06 row in `docs/status/foundation/queue.json`. The cross-server half depends on [p06-link.md G6](p06-link.md) (section 3, G6) and cannot be exercised until that wire exists.

## 1. Single-database leg: proven

Test: `tests/integration/pos/rust-pos-transaction-rollback-postgres.test.rs`, registered as `pos_transaction_rollback_postgres` in [platform/composition/Cargo.toml:729](../../../../platform/composition/Cargo.toml) (talent_detail_browser_postgres precedent; the test needs only `erpx-platform-runtime-server` public postgres + `erpx-pos-server` public commands + shared ids, all already composition dependencies under `existing-business`). The suite-manifest entry is the lead's to add at integration, following the `learning.rust-learning-executive-http-postgres.integration` shape (`lane: integration`, `owner: pos`, `fixture: postgres`, `framework: cargo`).

Boundary proven, through the real owner write path rather than a raw SQL pair:

- `run_shift_open` ([test:173](../../../../tests/integration/pos/rust-pos-transaction-rollback-postgres.test.rs)) runs one `PgUnitOfWork::run` transaction ([unit_of_work.rs:52](../../../../platform/runtime/server/src/adapters/postgres/unit_of_work.rs)) whose callback executes the real POS `ShiftOpen` command via `execute_pos_command` with `PgPosCommandRepository`, writing the shift row, the command receipt row, and the audit row in that transaction.
- Rollback leg: after those writes succeed inside the transaction, a second write inserts a duplicate `pos_shifts` primary key ([test:199](../../../../tests/integration/pos/rust-pos-transaction-rollback-postgres.test.rs)). PostgreSQL raises 23505; `PgUnitOfWork` returns `PgTransactionError::Persistence` without retry (only 40001/40P01 are retryable, [mod.rs:54](../../../../platform/runtime/server/src/adapters/postgres/mod.rs)) and rolls back ([unit_of_work.rs:147](../../../../platform/runtime/server/src/adapters/postgres/unit_of_work.rs)). All three write tables read back at zero rows for the company.
- Success leg: the identical command (same command key and payload) is resubmitted in a clean transaction together with a second in-transaction write (a `pos_cash_movements` row against the new shift). The shift, receipt, and audit rows commit exactly once and the cash movement is visible. Reusing the same key after rollback also proves the receipt row itself was rolled back: a persisted receipt would have replayed the stored result instead of creating the shift.

The harness follows the existing POS postgres pattern ([rust-pos-commands-postgres.test.rs](../../../../tests/integration/pos/rust-pos-commands-postgres.test.rs)): `ERPX_TEST_ADMIN_URL` must name 127.0.0.1:5432/postgres as `erpx_test_admin`; the test creates a leased `erpx_dev_rust_posrb_*` database, migrates HoldingWrite, seeds the minimal company/register fixtures, asserts ownership/lease on cleanup, and drops the database. Execution ran in the dest lane (named-volume copy synced first; secret read from `/run/erpx-secrets/test-admin-url` inside the dest-workspace container) because the foundation container's loopback guard blocks database execution.

Verbatim dest-lane result:

```
cargo test --locked -p erpx-platform-composition --test pos_transaction_rollback_postgres -- --nocapture

running 1 test
test failed_transaction_rolls_back_every_write_and_clean_retry_commits ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.73s
```

Verbatim foundation compile check (scoped target; the prescribed whole-package `--tests` check fails in pre-existing lib-test code outside this lane, see below):

```
cargo check --locked -p erpx-platform-composition --test pos_transaction_rollback_postgres
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 2m 02s
```

`cargo check --locked -p erpx-platform-composition --tests` (whole package) fails before finishing in the composition lib test at `platform/composition/src/assistant.rs:701` ("missing `funding_source`", E0063). That file is untouched by this lane and the tree carried other lanes' uncommitted WIP during the run; the failure is not caused by this change. The lead should re-run the whole-package check on a clean tree at integration.

## 2. Cross-server leg: blocked on P06-LINK G6

The transactions.md wire does not exist yet, so no cross-server rollback or retry behavior can be proven today. Per [p06-link.md G6](p06-link.md), what is missing is: a pair-scoped transport over the G1 TLS trust anchor to the peer installation (no direct database reach), the command ID + payload hash stored before first send, the destination recording its receipt under the same ID, and source-side receipt lookup by the same ID after restart where a lookup never creates a command. G6 depends on G2–G5 (pair record, per-app grants, field-sharing register, freshness disposition). Until G6 lands, POS `sale.charge_to_room` and PMS room charges run inside one installation/database only.

Pilot shape once G6 exists (transactions.md §3): POS records a room-charge command (stable command ID, payload, company/branch scope) in its own transaction before sending; PMS posts once to the specified room under the same command ID; the receipt returns to close the POS command; a lost receipt leaves the command awaiting-outcome with background same-ID queries, never an automatic success/failure decision; standalone POS without PMS disables room posting and keeps selling ([transactions.md:12](../contracts/transactions.md)). The single-database proof above covers the source-side storage rule (command ID/payload committed before the send becomes durable) but not the wire, receipt lookup, or unknown-outcome queue (G7).

## 3. Open questions carried from transactions.md

- Retry timing for status reads: the 5/15/60-second values in [transactions.md:41](../contracts/transactions.md) are proposed examples, not certified defaults. Both owners (POS and PMS) must approve timing and attempt counts in writing before live use; P06-LINK must not bake the example values in.
- Stop conditions: maximum query attempts, receipt retention period, and who may close an Inbox case are undecided ([transactions.md:89](../contracts/transactions.md)). While undecided, unknown outcomes stay awaiting-outcome/conflicted with one Inbox case per command ID and human review; nothing auto-decides.
- Undecided alongside: merging multiple command IDs into one Inbox case by scope, notification channels, compensation/reversal for wrong-room postings, and cross-day-close reconciliation ([transactions.md:89](../contracts/transactions.md) §9).
- Local `PgUnitOfWork` retry is a separate, already-implemented layer (up to 4 attempts on serialization/deadlock only, [unit_of_work.rs:61](../../../../platform/runtime/server/src/adapters/postgres/unit_of_work.rs)); it is not the cross-server status-query retry above and must not be cited as its timing evidence.
