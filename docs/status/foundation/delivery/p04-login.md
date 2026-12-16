# P04-LOGIN evidence

Scope: first machine administrator bootstrap, branch and organization sign-in, offline expiry. Queue state: `review` — the pure paths and the bootstrap port are proven; PostgreSQL-level branch/holding/expiry cases and a leased-database CLI run remain open.

## First administrator

- Native port plus Control migration `0045` (credential-event CHECK extension); leased-PostgreSQL suite 3/3 (create + sign-in, second-create refusal, pre-existing-admin refusal). Recorded in [verification.md](verification.md) Batch B.
- CLI wiring in `platform/composition/src/main.rs`: `erpx-server first-admin --development-config <private.json> --email <addr> --name <name>` with the password from `ERPX_FIRST_ADMIN_PASSWORD`. Fail-closed database selection: test, browser-simulation, direct development and leased modes each require their exact control database shape; production mode is refused. The binary compiles under `existing-business`.
- Open: run the CLI once against a leased development database and record the refusal paths end to end.

## Branch and organization login (pure paths)

New or confirmed coverage in `erpx-identity-access-server` (test-only insertions, verified with `--locked`):

- Branch scope: domain `branch_assignment_applies_only_to_its_branch_in_its_company`; application `branch_scoped_login_requires_its_branch_node` (missing branch node and company-only workspace both deny with `WORK_ROLE_UNAVAILABLE`).
- Organization (holding) scope: domain `holding_assignment_applies_across_the_organization`; application `holding_scoped_login_applies_across_the_organization` (branched workspace passes, company-only workspace passes, foreign company denies). The codebase names the company-wide scope `Holding`.
- Expiry: `expired_selection_or_assignment_never_passes_at_login_time_checks` (selection `expires_at`, assignment `valid_from`/`valid_until` boundaries) and `expired_login_session_is_refused_without_a_snapshot` (`SESSION_EXPIRED`, unauthenticated, zero port calls at and past expiry).

PostgreSQL-level cases pass on a leased database through the real `PgWorkContextReader` (`work_context_postgres_login` suite, 2/2, plus the existing `work_context_postgres` suite 2/2): holding assignment in branched and company-only workspaces passes, foreign-company assignment denies, and selection/assignment expiry boundaries (`expires_at == now`, `valid_until == now`, `valid_from > now`, `valid_from == now`) deny or pass exactly as the pure rules state. The foreign-company denial arrives via the reader's company join (row absent), not an in-memory scope check; the pure tests cover that branch.

## Reproduce

```bash
export RUSTC_WRAPPER=""
cargo test --locked -p erpx-identity-access-server --lib scoped_login
cargo test --locked -p erpx-identity-access-server --lib expired
```

## First-admin CLI leased run — 2026-12-16 (P04-LOGIN C1)

This dated section supersedes the "Open" bullet under §First administrator above: the CLI was run end to end against leased test databases at HEAD `929ddd8b1380362f88c2756c2a2dbabc49809a37` (confirmed with `git rev-parse HEAD`). Errors print to stderr with exit 1; success prints JSON to stdout (`platform/composition/src/main.rs` `main`/`run_first_admin_file`).

Build (warnings only, pre-existing):

```bash
export RUSTC_WRAPPER=""
export PKG_CONFIG_PATH="/opt/homebrew/lib/pkgconfig:${PKG_CONFIG_PATH:-}"
cargo build --locked -p erpx-platform-composition --bin erpx-server --features existing-business,private-development-api,private-field-api
```

Database provisioning: the Rust harness in `tests/support/rust-postgres.rs` creates `erpx_dev_rust_<token>` databases (the leased-development shape), while first-admin test mode requires `erpx_test_<10 hex>_control_db` owned by `erpx_test_admin` (`first_admin_test_control` in `main.rs`). Following the committed test-mode convention in `tests/integration/pms/rust-pms-booking-refund-context-postgres.test.rs`, each run created a fresh `erpx_test_<token>_control_db` via `ERPX_TEST_ADMIN_URL` from repo `.env.local` (extracted in-shell, never printed), `TEMPLATE template0`, lease comment `erpx-rust-test:<token>`, CONNECT revoked from PUBLIC, and applied all 44 Control migrations with sha256 receipts exactly as `migrate_database` does (`erpx_migrations` table, sorted whole-file transactions); latest applied was `0045_first_admin_credential_event.sql` and `native_account_credential_events` existed. A test-profile `private.json` (mode `test`, environment `development`, mode-0600) lived only under `.scratch/dev/p04-login-c1/` and was deleted afterwards. Both databases were dropped after verification (owner and lease comment re-checked before DROP; `remaining: 0` for each) and the scratch directory was removed. No production or staging database was touched; the synthetic first-admin password was generated per shell invocation and never printed or committed.

Cases (actual output; passwords and config contents redacted):

1. Create succeeds: exit 0, stdout `{"user_id":"usr_first_admin_c6776738-d26b-4c6e-8281-8eca06d6c2d9","assignment_id":"bootstrap-admin-usr_first_admin_c6776738-d26b-4c6e-8281-8eca06d6c2d9"}`, empty stderr. Database afterwards: `users=1`, `platform_assignments=1`.
2. Second create refused: same database, second email — exit 1, stderr `FIRST_ADMIN_EXISTS`; counts unchanged (`users=1`, `platform_assignments=1`).
3. Pre-existing admin refused: fresh leased database seeded with one `platform_admin` assignment for `seeded-admin@example.test` (mirroring the port-level fixture), then create — exit 1, stderr `FIRST_ADMIN_EXISTS`; afterwards `users=1`, `platform_assignments=1`, `first_admin_email_users=0` (the attempted email created no user).
4. Missing password env refused: `ERPX_FIRST_ADMIN_PASSWORD` unset — exit 1, stderr `FIRST_ADMIN_PASSWORD_REQUIRED`.
5. Relative config path refused: password set, `--development-config .scratch/dev/p04-login-c1/private.json` — exit 1, stderr `PRIVATE_ABSOLUTE_API_CONFIGURATION_REQUIRED`.

This closes the CLI remainder recorded for C1 in `p04-ready-plan.md` §1/S1 (create, second-create refusal, pre-existing-admin refusal, plus the two fail-closed guards). Moving the queue row is the lead's call at gate review.
