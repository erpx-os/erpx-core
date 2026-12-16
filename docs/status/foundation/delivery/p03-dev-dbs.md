# P03-DEV · Development database discovery (sanitized summary)

Discovery evidence for operations-contract steps 1-2 (`docs/status/foundation/contracts/operations.md`, "ERPX development infrastructure migration"). Counts and purposes only: no tenant names, no credentials, no record data, no literal development database names. The private literal-name mapping is retained outside Git by the operator; this file is its sanitized summary.

- Date: 2026-12-16
- Tested checkout: `e901ca9bc7f24deee43b1141e4e6b13b8a7a9940`
- Method: enabled-entry-point trace in `scripts/local`, test-support harness naming, jobs runtime, and account/native profile key names (values not read); read-only catalog existence and size enumeration on the existing host development cluster. No table-data reads, no dumps, no database writes, no service changes.

## Counts by class

| Class | Count |
|---|---:|
| Required-with-state (allowlist-qualifying) | 0 |
| Recreatable by migrations + synthetic seed | 10 |
| Scratch-disposable (leased test databases) | 126 |
| Ambiguous | 0 |
| Total development-prefixed databases in catalog | 136 |
| Other non-template cluster databases, excluded unnamed (prefix rule) | 142 |

The 126 scratch-disposable databases split by naming pattern into 118 general native-test leases and 8 point-of-sale test leases. Lease sizes were not obtainable with the provision credential (separate lease ownership; connect denied), and classification does not depend on size. No beta-slot development databases exist in the catalog.

Provision-named databases total about 1197 MiB. By purpose: control write 793 MiB, control read 8 MiB; holding slot 1 write 149 MiB / read 23 MiB; slot 2 write 71 MiB / read 9 MiB; internal slot write 64 MiB / read 8 MiB; additional slot write 63 MiB / read 8 MiB. The control-write and slot-1-write sizes show accumulated activity beyond a fresh baseline; contents were not read under this grant.

## Workflow -> required database purposes

| Workflow | Required database purposes | Naming family |
|---|---|---|
| Host development gateway | Control pair + 4 holding slots, write and read (10) | Provision-named development |
| Native private API (host) | Control write + 4 holding slots, write and read (9; no control-read reference) | Provision-named development |
| Jobs runtime (host supervisor + native jobs) | Same 10 purposes via jobs-role manifest | Provision-named development |
| Development migrations | Same 10 purposes via migration-role manifest | Provision-named development |
| Provisioning (`--development`, development prefix) | Creates the same 10 purposes; one-slot addition helper exists for the additional slot | Provision-named development |
| Contributor container profile (destination) | Fresh provision of control pair + slots 1, internal slot (8), renamed to per-workspace native leases; additional slot absent (gap, see Risks) | Provision-named, then leased native-test pattern |
| TypeScript test harness | Disposable per-run suite databases + schema templates (8 slot patterns) | Test prefix, not development prefix; excluded |
| Rust native/POS integration tests | Newly created leased databases, dropped by owning fixture after use | Leased native-test pattern; scratch |
| Browser simulation / engineering cohort | Disposable per-run cohort databases cloned from owned templates | Browser-test prefix, not development prefix; excluded |
| Seed and fixture tools | Same purposes as gateway/jobs of the active profile | Provision-named or leased, by profile |

Account/native profile configuration keys select transports and routing only; database reachability resolves through the gateway manifest and native private-API document above. No additional literal databases were evidenced by those keys.

## Proposed allowlist (lead approval)

**Empty: 0 databases. Zero dumps.**

Qualification requires an active workflow to need existing state that migrations and synthetic seeds cannot provide. No database met that test on current evidence: every provision-named purpose has a from-empty recreation path (provision + migrate + seed), which is the contributor bootstrap's designed path, and every leased database is a disposable test fixture.

