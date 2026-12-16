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
