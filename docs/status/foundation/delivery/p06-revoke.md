# P06-REVOKE verification guide

Concise rerun guide for revoked field sharing. This file does not duplicate
live task status. For current acceptance and recorded evidence, use
GitHub Project #1. Do not copy board status into this guide.

## Evidence trail

- Prior dated evidence (unit and inspection, 2026-12-18):
  [p06-revoke-evidence.md](p06-revoke-evidence.md)
- `38bc365df4` — hold stale receipts against current field policy without
  reposting:
  [`modules/identity-access/server/src/application/field_sharing.rs`](../../../../modules/identity-access/server/src/application/field_sharing.rs)
- `af3cafe737` — recheck restore barriers before requests and queued sends:
  [`platform/composition/src/private_development_api.rs`](../../../../platform/composition/src/private_development_api.rs)
- `33df41d9dc` — verify revoked fields and pairs hold stale queues and late
  receipts:
  [`tests/integration/identity_access/rust-field-sharing-command-postgres.test.rs`](../../../../tests/integration/identity_access/rust-field-sharing-command-postgres.test.rs),
  [`tests/integration/identity_access/rust-field-sharing-exit-postgres.test.rs`](../../../../tests/integration/identity_access/rust-field-sharing-exit-postgres.test.rs)

Inspect any guard without guessing a host:

```sh
git show 38bc365df4
git show af3cafe737
git show 33df41d9dc
```

## What to verify

1. A revoked field holds a stale queued intent and its receipt replay.
2. A revoked pair holds a stale queued intent and its receipt replay.
3. An uncleared restore barrier blocks HTTP handling and queued drain until
   reclamation is applied, including when a cached clear is stale.
4. A strict successor policy (higher version, later effective time) is the
   only release from a field revocation hold.

## Selected reruns (no credentials in this guide)

Obtain the admin test URL through the approved test harness, not by hand:
[`scripts/testing/test.ts`](../../../../scripts/testing/test.ts) loads
`ERPX_TEST_ADMIN_URL` from `.env.test.local`, `.env.test`, or `.env.local`
when it is unset in the environment, and fails when no value is available.
The native fixtures in
[`tests/support/rust-postgres.rs`](../../../../tests/support/rust-postgres.rs)
and the field-sharing tests require that URL to name host `127.0.0.1`, port
`5432` or `49152`, database `postgres`, and username `erpx_test_admin`, a
preprovisioned LOGIN role with `CREATEDB` that is neither superuser nor
`CREATEROLE`. Do not paste the value into logs or committed files.

The two-database restore drill additionally requires two preprovisioned
LOGIN roles, `erpx_test_restore_src` and `erpx_test_restore_dst`, created
via the cluster superuser with the canonical `ERPX_TEST_ADMIN_URL`
password before the drill runs. The drill asserts both roles exist before
proceeding; see
[`modules/identity-access/server/tests/restore_revocations_cli_postgres.rs`](../../../../modules/identity-access/server/tests/restore_revocations_cli_postgres.rs).

Two PostgreSQL revocation checks:

```sh
cargo test --locked -p erpx-identity-access-server --test field_sharing_command_postgres field_revocation_holds_stale_queue_and_receipt_replay -- --exact
cargo test --locked -p erpx-identity-access-server --test field_sharing_exit_postgres exit_revoked_pair_holds_stale_queue_and_receipt_replay -- --exact
```

Source tests:

- [`field_revocation_holds_stale_queue_and_receipt_replay`](../../../../tests/integration/identity_access/rust-field-sharing-command-postgres.test.rs)
- [`exit_revoked_pair_holds_stale_queue_and_receipt_replay`](../../../../tests/integration/identity_access/rust-field-sharing-exit-postgres.test.rs)

Private-feature checks, including the restore guard:

```sh
cargo test --locked -p erpx-platform-composition --features private-development-api,files-scan-worker --lib -- legacy_boot_without_isolated isolated_opt_in_is_refused isolated_files_binding restore_barrier pair_transport_configuration_tests
```

Private-feature sources:
[`field_files.rs`](../../../../platform/composition/src/private_development_api/field_files.rs),
[`restore_barrier_tests` and `pair_transport_configuration_tests` in `private_development_api.rs`](../../../../platform/composition/src/private_development_api.rs).

Fresh two-database restore drill. Build the server binary first, then run
the drill against it. Record the outcome as board evidence on GitHub
Project #1; this guide records no result for the drill.

```sh
cargo build --locked -p erpx-platform-composition --bin erpx-server
ERPX_TEST_RESTORE_SERVER_BIN="$PWD/target/debug/erpx-server" cargo test --locked -p erpx-identity-access-server --test restore_revocations_cli_postgres -- restore_revocations_cli_two_database_drill --exact
```

Broader unit net (same `field_sharing` filter as the prior evidence):

```sh
cargo test --locked -p erpx-identity-access-server --lib field_sharing
```

Review only the reported `passed` and `failed` counts for the selected
filters. A passing filter does not prove unselected suites.

## Operational order

Restore database, then run the restore-revocations barrier (`--verify`
clean or `--apply`) for the pair, then serve traffic and drain queues.
Until the barrier clears, requests and queued sends stay held. Supply
`backup_at` as the exclusive capture watermark: tombstones at or before it
are already in the backup.
