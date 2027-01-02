# Rust workspace inventory (assembled, PAR-01)

Assembled per-member inventory for PAR-01 / ADR-061. This document records measured structure only; it certifies no feature-first compliance, ownership correctness, transaction semantics or runtime behavior.

## Provenance

- Git HEAD at generation: `95d7e84ecbb45a1d923b2b25e634caf917900bd6` (assignment base SHA `95d7e84ecbb45a1d923b2b25e634caf917900bd6`; identical at generation).
- Generator: `python3 scripts/testing/rust_workspace_inventory.py` (schema `rust-workspace-inventory/v1`), output to `.scratch/dev/coordination/drain23/l7-inventory-docs/generated-inventory.json` (SHA-256 `c96df130208d256aa700b6394619704eaac2d7fe5c2cd1123ef962c35cf5a3ef`), stderr empty, exit code 1 because unresolved gaps exist (no `--lenient`); JSON is complete and valid.
- Generator `--help` exits 0 and documents `[root]`, `--metadata METADATA`, `--lenient`. No metadata file was supplied, so metadata comparison is off (`metadata_compared: false`).
- ADR-061 backup before editing: `.scratch/dev/coordination/drain23/l7-inventory-docs/backup/ADR-061-naming-and-unified-cli.md`, SHA-256 `c6e369a1f6d792872f27d5a183d820437595407b63847d08fbc75136c2ecee70` (byte-identical to the pre-edit file). No pre-existing `workspace-inventory.md` existed, so no inventory backup was needed.
- Working tree note: `git status --porcelain -uall` reported 89 entries at generation (other lanes' WIP). The generator's tracked-file scans use `git ls-files`; its per-member `src/**/*.rs` counts read the working tree on disk. Untracked `.rs` files from other lanes can therefore appear in file counts while remaining absent from tracked-file scans. Treat counts as a working-tree snapshot at the HEAD above, not a clean-tree measurement.

## Member-count reconciliation (75 expected, 78 actual)

The assignment and `scout-pargate.md` expected 75 workspace members. The root `Cargo.toml` at HEAD expands to **78** members, and the generator emits the same 78 (78 unique packages):

| Kind | Count | Source |
| --- | --- | --- |
| backend (`modules/<owner>/server`) | 41 | root `Cargo.toml` `workspace.members` |
| product-ui (`products/<product>/ui*`) | 28 | root `Cargo.toml` `workspace.members` |
| platform | 8 | root `Cargo.toml` `workspace.members` |
| launcher (`apps/launcher`) | 1 | root `Cargo.toml` `workspace.members` |
| **total** | **78** | generator `summary.members` = 78 |

Discrepancy: the scout headline (41 backend + 28 product-ui + launcher + platform crates = 75) implies 5 platform members; the manifest lists 8 platform members (`platform/ui`, `platform/client`, `platform/edge`, `platform/catalog`, `platform/contracts`, `platform/shared/server`, `platform/runtime/server`, `platform/composition`). This inventory covers all **78/78** actual members and invents or drops none. The 75 figure is superseded by the manifest count; reviewers should not force the inventory back to 75.

## Method and hard limitations

Generator scope (verbatim substance): exports are crate-root directly visible `pub mod`/`pub use`/items only (items inside modules and recursive `pub use` targets are not guessed; `cfg(test)` excluded; non-test cfg/feature gates not evaluated; static lexical scan, not type checking). Workflow boundaries are structural inventory only and certify neither implementation, ownership nor architectural compliance. Bin textual consumers are word references in tracked `scripts/`, `ops/`, `.github/` files only (not runtime proof). Test facts are lexical `#[test]`/`#[tokio_test]` occurrences in reachable files plus on-disk test files. **Transactions and generators are not emitted (not provable by lexical scan)** — see Gaps.

Supplemental fields assembled here, each labelled where used: largest `.rs` files per member (line counts on disk, a size hotspot proxy, not churn); module-guide `transaction` mention counts (a pointer to `modules/<owner>/README.md`, not a transaction claim). Target location is the ADR-060 feature-first convention; the generator's `target_location` is `null` (not provable statically) for every member.

## Workspace summary

- Members/packages: 78/78; owner keys: 78 (78 entries listed in the generated JSON `summary.owner_keys`).
- Dependencies (all kinds): 918; production `dependencies` entries: 760; resolved internal reverse edges: 321.
- Public exports (crate-root lexical): 8518; workflow boundaries: 373; feature candidates: 103.
- Classification counts: `{"feature_first": 15, "layer_first": 33, "mixed": 7, "not_applicable": 9, "unresolved": 14}`.
- Workspace dependency aliases: 103; naming bins: 11; lib packages: 77/78.
- Module guides present: 41/41 (`modules/<owner>/README.md`).
- Legacy surface (tracked, `git ls-files`): `route.ts` files 48; `package.json` files 107; TS/TSX by tree `{"apps": 1211, "modules": 6038, "platform": 956, "products": 415}`; Dioxus.toml files 1.
- Unresolved gaps: 100 (`{"crate_root_outside_workspace": 2, "layer_flat_files_beside_workflows": 78, "no_workflow_boundaries": 20}`); notices: 849 (all `layer_without_workflow_dirs`).
- Collisions: duplicate bins 0, duplicate libs 0, lib renames 0, bin/package collisions 0, platform name pairs 1 (`catalog`/`catalogue`).
- Non-member tracked Cargo manifests: 1 (`fixtures/external-product/Cargo.toml`, a fixture crate outside the workspace).
- Platform non-member tracked trees: platform/catalogue (17 files), platform/front (11 files), platform/native-sdk (10 files), platform/workplace (632 files).

### Bins (naming inventory)

| Bin | Package | Member | Textual consumers in `scripts/`,`ops/`,`.github/` |
| --- | --- | --- | --- |
| `erpx` | `erpx-platform-composition` | `platform/composition` | 235 |
| `erpx-catalog` | `erpx-catalog` | `platform/catalog` | 1 |
| `erpx-edge` | `erpx-edge` | `platform/edge` | 1 |
| `erpx-extract-document` | `erpx-legal-server` | `modules/legal/server` | 0 |
| `erpx-files-scan-held-tool` | `erpx-platform-composition` | `platform/composition` | 0 |
| `erpx-launcher` | `erpx-launcher` | `apps/launcher` | 6 |
| `erpx-operator-readiness` | `erpx-platform-runtime-server` | `platform/runtime/server` | 4 |
| `erpx-preview-tool-fixture` | `erpx-files-server` | `modules/files/server` | 0 |
| `erpx-render-preview` | `erpx-files-server` | `modules/files/server` | 12 |
| `erpx-server` | `erpx-platform-composition` | `platform/composition` | 27 |
| `erpx-validate-pdf` | `erpx-legal-server` | `modules/legal/server` | 0 |

Textual consumer counts are word-reference counts in tracked text trees only; they are not runtime or deployment proof. `erpx` and `erpx-server` both currently resolve in `platform/composition` (explicit `[[bin]]` entries; `erpx` crate root `platform/composition/src/cli.rs`).

### Serialized shared paths

- `Cargo.lock` kinds=lockfile exists=true
- `Cargo.toml` kinds=module_registration,root_cargo_manifest,shared_dependency_versions exists=true
- `apps/launcher/src/main.rs` kinds=routing_entrypoints exists=true
- `migrations/postgres` kinds=migration_sequence exists=true
- `platform/composition` kinds=composition_entrypoints exists=true
- `platform/contracts` kinds=shared_contracts exists=true
- `rust-toolchain.toml` kinds=root_toolchain exists=true
- UNVERIFIABLE `git_mutations` (serialized by policy; no filesystem path proves it)
- UNVERIFIABLE `github_mutations` (serialized by policy; no filesystem path proves it)

### Backend/UI feature join (owners with both sides)

| Owner | Shared features | Backend-only | UI-only |
| --- | --- | --- | --- |
| `agent` | none | none | evidence, generate, impact, menu, review, submissions |
| `assets` | none | none | assets, custody, docs, downtime, financial, plans, work |
| `commercial` | none | none | plans |
| `crm` | none | none | none |
| `finance` | invoices | none | receipt_route |
| `legal` | none | none | none |
| `manufacturing` | none | executive_metric | none |
| `marketing` | none | none | asset_port, campaign_create, feature_engagement, feature_lead_candidates |
| `pms` | none | none | booking |
| `pos` | none | none | none |
| `projects` | none | none | none |
| `quality` | none | evidence | cancellations, inspections, releases |
| `sales` | none | none | none |
| `support` | none | none | none |

## Per-member inventory

Fields per member: owner/package/kind/classification; current location (member path) and target convention; features/use-cases (generator `feature` boundaries with lexical operations, capped); layer workflows; public interfaces (crate-root exports, capped); dependencies out (resolved internal packages, external/unresolved counts) and in (reverse callers); tests (lexical facts); transactions (gap, see Gaps); hotspots (largest `.rs` files by line count); member gaps.

### `apps/launcher` — `erpx-launcher`

- Owner: `apps/launcher` (`app:apps/launcher`), kind `launcher`, classification `not_applicable`.
- Current location: `apps/launcher`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: apps/launcher/src/main.rs.
- Size: 37 `.rs` files on disk under `src/`, 37 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (9): admin:workflow (2), app:account (0), app:applications (0), app:choose-work-role (0), app:holdings (0), app:launch (0), app:login (0), app:product-entry (0), app:sso (0). Flat layers without workflow dirs: 31.
- Public interfaces: 0 crate-root exports; none (capped; crate-root lexical scope only).
- Dependencies out: 33 entries; internal resolved: erpx-account-product-ui, erpx-admin-product-ui, erpx-agent-product-ui, erpx-apps-product-ui, erpx-assets-product-ui, erpx-booking-product-ui, erpx-client, erpx-crm-product-ui, erpx-customer-product-ui, erpx-finance-product-ui, erpx-forms-product-ui, erpx-it-product-ui, +17 more. External/non-member: 4; unresolved: 0.
- Dependencies in (reverse callers, production edges): 0; none.
- Naming: lib `None` (source `None`, has_lib=false); bins: erpx-launcher.
- Tests: 1785 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): apps/launcher/src/pms.rs (16191), apps/launcher/src/finance.rs (15924), apps/launcher/src/people.rs (12989).
- Member gaps: none flagged unresolved by the generator.

### `modules/agent/server` — `erpx-agent-server`

- Owner: `agent` (`module:agent`), kind `backend`, classification `layer_first`.
- Current location: `modules/agent/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/agent/server/src/lib.rs.
- Size: 108 `.rs` files on disk under `src/`, 108 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (4): adapters:native_assistant_sources (5), adapters:native_lane_30 (1), adapters:native_r3_agents_read (5), adapters:native_r3_assistant_get (2). Flat layers without workflow dirs: 3.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 12 entries; internal resolved: erpx-contracts, erpx-platform-runtime-server, erpx-platform-shared-server, erpx-workflow-server. External/non-member: 8; unresolved: 0.
- Dependencies in (reverse callers, production edges): 3; modules/collaboration/server, modules/operations/server, platform/composition.
- Naming: lib `erpx_agent_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 1229 lexical test attributes in reachable files; 2 on-disk test files: modules/agent/server/tests/assistant-ask-http.test.rs, modules/agent/server/tests/plan-execute-postgres.test.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/agent/README.md` exists with 3 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/agent/server/src/application/supplementary_menu.rs (7904), modules/agent/server/src/adapters/supplementary_menu_http.rs (6525), modules/agent/server/src/adapters/workspace_revision_postgres.rs (5292).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/ai-platform/server` — `erpx-ai-platform-server`

