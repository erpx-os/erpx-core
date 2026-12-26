# P06-REVOKE evidence: revoked shared data cannot return via stale queues or backup restore

Lane: `P06-REVOKE` (worker, evidence only, no code change)
Tested HEAD: `6777bc0fd500ca4a67e1f903b378ca71992503be` on `codex/erpx-dioxus-foundation`
Date: 2026-12-18

Execution environment (per grant): Docker context `colima-erpx-foundation`,
`ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`, every cargo command via
`docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace` in
`/workspace/erpx`, `ERPX_BUN_BIN=/usr/local/bin/bun`, `CARGO_BUILD_JOBS=1`, never on host.
Container verified: `cargo 1.99.1`, `rustc 1.99.1`, workspace container up 5h.

Inspected (read-only):

- `modules/identity-access/server/src/domain/field_sharing.rs` (tombstone type, replay rule, pair terminality)
- `modules/identity-access/server/src/application/field_sharing.rs` (decision, queued replay, receipt verify, restore barrier)
- `modules/identity-access/server/src/adapters/field_sharing_postgres.rs` (pair save, authoritative snapshot, restore record)
- `modules/identity-access/server/src/adapters/field_sharing_postgres/revocations.rs` (load/record tombstones, terminal binding)
- `migrations/postgres/holding-write/1116_installation_pair_field_revocations.sql` (storage immutability)
- `platform/composition/src/restore_revocations.rs` (operator restore CLI)

## Verdict

Within the inspected code, revoked field sharing cannot re-enter through a stale
offline queue, a stale receipt lookup, or a restored backup, provided the restore
barrier CLI is run before the restored database serves traffic (see Conditions).
Every traffic path loads the revocation register first and fails closed when the
register is unavailable. A successor grant is admitted only at a strictly higher
field version whose `effective_at` is strictly after `revoked_at`; a pair-scope
tombstone blocks every field version unconditionally. Tombstones are immutable in
storage (primary key plus a `BEFORE UPDATE OR DELETE` trigger that raises), pair
terminal states are one-way with monotonic `version + 1` writes at both domain and
Postgres layers, and queued intents are fully revalidated before any resend.

## 1. Tombstone rule (domain)

- `FieldRevocationTombstone` scopes: `Pair`, `App { app_id }`, `Field { key }`
  (`domain/field_sharing.rs:647-651`, `:680-691`). Constructors `for_pair`
  (requires terminal pair, `field_version = None`), `for_app`, `for_field`
  (captures `policy.version`) at `:694-769`; `validate()` at `:771-795` rejects
  empty approver/reason, non-hex64 `grant_revision`, `revoked_at <= 0`, and
  scope/version sentinel mismatches with `FIELD_REVOCATION_INVALID`.
- Replay rule `blocks_replay` (`:808-819`): pair scope matches and blocks always;
  app/field scope blocks when `candidate.version <= field_version` **or**
  `candidate.effective_at <= revoked_at`. A successor therefore needs both
  `version > revoked version` and `effective_at > revoked_at` (strict).
  Equality at the revocation instant stays revoked
  (`restore_successor_at_revocation_instant_stays_revoked`, `:5365-5379`).
- `require_field_not_revoked` (`:849-862`) revalidates the whole register
  (duplicates by `(pair_id, scope, field_version)` rejected, `:830-847`) and the
  candidate policy before checking, else `FIELD_SHARING_REVOKED`.
- Retention: `requires_central_copy_removal()` / `allows_central_copy_removal()`
  (`:821-827`); evidence under hold never allows central-copy removal
  (`revoke_tombstone_retention_never_removes_held_evidence`).
- Pair terminality: `transition()` refuses any move out of a terminal state
  (`pair_terminal()`, `:375-377`) and only allows
  `Proposed|Active|Suspended -> Revoked`, `Active|Suspended -> Detached`
  (`:381-392`); `revoked_pair_is_terminal` and `revoke_pair_tombstone_blocks_every_field_version`
  cover this. No transition resurrects a revoked/detached pair.

## 2. Storage integrity (Postgres adapter + migration)

- Table `installation_pair_field_revocations`: PK
  `(pair_id, scope, app_id, module_id, record_type, field_id, field_version)`
  (`1116_...sql:17`), scope sentinel CHECK mirrors domain validation (`:19-23`),
  and trigger `installation_pair_field_revocation_guard` raises
  `INSTALLATION_PAIR_FIELD_REVOCATION_IMMUTABLE` on `UPDATE OR DELETE` (`:27-33`).
  No `DELETE` path exists in the inspected Rust code.
- Load: `load_persisted_revocation_tombstones` (`revocations.rs:240-274`) requires
  the pair to exist, orders deterministically, revalidates shape
  (`parse_scope`, `:36-88`) and the register; missing table/column
  (`42P01`/`42703`) maps to `FIELD_REVOCATION_UNSUPPORTED` (fail closed, `:259-261`).
