# P08-UPGRADE · Isolated install, N/N−1 upgrade, restore, and data-verification rehearsal guide

Status: **guide only — no rehearsal has been run and no cell passes.** Task `P08-UPGRADE` ("Rehearse install, upgrade to N and N−1, restore, and data verification") in [queue.json](../queue.json) is `planned`. This file is the executable procedure for a future authorized rehearsal lane; it invents no acceptance. Every named command was verified statically against the tree at the base below (section 9); no build, service, database, or network action was performed while writing it. The readiness grain, five sub-results, CSV spec, and approval rules are owned by [p08-matrix.md](p08-matrix.md) sections 1–2 and are not redefined here. Development readiness never implies release approval ([GOAL.md](../../../../GOAL.md) P08 row).

Base HEAD when written: `70f30863dc4801a700a0d11fe44b29b7dacb2876`, branch `codex/erpx-dioxus-foundation`. Queue at that SHA: 141 tasks — 43 `done`, 82 `review`, 4 `in_progress`, 10 `planned`, 1 `blocked` (`P03-QUALITY`), 1 `waived`. All 216 matrix cells (18 products × N/N−1 × macOS/Linux/WSL2 × standalone/Shell) are `unrun` or `blocked`; approval is `not-submitted` for every product. A rehearsal lane replaces `<CANDIDATE_SHA>` with the full 40-character SHA it actually ran on and re-checks every precondition in section 2 before step 1.

## 1. What a rehearsal must prove, and what already exists

One cell passes only when all five sub-results pass on the same candidate SHA, each with its own evidence link ([p08-matrix.md](p08-matrix.md) section 1.2): install, upgrade, restore, data verification, denial probes. This guide rehearses the catalog/data mechanisms those sub-results stand on. Three planes exist today; keep them separate and never let evidence from one plane stand in for another:

| Plane | Mechanism that exists in code | What executing it proves | What it does not prove |
| --- | --- | --- | --- |
| Catalog package plane | `Registry` in [platform/catalog/](../../../../platform/catalog/src/registry.rs): `install` stages only, `enable` re-checks trust/API/dependencies/permissions then switches the active version, `rollback` re-verifies and restores the previous version, `uninstall` requires an explicit keep-data choice, `open` enforces permission and Company. Conformance tests in [platform/catalog/tests/](../../../../platform/catalog/tests/) cover install/enable/rollback/replay/denial. | Signed-package staging, activation gating, N/N−1 range enforcement, interrupted-upgrade retention, rollback, denial-before-activation. | Opening a catalog-installed product from the running Shell; live trust keys supplied to a running host (both unproven, [app.md](../contracts/app.md) Limitations). |
| Verify plane | `POST /api/v1/catalog/verify` in [platform/composition/src/catalog_verify.rs:19](../../../../platform/composition/src/catalog_verify.rs): default `router()` deny-all, verdicts only via authenticated `router_for_holdings` ([catalog_verify.rs:303](../../../../platform/composition/src/catalog_verify.rs)) mounted in the private-development composition at [private_development_api.rs:21861](../../../../platform/composition/src/private_development_api.rs). | Signature/digest verdicts over HTTP against a trust snapshot, authenticated Holding session required first (section 6.1); fail-closed `503` codes when trust config is unavailable, invalid, or stale. | Activation, menus, or Shell launch. A `valid` verdict is not an install. Anonymous calls prove only the legacy denial, never a verdict. |
| Data plane | Server PostgreSQL migrations with checksums ([migrations.rs:151](../../../../platform/runtime/server/src/adapters/postgres/migrations.rs)); backup/restore contract in [operations.md](../contracts/operations.md) "Recovery from a failed upgrade" and steps 3–5 of the infrastructure-migration procedure. | Schema-plus-files backup taken before upgrade, restore into a new empty destination, read-only verification before writes resume. | Catalog `enable` does **not** run product data migrations: the manifest carries migration id and reversibility only ([manifest.rs:149](../../../../platform/catalog/src/manifest.rs)), and enable stages and switches versions ([app.md](../contracts/app.md) Limitations). Any executed-migration claim needs its own server-side evidence. |

Version arithmetic is fixed by code, not by this guide. Current N is assumed 3 and every manifest must state its supported range ([app.md](../contracts/app.md) "Compatibility Rules for N and N−1"). `supported(host, major)` accepts only `major == host` or `major == host − 1` ([registry.rs:51](../../../../platform/catalog/src/registry.rs)); `compatible(host, consumer, provider)` additionally requires equal majors, or an N−1 consumer against an N provider retaining its original semantics ([registry.rs:55](../../../../platform/catalog/src/registry.rs)). Consequences the rehearsal must demonstrate, never assume: N−2 (major 1 at host 3) and N+1 (major 4) are rejected even when correctly signed; an N consumer against an N−1 provider is rejected before enabling.

No operator CLI for catalog install/enable exists in the tree. The executable harness for the catalog plane is therefore the committed conformance test suite run with the exact filters in section 4, plus HTTP probes against the verify plane in section 6. Do not invent a CLI name in evidence; cite the cargo test filter or HTTP request actually sent.

## 2. Preflight: stop signs before touching anything