- Owner: `ai-platform` (`module:ai-platform`), kind `backend`, classification `unresolved`.
- Current location: `modules/ai-platform/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/ai-platform/server/src/lib.rs.
- Size: 9 `.rs` files on disk under `src/`, 9 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 4.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 0 entries; internal resolved: none. External/non-member: 0; unresolved: 0.
- Dependencies in (reverse callers, production edges): 0; none.
- Naming: lib `erpx_ai_platform_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 36 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/ai-platform/README.md` exists with 1 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/ai-platform/server/src/domain/billing.rs (856), modules/ai-platform/server/src/adapters/billing.rs (826), modules/ai-platform/server/src/application/billing.rs (353).
- Member gaps: unresolved=true; kinds: no_workflow_boundaries. Named gap: no workflow boundaries detected.

### `modules/assets/server` — `erpx-assets-server`

- Owner: `assets` (`module:assets`), kind `backend`, classification `layer_first`.
- Current location: `modules/assets/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/assets/server/src/lib.rs.
- Size: 55 `.rs` files on disk under `src/`, 54 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (3): adapters:maintenance (1), adapters:native_asset_read (5), adapters:native_lane_39 (1). Flat layers without workflow dirs: 3.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 14 entries; internal resolved: erpx-finance-server, erpx-identity-access-server, erpx-platform-composition, erpx-platform-runtime-server, erpx-platform-shared-server, erpx-workflow-server. External/non-member: 8; unresolved: 0.
- Dependencies in (reverse callers, production edges): 4; modules/finance/server, modules/maintenance/server, modules/operations/server, platform/composition.
- Naming: lib `erpx_assets_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 123 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/assets/README.md` exists with 2 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/assets/server/src/public/native_read.rs (2347), modules/assets/server/src/application/asset.rs (1342), modules/assets/server/src/adapters/asset_register.rs (1141).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/benefits/server` — `erpx-benefits-server`

- Owner: `benefits` (`module:benefits`), kind `backend`, classification `layer_first`.
- Current location: `modules/benefits/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/benefits/server/src/lib.rs.
- Size: 47 `.rs` files on disk under `src/`, 47 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (2): adapters:native_lane_32 (5), adapters:native_settlement_events (5). Flat layers without workflow dirs: 5.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 8 entries; internal resolved: erpx-platform-runtime-server, erpx-platform-shared-server. External/non-member: 6; unresolved: 0.
- Dependencies in (reverse callers, production edges): 5; modules/files/server, modules/learning/server, modules/people-payroll/server, modules/work-projection/server, platform/composition.
- Naming: lib `erpx_benefits_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 131 lexical test attributes in reachable files; 2 on-disk test files: modules/benefits/server/tests/benefits-plan-execute-postgres.test.rs, modules/benefits/server/tests/benefits-route-compat.test.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/benefits/README.md` exists with 2 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/benefits/server/src/adapters/native_owner_read_sql.rs (5743), modules/benefits/server/src/domain/command.rs (1347), modules/benefits/server/src/domain/workspace.rs (1023).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/billing/server` — `erpx-billing-server`

- Owner: `billing` (`module:billing`), kind `backend`, classification `mixed`.
- Current location: `modules/billing/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/billing/server/src/lib.rs.
- Size: 146 `.rs` files on disk under `src/`, 146 reachable from crate roots.
- Feature `plans` (`modules/billing/server/src/plans`, 3 files): operations (lexical, capped) details, details_value, execute_revise_plan, identity, infrastructure_support_zero, plan_required, plan_version_conflict, result_json, validate. Full operation/file lists are in the generated JSON.
- Layer workflows (1): adapters:native_lane_38 (5). Flat layers without workflow dirs: 5.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 8 entries; internal resolved: erpx-platform-runtime-server, erpx-platform-shared-server. External/non-member: 6; unresolved: 0.
- Dependencies in (reverse callers, production edges): 1; platform/composition.
- Naming: lib `erpx_billing_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 503 lexical test attributes in reachable files; 1 on-disk test files: modules/billing/server/tests/holding_target_http.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/billing/README.md` exists with 4 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/billing/server/src/application/jobs.rs (3249), modules/billing/server/src/domain/target.rs (2383), modules/billing/server/src/adapters/target.rs (1922).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/brand/server` — `erpx-brand-server`

- Owner: `brand` (`module:brand`), kind `backend`, classification `layer_first`.
- Current location: `modules/brand/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/brand/server/src/lib.rs.
- Size: 47 `.rs` files on disk under `src/`, 47 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (4): adapters:native_brand_metric (5), adapters:native_lane_39 (9), adapters:native_lane_40 (5), public:native-lane-39 (0). Flat layers without workflow dirs: 3.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 8 entries; internal resolved: erpx-platform-runtime-server, erpx-platform-shared-server, erpx-workflow-server. External/non-member: 5; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; modules/organization/server, platform/composition.
- Naming: lib `erpx_brand_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 99 lexical test attributes in reachable files; 2 on-disk test files: modules/brand/server/tests/brand-identity-http.test.rs, modules/brand/server/tests/branding-http.test.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/brand/README.md` exists with 4 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/brand/server/src/adapters/branding_use_cases.rs (1643), modules/brand/server/src/adapters/branding.rs (1278), modules/brand/server/src/adapters/identity.rs (1054).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/collaboration/server` — `erpx-collaboration-server`

- Owner: `collaboration` (`module:collaboration`), kind `backend`, classification `layer_first`.
- Current location: `modules/collaboration/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/collaboration/server/src/lib.rs.
- Size: 235 `.rs` files on disk under `src/`, 232 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (5): adapters:native_lane_16 (5), adapters:wave2_posts_collab (2), adapters/native_lane_15:field_command (5), public:native (0), public:rules (0). Flat layers without workflow dirs: 4.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 21 entries; internal resolved: erpx-agent-server, erpx-commercial-server, erpx-crm-server, erpx-identity-access-server, erpx-organization-server, erpx-platform-runtime-server, erpx-platform-shared-server, erpx-quality-server. External/non-member: 13; unresolved: 0.
- Dependencies in (reverse callers, production edges): 5; modules/files/server, modules/finance/server, modules/operations/server, modules/work-projection/server, platform/composition.
- Naming: lib `erpx_collaboration_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 1054 lexical test attributes in reachable files; 2 on-disk test files: modules/collaboration/server/tests/push_session_postgres.test.rs, modules/collaboration/server/tests/staff_notifications_postgres.test.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/collaboration/README.md` exists with 3 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/collaboration/server/src/adapters/notification_statement.rs (14153), modules/collaboration/server/src/adapters/calendar_backend.rs (5266), modules/collaboration/server/src/application/calendar.rs (3783).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/commerce/server` — `erpx-commerce-server`

- Owner: `commerce` (`module:commerce`), kind `backend`, classification `mixed`.
- Current location: `modules/commerce/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/commerce/server/src/lib.rs.
- Size: 197 `.rs` files on disk under `src/`, 193 reachable from crate roots.
- Feature `warehouses` (`modules/commerce/server/src/warehouses`, 3 files): operations (lexical, capped) command_identity, command_key, invalid, parse, plan, record_id, save_warehouse, text. Full operation/file lists are in the generated JSON.
- Layer workflows (5): adapters:native_employee_request_order (5), adapters:native_lane_13 (5), adapters:native_lane_14 (5), adapters:native_return_lines (5), public:rules (0). Flat layers without workflow dirs: 4.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 13 entries; internal resolved: erpx-finance-server, erpx-inventory-server, erpx-platform-runtime-server, erpx-platform-shared-server, erpx-pos-server, erpx-workflow-server. External/non-member: 7; unresolved: 0.
- Dependencies in (reverse callers, production edges): 6; modules/finance/server, modules/inventory/server, modules/manufacturing/server, modules/operations/server, modules/procurement/server, platform/composition.
- Naming: lib `erpx_commerce_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 338 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/commerce/README.md` exists with 6 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/commerce/server/src/adapters/native_commerce_read_sql.rs (8014), modules/commerce/server/src/domain/order.rs (3255), modules/commerce/server/src/adapters/order_http.rs (3228).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/commercial/server` — `erpx-commercial-server`

- Owner: `commercial` (`module:commercial`), kind `backend`, classification `layer_first`.
- Current location: `modules/commercial/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/commercial/server/src/lib.rs.
- Size: 91 `.rs` files on disk under `src/`, 91 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (4): adapters:native_lane_37 (5), adapters:usage_report (1), public:native (0), public:rules (0). Flat layers without workflow dirs: 3.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 20 entries; internal resolved: erpx-platform-runtime-server, erpx-platform-shared-server. External/non-member: 18; unresolved: 0.
- Dependencies in (reverse callers, production edges): 12; modules/collaboration/server, modules/customer-authority/server, modules/files/server, modules/learning/server, modules/legal/server, modules/manufacturing/server, modules/marketing/server, modules/people-payroll/server, modules/projects/server, modules/sales/server, modules/work-projection/server, platform/composition.
- Naming: lib `erpx_commercial_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 145 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/commercial/README.md` exists with 6 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/commercial/server/src/adapters/usage_report.rs (2751), modules/commercial/server/src/application/usage_projection.rs (1272), modules/commercial/server/src/application/capability_decision.rs (961).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/crm/server` — `erpx-crm-server`

- Owner: `crm` (`module:crm`), kind `backend`, classification `layer_first`.
- Current location: `modules/crm/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/crm/server/src/lib.rs.
- Size: 139 `.rs` files on disk under `src/`, 139 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (2): adapters:native_lane_29 (1), public:rules (0). Flat layers without workflow dirs: 2.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 8 entries; internal resolved: erpx-identity-access-server, erpx-platform-runtime-server, erpx-platform-shared-server. External/non-member: 5; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; modules/marketing/server, platform/composition.
- Naming: lib `erpx_crm_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 300 lexical test attributes in reachable files; 2 on-disk test files: modules/crm/server/tests/crm-route-compat.test.rs, modules/crm/server/tests/crm-work-http.test.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/crm/README.md` exists with 4 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/crm/server/src/adapters/native_read_analytics_sql.rs (3343), modules/crm/server/src/adapters/leads_native.rs (1644), modules/crm/server/src/adapters/native_read_sql.rs (1210).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/customer-360/server` — `erpx-customer-360-server`

- Owner: `customer-360` (`module:customer-360`), kind `backend`, classification `layer_first`.
- Current location: `modules/customer-360/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/customer-360/server/src/lib.rs.
- Size: 75 `.rs` files on disk under `src/`, 75 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (1): adapters:native_lane_37 (1). Flat layers without workflow dirs: 3.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 8 entries; internal resolved: erpx-identity-access-server, erpx-platform-runtime-server, erpx-platform-shared-server. External/non-member: 5; unresolved: 0.
- Dependencies in (reverse callers, production edges): 1; platform/composition.
- Naming: lib `erpx_customer_360_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 143 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/customer-360/README.md` exists with 3 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/customer-360/server/src/adapters/portal_attachments_http.rs (1411), modules/customer-360/server/src/adapters/portal_attachments_backend.rs (1403), modules/customer-360/server/src/application/portal_attachments.rs (1203).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/customer-authority/server` — `erpx-customer-authority-server`

- Owner: `customer-authority` (`module:customer-authority`), kind `backend`, classification `layer_first`.
- Current location: `modules/customer-authority/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/customer-authority/server/src/lib.rs.
- Size: 95 `.rs` files on disk under `src/`, 95 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (1): adapters:native_lane_35 (1). Flat layers without workflow dirs: 3.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 16 entries; internal resolved: erpx-commercial-server, erpx-identity-access-server, erpx-platform-runtime-server, erpx-platform-shared-server. External/non-member: 12; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; modules/work-projection/server, platform/composition.
- Naming: lib `erpx_customer_authority_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 160 lexical test attributes in reachable files; 2 on-disk test files: modules/customer-authority/server/tests/executive.test.rs, modules/customer-authority/server/tests/portal_binding.test.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/customer-authority/README.md` exists with 3 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/customer-authority/server/src/adapters/owner_read_sql.rs (1368), modules/customer-authority/server/src/adapters/access_http.rs (1153), modules/customer-authority/server/src/adapters/portal_binding_backend.rs (1102).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/ecommerce/server` — `erpx-ecommerce-server`

- Owner: `ecommerce` (`module:ecommerce`), kind `backend`, classification `layer_first`.
- Current location: `modules/ecommerce/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/ecommerce/server/src/lib.rs.
- Size: 91 `.rs` files on disk under `src/`, 91 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (6): adapters:native_checkout_detail (6), adapters:native_detail_links (5), adapters:native_exec_metric (5), adapters:native_lane_39 (6), adapters:native_listing_detail (5), adapters:native_review_record (5). Flat layers without workflow dirs: 6.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 7 entries; internal resolved: erpx-platform-runtime-server, erpx-platform-shared-server. External/non-member: 5; unresolved: 0.
- Dependencies in (reverse callers, production edges): 1; platform/composition.
- Naming: lib `erpx_ecommerce_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 209 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/ecommerce/README.md` exists with 5 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/ecommerce/server/src/adapters/ecommerce_cart_http.rs (2602), modules/ecommerce/server/src/adapters/ecommerce_route_command_http.rs (1256), modules/ecommerce/server/src/domain/cart.rs (1169).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/field-service/server` — `erpx-field-service-server`

- Owner: `field-service` (`module:field-service`), kind `backend`, classification `layer_first`.
- Current location: `modules/field-service/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/field-service/server/src/lib.rs.
- Size: 93 `.rs` files on disk under `src/`, 93 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (2): adapters:native_lane_39 (1), adapters:parts (7). Flat layers without workflow dirs: 3.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 15 entries; internal resolved: erpx-identity-access-server, erpx-inventory-server, erpx-platform-runtime-server, erpx-platform-shared-server, erpx-workflow-server. External/non-member: 10; unresolved: 0.
- Dependencies in (reverse callers, production edges): 3; modules/operations/server, modules/work-projection/server, platform/composition.
- Naming: lib `erpx_field_service_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 94 lexical test attributes in reachable files; 3 on-disk test files: modules/field-service/server/tests/executive_http.rs, modules/field-service/server/tests/record_purchases.rs, modules/field-service/server/tests/workspace_detail_http.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/field-service/README.md` exists with 3 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/field-service/server/src/adapters/parts_wire.rs (1162), modules/field-service/server/src/adapters/workspace_detail_http.rs (961), modules/field-service/server/src/adapters/reservation_read.rs (926).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/files/server` — `erpx-files-server`

- Owner: `files` (`module:files`), kind `backend`, classification `layer_first`.
- Current location: `modules/files/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/files/server/src/adapters/preview_cli.rs, modules/files/server/src/lib.rs.
- Size: 371 `.rs` files on disk under `src/`, 369 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (12): adapters:attachment_http (2), adapters:native_lane_21 (5), adapters:native_lane_22 (5), adapters:native_media_publications (6), adapters:native_r3_media_commands (5), application/commands:attachment_bind (2), application/commands:attachment_upload (2), domain:attachment_policy (3), domain:attachments (0), public:attachments (0), public:contracts (0), public:rules (0). Flat layers without workflow dirs: 4.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 30 entries; internal resolved: erpx-benefits-server, erpx-collaboration-server, erpx-commercial-server, erpx-finance-server, erpx-identity-access-server, erpx-learning-server, erpx-organization-server, erpx-platform-runtime-server, erpx-platform-shared-server, erpx-projects-server, erpx-records-server, erpx-workflow-server. External/non-member: 18; unresolved: 0.
- Dependencies in (reverse callers, production edges): 6; modules/legal/server, modules/platform-administration/server, modules/procurement/server, modules/quality/server, modules/work-projection/server, platform/composition.
- Naming: lib `erpx_files_server` (source `cargo_default`, has_lib=true); bins: erpx-preview-tool-fixture, erpx-render-preview.
- Tests: 878 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/files/README.md` exists with 6 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/files/server/src/adapters/attachment_http.rs (4663), modules/files/server/src/domain/finance_operations_policy.rs (3096), modules/files/server/src/adapters/portal_attachment_authority.rs (2872).
- Member gaps: unresolved=true; kinds: crate_root_outside_workspace, layer_flat_files_beside_workflows. Named gap: crate-root path outside workspace (see workspace gaps).

### `modules/finance/server` — `erpx-finance-server`

- Owner: `finance` (`module:finance`), kind `backend`, classification `mixed`.
- Current location: `modules/finance/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/finance/server/src/lib.rs.
- Size: 639 `.rs` files on disk under `src/`, 639 reachable from crate roots.
- Feature `invoices` (`modules/finance/server/src/invoices`, 2 files): operations (lexical, capped) editable, owns, replay, scoped, voided. Full operation/file lists are in the generated JSON.
- Layer workflows (12): adapters:finance_root_aggregate (5), adapters:native_lane_2 (5), adapters:native_lane_3 (7), adapters:native_lane_4 (5), adapters:native_lane_5 (5), adapters:native_lane_6 (5), adapters:native_lane_7 (5), adapters:postgres_journal_review (7), adapters/native_lane_1:doc_preview (5), application:finance_catchall (1), domain:finance_catchall (1), public:rules (0). Flat layers without workflow dirs: 7.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 25 entries; internal resolved: erpx-assets-server, erpx-collaboration-server, erpx-commerce-server, erpx-field-service-server, erpx-platform-administration-server, erpx-platform-runtime-server, erpx-platform-shared-server, erpx-workflow-server. External/non-member: 17; unresolved: 0.
- Dependencies in (reverse callers, production edges): 3; modules/talent/server, modules/work-projection/server, platform/composition.
- Naming: lib `erpx_finance_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 1648 lexical test attributes in reachable files; 7 on-disk test files: modules/finance/server/tests/asset_accounting_postgres.test.rs, modules/finance/server/tests/finance_billing_correction_postgres.test.rs, modules/finance/server/tests/finance_chart_accounts_postgres.test.rs, modules/finance/server/tests/finance_refund_workspace_postgres.test.rs, modules/finance/server/tests/finance_statement_package_postgres.test.rs, modules/finance/server/tests/money_transaction_rollback_postgres.test.rs, modules/finance/server/tests/support.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/finance/README.md` exists with 5 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/finance/server/src/adapters/native_finance_read_sql.rs (27744), modules/finance/server/src/adapters/finance_billing_correction_command.rs (4516), modules/finance/server/src/adapters/finance_asset_policy_command.rs (3899).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/identity-access/server` — `erpx-identity-access-server`

- Owner: `identity-access` (`module:identity-access`), kind `backend`, classification `layer_first`.
- Current location: `modules/identity-access/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/identity-access/server/src/lib.rs.
- Size: 384 `.rs` files on disk under `src/`, 380 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (8): adapters:field_sharing_postgres (3), adapters:native_lane_10 (5), adapters:native_lane_11 (5), adapters:native_lane_12 (5), adapters:native_lane_44 (6), adapters:native_lane_45 (5), adapters:native_lane_46 (5), public:rules (0). Flat layers without workflow dirs: 7.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 42 entries; internal resolved: erpx-crm-server, erpx-manage-erpx-server, erpx-organization-server, erpx-people-payroll-server, erpx-platform-runtime-server, erpx-platform-shared-server, erpx-workflow-server. External/non-member: 35; unresolved: 0.
- Dependencies in (reverse callers, production edges): 15; modules/collaboration/server, modules/crm/server, modules/customer-360/server, modules/customer-authority/server, modules/field-service/server, modules/files/server, modules/legal/server, modules/maintenance/server, modules/manufacturing/server, modules/operations/server, modules/platform-administration/server, modules/procurement/server, +3 more.
- Naming: lib `erpx_identity_access_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 1196 lexical test attributes in reachable files; 7 on-disk test files: modules/identity-access/server/tests/collaboration_mention_principals.rs, modules/identity-access/server/tests/directory_operations_read.rs, modules/identity-access/server/tests/iam_console.rs, modules/identity-access/server/tests/iam_overview_sources.rs, modules/identity-access/server/tests/member_directory.rs, modules/identity-access/server/tests/restore_revocations_cli_postgres.rs, modules/identity-access/server/tests/work_context_postgres_login.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/identity-access/README.md` exists with 6 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/identity-access/server/src/application/field_sharing.rs (7975), modules/identity-access/server/src/domain/field_sharing.rs (7305), modules/identity-access/server/src/adapters/control_read_plan.rs (6559).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/inventory/server` — `erpx-inventory-server`

- Owner: `inventory` (`module:inventory`), kind `backend`, classification `layer_first`.
- Current location: `modules/inventory/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/inventory/server/src/lib.rs.
- Size: 263 `.rs` files on disk under `src/`, 260 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (19): adapters:native_count_reads (5), adapters:native_initial_physical_commands (4), adapters:native_initial_physical_reads (5), adapters:native_inventory_detail_reads (4), adapters:native_landed_cost_detail (4), adapters:native_landed_options (6), adapters:native_lane_17 (5), adapters:native_lane_18 (5), adapters:native_r3_initial_stock_detail (5), adapters:native_reorder_reads (4), adapters:native_service_count_dispatch (3), adapters:native_service_spares (5), +7 more. Flat layers without workflow dirs: 4.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 13 entries; internal resolved: erpx-commerce-server, erpx-finance-server, erpx-platform-runtime-server, erpx-platform-shared-server, erpx-quality-server, erpx-workflow-server. External/non-member: 7; unresolved: 0.
- Dependencies in (reverse callers, production edges): 3; modules/field-service/server, modules/maintenance/server, platform/composition.
- Naming: lib `erpx_inventory_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 457 lexical test attributes in reachable files; 8 on-disk test files: modules/inventory/server/tests/count_page_postgres.rs, modules/inventory/server/tests/options_postgres.rs, modules/inventory/server/tests/plan_execute_postgres.rs, modules/inventory/server/tests/plan_execute_postgres/core.rs, modules/inventory/server/tests/plan_execute_postgres/empty_modules.rs, modules/inventory/server/tests/plan_execute_postgres/fixture.rs, modules/inventory/server/tests/plan_execute_postgres/guard.rs, modules/inventory/server/tests/plan_execute_postgres/transit.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/inventory/README.md` exists with 5 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/inventory/server/src/adapters/native_command_sql.rs (5967), modules/inventory/server/src/adapters/native_initial_physical_reads/application.rs (2703), modules/inventory/server/src/adapters/native_command_http/tests/guard.rs (1940).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/learning/server` — `erpx-learning-server`

- Owner: `learning` (`module:learning`), kind `backend`, classification `layer_first`.
- Current location: `modules/learning/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/learning/server/src/lib.rs.
- Size: 34 `.rs` files on disk under `src/`, 34 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (1): adapters:native_lane_31 (5). Flat layers without workflow dirs: 4.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 11 entries; internal resolved: erpx-benefits-server, erpx-commercial-server, erpx-platform-runtime-server, erpx-platform-shared-server, erpx-workflow-server. External/non-member: 6; unresolved: 0.
- Dependencies in (reverse callers, production edges): 3; modules/files/server, modules/work-projection/server, platform/composition.
- Naming: lib `erpx_learning_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 117 lexical test attributes in reachable files; 2 on-disk test files: modules/learning/server/tests/learning-plan-postgres.test.rs, modules/learning/server/tests/learning-route-compat.test.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/learning/README.md` exists with 4 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/learning/server/src/application/learning.rs (2215), modules/learning/server/src/adapters/learning_http.rs (2186), modules/learning/server/src/domain/learning.rs (2041).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/legal/server` — `erpx-legal-server`

- Owner: `legal` (`module:legal`), kind `backend`, classification `layer_first`.
- Current location: `modules/legal/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/legal/server/src/adapters/document_cli.rs, modules/legal/server/src/lib.rs, modules/legal/server/src/main.rs.
- Size: 248 `.rs` files on disk under `src/`, 248 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (12): adapters:document_docx (1), adapters:document_readiness (1), adapters:native_lane_26 (5), adapters:native_processing_status (5), adapters:native_r3_legal_portal (7), adapters:native_r3_runtime_health (5), adapters:native_rule_impact (5), adapters:pdf_process (1), adapters/pdf_validation:crl (1), public:legal (0), public:native (0), public:rules (0). Flat layers without workflow dirs: 6.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 32 entries; internal resolved: erpx-commercial-server, erpx-files-server, erpx-identity-access-server, erpx-platform-runtime-server, erpx-platform-shared-server. External/non-member: 27; unresolved: 0.
- Dependencies in (reverse callers, production edges): 1; platform/composition.
- Naming: lib `erpx_legal_server` (source `cargo_default`, has_lib=true); bins: erpx-extract-document, erpx-validate-pdf.
- Tests: 645 lexical test attributes in reachable files; 1 on-disk test files: modules/legal/server/tests/legal_destruction_fence_postgres.test.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/legal/README.md` exists with 3 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/legal/server/src/adapters/native_read_plan.rs (5941), modules/legal/server/src/adapters/native_r3_legal_portal/application.rs (4869), modules/legal/server/src/adapters/native_r3_legal_portal/postgres.rs (3598).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/maintenance/server` — `erpx-maintenance-server`