| Purpose | Why excluded | Synthetic alternative |
|---|---|---|
| Control write | Recreatable; account/identity state re-seedable | Control migration track (44 files) + local/identity seed steps; operator account via bootstrap-admin path |
| Control read | Recreatable; no native-API reference | Control-read migration track (2 files) on fresh empty database; projections rebuilt by jobs |
| Slot 1 write | Recreatable | Holding-write track (419 files) + local/commerce/staff seed steps + finance/pos contributor demos |
| Slot 1 read | Recreatable | Holding-read track (3 files); seed read path + projection rebuild |
| Slot 2 write | Recreatable | Holding-write track (419 files) + local/commerce/staff seed steps |
| Slot 2 read | Recreatable | Holding-read track (3 files); projection rebuild |
| Internal slot write | Recreatable | holding-write track (419 files) + provisioning binding insert + bootstrap-admin path |
| Internal slot read | Recreatable | Holding-read track (3 files); projection rebuild |
| Additional slot write | Recreatable, conditional | Holding-write track (419 files) + one-slot provisioning helper + normal onboarding grants + native additional-slot seed (requires pre-provisioned grants) |
| Additional slot read | Recreatable, conditional | Holding-read track (3 files); projection rebuild |
| Leased native-test databases (118) | Disposable test fixtures | Recreated per test run by owning fixtures; nothing to transfer |
| Leased POS-test databases (8) | Disposable test fixtures | Recreated per test run by owning fixtures; nothing to transfer |

Conditional note for the lead/operator (not evidenced-required): accumulated manual development records beyond the synthetic baseline cannot be inventoried under a catalog-only grant, concentrated in control write and slot-1 write by size. Discarding the source is acceptable only if the operator accepts a fresh start, or amends the allowlist with that assertion as evidence (per-database logical transfer only; read purposes last).

## Risks and lead decisions

- Fresh-start cutover loses manual records beyond synthetic seeds; retain the source untouched until the lead records acceptance or an amended allowlist (rollback readiness).
- Destination gap: the contributor bootstrap covers 8 purposes (control pair + slots 1, 2, internal) while the host active set has 10 (adds the additional slot, referenced by the native private-API document). Lead decision: provision the additional slot in the destination (helper + onboarding + native seed) or explicitly defer that workflow.
- Seed coverage is not uniform: the local seed step covers control and customer slots 1-2; the internal slot relies on provisioning binding plus bootstrap-admin; several contributor demo steps are disabled by default in the bootstrap and must be explicitly enabled if wanted.
- Recreated-empty read purposes depend on jobs/projection rebuild before read-dependent validation.
- Abandoned leased test databases accumulate on the shared cluster; any cleanup is a separate authorized step under each fixture's exact lease check, never part of migration transfer.

## Next step (lead)

Record the allowlist decision in the P03 checklist/register, retaining the source for rollback. With an empty allowlist there is no dump step; proceed to isolated destination provisioning: provision (development prefix, beta off) + migrations + seed steps (local, identity, commerce, staff, contributor finance/pos), plus the additional slot only if the lead so decides. Expected result: bootstrap-complete on fresh destination databases with the host source untouched.

## Destination provisioning assessment

PREP analysis for operations steps 3-4 (`docs/status/foundation/contracts/operations.md`, "ERPX development infrastructure migration" steps 3-4), carrying over the empty allowlist above: zero dumps, fresh destination only. Sources read in the Foundation workspace container (`DOCKER_CONTEXT=colima-erpx-foundation`, `ERPX_FOUNDATION_KEY=erpx-3595247530-arm64`): `scripts/local/dev-container-bootstrap.ts`, `scripts/local/dev-container-native.ts`, `scripts/local/dev-container-native-start.ts`, `scripts/local/provision.ts`, `scripts/local/migrate-development.ts`, `.devcontainer/foundation/compose.yaml`, `.devcontainer/compose.yaml`, plus the two files the demo devcontainer wiring actually composes (`ops/containers/development-services.compose.yaml`, `scripts/local/dev-container` + `dev-container-services-lib.sh`). No service was started and no database was contacted for this section.

### 1. What `dev-container-bootstrap.ts` actually provisions