Run preflight inside the Foundation workspace service. Discover the service container through Compose; never hardcode a host-specific container name (the defect recorded for the earlier draft in the P08 review lane). All repository operations in this guide use:

```sh
export ERPX_FOUNDATION_KEY="erpx-$(pwd -P | cksum | cut -d' ' -f1)-$(uname -m)"
docker compose -f .devcontainer/foundation/compose.yaml exec -T workspace sh -c '<command>'
```

The Compose project name and the required `ERPX_FOUNDATION_KEY` come from [.devcontainer/foundation/compose.yaml](../../../../.devcontainer/foundation/compose.yaml); the `workspace` service mounts the checkout at `/workspace/erpx`. Pinned toolchain: `rust-channel 1.99.1` in [rust-toolchain.toml:2](../../../../rust-toolchain.toml); record `rustc --version` and `cargo --version` outputs in the evidence header.

Preflight commands (read-only; all must succeed before section 3):

```sh
git rev-parse HEAD
git branch --show-current
git status --short
cat rust-toolchain.toml
```

Stop conditions:

- `git status --short` shows uncommitted changes in the files under rehearsal. A rehearsal binds evidence to one candidate SHA; a dirty tree is not a candidate. Record the status output and stop. In particular, `platform/catalog/tests/external_product.rs` has carried uncommitted P03-CAT work during the foundation wave; never rehearse a filter whose test file is modified in the working tree.
- Queue state contradicts section 1 (recompute with the python3 one-liner in section 9). If `P08-UPGRADE` is no longer `planned`, the lead has claimed the lane; confirm the claim covers this cell before proceeding.
- Any required blocker for the chosen cell is still open (section 8). Record the cell `blocked` with blocker task IDs per [p08-matrix.md](p08-matrix.md) section 1.4; do not downgrade the blocker to a footnote and proceed.

Port discipline: never use ports `3000`, `3001`, or `8080` (reserved for other projects, [operations.md](../contracts/operations.md) "Machine matrix"). The shared development gateway uses `3100`; owned app processes may use `3200`–`3299` only. Check the intended port is free before starting anything, reuse a healthy ERPX process when one already serves it, and never start a duplicate gateway.

## 3. Isolation setup (operations contract, step 3)

A rehearsal destination is a dedicated Compose project or scoped overlay, never the shared demo workspace and never another project's network ([operations.md](../contracts/operations.md) step 3). The operator creates the overlay for the lane; this guide fixes what it must guarantee, because the base [compose.yaml](../../../../.devcontainer/foundation/compose.yaml) defines only the `workspace` service:

- Private networking with no route to staging, production, or the shared PostgreSQL listener on `5432`; database ports stay private (no host-published PostgreSQL port). Services reach each other by Compose service DNS names only.
- Project-specific named volumes for the rehearsal PostgreSQL data and file store, namespaced by the same `ERPX_FOUNDATION_KEY` scheme so teardown removes only this lane's volumes.
- Separate least-privilege credentials per rehearsal database, supplied through private credential files. Passwords never appear in command arguments, logs, or evidence ([operations.md](../contracts/operations.md) step 4).
- Disposable synthetic databases only, named so they cannot be mistaken for `erpx_dev_*`, staging `erpx_stage_*`, or production `erpx_*` databases. Evaluation data is synthetic fixtures; real data transfer needs the full step 1–6 operator procedure and a lead grant, not this guide.
- Outbound email, webhooks, and scheduled side effects disabled for the whole rehearsal, including during restore ([operations.md](../contracts/operations.md) steps 3–4).
- A pinned PostgreSQL tools container or service providing `pg_dump`, `pg_restore`, and `psql` at the server version under test. Statically verified gap: the `workspace` service contains none of these (`command -v pg_dump pg_restore psql` → missing for all three at base HEAD), so section 7 commands run in the tools service, never assumed present in `workspace`.
- Evidence directory `.scratch/dev/p08-upgrade/<product>-<cell>/` inside the checkout (ignored by Git). Logs, receipts, and before/after counts go there with private permissions. Secrets, raw dumps, and tenant data never enter Git or the evidence directory ([operations.md](../contracts/operations.md) step 6); archives live in restricted temporary storage outside the checkout and are removed after verified recovery.

One rehearsal lane owns one cell `(product, version_relation, operating_system, architecture, renderer, install_mode)` at a time. Parallel lanes use disjoint Compose project keys, volume names, database names, and evidence directories.

## 4. Catalog plane: install, upgrade, interrupted upgrade, rollback

Fixtures are library-built signed manifests. Signing and digesting are native-only exports of the catalog crate — `package_digest` and `sign` in [signing.rs](../../../../platform/catalog/src/signing.rs) — and the test suites build their manifests through the same code paths. The rehearsal harness is the test suite itself, run in the isolated workspace service with the lane's candidate checkout:

```sh
cargo test -p erpx-catalog --test catalog -- --exact external_product_installs_onto_existing_core_without_changing_it
cargo test -p erpx-catalog --test catalog -- --exact failed_upgrade_keeps_previous_version_and_rollback_restores_it
cargo test -p erpx-catalog --test catalog -- --exact duplicate_installs_and_command_replay_cannot_change_state_twice
cargo test -p erpx-catalog --test catalog -- --exact only_n_and_n_minus_1_api_majors_are_supported
cargo test -p erpx-catalog --test persistence -- --exact install_enable_save_reload_opens_shell_with_same_grant
cargo test -p erpx-catalog --test persistence -- --exact replayed_install_after_reload_is_idempotent
cargo test -p erpx-catalog --test persistence -- --exact rollback_after_reload_uses_preserved_history_and_reverifies
cargo test -p erpx-catalog --test external_product -- --exact independently_built_external_product_installs_without_changing_host
```