- Record: `record_revocation_tombstone` (`revocations.rs:276-443`) binds the
  tombstone to stored evidence before insert: pair scope requires terminal pair,
  matching `grant_revision`, `terminal_at == revoked_at`, and the bound approver
  (peer approver, or detach centre approver verified against
  `installation_pair_detach_successor_proofs` with `proof_version + 1 == pair.version`);
  app/field scope requires a stored policy row with same version + grant revision
  + approver and `revoked_at >= effective_at`. Future `revoked_at` (DB clock) is
  refused (`:292-294`). Insert uses `ON CONFLICT ... DO NOTHING` and, on conflict,
  requires the stored row to be exactly equal, else
  `FIELD_REVOCATION_INVALID` (`:384-442`) — a stale writer cannot overwrite a
  tombstone with different reason/approver/retention.
- Terminal pair writes: `save_pair` (`field_sharing_postgres.rs:873-949`) derives
  the pair tombstone only from a bound terminal transition
  (`terminal_binding_valid`: legal source states, `version + 1`, identical
  grant_revision/agreement/fingerprint/peer approver, `terminal_at >= proposed_at`;
  `revocations.rs:143-163`) with evidence checked against DB clock and, for
  detach, a successor proof verified within 24h (`:188-238`). The SQL update
  itself is guarded by `version = EXCLUDED.version - 1 AND state NOT IN ('revoked','detached')`
  (`field_sharing_postgres.rs:912`); the tombstone is recorded in the same flow
  after the pair write (`:944-946`).

## 3. Stale queues cannot resend revoked data (application)

Default trait implementations of `load_revocation_tombstones` in all three
repository traits return `FIELD_REVOCATION_UNSUPPORTED`
(`application/field_sharing.rs:42-50`, `:699-707`, `:827-835`); the Postgres
adapter overrides all three (`field_sharing_postgres.rs:951-956`, `:1273-1277`,
`:1348-1352`). Every entry point loads tombstones before deciding:

- Read decision: `field_sharing_decision` (`:317-325`) loads tombstones and calls
  `require_field_not_revoked` after the sharing decision.
- App traffic: `admit_pair_app_traffic` (`:763-788`) validates the register, then
  blocks pair-scope always and app-scope when `grant.version <= field_version`.
  A field-scope tombstone alone does not deny app admission
  (`field_tombstone_does_not_deny_app_traffic`); field revocation is enforced at
  the per-field gates below, not at app admission.
- Send path: `prepare_and_send_pair_command` (`:940-969`) runs
  `decide_field_sharing` + `require_field_not_revoked` + `admit_field_write` per
  projected field **before** saving the intent or calling transport; on revocation
  nothing is persisted or sent
  (`revoke_tombstone_denies_read_decision_and_write_before_send`: `transport.sent == 0`, intents/receipts empty).
- Queued replay: `reconcile_queued_command` / `drain_pair_command_queue`
  revalidate the stored intent from scratch in `revalidate_queued_intent`
  (`:1216-1282`): intent validity, pair/company match, `grant_revision` equality,
  app-grant admission, projection equality with stored fields, payload-hash
  equality, then per-field decide + `require_field_not_revoked` (`:1266`) +
  write admission — all before `transport.send` (`:1393-1440`, with stored-intent
  identity re-reads before and after). Failure returns a held outcome,
  `resent: false`, no send
  (`revoke_tombstone_holds_queued_replay_and_receipt_paths`).
- Receipt paths: already-stored receipts surface as held with
  `FIELD_SHARING_REVOKED` and are never resent (`:1322-1341`); a peer receipt
  fetched during reconcile is stored, then the outcome is marked held
  (`:1359-1377`); `verify_pair_command` returns `FIELD_SHARING_REVOKED`
  (`:1124-1158`, `revoke_tombstone_blocks_verify_receipts`). A strict successor
  policy (higher version, later `effective_at`) releases the hold and allows
  replay (`revoke_successor_policy_allows_queued_replay`; domain
  `offline_revoked_policy_never_admits_access_until_strict_successor` covers
  write/read/export).

## 4. Backup restore barrier

- Selection: `pending_tombstones_since` (`domain:864-876`) returns tombstones with
  `revoked_at > backup_at` (strict), sorted by `(revoked_at, field_version)`
  (`revoke_pending_tombstones_since_selects_only_newer_than_backup`).
- State loading `load_restore_state` (`application:464-558`) fails closed on:
  `backup_at` outside `(0, now]`; pair/holding/company/installation/fingerprint/
  agreement/grant-revision/initiator/`proposed_at` scope mismatch vs request and
  authoritative snapshot (`RESTORE_BARRIER_SCOPE_MISMATCH`); incomplete high-water
  (`complete_high_water_at` must be `> 0`, `<= now`, `>= backup_at`,
  `>= greatest revoked_at`, and source `version >=` restored `version`, else
  `RESTORE_BARRIER_INCOMPLETE`); terminal binding (source terminal requires a
  pair tombstone with `revoked_at == terminal_at` and same grant revision; a pair
  tombstone with non-terminal source is incomplete); restored pair terminal in a
  different state than source is `RESTORE_BARRIER_CONFLICT`.
