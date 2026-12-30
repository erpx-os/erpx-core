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
