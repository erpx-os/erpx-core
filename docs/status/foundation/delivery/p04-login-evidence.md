# P04-LOGIN evidence — independent verification lane

Lane: `P04-LOGIN` (first-admin bootstrap, branch/organization login, offline expiry). Worker scope: read-only verification against `modules/identity-access` and `platform/composition`; this file is the only write. No code was edited, no Git write, no queue edit, no delegation. Cargo ran only in the Foundation container: Docker context `colima-erpx-foundation`, `ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`, `docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace` in `/workspace/erpx`, with `ERPX_BUN_BIN=/usr/local/bin/bun` and `CARGO_BUILD_JOBS=1`. No cargo ran on the host.

Base: HEAD `6777bc0fd500ca4a67e1f903b378ca71992503be` on `codex/erpx-dioxus-foundation`. The checkout carries unrelated uncommitted WIP from other lanes. Every login file named below is clean at HEAD except `platform/composition/src/private_development_api.rs`, whose dirty hunks are supplementary-menu gate routes only (verified: `git diff HEAD` for that path contains no `first_admin`/`FirstAdmin` line, and the hunks start after the first-admin Local block). Prior receipts in [p04-login.md](p04-login.md) were recorded at `260ffe73f9`; between that SHA and this HEAD the identity-access login sources are unchanged (`git diff 260ffe73f9 HEAD` over the work-context, first-admin and PG-login test files is empty). Only `platform/composition/src/main.rs` moved, in `4ad253641c` (guarded P04 first-admin Local bootstrap) and `a3931ca2c2` (restore-revocations guard); the development first-admin path was therefore re-read line by line at this HEAD instead of carried on the old receipt alone.

## Verdict by claim

| Claim | Code at HEAD | Recorded run carried | This lane |
| --- | --- | --- | --- |
| C1 first-admin bootstrap | Verified (§1) | Leased port suite 3/3 + CLI leased run, test-mode shape ([p04-login.md](p04-login.md)) | Pure/parse rerun pending receipt (§6); PG/CLI leased rerun not repeated (no leased DB in container) |
| C2 branch login | Verified (§2) | Pure pass/deny + PG branch case isolated rerun 2026-12-17 ([p04-login.md](p04-login.md) §C2) | `scoped_login` rerun pending receipt (§6) |
| C3 organization (holding) login | Verified (§3) | Pure pass/deny + PG holding case ([p04-login.md](p04-login.md)) | `scoped_login` rerun pending receipt (§6) |
| C4 offline expiry, server half | Verified (§4) | Pure boundaries + PG expiry boundaries ([p04-login.md](p04-login.md)) | `expired` rerun pending receipt (§6) |
| C4 offline branch identity as a runtime (contract §Offline Branch Identity) | Not proven by this code (§4.4) | Contract itself states design-only status | Boundary recorded; belongs to P06-OFF / P04-LOCAL client rows |

"Organization" scope in code is named `Holding`: `WorkScopeKind::Holding` is the company-wide grant (`holding` wire spelling), distinct from platform administration. A holding-scoped assignment applies in any workspace of its own company and never in a foreign company.

## 1. First administrator bootstrap

### 1.1 Application rule — `modules/identity-access/server/src/application/first_admin.rs`

`FirstAdmin::create(name, email, password)` trims the name and refuses empty, over-100-character or control-character names (`INVALID_ACCOUNT_NAME`), parses the address with `EmailAddress::new`, hashes the credential through the injected `PasswordHashing` port (`Password::new_credential`), then delegates to `FirstAdminRepository::create_first_admin` with generated credential/principal/event identifiers and the injected clock. Refusals are typed `BusinessError`s: `FIRST_ADMIN_EXISTS` and `FIRST_ADMIN_EMAIL_EXISTS`, both `FailureKind::Forbidden` with the bootstrap-unavailable message (lines 29–42). Validation happens before any repository call, so a malformed name or email can never consume the one-shot bootstrap.

### 1.2 PostgreSQL adapter — `modules/identity-access/server/src/adapters/first_admin_postgres.rs`

`PostgresFirstAdmin::from_control_database` refuses environments failing `valid_environment` (`domain/environment.rs`: non-empty, at most 64 chars, lowercase/digit/`-` only) with `ACCOUNT_ENVIRONMENT_UNAVAILABLE`. `create_first_admin` runs in one `PgUnitOfWork` transaction after `lock_session_writes` plus `LOCK TABLE account, platform_assignments, native_account_proofs, native_account_mail_outbox, native_account_credential_events, account_invitations, account_invitation_claims, holding_bindings IN SHARE ROW EXCLUSIVE MODE`, so check-and-create is serialized against session writes and competing bootstraps. Inside the lock:

1. `SELECT EXISTS(... platform_assignments WHERE role='platform_admin' AND iam_assignment_active(id, now))` — any currently active platform admin returns `FIRST_ADMIN_EXISTS` before any insert.
2. Case-insensitive email existence against `"user"` returns `FIRST_ADMIN_EMAIL_EXISTS`.
3. Inserts, in one transaction: `"user"` with `emailVerified=1`; `account` credential row (`providerId='credential'`, issuer `local:credential`, Argon2id hash from the application layer); `principals` row with `status='active'`; `platform_assignments` row `role='platform_admin'`, `id='bootstrap-admin-<user_id>'`, the fixed 33-module list, `valid_until = now + 365 days` (`VALIDITY_MS`, checked arithmetic, `FIRST_ADMIN_VALIDITY_UNAVAILABLE` on overflow); and a `native_account_credential_events` row with action `first_admin_created`.

Two precision notes. First, the exists-check is active-only: `iam_assignment_active` (Control `0006_iam.sql` line 46) is false when any row in the delegation chain is revoked, `valid_from > at_time`, `valid_until <= at_time`, cyclic, over-long, or principal-inactive. An expired or revoked pre-existing `platform_admin` therefore does not block bootstrap; the leased test seeds an in-window admin (`NOW-1000` to `NOW+1000`), which does block. Second, duplicate-email refusal is by `lower(email)` under the same table locks, so two concurrent creates with different emails still resolve to exactly one winner (the second sees the active admin), and same-email creates refuse instead of duplicating.

Schema support is committed: `migrations/postgres/control/0045_first_admin_credential_event.sql` extends the `native_account_credential_events` action CHECK with the single `first_admin_created` action.

### 1.3 Leased port suite — `tests/integration/identity_access/rust-first-admin-postgres.test.rs`

Three cases match the recorded 3/3 receipt: `fresh_database_creates_verified_platform_admin_who_can_sign_in` (user id prefix `usr_first_admin_`, verified flag 1, `$argon2id$v=19$` stored hash, active principal, 33 modules containing `identity_access`, 365-day validity span, `iam_assignment_active` true at `NOW`, then a real `AccountAuthentication::sign_in` round trip); `second_first_admin_is_refused_without_duplicate_rows` (`FIRST_ADMIN_EXISTS`, `users=1`, second email absent, `platform_assignments=1`); `pre_existing_platform_admin_refuses_first_admin_for_another_email` (`FIRST_ADMIN_EXISTS`, attempted email creates no user). This lane did not rerun the suite: it needs the leased PostgreSQL harness (`tests/support/rust-postgres.rs`), and the Foundation compose file defines only the `workspace` service. Source identity (§header) plus the carried receipt is the current basis; a from-source leased rerun at this HEAD remains lead work (§7).

### 1.4 Composition CLI, development shape — `platform/composition/src/main.rs`

`first-admin` dispatch exists only under feature `existing-business` (`run_cli`, lines 33–39); without it the argument falls through to usage failure. `parse_first_admin` (lines 630–662) accepts exactly `first-admin (--development-config | --local-config) <path> --email <addr> --name <name>` with non-empty, non-flag values; both-configs and malformed shapes return the usage string. Unit tests cover both parses, other-command ignore, invalid invocation, both-configs refusal, eight malformed cases, and usage text listing both forms without the password.