Guards first. The script only runs as root on Linux inside a container (`/.dockerenv`, cwd `/workspace/erpx`, `.git` a directory) with `ERPX_DEV_WORKSPACE_KEY` matching `^[a-z0-9]+(?:-[a-z0-9]+)*$`, no `.env*` files in the root except `.env.example`, no other `ERPX_*` environment and no `DATABASE_URL`/`BETTER_AUTH_SECRET`, pinned Bun `1.4.3` and Node `v26.11.1`, a lease file `/run/erpx-secrets/workspace-key` whose content equals the key at mode `0600`, and an atomic lock directory `/run/erpx-contributor-bootstrap.lock` held until exit (a stale lock blocks re-runs). It then runs `bun --no-env-file install --frozen-lockfile` with a clean environment.

Effective purpose set: 8 bindings. Both the re-run validator in the bootstrap (`bindings = ['CONTROL_DB','CONTROL_READ_DB', H001/H002/H003 write+read]`) and `prepareNativeLeases` in `dev-container-native.ts` hard-require exactly these 8 manifest entries. Before the native lease rename the databases are `erpx_dev_control`, `erpx_dev_control_read`, `erpx_dev_h001_write`, `erpx_dev_h001_read`, `erpx_dev_h002_write`, `erpx_dev_h002_read`, `erpx_dev_h003_write` (internal slot), `erpx_dev_h003_read`. After `prepareNativeLeases`, each is renamed to a disposable lease name `erpx_dev_rust_<32 hex token>` (comment `erpx-rust-test:<token>`, owner transferred to `erpx_test_admin`, migration role keeps `CONNECT`), and all three manifests are rewritten to the leased names. The `h004` discrepancy is section 3 below.

Roles per purpose database (from `provision()` in `scripts/local/provision.ts`): three `LOGIN NOCREATEDB NOCREATEROLE` roles named `<database>_app`, `<database>_jobs`, `<database>_migration`, each with a generated 64-hex password; the migration role owns the database and the `public` schema, `PUBLIC` is revoked, and only migration/app/jobs/admin get `CONNECT`. That is 24 purpose roles for the effective 8 databases (30 for the literal 10 `provision()` emits — see section 3). Migrations run twice on a fresh bootstrap: once inside `provision()` as each migration role creates its database (`CREATE DATABASE ... TEMPLATE template0 ENCODING 'UTF8'`), and again via `scripts/local/migrate-development.ts`, which is the idempotent pass that also re-asserts grants (app role `SELECT`-only on read databases, CRUD on write databases; jobs CRUD everywhere; both revoked on `erpx_migrations`) and prints a per-binding JSON report with `receiptCount` and `remaining`. Track file counts in this checkout: `control` 44, `control-read` 2, `holding-write` 419, `holding-read` 3. So a clean fresh 8-purpose destination receipts 44 + 2 + 3x(419 + 3) = 1312 applied migrations across 8 databases; the literal 10-purpose provision would receipt 1734.

Seeds on the fresh (`seed-pending`) path, via `scripts/local/dev-container-seed.ts`: `local`, `identity`, `commerce`, `staff`, then unconditionally `contributor-finance` and `contributor-pos`. Disabled in the bootstrap source (commented out): `contributor-work-routines`, `contributor-assets`, `contributor-assets-preventive`, `contributor-people-payroll`, `contributor-people`, `contributor-service`, and `verify`. On a re-run with phase `complete`, the four base seeds are skipped; `migrate-development` and the two contributor demos still run.

Config outputs under `.runtime/local/config` (directory `0700`, files `0600`): `provisioning.json` (role-to-password map), `databases.json` (app URLs), `databases-jobs.json`, `databases-migrations.json` (each `{version:1, databases:{binding:url}, slots:[...]}` with URLs pinned to host `127.0.0.1`, port `5432`), `bootstrap-auth-secret` (fresh 64-hex `BETTER_AUTH_SECRET` source), `bootstrap-phase.json` (`{key, sourceId, phase: seed-pending|complete}`), `native-leases.json` (8 lease entries with tokens), `private-api.json` and `worker.json` (identical native documents from `writeNativeConfiguration`: listen `127.0.0.1:44817`, holdings `h001` acme / `h002` northstar / `h003` erpx-internal only, companies bound to `h001`/`h003`, synthetic account security keys derived from the workspace key), and `dev-container-credentials.json`. Also: `.git/erpx-container-source-id` (64-hex source identity), and per-slot file-store directories `.runtime/local/files/<holding-id>/`. Terminal marker on success: `BOOTSTRAP_COMPLETE: isolated transitional development data; application and HTTPS unverified`.