- Owner: `maintenance` (`module:maintenance`), kind `backend`, classification `layer_first`.
- Current location: `modules/maintenance/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/maintenance/server/src/lib.rs.
- Size: 67 `.rs` files on disk under `src/`, 67 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (4): adapters:native_lane_36 (5), adapters:native_org_nodes (5), adapters:native_owner_options (5), adapters:work_source (4). Flat layers without workflow dirs: 4.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 13 entries; internal resolved: erpx-assets-server, erpx-identity-access-server, erpx-inventory-server, erpx-platform-runtime-server, erpx-platform-shared-server, erpx-workflow-server. External/non-member: 7; unresolved: 0.
- Dependencies in (reverse callers, production edges): 3; modules/operations/server, modules/work-projection/server, platform/composition.
- Naming: lib `erpx_maintenance_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 117 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/maintenance/README.md` exists with 5 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/maintenance/server/src/adapters/http.rs (2290), modules/maintenance/server/src/adapters/preventive_plan.rs (1169), modules/maintenance/server/src/adapters/plan_execute.rs (1067).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/manage-erpx/server` — `erpx-manage-erpx-server`

- Owner: `manage-erpx` (`module:manage-erpx`), kind `backend`, classification `layer_first`.
- Current location: `modules/manage-erpx/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/manage-erpx/server/src/lib.rs.
- Size: 69 `.rs` files on disk under `src/`, 69 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (3): adapters:beta_catchall (5), adapters:beta_settings (5), adapters:native_lane_34 (5). Flat layers without workflow dirs: 4.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 8 entries; internal resolved: erpx-platform-runtime-server, erpx-platform-shared-server. External/non-member: 6; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; modules/identity-access/server, platform/composition.
- Naming: lib `erpx_manage_erpx_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 171 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/manage-erpx/README.md` exists with 6 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/manage-erpx/server/src/adapters/beta_http_backend.rs (1104), modules/manage-erpx/server/src/adapters/beta_catchall/http.rs (1069), modules/manage-erpx/server/src/adapters/beta_http_owners.rs (1038).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/manufacturing/server` — `erpx-manufacturing-server`

- Owner: `manufacturing` (`module:manufacturing`), kind `backend`, classification `mixed`.
- Current location: `modules/manufacturing/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/manufacturing/server/src/lib.rs.
- Size: 103 `.rs` files on disk under `src/`, 103 reachable from crate roots.
- Feature `executive_metric` (`modules/manufacturing/server/src/executive_metric`, 3 files): operations (lexical, capped) definition, exec_kind, exec_plan, has_executive_projection, history_granted, id, parse, read_plan_invalid, source_args, source_definition. Full operation/file lists are in the generated JSON.
- Layer workflows (2): adapters:native_lane_28 (5), public:rules (0). Flat layers without workflow dirs: 3.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 11 entries; internal resolved: erpx-commerce-server, erpx-commercial-server, erpx-identity-access-server, erpx-planning-server, erpx-platform-runtime-server, erpx-platform-shared-server. External/non-member: 5; unresolved: 0.
- Dependencies in (reverse callers, production edges): 1; platform/composition.
- Naming: lib `erpx_manufacturing_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 356 lexical test attributes in reachable files; 3 on-disk test files: modules/manufacturing/server/tests/record_reads.rs, modules/manufacturing/server/tests/rust-posting-setup-http.test.rs, modules/manufacturing/server/tests/rust-production-order-command-http.test.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/manufacturing/README.md` exists with 2 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/manufacturing/server/src/public/native_command.rs (3568), modules/manufacturing/server/src/adapters/production_order_command_executor.rs (2584), modules/manufacturing/server/src/adapters/production_subtrees_http.rs (1750).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/marketing/server` — `erpx-marketing-server`

- Owner: `marketing` (`module:marketing`), kind `backend`, classification `layer_first`.
- Current location: `modules/marketing/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/marketing/server/src/lib.rs.
- Size: 93 `.rs` files on disk under `src/`, 93 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (6): adapters:lead_candidate_use_cases (2), adapters:native_lane_40 (5), adapters:native_public_form (5), adapters:native_public_marketing (3), adapters:native_public_presentation (5), adapters:native_public_submission (6). Flat layers without workflow dirs: 4.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 11 entries; internal resolved: erpx-commercial-server, erpx-crm-server, erpx-platform-runtime-server, erpx-platform-shared-server, erpx-workflow-server. External/non-member: 6; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; modules/work-projection/server, platform/composition.
- Naming: lib `erpx_marketing_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 234 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/marketing/README.md` exists with 3 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/marketing/server/src/public/native_read.rs (2952), modules/marketing/server/src/adapters/native_r3_marketing.rs (2530), modules/marketing/server/src/domain/lead_candidate.rs (1453).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/operations/server` — `erpx-operations-server`

- Owner: `operations` (`module:operations`), kind `backend`, classification `layer_first`.
- Current location: `modules/operations/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/operations/server/src/lib.rs.
- Size: 123 `.rs` files on disk under `src/`, 123 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (9): adapters:native_lane_28 (6), adapters:native_operations_queue_read (5), adapters:native_r3_handover_ack (3), adapters:native_r3_handover_ack_write (3), adapters:native_r3_handover_view (3), adapters:native_routines_detail_read (3), adapters:native_routines_read (3), adapters:native_task_projection_source (5), public:rules (0). Flat layers without workflow dirs: 4.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 24 entries; internal resolved: erpx-agent-server, erpx-assets-server, erpx-collaboration-server, erpx-commerce-server, erpx-field-service-server, erpx-identity-access-server, erpx-maintenance-server, erpx-people-payroll-server, erpx-platform-runtime-server, erpx-platform-shared-server, erpx-pms-server, erpx-pos-server, +2 more. External/non-member: 10; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; modules/work-projection/server, platform/composition.
- Naming: lib `erpx_operations_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 282 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/operations/README.md` exists with 3 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/operations/server/src/adapters/native_operations_read_sql.rs (281872), modules/operations/server/src/application/staff_tasks.rs (2433), modules/operations/server/src/adapters/staff_tasks.rs (1606).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/organization/server` — `erpx-organization-server`

- Owner: `organization` (`module:organization`), kind `backend`, classification `layer_first`.
- Current location: `modules/organization/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/organization/server/src/lib.rs.
- Size: 145 `.rs` files on disk under `src/`, 145 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (7): adapters:native_acceptance_read (5), adapters:native_default_pay (5), adapters:native_draft_read (5), adapters:native_lane_23 (5), adapters:native_lane_24 (5), adapters:native_spending_template (5), public:rules (0). Flat layers without workflow dirs: 4.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 11 entries; internal resolved: erpx-brand-server, erpx-people-payroll-server, erpx-platform-runtime-server, erpx-platform-shared-server, erpx-workflow-server. External/non-member: 6; unresolved: 0.
- Dependencies in (reverse callers, production edges): 6; modules/collaboration/server, modules/files/server, modules/identity-access/server, modules/platform-administration/server, modules/work-projection/server, platform/composition.
- Naming: lib `erpx_organization_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 327 lexical test attributes in reachable files; 1 on-disk test files: modules/organization/server/tests/native_double_post_postgres.test.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/organization/README.md` exists with 3 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/organization/server/src/adapters/organization_owner_write.rs (5232), modules/organization/server/src/adapters/postgres_organization_nodes.rs (2489), modules/organization/server/src/adapters/authority_writes.rs (2083).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/people-payroll/server` — `erpx-people-payroll-server`

- Owner: `people-payroll` (`module:people-payroll`), kind `backend`, classification `layer_first`.
- Current location: `modules/people-payroll/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/people-payroll/server/src/lib.rs.
- Size: 524 `.rs` files on disk under `src/`, 522 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (53): adapters:holding_directory (5), adapters:native_lane_10 (5), adapters:native_lane_6 (5), adapters:native_lane_7 (5), adapters:native_lane_8 (5), adapters:native_leave_calendar (5), adapters:native_pay_group_options (5), adapters:native_people_list (5), adapters:native_r3_evaluation (5), adapters:native_r3_expenses (9), adapters:native_r3_hire_handoff_pay_group (6), adapters:native_r3_hr_settings (5), +41 more. Flat layers without workflow dirs: 7.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 24 entries; internal resolved: erpx-benefits-server, erpx-collaboration-server, erpx-commercial-server, erpx-identity-access-server, erpx-organization-server, erpx-platform-runtime-server, erpx-platform-shared-server, erpx-records-server, erpx-workflow-server. External/non-member: 14; unresolved: 0.
- Dependencies in (reverse callers, production edges): 7; modules/identity-access/server, modules/operations/server, modules/organization/server, modules/projects/server, modules/sales/server, modules/work-projection/server, platform/composition.
- Naming: lib `erpx_people_payroll_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 1297 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/people-payroll/README.md` exists with 3 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/people-payroll/server/src/adapters/native_read_sql.rs (11974), modules/people-payroll/server/src/domain/payroll_run.rs (3854), modules/people-payroll/server/src/adapters/native_r3_learning_worker_startup/pg_backend.rs (3595).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/planning/server` — `erpx-planning-server`

- Owner: `planning` (`module:planning`), kind `backend`, classification `layer_first`.
- Current location: `modules/planning/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/planning/server/src/lib.rs.
- Size: 49 `.rs` files on disk under `src/`, 49 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (1): adapters:native_lane_36 (5). Flat layers without workflow dirs: 4.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 9 entries; internal resolved: erpx-platform-runtime-server, erpx-platform-shared-server. External/non-member: 7; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; modules/manufacturing/server, platform/composition.
- Naming: lib `erpx_planning_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 112 lexical test attributes in reachable files; 3 on-disk test files: modules/planning/server/tests/package_obligations.test.rs, modules/planning/server/tests/package_obligations_postgres.test.rs, modules/planning/server/tests/plan_execute_postgres.test.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/planning/README.md` exists with 4 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/planning/server/src/public/read_source.rs (2643), modules/planning/server/src/adapters/scenario.rs (1340), modules/planning/server/src/adapters/native_lane_36/postgres.rs (1171).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/platform-administration/server` — `erpx-platform-administration-server`

- Owner: `platform-administration` (`module:platform-administration`), kind `backend`, classification `layer_first`.
- Current location: `modules/platform-administration/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/platform-administration/server/src/lib.rs.
- Size: 107 `.rs` files on disk under `src/`, 107 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (5): adapters:native_lane_33 (5), adapters:native_platform_usage (5), adapters:native_release_acceptance_read (5), adapters:native_release_acceptance_write (5), adapters:native_system_evidence (7). Flat layers without workflow dirs: 6.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 14 entries; internal resolved: erpx-files-server, erpx-identity-access-server, erpx-organization-server, erpx-platform-runtime-server, erpx-platform-shared-server. External/non-member: 9; unresolved: 0.
- Dependencies in (reverse callers, production edges): 3; modules/finance/server, modules/pms/server, platform/composition.
- Naming: lib `erpx_platform_administration_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 174 lexical test attributes in reachable files; 3 on-disk test files: modules/platform-administration/server/tests/native_pms_rollout_guards.rs, modules/platform-administration/server/tests/native_release_acceptance_write.rs, modules/platform-administration/server/tests/native_system_evidence.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/platform-administration/README.md` exists with 1 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/platform-administration/server/src/adapters/platform_postgres.rs (1463), modules/platform-administration/server/src/adapters/platform_http.rs (1315), modules/platform-administration/server/src/domain/platform_operations.rs (1204).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/pms/server` — `erpx-pms-server`

- Owner: `pms` (`module:pms`), kind `backend`, classification `layer_first`.
- Current location: `modules/pms/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/pms/server/src/lib.rs.
- Size: 221 `.rs` files on disk under `src/`, 218 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (5): adapters:native_lane_19 (5), adapters:native_lane_20 (5), adapters/pms_work:tests (0), public:pms (0), public:rules (0). Flat layers without workflow dirs: 6.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 13 entries; internal resolved: erpx-platform-administration-server, erpx-platform-runtime-server, erpx-platform-shared-server. External/non-member: 10; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; modules/operations/server, platform/composition.
- Naming: lib `erpx_pms_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 848 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/pms/README.md` exists with 1 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/pms/server/src/application/booking.rs (11344), modules/pms/server/src/adapters/pms_http.rs (6002), modules/pms/server/src/domain/import_simulate.rs (5953).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/pos/server` — `erpx-pos-server`

- Owner: `pos` (`module:pos`), kind `backend`, classification `layer_first`.
- Current location: `modules/pos/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/pos/server/src/lib.rs.
- Size: 148 `.rs` files on disk under `src/`, 148 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (5): adapters:native_customer_search (5), adapters:native_lane_25 (5), adapters:native_room_charges (5), public:native (0), public:rules (0). Flat layers without workflow dirs: 3.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 14 entries; internal resolved: erpx-platform-runtime-server, erpx-platform-shared-server, erpx-workflow-server. External/non-member: 11; unresolved: 0.
- Dependencies in (reverse callers, production edges): 3; modules/commerce/server, modules/operations/server, platform/composition.
- Naming: lib `erpx_pos_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 412 lexical test attributes in reachable files; 10 on-disk test files: modules/pos/server/tests/exact_pos_http.rs, modules/pos/server/tests/exception_commands.rs, modules/pos/server/tests/missing_routes_http.rs, modules/pos/server/tests/owner_write_execute_http.rs, modules/pos/server/tests/record_reads.rs, modules/pos/server/tests/room_charge_commands.rs, modules/pos/server/tests/settlement_map_match.rs, modules/pos/server/tests/settlement_refresh.rs, modules/pos/server/tests/startup_commands_http.rs, modules/pos/server/tests/workspace_modes.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/pos/README.md` exists with 3 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/pos/server/src/application/commands.rs (9911), modules/pos/server/src/domain/commands.rs (5492), modules/pos/server/src/adapters/commands.rs (4678).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/procurement/server` — `erpx-procurement-server`

- Owner: `procurement` (`module:procurement`), kind `backend`, classification `layer_first`.
- Current location: `modules/procurement/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/procurement/server/src/lib.rs.
- Size: 103 `.rs` files on disk under `src/`, 102 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (2): adapters:native_lane_27 (1), public:native (0). Flat layers without workflow dirs: 2.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 13 entries; internal resolved: erpx-collaboration-server, erpx-commerce-server, erpx-files-server, erpx-identity-access-server, erpx-platform-runtime-server, erpx-platform-shared-server, erpx-records-server, erpx-workflow-server. External/non-member: 5; unresolved: 0.
- Dependencies in (reverse callers, production edges): 1; platform/composition.
- Naming: lib `erpx_procurement_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 224 lexical test attributes in reachable files; 8 on-disk test files: modules/procurement/server/tests/rust-planned-write-postgres.test.rs, modules/procurement/server/tests/rust-rfq-http.test.rs, modules/procurement/server/tests/rust-rfq-standalone-postgres.test.rs, modules/procurement/server/tests/rust-rfq-write-parity.test.rs, modules/procurement/server/tests/rust-supplier-bill-command-http.test.rs, modules/procurement/server/tests/rust-supplier-bill-id-http.test.rs, modules/procurement/server/tests/rust-supplier-bill-workspace-http.test.rs, modules/procurement/server/tests/rust-supplier-payment-read.test.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/procurement/README.md` exists with 3 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/procurement/server/src/adapters/native_read_sql.rs (4406), modules/procurement/server/src/application/native_r3_rfq.rs (1943), modules/procurement/server/src/domain/native_r3_rfq.rs (1249).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/projects/server` — `erpx-projects-server`

- Owner: `projects` (`module:projects`), kind `backend`, classification `layer_first`.
- Current location: `modules/projects/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/projects/server/src/lib.rs.
- Size: 111 `.rs` files on disk under `src/`, 111 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (3): adapters:native_lane_27 (5), public:native (0), public:rules (0). Flat layers without workflow dirs: 3.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 10 entries; internal resolved: erpx-commercial-server, erpx-files-server, erpx-people-payroll-server, erpx-platform-runtime-server, erpx-platform-shared-server. External/non-member: 5; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; modules/files/server, platform/composition.
- Naming: lib `erpx_projects_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 254 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/projects/README.md` exists with 3 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/projects/server/src/adapters/native_read_sql.rs (4565), modules/projects/server/src/adapters/project_actuals_http.rs (1571), modules/projects/server/src/adapters/project_attachment_read_http.rs (1323).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/quality/server` — `erpx-quality-server`

