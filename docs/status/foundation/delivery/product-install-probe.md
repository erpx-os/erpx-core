# Product install probe: manual and evidence

Disposable PostgreSQL 18 probe for the canonical 18-product install:
`apps, pos, pms, finance, people, crm, sales, supply, assets, projects,
recruit, learn, support, service, legal, manufacturing, customer, it`.
The Python harness owns only the disposable cluster; the Rust test owns
database creation, migrations, the signed fixture, and all assertions.

Sources (repo-relative):

- Harness: `scripts/testing/foundation/product_install_probe.py`
- Test: `tests/integration/shared.runtime/rust-product-install-postgres.test.rs`
  (`product_install_via_probe`, outer dispatch and inner probe)
- Cargo target: `-p erpx-platform-composition --features existing-business
  --test product_install_postgres`

## Boundaries

- Distinct from migration: no shared cluster is contacted, no shared
  service or database is touched, and the harness creates no database.
  Per-product databases exist only inside the disposable cluster and are
  dropped by lease-checked cleanup (below).
- Distinct from direct CI invocation: the harness never compiles.
  Compilation happens only in the explicit Cargo outer run that
  produces the test and server binaries. No workflow file under
  `.github/` names `product_install_probe.py`,
  `product_install_postgres`, or `product_install_via_probe` directly
  (checked `.github/` when this manual was written). Indirect CI
  selection is different: this tree's catalogue
  (`tests/catalogue/suite-manifest.json`, suite
  `shared.runtime.rust-product-install-postgres.integration`) registers
  the `product_install_postgres` cargo target with `ci.critical=true`
  and lists the harness under `verificationInputs`, so catalogue-driven
  CI selection can select the Rust test, which then dispatches to the
  probe in outer mode. A direct workflow gate on the probe script
  itself remains a separate decision.
- TCP is disabled (`listen_addresses = ''`). The cluster listens only on
  a private Unix socket in an owner-only `erpx-nt-*` directory directly
  under `/tmp`, with socket port suffix `55482`.

## Prerequisites

- Fixed PostgreSQL 18 installation only: a Homebrew `postgresql@18` bin
  directory, `/usr/lib/postgresql/18/bin`, or `/usr/pgsql-18/bin`. The
  harness verifies `postgres`, `initdb`, and `pg_config` report
  PostgreSQL 18 and that `pg_config --bindir` matches the selected bin
  directory.
- Prebuilt `target/debug/deps/product_install_postgres[-hash]` test
  binary and `target/debug/erpx-server[-hash]` server binary. Paths
  outside those locations are refused.
- `python3` on `PATH`; no Docker and no network listener.
- Locale: unset `LC_ALL`/`LANG` default to `C.UTF-8` in the harness
  environment; `initdb` runs with `--no-locale -E UTF8`.
- Environment discipline: the outer Cargo run requires all probe
  variables unset (`ERPX_PRODUCT_PROBE_INNER`, `ERPX_PRODUCT_PROBE_SOCKET`,
  `ERPX_PRODUCT_PROBE_PORT`, `ERPX_PRODUCT_PROBE_PRODUCTS`,
  `ERPX_SERVER_BIN`). The direct harness refuses inherited probe
  variables. Partial probe environment fails closed, never silently
  falls back.

## Manual run

All 18 products via the outer test (the recorded evidence path):

```bash
RUSTC_WRAPPER= cargo test --locked \
  -p erpx-platform-composition --features existing-business \
  --test product_install_postgres product_install_via_probe
```

With probe variables unset, `product_install_via_probe` dispatches to
the outer probe, which spawns the Python harness with a cleared
environment (only `PATH`, `HOME`, and `TMPDIR` retained), and asserts
exactly one `product install probe: PASS` line and the 18-product run
line. Timeout: the harness gets `--timeout 1200`; the outer probe waits
up to 1500 seconds in total (1200 + 300 grace), and on expiry sends
TERM (up to 120 seconds more), then KILL (up to 10 seconds more), so
the bounded wait can exceed 1500 seconds by up to 130 seconds, before
up to 10-second non-failing drains of each output pipe.

Direct harness, precompiled binaries only, optionally a subset:

```bash
python3 scripts/testing/foundation/product_install_probe.py \
  --postgres-bin /opt/homebrew/opt/postgresql@18/bin \
  --test-binary target/debug/deps/product_install_postgres-<hash> \
  --server-bin target/debug/erpx-server \
  --products finance,crm
```

`--products` is a comma-separated subset of the 18 canonical products
(default all 18; unknown, empty, or duplicate entries are rejected).
`--timeout` defaults to 1800 seconds (accepted range 1-3600). Zero
matched tests and cleanup failure are failures, not passes.

## Cluster and role isolation

The harness runs `initdb` as `erpx_probe_admin`, rewrites `pg_hba.conf`
to trust only the probe roles over the local socket and reject every
other local and host connection, then starts the cluster with
`pg_ctl`. Before creating roles it verifies PostgreSQL 18
(`server_version_num` in `[180000, 190000)`), the data and config paths,
the private socket directory, empty `listen_addresses`, and port
`55482`. It then creates only inside the disposable cluster:
`erpx_probe_migration` (LOGIN, CREATEDB), NOLOGIN baseline roles
`erpx_probe_app` and `erpx_probe_jobs`, and 18 LOGIN
`erpx_probe_<product>_app` roles, one per canonical product. All 18
are provisioned unconditionally, including `pg_hba.conf` lines and
membership grants, even when `--products` selects a subset; the
subset narrows only the products passed to the Rust test
(`ERPX_PRODUCT_PROBE_PRODUCTS`), not role provisioning. Each app role
is granted to the migration role with `INHERIT FALSE`, and
`pg_read_all_settings` with `INHERIT TRUE` to the migration role only.
A raw socket handshake must report a PostgreSQL 18 server before the
test binary runs.