`run_first_admin_file` (lines 693–826) is fail-closed in order: password from `ERPX_FIRST_ADMIN_PASSWORD` must be present and non-empty (`FIRST_ADMIN_PASSWORD_REQUIRED`); config via `first_admin_config_text` must be an absolute path, opened `O_NOFOLLOW`, a regular file of at most 32 KiB with no group/other permission bits (`PRIVATE_ABSOLUTE_API_CONFIGURATION_REQUIRED` / `PRIVATE_API_CONFIGURATION_REQUIRED`); mode/environment must be `development` (environment absent or `development`) or `test`+`development`, else `PRIVATE_API_ENVIRONMENT_INVALID`; `passwordWorkers` must parse to 1–8. Database selection is exact per mode and refuses everything else: `test` requires no lease/direct/browser flags and `first_admin_test_control` (loopback 5432, user `erpx_test_admin`, database `erpx_test_<10 lowercase-hex>_control_db`) else `EXACT_TEST_DATABASE_REQUIRED`; development+browser requires env `ERPX_BROWSER_SIMULATION_RUN_ID` (12 lowercase hex) and database `erpx_browser_<run>_control_db` else `EXACT_BROWSER_DATABASE_REQUIRED`; development+direct requires an allowlisted database (`erpx_dev_control`, `erpx_dev_control_read`, `erpx_dev_h001..h003` write/read) with role `<db>_app` (or `<db>_jobs` for `_read`) else `EXACT_DEVELOPMENT_DATABASE_REQUIRED`; plain development requires a parseable leased token else `EXACT_LEASED_API_DATABASE_REQUIRED`. Mode `production` is refused outright (`EXPLICIT_PRIVATE_PRODUCTION_API_REQUIRED`) and any other mode gets `EXPLICIT_LEASED_DEVELOPMENT_API_REQUIRED`. Only then are `PostgresFirstAdmin` (environment `development`), `Argon2Passwords` and `FirstAdmin` assembled; success prints `{"user_id":…,"assignment_id":…}` to stdout, and `main` prints any error code to stderr with exit 1. This matches the 2026-12-16 leased CLI receipt (create, second-create and pre-existing-admin refusals, missing-password and relative-path guards) recorded in [p04-login.md](p04-login.md); that run used the test-mode database shape, so a development-shape CLI run is still the confirmatory proof, not a new code question.

### 1.5 Composition CLI, Local shape — new since the prior receipt

Commit `4ad253641c` added `--local-config`, compiled only with `private-field-api` (`run_first_admin`, lines 670–673; the parse test is likewise gated). `run_first_admin_local_file` in `platform/composition/src/private_development_api.rs` (lines 4176–4212) shares the same password env rule via `first_admin_local_password`, then requires `LocalApiConfiguration::from_file`, an existing private data home, and exact durable identity: database `erpx_local_<non-empty>` with role `<database>_app`, else `EXACT_LOCAL_DATABASE_REQUIRED`. It applies local migrations before connecting, uses fixed Argon2 workers = 1, and calls the identical `FirstAdmin::create`, so all §1.1–1.2 refusals apply unchanged. Local-shape unit tests cover password-required, exact-role identity, relative-path/development-mode refusal, and data-home existence. No leased Local CLI receipt was found in the delivery docs at this HEAD; the path is code-verified here, run-verification is open (§7).

## 2. Branch login

Domain rule (`modules/identity-access/server/src/domain/work_context.rs`, `assignment_applies`, lines 156–172): company must match, and a `Branch` assignment applies only when `scope_node_id` is present and equals the workspace `branch_id`; `None` never matches, and a company-only workspace (`branch_id = None`) never satisfies a branch grant. Domain test `branch_assignment_applies_only_to_its_branch_in_its_company` (line 261) asserts own-branch pass and foreign-branch, missing-node, foreign-company and company-only-workspace denials.

Application rule (`src/application/work_context.rs`, `validate_current_selection`, lines 83–100): any of session/user/company mismatch, assignment/version mismatch, revoked, validity-window failure, inactive principal/assignment, or `!assignment_applies(...)` returns `WORK_ROLE_UNAVAILABLE` (Conflict) — there is no fallback assignment or cached authority (file header, lines 18–19). Application test `branch_scoped_login_requires_its_branch_node` (line 268) passes the exact branch node and denies missing node, other branch, and company-only workspace, all with `WORK_ROLE_UNAVAILABLE`.

PostgreSQL path (`src/adapters/postgres_work_context.rs`, `PgWorkContextReader::snapshot`): the grant row is joined on `a.company_id = q.company_id AND a.user_id = q.user_id` through the selected `active_work_contexts` row (lines 94–107), tables are locked `IN SHARE MODE` together with hierarchy sources, and the workspace lineage comes from `resolve_workspace` (branched) or `read_company_context` (company-only) via the organization reader (lines 164–184). A foreign-company assignment therefore arrives as an absent grant row, not an in-memory scope decision, and denies at the same `WORK_ROLE_UNAVAILABLE` gate. The leased suite case `branch_scoped_assignment_passes_its_branch_and_denies_foreign_branch_company_only_and_foreign_company` (`tests/work_context_postgres_login.rs` line 129) covers own-branch pass (scope node and `north` slug asserted, published role revision 1) plus foreign-branch (`south`), company-only, null-node and foreign-company denials. Its isolated leased rerun is receipted in [p04-login.md](p04-login.md) §C2 (HEAD-built binary, source unchanged since — re-confirmed for this HEAD in §header).