- Owner: `quality` (`module:quality`), kind `backend`, classification `mixed`.
- Current location: `modules/quality/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/quality/server/src/lib.rs.
- Size: 71 `.rs` files on disk under `src/`, 71 reachable from crate roots.
- Feature `evidence` (`modules/quality/server/src/evidence`, 3 files): operations (lexical, capped) base64url, date_millis, days_from_civil, decode_cursor, invalid, read_inspection_evidence, safe_id, valid_row, validate, value. Full operation/file lists are in the generated JSON.
- Layer workflows (3): adapters:native_lane_34 (1), adapters:native_quality_read (5), public:rules (0). Flat layers without workflow dirs: 2.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 13 entries; internal resolved: erpx-files-server, erpx-platform-runtime-server, erpx-platform-shared-server. External/non-member: 10; unresolved: 0.
- Dependencies in (reverse callers, production edges): 3; modules/inventory/server, modules/work-projection/server, platform/composition.
- Naming: lib `erpx_quality_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 117 lexical test attributes in reachable files; 2 on-disk test files: modules/quality/server/tests/quality_plan_execute_postgres.rs, modules/quality/server/tests/quality_work_context_backend_postgres.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/quality/README.md` exists with 4 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/quality/server/src/adapters/quality_http.rs (2372), modules/quality/server/src/adapters/native_quality_read_sql.rs (1771), modules/quality/server/src/adapters/quality_commands.rs (1748).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/records/server` — `erpx-records-server`

- Owner: `records` (`module:records`), kind `backend`, classification `mixed`.
- Current location: `modules/records/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/records/server/src/lib.rs.
- Size: 138 `.rs` files on disk under `src/`, 138 reachable from crate roots.
- Feature `native_command` (`modules/records/server/src/native_command`, 3 files): operations (lexical, capped) admit, execute_native_command, invalid, parse, plan, serialized_len, unavailable. Full operation/file lists are in the generated JSON.
- Layer workflows (3): adapters:native_department_override_read (5), adapters:native_employee_request_override_read (5), adapters:native_lane_35 (6). Flat layers without workflow dirs: 10.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 8 entries; internal resolved: erpx-platform-runtime-server, erpx-platform-shared-server, erpx-workflow-server. External/non-member: 5; unresolved: 0.
- Dependencies in (reverse callers, production edges): 6; modules/files/server, modules/operations/server, modules/people-payroll/server, modules/procurement/server, modules/work-projection/server, platform/composition.
- Naming: lib `erpx_records_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 302 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/records/README.md` exists with 3 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/records/server/src/adapters/record_registry_http.rs (2569), modules/records/server/src/adapters/request_access.rs (1900), modules/records/server/src/adapters/native_r3_self_service_summary.rs (1122).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/sales/server` — `erpx-sales-server`

- Owner: `sales` (`module:sales`), kind `backend`, classification `layer_first`.
- Current location: `modules/sales/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/sales/server/src/lib.rs.
- Size: 104 `.rs` files on disk under `src/`, 104 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (5): adapters:native_lane_30 (10), adapters:native_r3_followup_detail (6), adapters:native_r3_followup_workspace (6), adapters:native_r3_marketing (6), public:rules (0). Flat layers without workflow dirs: 3.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 15 entries; internal resolved: erpx-commercial-server, erpx-identity-access-server, erpx-people-payroll-server, erpx-platform-runtime-server, erpx-platform-shared-server. External/non-member: 10; unresolved: 0.
- Dependencies in (reverse callers, production edges): 1; platform/composition.
- Naming: lib `erpx_sales_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 213 lexical test attributes in reachable files; 1 on-disk test files: modules/sales/server/tests/record_reads.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/sales/README.md` exists with 7 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/sales/server/src/adapters/native_sales_read_sql.rs (1707), modules/sales/server/src/adapters/customer_followup_work.rs (1116), modules/sales/server/src/domain/price_lists.rs (1050).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/sessions/server` — `erpx-sessions-server`

- Owner: `sessions` (`module:sessions`), kind `backend`, classification `unresolved`.
- Current location: `modules/sessions/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/sessions/server/src/lib.rs.
- Size: 10 `.rs` files on disk under `src/`, 10 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 4.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 8 entries; internal resolved: erpx-platform-runtime-server, erpx-platform-shared-server. External/non-member: 6; unresolved: 0.
- Dependencies in (reverse callers, production edges): 0; none.
- Naming: lib `erpx_sessions_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 16 lexical test attributes in reachable files; 2 on-disk test files: modules/sessions/server/tests/session_postgres.rs, modules/sessions/server/tests/session_use_cases.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/sessions/README.md` exists with 4 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/sessions/server/src/adapters/postgres.rs (597), modules/sessions/server/src/domain/session.rs (446), modules/sessions/server/src/adapters/memory.rs (200).
- Member gaps: unresolved=true; kinds: no_workflow_boundaries. Named gap: no workflow boundaries detected.

### `modules/support/server` — `erpx-support-server`

- Owner: `support` (`module:support`), kind `backend`, classification `layer_first`.
- Current location: `modules/support/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/support/server/src/lib.rs.
- Size: 111 `.rs` files on disk under `src/`, 111 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (2): adapters:native_lane_31 (1), public:rules (0). Flat layers without workflow dirs: 2.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 9 entries; internal resolved: erpx-platform-runtime-server, erpx-platform-shared-server. External/non-member: 7; unresolved: 0.
- Dependencies in (reverse callers, production edges): 3; modules/operations/server, modules/work-projection/server, platform/composition.
- Naming: lib `erpx_support_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 242 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/support/README.md` exists with 7 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/support/server/src/adapters/support_work_ports.rs (3357), modules/support/server/src/adapters/native_support_read_sql.rs (2500), modules/support/server/src/adapters/support_ticket_purchase.rs (2247).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/talent/server` — `erpx-talent-server`

- Owner: `talent` (`module:talent`), kind `backend`, classification `layer_first`.
- Current location: `modules/talent/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/talent/server/src/lib.rs.
- Size: 70 `.rs` files on disk under `src/`, 70 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (5): adapters:native_lane_38 (1), adapters:native_talent_detail (3), adapters:native_talent_evidence (4), adapters:native_talent_owner_read (4), public:rules (0). Flat layers without workflow dirs: 2.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 8 entries; internal resolved: erpx-finance-server, erpx-platform-runtime-server, erpx-platform-shared-server. External/non-member: 5; unresolved: 0.
- Dependencies in (reverse callers, production edges): 1; platform/composition.
- Naming: lib `erpx_talent_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 139 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/talent/README.md` exists with 5 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/talent/server/src/adapters/native_talent_read_sql.rs (2606), modules/talent/server/src/adapters/requisition_http.rs (1435), modules/talent/server/src/adapters/talent_dispatcher_http.rs (1302).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/work-projection/server` — `erpx-work-projection-server`

- Owner: `work-projection` (`module:work-projection`), kind `backend`, classification `layer_first`.
- Current location: `modules/work-projection/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/work-projection/server/src/lib.rs.
- Size: 180 `.rs` files on disk under `src/`, 180 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (6): adapters:native_lane_29 (5), adapters:native_r3_page_layouts_read (5), domain:calendar (0), public:calendar (0), public:native (0), public:rules (0). Flat layers without workflow dirs: 3.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 28 entries; internal resolved: erpx-benefits-server, erpx-collaboration-server, erpx-commercial-server, erpx-customer-authority-server, erpx-field-service-server, erpx-files-server, erpx-finance-server, erpx-identity-access-server, erpx-learning-server, erpx-maintenance-server, erpx-marketing-server, erpx-operations-server, +8 more. External/non-member: 8; unresolved: 0.
- Dependencies in (reverse callers, production edges): 1; platform/composition.
- Naming: lib `erpx_work_projection_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 587 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/work-projection/README.md` exists with 7 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/work-projection/server/src/adapters/work_snapshot_sources.rs (6442), modules/work-projection/server/src/adapters/account_switcher_launcher_ports.rs (5048), modules/work-projection/server/src/adapters/work_snapshot_read.rs (3102).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `modules/workflow/server` — `erpx-workflow-server`

- Owner: `workflow` (`module:workflow`), kind `backend`, classification `layer_first`.
- Current location: `modules/workflow/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: modules/workflow/server/src/lib.rs.
- Size: 209 `.rs` files on disk under `src/`, 209 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (2): adapters:native_lane_32 (5), public:native (0). Flat layers without workflow dirs: 3.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 10 entries; internal resolved: erpx-platform-runtime-server, erpx-platform-shared-server. External/non-member: 8; unresolved: 0.
- Dependencies in (reverse callers, production edges): 16; modules/agent/server, modules/brand/server, modules/commerce/server, modules/field-service/server, modules/files/server, modules/finance/server, modules/identity-access/server, modules/maintenance/server, modules/marketing/server, modules/organization/server, modules/people-payroll/server, modules/pos/server, +4 more.
- Naming: lib `erpx_workflow_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 1240 lexical test attributes in reachable files; 2 on-disk test files: modules/workflow/server/tests/flow_assign_postgres.test.rs, modules/workflow/server/tests/flow_record_actor_scope_postgres.test.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions). Pointer only: module guide `modules/workflow/README.md` exists with 6 `transaction` mention(s); no transaction boundary is claimed here.
- Hotspots (largest `.rs` by lines, size proxy only): modules/workflow/server/src/adapters/flow_resolution.rs (7976), modules/workflow/server/src/adapters/graph_run_postgres.rs (5408), modules/workflow/server/src/domain/graph_migration.rs (4180).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `platform/catalog` — `erpx-catalog`

- Owner: `platform/catalog` (`platform:platform/catalog`), kind `platform`, classification `not_applicable`.
- Current location: `platform/catalog`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: platform/catalog/src/lib.rs, platform/catalog/src/main.rs.
- Size: 9 `.rs` files on disk under `src/`, 9 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 7.
- Public interfaces: 34 crate-root exports; error::Error, error::TrustError, manifest::ChangeDecision, manifest::ChangeRejection, manifest::Dependency, manifest::Manifest, manifest::Migration, manifest::ProductId, +26 more (capped; crate-root lexical scope only).
- Dependencies out: 4 entries; internal resolved: none. External/non-member: 4; unresolved: 0.
- Dependencies in (reverse callers, production edges): 1; platform/composition.
- Naming: lib `erpx_catalog` (source `cargo_default`, has_lib=true); bins: erpx-catalog.
- Tests: 49 lexical test attributes in reachable files; 7 on-disk test files: platform/catalog/tests/catalog.rs, platform/catalog/tests/cli.rs, platform/catalog/tests/external_product.rs, platform/catalog/tests/persistence.rs, platform/catalog/tests/seal.rs, platform/catalog/tests/signing.rs, platform/catalog/tests/trust.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): platform/catalog/src/registry.rs (2274), platform/catalog/src/store.rs (765), platform/catalog/src/manifest.rs (742).
- Member gaps: unresolved=true; kinds: no_workflow_boundaries. Named gap: no workflow boundaries detected.

### `platform/client` — `erpx-client`

- Owner: `platform/client` (`platform:platform/client`), kind `platform`, classification `not_applicable`.
- Current location: `platform/client`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: platform/client/src/lib.rs.
- Size: 8 `.rs` files on disk under `src/`, 8 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 6.
- Public interfaces: 48 crate-root exports; BLITZ, DATE_INPUT_PLACEHOLDER, DATE_INPUT_TYPE, ApiMatch, fingerprint_matches, negotiate_api, negotiate_server_api, new_intent_nonce, +40 more (capped; crate-root lexical scope only).
- Dependencies out: 6 entries; internal resolved: none. External/non-member: 6; unresolved: 0.
- Dependencies in (reverse callers, production edges): 31; apps/launcher, platform/composition, platform/ui, products/account/ui, products/admin/ui-dioxus, products/agent/ui-dioxus, products/apps/ui-dioxus, products/assets/ui, products/booking/ui, products/commercial/ui, products/crm/ui, products/customer/ui, +19 more.
- Naming: lib `erpx_client` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 296 lexical test attributes in reachable files; 1 on-disk test files: platform/client/tests/http_inbox.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): platform/client/src/http.rs (6293), platform/client/src/lib.rs (2991), platform/client/src/outbox.rs (1889).
- Member gaps: unresolved=true; kinds: no_workflow_boundaries. Named gap: no workflow boundaries detected.

### `platform/composition` — `erpx-platform-composition`

- Owner: `platform/composition` (`platform:platform/composition`), kind `platform`, classification `not_applicable`.
- Current location: `platform/composition`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: platform/composition/src/cli.rs, platform/composition/src/lib.rs, platform/composition/src/main.rs.
- Size: 590 `.rs` files on disk under `src/`, 574 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 538.
- Public interfaces: 465 crate-root exports; run_cli, account_profile_public_http, account_r3, account_time_preference_http, agent_ai_gateway, agent_ai_providers, agent_ai_transport, agent_governance, +457 more (capped; crate-root lexical scope only).
- Dependencies out: 81 entries; internal resolved: erpx-admin-product-ui, erpx-agent-server, erpx-assets-product-ui, erpx-assets-server, erpx-benefits-server, erpx-billing-server, erpx-brand-server, erpx-catalog, erpx-client, erpx-collaboration-server, erpx-commerce-server, erpx-commercial-server, +37 more. External/non-member: 30; unresolved: 0.
- Dependencies in (reverse callers, production edges): 0; none.
- Naming: lib `erpx_platform_composition` (source `cargo_default`, has_lib=true); bins: erpx, erpx-files-scan-held-tool, erpx-server.
- Tests: 3647 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): platform/composition/src/private_development_api.rs (53286), platform/composition/src/pair_command_transport.rs (11695), platform/composition/src/native_lane_mounts.rs (8446).
- Member gaps: unresolved=true; kinds: crate_root_outside_workspace. Named gap: crate-root path outside workspace (see workspace gaps).

### `platform/contracts` — `erpx-contracts`

- Owner: `platform/contracts` (`platform:platform/contracts`), kind `platform`, classification `not_applicable`.
- Current location: `platform/contracts`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: platform/contracts/src/lib.rs.
- Size: 3 `.rs` files on disk under `src/`, 3 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 1.
- Public interfaces: 21 crate-root exports; workspace, workspace::MAX_BYTES, workspace::MAX_FIELD_LIST_ITEMS, workspace::MAX_FORM_FIELDS, workspace::MAX_ID_CHARS, workspace::MAX_LABEL_CHARS, workspace::MAX_NODES, workspace::MAX_PAGES, +13 more (capped; crate-root lexical scope only).
- Dependencies out: 2 entries; internal resolved: none. External/non-member: 2; unresolved: 0.
- Dependencies in (reverse callers, production edges): 3; modules/agent/server, platform/composition, platform/ui.
- Naming: lib `erpx_contracts` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 26 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): platform/contracts/src/workspace.rs (2288), platform/contracts/src/workspace/query.rs (266), platform/contracts/src/lib.rs (9).
- Member gaps: unresolved=true; kinds: no_workflow_boundaries. Named gap: no workflow boundaries detected.

### `platform/edge` — `erpx-edge`

- Owner: `platform/edge` (`platform:platform/edge`), kind `platform`, classification `not_applicable`.
- Current location: `platform/edge`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: platform/edge/src/lib.rs, platform/edge/src/main.rs.
- Size: 2 `.rs` files on disk under `src/`, 2 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 0.
- Public interfaces: 41 crate-root exports; ACCOUNT_HOST, ACCOUNT_NATIVE_PATHS, ACCOUNT_ORIGIN, ACCOUNT_RECOVERY_BUNDLE, ACCOUNT_RECOVERY_PATHS, CATALOG_VERIFY_PATH, EDGE_PROOF_HEADER, PRODUCT_COOKIE, +33 more (capped; crate-root lexical scope only).
- Dependencies out: 8 entries; internal resolved: erpx-platform-shared-server. External/non-member: 7; unresolved: 0.
- Dependencies in (reverse callers, production edges): 0; none.
- Naming: lib `erpx_edge` (source `cargo_default`, has_lib=true); bins: erpx-edge.
- Tests: 104 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): platform/edge/src/lib.rs (9614), platform/edge/src/main.rs (233).
- Member gaps: unresolved=true; kinds: no_workflow_boundaries. Named gap: no workflow boundaries detected.

### `platform/runtime/server` — `erpx-platform-runtime-server`