## Per-product flow

For each product the Rust test derives canonical roots with
`canonical_product_modules`, writes a signed fixture (fresh signing key,
package digest, manifest version 1.0.0, publisher `ERPX`, default
workflow `approve` version 3, and a trust document with the public key),
then runs install through `erpx-server product-install`.

Trusted registry prerequisite: the positive install requires a seeded
host registry (schema version 3) containing every canonical root module
for the product at version 1.0.0, saved before install. The receipt and
registry scope are asserted against the fixture command ID and digest,
and exactly one default workflow selection must be readable as the app
role.

Negative denial, empty registry: before seeding, install against the
absent registry must fail with `PRODUCT_INSTALL_REGISTRY_DENIED`, must
not create the registry or scope file, and must leave no pending file.

Positive install and replay: after seeding, the test creates the
product database as the migration role, restricts CONNECT to the
product app role, installs as the app role (outcome `installed`), then
replays the same install (outcome `already_default`), asserting the
selection, scope, receipt, and absence of pending files each time.

Negative denial, migration identity: install with the product database
addressed as the migration role must fail with
`PRODUCT_INSTALL_DATABASE_IDENTITY_MISMATCH`, leaving the selection
unchanged and no pending file. Each product prints
`PRODUCT_PROBE product=<id> db=<name> outcome=installed
replay=already_default negative=denied`; the loop ends with
`PRODUCT_PROBE_DONE products=<list> count=<n>`.

## Database lease cleanup

Each database is named `erpx_probe_<product>_<token>` and stamped with
lease `erpx-product-probe:<token>` as its database comment. Cleanup
re-reads owner and lease and asserts owner `erpx_probe_migration` and
the exact lease before `DROP DATABASE`, retrying SQLSTATE `55006`
30 times at 100 ms intervals. The inner probe closes retained pools and
runs this drop and fixture-directory removal even when the product
checks panic; a cleanup failure after a panic is reported and the
original panic resumes. Separately, the harness stops the cluster with
`pg_ctl -m fast -w stop`, confirms the server is stopped and the pid and
socket files are gone, and removes only the validated disposable
directory; an unvalidated directory is left in place and fails the run.

## Cleanup verification

After any run, confirm nothing disposable remains, using the actual
paths: no `/tmp/erpx-nt-*` cluster directory, hence no
`/tmp/erpx-nt-*/.s.PGSQL.55482` socket inside it (the probe creates
no socket directly under `/tmp`, so checking `/tmp/.s.PGSQL.55482`
proves nothing about this probe), and no `erpx-product-probe-*`
fixture directory under the Rust test's `temp_dir()` —
`$TMPDIR/erpx-product-probe-*` on macOS, which is not necessarily
under `/tmp`. A leftover means cleanup failed; do not broaden
permissions or delete an unvalidated path to force a pass.

## Evidence

Supplied granted-run evidence, recorded here without private paths or
logs. This manual was written from the sources above plus this evidence;
the run was not repeated for this documentation task, and no Cargo,
database, service, Git, or GitHub command was invoked to produce it.

- Standalone disposable cluster under `C.UTF-8`: `initdb` and
  `pg_ctl` start/stop returned 0, and the cluster was cleaned.
- Granted run, outside sandbox, `RUSTC_WRAPPER=` empty, probe
  environment unset:
  `cargo test --locked -p erpx-platform-composition --features
  existing-business --test product_install_postgres
  product_install_via_probe` reported `1 passed; 0 failed; 0 ignored`
  in 61.28s, with no skips and no weakening.
- Cleanup verified for that run: no `/tmp/erpx-nt-*` (hence no
  `/tmp/erpx-nt-*/.s.PGSQL.55482`) and no `erpx-product-probe-*` under
  the run's `temp_dir()` (`$TMPDIR` on macOS); the run log created for
  it under `/tmp` was removed. No shared service or database was
  touched and no Git or GitHub change was made.

### Interim isolated probe evidence (latest working-tree test)

Supplied granted-run receipt, recorded here as interim evidence only.
The older proof above is kept intact; that documented PASS predates
the uncommitted guard bytes now present in the working-tree test.
No Cargo, database, service, Git, or GitHub command was invoked to
record this subsection; fingerprints below were re-read from the
working tree and prebuilt binaries at documentation time.

- Verdict: PASS — isolated probe passed for all 18 products; no
  failing assertion. No blocking fault falsifies the install proof.
  Acceptable as interim install evidence only, conditional on
  re-running the granted outer Cargo path on the final integrated
  tree (see Limitations and Next action).
- Tested HEAD: `519d5590fc11020cc36c79d4eb58e518d6018f4c`. At
  documentation time HEAD had advanced to
  `a1d2dc8dedd00916e8e5a566b1c5aefb10207271` (one commit later) and
  the test below was still modified against HEAD, so this is not
  clean-tree proof.
- Run path: direct harness with prebuilt binaries, no Cargo
  compilation in that run:
  `python3 scripts/testing/foundation/product_install_probe.py
  --postgres-bin /opt/homebrew/opt/postgresql@18/bin
  --test-binary target/debug/deps/product_install_postgres-7c1b94d3f6850a09
  --server-bin target/debug/erpx-server`.
- Binary fingerprints (SHA-256, unchanged after the run; re-confirmed
  at documentation time):
  - Server `target/debug/erpx-server`:
    `7aba2e23a5b72ee463748bc0459ffb8915f49437fbfbb7e34082d839d84d9120`
    (expected prefix `7aba2e23`).
  - Test `target/debug/deps/product_install_postgres-7c1b94d3f6850a09`:
    `b014b89881a776e828b8696403dbddfd962a3f00c2dd7f9f39cb6484bc1e3625`
    (expected prefix `b014b898`).