### 2. Runtime services the bootstrap assumes, and whether the Foundation compose can supply them

Assumed, all inside the workspace network namespace at loopback:

- PostgreSQL at `127.0.0.1:5432` with superuser login `postgres` / database `postgres` (identity-checked), password read from `/run/erpx-secrets/postgres` (64 hex). Every manifest URL and every native lease URL hardcodes `127.0.0.1:5432`; a service-DNS hostname (e.g. `postgres:5432`) fails validation in both the bootstrap re-run check and `prepareNativeLeases`.
- Role `erpx_test_admin` (`LOGIN CREATEDB`, not superuser, not `CREATEROLE`) authenticated from `/run/erpx-secrets/test-admin`; `prepareNativeLeases` becomes owner through it. The PostgreSQL image entrypoint does not create this role — `services_up` in `scripts/local/dev-container-services-lib.sh` creates it with an imperative `psql` step after readiness.
- A secrets volume mounted read-only at `/run/erpx-secrets` holding `workspace-key`, `postgres`, `test-admin` (and derived `test-admin-url`), all disposable per-workspace values.
- For the follow-on native start only (`dev-container-native-start.ts`): a ClamAV scanner socket at `/run/erpx-scanner/clamd.sock` with definitions under `/run/erpx-clamav-definitions` no older than 24h, plus `heif-convert`/`pdftoppm` binaries and the demo toolchain image. Bootstrap itself does not need the scanner.

The Foundation compose cannot supply any of this today. `.devcontainer/foundation/compose.yaml` defines exactly one service, `workspace`, in project `erpx-foundation-${ERPX_FOUNDATION_KEY}`, with the host checkout bind-mounted at `/workspace/erpx`, Cargo/sccache volumes, and no PostgreSQL service, no secrets mount, no ports, and no network section. It sets `ERPX_FOUNDATION_KEY`, not `ERPX_DEV_WORKSPACE_KEY`, so the bootstrap guards reject it (`EXTERNAL_RUNTIME_ENVIRONMENT_FORBIDDEN`, then lease/secret absence). The compose that can supply the pattern is the demo contributor wiring: `scripts/local/dev-container` composes `ops/containers/development-services.compose.yaml` with `.devcontainer/compose.yaml` under project `erpx-dev-${ERPX_DEV_WORKSPACE_KEY}`, where `postgres` is the digest-pinned `postgres:18.6-trixie@sha256:979bccfd...` sharing the workspace network namespace (`network_mode: service:workspace`, hence loopback `5432` with no published port), scanner and mailbox share the same namespace, `https` publishes only `127.0.0.1:3443`, and the secrets volume is external and pre-created by `services_up`. Note the wrapper hardcodes the `erpx-opensource-dev` Colima socket and unsets `DOCKER_CONTEXT`, so it cannot drive a destination on the `colima-erpx-foundation` context as-is; the lead must run `docker-compose` directly.

### 3. The slot-4 gap, precisely

Host active set: 10 purposes — control pair plus four holding slots write+read (`h001`, `h002`, internal `h003`, additional `h004`). Effective contributor destination set: 8 purposes — control pair plus `h001`, `h002`, `h003`; `h004` (slug `ezze`, Ezze Sushi, company `ezze-co`) is absent.

A literal-code discrepancy the lead must resolve before any validation run: `provision({beta:false})` in `scripts/local/provision.ts` actually emits 10 databases, including `erpx_dev_h004_write`/`erpx_dev_h004_read`, their 6 roles, manifest entries, `.runtime/local/files/h004/`, and the `holding_bindings` row for `ezze`. The bootstrap fresh path calls exactly that. But the downstream validators hard-require 8: `prepareNativeLeases` throws `NATIVE_SOURCE_MANIFEST_INVALID` when a manifest holds 10 entries, and the bootstrap re-run validator throws `INVALID_PERSISTED_MANIFEST` for the same reason; `writeNativeConfiguration` only emits holdings `h001`–`h003`. So as coded today, a fresh contributor bootstrap provisions `h004`, migrates and seeds, then fails late at the native-lease step (after renaming the 8 leased databases, before marking leases complete). "Bootstrap provisions 8" is therefore the validated/effective set, not what `provision()` alone emits. One of two fixes is therefore a prerequisite for any validation run: exclude `h004` from the bootstrap's fresh provision (option A), or increase the lease/validator binding lists to include `H004_DB`/`H004_READ_DB` and widen the `h00[1-3]` regexes to `h00[1-4]` (option B).