- Owner: `platform/runtime` (`platform:platform/runtime`), kind `platform`, classification `not_applicable`.
- Current location: `platform/runtime/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: platform/runtime/server/src/adapters/operator_readiness_main.rs, platform/runtime/server/src/lib.rs.
- Size: 105 `.rs` files on disk under `src/`, 105 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (14): adapters:db (0), adapters:executive (0), adapters:native-lane-33 (0), adapters:native_lane_33 (5), adapters:postgres (13), adapters:runtime (0), application:executive (0), domain:executive (0), public:db (0), public:executive (0), public:native (0), public:postgres (2), +2 more. Flat layers without workflow dirs: 0.
- Public interfaces: 1 crate-root exports; public (capped; crate-root lexical scope only).
- Dependencies out: 21 entries; internal resolved: erpx-platform-shared-server. External/non-member: 20; unresolved: 0.
- Dependencies in (reverse callers, production edges): 41; modules/agent/server, modules/assets/server, modules/benefits/server, modules/billing/server, modules/brand/server, modules/collaboration/server, modules/commerce/server, modules/commercial/server, modules/crm/server, modules/customer-360/server, modules/customer-authority/server, modules/ecommerce/server, +29 more.
- Naming: lib `erpx_platform_runtime_server` (source `cargo_default`, has_lib=true); bins: erpx-operator-readiness.
- Tests: 259 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): platform/runtime/server/src/adapters/http.rs (2007), platform/runtime/server/src/adapters/business_readiness.rs (1581), platform/runtime/server/src/adapters/executive_reads.rs (1508).
- Member gaps: unresolved=true; kinds: layer_flat_files_beside_workflows.

### `platform/shared/server` — `erpx-platform-shared-server`

- Owner: `platform/shared` (`platform:platform/shared`), kind `platform`, classification `not_applicable`.
- Current location: `platform/shared/server`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: platform/shared/server/src/lib.rs.
- Size: 13 `.rs` files on disk under `src/`, 13 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 5.
- Public interfaces: 2 crate-root exports; edge_identity, public (capped; crate-root lexical scope only).
- Dependencies out: 4 entries; internal resolved: none. External/non-member: 4; unresolved: 0.
- Dependencies in (reverse callers, production edges): 43; modules/agent/server, modules/assets/server, modules/benefits/server, modules/billing/server, modules/brand/server, modules/collaboration/server, modules/commerce/server, modules/commercial/server, modules/crm/server, modules/customer-360/server, modules/customer-authority/server, modules/ecommerce/server, +31 more.
- Naming: lib `erpx_platform_shared_server` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 4 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): platform/shared/server/src/edge_identity.rs (237), platform/shared/server/src/domain/source_record.rs (233), platform/shared/server/src/domain/identity.rs (190).
- Member gaps: unresolved=true; kinds: no_workflow_boundaries. Named gap: no workflow boundaries detected.

### `platform/ui` — `erpx-ui`

- Owner: `platform/ui` (`platform:platform/ui`), kind `platform`, classification `not_applicable`.
- Current location: `platform/ui`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: platform/ui/src/lib.rs.
- Size: 23 `.rs` files on disk under `src/`, 23 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 18.
- Public interfaces: 151 crate-root exports; graph_debugger, graph_editor, graph_preview, workspace_calendar, workspace_chart, workspace_kanban, workspace_table, account_recovery::AccountRecoveryPort, +143 more (capped; crate-root lexical scope only).
- Dependencies out: 32 entries; internal resolved: erpx-account-product-ui, erpx-admin-product-ui, erpx-agent-product-ui, erpx-apps-product-ui, erpx-assets-product-ui, erpx-booking-product-ui, erpx-client, erpx-commercial-product-ui, erpx-contracts, erpx-crm-product-ui, erpx-customer-product-ui, erpx-finance-product-ui, +18 more. External/non-member: 2; unresolved: 0.
- Dependencies in (reverse callers, production edges): 1; apps/launcher.
- Naming: lib `erpx_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 1317 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): platform/ui/src/foundation.rs (59611), platform/ui/src/workspace_renderer.rs (6285), platform/ui/src/graph_editor.rs (6050).
- Member gaps: unresolved=true; kinds: no_workflow_boundaries. Named gap: no workflow boundaries detected.

### `products/account/ui` — `erpx-account-product-ui`

- Owner: `account` (`product:account`), kind `product-ui`, classification `mixed`.
- Current location: `products/account/ui`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/account/ui/src/lib.rs.
- Size: 7 `.rs` files on disk under `src/`, 7 reachable from crate roots.
- Feature `session` (`products/account/ui/src/session`, 2 files): operations (lexical, capped) SignInRecord, continue_href, continue_label, signed_in_line. Full operation/file lists are in the generated JSON.
- Layer workflows (12): routes:account (0), routes:activate (0), routes:api (0), routes:forgot-password (0), routes:join (0), routes:legal-portal (0), routes:my-access (0), routes:my-profile (0), routes:reset-password (0), routes:security (0), routes:signup (0), routes:verify-email (0). Flat layers without workflow dirs: 3.
- Public interfaces: 275 crate-root exports; port, routes, screens, session, shared, port::AccessReceipt, port::AccessReviewCampaign, port::AccessReviewCancelInput, +267 more (capped; crate-root lexical scope only).
- Dependencies out: 4 entries; internal resolved: erpx-client. External/non-member: 2; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_account_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 237 lexical test attributes in reachable files; 2 on-disk test files: products/account/ui/tests/rendered_tests.rs, products/account/ui/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/account/ui/src/screens.rs (13569), products/account/ui/src/port.rs (8809), products/account/ui/src/routes.rs (2017).
- Member gaps: none flagged unresolved by the generator.

### `products/admin/ui-dioxus` — `erpx-admin-product-ui`

- Owner: `admin` (`product:admin`), kind `product-ui`, classification `unresolved`.
- Current location: `products/admin/ui-dioxus`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/admin/ui-dioxus/src/lib.rs.
- Size: 3 `.rs` files on disk under `src/`, 3 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 2.
- Public interfaces: 435 crate-root exports; AdminRoot, port, screens, port::AUTOMATION_CROSS_COMPANY_MANAGE, port::AUTOMATION_MANAGE_MODULE, port::Access, port::AccountInvitation, port::AdminError, +427 more (capped; crate-root lexical scope only).
- Dependencies out: 4 entries; internal resolved: erpx-client. External/non-member: 2; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_admin_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 211 lexical test attributes in reachable files; 2 on-disk test files: products/admin/ui-dioxus/tests/rendered_tests.rs, products/admin/ui-dioxus/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/admin/ui-dioxus/src/screens.rs (19114), products/admin/ui-dioxus/src/port.rs (17127), products/admin/ui-dioxus/src/lib.rs (182).
- Member gaps: unresolved=true; kinds: no_workflow_boundaries. Named gap: no workflow boundaries detected.

### `products/agent/ui-dioxus` — `erpx-agent-product-ui`

- Owner: `agent` (`product:agent`), kind `product-ui`, classification `feature_first`.
- Current location: `products/agent/ui-dioxus`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/agent/ui-dioxus/src/lib.rs.
- Size: 15 `.rs` files on disk under `src/`, 15 reachable from crate roots.
- Feature `evidence` (`products/agent/ui-dioxus/src/evidence.rs`, 1 files): operations (lexical, capped) InvocationEvidencePanel, invocation_line. Full operation/file lists are in the generated JSON.
- Feature `generate` (`products/agent/ui-dioxus/src/generate.rs`, 1 files): operations (lexical, capped) GeneratePanel, funding_line, generate_ready, initial_publish_ready, parse_count, published_menu, workspace_collect_nodes, workspace_definition_line, workspace_input, workspace_node_count, workspace_node_rows, workspace_page_rows, +2 more. Full operation/file lists are in the generated JSON.
- Feature `impact` (`products/agent/ui-dioxus/src/impact.rs`, 1 files): operations (lexical, capped) PermissionImpactPanel, access_change_line, affected_field_line, affected_fields_line, impact_headline, impact_reasons_line, impact_records_line. Full operation/file lists are in the generated JSON.
- Feature `menu` (`products/agent/ui-dioxus/src/menu.rs`, 1 files): operations (lexical, capped) EvidenceView, GenerateView, ImpactView, MenuEditor, ReviewView, SubmissionsView, eq. Full operation/file lists are in the generated JSON.
- Feature `review` (`products/agent/ui-dioxus/src/review.rs`, 1 files): operations (lexical, capped) PendingReviewPanel, decision_options, review_bound. Full operation/file lists are in the generated JSON.
- Feature `submissions` (`products/agent/ui-dioxus/src/submissions.rs`, 1 files): operations (lexical, capped) SubmissionsPanel, build_submission_values, date_ok, default_text, field_value_error, length_ok, long_submission_form, mint_workspace_nonce, nonce_after_workspace_error, numeric_ok, read_permitted, receipt_line, +13 more. Full operation/file lists are in the generated JSON.
- Layer workflows (0): none. Flat layers without workflow dirs: 3.
- Public interfaces: 83 crate-root exports; evidence, generate, impact, menu, port, review, screens, shared, +75 more (capped; crate-root lexical scope only).
- Dependencies out: 5 entries; internal resolved: erpx-client. External/non-member: 3; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_agent_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 92 lexical test attributes in reachable files; 0 on-disk test files: none.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/agent/ui-dioxus/src/port.rs (2856), products/agent/ui-dioxus/src/submissions.rs (1101), products/agent/ui-dioxus/src/screens.rs (1006).
- Member gaps: none flagged unresolved by the generator.

### `products/apps/ui-dioxus` — `erpx-apps-product-ui`

- Owner: `apps` (`product:apps`), kind `product-ui`, classification `feature_first`.
- Current location: `products/apps/ui-dioxus`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/apps/ui-dioxus/src/lib.rs.
- Size: 13 `.rs` files on disk under `src/`, 13 reachable from crate roots.
- Feature `calendar` (`products/apps/ui-dioxus/src/calendar.rs`, 1 files): operations (lexical, capped) Calendar, CalendarAt, CalendarView, CalendarViewAt, add_days_key, by_day, by_day_at, captured_user, civil, created_ms, day_key, day_key_at, +35 more. Full operation/file lists are in the generated JSON.
- Feature `compose` (`products/apps/ui-dioxus/src/compose.rs`, 1 files): operations (lexical, capped) PostCompose, PostDraftCompose, audience_label, bump_feed_revision, bump_shared_feed_revision, default_audience, draft_op_locked, draft_publish_ready, draft_published_line, draft_saved_line, draft_with_audience, feed_revision_of, +8 more. Full operation/file lists are in the generated JSON.
- Feature `events` (`products/apps/ui-dioxus/src/events.rs`, 1 files): operations (lexical, capped) AnnouncementActions, AnnouncementCompose, Announcements, AppointmentActions, AppointmentCompose, Appointments, HierarchyList, announcement_draft, appointment_draft, bump_cal_revision, bump_shared_cal_revision, cal_action_line, +21 more. Full operation/file lists are in the generated JSON.
- Feature `executive` (`products/apps/ui-dioxus/src/executive.rs`, 1 files): operations (lexical, capped) ExecutiveDataSection, ExecutiveDowntimeEvidenceSection, ExecutiveList, ExecutiveRecord, downtime_query_ok, downtime_record_ok, downtime_row, executive_detail, executive_draft, executive_row, executive_rows, executive_value_text, +4 more. Full operation/file lists are in the generated JSON.
- Feature `feed_actions` (`products/apps/ui-dioxus/src/feed_actions.rs`, 1 files): operations (lexical, capped) CommentRecordActions, PostRecordActions, PostRevisionList, ReportForm, StoryCompose, StoryList, TopicFollowForm, bump_feed_action_revision, bump_shared_feed_action_revision, comment_record_draft, comment_record_line, comment_record_locked, +23 more. Full operation/file lists are in the generated JSON.
- Feature `handbook` (`products/apps/ui-dioxus/src/handbook.rs`, 1 files): operations (lexical, capped) HandbookArticleActions, HandbookCompose, HandbookEditorList, HandbookList, HandbookRecord, HandbookUpdateForm, bump_handbook_revision, bump_shared_handbook_revision, category_label, handbook_action_line, handbook_action_locked, handbook_cursor, +20 more. Full operation/file lists are in the generated JSON.
- Feature `messages` (`products/apps/ui-dioxus/src/messages.rs`, 1 files): operations (lexical, capped) ChannelCompose, Conversation, ConversationList, MessageCompose, PeopleList, RoomCompose, RoomManageForm, TeamCompose, TeamManageForm, TeamScreen, bump_msg_revision, bump_shared_msg_revision, +38 more. Full operation/file lists are in the generated JSON.
- Feature `plan` (`products/apps/ui-dioxus/src/plan.rs`, 1 files): operations (lexical, capped) DailyPlan, bump_plan_revision, bump_shared_plan_revision, civil_from_days, days_from_civil, head, parse_plan_minute, parse_plan_planned, plan_add_choice, plan_choice_hits, plan_choice_row, plan_draft_error, +16 more. Full operation/file lists are in the generated JSON.
- Feature `staff` (`products/apps/ui-dioxus/src/staff.rs`, 1 files): operations (lexical, capped) StaffTaskActions, StaffTaskCompose, StaffTaskDelegateForm, StaffTaskList, StaffTaskReassignForm, StaffTaskRecord, StaffTaskReopenForm, StaffTaskRescheduleForm, StaffTaskRevokeForm, StaffTaskSetProjectForm, StaffTaskUnblockForm, StaffTaskUpdateForm, +95 more. Full operation/file lists are in the generated JSON.
- Layer workflows (0): none. Flat layers without workflow dirs: 3.
- Public interfaces: 548 crate-root exports; calendar, compose, events, executive, feed_actions, handbook, messages, plan, +540 more (capped; crate-root lexical scope only).
- Dependencies out: 6 entries; internal resolved: erpx-client. External/non-member: 4; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_apps_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 223 lexical test attributes in reachable files; 2 on-disk test files: products/apps/ui-dioxus/tests/rendered_tests.rs, products/apps/ui-dioxus/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/apps/ui-dioxus/src/port.rs (14810), products/apps/ui-dioxus/src/staff.rs (6265), products/apps/ui-dioxus/src/screens.rs (6105).
- Member gaps: none flagged unresolved by the generator.

### `products/assets/ui` — `erpx-assets-product-ui`

- Owner: `assets` (`product:assets`), kind `product-ui`, classification `feature_first`.
- Current location: `products/assets/ui`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/assets/ui/src/lib.rs.
- Size: 11 `.rs` files on disk under `src/`, 11 reachable from crate roots.
- Feature `assets` (`products/assets/ui/src/assets.rs`, 1 files): operations (lexical, capped) AssetList, AssetListBody, AssetListBodyView, AssetListInitial, AssetRecord, AssetRecordBody, AssetRecordBodyView, AssetsHome, AssetsHomeBody, AssetsHomeBodyView, asset_detail_view, asset_event_row, +19 more. Full operation/file lists are in the generated JSON.
- Feature `custody` (`products/assets/ui/src/custody.rs`, 1 files): operations (lexical, capped) AssignCustody, AssignCustodyPanel, ConditionCustody, ConditionCustodyPanel, LinkCustody, LinkCustodyPanel, RegisterCustody, RegisterCustodyPanel, RetireCustody, RetireCustodyPanel, approve_blocker, condition_blocker, +31 more. Full operation/file lists are in the generated JSON.
- Feature `docs` (`products/assets/ui/src/docs.rs`, 1 files): operations (lexical, capped) DocDocs, DocPanel, doc_active, doc_bindable, doc_current, doc_hash, doc_history, doc_key, doc_link_actions, doc_link_row, doc_link_state, doc_max_files, +8 more. Full operation/file lists are in the generated JSON.
- Feature `downtime` (`products/assets/ui/src/downtime.rs`, 1 files): operations (lexical, capped) downtime_default_from, downtime_duration, downtime_input_error, downtime_next_cursor, downtime_row, downtime_window, downtime_work_id, openable_downtime. Full operation/file lists are in the generated JSON.
- Feature `financial` (`products/assets/ui/src/financial.rs`, 1 files): operations (lexical, capped) FinancialCreate, FinancialCreatePanel, FinancialDetailActions, FinancialDetailPanel, FinancialDisposalActions, FinancialDisposalPanel, FinancialList, FinancialListBody, FinancialListBodyView, FinancialRecord, FinancialRecordBody, FinancialRecordBodyView, +66 more. Full operation/file lists are in the generated JSON.
- Feature `plans` (`products/assets/ui/src/plans.rs`, 1 files): operations (lexical, capped) CreatePlan, CreatePlanPanel, GeneratedWork, GeneratedWorkPanel, PlanActionPanel, PlanActions, PlanList, PlanListBody, PlanListBodyView, PlanRecord, PlanRecordBody, PlanRecordBodyView, +30 more. Full operation/file lists are in the generated JSON.
- Feature `work` (`products/assets/ui/src/work.rs`, 1 files): operations (lexical, capped) ChooseWorkRole, DowntimeEvidencePanel, DowntimePanel, MaintenanceWork, MaintenanceWorkPanel, OpenWork, OpenWorkPanel, SpareJournalPanel, SpareJournals, SupportIssue, SupportIssuePanel, WorkActionPanel, +74 more. Full operation/file lists are in the generated JSON.
- Layer workflows (0): none. Flat layers without workflow dirs: 3.
- Public interfaces: 330 crate-root exports; assets, custody, docs, downtime, financial, plans, port, screens, +322 more (capped; crate-root lexical scope only).
- Dependencies out: 5 entries; internal resolved: erpx-client. External/non-member: 3; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_assets_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 194 lexical test attributes in reachable files; 2 on-disk test files: products/assets/ui/tests/rendered_tests.rs, products/assets/ui/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/assets/ui/src/port.rs (9261), products/assets/ui/src/screens.rs (3712), products/assets/ui/src/financial.rs (3616).
- Member gaps: none flagged unresolved by the generator.

### `products/booking/ui` — `erpx-booking-product-ui`

