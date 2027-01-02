# Additive naming and one unified CLI

Accepted for Plan 1 (PAR-09, #364) under [Master Goal 5.1](../../GOAL.md#feature-first) and the [naming section](../production-plan.md#naming). This records the naming decision and the read-only CLI scope. It starts no rename, binary split, Plan 2 or Future 3 work; implementation and certification require separate evidence. [ADR-060](ADR-060-feature-first-architecture.md) still governs feature placement; this decision adds naming only.

## Context

Names already follow several patterns: packages `erpx-<owner>-server` (for example `erpx-finance-server`) and `erpx-<product>-product-ui`, platform packages `erpx-platform-*`, `erpx-ui`, `erpx-contracts` and `erpx-client`, and binaries `erpx-server`, `erpx-edge`, `erpx-catalog`, `erpx-operator-readiness` and `erpx-files-scan-held-tool`. At the pre-decision baseline there is no single `erpx` command and no `erpx-<product>` product binary. `erpx-server` is load-bearing in deployment scripts, so a cosmetic bulk rename would break consumers without improving a use case.

## Decision

### Short business names internally, explicit namespaces externally

Inside the repository, use the short business name of the feature and use case, identical for the Rust backend and the Dioxus UI, for example `invoices/void.rs` under Finance. Do not repeat the `erpx-` prefix in internal module, feature or use-case names.

Where a name leaves the repository or crosses a boundary, make the namespace explicit:

| Surface | Rule | Example |
| --- | --- | --- |
| Cargo package | `erpx-<owner>[-<role or capability>]` | `erpx-finance-server` |
| Library / dependency alias | Only when it removes ambiguity | `finance = { package = "erpx-finance-server", path = "modules/finance/server" }` in `[dependencies]` (path from workspace root) |
| Executable | `erpx[-<product>]`, suffix only for a real role | `erpx-edge`, later `erpx-finance`; `erpx-files-worker` |
| Unified CLI | One command | `erpx` |
| Desktop display name | Always ERPX | ERPX |
| Internal launcher | Only if it is a separate binary or app | `erpx-launcher` |
| Repository | Short name | `erpx` |
| Database | `erpx_<product>` | `erpx_finance` |
| Container image | `erpx/<product>` | `erpx/finance` |
| Service display name | Product name only | Finance |

A new crate still requires dependency or measured-build evidence under ADR-060; a name never implies a new crate, service or layer.

### Compatibility and retirement

Preserve `erpx-server` and the other legacy binaries, published package names, public APIs, workspace membership and lockfile resolution, the shared Cargo cache layout, and environment and deployment contracts. No cosmetic bulk renames. The actual split into per-product binaries (`erpx-<product>`) happens only at M05 in Plan 2, after the Architecture Gate.

Before any rename, record an inventory row with old name, new name, owner, consumers, compatibility measure and retirement condition. The inventory must cover Cargo manifests and lockfile, imports, build scripts, Dioxus configuration, development and runtime scripts, CI, tests, fixtures, architecture and catalogue checks, documentation, deployment and external consumers. A retained old name is an alias with one owner and one retirement condition: it retires only when the inventory shows no remaining consumers and the affected callers pass focused checks. Until then both names resolve to one implementation; aliases never fork logic.

Current inventory disposition, from the manifests and scripts at the base of this decision:

| Current name | Disposition | Known consumers | Retirement condition |
| --- | --- | --- | --- |
| `erpx-server` (binary, `erpx-platform-composition`) | Retained; the unified CLI delegates to it, never replaces it in Plan 1 | `scripts/local/docker-native.sh`, `scripts/local/docker-cutover.sh`, ops deployment | Plan 2 M05 product split, when those scripts and ops consumers move together |
| `erpx-edge`, `erpx-catalog`, `erpx-operator-readiness`, `erpx-files-scan-held-tool` | Retained; each suffix names a real role or capability | Composition and platform builds | Only with their owning feature retirement |
| `erpx-<owner>-server` packages | Retained; they already match the package rule | Workspace, composition features, tests | No rename planned |
| `erpx-<product>-product-ui` packages | Retained; product is the owner, `product-ui` the role | Workspace, Dioxus builds | No rename planned |
| `erpx-platform-*`, `erpx-ui`, `erpx-contracts`, `erpx-client` | Retained; dependency aliases only where unclear | Workspace consumers | No rename planned |
| `apps/launcher` | Internal only; `erpx-launcher` only if a separate executable exists | Workspace membership | ADR-059 launcher decision |
| `erpx` (unified CLI) | Absent at the pre-decision baseline; Plan 1 adds a `[[bin]] erpx` in `platform/composition` beside retained `erpx-server` and internal `erpx-launcher` (scope in the next section; no delivered or certified claim) | None | Not applicable |

### Unified CLI: read-only now, mutation only on the roadmap

In Plan 1 the unified `erpx` command is a new `[[bin]] erpx` in `platform/composition`, retained alongside `erpx-server` and the internal `erpx-launcher`, implementing only `--help`, `--version`, `status` and `doctor` through existing public interfaces; this scopes the work and claims no deliverable. It must not duplicate supervisor, deployment or business logic, must not start or stop services, and must not ship placeholder commands. `status` and `doctor` are offline and read-only: they take workspace inputs only from the current directory or an ancestor workspace root and change nothing; they perform no live service-health probing (no network, database or port checks presented as health).

The following are roadmap only and are not authorized by this decision: `init`, `start`, `stop`, `restart [product]`, `logs`, `migrate`, `backup`, `restore`, `update` and `config`. If they are built later, they must delegate to the existing scripts and owners rather than reimplementing them, under a separate grant and review. Plan 2 and Future 3 do not start from this decision.

## Consequences and validation

Keeping legacy names costs a mapping table, but avoids breaking deployment, lockfile and published-package consumers. The main risk is confusion between the `erpx` command, `erpx-server` and future `erpx-<product>` binaries; the table above is the disambiguation, and each retained alias needs its retirement condition recorded before it can be removed.

Validation follows the PAR criteria: PAR-01 inventory, PAR-03 local build (one workspace, one `target/`), PAR-04 commands, PAR-05 backend slices, PAR-06 Dioxus use cases, PAR-07 adapters, PAR-09 composition and launcher wiring, PAR-11 validation, PAR-13 retirement evidence and PAR-15 certification. One shared mapping serves them with no conflict: PAR-01 owns the naming inventory, PAR-09 owns the unified CLI surface, and PAR-11 owns validation of that mapping. Any future rename or CLI implementation checks affected callers, contract compatibility and authorization, and independent review before acceptance. This decision alone certifies none of them.

## Inventory completion (appended 2027-01-02, PAR-01 lane `l7-inventory-docs`)

Appended by lane `l7-inventory-docs` (#368, docs-only, no cargo lease) at HEAD `95d7e84ecbb45a1d923b2b25e634caf917900bd6`; the sections above are unchanged (pre-edit SHA-256 `c6e369a1f6d792872f27d5a183d820437595407b63847d08fbc75136c2ecee70`, backup in scratch lane `backup/`). The assembled per-member inventory is [workspace-inventory.md](../status/foundation/delivery/workspace-inventory.md), generated by `scripts/testing/rust_workspace_inventory.py` (exit 1: 100 unresolved gaps; JSON complete). Member count reconciled: root `Cargo.toml` expands to **78** members (41 backend, 28 product-ui, 8 platform, 1 launcher), superseding the scout/assignment figure of 75; the inventory covers 78/78.

**Old → new rows: none performed.** No rename is recorded in the disposition table above, and this lane performed none. Every surface below is therefore `none` in the old → new column; a future rename must add its own row (old name, new name, owner, consumers, compatibility measure, retirement condition) before it lands. Current-state observation only: at HEAD the generator finds an explicit `erpx` bin in `platform/composition` (`src/cli.rs`) beside retained `erpx-server`; this append records that inventory fact and certifies no CLI scope, deliverable or PAR-09 acceptance.

| Surface | Current names / evidence at HEAD | Old → new | Owner | Consumers | Compatibility / retirement |
| --- | --- | --- | --- | --- | --- |
| Cargo manifests + lockfile | 78 members, 78 unique packages; `Cargo.lock` serialized | none | Platform (workspace) | Workspace build, composition, tests | Retained per Compatibility section; rename only with a new row above |
| Imports | 8,518 crate-root lexical exports; `pub` facade per module (inventory member blocks) | none | Owning module/product | Composition and member callers | Crate-root lexical scope only; recursive `pub use` not guessed (named gap) |
| Build scripts | `scripts/local/workspace_build.py` lease queue; `rust:check`/`rust:test`/`rust:batch` package scripts | none | Platform | Local verification lanes | Names retained; build-scope policy unchanged |
| Dioxus configuration | 28 product-ui members; 1 tracked `Dioxus.toml` | none | Product (UI) | Dioxus builds, launcher | Retained; no product binary claim |
| Dev/runtime scripts | `scripts/local/docker-native.sh`, `scripts/local/docker-cutover.sh` | none | Platform/ops | `erpx-server` deployment (27 textual refs) | `erpx-server` retained; moves only with M05 split |
| CI | `.github/workflows/nextjs.yml`; 10 tracked `.github` files | none | Platform | Hosted CI (deferred to late P08 final gate) | Surface recorded only; no CI pass claimed |
| Tests | `tests/` tracked files 3,380; catalogue under `tests/catalogue/`; per-member test facts in inventory | none | Owning module/product | Test runners, suites | Package/bin names are test consumers; rename needs caller checks |
| Fixtures | `fixtures/` tracked files 238; `fixtures/external-product/` is the sole non-member tracked manifest | none | Platform/owning module | Tests, fixture crates | 2 crate-root paths resolve into `tests/support/files/` fixture roots (named gaps) |
| Architecture/catalogue checks | `scripts/testing/rust_workspace_inventory.py`; `structure:check` package script | none | Platform | PAR-01/PAR-11 validation | Generator gaps (100 unresolved, 849 notices) stay named, not waived |
| Docs | This ADR; `docs/production-plan.md#naming`; GOAL PAR-01; workspace inventory | none | Platform | Contributors, reviewers | Doc paths are consumers; moving docs needs its own row |
| Deploy | `ops/` tracked files 89; docker scripts above | none | Platform/ops | Deployment contracts | Preserve env/deployment contracts; per-product binaries only at M05 |
| External consumers | Textual refs in tracked `scripts/`,`ops/`,`.github/` only (`erpx` 235, `erpx-server` 27, `erpx-edge` 1, `erpx-catalog` 1, `erpx-operator-readiness` 4, `erpx-launcher` 6) | none | Platform | Unknown beyond tracked trees (GAP) | No name retires while consumers are unprobed; published/downstream consumers are a named gap |
| Workspace dependency aliases | 103 aliases; no duplicate bins/libs; one platform pair `catalog`/`catalogue` (member vs non-member TS tree) | none | Platform | Member manifests | Aliases retained; pair is informational, not a rename |

Residual gaps carried from the inventory (named, not filled): transactions and generators are not emitted by the generator for any member; target locations are convention, not proof; external/published consumers beyond tracked text trees are unprobed. This append completes the PAR-01 matrix rows only; it certifies no PAR criterion.