Workflows that need slot 4 (`h004`/ezze) and would be absent or broken on an 8-purpose destination:

- Host native private API (`platform/composition/src/private_development_api.rs`): the `h004` registration (`ezze` slug, `ezze-co` company, `https://ezze-dev.jesadakorn.com` origin) and the `ERPX_POS_STRIPE_*` H004/Ezze realm. Database names `erpx_dev_h004_write`/`erpx_dev_h004_read` are allowlisted in `platform/composition/src/main.rs` and `private_development_api.rs`. Against 8-binding contributor manifests these resolve to a missing binding (`NATIVE_BINDING_REQUIRED` in the native lease/config path).
- Host gateway, jobs runtime, and development migrations on the host-shaped 10-purpose manifests: `migrate-development.ts` iterates whatever bindings the migration manifest carries, so an 8-entry destination migrates cleanly but silently omits the ezze holding; `holding_bindings` would have no `ezze` row.
- Executive Ezze demo routes (`ezze-demo` access/metrics/documents in `platform/composition/src/executive_reads.rs`): host/slug-gated Ezze surfaces with no `h004` holding or company binding to resolve against in the destination.

Options:

- A. Defer slot 4 (recommended for step-3 validation). Destination validates the 8-purpose contributor shape that all existing validators already expect; ezze workflows are recorded as explicitly omitted dependencies. Precondition: make the fresh path emit 8 — parameterize the slot list in `provision()` for the bootstrap call (or otherwise exclude `h004`) so the late lease failure cannot occur. This is the smallest change and matches the empty-allowlist scope.
- B. Extend the destination to 10. Add `H004_DB`/`H004_READ_DB` to the binding lists and regexes in `dev-container-bootstrap.ts` and `dev-container-native.ts`, add the `h004` ezze holding/companies to `writeNativeConfiguration`, and seed slot 4 (the `provisionHolding` helper in `provision.ts` — CLI `--development --holding=h004` — already creates the two databases, 6 roles, both migration tracks, manifest/slot updates, the `holding_bindings` row, and the files directory, but only helps after the validators accept 10). Larger, shared-contract change touching bootstrap and native config.
- C. Provision `h004` databases but keep manifests at 8 (orphaned databases). Rejected: invisible state, breaks the next bootstrap re-run if ever wired in, and validates nothing.

Recommendation: A for the step-3 destination, with B recorded as the follow-up if ezze parity is wanted. Under either option the provision/validator inconsistency above must be fixed first; it is a code decision for the lead, not something provisioning commands can work around.

Lead decision (2026-12-17): option A adopted. Slot 4 (`h004`/ezze) is deferred from the destination; the bootstrap fresh path must emit exactly the 8 validated purposes. Option B is recorded as the follow-up if ezze parity is wanted.

### 4. Minimal destination design proposal (operations step 3)

Dedicated project and overlay, reusing the proven demo service definitions under fresh names — never the Foundation workspace project (`erpx-foundation-erpx-3595247530-arm64`), never the running demo workspace.