- Owner: `booking` (`product:booking`), kind `product-ui`, classification `unresolved`.
- Current location: `products/booking/ui`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/booking/ui/src/lib.rs.
- Size: 3 `.rs` files on disk under `src/`, 3 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 2.
- Public interfaces: 157 crate-root exports; port, screens, HotelRecordScreen, port::BookingError, port::BookingPort, port::ChangeItem, port::ChangeKind, port::ChangeQuote, +149 more (capped; crate-root lexical scope only).
- Dependencies out: 4 entries; internal resolved: erpx-client. External/non-member: 2; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_booking_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 88 lexical test attributes in reachable files; 2 on-disk test files: products/booking/ui/tests/rendered_tests.rs, products/booking/ui/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/booking/ui/src/screens.rs (7209), products/booking/ui/src/port.rs (3284), products/booking/ui/src/lib.rs (36).
- Member gaps: unresolved=true; kinds: no_workflow_boundaries. Named gap: no workflow boundaries detected.

### `products/commercial/ui` — `erpx-commercial-product-ui`

- Owner: `commercial` (`product:commercial`), kind `product-ui`, classification `feature_first`.
- Current location: `products/commercial/ui`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/commercial/ui/src/lib.rs.
- Size: 12 `.rs` files on disk under `src/`, 12 reachable from crate roots.
- Feature `plans` (`products/commercial/ui/src/plans`, 3 files): operations (lexical, capped) amount_satang, js_trim, revise_body, revise_error, revise_input_for, revise_key, revise_view. Full operation/file lists are in the generated JSON.
- Layer workflows (0): none. Flat layers without workflow dirs: 3.
- Public interfaces: 26 crate-root exports; plans, port, screens, port::CatalogCommand, port::CatalogError, port::CatalogPlan, port::CatalogPort, port::CatalogQuery, +18 more (capped; crate-root lexical scope only).
- Dependencies out: 5 entries; internal resolved: erpx-client. External/non-member: 3; unresolved: 0.
- Dependencies in (reverse callers, production edges): 1; platform/ui.
- Naming: lib `erpx_commercial_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 17 lexical test attributes in reachable files; 1 on-disk test files: products/commercial/ui/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/commercial/ui/src/port/http.rs (443), products/commercial/ui/src/pages/catalog.rs (219), products/commercial/ui/src/port/model.rs (188).
- Member gaps: none flagged unresolved by the generator.

### `products/crm/ui` — `erpx-crm-product-ui`

- Owner: `crm` (`product:crm`), kind `product-ui`, classification `unresolved`.
- Current location: `products/crm/ui`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/crm/ui/src/lib.rs.
- Size: 3 `.rs` files on disk under `src/`, 3 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 2.
- Public interfaces: 266 crate-root exports; port, screens, port::Activity, port::ActivityChange, port::ActivityChangeContext, port::ActivityContext, port::ActivityCreate, port::ActivityPage, +258 more (capped; crate-root lexical scope only).
- Dependencies out: 5 entries; internal resolved: erpx-client. External/non-member: 3; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_crm_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 269 lexical test attributes in reachable files; 2 on-disk test files: products/crm/ui/tests/rendered_tests.rs, products/crm/ui/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/crm/ui/src/screens.rs (15943), products/crm/ui/src/port.rs (11180), products/crm/ui/src/lib.rs (90).
- Member gaps: unresolved=true; kinds: no_workflow_boundaries. Named gap: no workflow boundaries detected.

### `products/customer/ui` — `erpx-customer-product-ui`

- Owner: `customer` (`product:customer`), kind `product-ui`, classification `feature_first`.
- Current location: `products/customer/ui`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/customer/ui/src/lib.rs.
- Size: 21 `.rs` files on disk under `src/`, 21 reachable from crate roots.
- Feature `access` (`products/customer/ui/src/access.rs`, 1 files): operations (lexical, capped) AccessReview, CustomerAccess, CustomerAccessFor, access_action_label, access_action_status, access_allowed_actions, access_body, access_change_body, access_change_input_for, access_change_key, access_change_readback_marker, access_change_section, +44 more. Full operation/file lists are in the generated JSON.
- Feature `activity` (`products/customer/ui/src/activity.rs`, 1 files): operations (lexical, capped) CustomerActivity, activity_error, activity_metric_of, activity_next, activity_page_of, activity_range, activity_suffix, activity_view_for, append_activity, bad_activity, bad_metric, bounded, +18 more. Full operation/file lists are in the generated JSON.
- Feature `attachments` (`products/customer/ui/src/attachments.rs`, 1 files): operations (lexical, capped) EvidenceUploadForm, bad_reply, bounded_text, check_doc, check_key, check_slug, check_stamp, create_set, created_set_of, evidence_create_key, evidence_reserve_key, evidence_set_for_upload, +29 more. Full operation/file lists are in the generated JSON.
- Feature `booking` (`products/customer/ui/src/booking.rs`, 1 files): operations (lexical, capped) BookingPanel, BookingPaymentRecord, amount_of, amount_value, availability, bad_response, booking_error_line, cancel_confirm, cancel_items_body, cancel_quote, catalog, change_confirm, +54 more. Full operation/file lists are in the generated JSON.
- Feature `duplicates` (`products/customer/ui/src/duplicates.rs`, 1 files): operations (lexical, capped) CustomerDuplicates, CustomerDuplicatesFor, DupReview, DupReviewInner, DupReviewView, bad_dup, bad_receipt, bool_req, bounded_text, change_section, code_ok, customer_of, +40 more. Full operation/file lists are in the generated JSON.
- Feature `forms` (`products/customer/ui/src/forms.rs`, 1 files): operations (lexical, capped) PublicCustomerForm, authority_of, base, bounded_text, checked, data_of, entropy_error, error_text, fmt, form_element, form_view_for, headers, +23 more. Full operation/file lists are in the generated JSON.
- Feature `href` (`products/customer/ui/src/href.rs`, 1 files): operations (lexical, capped) href_segment, href_with_segment, safe_href. Full operation/file lists are in the generated JSON.
- Feature `identity` (`products/customer/ui/src/identity.rs`, 1 files): operations (lexical, capped) CustomerIdentity, CustomerIdentityFor, IdentityReview, address_line, address_of, bad_id, bad_receipt_id, bool_req, bounded_text, code_ok, customer_of, customer_options, +43 more. Full operation/file lists are in the generated JSON.
- Feature `intent_keys` (`products/customer/ui/src/intent_keys.rs`, 1 files): operations (lexical, capped) entropy_error, mint_key, org_changed, scoped_stamp. Full operation/file lists are in the generated JSON.
- Feature `legal_portal` (`products/customer/ui/src/legal_portal.rs`, 1 files): operations (lexical, capped) LegalEnrollForm, LegalPortalHome, LegalPortalHomePreselected, LegalPortalRoot, authorized, bad_detail, bad_shares, bad_snapshot, blocked, bound_detail, bounded_text, check_base, +53 more. Full operation/file lists are in the generated JSON.
- Feature `notes` (`products/customer/ui/src/notes.rs`, 1 files): operations (lexical, capped) CustomerNotes, CustomerOrderNotes, bad_result, bad_view, bool_req, bounded_note_text, change_note_body, change_section, channel_label, channel_options, create_note_body, create_section, +35 more. Full operation/file lists are in the generated JSON.
- Feature `portal_enroll` (`products/customer/ui/src/portal_enroll.rs`, 1 files): operations (lexical, capped) PortalEnrollForm, accept, accept_key, accept_of, accept_sync, accept_view_for, bad_reply, bounded_text, check_base, check_key, enroll_head, enroll_headers, +23 more. Full operation/file lists are in the generated JSON.
- Feature `public_route` (`products/customer/ui/src/public_route.rs`, 1 files): operations (lexical, capped) as_str, attempt_token, booking_catalog, booking_manage, booking_property, decode_component, enroll_token, fmt, from_str, has_percent_triplet, hex_value, holding_slug, +25 more. Full operation/file lists are in the generated JSON.
- Feature `quick_access` (`products/customer/ui/src/quick_access.rs`, 1 files): operations (lexical, capped) bad_quick, pin_id_of, pins_dirty, pins_error, quick_access_of, quick_key, quick_view_for, save_body, toggle_pin, valid_pin, valid_pins. Full operation/file lists are in the generated JSON.
- Feature `support_request` (`products/customer/ui/src/support_request.rs`, 1 files): operations (lexical, capped) support_key, support_note_error, supportable. Full operation/file lists are in the generated JSON.
- Feature `support_threads` (`products/customer/ui/src/support_threads.rs`, 1 files): operations (lexical, capped) SupportThreads, ack_guard, ack_thread_body, bad_ack, bad_threads, id_ok, local_ack_view, response_of, stamp_guard, stamp_opt, stamp_req, text_req, +8 more. Full operation/file lists are in the generated JSON.
- Feature `tickets` (`products/customer/ui/src/tickets.rs`, 1 files): operations (lexical, capped) TicketCreate, TicketCreateEntry, TicketCreateForm, TicketList, TicketPortal, TicketRecord, ack_input, ack_receipt_matches, acknowledge, check_slug, check_stamp, fail_block, +20 more. Full operation/file lists are in the generated JSON.
- Feature `view_state` (`products/customer/ui/src/view_state.rs`, 1 files): operations (lexical, capped) definitive_rejection, eq, error_line, fail_block, refreshable, retryable, view. Full operation/file lists are in the generated JSON.
- Layer workflows (0): none. Flat layers without workflow dirs: 2.
- Public interfaces: 318 crate-root exports; access, activity, attachments, booking, duplicates, forms, href, identity, +310 more (capped; crate-root lexical scope only).
- Dependencies out: 5 entries; internal resolved: erpx-client. External/non-member: 3; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_customer_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 296 lexical test attributes in reachable files; 2 on-disk test files: products/customer/ui/tests/rendered_tests.rs, products/customer/ui/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/customer/ui/src/screens.rs (6617), products/customer/ui/src/booking.rs (4853), products/customer/ui/src/port.rs (4734).
- Member gaps: none flagged unresolved by the generator.

### `products/finance/ui` — `erpx-finance-product-ui`

- Owner: `finance` (`product:finance`), kind `product-ui`, classification `feature_first`.
- Current location: `products/finance/ui`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/finance/ui/src/lib.rs.
- Size: 8 `.rs` files on disk under `src/`, 8 reachable from crate roots.
- Feature `invoices` (`products/finance/ui/src/invoices`, 2 files): operations (lexical, capped) InvoiceVoid, InvoiceVoidView, can_void, confirm_invoice_post, eq, invoice_denied_note, invoice_is, invoice_post_note, invoice_post_notice, void_note, void_notice, void_shape. Full operation/file lists are in the generated JSON.
- Feature `receipt_route` (`products/finance/ui/src/receipt_route.rs`, 1 files): operations (lexical, capped) allows, branch, checked_scope, classify, decode_part, department, detail, fmt, form, hex_value, holding_slug, href, +8 more. Full operation/file lists are in the generated JSON.
- Layer workflows (0): none. Flat layers without workflow dirs: 2.
- Public interfaces: 971 crate-root exports; FINANCE_ROOT_CONTENT_ID, FinanceRootGate, FinanceRoot, finance_root_gate, port, receipt_route, screens, TodayScreen, +963 more (capped; crate-root lexical scope only).
- Dependencies out: 5 entries; internal resolved: erpx-client. External/non-member: 3; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_finance_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 764 lexical test attributes in reachable files; 3 on-disk test files: products/finance/ui/tests/live_http_tests.rs, products/finance/ui/tests/rendered_tests.rs, products/finance/ui/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/finance/ui/src/screens.rs (86998), products/finance/ui/src/port.rs (52886), products/finance/ui/src/receipt_route.rs (722).
- Member gaps: none flagged unresolved by the generator.

### `products/forms/ui` — `erpx-forms-product-ui`

- Owner: `forms` (`product:forms`), kind `product-ui`, classification `feature_first`.
- Current location: `products/forms/ui`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/forms/ui/src/lib.rs.
- Size: 10 `.rs` files on disk under `src/`, 10 reachable from crate roots.
- Feature `attempt` (`products/forms/ui/src/attempt.rs`, 1 files): operations (lexical, capped) attempt_plan, blocked_text, can_send_another, effective_view, fail_campaign, fail_hint, fail_reload, held_attempt, held_draft, held_draft_for, same_form, stash_draft, +6 more. Full operation/file lists are in the generated JSON.
- Feature `entry` (`products/forms/ui/src/entry.rs`, 1 files): operations (lexical, capped) FormsEntry, entry_text, entry_view, not_found_element. Full operation/file lists are in the generated JSON.
- Feature `guard` (`products/forms/ui/src/guard.rs`, 1 files): operations (lexical, capped) guard_focus_script, guard_go_script, guard_js, guard_keep_focus_script, guard_script, leave_click, leave_guard, leave_pop, leave_trap, leave_trav, mint_key, poll_leave. Full operation/file lists are in the generated JSON.
- Feature `presentation` (`products/forms/ui/src/presentation.rs`, 1 files): operations (lexical, capped) approved_lines, error_focus, intro_text, invalid_fields, media_url, show_approved. Full operation/file lists are in the generated JSON.
- Feature `public_form` (`products/forms/ui/src/public_form.rs`, 1 files): operations (lexical, capped) PublicForm, clear_stale, form_element, leave_dialog, loaded_for, loaded_for_port, port_changed, route_live, submit_for, unavailable_key. Full operation/file lists are in the generated JSON.
- Feature `public_form_route` (`products/forms/ui/src/public_form_route.rs`, 1 files): operations (lexical, capped) PublicFormRoute, PublicFormRouteFromQuery. Full operation/file lists are in the generated JSON.
- Feature `route` (`products/forms/ui/src/route.rs`, 1 files): operations (lexical, capped) authority_of, decode, loopback_http, origin_supported, route_config, route_config_from_query, tracking_conflict. Full operation/file lists are in the generated JSON.
- Layer workflows (0): none. Flat layers without workflow dirs: 2.
- Public interfaces: 64 crate-root exports; port, screens, port::Config, port::Field, port::FormError, port::FormPort, port::HttpFormPort, port::Media, +56 more (capped; crate-root lexical scope only).
- Dependencies out: 4 entries; internal resolved: erpx-client. External/non-member: 2; unresolved: 0.
- Dependencies in (reverse callers, production edges): 3; apps/launcher, platform/composition, platform/ui.
- Naming: lib `erpx_forms_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 114 lexical test attributes in reachable files; 2 on-disk test files: products/forms/ui/tests/rendered_tests.rs, products/forms/ui/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/forms/ui/src/screens.rs (3726), products/forms/ui/src/port.rs (2070), products/forms/ui/src/public_form.rs (1049).
- Member gaps: none flagged unresolved by the generator.

### `products/it/ui` — `erpx-it-product-ui`

- Owner: `it` (`product:it`), kind `product-ui`, classification `feature_first`.
- Current location: `products/it/ui`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/it/ui/src/lib.rs.
- Size: 14 `.rs` files on disk under `src/`, 14 reachable from crate roots.
- Feature `ai_admin` (`products/it/ui/src/ai_admin.rs`, 1 files): operations (lexical, capped) activate, active_choices, ai_admin, ai_admin_stable_key, check_key, clean_key, connection_form, connection_input, connection_name, connection_of, connections_section, defaults_section, +38 more. Full operation/file lists are in the generated JSON.
- Feature `approvals` (`products/it/ui/src/approvals.rs`, 1 files): operations (lexical, capped) ApprovalList, ApprovalOversight, ApprovalRecord, arr_of, bad, blocked_count, bool_of, check_reroute_input, check_slug, company, ctx_headers, ctx_stamp, +45 more. Full operation/file lists are in the generated JSON.
- Feature `directory` (`products/it/ui/src/directory.rs`, 1 files): operations (lexical, capped) DirectoryBody, DirectoryBodyView, DirectoryList, act_str, activate_connection, apply_review, arr_of, bad, cancel_job, case_of, change_body, change_form, +86 more. Full operation/file lists are in the generated JSON.
- Feature `executive` (`products/it/ui/src/executive.rs`, 1 files): operations (lexical, capped) ExecutiveList, ExecutiveRecord, ExecutiveSuite, appearance_of, arr_of, bad, build_request, build_save_request, can_change_widgets, can_restore, can_save, check_slug, +71 more. Full operation/file lists are in the generated JSON.
- Feature `gpo` (`products/it/ui/src/gpo.rs`, 1 files): operations (lexical, capped) PoliciesList, arr_of, bad, check_key, check_policy, check_token, gpo_expected_version, gpo_positions, gpo_publish_key, id_ok, is_empty, is_publish, +27 more. Full operation/file lists are in the generated JSON.
- Feature `notifications` (`products/it/ui/src/notifications.rs`, 1 files): operations (lexical, capped) Notifications, bad, check_slug, draft_of, flag_of, get, get_settings, hhmm, minute_of, minute_of_value, new, parse_quiet, +13 more. Full operation/file lists are in the generated JSON.
- Feature `readiness` (`products/it/ui/src/readiness.rs`, 1 files): operations (lexical, capped) ReadinessSuite, ReadinessSuiteBody, accepted_text, attempt_current, bool_of, capability_matches, capability_of, check_of, event_of, feature_of, focus_tab, gate_of, +27 more. Full operation/file lists are in the generated JSON.
- Feature `resources` (`products/it/ui/src/resources.rs`, 1 files): operations (lexical, capped) ResourcesList, active_count, apply_provisioning, apply_uncertain, arr_of, bad, check_input, check_key, check_operation, check_token, check_version, dedup_ids, +33 more. Full operation/file lists are in the generated JSON.
- Feature `settings` (`products/it/ui/src/settings.rs`, 1 files): operations (lexical, capped) SettingsList, active_count, arr_of, bad, built_proposal, can_manage_of, check_key, check_proposal, group_of, is_empty, list_settings, mapping_form, +18 more. Full operation/file lists are in the generated JSON.
- Feature `usage` (`products/it/ui/src/usage.rs`, 1 files): operations (lexical, capped) PlatformUsageList, UsageBrowser, UsageList, UsageRecord, add, arr_of, bad, check_slug, error_line, find_item, fmt_bytes, fmt_files, +38 more. Full operation/file lists are in the generated JSON.
- Layer workflows (0): none. Flat layers without workflow dirs: 3.
- Public interfaces: 310 crate-root exports; ai_admin, approvals, directory, executive, gpo, notifications, port, readiness, +302 more (capped; crate-root lexical scope only).
- Dependencies out: 5 entries; internal resolved: erpx-client. External/non-member: 3; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_it_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 188 lexical test attributes in reachable files; 2 on-disk test files: products/it/ui/tests/rendered_tests.rs, products/it/ui/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/it/ui/src/screens.rs (6882), products/it/ui/src/port.rs (5365), products/it/ui/src/executive.rs (4138).
- Member gaps: none flagged unresolved by the generator.