- Source fingerprints at documentation time (SHA-256):
  - Test `tests/integration/shared.runtime/rust-product-install-postgres.test.rs`:
    `97b286febaedbebbec72ff9fad6c89ef33866b0547a2d74caeb9f7782dbbfc35`.
  - Harness `scripts/testing/foundation/product_install_probe.py`:
    `9ebc73186d8a2bf017502e9350a5c4d2164db5b30d3de685fa4179bcf407cbda`.
- Freshness: both binaries `2026-12-26T21:47:40+0700`, after the test
  at `21:45:19` and the harness at `21:02:12`. The test binary
  contains one each of `pg_available_extension_versions`,
  `PRODUCT_PROBE_LIFECYCLE`, `PRODUCT_PROBE_DONE`, and the
  untrusted-extension, scope-rollback, and restored-extension
  messages (presence re-confirmed in the binary at documentation
  time).
- Coverage: `inner_probe` loops over every selected product
  (`products.iter().enumerate()`, test line 1337) and calls
  `probe_product` for each (lines 1343-1357). The `first` flag
  (`index == 0`, line 1355) only adds the app-role cluster-identity
  check (line 890). The extension-trust query (line 1047) and the
  lifecycle rollback asserts (lines 1199-1229) are inside
  `probe_product`, so they run per product.
- Cleanup: the probe removed its cluster; afterwards no
  `/tmp/erpx-nt-*` or `/tmp/erpx-product-probe-*` remained (also
  absent at documentation time). No edits, Cargo run, service
  change, or Git/GitHub mutation was made by that run.

Interim caveats — no full rollback or restoration claim:

- Restore compares only the selection row plus extensions, not full
  schema/data/ACLs: the snapshot is `selection_rows` plus
  `pg_extension` rows (lines 1029-1038), and the restored asserts
  compare only those two (lines 1172-1185), after `pg_dump` /
  `pg_restore --no-owner --exit-on-error` (lines 1068-1161). This
  proves dump/restore of the selection and extension list, not
  byte- or schema-identical restoration.