- Destination key: `ERPX_DEV_WORKSPACE_KEY=erpx-3595247530-arm64-dest` (distinct from the Foundation key and from any demo key, so no volume-name collision).
- Compose project (via `-p`): `erpx-devdest-erpx-3595247530-arm64-dest`.
- Overlay file for the lead to add: `ops/containers/development-destination.compose.yaml` (service-only style of `development-services.compose.yaml`, standalone — no dependency on the demo `compose.yaml`, hence no `https` service and no `3443` port).
- Services:
  - `workspace`: image `erpx-opensource-dev-toolchain-files-lcms2191:local` (the image the bootstrap pins were written for: Bun 1.4.3, Node v26.11.1, `pg`, scanner/file tooling; the Foundation Rust image is not a substitute without verifying those pins), `working_dir: /workspace/erpx`, `init: true`, `command: ["sleep","infinity"]`, environment only `ERPX_DEV_WORKSPACE_KEY`. Volumes: independent source copy at `/workspace/erpx` (named volume populated by clone — see step 5; never the host checkout bind mount, because the bootstrap writes `.git/erpx-container-source-id` and `.runtime/local/config` into the tree), secrets read-only at `/run/erpx-secrets`, plus named `node-modules`/Cargo volumes following the demo pattern. No `ports:`.
  - `postgres`: image `postgres:18.6-trixie@sha256:979bccfde35445db618c65107d27d08c6c21339d8dc3ad4c830c6633947be0e4` (the existing pin), `network_mode: service:workspace` (shares the workspace loopback, so `127.0.0.1:5432` resolves with no published port), environment `POSTGRES_USER=postgres`, `POSTGRES_DB=postgres`, `POSTGRES_PASSWORD_FILE=/run/erpx-secrets/postgres`, volumes: destination postgres data at `/var/lib/postgresql`, secrets read-only. Healthcheck: `pg_isready -h 127.0.0.1 -U postgres -d postgres`.
  - `scanner`: only when native-start validation is in scope (demand-driven): `clamav/clamav:1.5.4-debian13-slim@sha256:cce3e1a43ae2bb40e11335c52c0e1e98273b12fa3d587e617f63a6907cc4b70b`, `network_mode: service:workspace`, socket/definitions volumes per `development-services.compose.yaml`. Omit for database-only validation.
  - `mailbox`, `https`: omit. Bootstrap needs neither; adding `https` later means `127.0.0.1:3443:3443` loopback-only after a port-free check, per the demo pattern.
- Networks: no custom network and no published ports — `service:workspace` sharing is the private networking. Deviation to record: operations step 3 says "Use service DNS"; a DNS-named PostgreSQL (`postgres:5432`) would fail the bootstrap's hardcoded `127.0.0.1:5432` manifest validation, so the shared-loopback pattern is the minimal no-code-change reading. DNS addressing requires validator changes (section 2).
- Volumes (explicit `name:`, all prefixed `erpx-devdest-erpx-3595247530-arm64-dest`): `-postgres` (data), `-source` (independent clone), `-native-files`, `-node-modules`, `-rust1.99.1-target`, `-rust1.99.1-registry`, `-rust1.99.1-git`, `-bun1.4.3-cache`; secrets is external: `erpx-devdest-erpx-3595247530-arm64-dest_secrets` (underscore suffix, mirroring the demo external-volume convention), created before `up` (section 5). Scanner volumes only with the scanner service: `-scanner-socket`, `-scanner-definitions`.
- Least-privilege role mapping mirroring provision purposes: `postgres` superuser exists only for bootstrap/admin identity and `CREATE DATABASE`; `erpx_test_admin` (`LOGIN CREATEDB`, no superuser/createrole) is created by the lead sequence and owns the leased databases after rename; per purpose database exactly the three `provision()` roles (`_migration` owns DDL/schema, `_app` CRUD on write purposes and `SELECT`-only on read purposes, `_jobs` CRUD everywhere; all `NOCREATEDB NOCREATEROLE`, `PUBLIC` revoked, `erpx_migrations` revoked from app/jobs). Disposable test leases are the renamed `erpx_dev_rust_<token>` databases owned by `erpx_test_admin` with lease comments in `native-leases.json`; per-run test databases are created/dropped by their owning fixtures via `CREATEDB` and are never pre-provisioned or carried over.
- Outbound side effects disabled: no host ports, no `https`, no mailbox, clean container environment (the in-container wrapper runs the bootstrap under `env -i` with only the key), no jobs or native workers during provisioning (bootstrap only migrates and seeds), scanner omitted unless needed (its definition updates are the only outbound traffic in the demo set). No `.env*` files in the workspace root (bootstrap guard).

### 5. Exact lead validation sequence (fresh destination, zero dumps) and rollback

Precondition: the lead records the slot-4 decision (section 3, option A recommended) and lands the matching provision/validator fix. No dumps at any step; the host cluster and host checkout are never written.