### `products/learn/ui-dioxus` — `erpx-learn-product-ui`

- Owner: `learn` (`product:learn`), kind `product-ui`, classification `feature_first`.
- Current location: `products/learn/ui-dioxus`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/learn/ui-dioxus/src/lib.rs.
- Size: 11 `.rs` files on disk under `src/`, 11 reachable from crate roots.
- Feature `assignments` (`products/learn/ui-dioxus/src/assignments.rs`, 1 files): operations (lexical, capped) AssignmentList, AssignmentRecord, AssignmentRecordPane, AssignmentRecordPaneSection, AssignmentRecordSection, MineList, actions_for, actions_for_purchased, assign_block, assign_new, assign_settle, assignment_matches, +69 more. Full operation/file lists are in the generated JSON.
- Feature `courses` (`products/learn/ui-dioxus/src/courses.rs`, 1 files): operations (lexical, capped) CourseList, CourseRecord, CourseRecordPane, CourseRecordPaneSection, CourseRecordSection, assign_course_of, can_create_course, can_create_course_purchased, course_actions_for, course_actions_for_purchased, course_change_ok, course_change_resumable, +23 more. Full operation/file lists are in the generated JSON.
- Feature `documents` (`products/learn/ui-dioxus/src/documents.rs`, 1 files): operations (lexical, capped) can_bind_document_set, can_manage_certificate_documents, can_manage_course_documents, can_read_certificate_documents, can_read_certificate_documents_purchased, can_read_course_documents, can_read_course_documents_purchased, certificate_doc_target_at, course_doc_target, course_doc_target_at, doc_add_resumable, doc_add_stale, +13 more. Full operation/file lists are in the generated JSON.
- Feature `home` (`products/learn/ui-dioxus/src/home.rs`, 1 files): operations (lexical, capped) LearnHome, LearnIndex. Full operation/file lists are in the generated JSON.
- Feature `metrics` (`products/learn/ui-dioxus/src/metrics.rs`, 1 files): operations (lexical, capped) breakdown_label, can_read_evidence, effective_breakdown, evidence_cursor_for, evidence_has_more, evidence_line, evidence_lines, evidence_page_rows, evidence_range_ms, metric_allowed, metric_breakdowns_for, metric_lines, +7 more. Full operation/file lists are in the generated JSON.
- Feature `work_role` (`products/learn/ui-dioxus/src/work_role.rs`, 1 files): operations (lexical, capped) ChooseWorkRole, work_role_access_label, work_role_launch_action, work_role_launch_path, work_role_view. Full operation/file lists are in the generated JSON.
- Feature `workers` (`products/learn/ui-dioxus/src/workers.rs`, 1 files): operations (lexical, capped) LearnerRecord, LearnerRecordPane, LearnerRecordPaneSection, LearnerSettings, can_cancel_worker, can_link, can_prepare, can_preview_worker, can_submit_worker, effective_at_ms, label, learn_learner_dirty, +21 more. Full operation/file lists are in the generated JSON.
- Layer workflows (0): none. Flat layers without workflow dirs: 3.
- Public interfaces: 236 crate-root exports; assignments, courses, documents, home, metrics, port, screens, shared, +228 more (capped; crate-root lexical scope only).
- Dependencies out: 6 entries; internal resolved: erpx-client. External/non-member: 4; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_learn_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 177 lexical test attributes in reachable files; 2 on-disk test files: products/learn/ui-dioxus/tests/rendered_tests.rs, products/learn/ui-dioxus/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/learn/ui-dioxus/src/port.rs (8752), products/learn/ui-dioxus/src/assignments.rs (5085), products/learn/ui-dioxus/src/screens.rs (4601).
- Member gaps: none flagged unresolved by the generator.

### `products/legal-portal/ui-dioxus` — `erpx-legal-portal-product-ui`

- Owner: `legal-portal` (`product:legal-portal`), kind `product-ui`, classification `unresolved`.
- Current location: `products/legal-portal/ui-dioxus`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/legal-portal/ui-dioxus/src/lib.rs.
- Size: 3 `.rs` files on disk under `src/`, 3 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 2.
- Public interfaces: 76 crate-root exports; port, screens, port::BillingInput, port::BillingRow, port::CommandAck, port::CommandSource, port::CommentRow, port::DocSummary, +68 more (capped; crate-root lexical scope only).
- Dependencies out: 7 entries; internal resolved: erpx-client. External/non-member: 5; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_legal_portal_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 39 lexical test attributes in reachable files; 2 on-disk test files: products/legal-portal/ui-dioxus/tests/rendered_tests.rs, products/legal-portal/ui-dioxus/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/legal-portal/ui-dioxus/src/port.rs (3141), products/legal-portal/ui-dioxus/src/screens.rs (2648), products/legal-portal/ui-dioxus/src/lib.rs (19).
- Member gaps: unresolved=true; kinds: no_workflow_boundaries. Named gap: no workflow boundaries detected.

### `products/legal/ui` — `erpx-legal-product-ui`

- Owner: `legal` (`product:legal`), kind `product-ui`, classification `unresolved`.
- Current location: `products/legal/ui`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/legal/ui/src/lib.rs.
- Size: 4 `.rs` files on disk under `src/`, 4 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 2.
- Public interfaces: 344 crate-root exports; port, screens, port::AiApplyReceipt, port::AiProposal, port::AiQueueReceipt, port::ApprovalDecisionRow, port::ApprovalReceipt, port::ApprovalState, +336 more (capped; crate-root lexical scope only).
- Dependencies out: 5 entries; internal resolved: erpx-client. External/non-member: 3; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_legal_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 295 lexical test attributes in reachable files; 2 on-disk test files: products/legal/ui/tests/rendered_tests.rs, products/legal/ui/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/legal/ui/src/screens.rs (29181), products/legal/ui/src/port.rs (26947), products/legal/ui/src/port/retention.rs (194).
- Member gaps: unresolved=true; kinds: no_workflow_boundaries. Named gap: no workflow boundaries detected.

### `products/manufacturing/ui` — `erpx-manufacturing-product-ui`

- Owner: `manufacturing` (`product:manufacturing`), kind `product-ui`, classification `unresolved`.
- Current location: `products/manufacturing/ui`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/manufacturing/ui/src/lib.rs.
- Size: 3 `.rs` files on disk under `src/`, 3 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 2.
- Public interfaces: 105 crate-root exports; port, screens, port::Access, port::CalculateCommand, port::CalculateScenario, port::CalendarCommand, port::CalendarDay, port::CompleteOperation, +97 more (capped; crate-root lexical scope only).
- Dependencies out: 5 entries; internal resolved: erpx-client. External/non-member: 3; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_manufacturing_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 128 lexical test attributes in reachable files; 2 on-disk test files: products/manufacturing/ui/tests/rendered_tests.rs, products/manufacturing/ui/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/manufacturing/ui/src/screens.rs (14173), products/manufacturing/ui/src/port.rs (10235), products/manufacturing/ui/src/lib.rs (27).
- Member gaps: unresolved=true; kinds: no_workflow_boundaries. Named gap: no workflow boundaries detected.

### `products/marketing/ui-dioxus` — `erpx-marketing-product-ui`

- Owner: `marketing` (`product:marketing`), kind `product-ui`, classification `feature_first`.
- Current location: `products/marketing/ui-dioxus`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/marketing/ui-dioxus/src/lib.rs.
- Size: 8 `.rs` files on disk under `src/`, 8 reachable from crate roots.
- Feature `asset_port` (`products/marketing/ui-dioxus/src/asset_port.rs`, 1 files): operations (lexical, capped) activate_asset, actor_id, asset_action_ready, asset_preview_lines, asset_preview_of, asset_readiness, asset_row_of, asset_rows, asset_values, assets_of, assets_of_scoped, bad, +46 more. Full operation/file lists are in the generated JSON.
- Feature `campaign_create` (`products/marketing/ui-dioxus/src/campaign_create.rs`, 1 files): operations (lexical, capped) MarketingCampaignCreateBodyView, MarketingCampaignCreatePanel, campaign_create_body, campaign_create_receipt_line, completion_stale, eq, flight_stamp, receipt_matches, scope_key. Full operation/file lists are in the generated JSON.
- Feature `feature_engagement` (`products/marketing/ui-dioxus/src/feature_engagement.rs`, 1 files): operations (lexical, capped) EngagementReportEntry, EngagementTimelinePanel, campaign_cost_allowed, cost_receipt_line, cost_retry_action, cost_scope_key, engagement_can_record, engagement_cleared, engagement_cost_link, engagement_entry_state, engagement_entry_visible, engagement_journey_record_enabled, +17 more. Full operation/file lists are in the generated JSON.
- Feature `feature_lead_candidates` (`products/marketing/ui-dioxus/src/feature_lead_candidates.rs`, 1 files): operations (lexical, capped) LeadCandidatesPanel, attribution_with_campaign, build_handoff_candidate, candidate, candidate_first_touch_line, candidate_handoff, candidate_href, candidate_visible, capture_ready, eq, full_scope, handoff_href, +7 more. Full operation/file lists are in the generated JSON.
- Layer workflows (0): none. Flat layers without workflow dirs: 3.
- Public interfaces: 98 crate-root exports; asset_port, campaign_create, feature_engagement, feature_lead_candidates, asset_port::ASSET_JSON_LIMIT, asset_port::ASSET_KINDS, asset_port::ASSET_PAGE_LIMIT, asset_port::AssetAction, +90 more (capped; crate-root lexical scope only).
- Dependencies out: 5 entries; internal resolved: erpx-client. External/non-member: 3; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_marketing_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 95 lexical test attributes in reachable files; 1 on-disk test files: products/marketing/ui-dioxus/tests/mounted_engagement.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/marketing/ui-dioxus/src/port.rs (2653), products/marketing/ui-dioxus/src/feature_engagement.rs (1480), products/marketing/ui-dioxus/src/asset_port.rs (1450).
- Member gaps: none flagged unresolved by the generator.

### `products/people/ui-dioxus` — `erpx-people-product-ui`

- Owner: `people` (`product:people`), kind `product-ui`, classification `feature_first`.
- Current location: `products/people/ui-dioxus`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/people/ui-dioxus/src/lib.rs.
- Size: 5 `.rs` files on disk under `src/`, 5 reachable from crate roots.
- Feature `holding_templates` (`products/people/ui-dioxus/src/holding_templates.rs`, 1 files): operations (lexical, capped) HoldingTemplatesList, can_adopt_holding_template, can_preview_holding_template, can_publish_holding_template, error, from_template, holding_template_detail, holding_template_row, holding_template_rows, holding_template_task_lines, holding_template_tasks_error, ok, +5 more. Full operation/file lists are in the generated JSON.
- Layer workflows (0): none. Flat layers without workflow dirs: 2.
- Public interfaces: 772 crate-root exports; holding_templates, port, screens, port::ACCESS_ROLES, port::ACCESS_SCOPES, port::ACCESS_VIEW_KINDS, port::ADVANCE_DECIDE_ACTIONS, port::AccessAssignmentRow, +764 more (capped; crate-root lexical scope only).
- Dependencies out: 6 entries; internal resolved: erpx-client. External/non-member: 4; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_people_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 331 lexical test attributes in reachable files; 2 on-disk test files: products/people/ui-dioxus/tests/rendered_tests.rs, products/people/ui-dioxus/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/people/ui-dioxus/src/screens.rs (50759), products/people/ui-dioxus/src/port.rs (30545), products/people/ui-dioxus/src/holding_templates.rs (1125).
- Member gaps: none flagged unresolved by the generator.

### `products/pms/ui` — `erpx-pms-product-ui`

- Owner: `pms` (`product:pms`), kind `product-ui`, classification `feature_first`.
- Current location: `products/pms/ui`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/pms/ui/src/lib.rs.
- Size: 13 `.rs` files on disk under `src/`, 4 reachable from crate roots.
- Feature `booking` (`products/pms/ui/src/booking`, 1 files): operations (lexical, capped) ReservationChangeForm, bad, can_reservation_change, change_body, change_envelope, check_text, denial_line, draft_line, line_drafts, mint_key, next_change_intent, parse_child_ages, +6 more. Full operation/file lists are in the generated JSON.
- Layer workflows (0): none. Flat layers without workflow dirs: 11.
- Public interfaces: 312 crate-root exports; booking, port, screens, booking::ChangeCommand, booking::ChangeReceipt, port::ACCOUNT_KEYS, port::ACCOUNT_STATUSES, port::AccountFilter, +304 more (capped; crate-root lexical scope only).
- Dependencies out: 5 entries; internal resolved: erpx-client. External/non-member: 3; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_pms_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 183 lexical test attributes in reachable files; 11 on-disk test files: products/pms/ui/src/account_tests.rs, products/pms/ui/src/credit_tests.rs, products/pms/ui/src/import_tests.rs, products/pms/ui/src/payment_tests.rs, products/pms/ui/src/refund_tests.rs, products/pms/ui/src/settlement_tests.rs, products/pms/ui/src/setup_tests.rs, products/pms/ui/src/stay_tests.rs, products/pms/ui/src/transfer_tests.rs, products/pms/ui/tests/rendered_tests.rs, products/pms/ui/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/pms/ui/src/screens.rs (20431), products/pms/ui/src/port.rs (13892), products/pms/ui/src/account_tests.rs (1437).
- Member gaps: none flagged unresolved by the generator.

### `products/portal/ui-dioxus` — `erpx-portal-product-ui`

- Owner: `portal` (`product:portal`), kind `product-ui`, classification `unresolved`.
- Current location: `products/portal/ui-dioxus`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/portal/ui-dioxus/src/lib.rs.
- Size: 3 `.rs` files on disk under `src/`, 3 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 2.
- Public interfaces: 110 crate-root exports; port, screens, port::BindingScope, port::BytesTransport, port::EvidenceLink, port::EvidenceReservation, port::EvidenceSet, port::EvidenceUpload, +102 more (capped; crate-root lexical scope only).
- Dependencies out: 4 entries; internal resolved: erpx-client. External/non-member: 2; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_portal_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 58 lexical test attributes in reachable files; 2 on-disk test files: products/portal/ui-dioxus/tests/rendered_tests.rs, products/portal/ui-dioxus/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/portal/ui-dioxus/src/screens.rs (4806), products/portal/ui-dioxus/src/port.rs (3665), products/portal/ui-dioxus/src/lib.rs (28).
- Member gaps: unresolved=true; kinds: no_workflow_boundaries. Named gap: no workflow boundaries detected.

### `products/pos/ui` — `erpx-pos-product-ui`

- Owner: `pos` (`product:pos`), kind `product-ui`, classification `unresolved`.
- Current location: `products/pos/ui`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/pos/ui/src/lib.rs.
- Size: 3 `.rs` files on disk under `src/`, 3 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 2.
- Public interfaces: 98 crate-root exports; port, screens, port::BankEvidence, port::BankTxn, port::CashMovement, port::CatalogEdit, port::CatalogItem, port::CustomerAddress, +90 more (capped; crate-root lexical scope only).
- Dependencies out: 6 entries; internal resolved: erpx-client. External/non-member: 4; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_pos_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 218 lexical test attributes in reachable files; 2 on-disk test files: products/pos/ui/tests/rendered_tests.rs, products/pos/ui/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/pos/ui/src/screens.rs (17915), products/pos/ui/src/port.rs (15720), products/pos/ui/src/lib.rs (27).
- Member gaps: unresolved=true; kinds: no_workflow_boundaries. Named gap: no workflow boundaries detected.

### `products/projects/ui` — `erpx-projects-product-ui`

- Owner: `projects` (`product:projects`), kind `product-ui`, classification `unresolved`.
- Current location: `products/projects/ui`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/projects/ui/src/lib.rs.
- Size: 4 `.rs` files on disk under `src/`, 4 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 2.
- Public interfaces: 384 crate-root exports; ProjectsRoot, port, screens, port::AssignTask, port::AttachmentLink, port::AttachmentLinkStatus, port::AttachmentSet, port::AttachmentSetPage, +376 more (capped; crate-root lexical scope only).
- Dependencies out: 6 entries; internal resolved: erpx-client. External/non-member: 4; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_projects_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 256 lexical test attributes in reachable files; 2 on-disk test files: products/projects/ui/tests/rendered_tests.rs, products/projects/ui/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/projects/ui/src/screens.rs (25315), products/projects/ui/src/port.rs (12473), products/projects/ui/src/port/task_creation.rs (167).
- Member gaps: unresolved=true; kinds: no_workflow_boundaries. Named gap: no workflow boundaries detected.