Package name `erpx-catalog` is [platform/catalog/Cargo.toml:2](../../../../platform/catalog/Cargo.toml). Every filter name above was verified present in the tree at base HEAD (section 9); a filter that matches zero tests is a failed rehearsal step, not a pass — cargo exits `0` with `0 passed` for an unmatched `--exact` name in older flows, so record the `passed` count from stdout and require exactly `1 passed` per filter. Never add `--lib` approximations or substring filters to make a missing test appear.

What each step must show, beyond exit code:

1. **Install stages, enable activates.** `external_product_installs_onto_existing_core_without_changing_it` installs a signed external product onto a registry that already holds Core and asserts the Core record is unchanged. Record the host-side digest before and after: the Core manifest digest must be byte-identical, per the P03-CAT evidence rule in [app.md](../contracts/app.md) "Expected Evidence at the Next Stage". Installation alone never implies openability: before `enable`, `open` must fail `NotEnabled` and `visible` must be false (`NotEnabled` from `active` at [registry.rs:303](../../../../platform/catalog/src/registry.rs); `visible` at [registry.rs:269](../../../../platform/catalog/src/registry.rs)).
2. **Persistence survives reload.** The `persistence` filters save the registry through `FileStore` (JSON snapshot, format 1, atomic temp-file-plus-rename save in [store.rs:112](../../../../platform/catalog/src/store.rs)), reload it, and re-open with the same grant. `corrupt_snapshot_fails_closed_without_panic` and `missing_snapshot_loads_as_none_and_bootstraps_fresh_registry` in the same suite bound the failure modes: a corrupt snapshot is an error, never a silent empty registry.
3. **N−1 → N upgrade.** Stage the N package with `install` (new `command_id`, new version, digest of the exact package bytes), confirm the N−1 version is still the active one and still openable, then `enable` the staged package. `enable` re-runs the full check — API majors, permissions, dependencies, trust — before switching ([registry.rs:169](../../../../platform/catalog/src/registry.rs)); only then does the previous manifest move to history. Record `active_version` and `staged_version` before staging, after staging, and after enabling.
4. **Interrupted upgrade keeps the working version.** Interruption between staging and enabling is the rehearsed case: `failed_upgrade_keeps_previous_version_and_rollback_restores_it` stages v2, fails enable under revoked trust, and asserts the previous version stays active. The lane additionally kills the exercise process after `install` returns and before `enable` is called, reloads the persisted registry, and asserts: previous version still active and `visible`, staged version not openable, no menu-visible trace of the staged version ([app.md](../contracts/app.md) rejected case 6). A half-enabled result (new version active with old-version data, or neither active) fails the upgrade sub-result outright.
5. **Rollback re-verifies.** `rollback` re-checks the previous manifest against current trust before restoring it ([registry.rs:204](../../../../platform/catalog/src/registry.rs)); rolling back under revoked trust for the previous package must fail and leave the current active version untouched. After a successful rollback, `open` returns the previous version and route, and a second rollback with empty history fails `NothingToRollBack`.
6. **Replay is idempotent, conflict is an investigation.** Repeating the same `install` command ID with the identical manifest returns the original receipt after re-verification ([registry.rs:126](../../../../platform/catalog/src/registry.rs)); the same command ID with a changed manifest fails `CommandConflict`. Record both outcomes; the conflict branch mirrors the duplicate-submission failure case in [testing.md](../contracts/testing.md) section 3 and must never create a second state change.
7. **Uninstall asks about data.** `uninstall_requires_an_explicit_data_choice_and_removes_access` proves removal takes an explicit `keep_data` decision and access disappears immediately. Package removal never deletes data implicitly ([app.md](../contracts/app.md) "Installation, Enabling, and Uninstalling").

Executed data migration is explicitly out of the catalog plane (section 1). If the product under rehearsal declares a migration in its manifest, the lane records the migration ID and reversibility flag from the manifest and marks the executed-migration portion `blocked` on the server data-plane evidence in section 7 — it never reports the catalog enable as a migration run.

## 5. Compatibility matrix: consumer × provider at N and N−1

`compatible` is a pure function ([registry.rs:55](../../../../platform/catalog/src/registry.rs)); the rehearsal asserts all four combinations at host major 3 and records the result table in evidence. `only_n_and_n_minus_1_api_majors_are_supported` in the catalog suite is the committed regression for the range half of this table.

| Consumer major | Provider major | Expected | Rule |
| --- | --- | --- | --- |
| 3 (N) | 3 (N) | Allowed | Equal majors; current contract semantics. |
| 2 (N−1) | 3 (N) | Allowed | N−1 consumer uses a major 3 provider with original major 2 semantics retained per manifest. |
| 3 (N) | 2 (N−1) | Rejected before enabling | The N consumer may require fields the N−1 provider lacks ([app.md](../contracts/app.md) denied example). |
| 1 (N−2) | 3 (N) | Rejected before enabling | Outside the supported range even when correctly signed. |
| 3 (N) | 4 (N+1) | Rejected; keep working version | Provider not yet supported. |