1. Preflight (read-only): confirm the destination project and its volumes are absent, and disk headroom meets the `services_up` guard (at least 65011712 KiB free). With `DOCKER_CONTEXT=colima-erpx-foundation` and `ERPX_FOUNDATION_KEY=erpx-3595247530-arm64` exported, `docker-compose -p erpx-devdest-erpx-3595247530-arm64-dest -f ops/containers/development-destination.compose.yaml ps` must show no services and `docker volume inspect erpx-devdest-erpx-3595247530-arm64-dest-postgres` must fail. Expected: clean absence.
2. Create the secrets lease (mirrors `services_up`, values never printed): `docker volume create erpx-devdest-erpx-3595247530-arm64-dest_secrets`, then one `--network=none` run of the toolchain image writing `workspace-key`, `postgres`, `test-admin`, `test-admin-url` at mode `0600` into that volume. Expected: volume exists; a read-only re-check confirms the three files are non-empty and `workspace-key` matches the destination key.
3. Start only the destination pair: `ERPX_DEV_WORKSPACE_KEY=erpx-3595247530-arm64-dest docker-compose -p erpx-devdest-erpx-3595247530-arm64-dest -f ops/containers/development-destination.compose.yaml up -d workspace postgres`. Expected: both containers running; nothing published on the host.
4. Wait for readiness and create `erpx_test_admin`: poll `exec -T postgres pg_isready -h 127.0.0.1 -U postgres -d postgres` until it prints `127.0.0.1:5432 - accepting connections` (bounded, mirroring the 60-try `POSTGRES_NOT_READY` guard), then run the `services_up` SQL verbatim (password passed as a `psql` variable from `/run/erpx-secrets/test-admin`, never as an argument or printed): create-if-absent `erpx_test_admin LOGIN CREATEDB`, verify `rolcanlogin AND rolcreatedb AND NOT rolsuper AND NOT rolcreaterole` is `t`, and verify a login as `erpx_test_admin` returns `erpx_test_admin`.
5. Populate the independent source copy if the workspace volume is empty (wrapper `populate` pattern): credential-free HTTPS `clone --no-checkout` plus detached checkout of the recorded ref into `/workspace/erpx`, with the `.erpx-source-copy-incomplete` marker present during the copy and removed after. Expected: `/workspace/erpx/.git` is a directory and no marker file remains. Skip if the volume was pre-populated.
6. Provision and seed: `docker-compose -p erpx-devdest-erpx-3595247530-arm64-dest -f ops/containers/development-destination.compose.yaml exec -T workspace scripts/local/dev-container bootstrap`. Expected markers, in order: frozen install succeeds; `migrate-development` JSON reports every binding with `remaining: []` and receipt counts `control` 44, `control-read` 2, `holding-write` 419, `holding-read` 3 (8-purpose destination); base seeds `local`, `identity`, `commerce`, `staff` and demos `contributor-finance`, `contributor-pos` exit 0; final line `BOOTSTRAP_COMPLETE: isolated transitional development data; application and HTTPS unverified`. Failure token to watch for under option A without the precondition fix: `NATIVE_SOURCE_MANIFEST_INVALID` at the lease step (section 3).
7. Verify artifacts (read-only, inside `workspace`): `.runtime/local/config` holds `provisioning.json`, `databases.json`, `databases-jobs.json`, `databases-migrations.json`, `bootstrap-auth-secret`, `bootstrap-phase.json` (`phase: complete`), `native-leases.json` (`complete: true`, 8 entries), `private-api.json`, `worker.json`, `dev-container-credentials.json`, all mode `0600`; manifest pathnames equal the `erpx_dev_rust_*` lease names with host `127.0.0.1:5432`; the destination cluster holds exactly 8 purpose databases (all leased names) and 26 login roles (superuser + `erpx_test_admin` + 24 purpose roles), with no `h004` objects under option A. Then re-run step 6 once: expected `applied: []` everywhere, base seeds skipped, `BOOTSTRAP_COMPLETE` again — this exercises the persisted-manifest path.
8. Optional, only if native validation is in scope: add the scanner service from section 4, bring it up, then `exec -T workspace scripts/local/dev-container start`. Expected: `NATIVE_CONTRIBUTOR_LIVE: API liveness and worker process observed; capability readiness requires owner command/projection checks` and HTTP 200 from loopback `127.0.0.1:44817/api/health` inside the workspace namespace. Skip for database-only validation.
9. Rollback (destination only): `docker-compose -p erpx-devdest-erpx-3595247530-arm64-dest -f ops/containers/development-destination.compose.yaml down`, then — only after confirming each volume's compose project label is the destination project — remove the destination volumes (`-postgres`, `_secrets`, `-source`, `-native-files`, `-node-modules`, `-rust1.99.1-target`, `-rust1.99.1-registry`, `-rust1.99.1-git`, `-bun1.4.3-cache`, plus scanner volumes if created). Never touch the Foundation project volumes, the demo project volumes, the host PostgreSQL cluster, or the host checkout. Retain the destination postgres + secrets volumes untouched until the lead records acceptance or executes this rollback; the host source remains the rollback path throughout, since zero dumps were taken.

