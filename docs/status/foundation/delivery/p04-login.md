# P04-LOGIN evidence

Scope: first machine administrator bootstrap, branch and organization sign-in, offline expiry. Queue state: `done` (P04-LOGIN in `queue.json` at HEAD `260ffe73f9`). Reconciled 2026-12-17: the earlier `review` header and the "Open" bullet under §First administrator are superseded by the dated leased CLI run below and by the C2 rerun receipt added 2026-12-17; their original wording is preserved in those dated sections, not rewritten as if it had never stood. PostgreSQL-level holding and expiry cases were already recorded below; the branch case was `partial` in the re-score at `6ba9c8284f` until the isolated rerun receipt below.

## First administrator

- Native port plus Control migration `0045` (credential-event CHECK extension); leased-PostgreSQL suite 3/3 (create + sign-in, second-create refusal, pre-existing-admin refusal). Recorded in [verification.md](verification.md) Batch B.
- CLI wiring in `platform/composition/src/main.rs`: `erpx-server first-admin --development-config <private.json> --email <addr> --name <name>` with the password from `ERPX_FIRST_ADMIN_PASSWORD`. Fail-closed database selection: test, browser-simulation, direct development and leased modes each require their exact control database shape; production mode is refused. The binary compiles under `existing-business`.
- Open (superseded 2026-12-16, see dated section below): run the CLI once against a leased database and record the refusal paths end to end. That run used the test-mode database shape, not the development-config shape; a development-shape CLI run remains the confirmatory next proof and does not change the C1 verdict.

## Branch and organization login (pure paths)

New or confirmed coverage in `erpx-identity-access-server` (test-only insertions, verified with `--locked`):

- Branch scope: domain `branch_assignment_applies_only_to_its_branch_in_its_company`; application `branch_scoped_login_requires_its_branch_node` (missing branch node and company-only workspace both deny with `WORK_ROLE_UNAVAILABLE`).
- Organization (holding) scope: domain `holding_assignment_applies_across_the_organization`; application `holding_scoped_login_applies_across_the_organization` (branched workspace passes, company-only workspace passes, foreign company denies). The codebase names the company-wide scope `Holding`.
- Expiry: `expired_selection_or_assignment_never_passes_at_login_time_checks` (selection `expires_at`, assignment `valid_from`/`valid_until` boundaries) and `expired_login_session_is_refused_without_a_snapshot` (`SESSION_EXPIRED`, unauthenticated, zero port calls at and past expiry).

PostgreSQL-level cases pass on a leased database through the real `PgWorkContextReader` (`work_context_postgres_login` suite, 2/2, plus the existing `work_context_postgres` suite 2/2): holding assignment in branched and company-only workspaces passes, foreign-company assignment denies, and selection/assignment expiry boundaries (`expires_at == now`, `valid_until == now`, `valid_from > now`, `valid_from == now`) deny or pass exactly as the pure rules state. The foreign-company denial arrives via the reader's company join (row absent), not an in-memory scope check; the pure tests cover that branch. The 2/2 count above is the count recorded at that time and is preserved as written; the branch case below was added later and is receipted separately, not folded into that count retroactively.

## Branch case isolated rerun — 2026-12-17 (C2)

The re-score at `6ba9c8284f` left C2 `partial` on evidence class alone: the PostgreSQL branch case existed (`branch_scoped_assignment_passes_its_branch_and_denies_foreign_branch_company_only_and_foreign_company` in `work_context_postgres_login.rs`, own branch passes; foreign branch, company-only workspace, missing scope node and foreign company each deny `WORK_ROLE_UNAVAILABLE`) but no leased-database pass was recorded in any delivery doc. The next proof named there was a leased-harness run recording the branch case passing.

That proof was then executed exactly once, isolated, by the W1 lane with no Cargo build: the existing HEAD-built test binary (`work_context_postgres_login-fbc1a73e6a448993`, sha256 `f87587342086114dc517c9dac22c62ab8d33627b5c1c7775920df646ed3d76ea`, built 2026-12-17 from `6ba9c8284f`; `git log`/`git diff` for `modules/identity-access` between `6ba9c8284f` and HEAD `260ffe73f9` are empty, so the binary matches HEAD source for that crate) was copied into the destination workspace and run once against the destination PostgreSQL leased harness, which creates and drops its own `erpx_dev_rust_<token>` database. Receipt recorded by the isolated rerun lane at HEAD `260ffe73f9`:

```text
running 1 test
test branch_scoped_assignment_passes_its_branch_and_denies_foreign_branch_company_only_and_foreign_company ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 1.64s
EXIT=0
```

Leased `erpx_dev_rust_*` count in destination PostgreSQL was 39 before and 39 after; no database was left behind and no pre-existing database was touched. Caveats carried with the receipt: the destination checkout (`4c4de3dce7`) predates the branch case, so this proves the HEAD-built test binary and compiled reader on a leased database, not a from-source destination build; the earlier foundation-container failure (connection refused, no local PostgreSQL, in `branch/c2-branch-login.log`) was not rerun. On those stated terms C2 is proven on the same terms as C3. No other criterion is upgraded by this receipt.

## Reproduce

```bash
export RUSTC_WRAPPER=""
cargo test --locked -p erpx-identity-access-server --lib scoped_login
cargo test --locked -p erpx-identity-access-server --lib expired
cargo test --locked -p erpx-identity-access-server --test work_context_postgres_login branch_scoped_assignment_passes_its_branch_and_denies_foreign_branch_company_only_and_foreign_company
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