### `products/quality/ui` — `erpx-quality-product-ui`

- Owner: `quality` (`product:quality`), kind `product-ui`, classification `feature_first`.
- Current location: `products/quality/ui`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/quality/ui/src/lib.rs.
- Size: 8 `.rs` files on disk under `src/`, 8 reachable from crate roots.
- Feature `cancellations` (`products/quality/ui/src/cancellations.rs`, 1 files): operations (lexical, capped) build_cancel, cancel_outcome, cancel_plan, cancel_view_for, same_cancel. Full operation/file lists are in the generated JSON.
- Feature `inspections` (`products/quality/ui/src/inspections.rs`, 1 files): operations (lexical, capped) attempt_plan, build_inspection, derived_preview, inspect_outcome, same_inspection, view_for. Full operation/file lists are in the generated JSON.
- Feature `releases` (`products/quality/ui/src/releases.rs`, 1 files): operations (lexical, capped) build_release, release_outcome, release_plan, release_view_for, same_release. Full operation/file lists are in the generated JSON.
- Layer workflows (0): none. Flat layers without workflow dirs: 3.
- Public interfaces: 65 crate-root exports; cancellations, inspections, port, releases, screens, shared, port::CancelInput, port::CancelReceipt, +57 more (capped; crate-root lexical scope only).
- Dependencies out: 5 entries; internal resolved: erpx-client. External/non-member: 3; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_quality_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 62 lexical test attributes in reachable files; 1 on-disk test files: products/quality/ui/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/quality/ui/src/port.rs (3118), products/quality/ui/src/screens.rs (2109), products/quality/ui/src/port/inputs.rs (235).
- Member gaps: none flagged unresolved by the generator.

### `products/recruit/ui-dioxus` — `erpx-recruit-product-ui`

- Owner: `recruit` (`product:recruit`), kind `product-ui`, classification `feature_first`.
- Current location: `products/recruit/ui-dioxus`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/recruit/ui-dioxus/src/lib.rs.
- Size: 15 `.rs` files on disk under `src/`, 15 reachable from crate roots.
- Feature `applications` (`products/recruit/ui-dioxus/src/applications.rs`, 1 files): operations (lexical, capped) ApplicationList, ApplicationRecord, ApplicationRecordBodyView, ApplicationRecordPane, ApplicationRecordPaneSection, ApplicationRecordSection, CandidatePipeline, CandidatePipelineBodyView, application_change_key, application_change_view, application_create_key, application_create_ok, +15 more. Full operation/file lists are in the generated JSON.
- Feature `candidates` (`products/recruit/ui-dioxus/src/candidates.rs`, 1 files): operations (lexical, capped) CandidateRecord, CandidateRecordBodyView, CandidateRecordPane, CandidateRecordPaneSection, CandidateRecordSection, active_candidates, can_create_candidate, candidate_create_key, candidate_create_view, candidate_detail, candidate_draft_ok, candidate_record_body, +7 more. Full operation/file lists are in the generated JSON.
- Feature `documents` (`products/recruit/ui-dioxus/src/documents.rs`, 1 files): operations (lexical, capped) DocumentSection, DocumentSectionBodyView, can_bind_document_set, can_manage_candidate_documents, can_manage_offer_documents, can_read_candidate_documents, can_read_offer_documents, candidate_document_description, candidate_document_label, candidate_document_visibility, document_active, document_add_key, +9 more. Full operation/file lists are in the generated JSON.
- Feature `hire` (`products/recruit/ui-dioxus/src/hire.rs`, 1 files): operations (lexical, capped) HireHandoffQueue, HireHandoffQueueBodyView, HireHandoffRecord, HireHandoffRecordBodyView, HireHandoffRecordPane, HireHandoffRecordPaneSection, HireHandoffRecordSection, HireWorkspaceActions, HireWorkspaceActionsBodyView, can_consume_hire_handoff, can_create_hire_pay_group, embedded_handoff_denied, +26 more. Full operation/file lists are in the generated JSON.
- Feature `home` (`products/recruit/ui-dioxus/src/home.rs`, 1 files): operations (lexical, capped) RecruitHome, RecruitHomeBodyView, home_application_candidate, home_application_detail, home_application_rows, recruit_home_body. Full operation/file lists are in the generated JSON.
- Feature `offers` (`products/recruit/ui-dioxus/src/offers.rs`, 1 files): operations (lexical, capped) can_draft_offer, legal_offer_actions, offer_action_label, offer_change_error_for, offer_change_key, offer_change_ok, offer_change_saved_for, offer_change_view, offer_create_key, offer_draft_ok, offer_error_for, offer_saved_for, +2 more. Full operation/file lists are in the generated JSON.
- Feature `pipeline` (`products/recruit/ui-dioxus/src/pipeline.rs`, 1 files): operations (lexical, capped) filter_applications, pipeline_jobs, stage_counts. Full operation/file lists are in the generated JSON.
- Feature `privacy` (`products/recruit/ui-dioxus/src/privacy.rs`, 1 files): operations (lexical, capped) CandidatePrivacyRecord, CandidatePrivacyRecordBodyView, CandidatePrivacyRecordPane, CandidatePrivacyRecordPaneSection, CandidatePrivacyRecordSection, candidate_privacy_detail, candidate_privacy_record_body, candidate_privacy_record_section_ok, candidate_privacy_view, civil_from_days, legal_privacy_actions, privacy_action_label, +7 more. Full operation/file lists are in the generated JSON.
- Feature `proposals` (`products/recruit/ui-dioxus/src/proposals.rs`, 1 files): operations (lexical, capped) can_review_proposal, can_submit_proposal, proposal_create_key, proposal_ok, proposal_review_key, proposal_status_label, proposal_view, review_action_label, review_ok, review_purchase_ok, review_view. Full operation/file lists are in the generated JSON.
- Feature `proposals_port` (`products/recruit/ui-dioxus/src/proposals_port.rs`, 1 files): operations (lexical, capped) proposal_body, proposal_change_body, proposal_create_receipt_of, proposal_of, proposal_receipt_of, proposal_review_receipt_of, status, wire. Full operation/file lists are in the generated JSON.
- Feature `requisitions` (`products/recruit/ui-dioxus/src/requisitions.rs`, 1 files): operations (lexical, capped) RequisitionList, RequisitionListBodyView, RequisitionRecord, RequisitionRecordBodyView, RequisitionRecordPane, RequisitionRecordPaneSection, RequisitionRecordSection, legal_requisition_actions, openings_of, requisition_action_label, requisition_change_key, requisition_change_view, +14 more. Full operation/file lists are in the generated JSON.
- Layer workflows (0): none. Flat layers without workflow dirs: 3.
- Public interfaces: 145 crate-root exports; RecruitRoot, applications, candidates, documents, hire, home, offers, pipeline, +137 more (capped; crate-root lexical scope only).
- Dependencies out: 5 entries; internal resolved: erpx-client. External/non-member: 3; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_recruit_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 138 lexical test attributes in reachable files; 2 on-disk test files: products/recruit/ui-dioxus/tests/rendered_tests.rs, products/recruit/ui-dioxus/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/recruit/ui-dioxus/src/port.rs (7952), products/recruit/ui-dioxus/src/applications.rs (2927), products/recruit/ui-dioxus/src/screens.rs (2491).
- Member gaps: none flagged unresolved by the generator.

### `products/sales/ui` — `erpx-sales-product-ui`

- Owner: `sales` (`product:sales`), kind `product-ui`, classification `unresolved`.
- Current location: `products/sales/ui`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/sales/ui/src/lib.rs.
- Size: 4 `.rs` files on disk under `src/`, 4 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 2.
- Public interfaces: 283 crate-root exports; port, screens, port::Action, port::CnAdapter, port::CnReceipt, port::CnReconcileReceipt, port::CnSettingsReceipt, port::CuAxReceipt, +275 more (capped; crate-root lexical scope only).
- Dependencies out: 5 entries; internal resolved: erpx-client. External/non-member: 3; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_sales_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 314 lexical test attributes in reachable files; 1 on-disk test files: products/sales/ui/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/sales/ui/src/screens.rs (30461), products/sales/ui/src/port.rs (21008), products/sales/ui/src/port/documents.rs (736).
- Member gaps: unresolved=true; kinds: no_workflow_boundaries. Named gap: no workflow boundaries detected.

### `products/service/ui-dioxus` — `erpx-service-product-ui`

- Owner: `service` (`product:service`), kind `product-ui`, classification `feature_first`.
- Current location: `products/service/ui-dioxus`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/service/ui-dioxus/src/lib.rs.
- Size: 14 `.rs` files on disk under `src/`, 14 reachable from crate roots.
- Feature `agreements` (`products/service/ui-dioxus/src/agreements.rs`, 1 files): operations (lexical, capped) AgreementBodyView, AgreementScreen, CustomerPreparationBodyView, CustomerPreparationScreen, OrderCreateBodyView, OrderCreateScreen, RequestBodyView, RequestScreen, agreement_actions, agreement_assets, agreement_body, agreement_branches, +34 more. Full operation/file lists are in the generated JSON.
- Feature `exceptions` (`products/service/ui-dioxus/src/exceptions.rs`, 1 files): operations (lexical, capped) CollaborationList, CollaborationListBodyView, ExceptionList, ExceptionListBodyView, ExceptionRecord, ExceptionRecordBodyView, SupportRecord, SupportRecordBodyView, card_action_view, card_actions, card_detail, card_draft_ok, +37 more. Full operation/file lists are in the generated JSON.
- Feature `executive` (`products/service/ui-dioxus/src/executive.rs`, 1 files): operations (lexical, capped) ExecutiveBodyView, ExecutiveEvidenceBodyView, ExecutiveEvidenceScreen, ExecutiveScreen, executive_body, executive_breakdown_of, executive_day_millis, executive_evidence_body, executive_evidence_item_row, executive_evidence_open_draft, executive_evidence_open_ok, executive_evidence_open_want, +9 more. Full operation/file lists are in the generated JSON.
- Feature `home` (`products/service/ui-dioxus/src/home.rs`, 1 files): operations (lexical, capped) ServiceHome, ServiceHomeBodyView, ServiceSettingsBodyView, ServiceSettingsScreen, home_failed, service_home_body. Full operation/file lists are in the generated JSON.
- Feature `inbox` (`products/service/ui-dioxus/src/inbox.rs`, 1 files): operations (lexical, capped) InboxList, InboxListBodyView, inbox_actions, inbox_detail, inbox_draft_ok, inbox_list_body, inbox_receipt_matches, inbox_replay_held, inbox_row, inbox_rows, inbox_saved. Full operation/file lists are in the generated JSON.
- Feature `initial` (`products/service/ui-dioxus/src/initial.rs`, 1 files): operations (lexical, capped) InitialCountBodyView, InitialCountRecordBodyView, InitialCountRecordScreen, InitialCountScreen, decimal_milli, initial_action_ok, initial_actions, initial_allocation_ok, initial_assign_ok, initial_assign_open, initial_assign_replay_held, initial_attachment_ids, +25 more. Full operation/file lists are in the generated JSON.
- Feature `issue` (`products/service/ui-dioxus/src/issue.rs`, 1 files): operations (lexical, capped) IssuePanel, intent_key, issue_allocations, issue_choices, issue_draft_ok, issue_lot_quantities_of, issue_lots, issue_open, issue_replay_held, quantity_milli_of, reserve_draft_ok, reserve_open, +5 more. Full operation/file lists are in the generated JSON.
- Feature `parts` (`products/service/ui-dioxus/src/parts.rs`, 1 files): operations (lexical, capped) PartsPrerequisitesBodyView, PartsPrerequisitesScreen, PartsSetupBodyView, PartsSetupScreen, account_choices, existing_draft_ok, line, parts_account_label, parts_configure_open, parts_confirm_open, parts_draft_ok, parts_existing_pending, +27 more. Full operation/file lists are in the generated JSON.
- Feature `visits` (`products/service/ui-dioxus/src/visits.rs`, 1 files): operations (lexical, capped) VisitDownloadButton, VisitFilesPanel, visit_add_open, visit_add_replay_held, visit_bind_open, visit_bind_replay_held, visit_caption_ok, visit_current_set, visit_file_download_ok, visit_history_sets, visit_link_row, visit_link_state_text, +5 more. Full operation/file lists are in the generated JSON.
- Layer workflows (0): none. Flat layers without workflow dirs: 4.
- Public interfaces: 308 crate-root exports; ServiceRoot, agreements, exceptions, executive, home, inbox, initial, issue, +300 more (capped; crate-root lexical scope only).
- Dependencies out: 5 entries; internal resolved: erpx-client. External/non-member: 3; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_service_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 321 lexical test attributes in reachable files; 2 on-disk test files: products/service/ui-dioxus/tests/rendered_tests.rs, products/service/ui-dioxus/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/service/ui-dioxus/src/port.rs (19384), products/service/ui-dioxus/src/screens.rs (4776), products/service/ui-dioxus/src/jobs.rs (3633).
- Member gaps: none flagged unresolved by the generator.

### `products/supply/ui-dioxus` — `erpx-supply-product-ui`

- Owner: `supply` (`product:supply`), kind `product-ui`, classification `unresolved`.
- Current location: `products/supply/ui-dioxus`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/supply/ui-dioxus/src/lib.rs.
- Size: 6 `.rs` files on disk under `src/`, 6 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 2.
- Public interfaces: 323 crate-root exports; port, screens, port::Availability, port::AvailabilityPage, port::Bill, port::BillAccount, port::BillCaptureInput, port::BillCaptureLine, +315 more (capped; crate-root lexical scope only).
- Dependencies out: 5 entries; internal resolved: erpx-client. External/non-member: 3; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_supply_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 190 lexical test attributes in reachable files; 5 on-disk test files: products/supply/ui-dioxus/tests/home_trap_tests.rs, products/supply/ui-dioxus/tests/live_http_tests.rs, products/supply/ui-dioxus/tests/rendered_tests.rs, products/supply/ui-dioxus/tests/req_progress_tests.rs, products/supply/ui-dioxus/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/supply/ui-dioxus/src/screens.rs (28326), products/supply/ui-dioxus/src/port.rs (15116), products/supply/ui-dioxus/src/port/bills.rs (488).
- Member gaps: unresolved=true; kinds: no_workflow_boundaries. Named gap: no workflow boundaries detected.

### `products/support/ui` — `erpx-support-product-ui`

- Owner: `support` (`product:support`), kind `product-ui`, classification `unresolved`.
- Current location: `products/support/ui`; target location: feature-first convention under ADR-060 (generator `target_location` is null; not provable statically). Crate roots: products/support/ui/src/lib.rs.
- Size: 3 `.rs` files on disk under `src/`, 3 reachable from crate roots.
- Features: none detected by the generator (no `feature` boundary).
- Layer workflows (0): none. Flat layers without workflow dirs: 2.
- Public interfaces: 272 crate-root exports; port, screens, port::BindEvidence, port::BytesTransport, port::ContactNote, port::CreateDeskRequest, port::CreateIncident, port::CreatePortalBinding, +264 more (capped; crate-root lexical scope only).
- Dependencies out: 5 entries; internal resolved: erpx-client. External/non-member: 3; unresolved: 0.
- Dependencies in (reverse callers, production edges): 2; apps/launcher, platform/ui.
- Naming: lib `erpx_support_product_ui` (source `cargo_default`, has_lib=true); bins: none.
- Tests: 210 lexical test attributes in reachable files; 2 on-disk test files: products/support/ui/tests/rendered_tests.rs, products/support/ui/tests/screen_tests.rs.
- Transactions: GAP — not emitted by the generator (lexical scan cannot prove transactions); no module guide applies to this member kind.
- Hotspots (largest `.rs` by lines, size proxy only): products/support/ui/src/screens.rs (19763), products/support/ui/src/port.rs (9724), products/support/ui/src/lib.rs (86).
- Member gaps: unresolved=true; kinds: no_workflow_boundaries. Named gap: no workflow boundaries detected.

## Workspace gaps (named, not invented)

- Unresolved total 100: `layer_flat_files_beside_workflows` 78 (flat files beside workflow directories), `no_workflow_boundaries` 20 members with no detected workflow boundary, `crate_root_outside_workspace` 2 (`modules/files/server` -> `../../../tests/support/files/preview-tool-fixture.rs`; `platform/composition` -> `../../tests/support/files/files-held-tool.rs`). Per-member attribution is in the member blocks and the generated JSON.
- Transactions: GAP for every member. The generator explicitly does not emit transactions; no transaction boundary, isolation level or outbox claim is made in this inventory. Evidence must come from owning-module guides, migrations and reviewed code, which are outside this generator's scope.
- Generators: GAP workspace-wide. The generator explicitly does not emit generators; SQL/generator equivalence is not assessed here.
- Target locations: GAP as proof. Feature-first target paths are a convention (ADR-060); the generator sets `target_location` to null because target placement is not statically provable.
- External/published-package consumers: GAP beyond tracked text trees. Bin textual consumers cover tracked `scripts/`, `ops/` and `.github/` word references only; crates.io/publication or downstream-repo consumers (if any) are not probed.
- Git/GitHub serialized mutations: unverifiable by filesystem inventory (serialized by policy; see Serialized shared paths).
- Runtime reachability, feature completeness and architectural compliance: not certified by any field here (generator scope statement).

Generated 2027-01-02 from HEAD `95d7e84ecbb45a1d923b2b25e634caf917900bd6` by lane `l7-inventory-docs`. Source JSON retained in scratch (not committed): `.scratch/dev/coordination/drain23/l7-inventory-docs/generated-inventory.json`.