Each rejection must leave the previously active version active, openable, and menu-visible, and must produce no menu or deep-link surface for the rejected version ([app.md](../contracts/app.md) "Cases That Must Be Rejected"). Where the product's contract changed between versions, the lane names the adapter explicitly in evidence; DTOs are never duplicated into two sets ([app.md](../contracts/app.md) section "Compatibility Rules for N and N−1").

## 6. Denial probes (run every probe; a probe skipped is a cell unrun)

Run probes against the catalog plane (test harness) and, where the route is mounted, repeat the trust probes over HTTP (section 6.1). `unknown_permissions_missing_dependencies_and_bad_trust_are_denied` and `access_is_rejected_without_permission_company_or_enabled_state` in the catalog suite are the committed regressions; the lane still records each probe's observed typed error in its own evidence instead of citing suite-green as cell evidence.

| Probe | Expected typed outcome | Working-version assertion |
| --- | --- | --- |
| N−2 consumer manifest (major 1, host 3) | `UnsupportedApiMajor` on `provides_api_major` or `requires_api_major_min` | Previous version stays active and openable. |
| N+1 provider manifest (major 4) | `UnsupportedApiMajor` | Previous version stays active; no N+1 menus. |
| Unsigned package (`signature: None`) | `Trust(Unsigned)` | Rejected before staging completes; nothing staged. |
| Unknown or stranger signer | `Trust(UnknownSigner)` | Nothing staged. |
| Expired trust entry | `Trust(Expired)` | Nothing staged; previously staged package cannot enable under the expired entry. |
| Revoked signer (staged, then revoked before enable) | `Trust(Revoked)` at enable | Previous version stays active (section 4 step 4). |
| Digest mismatch (package bytes altered after signing) | `Trust(DigestMismatch)` | Nothing staged, or staged package fails enable re-check with the same error. |
| Missing dependent module | `MissingDependency` with `found: None` | Nothing staged. |
| Dependent module below manifest minimum | `MissingDependency` with the found version | Nothing staged. |
| Unknown permission in manifest | `UnknownPermission` | Nothing staged. |
| Duplicate version, identical manifest | `DuplicateInstall` | State unchanged; original receipt stands. |
| Same version, different digest/owner | `IdentityConflict` | State unchanged. |
| Command ID reused with different manifest | `CommandConflict` | No second state change; open investigation per [testing.md](../contracts/testing.md) section 3. |
| Unsafe route or entrypoint | `UnsafeRoute` / invalid manifest, before install (`unsafe_entrypoints_are_rejected_before_install`) | Nothing staged. |
| Open without use permission | `AccessDenied` reason `missing_permission`; `visible` false | Denial is server-side (`check_open_access` at [registry.rs:306](../../../../platform/catalog/src/registry.rs), reason at [registry.rs:325](../../../../platform/catalog/src/registry.rs)), never UI-hiding alone. |
| Open in a Company outside the manifest list | `AccessDenied` reason `company_not_allowed` | Same check ([registry.rs:318](../../../../platform/catalog/src/registry.rs)). |
| Open a surface the manifest does not declare | `AccessDenied` reason `surface_not_declared` | Server-side in `open` ([registry.rs:257](../../../../platform/catalog/src/registry.rs)), never UI-hiding alone. |
| Open before enable / after disable | `NotEnabled` | Disabling blocks menus and deep links immediately, bookmarks included ([app.md](../contracts/app.md)). |

Every denial reports a verifiable reason without disclosing secrets ([app.md](../contracts/app.md)). Evidence records the error's Display text verbatim; a probe that fails with a panic, a bare `500`, or a silent success fails the denial sub-result.

### 6.1 Verify-route probes

Shape is fixed by [catalog_verify.rs](../../../../platform/composition/src/catalog_verify.rs): `POST /api/v1/catalog/verify` with JSON `{"manifest": <manifest object>, "package_b64": "<base64 package bytes>"}`, body capped at 1 MiB (`PATH` at [catalog_verify.rs:19](../../../../platform/composition/src/catalog_verify.rs), `MAX_BODY` at :21, input at :26–29). Two routers exist and they are not interchangeable:

- **Legacy routers deny every request.** `router()` and `router_with_path(...)` return a deny-all router ([catalog_verify.rs:85](../../../../platform/composition/src/catalog_verify.rs)) answering `503` with code `CATALOG_VERIFY_LEGACY_UNAVAILABLE` and the message "Catalog verification requires an authenticated session." ([catalog_verify.rs:97](../../../../platform/composition/src/catalog_verify.rs)), with no verdict field. No fixture, trust config, or body shape changes this: an anonymous probe against a default mount can never return `valid`, `revoked`, or any other verdict. The committed regressions are the eleven `legacy_router_denies_*` tests in [rust-catalog-verify-http.test.rs](../../../../tests/integration/shared.foundation/rust-catalog-verify-http.test.rs) (aligned in `81e5c0aa81`).
- **Verdicts require the authenticated Holding-bound router.** `router_for_holdings` ([catalog_verify.rs:303](../../../../platform/composition/src/catalog_verify.rs)) is mounted in the private-development composition ([private_development_api.rs:21861](../../../../platform/composition/src/private_development_api.rs)) behind features `private-field-api` + `existing-business`; a missing or invalid trust configuration fails composition with `PRIVATE_API_CATALOG_VERIFY_CONFIGURATION_INVALID` ([private_development_api.rs:21839](../../../../platform/composition/src/private_development_api.rs)) instead of mounting an anonymous oracle. The bound handler requires the Holding audience (exact distinct Holding host), a live session cookie, a selected company, and a database authorizer transaction before any verdict ([catalog_verify.rs:410](../../../../platform/composition/src/catalog_verify.rs)); unauthenticated calls answer `401 UNAUTHENTICATED` with no verdict (committed regression `bound_router_returns_verdict_envelope` in the same HTTP suite, `b39358978d`). Only after authentication do the trust verdicts apply: `200` with `{"verdict": ..., "product_id": ..., "publisher": ..., "version": ...}` where verdict is one of `valid`, `revoked`, `expired`, `digest_mismatch`, `bad_signature`, `unknown_signer`, `invalid_manifest` ([catalog_verify.rs:33](../../../../platform/composition/src/catalog_verify.rs)); `413 BODY_TOO_LARGE` ([catalog_verify.rs:493](../../../../platform/composition/src/catalog_verify.rs)) and `400 INVALID_REQUEST` (:503) for oversized or malformed bodies; and `503` trust codes `TRUST_CONFIG_UNAVAILABLE` / `TRUST_CONFIG_INVALID` / `TRUST_SNAPSHOT_STALE` when the snapshot at env `ERPX_CATALOG_TRUST_CONFIG` (:20) is missing, invalid, or stale (`Fail::response` at :219). Authentication is evaluated first: a `503 TRUST_CONFIG_*` answer is reachable only with a valid session, and a `valid` verdict without trust configuration remains impossible — now for two independent reasons (authentication, then trust), either of which alone fails the denial sub-result for an anonymous probe.

```sh
base64 -w0 <package-file> > package.b64
python3 -c "import json; print(json.dumps({'manifest': json.load(open('manifest.json')), 'package_b64': open('package.b64').read().strip()}))" > verify-request.json
curl -sS -X POST -H 'Content-Type: application/json' -H 'Host: <holding-host>' -H 'x-erpx-requested-company: <company-id>' -H 'Cookie: __Host-erpx-product=<session-cookie>' --data-binary @verify-request.json http://127.0.0.1:<rehearsal-port>/api/v1/catalog/verify
```

Probe sequence, every call authenticated unless the probe is the authentication check itself: no cookie → `401 UNAUTHENTICATED`, no verdict; valid pair → `valid`; tampered package bytes → `digest_mismatch`; signer entry omitted from the snapshot → `unknown_signer`; entry marked `revoked` → `revoked`; entry past `expires_at_unix` → `expired`; malformed manifest object → `invalid_manifest` with `200` (the bound route answers verdicts, it does not throw); oversized body or non-base64 `package_b64` → `413`/`400` request errors. Then point `ERPX_CATALOG_TRUST_CONFIG` at a missing file (or remove it) and repeat the valid authenticated probe: expected `503 TRUST_CONFIG_UNAVAILABLE`, recorded as fail-closed behavior. Age the snapshot past `max_age_secs` for `TRUST_SNAPSHOT_STALE`. Separately, repeat the valid probe anonymously against the default legacy mount and record `503 CATALOG_VERIFY_LEGACY_UNAVAILABLE` with no verdict field — that denial is the expected legacy behavior, not a rehearsal failure, and it must never be quoted as a trust verdict. The snapshot file shape is `issued_at_unix`, `max_age_secs`, and `entries[]` with `publisher`, `owner`, `product_id`, `public_key_hex`, optional `revoked` and `expires_at_unix` ([catalog_verify.rs:60](../../../../platform/composition/src/catalog_verify.rs)). Signing keys for fixtures come from the test harness key generation (`Ed25519KeyPair`, `sign`, `package_digest`); private key material and session cookies never enter evidence (record cookie presence and a truncated prefix only), and fixture keys are synthetic per lane and destroyed at teardown. Coverage note for the lead: the committed bound-router HTTP test proves the envelope plus `valid`/`digest_mismatch`/`revoked`/`expired` and the unauthenticated denial; `unknown_signer`, `invalid_manifest`, oversize, malformed-body, and stale-snapshot verdicts over the bound route are not yet covered by a committed test and remain lane duties in this sequence.

## 7. Data plane: backup, failed-upgrade restore, and data verification

This section executes [operations.md](../contracts/operations.md) "Recovery from a failed upgrade" plus steps 4–5 of the infrastructure-migration procedure, scoped to disposable synthetic databases. It needs a lead grant naming the isolated project: this guide never authorizes touching the shared `5432` listener, staging, or production. All commands run in the pinned PostgreSQL tools service from section 3 (the `workspace` service has no `pg_dump`/`pg_restore`/`psql` at base HEAD — verified in section 9), against service-DNS names, with credentials from private files (`PGPASSFILE`, mode `0600`), never in arguments or logs.