Residual risks for the lead: the section-3 provision/validator inconsistency blocks a clean fresh run until fixed; `erpx_test_admin` creation lives outside Compose (imperative step 4, or an init script that only runs on an empty data directory — the sequence above mirrors the proven `services_up` path); read-purpose databases stay empty until jobs/projection rebuild (a native start, step 8); seed coverage is not uniform (internal slot has no `local` seed — binding plus bootstrap-admin path; six contributor demos and `verify` are disabled by default); and fresh-start cutover discards manual development records beyond synthetic seeds, concentrated in control-write and slot-1-write on the host by size — acceptable only under the recorded empty-allowlist decision, with the source retained until then.



### 6. Outcome (2026-12-17, v2.3 lead): destination validated, zero dumps

The exact sequence in section 5 ran against a fresh destination (project
`erpx-devdest-erpx-3595247530-arm64-dest`, key suffix `-dest`, slot 4 deferred
per option A). Result: `BOOTSTRAP_COMPLETE` twice — first on the fresh path,
then idempotently on the leased state.

Proven artifacts (sanitized, no credential values):

- `bootstrap-phase.json`: `phase: complete` for the destination key.
- `native-leases.json`: 8 entries — `CONTROL_DB`, `CONTROL_READ_DB`,
  `H001_DB`, `H001_READ_DB`, `H002_DB`, `H002_READ_DB`, `H003_DB`,
  `H003_READ_DB`, each renamed to its `erpx_dev_rust_<token>` database.
- Per-holding read separation by direct row counts on `projection_receipts`:
  h001-read holds 144 rows, all `seed-event-h001-*` (0 h002, 0 h003);
  h002-read holds 72 rows, all `seed-event-h002-*`; h003-read holds 0 rows
  (`seed-local` covers h001/h002 only). No cross-holding rows.
- Temp PDA loopback port 44817 free after bootstrap; host cluster, host
  checkout, staging and production untouched throughout.

Bootstrap defects found and fixed on this path (all `[skip ci]`, lead commits):
`--conditions=react-server` for seed/migrate children; control-plane config
allowlisted into the child env; synthesized legal runtime config plus
`legal-document-worker` dispatch build; lean build profile (`-j1`, no debuginfo,
no incremental) after OOM at 5 GiB and 10 GiB; temporary pre-lease PDA for seed
owner-writes with per-holding `ERPX_SEED_HOLDING` (`seed-local` filter);
`financeJournalReads`/`operationsCompanies` in the temp PDA config; portless
PDA authorities (the contributor `:3443` profile conflicts with origin
validation in finance/review-count mounts); commercial owner-read, organization
owner-write and commercial wave2 transports pointed at the temp PDA; migrate
step retry (host control-plane planner stalls intermittently under load);
leased-mode `projectionDatabase` omitted (lease tokens must be globally
distinct; the field is optional and the leased re-run path does not re-seed
`local`). The destination workspace is a named-volume source copy: bootstrap
file changes must be synced into the volume before a re-run takes effect.

Not proven: native app startup inside the destination (section 5 step 8,
optional scanner/native-start validation). Development traffic cutover is not
performed; the destination remains validated data with the host source retained
as the rollback path.
