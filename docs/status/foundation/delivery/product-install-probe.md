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