- Verify: `require_restored_state_current` (`:560-582`) returns
  `RESTORE_BARRIER_PENDING` when the restored pair state differs from the source
  or any pending tombstone is absent from the restored register.
- Apply: `reapply_pending_revocations_after_restore` (`:584-661`) reconciles the
  pair first (only when restored pair is non-terminal and source version is
  strictly higher, else conflict; copies state/version/approvers/timestamps),
  then records each pending tombstone idempotently — same
  `(pair_id, scope, field_version)` key with different content is
  `RESTORE_BARRIER_CONFLICT` with no overwrite — then reads back and requires
  every pending tombstone present and pair state equal to source, else
  `RESTORE_BARRIER_INCOMPLETE`. Covered by
  `restore_guard_refuses_then_reapply_and_replay_is_idempotent` (second run:
  `applied 0`, `already_present 1`, no extra writes),
  `restore_incomplete_high_water_refuses_without_writes`,
  `restore_scope_mismatch_refuses_without_writes`,
  `restore_conflicting_tombstone_aborts_without_overwrite`,
  `restore_pair_revocation_reconciles_pair_before_recording`,
  `restore_readback_omission_fails_closed`.
- Authoritative source (Postgres): `load_authoritative_snapshot`
  (`field_sharing_postgres.rs:1584-1663`) reads a **separate** database in a
  `REPEATABLE READ` transaction rolled back after use; it rejects the snapshot
  when source identity (database name + OID + postmaster start) equals the
  restored identity, when the source is in recovery, or when any tombstone /
  `terminal_at` is after the snapshot timestamp (torn read), and sets
  `complete_high_water_at = snapshot_ms`. Restored-side `record_tombstone`
  (`:1665-1686`) re-checks equality on existing keys and never overwrites;
  `save_restored_pair` (`:1688-1746`) re-checks identity fields, requires
  `pair.version > stored.version`, refuses to move a terminal stored pair, and
  updates `WHERE version = stored AND state NOT IN ('revoked','detached')`.
- Operator CLI (`platform/composition/src/restore_revocations.rs`): one pair per
  invocation; config must be a `0600`, non-symlink file; restored and
  authoritative database **and role** must differ, endpoints must be loopback or
  `verify-full` TLS, schema presence is probed on both sides, and identities
  (incl. postmaster start, not-in-recovery) must differ (`:260-314`, `:353-382`).
  `--verify` runs in `SERIALIZABLE READ ONLY` and rolls back (`committed: false`);
  `--apply` runs in `SERIALIZABLE`, commits only on success, rolls back on any
  error (`:384-433`).

## 5. Focused tests run

Command (in container, `/workspace/erpx`):

```sh
ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1 \
  cargo test -p erpx-identity-access-server --lib field_sharing
```

Result: `EXIT:0` — `177 passed; 0 failed; 0 ignored; 710 filtered out`.
This covers the domain, application, and revocations-adapter unit tests,
including every revocation/restore/queued case named above.

## Conditions and unverified scope

1. **Barrier must run before traffic resumes.** The barrier is an operator CLI
   invoked per pair; no automatic startup gate in identity-access was found.
   Until `--verify`/`--apply` runs, in-database gates only see the restored
   (stale) register. Required order: restore -> `restore-revocations --apply`
   (or `--verify` clean) -> serve/drain queues. This is an operational
   precondition of the verdict, not a code defect in the inspected paths.
2. **`backup_at` boundary.** Tombstones with `revoked_at == backup_at` are not
   pending (strict `>`). The operator must supply `backup_at` as the exclusive
   watermark of the backup capture (all tombstones at or before it are in the
   backup). Supplying a later wall-clock time than the true capture point would
   skip a revocation in the gap.
3. **No live-Postgres integration run in this lane.** The four
   `tests/integration/identity_access/rust-field-sharing-*-postgres.test.rs`
   files contain no revocation/restore cases (grep for `revoc|tombstone|restore`
   is empty); Postgres record/snapshot/barrier paths are proven here by unit
   tests (parse/binding fakes) plus code inspection only. A disposable-database
   run of the composition CLI against restored/authoritative fixtures remains
   for the database/final gate.
4. **Receipt storage precedes the revocation verdict** in the peer-lookup
   branches of `verify_pair_command` (`application:1144-1145`) and queued
   reconcile (`:1359-1368`): an already-fetched peer receipt is persisted, then
   the call returns `FIELD_SHARING_REVOKED` / a held outcome with no resend.
   No bytes are (re)sent, but the receipt row is written. Noted for the lead;
   no traffic escapes.
5. Central-copy **purge execution** for `RevokeCentralCopy` retention is only a
   flag in the inspected code (`requires/allows_central_copy_removal`); actual
   storage deletion lives outside these paths. Tombstone retention itself is
   immutable regardless.

Changed paths: this evidence file only. No code edits, no Git writes, no queue edits.