Sequence, in order. Any step that fails stops the rehearsal; resume points are named, never improvised:

1. **Seed synthetic state.** Load only fictitious fixtures through the product's own owner commands ([testing.md](../contracts/testing.md) section 2: reproducible fictitious data, preconditions recorded before action). Include at least one record per affected owner so before/after reconciliation has something to count. Record the owner table list in the evidence header before seeding.
2. **Snapshot counts.** For every owner table in the header, record `SELECT count(*)` plus the owner-defined status/amount aggregates, and the migration receipt list `SELECT name, checksum FROM erpx_migrations ORDER BY name`. The `erpx_migrations` table is created and checksum-guarded by the server migration runner ([migrations.rs:151](../../../../platform/runtime/server/src/adapters/postgres/migrations.rs)); a checksum mismatch against the candidate's migration files stops the rehearsal before upgrade is attempted.
3. **Back up schema and files as one matching set.** Per approved database, one consistent logical custom-format dump:

```sh
pg_isready -h <pg-service> -p 5432
pg_dump -h <pg-service> -p 5432 -Fc -d <synthetic-db> -f <archive-outside-checkout>
pg_restore --list <archive-outside-checkout>
sha256sum <archive-outside-checkout>
```

Record the SHA-256 and archive size in evidence (file location stays outside the checkout, outside Git). Snapshot the file store into the same backup set and record its file count and total bytes; schema and files restore together or not at all ([operations.md](../contracts/operations.md) "Recovery from a failed upgrade"). Verify restore works as part of the backup step — a backup never trial-restored is not evidence: restore into a throwaway empty database now, compare counts, drop only that throwaway database.
4. **Attempt the upgrade / interruption.** Follow section 4 steps 3–4. If the upgrade stops midway or the resulting schema does not match a supported version, stop writes immediately ([operations.md](../contracts/operations.md) "Recovery from a failed upgrade"). Do not skip a schema version with no tested migration path and do not hand-edit data to bypass errors.
5. **Restore into a new empty destination.** Create a new empty synthetic database (never overwrite an existing one), restore with error handling and mapped local ownership, then restore the file set beside it:

```sh
pg_restore -h <pg-service> -p 5432 --no-owner -d <new-empty-db> <archive-outside-checkout>
```

Any restore error stops the rehearsal with writes still stopped. A backup set whose schema and files do not match each other is denied: do not start writes on an incompatible set ([operations.md](../contracts/operations.md) allowed/denied table).
6. **Verify read-only before restarting writes.** Open the restored set read-only and compare against the step-2 snapshot: schema versions, record counts, constraints, sequence correctness, grants, tenant isolation, and critical reads ([operations.md](../contracts/operations.md) step 5). Reconciliation is one-to-one per command ID across every affected owner ([testing.md](../contracts/testing.md) sections 3 and 7); a repeated read or resubmission must not add entries. Exercise any write only on disposable destination data.
7. **Revocation non-resurrection probe.** Seed one synthetic value, revoke it through the owner path before backup, then confirm after restore that the revoked value appears in no database row, file, cache, index, or late event. Revoked values must never resurrect via cache, late events, index, backups, or restore; finding one is a contract violation — remove it and record the cause ([data.md](../contracts/data.md) section "Never resurrect"). This probe gates the restore and data-verification sub-results jointly with `P06-REVOKE`/`P06-EXIT` evidence ([testing.md](../contracts/testing.md) section 8).
8. **Decide.** Matching set verifies read-only → writes may resume on the restored destination, recorded as such. Any mismatch → retain the pre-upgrade routing, keep writes stopped, record the cell `fail` (restore) or `blocked` with the named cause, and skip to teardown. Never declare the upgrade sub-result passed on catalog-plane evidence while the data plane is in this state.

Queries executed by the rehearsal must not change business state or send hidden commands ([testing.md](../contracts/testing.md) section 2); unknown-outcome handling retains the original command ID with awaiting-result state and a confirmation path ([testing.md](../contracts/testing.md) section 3, failure type).

MacOS Local preview (separate plane, preview-only until K2 closes): the local-API installer may be previewed with `ops/macos/install-local-api.sh --dry-run` and `--verify` only — both read-only, and `--verify` cannot combine with `--load` or `--dry-run` ([install-local-api.sh:220](../../../../ops/macos/install-local-api.sh)). A live `--load` on a clean Mac has no recorded receipt ([p08-notes.md](p08-notes.md) K2), so no rehearsal cell may cite installer output as install evidence until that receipt exists. Foreign-cluster markers are refused; a refusal is a stop sign, not a prompt to delete the marker.

## 8. Blockers that keep cells `unrun` or `blocked` (check before claiming a cell)

At base HEAD the following are open; a lane whose cell needs any of them records that sub-result `blocked`/`unrun` with these task IDs, per [p08-matrix.md](p08-matrix.md) sections 1.4 and 3.2. This list is recomputed from [queue.json](../queue.json) at lane start (command in section 9), not trusted from this file:

