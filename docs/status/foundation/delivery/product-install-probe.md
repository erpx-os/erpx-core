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

## Next action

Lead to review and integrate
`scripts/testing/foundation/product_install_probe.py` via the serialized
queue; dispatch a `--nocapture` variant only if direct per-product line
evidence is required.