- Library rollback deliberately leaves scope at v2 while the
  registry returns to v1: `rollback` returns and persists v1.0.0
  (lines 1196-1207), a second rollback reports
  `NothingToRollBack` (lines 1208-1213), but the scope file is
  asserted unchanged and still `2.0.0` (lines 1222-1228, "only a
  full product-install rollback writes scope"). This blocks any
  rollback-consistency claim for a full product-install rollback;
  it does not falsify the install proof.
- The extension-trust guard runs only when the migration role is
  not a superuser (`if !migration_super`, lines 1039-1056); a
  superuser migration role would skip it. The harness provisions a
  non-superuser `CREATEDB` migration role, so the recorded path is
  covered; the superuser path is not proven.
- Cross-role cluster identity is checked only for the first
  product (lines 890-919, gated by `index == 0` at line 1355).
- Restore pools are not retained for failure-path cleanup: the
  restore migration/app pools (lines 1120, 1163) are local and
  closed on the success path (lines 1186-1187), unlike the retained
  per-product pools drained in `inner_probe` (lines 1358-1365).
  Non-blocking for the recorded PASS.

## Limitations and risks

- Per-product evidence is indirect on success: the 18 `PRODUCT_PROBE`
  lines and `PRODUCT_PROBE_DONE count=18` are captured by the outer
  harness and not echoed on success, so the count is inferred from the
  passing outer assertions (exactly one PASS line and the 18-product
  run line) and the inner loop completing, not directly observed in the
  Cargo log.
- The recorded results depend on uncommitted working tree changes over
  HEAD; when this manual was written, the harness and test were
  untracked working-tree files. Re-run after integration before treating
  the evidence as clean-tree proof.
- This is one local disposable-cluster run on a fixed PostgreSQL 18
  installation. It is not migration acceptance for any shared
  environment and not, by itself, a direct CI gate (catalogue-driven
  selection is indirect; see Boundaries).
- Interim evidence above is conditional: it is a direct-harness PASS
  over prebuilt binaries built from uncommitted working-tree sources
  over tested HEAD `519d5590fc11020cc36c79d4eb58e518d6018f4c`, and it
  makes no full rollback or restoration claim (see Interim caveats).
  It must be superseded by a re-run of the granted outer Cargo path
  on the final integrated tree before acceptance.

## Next action

Lead to review and integrate
`scripts/testing/foundation/product_install_probe.py` and the latest
`tests/integration/shared.runtime/rust-product-install-postgres.test.rs`
via the serialized queue, re-run the probe on the clean integrated tree
(add `--nocapture` if per-product lines are required), confirm cleanup,
then accept; file the Rust-side 18-set equality and rollback-scope
fixes as follow-ups. Dispatch a `--nocapture` variant only if direct
per-product line evidence is required.

### Integrated-tree rerun evidence (669f33a9c2)

Supplied granted-run receipt, recorded here as an appended subsection;
all previous evidence above is preserved unchanged. No Cargo,
database, service, GitHub, or board command was invoked to record
this subsection; only the granted file was written. No secrets,
private hosts, customer data, or raw logs are included.

- Integrated commit: `669f33a9c2` (`669f33a9c2a580b35bc985860f5d6277ef5d4f2b`),
  `[skip ci] support guarded product rollback and verify install recovery on PostgreSQL`.
  Its three paths —
  `platform/composition/src/main.rs`,
  `platform/composition/src/product_service.rs`, and
  `tests/integration/shared.runtime/rust-product-install-postgres.test.rs` —
  are unchanged between that commit and HEAD at recording time,
  re-checked by an empty three-path diff.
- HEAD range at recording: `4d28882db4..3afb472432`
  (`3afb472432c5fc3605f2bacfed5e3ebe40b2d949`).
- Rerun: `product_install_via_probe` passed 1/1 in 151.20s, gating
  the 18-product lifecycle via the Python harness on a private
  disposable PG18 cluster.
- Cleanup: private PG18 cleanup was clean for that rerun (no
  disposable cluster, socket, or fixture remnant reported).
- Limitations: this is disposable-fixture evidence only. It does
  not prove actual restore fidelity for pre-existing real product
  data on a clean target, and it is not a release, acceptance,
  deployment, or board-closure claim. Follow the sanitized
  attestation limits in the lead's control note for the 669f33a9c2
  rollback work.

### Working-tree digest evidence (cea822666c..0cdd32b443, before 56a86748a3)

Appended correction only; all previous evidence above is preserved
unchanged. No Cargo, database, service, or test command was
invoked and no Git or GitHub mutation was made to record this
correction; read-only inspection of `56a86748a3` was used only to
state its `integrity_digest` scope. Only this granted file was
written. No secrets, private hosts, customer data, or raw logs are
included.

- Working-tree range: `cea822666c..0cdd32b443` was the committed
  range the working tree was over for the earlier measurement
  below. It is not a clean-tree, integrated-commit, or tested-SHA
  claim for that measurement.
- Timing attribution: the 209.24s figure is a working-tree
  measurement taken before `56a86748a3`. It is not attributable to
  any committed SHA — not to `cea822666c`, `0cdd32b443`,
  `56a86748a3`, or HEAD.
- Earlier tests, recorded separately: `bool_flat_cases` 1 passed,
  0 failed; `product_install_via_probe` passed 1/1 in 209.24s (see
  timing attribution above). These earlier tests are not a
  fingerprint-bound run of `56a86748a3` and do not by themselves
  prove the `integrity_digest` behaviour defined in that commit.
- Earlier-test scope: all 18 canonical products — `apps`, `pos`,
  `pms`, `finance`, `people`, `crm`, `sales`, `supply`, `assets`,
  `projects`, `recruit`,
  `learn`, `support`, `service`, `legal`, `manufacturing`,
  `customer`, `it` — via the Python harness on a private disposable
  PostgreSQL 18 cluster (TCP disabled, Unix socket only). No shared
  cluster, service, or database was contacted.
- Per-product data invariants (each of the 18, inside its own
  `erpx_probe_<product>_<token>` database): canonical roots derived
  with `canonical_product_modules`; host registry at schema version 3
  seeded with every canonical root module for the product at version
  1.0.0 before positive install; negative install against the absent
  registry fails with `PRODUCT_INSTALL_REGISTRY_DENIED` creating no
  registry, scope, or pending file; positive install as the product
  app role yields `installed`, replay of the identical signed install
  yields `already_default`, with exactly one readable default-workflow
  selection (`approve` version 3) and matching receipt, registry
  scope, and absent pending files each time; install addressed as the
  migration role fails with
  `PRODUCT_INSTALL_DATABASE_IDENTITY_MISMATCH` leaving the selection
  unchanged and no pending file.
- Per-product metadata invariants: fresh signing key per product;
  signed fixture at manifest version 1.0.0, publisher `ERPX`, package
  digest bound to the fixture command ID; trust document with the
  public key; receipt and registry scope asserted against that
  command ID and digest; per-product app role
  `erpx_probe_<product>_app` (LOGIN), NOLOGIN baseline roles
  `erpx_probe_app`/`erpx_probe_jobs`, and migration role
  `erpx_probe_migration` (LOGIN, CREATEDB, non-superuser) provisioned
  only inside the disposable cluster.
- `integrity_digest` scope in `56a86748a3` (code-defined scope,
  not an observed result of the earlier tests above): for every
  non-system table (`pg_tables` where schemaname is not
  `pg_catalog` or `information_schema`), it records the table's
  row count and a data hash — `md5` over the ordered per-row
  `md5(t::text)` values — and returns the table count, the total
  row count, and an `md5` digest over all digest lines. In that
  commit the code inserts a sentinel selection row before taking
  the pre-dump digest, asserts the digest is non-vacuous
  (tables > 0, rows >= 2), and asserts the restored digest and the
  post-restore source digest both match the pre-dump tuple.
- Selected metadata only, in the same `integrity_digest`: column
  definitions (`information_schema.columns`), table constraints,
  key-column usage, constraint-column usage, check-constraint
  definitions (`pg_get_constraintdef`), index definitions
  (`pg_indexes`.indexdef), and sequence metadata plus sequence
  state (`last_value`/`is_called`), all excluding `pg_catalog`
  and `information_schema`. Anything outside those queries —
  for example ACLs/grants/default privileges, views, triggers,
  routines, comments, policies, and extension state — is not part
  of the digest itself. Selection rows and the `pg_extension`
  list remain separate asserts in that commit, and the
  untrusted-extension guard remains a separate per-product guard
  on the non-superuser path. So even under `56a86748a3` the claim
  is all non-system tables' row counts and data hashes plus the
  selected metadata above — not full schema/data/ACL byte
  identity.
- Source invariants: the Rust test owns database creation,
  migrations, the signed fixture, and all assertions; the Python
  harness owns only the disposable cluster lifecycle and never
  compiles; the outer Cargo probe requires all probe variables unset
  and asserts exactly one `product install probe: PASS` line and the
  18-product run line. Library rollback persists 1.0.0 while scope
  intentionally remains 2.0.0 (only a full product-install rollback
  writes scope); that asymmetry is preserved, not hidden, and blocks
  any full-rollback-consistency claim from this evidence.
- Cleanup: per-database lease `erpx-product-probe:<token>` re-read
  with owner `erpx_probe_migration` asserted before each
  `DROP DATABASE` (SQLSTATE `55006` retried 30 times at 100 ms);
  retained pools closed and fixture directories removed even on
  panic; harness stops the cluster with `pg_ctl -m fast -w stop`,
  confirms pid/socket removal, and removes only the validated
  disposable directory. Post-run verification for this digest: no
  `/tmp/erpx-nt-*` cluster directory (hence no
  `/tmp/erpx-nt-*/.s.PGSQL.55482` socket) and no
  `erpx-product-probe-*` fixture directory under the run `temp_dir()`
  remained.
- Exclusions and limits: disposable-fixture evidence only. It does
  not prove restore fidelity for pre-existing real product data on a
  clean target (for `56a86748a3`, see the selected-metadata limit
  above), superuser-migration behaviour, or cross-role cluster
  identity beyond the first product. Per-product success lines are
  captured by the outer harness and inferred from the passing outer
  assertions, not directly observed in the Cargo log.
- Open rerun: a fingerprint-bound rerun — source/binary
  fingerprints bound to `56a86748a3` or to a clean integrated tree
  containing it — remains open and was not performed for this
  correction. No test action was taken here.
- Credit: no release, acceptance, deployment, migration-acceptance,
  CI-gate, board-closure, or `56a86748a3` `integrity_digest` pass
  credit is claimed by this section. The earlier tests remain
  working-tree evidence over `cea822666c..0cdd32b443` (209.24s
  unattributed to any committed SHA, per above), pending that
  fingerprint-bound rerun.

### ARCH03 isolation contract (decision recorded; not a pass)

Appended decision record only; all previous evidence above is
preserved unchanged. Basis: `.scratch/dev/v41/close734/role-proof.md`
(ARCH-03 #92 `.1`/`.2` inventory at HEAD
`ee2c5f43367b83fc40b4a6e89c913adabb4ce856`). Recording HEAD is
`0fbf5b66a92eed04776784332bc5c000bc793db2`; the role-proof lines were
not re-verified at this HEAD for this documentation task. No Cargo,
database, service, test, board, Git, or GitHub command was invoked
to record this subsection (read-only file reads and `git rev-parse`/
`git status` for the granted path only). No pass is claimed here.

Explicit decision — two separate trust rules, neither substitutes
for the other:

- Signed-manifest service (`platform/composition/src/product_service.rs`):
  when `--database-manifest` is supplied, startup must verify the
  live database role and identity, not only the manifest text.
  The expected pair is derived from the manifest (`product_role`
  from the `databases[<holding>_<company>_<product>_DB]` URL);
  `verify_startup_database` connects and proves the live session
  (`current_database`/`current_user`, rejecting privileged
  principals) via `session_isolated`, failing with
  `PRODUCT_API_DATABASE_IDENTITY_MISMATCH` on any mismatch, and a
  missing own key fails with
  `PRODUCT_API_PRODUCT_DATABASE_REQUIRED` rather than borrowing
  the holding database. With no manifest there is no data pool:
  the service starts unready with no database pool (readiness
  unavailable), never a silent shared/holding pool.
- Private-development composition
  (`platform/composition/src/private_development_api.rs` ->
  `platform/composition/src/runtime_database.rs`): a separate,
  config-time trusted-resolution policy. Database and role names
  are derived (`erpx_dev_<holding>_<product>` and
  `<database>_app`), never taken from the entry, and the exact
  loopback policy applies (host `127.0.0.1`, port `5432`, exact
  userinfo/path, no query/fragment or encoded credentials).
  This is a local trusted-names/loopback policy only; it has no
  live-session privileged/identity proof and must not be read as
  the signed-service live check, nor vice versa.
- Isolated mode must fail closed in both: an unconfigured product
  in isolated mode is an error
  (`SCOPED_PRODUCT_DATABASE_REQUIRED`), never a fallback to the
  shared holding pool (`Ok(legacy)`/`Ok(None)`), and an empty
  `product_databases` document is rejected in that mode. Per
  role-proof at its HEAD this fail-closed isolated wiring did
  not yet exist (no isolated switch; unconfigured products fell
  back silently; the dirty WIP resolver was unwired
  `dead_code`), so this contract is recorded as the required
  decision, not as implemented proof. Live provisioned private-dev
  product databases also did not exist in that inventory
  (synthetic-URL proof only).

Real pending checks (none run for this record; run at the final
integrated SHA and attach literal results before any ARCH-03
`.1`/`.2` tick):

- Lib: `cargo test -p erpx-platform-composition --lib scoped_product`,
  `--lib require_scoped_product_database`, and with
  `--features private-development-api`: `selected_product_pool`,
  `selected_scoped_product_pool`,
  `scoped_pos_pms_databases_require_direct_development_bindings`,
  `crm_finance_pos_pools_select_product_databases`,
  `people_payroll_pool_selects_people_not_finance`,
  `finance_owner_write_pool_selects_finance_database`,
  `test_profile_accepts_exact_pos_product_database_and_local_health`.
- Bin: `cargo test -p erpx-platform-composition --bin erpx-server
  startup_db`, `install_db`, `product_db_key`,
  `startup_session_requires_exact_database_role_and_unprivileged_principal`,
  `install_session_uses_exact_product_role_and_rejects_privileged_owner`,
  `hyphen_boundary_cannot_reuse_canonical_product_database`,
  `ambiguous_company_encodings_never_reuse_another_companys_database`.
- WIP-only, after wiring/commit:
  `cargo test -p erpx-platform-composition --lib
  resolve_scoped_product_database_fails_closed_in_isolated_mode`.
- Re-verify role-proof line inventory at the integrated HEAD,
  refresh live #92 before any status transition, and keep
  ARCH-03.3 (cross-role table-read proof) separate. Until the
  isolated wiring passes these checks, ARCH-03.2 is not closable
  and no acceptance, release, deployment, or board-closure
  credit is claimed by this subsection.

Next action: lead to dispatch the isolated-flag wiring through
`resolve_product_pool`/`selected_product_pool`/
`selected_scoped_product_pool` (rejecting empty
`product_databases` in isolated mode), then run the exact checks
above at the integrated SHA.

### ARCH03 #92 closure evidence (1384af7665, 2026-12-27)

Appended closure record; all previous evidence and the decision
record above are preserved unchanged as dated history. The stale
pending text in that decision record — isolated wiring not yet
present, checks not run, ARCH-03.2 not closable, next action to
dispatch the wiring — is superseded by this section: the wiring
is committed at the binding SHA below and the listed checks have
run, with results recorded here. No Cargo, database, service,
test, board, or Git/GitHub mutation was invoked to record this
subsection; only read-only file reads, read-only `git show` /
`git grep` / `git diff` at the binding SHA, and SHA-256 re-reads
were used. Only this granted file was written. No secrets,
private hosts, customer data, or raw logs are included.

Binding implementation verified at
`1384af766506388f58aa8f29e8f7d9709f4a1012` (`[skip ci] Fail closed
for isolated product database bindings`, 2026-12-27 00:49:30
+0700; HEAD at recording). Against
`9f4c10303b132b30bc79a5c7b57c67914f082f51` it changes exactly
three paths (708 insertions, 83 deletions combined):

- `platform/composition/src/runtime_database.rs`
- `platform/composition/src/private_development_api.rs`
- `platform/composition/src/native_lane_mounts.rs`

Exact explicit config (private-development composition):

- Flag: per-holding `product_databases_isolated: Option<bool>`
  (`private_development_api.rs:259` at the binding SHA).
  `is_isolated()` (line 1456) returns the explicit value, or
  `!product_databases.is_empty()` when unset, so configured
  bindings imply isolated mode.
- Parse validation rejects isolated-with-empty-bindings and
  explicit-false-with-bindings with
  `SCOPED_PRODUCT_DATABASE_INVALID`, and rejects any
  `product_databases` outside Development/Test profiles.
- Resolution: `resolved_scoped_product_database` (binding SHA
  line 1607) derives `erpx_dev_<tenant>_<product>` and
  `<database>_app` — never taken from the entry — finds the
  explicit binding by product scope in `product_databases`,
  and calls `resolve_scoped_product_database(selection,
  configured.is_isolated(), tenant, product, &database, &role)`.
- `resolve_scoped_product_database` (`runtime_database.rs:552`):
  isolated mode delegates to the exact requirement (missing
  selection → `SCOPED_PRODUCT_DATABASE_REQUIRED`); non-isolated
  missing selection returns `Ok(None)` (legacy path), while a
  present selection must still match exactly.
- `require_scoped_product_database` (`runtime_database.rs:525`):
  scope must equal `configured(tenant, product, database, role)`
  and the durable identity must match exactly (database, role,
  `database_name`), else `SCOPED_PRODUCT_DATABASE_MISMATCH`.
- Explicit bindings parse only through exact loopback URLs
  (the decision-record policy: host `127.0.0.1`, port `5432`,
  exact userinfo/path, no query/fragment or encoded
  credentials). Test-profile bindings stay a separate
  `ResolvedScopedProductDatabase::Test` variant.

Signed service vs local policy (distinction unchanged; both
rules are now implemented, neither substitutes for the other):

- Signed-manifest service (`product_service.rs`): with
  `--database-manifest`, startup/install verify the live
  session (`current_database`/`current_user`, privileged
  principals rejected) via `session_isolated`; mismatch →
  `PRODUCT_API_DATABASE_IDENTITY_MISMATCH`; missing own key →
  `PRODUCT_API_PRODUCT_DATABASE_REQUIRED`, never borrowing the
  holding database; no manifest → unready with no data pool.
- Local policy above is config-time trusted resolution only:
  derived names, exact explicit bindings, isolated fail-closed.
  It has no live-session proof and must not be read as the
  signed-service live check, nor vice versa.

Hash binding (SHA-256, re-read at recording):

- `runtime_database.rs`: committed blob at the binding SHA is
  `159e09d4632736fecead047fd8c0e6bcca57f8e542f0dff0f945387737882738`,
  byte-identical to the focused-test stable snapshot.
- `product_service.rs`
  (`18faf79ab7fba493e8e19e9c13ef7e180395c2ecc265f8f58d7f6f74966b2945`)
  and `main.rs`
  (`f08c774b1430d9c5dec9fd9f36983215eed958eedcc2ebbca7b28c7195e90539`)
  are identical in the stable snapshot and at the binding SHA.
- `private_development_api.rs`: tested working-tree snapshot
  `5e4fc190933a60fc80611deebcff693d0815e2deab050a84eaf71d8941e574d4`
  vs committed blob at the binding SHA
  `95afb9011d06c665037c180b98815345f1353227c7970c09994f1b5150a9fa9a`.
  The working-tree delta over the binding SHA is only the
  test-profile system-notification registration (doc comment
  plus preregistered-company pairs); no binding-resolution
  code differs. `Cargo.lock` likewise differs by one
  unrelated `erpx-planning-server` dependency line (tested
  `2317d8dbf3273a10180a61d6f400c44be9354250ae39432e30b29c45f1681ac9`,
  committed
  `baf0bf5176157442df55252ae3decd85f6cda7e624eba88db1b979716472c897`).
  Binding code tested is binding code committed; the deltas
  are concurrent unrelated WIP, recorded here so the lead
  re-confirms hashes at integration.

Focused tests (ARCH03.1/.2, DB-free; `DATABASE_URL`,
`PGDATABASE`, `PGHOST`, `PGPORT`, `PGUSER`, `PGPASSWORD` unset,
no live database contacted; run with an exclusive
`CARGO_TARGET_DIR`, omitted here — the default target directory
reproduces the same selection):

```bash
RUSTC_WRAPPER= cargo test --offline --locked -j2 \
  -p erpx-platform-composition --features private-development-api \
  --lib -- runtime_database:: development_binding_tests \
  selected_pools scoped_product selected_product_pool \
  selected_scoped_product_pool
RUSTC_WRAPPER= cargo test --offline --locked -j2 \
  -p erpx-platform-composition --features private-development-api \
  --bin erpx-server -- startup_db install_db product_db_key \
  startup_session_requires_exact_database_role_and_unprivileged_principal \
  install_session_uses_exact_product_role_and_rejects_privileged_owner \
  hyphen_boundary_cannot_reuse_canonical_product_database \
  ambiguous_company_encodings_never_reuse_another_companys_database
```

Stable-snapshot results: lib 50 passed, 0 failed, 1 ignored
(3204 filtered out); bin 11 passed, 0 failed, 0 ignored
(89 filtered out); combined selected 61 passed, 0 failed.
Attempt-1 lib exit 101 was a transient concurrent-edit compile
failure (missing `resolve_scoped_product_database` plus two
missing `product_databases_isolated` initializers), fixed
in-window and superseded by the stable snapshot; attempt-1 bin
also passed 11/11 on the mixed snapshot. No test failed in any
run. HEAD advanced during the window; the snapshot fingerprints
above pin exactly what was tested.

Trusted isolation failure cases proven (grouped by test):

- Fail-closed isolated: `resolve_scoped_product_database_fails_closed_in_isolated_mode`;
  `require_isolated_database_fails_closed_on_missing_or_mismatch`
  and `_rejects_forged_underlying_identity`;
  `selected_pools_fail_closed_when_holding_isolated`;
  `explicit_product_databases_isolated_requires_matching_bindings`;
  `unknown_holding_fails_closed_through_selected_pools`;
  `finance_derivative_pool_aborts_when_isolated_without_finance`;
  `pms_pos_fails_closed_when_holding_isolated`.
- Exactness rejection: `require_scoped_product_database_rejects_cross_binding`;
  `scoped_product_binding_rejects_shared_fallback`;
  `scoped_product_scope_rejects_role_mismatch_and_unknown_product`,
  `_rejects_noncanonical_tenant`, `_rejects_identifier_overflow`,
  `_rejects_reassigned_identical_dsn`;
  `binding_new_rejects_configuration_username_mismatch`,
  `_rejects_leased_database`, `_rejects_non_files_product_identity`,
  `_requires_matching_durable_identity`;
  `binding_require_distinct_from_rejects_alias_collisions`,
  `_rejects_same_database`; `distinctness_rejects_truncation_collisions`;
  `durable_session_matches_rejects_forged_owner_role`;
  `durable_connect_rejects_identity_configuration_mismatch`;
  `from_exact_url_rejects_alias_collisions`,
  `_rejects_non_files_product_binding`,
  `_rejects_options_and_encoded_credentials` (canonical scheme
  accepted); `isolated_files_identity_rejects_non_files_database_binding`;
  `swapped_direct_databases_are_rejected`;
  `slotted_browser_databases_parse_and_swaps_are_rejected`;
  `scoped_product_databases_require_direct_development_bindings`
  and the POS/PMS variant.
- Signed-service bin cases: startup/install sessions require
  the exact database+role and reject privileged principals;
  `product_db_key` normalizes holding/company/product and
  rejects case/hyphen/underscore collisions; install rejects an
  unknown holding even with an explicit binding, prefers the
  explicit product database, and keeps the holding database
  only without an explicit binding (non-isolated path);
  startup requires a verified explicit product database, never
  borrows another product's database when the own key is
  missing, and hyphen-boundary / ambiguous company encodings
  never reuse another company's database.
- Positive exact selection: `scoped_product_binding_accepts_two_products`,
  `_accepts_longest_valid_identity`,
  `crm_finance_pos_pools_select_product_databases`,
  `finance_owner_write_pool_selects_finance_database`,
  `selected_product_pool_never_falls_back_when_configured`,
  `same_pool_distinguishes_shared_from_independent`, leased-slot
  binding cases, and test-profile exact POS acceptance with
  fail-closed test bindings.

Reciprocal own read, denied connect, and catalog table matrix
(disposable-probe proof; pair finance ↔ crm):

Setup inside the disposable cluster: `erpx_probe_finance_app`
owns `erpx_probe_roles_a_<token>` and `erpx_probe_crm_app`
owns `erpx_probe_roles_b_<token>` (`REVOKE CONNECT ... FROM
PUBLIC`, `GRANT CONNECT,TEMPORARY` to the own role only);
each database holds sentinel `arch03_role_sentinel(label)`
with `REVOKE ALL ... FROM PUBLIC` and `GRANT USAGE` +
`SELECT` to its own role only. The probe fix corrected the
cross-connect mapping to `cross_role=pair[index].1`,
`cross_name=names[1-index]` (previously both coordinates came
from `1-index`, i.e. each role against its own database,
mislabelled as a cross denial); `Ok(_)` still panics and
`Err` is accepted only on SQLSTATE `42501` or
`permission denied` — no check weakened, ignored, or skipped.

| Role | CONNECT a / b (catalog) | SELECT own / cross (catalog) | Live own SELECT | Live cross CONNECT |
|---|---|---|---|---|
| `erpx_probe_finance_app` | true / false | true / false | ok (`arch03-finance-sentinel`) | denied, SQLSTATE `42501` or `permission denied` (b) |
| `erpx_probe_crm_app` | false / true | true / false | ok (`arch03-crm-sentinel`) | denied, SQLSTATE `42501` or `permission denied` (a) |

Catalog rows behind the matrix: `pg_roles` count = 2, both
LOGIN and not superuser/createdb/createrole/bypassrls;
`has_database_privilege(role, db, 'CONNECT')` own=true /
cross=false in both directions;
`has_table_privilege(role, 'arch03_role_sentinel', 'SELECT')`
own=true / cross=false on each sentinel. Cross-table denial
is catalog-evidenced by `has_table_privilege`; the live cross
attempt is at CONNECT level (any success panics before table
access). Live own reads go through real app pools in both
directions. Completion prints
`PRODUCT_ROLES_RECIPROCAL products=finance,crm own=ok
cross_connect=denied cross_table=denied` unconditionally at
the end of the check.

18-family real restore (same probe run):

```bash
RUSTC_WRAPPER= cargo test --locked -j2 \
  -p erpx-platform-composition --features existing-business \
  --test product_install_postgres product_install_via_probe \
  -- --nocapture
```

Run outside sandbox, PostgreSQL 18.7 bin first on `PATH`,
`CARGO_TARGET_DIR` unset, `RUSTC_WRAPPER=` empty, all `ERPX_*`
probe variables at count 0, private socket-only disposable
cluster, no shared database or service touched. Exit 0:
`1 passed; 0 failed; 0 ignored; 1 filtered out` (inner
181.95s; elapsed 333s including 2m31s compile). HEAD moved
during the run (`9f4c10303b...` → binding SHA above); the
fingerprints below prove the fixed working-tree test source
was tested with unchanged harness and migrations. Inner
asserts `restores == products.len()` (18 selected), where
each family returns 1 only after per-family upgrade to
`2.0.0`, real rollback to `1.0.0` with negative, stale,
wrong-holding, pending, and reuse denials, and restore
integrity asserts — restored tuple equals pre-dump tuple,
selection rows, `pg_extension` list, post-restore source
tuple equals pre-dump tuple — all executed 18/18 before the
reciprocal check ran. Evidence-form limit: on success the
harness captures inner stdout, asserts exactly one
`product install probe: PASS` line and the 18-product run
line, then drops it, so per-family lines/digests and the
literal cross-connect SQLSTATE are evidenced by exit 0 plus
the in-code asserts, not by quoted log lines. Cleanup was
verified empty before and after (no disposable cluster,
socket, or fixture remnant).

Test source hash (SHA-256, probe run): test
`tests/integration/shared.runtime/rust-product-install-postgres.test.rs`
after the reciprocal fix
`c4285a37560cc55d7331bd1bd0bc0aafbfaa49ca887f28fafab6673479872d94`
(before
`cf035bd45add9b2d71990b3d22011f8c4d5ceebcc914d080e67228b01c7707dd`);
harness `scripts/testing/foundation/product_install_probe.py`
unchanged
`9ebc73186d8a2bf017502e9350a5c4d2164db5b30d3de685fa4179bcf407cbda`;
`migrations/` aggregate (565 files, sorted-hash)
`6f8cc85f731e1c2330100564fdde89a69a0a86d443a91d5619ab6b4cef190937`.
The binding commit does not include the test file: the
reciprocal function and fix are working-tree test source over
the binding SHA, to be integrated by the lead through the
serialized queue.

Ignored legacy fixture (distinct, not counted): the focused
lib run's single ignored test,
`arch03_restore_fixture_principals_reciprocal_access`, requires
`ERPX_TEST_ADMIN_URL` with `erpx_test_restore_src` /
`erpx_test_restore_dst` fixture roles by design and was not
run in the DB-free runs. It is excluded from the 61-pass
claim and is not the reciprocal proof above, which ran live
in the disposable probe cluster. The legacy fixture remains
unverified by this evidence until a DB-fixture grant runs it.

Rollback risks (carried, still blocking broader claims):

- Library rollback persists `1.0.0` while scope intentionally
  remains `2.0.0` (only a full product-install rollback writes
  scope); this asymmetry blocks any full
  rollback-consistency claim from this evidence.
- Restore `integrity_digest` covers selected catalog/data
  metadata (non-system table row counts and data hashes,
  columns, constraints, indexes, sequences) plus separate
  selection-row and `pg_extension` asserts — not full
  schema/data/ACL byte identity (see the working-tree digest
  section above). Disposable-fixture restore does not prove
  fidelity for pre-existing real product data on a clean
  target.
- Working-tree deltas over the binding SHA (test-profile
  notification hunk, one lockfile line, and the reciprocal
  test source) plus HEAD movement during both runs mean the
  lead must re-confirm the recorded hashes at integration or
  re-run the two reproducible commands above.

Credit and next action: this section records ARCH03 #92
closure evidence at lead direction — binding implementation
at `1384af7665`, 61 focused passes, reciprocal own-read /
denied-connect matrix, and 18/18 real restore. It claims no
release acceptance, deployment, migration acceptance,
CI-gate pass, or board change by itself; the binding commit
is `[skip ci]` and broad/deferred checks remain deferred.
Next: lead integrates the fingerprinted test source through
the serialized queue, re-confirms hashes, and the authorized
GitHub worker transitions #92 after remote-SHA verification.