- `P08-UPGRADE` itself (`planned` at base): no lane exists until the lead claims it. This guide earns no cell.
- `P03-QUALITY` (`blocked`) and `P03-DEV` (`in_progress`): AMD64-native and WSL2 measurement missing; every `linux`/`wsl2` cell and every AMD64 row inside a `macos` cell stays `unrun` for that architecture ([p08-matrix.md](p08-matrix.md) gap G1). Emulation timings are never reported as native.
- `P03-RENDER`, `P03-CAT` (`review` at base): prototype evidence earns zero credited cells until reviewed `done` (gap G2).
- `P04-READY` gate: 3 proven / 8 partial at base ([p08-notes.md](p08-notes.md) section 1.3; [p04-ready-plan.md](p04-ready-plan.md) Integration re-score). Shell-mode cells additionally need the running-Shell open proof that catalog limitations leave unproven ([app.md](../contracts/app.md)): a catalog `open` grant is not a Shell launch receipt.
- Live trust-key supply to a running host unproven ([app.md](../contracts/app.md) Limitations): verify-plane probes can pass against an operator-supplied snapshot while the production trust path remains `blocked`.
- Executed product data migrations: catalog `enable` does not run them (section 1). A cell whose product declares a manifest migration cannot pass its upgrade sub-result on catalog evidence alone.
- `P06-*` sharing/revocation proof (gap G9) for the section 7 step-7 probe; `P07-*` AI-menu boundary (gap G10) recorded as `known_limitations` where out of cell scope; `P05-EXIT-NEXT-*` clean-install path (gap G8).

## 9. Evidence record and static verification appendix

Per cell, the lane writes one evidence file under `.scratch/dev/p08-upgrade/<product>-<cell>/` and fills one row of the machine-readable register specified in [p08-matrix.md](p08-matrix.md) section 2 (header: `product_id,product_family,queue_tasks,release_version,package_digest_sha256,api_major,version_relation,candidate_sha,operating_system,architecture,renderer,install_mode,opening_surface,deployment_mode,install_result,upgrade_result,restore_result,data_verification_result,denial_probe_result,cell_result,evidence_install,evidence_upgrade,evidence_restore,evidence_data,evidence_denial,tested_at,tester,reviewer,blocker_task_ids,known_limitations,approval_state,approval_decision_ref,approval_date`). The register file is created by the lead when the first real rows exist ([p08-matrix.md](p08-matrix.md) section 2); lanes stage rows in their evidence directories and never hand-set `cell_result` — it is derived: `pass` only when all five sub-results are `pass`, tester and reviewer are different people, and every `pass`/`fail` sub-result carries its evidence path, the full candidate SHA, package digest, and ISO-8601 UTC `tested_at`. Result vocabulary is the closed set `pass | fail | unrun | blocked | not-applicable`; `unrun` always carries a reason and next step, `not-applicable` needs written justification and reviewer sign-off ([p08-matrix.md](p08-matrix.md) section 1.4). Approval fields stay `not-submitted` with empty decision refs unless a separate per-product decision record exists (section 1.3); this guide changes no approval state.

Evidence header for every run, verbatim outputs attached:

```text
candidate_sha: <full 40-char git rev-parse HEAD>
branch: <git branch --show-current>
git_status_short: <verbatim; must be empty in rehearsed paths>
rustc: <rustc --version>
cargo: <cargo --version>
operating_system / architecture / renderer / install_mode: <cell axes>
package_digest_sha256 (N-1): <lowercase hex>
package_digest_sha256 (N): <lowercase hex>
api_major host/consumer/provider per probe: <values>
tester: <name>  reviewer: <different name>  tested_at: <ISO 8601 UTC>
```