Composition wiring: `HoldingWorkContextInspector::inspect` (`src/adapters/holding_work_context.rs` lines 52–139) verifies the device proof in the Control transaction (`verify_session_in_transaction`), requires the exact configured Holding audience for the host with no foreign-host fallback, builds the `WorkContextRequest` from the verified session, then runs `inspect_current_work_selection` over `PgWorkContextReader` in the Holding transaction under a per-session lock, and re-checks the holding binding before returning. Composition constructs this inspector per holding throughout `platform/composition/src/private_development_api.rs` (for example line 8211), so the branch rule is on the serving path, not only in tests.

## 3. Organization (holding) login

Domain rule: a `Holding` assignment applies in the workspace of its own company regardless of branch/department nodes (same `assignment_applies` function; even a stray node id is ignored for holding scope). Domain test `holding_assignment_applies_across_the_organization` (line 286) passes branched and company-only workspaces of the grant's company and denies a foreign company.

Application test `holding_scoped_login_applies_across_the_organization` (`application/work_context.rs` line 292) passes the branched request and the company-only request, and denies when the assignment company is rewritten to `foreign`. The published-role gate also applies: the role must be active, revision positive, company `*` or the request company, and its published scopes must contain the assignment scope kind (lines 118–129), so a holding grant under a department-only published revision still denies as `ROLE_UNAVAILABLE`.

PostgreSQL case `holding_scoped_assignment_passes_branched_and_company_only_and_denies_foreign_company` (`work_context_postgres_login.rs` line 96) seeds revision 1 with all three scopes and revision 2 department-only, then asserts the branched pass resolves `north` with role revision 1 (the published revision), the company-only pass has no branch/department, and the foreign-company rewrite denies `WORK_ROLE_UNAVAILABLE`. This is the C3 evidence already counted proven in [p04-ready-plan.md](p04-ready-plan.md); source identity at this HEAD keeps it carried, subject to the §6 rerun receipt.

Sign-in itself is separate from selection: a user may authenticate and still fail here with `WORK_ROLE_REQUIRED` (no selection row) or `WORK_ROLE_UNAVAILABLE` (selection exists but grant/workspace does not satisfy the rules). Neither path mints a business actor; `CurrentWorkSelection` proves the selected grant only (application header, lines 18–19).

## 4. Offline expiry — what the code actually guarantees

### 4.1 Three independent clocks, all checked at selection time

`inspect_current_work_selection` (`application/work_context.rs` lines 20–44) checks clocks before trusting any snapshot:

- Session: `session_expires_at <= now` returns `SESSION_EXPIRED` (`FailureKind::Unauthenticated`) before the port is called. Test `expired_login_session_is_refused_without_a_snapshot` (line 336) asserts the code, the kind, and zero port calls at both `now-1` and `now`.
- Selection: `selection.expires_at <= now` denies `WORK_ROLE_UNAVAILABLE` (line 88).
- Assignment window: `valid_from > now` (not yet valid) or `valid_until <= now` (lapsed) denies `WORK_ROLE_UNAVAILABLE` (lines 93–94). Boundary is inclusive-start/exclusive-end: `valid_from == now` passes.

On success the effective expiry is the minimum of the three (`session_expires_at`, selection `expires_at`, assignment `valid_until`, lines 131–134), so no layer can extend another. Test `expired_selection_or_assignment_never_passes_at_login_time_checks` (line 315) walks selection `expires_at` at `now`/`now-1`, assignment `valid_until` at `now`/`now-1`, `valid_from` at `now+1` (deny) and `valid_from == now` (pass). Revoked assignments, non-positive versions, and inactive principal/assignment (including SQL `iam_assignment_active` / `iam_principal_active` in the reader snapshot) deny through the same gate.

### 4.2 Borrowed-scope rechecks and queued bindings do not extend expiry

`HoldingAccountWorkScope::require_current` and `HoldingAccountScope::require_current` (`holding_work_context.rs` lines 161 and 212) re-check `now >= expires_at → SESSION_EXPIRED` plus transaction-unit identity before and after borrowed work. `QueuedWorkBinding::from_current` (`domain/queued_authority.rs` lines 60–85) copies `selection.expires_at()` verbatim under the stated rule that capturing "does not extend a grant, session or selected-context expiry"; `request()` (line 98) refuses `expires_at <= now` as `QUEUED_AUTHORITY_CHANGED`, and execution still revalidates through the live inspector. The native R3 work-context resolver (used by the TS-shaped read path) filters selections by `expires_at > now` (`domain/native_r3_account_work_context.rs` line 690); its test pins `expires_at == now` as not selected, returning role-required while keeping the revision for reselection. Session verification underneath (`account_sessions.rs` `verify_session_in_transaction` → `read_session(now)`) binds absolute expiry in SQL (`absolute_expires_at > now`, twelve-hour cap); an expired session yields no session and the inspector returns `UNAUTHENTICATED`.

### 4.3 PostgreSQL boundary proof

`expired_selection_or_assignment_never_passes_login_time_checks` in `work_context_postgres_login.rs` (line 179) drives the real `PgWorkContextReader` through the same boundaries: selection `expires_at` at `now` and `now-1` deny, assignment `valid_until` at `now` and `now-1` deny, `valid_from = now+1000` denies, and `valid_from = now` passes. Together with §2–§3 this closes the C4 server half on recorded leased evidence, carried at this HEAD by source identity.

### 4.4 Boundary of the claim (read before citing C4 as proven)

The contract [access.md](../contracts/access.md) still declares itself design-only ("no supporting runtime yet", Contract status line and Limitations), and this lane found no offline branch-identity runtime in identity-access/composition server code: searching `modules/identity-access/server/src` for `offline` hits only field-sharing domain tests (revoked/offline pair sharing denials), not a disconnected-branch login path. What is proven is narrower and exact: on every login/selection check, an expired session, selection or assignment never passes, and queued/borrowed authority never extends those expiries. The remaining offline claims — a separately approved branch identity working on its LAN, ADR-025 evidence freshness, per-field ranges deciding offline, and the client offline-after-load/stop-server rows — are P06-OFF and P04-LOCAL/P04-SHELL scope and stay open per [p04-ready-plan.md](p04-ready-plan.md) C4. This evidence must not be cited as proving disconnected-branch operation.

## 5. Cross-cutting guards confirmed in code

Host/audience binding: the inspector refuses non-Holding audiences and any audience not exactly `holding:<environment>:<holding_id>:<host>` for the configured host (lines 58–68), and `verify_session_in_transaction` re-validates the environment label. Selection integrity: session/user/company, assignment id/version, revision and expected-selection equality are all rechecked (lines 83–110), mutations require an expected selection, and workspace lineage must equal the requested company/branch/department slugs (`WORK_CONTEXT_CHANGED`). Revocation and staleness: `session_revoked` → `SESSION_REVOKED`, directory-stale (identity not observed within the 300 s window in the reader SQL) → `DIRECTORY_ACCESS_UNAVAILABLE`, both before grant evaluation. No path in the inspected code falls back to another assignment, refreshes externally, or trusts cached authority.

## 6. Checks run by this lane (container only)

Environment observed inside the container: `HEAD=6777bc…`, `cargo 1.99.1`, `rustc 1.99.1`. Pure-logic reruns were launched through the prescribed compose exec route:

```bash
cargo test --locked -p erpx-identity-access-server --lib scoped_login
cargo test --locked -p erpx-identity-access-server --lib expired
```

PENDING — receipt to be inserted on completion of the launched container run; no pass is claimed here until then. The `expired` filter also matches the native R3 selection-expiry tests (`ready_with_existing_unexpired_selection`, `expired_selection_keeps_revision_and_asks_for_role`) by substring.

Not rerun in this lane, with reasons: the leased PostgreSQL suites (`work_context_postgres_login`, `rust-first-admin-postgres`) and both first-admin CLI leased runs, because the Foundation compose service provides no PostgreSQL and no leased-harness credentials were in scope. Their carried receipts rest on the source-identity check in §header; the development-shape CLI confirmation and a from-source leased rerun at this HEAD remain open (§7). No broad workspace sweep, TypeScript parity, E2E or CI was run, per the focused-check policy for this lane.

## 7. Remaining proof and next executable step (lead)

1. Insert the §6 container receipts (scoped_login, expired, and the composition parse tests under `--features existing-business,private-field-api`) when the launched runs complete; a failure returns to the identity/composition owners, not to this evidence file.
2. From-source leased rerun at the then-HEAD: `cargo test --locked -p erpx-identity-access-server --test work_context_postgres_login` plus the first-admin port suite, recording counts without secrets.
3. Development-shape first-admin CLI run (leased development database) recording create, `FIRST_ADMIN_EXISTS` second-create and pre-existing-admin refusals; and one Local-shape (`--local-config`) leased run to receipt §1.5.
4. C4 stays partial until P06-OFF/P04-LOCAL land the disconnected-branch runtime and the true stop-server client row; do not upgrade it on §4.1–4.3 alone.