Teardown, only after the evidence file is complete: stop the lane's own services, remove only the lane's Compose project and its named volumes (`docker compose -p <lane-project> down -v` with the lane's `ERPX_FOUNDATION_KEY`), delete backup archives and fixture keys from temporary storage, and confirm no other project's volumes, the shared `5432` service, or the `3100` gateway were touched ([operations.md](../contracts/operations.md) step 6). Removing temporary private archives after verified recovery is required, not optional.

### Static verification performed for this guide (base HEAD `70f30863dc`)

No build, service start, database access, or network call was made. Each referenced command was checked against tree contents or read-only `--help`-equivalent source inside the Foundation workspace service:

| Referenced command / claim | Static evidence |
| --- | --- |
| `git rev-parse HEAD`, `git branch --show-current`, `git status --short` | Run in-container; HEAD and branch as in the banner; working-tree modifications outside this file's scope recorded as rehearsal stop condition, not rehearsed over. |
| Queue counts and `P08-UPGRADE` = `planned` | `python3` parse of [queue.json](../queue.json): 141 tasks, 43 done / 82 review / 4 in_progress / 10 planned / 1 blocked (`P03-QUALITY`) / 1 waived. |
| Compose `workspace` service, `/workspace/erpx`, `ERPX_FOUNDATION_KEY` requirement | [.devcontainer/foundation/compose.yaml](../../../../.devcontainer/foundation/compose.yaml) read in full. |
| `cargo test -p erpx-catalog --test <suite> -- --exact <name>` (8 filters in section 4) | Package name [Cargo.toml:2](../../../../platform/catalog/Cargo.toml); every test fn name grepped present at base HEAD in [catalog.rs](../../../../platform/catalog/tests/catalog.rs), [persistence.rs](../../../../platform/catalog/tests/persistence.rs), [external_product.rs](../../../../platform/catalog/tests/external_product.rs); `command -v cargo` and `rustc 1.99.1` in-container. Filters were not executed (builds out of scope for this guide task). |
| `supported` / `compatible` truth table (section 5) | [registry.rs:51](../../../../platform/catalog/src/registry.rs) and [registry.rs:55](../../../../platform/catalog/src/registry.rs) read; N = 3 per [app.md](../contracts/app.md). |
| Denial typed errors (section 6) | [error.rs](../../../../platform/catalog/src/error.rs) enum read in full; `check()` gate order and `open` access reasons in [registry.rs:358](../../../../platform/catalog/src/registry.rs). |
| Verify route shape, verdicts, `503` codes, snapshot fields (section 6.1) | [catalog_verify.rs](../../../../platform/composition/src/catalog_verify.rs) read in full; mount at [private_development_api.rs:18846](../../../../platform/composition/src/private_development_api.rs). |
| `base64`, `sha256sum`, `curl`, `python3` present in `workspace` | `command -v` in-container: all present. `base64 -w0` is the GNU form the container's coreutils accepts; on a host without GNU base64, encode without `-w0` and strip newlines in the python step instead. |
| `pg_dump` / `pg_restore` / `psql` **absent** in `workspace` | `command -v` in-container: all three missing at base HEAD — hence the pinned tools service requirement in sections 3 and 7. The `pg_dump -Fc` / `pg_restore --list` / `pg_restore -d` forms are the contract-mandated custom-format logical dump/restore of [operations.md](../contracts/operations.md) step 4, to be executed only inside that service. |
| Installer `--dry-run` / `--verify` read-only, mutual exclusion (section 7) | [install-local-api.sh:114](../../../../ops/macos/install-local-api.sh) usage and [install-local-api.sh:220](../../../../ops/macos/install-local-api.sh) refusals read; precedence not executed. |
| Migration receipt table `erpx_migrations` (section 7) | [migrations.rs:151](../../../../platform/runtime/server/src/adapters/postgres/migrations.rs) read. |

Maintenance: any change to the catalog API, verify route, Compose service, installer flags, or contracts cited here must update this guide in the same change and re-run the static checks above. Counts in the banner are recomputed from [queue.json](../queue.json) whenever the queue changes ([p08-matrix.md](p08-matrix.md) section 6); this file earns no matrix credit by existing.

## Executed rehearsal — lane 175 (2026-12-19, HEAD `0b12f45158`, not a frozen candidate)

Procedure and harness validation only; zero matrix cells earned (Step 0 open; rerun required on the frozen candidate SHA). Disposable `postgres:18.6-alpine` overlay (project `p08up01`, no published port, volume at `/var/lib/postgresql`), DBs `p08up175_control/holding`, workspace A networking via `docker network connect` (option (b), lead grant). Subset-root N−1 (minus control `0045_first_admin_credential_event`, holding-write `1117_local_ai_funding`; predecessor files `0041`/`0293` byte-identical) through the new harness `tests/integration/shared.runtime/rust-p08-upgrade-rehearsal.test.rs` using public `load_migrations`/`migrate_database`: `validate_n_minus_1_migrations` passed on first real execution (control 44/45, holding-write 429/430 exact prefix). Synthetic seed, `pg_dump -Fc` + trial restore, upgrade applied exactly 1+1 via boot's own `migrate_database`, restore into fresh DBs rejected pre-upgrade by name (`MIGRATION_RESTORE_INCOMPLETE …0045/1117`), re-upgraded and `validate_restore_migrations` exact vs N; full-table count diff = only the two new `erpx_migrations` receipts. Catalog plane: guide section 4 eight filters each exactly `1 passed`.

Boot against restored DBs was blocked by config guards in that run: Local/Test profiles reject `p08up175_*` names (Local requires `erpx_local_*`, Test requires `erpx_test_<10hex>_*` on loopback:5432); Production is name-agnostic but requires `127.0.0.1:5432`, owned inside workspace A's netns by the pilot PG. Teardown receipts in lane scratch: overlay removed, dumps deleted, host 5432 untouched before/after.

Boot leg closed by lane 180 (same HEAD, procedure validation): under the lead grant for disposable `erpx_local_*` names inside lane-owned containers only, project `p08up02` ran PG `postgres:18.6-alpine` owning the netns with the server in a glibc sidecar sharing it (`127.0.0.1:5432` lane-local, listener `127.0.0.1:3480`, no published port). Boot #1 migrated empty `erpx_local_180_control/holding` itself (45/430 receipts), then refused `PRIVATE_API_BINDINGS_MISMATCH` until the required `holding_bindings` h001 seed existed. Dump → restore into `*_r` DBs → receipts source == restored == N inventory with checksums exact, full-table counts identical (102/860 tables). Boot #2 against restored DBs: `GET /api/health` 200 (scanner ClamAV ready, preview/jobs ready) and `GET /api/ready` 200 via operator wiring (`ERPX_DATA_DIR` jobs heartbeat; foundation `/api/ready` 503s by construction until backend-migration flips — recorded, not a restore defect). Production profile guards re-confirmed (signer secret length; per-holding bindings mismatch). Teardown complete; host 5432/pilot/lead-live never contacted. Rerun on the frozen candidate SHA still required for promotion evidence.
