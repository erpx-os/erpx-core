# ERPX Master Goal 5.1 — Feature-First Architecture

<a id="erpx-master-goal-50-parallel-architecture-and-complete-rust-dioxus-migration"></a>
<a id="erpx-master-goal-v41-codex-orchestrator-64-muse-ember-workers"></a>
<a id="erpx-master-goal-v34-for-the-muse-ember-11-lead-and-native-subagents"></a>
<a id="owner-command-for-muse-ember-11"></a>

## Owner command — one active lead and direct Muse workers

Master Goal 5.1 is the sole active goal on `codex/erpx-dioxus-foundation`. It updates the architecture in 5.0 in place and supersedes conflicting instructions from v4.4, v4.3, v4.2 and v4.1, including migration-first sequencing before the Architecture Gate, Astra workers, competing leads and Codex-only wording that forbids the owner-directed lead handoff in section 5.4. Legacy anchors for those versions are retained below only so inbound links keep resolving; they confer no active authority.

Work proceeds in two large plans in strict order. **Plan 1 — Parallel Architecture** restructures Frontend, Backend, Platform and Build so every product and Backend passes the Architecture Gate. **Plan 2 — Complete Migration** then moves the Next.js and TypeScript business runtime to Rust/Dioxus with the AI Builder, until every workflow works in production use and Next.js is removed. When Plan 1 passes the full gate, the Lead starts Plan 2 immediately without waiting for a new order.

The end state is Rust + Axum Backend; Dioxus for Web/WASM and macOS Native through Blitz; Domain-Driven Design, Feature First, Vertical Slice Architecture, Hexagonal Boundaries, CQRS and business naming through Screaming Architecture; one independent service and one database per product; AI-built screens and notification rules only through approved capabilities; Muse Ember 1.1 direct workers up to 64; GitHub Project #1 as the sole live task tracker; and no Next.js or TypeScript business runtime remaining at migration exit. Repository and GitHub content is English. Owner progress reports are Thai.

> **Master Goal 5.1 (accelerated revision):** Complete Plan 1 (PAR-01..15) through the full Architecture Gate, then Plan 2 (M01–M08) until verified completion and Next.js business-runtime removal — executing at maximum safe parallelism on the 1TB NVMe volume: registered lane worktrees on separate branches, parallel leased Cargo verification per lane with per-lane targets and one shared warm sccache, parallel staging/audit/database/UI lanes, single serialized Git and Tier-4 authority. Legacy TypeScript is read-only specification: no new or edited TS/TSX ever; TS leaves only by proven Rust replacement or by removal after caller proof. No Plan 2 before the Architecture Gate passes in full. Success counts ONLY: audit PASS + leased verify PASS + code on remote (verified SHA) — plus measured throughput reported every 15 minutes.

<a id="throughput-recovery-v42--10-closest-closures-parallel-safe-verification-consolidated-builds"></a>
<a id="direct-migration-v44--vertical-rust-and-dioxus-workflows"></a>
<a id="migration-first-v43--rust-backend-then-dioxus-ui-then-architecture-and-typescript-retirement"></a>

Legacy anchors keep existing links working under Master Goal 5.1. Every acceptance, security, data-integrity, enterprise-identity, independent-review, serialized Git/GitHub, four-service, local-default and final-CI safeguard that remains valid under sections 2–8 is preserved; conflicting sequencing and staffing rules from v4.1–v4.4 are not.

## 1. Main goal

Organize by business capability. Structure around use cases. Keep dependencies explicit. Start simple and grow with evidence. Optimize for humans and AI alike. Make every abstraction earn its existence.

### Design objectives

1. Help people read and understand the code by following a business operation.
2. Give AI workers a precise, independently reviewable change scope.
3. Make it easy for open-source contributors to locate an owner, a use case and its tests.
4. Support safe parallel development with few shared-file conflicts.
5. Keep long-term maintenance local to the rules and use cases that change together.
6. Prepare for independent product services through explicit contracts and ownership.
7. Avoid needless complexity and overengineering.
8. Minimize the context and tokens needed to understand and change a workflow.
9. Shorten time to market while preserving correctness, security and data integrity.

| Plan | Goal | Exit criterion |
| --- | --- | --- |
| **Plan 1 — Parallel Architecture** | Organize Frontend, Backend, Platform and Build for parallel work by people and AI | Every product and Backend passes the Architecture Gate |
| **Plan 2 — Complete Migration** | Migrate the Next.js and TypeScript business runtime to Rust/Dioxus with the AI Builder system | Every workflow works in real use and Next.js is removed |

<a id="approved-direction"></a>

Approved direction, preserved unless a section below states the Plan 1/Plan 2 timing:

- One Cargo workspace and lockfile for server, shared crates and Dioxus, using the pinned toolchain and a per-lane root Cargo target (hub or registered lane worktree). Pin each external dependency once in workspace dependencies and consume it through a shared adapter in `platform/`. Record license, maintenance, security advisories, platform support (Web/WASM, macOS Blitz) and measured footprint before adoption. Reuse before writing: owning public exports, shared `platform/` crates, other in-repo owners, maintained upstream libraries, then new code only for a proven gap. Never vendor, fork or copy upstream code without Lead authorization.
- DDD bounded contexts, Hexagonal Architecture (Ports and Adapters) and CQRS with commands and queries separated; queries never change business state. Dependencies point inward. Each business rule stays with its owning bounded context.
- One independent service and database per product, with the actual database-ownership separation delivered in Plan 2 (section 3.3). Develop and verify under the mandatory local-default workflow first. Cross-product actions never wait on a remote service inside a database transaction; Plan 1 file separation preserves existing transaction boundaries.
- Total Dioxus cutover with no retained Next.js business runtime at exit. Targets are responsive Web/WASM and macOS Native (Blitz) only; keep platform-specific behavior behind adapters and one Dioxus business UI for standalone and Shell.
- Legacy Next.js/TypeScript is a read-only specification during migration under the Rust-First Legacy Retirement Policy in [AGENTS.md](AGENTS.md#rust-first-legacy-retirement-policy), the canonical six-category classification: classify every changed TypeScript hunk in categories 1-6, justify categories 1-5 concretely in the receipt, and hold category 6 (unnecessary legacy expansion) for removal or Rust replacement while preserving contributor WIP. No new TypeScript or changes to existing TypeScript are authorized in the current work; a classification or integration grant never authorizes such edits. No new capabilities, authoritative rules or authorization in TypeScript — new work is Rust-only. Only essential existing unchanged hunks may integrate under categories 1-5, with concrete justification, independent audit, and the explicit lead grant; any such temporary bridge requires named callers, a Rust replacement, an issue and a retirement condition. Track added and deleted TypeScript separately by kind, distinguishing business-runtime, test and tooling growth, recording rationale and retirement path in the receipt. Preserve existing callers, compatibility, transactions, data integrity and permissions; do not retire prematurely or weaken the Architecture Gate. Prefer Rust tests; no TypeScript refactors, header/cleanup churn or legacy-only tests.
- English for all repository content: documentation, plans, commits, code, tests and diagnostics. Preserve localized product strings, Unicode fixtures, legal identifiers and immutable evidence. Add no code comments; express intent through names, types, small functions and executable tests, with rationale in `docs/` and ADRs.
- Keep contributor settings unchanged. Preserve the four-service policy, reserved ports, staging prohibition and secret-handling safeguards in the next section and in [AGENTS.md](AGENTS.md).

<a id="dev-container-first"></a>
<a id="native-macos-development-and-linux-containers"></a>
## Four-service policy

On the operator Mac, only **PostgreSQL, MinIO, Nginx and Cloudflare Tunnel (cloudflared)** run in Docker for ERPX, on OrbStack (below). Preserve the Compose networking in [compose.yaml](ops/cloudflare/erpx-local/compose.yaml) and Nginx routing in [nginx.conf](ops/cloudflare/erpx-local/nginx.conf): the tunnel shares the Nginx network namespace (`network_mode: service:proxy`, `depends_on: proxy`) and both containers and their routing are preserved as one routing dependency. Do not expose a new host listener, bypass the proxy, or change remote Cloudflare configuration, DNS or tokens. Reuse healthy services; do not restart the stack merely to inventory it.

**OrbStack is the current operator Mac standard (owner-authorized switch; no measured improvement claimed).** The owner supersedes the former Colima-only mandate and the obsolete fixed 3–4 GiB allocation assessment, and has authorized the switch to OrbStack now, without tests, benchmarks or rehearsals as prerequisites. Selection rests on vendor documentation of on-demand, fully dynamic memory allocation with unused memory returned to macOS ([efficiency](https://docs.orbstack.dev/efficiency)); that is a vendor claim, no local measurement is claimed, and none is required for the switch. Licensing is operator-held: freelance, business and commercial use requires a paid per-user license, and the 30-day Pro trial degrades to Free (personal use only) afterwards ([licensing](https://docs.orbstack.dev/licensing)); purchase and sign-in are owner-only acts, never performed by a worker. Use OrbStack's native `orbstack` Docker context only explicitly per ERPX command (`docker --context orbstack ...`) after verifying its endpoint is the local `unix://~/.orbstack/run/docker.sock`; never run `docker context use orbstack` and never make it the global or default context. Keep the operator settings `docker.set_context=false` and `docker.expose_ports_to_lan=false` / `machines.expose_ports_to_lan=false` so OrbStack does not switch the global context or publish ports to the LAN, and restore `default` immediately if the global context is switched anyway. Preserve the `default` context; use `orbstack` only per command as above. The former `colima-erpx-foundation` context is absent and the VM is stopped and retained complete offline, including all source volumes and the unattributed anonymous volume; do not recreate the context or start the profile for daily work, and never prune its volumes/networks. Unrelated workloads (`epsx-dev-postgres-1`, `open-webui`) were reported on the mixed VM before retirement; a later live inventory recorded only the four stopped ERPX originals, so their presence in the retained disk is unresolved and they are retained offline either way — resolve the discrepancy before any deletion, and otherwise leave them untouched. Stop ERPX containers only by exact name on an explicit context. The operator runbook is [ops/containers/mac-development.md](ops/containers/mac-development.md).

Preserve through the switch: the four services and their Compose networking and Nginx routing (including the tunnel sharing the Nginx network namespace), the native macOS runtime for every other workload, scoped isolation from staging and production, and the data/volumes on both sides until the OrbStack services answer on loopback. Transfer is cold only: stop the ERPX writers by exact name for the final consistent copies, with exactly one writer per volume and exactly one active tunnel connector at any time — never simultaneous writers or connectors. Rollback from OrbStack is the cold return by exact name to the preserved Colima copies. Recovery first requires reinstalling `colima` under separate authorization (the binary and `colima-erpx-foundation` context are absent; the complete VM disk is retained offline), then stopping the OrbStack writers and reconciling the divergence since the move before starting the preserved copies — exactly one writer per volume and one tunnel connector at any time, and never run both sides, since writers live on OrbStack and the Colima copies are a stale pre-move snapshot. Keep both sides' data until the recovered services pass loopback health/routing checks; do not delete the retained disk or prune it for daily work, and resolve the unattributed volume and the reported-workload discrepancy under authorization before any deletion.

**Optional later measurement.** No measurement gates the switch and none is claimed. If the operator later wants evidence, compare the same workload idle and loaded on the explicit `orbstack` context (host free RAM, engine allocation, per-container working set with private/cache split, 5-minute CPU, PostgreSQL idle bound in section 2.7) and reclaim after load; vendor figures are not local evidence.

Run every other ERPX workload directly on macOS: lead coordination, dispatched workers, Git, GitHub CLI, Rust, Cargo, dx, Blitz, Web, APIs, jobs, the development gateway on port 3100, scanners, migration and fixture drivers, browser automation, tests and release builds. No Dev Containers or per-lane Compose stacks on this Mac; contributor-container documentation remains separate for other contributors. Check the existing development gateway and public development health before starting services, preserve unknown-host 404 behavior, and never start ERPX or any ERPX helper on reserved ports 3000, 3001 or 8080, which belong to other projects. Private production port 3101 is loopback only and is never used for development.

Do not touch staging unless the owner explicitly instructs it: no staging visits, health checks, deployments, builds in staging directories, migrations, or configuration or route changes. Keep `.env` and `.env.local` ignored and out of Git, never commit credentials or raw agent logs, and never print secrets from logs. Development browser credentials live only in ignored `.scratch/dev/credentials/console-dev.json` with mode `0600`; never print, commit or copy them to another environment. Repeat no completed data transfer; if a proven schema dependency remains, use only the minimum required development databases from `erpx_dev_*` under the [operations safeguards](docs/status/foundation/contracts/operations.md#erpx-development-infrastructure-migration), preserving originals and verifying backup and rollback.

<a id="start-or-resume"></a>
<a id="checkpoint-and-recovery"></a>

## Resume the local WIP

This is the single resume procedure for Master Goal 5.1. No other resume, restart or checkpoint procedure in active documentation overrides it.

1. Read [AGENTS.md](AGENTS.md), this file, the [Foundation plan](docs/production-plan.md#foundation) and, where a lane requires it, the [Foundation index](docs/status/foundation/README.md), [architecture](docs/status/foundation/architecture.md), [branch rules](docs/status/foundation/delivery/branches.md) and the latest evidence in the [handoff](docs/status/foundation/delivery/muse-handoff.md). A newer verified handoff may supersede older evidence, never this goal.
2. Refresh live status before dispatch and throughout: run `python3 scripts/community/board.py` from the repository root, or `python3 scripts/community/board.py <TASK_ID>` for one card (section 6). Keep Foundation 141, ARCH 34, GRAPH 24, BUILD 21 and PAR denominators independent and exclude the 29 roadmap summary issues. This file carries no board snapshot; the live read governs every count.
3. Inspect the existing checkout read-only, then reconcile each lane against current behavior before editing:

   ```sh
   git status --short --branch --untracked-files=all
   git rev-parse HEAD
   git log -12 --oneline
   git diff --cached --name-only
   git diff --stat
   git diff --check
   git ls-remote origin refs/heads/codex/erpx-dioxus-foundation
   docker --context orbstack ps -a --format '{{.Names}} {{.Status}}'
   ```

   Inspect the owners of running workers and commands, the shared root Cargo target, coordination and lease state under `.scratch/dev/coordination/` and `.scratch/dev/leases/`, ports, browser sessions and database fixtures. Inspect untracked files separately. Compare the latest diff and receipts with their tested base. Preserve existing WIP and other contributors' changes: never reset, clean, stash, blindly replay patches, stage the whole tree, overwrite unrelated edits or publish scratch files. Keep credentials, local database details and raw logs private.
4. Resume existing work before allocating a replacement: reuse valid prior work, close only the remaining gaps, and retire instructions superseded by verified commits. Confirm there is exactly one active Lead, that the previous Lead has stopped dispatching before any handoff (section 5.4), and that no lane holds overlapping write paths or resource leases. Dispatch under Plan 1 first (section 2); start no Plan 2 front until the Architecture Gate passes in full, after which the Lead starts Plan 2 immediately.
5. Classify blockers and assign technical repairs immediately: fix stale fixtures, missing dependencies, schema issues, permission failures and integration gaps, then retry the original task. When an external device or decision is unavailable, finish independent prerequisites and keep other lanes working; request an owner decision only when genuinely required. Use disposable PostgreSQL fixtures on separate leases for database lanes and confirm the executed test count, including filtered and skipped cases. Never use real business databases for tests.
6. Before stopping or handing off, record the tested SHA, stable task IDs, changed paths, exact checks and outcomes, retained legacy callers, remaining risks, active grants and leases, blockers, and the next executable command with its expected result; append a short resume entry with those facts to the [handoff](docs/status/foundation/delivery/muse-handoff.md). Record CI as deferred until the final gate, then link results to the tested SHA. Keep credentials and raw logs out of Git. An owner stop overrides continuous execution: stop dispatch, preserve work and checkpoint promptly.

<a id="feature-first"></a>

## 2. Plan 1 — Feature-First Architecture

**Domain-Driven Design + Feature First + Vertical Slice Architecture + Hexagonal Boundaries + CQRS**

| Principle | Decision |
| --- | --- |
| Domain-Driven Design | Which bounded context owns the business decision, data and invariants? |
| Feature First | Where does the business capability live within its owner? |
| Vertical Slice Architecture | Which use case changes together from its entry point through its rules, effects and tests? |
| Hexagonal Boundaries | Which direction do dependencies point? Application code owns required ports and infrastructure implements them. |
| CQRS | Which operations change state and which only read it? |
| Screaming Architecture | Can a contributor identify the capability and operation from business names such as `invoices/approve`? |

Find the domain first, then the feature, then the use case. For example, Finance owns invoices, and approving an invoice is one use case. For a change, follow that operation across the backend, UI and registered tests. Preserve the same business names across all three. Keep logical boundaries explicit even in a single file. Neither the feature nor the slice implies a new crate, service or database.

Continue Plan 1 on the existing PAR issues. Preserve accepted work, pending edits, prior migration evidence and working callers. Apply [ADR-060](docs/adr/ADR-060-feature-first-architecture.md) progressively. A layer-first directory is transitional evidence and earns no feature-first certification by itself.

### ERPX Naming Convention and Unified CLI Architecture (PAR-01)

Naming is additive in Plan 1: keep the current Plan 1 structure and both pilots, and add no new plan, layer, dependency or resource, no cosmetic bulk renames, and no service, staging, production or database changes. This spec starts neither Plan 2 nor any later plan. Detail and examples live in [production-plan naming](docs/production-plan.md#naming).

- Use short business names internally, with the same feature and use-case name in the Rust backend and Dioxus, for example `invoices/void.rs`. Use explicit namespaces externally only when a name crosses a real boundary.
- The one user-facing CLI is `erpx`; the desktop display name is always **ERPX**. `erpx-launcher` remains internal only if a launcher stays separate.
- A Cargo package is `erpx-<owner>`, plus `-<role-or-capability>` only for a real role or capability. A library or dependency alias exists only when it is clear. An executable is `erpx` or `erpx-<product>`, for example `erpx-edge` or `erpx-finance`; a further suffix names a real role only, for example `erpx-files-worker`.
- Preserve `erpx-server` and legacy binaries, published packages, public APIs, workspace, cache and lock resolution, and environment and deployment contracts. Split actual product binaries only in Plan 2 wave M05.
- External examples only: repository `erpx`; the finance directory, module and CLI product `finance`; database `erpx_finance`; image `erpx/finance`; and the display name **Finance** service.
- The target `erpx` CLI provides the four useful read-only, offline commands `--help`, `--version`, `status` and `doctor` through existing public interfaces, with no duplicate supervisor or logic and no placeholder commands. Its deferred roadmap adds `init`, `start`, `stop` and `restart [product]`, `logs`, `migrate`, `backup`, `restore`, `update` and `config`.
- Before any rename, inventory manifests, imports, build, Dioxus, dev and runtime wiring, CI, tests, fixtures, architecture and status checks, docs, deploy and external consumers. Record old to new, owner, consumers, compatibility and the retirement condition, including aliases.

<a id="feature-rollout"></a>

### Delivery order

1. **Inventory.** Reconcile the current revision, committed changes, active grants and WIP with the real source tree. For every workspace member identify product, business owner, features and use cases, current and target locations, public interfaces, dependencies in both directions, transactions, tests, generators and shared edit hotspots. Classify feature-first, layer-first, mixed and unresolved cases. Identify sound boundaries to reuse and prioritize actual conflicts or dependency problems. Generate facts available from source with [the workspace inventory](scripts/testing/rust_workspace_inventory.py) and review ambiguous or missing relationships with the owner.
2. **Pilot.** Select representative existing workflows in **both Finance and Commercial**. Each pilot includes its Rust backend and Dioxus UI, affected ports, registrations and callers. Start from the integrated behavior and change placement only. Where a comparison is valid, measure equivalent use cases before and after under a comparable toolchain, build profile, cache state and review scope. Record the two revisions, evidence and observations against the existing PAR issues. No pilot result is implied by adopting this plan.
3. **Decide.** Have an independent reviewer locate a rule and its UI by business name, trace a command or query through its port, identify the tests and check that a change stays within the assigned feature. Compare the measurements below for each pilot, explain trade-offs and resolve regressions. Both pilots must prove discoverability, isolation and preserved behavior, pass section 8.1 and be accepted by the Active Lead before wider conversion. Record missing or incomparable observations and their limitations. Claim no improvement without evidence. If either pilot fails, correct and repeat the affected checks before expanding.
4. **Roll out.** Only after both pilots pass, extend only patterns with demonstrated benefits to remaining owners and products by dependency order with disjoint feature or use-case grants under section 5. Use up to 64 direct local Muse Ember 1.1 workers at max effort. Apply the same verification and independent review per batch. Prove concurrent changes within one module, within one product and across products. Leave sound boundaries in place even if their layout differs. Plan 2 still requires the full [Architecture Gate](#architecture-gate).

| Pilot observation | What to record before and after |
| --- | --- |
| Understanding | Distinct source files opened to explain the workflow, including tests and contracts |
| Finding and changing | Time to locate a use case and implementation lead time for an equivalent change, separately |
| AI context | Context needed and measured input and output token consumption for the same scoped task and model |
| Build and review | Focused compile time, test time, integration queue wait and independent review time, measured separately |
| Boundaries and contention | Dependency violations and file ownership conflicts, including rejected overlapping grants and their causes |
| Delivery and quality | Regressions and rework, with causes, and independently reviewed workflows integrated per comparable observation period |

Use recorded observations for human and AI tasks. Separate measured results from estimates. Keep raw logs and worker identities private. Project #1 remains the only live registry.

### 2.1 Project structure

Use one Cargo workspace. Keep business-owner boundaries per [ADR-052](docs/adr/ADR-052-rust-backend-and-domain-aligned-frontend.md), [ADR-058](docs/adr/ADR-058-module-first-workspaces.md) and [ADR-059](docs/adr/ADR-059-dioxus-foundation.md), with the internal placement decision in [ADR-060](docs/adr/ADR-060-feature-first-architecture.md). The tree shows target locations. Create each part only when a real responsibility requires it.

```text
erpx/
├── AGENTS.md
├── GOAL.md
├── CONTEXT.md
├── CONTEXT-MAP.md
├── Cargo.toml
├── Cargo.lock
├── rust-toolchain.toml
│
├── .cargo/
│   └── config.toml
│
├── apps/
│   └── launcher/
│       └── src/
│           ├── main.rs
│           ├── bootstrap/
│           └── products/
│               ├── finance/
│               ├── sales/
│               └── people/
│
├── modules/
│   └── <owner>/
│       ├── README.md
│       ├── contracts/
│       │   └── src/<feature>/
│       ├── server/src/
│       │   ├── lib.rs
│       │   ├── <feature>/
│       │   └── shared/
│       └── ui/src/<feature>/
│
├── products/
│   └── <product>/ui/src/
│       ├── lib.rs
│       ├── routes.rs
│       └── <feature>/
│
├── platform/
│   ├── contracts/
│   ├── client/
│   ├── ui/
│   │   └── src/
│   │       ├── primitives/
│   │       ├── components/
│   │       ├── forms/
│   │       ├── layouts/
│   │       └── workspace/
│   ├── composition/
│   │   └── src/
│   │       ├── products/<product>/<feature>/
│   │       ├── owners/<owner>/<feature>/
│   │       └── services/
│   ├── runtime/
│   ├── shared/
│   ├── catalog/
│   ├── edge/
│   ├── workplace/
│   └── front/
│
├── migrations/
│   └── postgres/
├── contracts/
│   └── next/
├── tests/
│   ├── unit/
│   ├── integration/
│   ├── support/
│   └── catalogue/
├── fixtures/
├── scripts/
├── docs/
│   ├── TOC.md
│   ├── production-plan.md
│   └── adr/
├── target/
└── .scratch/dev/
```

#### Grow the feature with its responsibilities

| Scope | Placement |
| --- | --- |
| Small | One cohesive, business-named Rust file with one responsibility |
| Medium | One shallow feature directory with files for independently changing use cases and shared rules |
| Large | Optional subdirectories for complex use cases, queries or adapters within the feature |
| Independent crate | Only when dependency isolation or measured build cost justifies it in the existing workspace |
| Independent service | At the product boundary in Plan 2, with product-owned data |

Use the shallowest structure that keeps each change understandable and testable. Require no fixed layer tree, even within a feature. Use responsibility count, coupling and concurrent editors to diagnose collisions. Line count alone never justifies splitting a file. Avoid empty layers, placeholders, unused abstractions and crates per file, feature or worker. Allow forwarding only for a deliberate public API or necessary compatibility. Never duplicate a domain rule across slices or split files just to occupy more workers. Put a contract in `modules/<owner>/contracts/` only when it is genuinely shared. Use owner-local `shared/` only for the same semantics needed by multiple features of that owner. Name the owner, reason and actual consumers of every shared component. Keep cross-owner business rules in their original context.

As each owner is converted, maintain a short English `modules/<owner>/README.md` covering purpose, owner, feature and use-case map, public interfaces, dependencies, invariants, transaction boundaries, tests and how to extend a feature. Generate discoverable paths, exports, dependencies and caller lists from source. Explain decisions and link to registered tests. Avoid bulk placeholder guides and duplicate status registers.

### 2.2 Backend architecture

For example, `modules/<owner>/server/src/` can group use cases and common rules as follows. These are illustrative choices, never a required set of files.

```text
modules/finance/server/src/
├── lib.rs
├── invoices/
│   ├── mod.rs
│   ├── create.rs
│   ├── approve.rs
│   ├── cancel.rs
│   ├── list.rs
│   ├── detail.rs
│   ├── model.rs
│   ├── rules.rs
│   ├── ports.rs
│   ├── http.rs
│   └── postgres.rs
├── payments/
│   ├── mod.rs
│   ├── receive.rs
│   ├── refund.rs
│   ├── reconcile.rs
│   └── model.rs
├── banking/
├── receipts/
└── reconciliation/
```

If creation grows more complex, expand that use case independently. This example groups reads and infrastructure where useful. Rust module declarations connect the files in either layout.

```text
modules/finance/server/src/invoices/
├── mod.rs
├── model.rs
├── rules.rs
├── approve.rs
├── cancel.rs
├── ports.rs
├── create/
│   ├── command.rs
│   └── validation.rs
├── queries/
│   ├── list.rs
│   └── detail.rs
└── adapters/
    ├── http.rs
    └── postgres.rs
```

- `lib.rs` registers features. Each feature exposes only named operations and types through its small public interface. Preserve the owner's published facade for existing consumers. No feature or owner imports another's private domain, commands, queries, adapters or storage.
- Dependencies point inward. Domain rules and value types are independent of Axum, HTTP, SQL, databases, networks, Dioxus and other UI. Application use cases own orchestration. Commands authorize changes, apply shared domain invariants, own idempotency and coordinate transactions. Queries authorize reads and never change business state.
- Application code defines the ports it needs. Inbound HTTP and job adapters call the authorized application entry points. PostgreSQL and external adapters implement outbound ports. Composition wires these dependencies and routes without business logic.
- Preserve existing behavior, permissions, transaction ownership, atomicity, retry handling and rollback in Plan 1. Keep cross-owner transactions intact. Cross-product work uses published contracts, outbox and reconciliation where appropriate. Never wait on a remote service in a database transaction. Service and database separation belong to Plan 2.
- Partition generated SQL and registries by feature at the generator. Check statement identity, execution order and positional bindings before and after every move.

### 2.3 Frontend architecture

Use the same feature and use-case names as the backend and tests. This Finance example uses `products/<product>/ui/src/`.

```text
products/finance/ui/src/
├── lib.rs
├── invoices/
│   ├── mod.rs
│   ├── list.rs
│   ├── detail.rs
│   ├── create.rs
│   ├── edit.rs
│   ├── approve.rs
│   └── port.rs
├── payments/
├── banking/
├── dashboard/
└── reports/
```

- Keep pages, forms, tables, interaction state, capability ports and their adapters with the feature that uses them. Preserve necessary compatibility facades with named callers and removal conditions. Remove multi-workflow implementations from `screens.rs` and `port.rs`. For products still using `ui-dioxus/`, split in place until the legacy `ui/` can be safely retired.
- Reusable business components live in `modules/<owner>/ui/src/<feature>/`. Design-system primitives live in `platform/ui/`. Split `foundation.rs` by component group and responsibility. Keep one Dioxus UI for standalone and Shell on Web/WASM and macOS Native through Blitz. Platform differences stay in adapters.
- Keep any `routes.rs` thin. The Launcher selects products. Each product assembles its own feature routes and navigation. Keep route registration separate from business implementation.
- Preserve the design system and [FormDrawer rule](AGENTS.md). Long forms opened from the current page use a right drawer with a fixed header, scrolling body and full viewport width on small screens. Dedicated full-page forms stay inline. Small confirmations, searches and pickers may remain dialogs.

### 2.4 Reduce file collisions

Grant exclusive paths by feature or by use case within a feature. Never assign a directory at the same time as one of its children. For example, independent Finance changes could use these grants.

| Worker | Writable scope |
| --- | --- |
| Finance invoice creation | `modules/finance/server/src/invoices/create.rs` |
| Finance invoice approval | `modules/finance/server/src/invoices/approve.rs` |
| Finance Payment Backend | `modules/finance/server/src/payments/` |
| Finance Invoice UI | `products/finance/ui/src/invoices/` |
| Finance Payment UI | `products/finance/ui/src/payments/` |
| Composition Worker | Assigned route and dependency assembly |
| Shared UI Worker | Approved shared components |
| Contract Worker | Approved contracts and affected callers |
| Integration Worker | Assembly of reviewed work under Lead authorization |

Serialized write authority is required for:

- Root Cargo manifests and the lockfile
- Shared contracts and dependency versions
- Composition and routing entrypoints that are still shared
- Module registration and shared exports
- Migration sequence
- Git and GitHub mutations

Pre-split registration by product, owner and feature so editing an already-registered workflow never requires touching root registration again. Extend the existing Rust architecture checks to verify dependency direction, workflow boundaries, files combining multiple responsibilities and the reintroduction of collision points. Use line count only as a signal together with responsibility count and editor count; never split files by a number alone.

### 2.5 Workspace and build cache

Use one workspace at the hub and one root target per registered lane (hub or lane worktree):

```text
erpx/
├── target/
│   ├── debug/
│   ├── release/
│   ├── wasm32-unknown-unknown/
│   ├── dx/
│   ├── lanes/<lane>/
│   ├── sccache/
│   └── tmp/
└── .scratch/dev/
    ├── coordination/
    ├── workers/
    ├── leases/
    ├── receipts/
    └── logs/
```

Set the environment through the project's central build tooling:

```bash
# Hub checkout
CARGO_TARGET_DIR="$WORKSPACE_ROOT/target"
# Lane worktree
CARGO_TARGET_DIR="$WORKSPACE_ROOT/target/lanes/<lane>"
# Shared hub sccache, every lane
SCCACHE_DIR="/Volumes/NVME/erpx/target/sccache"
```

- Resolve absolute paths from the real workspace. Force Cargo and Dioxus output inside that checkout's root `target/` (hub or lane), and sccache output only at the shared hub path below.
- Use the machine's normal installed dependency cache and toolchain.
- Registered lane worktrees only under `/Volumes/NVME/erpx-lanes/<lane>` on branches `erpx-lane/<lane>` (lane registry: `writer`, `verify`, `ui`, `test`; at most 3 cargo-active lanes at once). Each lane has its own root target at `target/lanes/<lane>` inside its worktree; one writer per lane target. Shared sccache exactly at hub `/Volumes/NVME/erpx/target/sccache`, usable by all lanes via that exact registered path. Total `CARGO_BUILD_JOBS` across active lanes <=16, weighted to performance cores. Git and the Tier-4 deleter remain single serialized authorities. Worktrees/targets outside the NVMe volume or outside the registry remain forbidden. Batch related focused compile and test work into a single queued run per integration batch and lane.
- Legacy TypeScript/TSX is read-only specification: no new or edited TS/TSX ever; TS leaves only by proven Rust replacement or by removal after caller proof; report TS added/deleted separately for business runtime, tests, and tooling.
- Enable parallel compilation inside Cargo according to measured CPU and memory. Serialize Dioxus renderer builds that write the same output.
- Verify the live sccache server writes to the configured location and prevent accidental use of an external cache server.
- Measure cold build, warm build, cache hit rate, queue wait and disk size before and after the change.

Batch related focused compile and test work through `rust:batch` (`scripts/local/workspace_build.py --batch`). One batch holds its lane's workspace build lock for its whole run: every command in the batch runs sequentially under that lane lock, and later batches for that lane queue behind it; different lanes verify in parallel under their own locks. Pass one JSON list of argv vectors, forwarded as an argument:

```bash
bun run rust:batch -- '[["cargo","check","--workspace","--all-targets","--locked"],["cargo","test","-p","<crate>","--locked"]]'
```

or on stdin:

```bash
bun run rust:batch -- - <<'JSON'
[["cargo","check","--workspace","--all-targets","--locked"],["cargo","test","-p","<crate>","--locked"]]
JSON
```

Each vector must invoke `cargo` with `check`, `test`, `build` or `clippy`, and must carry `--locked`. Keep the grouped check and tests for one integration batch together in a single queued `rust:batch` run. Use the raw single-command form only for one ad-hoc command, separately from the grouped batch — for example `bun run rust:check`, which wraps `workspace_build.py -- cargo check ... --locked`; a raw run takes the same lane workspace lock for that one command.

Workers may write code, investigate and prepare tests in parallel while compile work queues per lane and lanes verify in parallel.

#### Zero Unnecessary Build and Cache Generation (PAR-03/PAR-04)

Owner mandate, permanent: **ZERO UNNECESSARY BUILD AND CACHE GENERATION**. Every Cargo verification build runs only under a dedicated Cargo verification lease through the existing per-lane central queue (`scripts/local/workspace_build.py` via `rust:batch`/`rust:check`), or it does not run; Dioxus builds route through the same per-lane queue, and Next build output counts against the budget table below. Extend the existing queue and cache-reporting tools; add no new framework, scheduler, daemon or dependency, and keep their consumer interfaces stable.

- **Lease admission.** The lease records purpose and acceptance before queueing. Central enforcement must validate profile, features, target, flags, toolchain and relevant environment, check free disk, compute the scope fingerprint (below) and refuse unauthorized target/cache/profile overrides outside the checkout's root `target/` (hub or registered lane), except the exact registered shared hub sccache path. Until a tool change is integrated and verified, no worker may claim an automatic check the tool does not perform; record the manual check in the receipt instead.
- **Forbidden generation.** No arbitrary builds, full-workspace builds for small tasks, unregistered per-worker targets or caches (registered lane targets and the shared hub sccache are the only exceptions), whole-source copies, `cargo clean`, redundant dependency downloads or large binaries. Full debug, incremental compilation and full-workspace scope are opt-in only, named with a reason in the lease purpose/acceptance; they are never the small-task default.
- **Reuse first.** Reuse valid immutable artifacts and results and healthy running services only on an exact fingerprint match: source including uncommitted changes, dependency and lockfile state, features, profile, target, toolchain, relevant environment and scope. Coalesce duplicate requests in one queued batch; never rebuild unchanged input.
- **Never skipped for budget or reuse.** Runtime, database, fresh security, authorization and data-integrity gates run for real on their change type. Reuse and budgets never weaken diagnostic assertions, overflow checks, security checks, required isolation, or the Runtime/DB and final-CI policy in section 8.2.
- **Mutable-test isolation.** Isolate mutable tests on their own leases; reuse immutable schema/fixtures where valid and avoid unnecessary seeding or re-creation.
- **Worker lifecycle.** Before building, record purpose, acceptance, fingerprint and free disk. After building, the owning worker bounds, recovers and cleans its disposable artifacts and preserves credentials, recovery material, evidence and WIP. On interruption, preserve WIP, receipt and evidence; do not delete locks or caches blindly. Resume only through the resume procedure in section 1: re-inspect lease/process owners, disk and fingerprint, then requeue under a fresh lease check, reusing a prior artifact only if its fingerprint still matches exactly.
- **Measurement.** Each batch receipt reports: requests, executed, deduped, reused, cache hits, disk growth, reclaimed temporary space, queue wait, rebuild frequency and build-variant key. Report cold/warm time, cache hit and disk size before and after any cache or profile change.

Trial budgets in GiB. Soft means signal, report stale candidates and schedule cleanup. Hard/critical restricts large new builds until an exclusive drain and an approved, path-allowlisted safe prune recheck free disk; deletion is never automatic and never concurrent with builds. No blanket `target` deletion and no global caches.

| Budget | Soft | Hard |
| --- | --- | --- |
| Rust root `target/` including sccache and all lanes | 450 | 550 |
| sccache (`SCCACHE_CACHE_SIZE=120G`) | — | 120 |
| Disposable scratch (marked only; unmarked coordination evidence is reported but not budget-capped) | 30 | 60 |
| Next build output | 5 | 10 |

SSD free-space floors: warning below 150 GiB, critical below 80 GiB, emergency below 40 GiB. At critical/emergency, restrict large new builds as above and report the blocker; security and integrity gates still run. Always keep at least 150 GiB free on the NVMe volume.

Profiles. Development: line-tables-only debug info, `incremental = false`. Test: `debug = 0`, `incremental = false`. Use the Compact-v1 central environment when suitable: `ERPX_CI_CARGO_PROFILE=compact-v1`, `CARGO_INCREMENTAL=0`, `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0`. Pin `SCCACHE_DIR="/Volumes/NVME/erpx/target/sccache"` (exact hub path, shared by all lanes) and `SCCACHE_CACHE_SIZE=120G`. A profile or manifest change is a serialized root-manifest grant measured before and after (section 2.5, first list); this policy changes no manifest by itself.

Scope verification. Build scope follows change blast radius, not habit:

| Scope | Verification |
| --- | --- |
| Docs or static-only change | Diff and caller/static checks only; no Cargo lease, no build |
| One crate or feature | Focused `cargo check`/`cargo test` for changed crates plus affected callers, in one queued batch |
| Shared contract, profile or build tooling | Focused checks plus every affected consumer; full workspace only with a lease-named reason |
| Real Dioxus UI change | Focused build/check plus browser interaction (section 8.1) |
| Runtime, database, auth, security or integrity-affecting change | The actual gate on a disposable lease; never skipped, never replaced by artifact reuse |
| Release or final candidate | Section 8.2 final-CI policy only |

<a id="architecture-gate"></a>

### 2.6 Architecture Gate

**Every item must pass before Plan 2 starts.**

- [ ] Every workspace member audited, including modules, products, platform and launcher
- [ ] Independent review accepts both Finance and Commercial pilots across backend and Dioxus, including comparable measurements and limitations. The rollout applies only proven improvements and accounts for every owner
- [ ] Every backend and product UI has clear feature and use-case boundaries with matching business names in tests, feature-local screens and ports, and a maintained guide for each module owner
- [ ] An unfamiliar contributor can find a workflow, its public entry point and tests by business name. An AI worker can complete a scoped change with explicit dependencies and exclusive feature paths
- [ ] Domain, application ports, commands, queries and adapters obey inward dependency rules inside each feature. Cross-owner callers use only approved public contracts
- [ ] Shared code has a real owner and demonstrated consumers. No misplaced cross-owner business logic, duplicated domain rules, unnecessary layers, unused abstractions or unjustified crates remain
- [ ] Shared Platform and Composition hold no multi-workflow business implementation gathered into central files
- [ ] Registration and shared contracts have clear owners
- [ ] The PAR-01 naming inventory covers manifests, imports, build, Dioxus, dev and runtime wiring, CI, tests, fixtures, checks, docs, deploy and external consumers, with old-to-new, owner, compatibility and alias retirement recorded; no rename broke a preserved contract
- [ ] Every workflow has a verifiable file boundary and dependency boundary
- [ ] Human and AI parallel work is demonstrated through disjoint edits to multiple features within a module, within a product and across products
- [ ] No overlapping file writes and no build target created outside the project
- [ ] Focused compile, tests, affected callers, architecture, catalogue, structure and documentation checks pass
- [ ] Relocation causes no regression in behavior, permissions, contracts, data, SQL statements and positional bindings, transaction boundaries or retry outcomes. Browser checks cover actual UI changes
- [ ] Independent review passes for every changed part
- [ ] Integration and GitHub evidence is traceable to a verified SHA

Genuinely generated output or shared infrastructure must name its reason and owner. An exception never covers a business-workflow collision point.

<a id="postgres-runtime-efficiency"></a>

### 2.7 PostgreSQL runtime efficiency (continuing)

Permanent continuing requirement in Plan 1 architecture, owned by platform. It adds no Architecture Gate item, Plan 2 task, service, contract, transaction-boundary or permission change; sections 2.6, 3.3 and 8.1 are unchanged. Consumers are the owning module server lanes under existing PAR-05, PAR-07 and PAR-11. Each owning lane records its pool bounds, lifetime and idle settings, JIT setting per connection class, retry and lease policy, and measurement evidence in its module README (`modules/<owner>/README.md`) and in the per-change receipt and linked issue evidence; this section creates no new record system, table or service.

- **Bounded measured pools.** Every pool is bounded per Holding and in aggregate globally, derived from measurement (load, latency, saturation, memory), reviewed when workload or topology changes. No unbounded or habit-sized pool; a new pool needs measured need and a named owner.
- **Minimal idle overhead.** Inactive Holdings release idle connections, or keep them only where measurement proves keeping them is cheaper than reconnecting, with lifetime and idle-timeout settings recorded per profile.
- **Eligible fair work, retries and outbox.** Deferred work runs only when eligible under its owning use case. Scheduling is fair across Holdings and owners. Retries are bounded, documented per use case, and idempotent; an expired lease makes work eligible again without duplicating its effect. Where a use case already uses queue or transactional-outbox tables, its owning lane is recorded with that use; this section assumes no new table. Cross-owner effects keep the existing transactional-outbox rule: no remote wait inside a transaction, and reconcile an uncertain outcome before any resend.
- **No unnecessary services.** This adds no service beyond the four-service policy. Self-hosting on the existing PostgreSQL instance(s), existing queue/outbox tables where present, and central tooling is preferred. A new service requires measured evidence the existing path cannot meet a bound below, Lead authorization, and a retirement condition.
- **Development idle bound (provisional, non-gating).** Scope is the PostgreSQL cgroup working set serving the four development Holdings (h001–h004) together; private and cache are reported separately alongside working set. Idle means no foreground or test traffic with healthy Jobs. CPU is the mean over 5 minutes. Provisional ceiling: working set at most 1.5 GiB (0.8–1.5 GiB range; values below 0.8 GiB are fine, not a floor) and CPU mean below 5% of one core. Development only and non-gating until a recorded measured baseline replaces it; exceedance is remedied or carries a recorded owned exception. No production bound is set here; production baselines must be measured and recorded separately before any production bound applies.
- **Future measured thresholds.** This section sets no numeric latency or throughput floor yet. Before any tuning change (pool, JIT, lifetime/idle, resource profile) is accepted, the owning lane records a representative workload (named use case(s), data scale, concurrency, duration), its pre-change baseline, and explicit regression thresholds for latency, throughput, CPU/memory/connections, retries, duplicates and loss. Authorization and Holding isolation are proved on the actual connection path. A tuning claim without those recorded thresholds is unproven; a measured regression is remedied in the same change.
- **Representative isolated comparisons and JIT.** Measure one variable at a time where attribution matters, before and after, on an isolated instance; an unattributable comparison proves nothing. Record JIT per connection class by its owner: pooled bounded OLTP connections versus explicitly analytical sessions. The Migration-first history records `jit=off` for new bounded OLTP connections on `codex/rust-backend-migration` (production plan, PR #2 / `73618ad`); that branch record sets no Foundation default, and no Foundation class inherits an on/off assumption. Analytical JIT is enabled only where an isolated comparison shows benefit.
- **Docker engine memory (development only).** The fixed 3–4 GiB Colima allocation assessment is obsolete. OrbStack is the current operator Mac standard under the [four-service policy](#four-service-policy): the switch is owner-authorized with no prerequisite tests, benchmarks or rehearsals and no measured improvement claimed; use explicit `docker --context orbstack` only, never start or prune the retained-offline former `colima-erpx-foundation` VM for daily work (exact-name ERPX handling on that context only as part of an authorized rollback after reinstall), and treat the dynamic-allocation measurement protocol there as optional later evidence, not a gate.
- **Measurement record.** Every runtime change records pool bounds, lifetime/idle settings, JIT per class, resource profile, idle and loaded CPU/memory (with private and cache separately for the development bound), queue/retry/lease/outbox behaviour, thresholds and before/after evidence in the module README and change receipt. Unmeasured tuning is not merged.

<a id="delivery-sequence-and-required-evidence"></a>

## 3. Plan 2 — Complete Next.js to Rust/Dioxus Migration

Plan 2 starts immediately after the Architecture Gate passes across the whole system.

### 3.1 Migration sequence

| Wave | Work |
| --- | --- |
| M01 | Audit every Legacy surface: routes, handlers, jobs, permissions and callers |
| M02 | Shared runtime, authentication, authorization, Accounts, Shell and product discovery |
| M03 | Workflow Engine, AI Builder, Inbox, Files and shared capabilities that are dependencies |
| M04 | Migrate each product's workflows in parallel along the dependency graph |
| M05 | Separate product services, database ownership and cross-product orchestration — the only place actual product binaries split (`erpx-<product>`, `erpx_finance`, `erpx/<product>`), under the preserved contracts and aliases in section 2 |
| M06 | Data migration, reconciliation, cutover and rollback |
| M07 | Remove Next.js, React and the TypeScript business runtime |
| M08 | Full verification, Web/macOS parity and final CI |

Waves set the main dependencies. Within Plan 2, products whose prerequisites are met proceed in parallel.

### 3.2 Delivery unit: the vertical workflow

Use the vertical workflow as the delivery unit:

```text
Legacy Business Behavior
          │
          ▼
Rust Domain + Commands + Queries
          │
          ▼
Persistence + Transactions
          │
          ▼
Authenticated Axum Endpoint
          │
          ▼
Typed Client + Caller Wiring
          │
          ▼
Connected Dioxus UI
          │
          ▼
Focused Verification
          │
          ▼
Independent Review
          │
          ▼
Cutover + Legacy Retirement
```

A workflow counts only when domain rules, commands/queries, persistence, an authenticated service endpoint, connected Dioxus UI, focused verification, independent review and safe cutover (legacy removal or an explicit retained-legacy retirement condition) are integrated. Scaffolds, unconnected pages, routes or clients earn no credit.

Existing workflow issues are used first; split subtasks only for what is still missing. Examples already on GitHub:

- [Finance Journals #199](https://github.com/erpx-os/erpx-core/issues/199)
- [Finance Payables #200](https://github.com/erpx-os/erpx-core/issues/200)
- [Finance Payments #202](https://github.com/erpx-os/erpx-core/issues/202)
- [Finance Receivables & Aging #203](https://github.com/erpx-os/erpx-core/issues/203)
- [Projects Attachments #184](https://github.com/erpx-os/erpx-core/issues/184)
- [Maintenance Downtime #178](https://github.com/erpx-os/erpx-core/issues/178)
- [PMS Guest Accounts #309](https://github.com/erpx-os/erpx-core/issues/309)

### 3.3 Database separation

```text
Finance Service ───── Finance DB
Sales Service ─────── Sales DB
Inventory Service ─── Inventory-owned Store
People Service ────── People DB
PMS Service ───────── PMS DB
POS Service ───────── POS DB
```

The diagram shows logical ownership. The approved product boundary decides which module belongs to which product database.

- Separate ownership before moving real data, and keep a single authoritative writer in each phase.
- Use versioned contracts and a transactional outbox for cross-product work.
- Verify row counts, money totals, stock balances, relationships and permissions.
- Rehearse recovery, duplicate events, timeouts and uncertain outcomes.
- Preserve the correctness of transactions that currently span owners in one database transaction until a replacement mechanism is proven.
- After cutover, never write directly across product databases.

### 3.4 Next.js removal

<a id="nextjs-exit-and-progress-reporting"></a>

Removal proceeds under [P05-EXIT-NEXT #88](https://github.com/erpx-os/erpx-core/issues/88):

1. `P05-EXIT-NEXT-MAP` — verify the mapping of every Legacy surface to its replacement or approved retirement.
2. `P05-EXIT-NEXT-RUNTIME` — remove replaced routes and runtimes.
3. `P05-EXIT-NEXT-DEPS` — remove business dependencies with no remaining caller.
4. `P05-EXIT-NEXT-BUILD` — remove build and deployment requirements.
5. `P05-EXIT-NEXT-VERIFY` — verify clean installation and real use.

Remove each Legacy part as soon as it passes its criterion. Anything retained must name its remaining callers, reason, removal condition and owning issue. TypeScript tooling may remain where still needed; no TypeScript business runtime may remain at project exit. Retirement signoff is required before deleting each corresponding Legacy capability, and permissions, links, data integrity and standalone/Shell operation are verified before deletion.

## 4. AI-First Application Builder

The system has two levels with separate permissions:

| Level | User | Capability |
| --- | --- | --- |
| Development AI | Codex and Muse workers | Develop and improve source code under assigned work |
| Product AI | ERPX users | Build extra pages, dashboards and notification rules within granted permissions |

### 4.1 Architecture

```text
User Prompt
     │
     ▼
AI Gateway
├── ERPX AI
├── BYOK
└── Local AI
     │
     ▼
Authorized Capability Catalogue
     │
     ▼
Versioned Workspace Draft
     │
     ├── Component Validation
     ├── Data Binding Validation
     ├── Permission Validation
     └── Action Validation
     │
     ▼
Preview + Impact Assessment
     │
     ▼
Human Approval
     │
     ▼
Published Immutable Revision
     │
     ├── Dioxus Workspace Renderer
     └── Workflow Graph Engine
                │
                ├── ERPX Inbox
                └── Approved Email Delivery
```

Build on the existing system:

| Location | Role |
| --- | --- |
| `modules/agent/server/` | Workspace definitions, AI drafts, validation and governance |
| `modules/ai-platform/server/` | Assigned AI infrastructure capabilities |
| `modules/workflow/server/` | Graph execution, conditions, approvals and recovery |
| `modules/collaboration/server/` | Inbox and notification ownership |
| `platform/contracts/` | Versioned workspace contracts |
| `platform/ui/` | Approved components and the Dioxus renderer |
| `platform/composition/` | Assembly of providers, bindings and published actions |

Extend the existing `WorkspaceDocument`, `PageDocument`, component registry, workspace revisions and graph action catalogue. Never build a duplicate Builder.

### 4.2 Example use

A user asks the AI to create a page showing invoices overdue by more than 7 days and to notify the finance manager through Inbox and email every morning. The system then:

1. Checks which Finance data the user may access.
2. Selects a query Finance has published for use.
3. Builds an extra page from Table, Filter and Summary components.
4. Builds the overdue condition from approved data.
5. Builds a schedule rule the system supports.
6. Selects approved Inbox and Email actions.
7. Shows a preview with synthetic data.
8. Assesses impact and routes it to an authorized approver.
9. Publishes the revision and activates it within the approved scope.
10. Records audit evidence and supports rollback.

### 4.3 Safety scope

| Capability | Product AI |
| --- | --- |
| Create extra pages | Yes |
| Arrange layout | Yes |
| Create dashboards | Yes |
| Use approved queries | Yes |
| Set notification conditions | Yes |
| Send Inbox and email through approved actions | Yes |
| Edit Core UI | No |
| Create or edit SQL schema | No |
| Execute arbitrary SQL | No |
| Execute arbitrary Rust/JavaScript | No |
| Grant permissions to itself | No |
| Call external APIs freely | No |
| Read cross-Holding data without permission | No |
| Publish bypassing approval | No |

Product AI creates versioned declarative configuration stored through approved persistence. A user's page or rule needs no migration and no Core source change.

Additional requirements:

- Send only authorized schema and synthetic examples to the model.
- Recheck permission on the server at preview, publish, execute and rollback.
- Recheck each recipient's permission before sending a message.
- Limit email recipients by the approved directory and policy.
- Use a delivery key per rule, event, recipient and channel to prevent duplicate sending; on an ambiguous provider outcome, reconcile before any resend.
- Test email only through a sandbox or fake provider during development.

Continue the existing GitHub work directly:

- [BUILD-17 — Safe AI Drafts #164](https://github.com/erpx-os/erpx-core/issues/164)
- [BUILD-18 — Revision Impact #165](https://github.com/erpx-os/erpx-core/issues/165)
- [BUILD-19 — Publish and Rollback #166](https://github.com/erpx-os/erpx-core/issues/166)
- [BUILD-21 — End-to-End Workflow #168](https://github.com/erpx-os/erpx-core/issues/168)

Add issues for the AI-generated overdue-invoice dashboard, scheduled notifications, authorized recipients and delivery reconciliation, linked to the existing BUILD and GRAPH work. Plan 1 limits AI extensions to authorized public feature contracts. The AI Builder runs in Plan 2 under the safety and verification rules below.

<a id="adaptive-parallelism"></a>
<a id="adaptive-native-parallelism"></a>
<a id="execution-loop"></a>

## 5. Lead and Muse Worker Architecture

### 5.1 Control model

```text
                 Project Owner
                       │
                       ▼
                One Active Lead
              ┌────────┴────────┐
              │                 │
          Codex Lead       Muse Ember 1.1
           (Default)       (Owner Handoff)
              └────────┬────────┘
                       │
              Private Work Scheduler
                       │
       ┌───────────────┼────────────────┐
       ▼               ▼                ▼
    Backend           Dioxus          Platform
    Workers           Workers          Workers
       │               │                │
       └───────────────┼────────────────┘
                       ▼
              Independent Review
                       ▼
               Integration Queue
                       ▼
             Cargo Verification Queue
                       ▼
                Git / GitHub Queue
```

- Codex is the default Lead. Muse Ember 1.1 may take the Lead only on owner handoff. There is exactly one active Lead at a time.
- The Lead allocates work, checks evidence and authorizes integration. The Lead performs no assigned implementation, test, build, documentation, migration, UI, Git or GitHub execution personally; whichever party holds the Lead coordinates only.
- All executable work uses direct local Muse workers. Workers never spawn nested workers. No competing Leads, additional supervisors or new unregistered worktrees (registered lanes under `/Volumes/NVME/erpx-lanes/` are the exception; the `--worktree off` worker-dispatch flag is a separate mechanism, unchanged).
- Workers receive assigned scope privately and never read or change the board; only the Lead reads Project #1 and milestones, and only an authorized serialized worker changes project fields after remote-SHA verification, with the Lead confirming the read-back.

Standard worker command:

```bash
muse exec \
  --model muse-ember-1.1 \
  --reasoning-effort max \
  --workspace "$WORKSPACE_ROOT" \
  --worktree off \
  --prompt-file "$TASK_PROMPT" \
  --json
```

Execution loop: read the live board, dispatch by exclusive grant, collect the short receipt, route returned work to an independent reviewer, run focused verification, obtain Lead authorization, then commit and push through the serialized Git queue (section 8). Never weaken tests, remove coverage, replace runtime proof with mocks or hide warnings to clear a gate. Repeat until the exit conditions in section 8.4 are satisfied; a completed worker, a passing local suite or a progress report never establishes completion.

### 5.2 Worker allocation

Maximum **64 active workers**, excluding the Lead. Example allocation when enough independent work exists:

| Group | Plan 1 | Plan 2 |
| --- | ---: | ---: |
| Rust Backend | 23 | 28 |
| Dioxus UI | 20 | 20 |
| Platform / Composition | 8 | 3 |
| AI Builder / Workflow | 4 | 5 |
| Independent Review | 4 | 4 |
| Integration | 2 | 1 |
| Verification | 2 | 2 |
| Git / GitHub | 1 | 1 |
| **Total** | **64** | **64** |

Adjust the split by dependency, file ownership, memory, CPU, disk and provider capacity, keeping the main delivery work at about 85–90% whenever ready work exists. Refill a vacated slot immediately when suitable work exists. Maintain a Ready Queue of at least 32 assignments whenever feasible, plus Active and Integration queues. Never manufacture artificial work to reach the number. Operate below 64 only when no meaningful assignment exists, prerequisites are unavailable, ownership prevents safe concurrent work, the runtime or provider refuses workers, measured resource pressure makes concurrency unsafe, or the owner pauses; before reducing, exhaust review, mapping, test preparation, caller analysis, verification, integration and blocker investigation. Restrict new writers before reducing review and investigation capacity.

Manage dirty paths (`git status --porcelain -uall`) against a 0–20 target: at 21–40 increase review, integration and commit throughput; at 41–60 redirect workers toward existing changes; at 61–99 freeze new feature writers and prioritize integration; at 100 or more run emergency cleanup on existing WIP. PAR-13 is that emergency cleanup for conflicting active goals.

Preserved stall diagnostic: the clock starts at the last integrated, independently reviewed Plan 1 workflow (or Plan 2 vertical workflow after the gate) and resets only on the next such unit. At 30 minutes without one, diagnose the bottleneck (Integration/review backlog, build contention, lease wait, Git-lane age, evidence gap or external prerequisite) with an owner and next check per bottleneck. At 60 minutes, confine new starts to the closest 3 units and drain Integration/Git. The diagnostic never weakens gates and never reduces meaningful concurrency below 64 solely because board Done is unchanged.

### 5.3 Collision prevention

Build the coordination tooling in `scripts/local/` and keep transient state in `.scratch/dev/coordination/`. Each assignment records:

```text
Task ID
GitHub Issue
Product
Business Owner
Workflow (feature and use case)
Base SHA
Worker ID (local private only)
Allowed Write Paths
Read-only Dependencies
Required Contracts
Resource Leases
Acceptance Criteria
Verification Commands
Independent Reviewer
```

Check write-path overlap before dispatch at both file and directory level, including shared resources such as Cargo, PostgreSQL fixtures and browser sessions. One writer per file, one owner per mutable resource; use one Cargo writer per shared target and one migration at a time. A single worker may hold an exclusive serialized grant for named shared paths. Refactor shared semantics in place rather than duplicating them, and test every affected caller on conflict.

Each worker returns a short receipt naming changed paths, tested SHA, checks run, risks, retained callers and blockers. Actual integrated code, not advice or patches alone, is the deliverable. Private worker data stays on this machine; GitHub holds only progress and reviewed evidence. Keep private leases in ignored scratch storage; keep no separate progress registry.

### 5.4 Lead handoff

When Codex and Muse hand the Lead role over:

1. The outgoing Lead stops issuing new work.
2. Inventory active workers and ownership.
3. Drain writing work or hand over each scope explicitly.
4. Verify Git SHA, WIP, resource leases and the latest GitHub state.
5. Release the Lead role.
6. The incoming Lead accepts the role and verifies state before dispatching.

[AGENTS.md](AGENTS.md) now permits this owner-directed handoff: there is exactly one Active Lead at a time, Codex is the default Active Lead, and Muse Ember 1.1 takes the lead only on owner handoff.

<a id="github-community-synchronization-permanent-every-round"></a>
## 6. GitHub Project, Issues and Milestones

Use the [ERPX Community Roadmap — Project #1](https://github.com/orgs/erpx-os/projects/1) as the sole live source for task status, ownership, priorities and progress. It supersedes older queue and handoff instructions. The repository stores implementation, contracts and evidence. Treat `queue.json`, `community.csv`, mapping snapshots and generated progress as historical only; never sync their state back to GitHub.

This file contains no board snapshot. Refresh Project #1 and milestone status before starting, before every dispatch round and after each accepted change; the live read governs every count. Keep each denominator independent: Foundation 141 stable-ID cards, ARCH 34 issues (GitHub milestone #12, outside the 141), GRAPH 24 and BUILD 21, plus the separate PAR denominator in section 6.1. Exclude the 29 linked roadmap summary issues from task counts. Never infer membership from a title, item type, view filter or issue state, and never reopen a valid Done task to match a stale count.

Only the Lead reads Project #1 and milestones. The Lead reserves each scope privately before dispatch; private locks and temporary worker IDs stay out of public fields. One serialized GitHub worker changes project fields, through the serialized queue after remote-SHA verification, and the Lead confirms the recorded result by read-back. Update a card directly on GitHub or with `python3 scripts/community/board.py <TASK_ID> --expect "In Progress" --set-status "In Review"`, then re-read; on conflict, refresh before retrying. Keep implementation, verification and release readiness separate; a waiver is not acceptance. Never delete issues or milestones automatically, close a summary or milestone until all its mapped tasks and required gates pass, or publish secrets, private hosts, customer data, PII, raw logs or transcripts. If a read is incomplete, stale or ambiguous, preserve the last verified facts, resolve the mismatch and retry; do not fabricate cards or change a denominator.

### Count and dispatch the full 141

The Foundation denominator is the fixed set of 141 stable IDs below; GitHub supplies every status. This read-only query enumerates the exact outstanding lanes in a fresh session and adds no scope beyond the board card and its acceptance criteria:

```sh
PYTHONDONTWRITEBYTECODE=1 python3 - <<'PY'
import sys
from collections import Counter, defaultdict

sys.path.insert(0, "scripts/community")
from board import read_board

groups = {
    "M00": "CANDIDATE CHECK HANDOFF MERGE REFS VERIFY",
    "P00": "BASE MAP RECOVERY WIP",
    "P01": "BRANCH INDEX OPEN OWN QUEUE WORDS",
    "P02": "AI APP AUTH DATA OPS TEST TX UI",
    "P03": "CAT CUT DEV QUALITY RENDER",
    "P04": "LOCAL LOGIN READY SHELL",
    "P05-EXIT-NEXT": "BUILD DEPS MAP RUNTIME VERIFY",
    "P06": "EXIT LINK OFF RETRY REVOKE",
    "P07": "BILL ENT MENU REVIEW",
    "P08": "MATRIX NOTES RELEASE UPGRADE",
}
families = (
    "APPS ASSETS CRM CUSTOMER FINANCE IT LEARN LEGAL MANUFACTURING "
    "PEOPLE PMS POS PROJECTS RECRUIT SALES SERVICE SUPPLY SUPPORT"
).split()
expected = {f"{group}-{part}" for group, parts in groups.items() for part in parts.split()}
expected.update(f"P05-{family}-{step:02d}" for family in families for step in range(1, 6))
if len(expected) != 141:
    raise SystemExit("Invalid Foundation task membership")
rows = read_board()
by_id = defaultdict(list)
for row in rows:
    key = row.get("stable Task ID")
    if key in expected:
        by_id[key].append(row)
invalid = sorted(key for key in expected if len(by_id[key]) != 1 or not by_id[key][0].get("status"))
if invalid:
    raise SystemExit(f"Reconcile missing, duplicate or unclassified cards: {invalid}")
states = {key: by_id[key][0]["status"] for key in expected}
counts = Counter(states.values())
done = counts["Done"]
print(f"Done {done}/141 ({100 * done / 141:.2f}%) | remaining {141 - done} | excluded {len(rows) - 141}")
print(dict(sorted(counts.items())))
for key, status in sorted(states.items()):
    if status != "Done":
        print(key, status, sep="\t")
PY
```

Disposition by live status: **In Progress** — reconcile current owners, latest commits and dirty work, then continue or hand off a confirmed inactive grant. **In Review and Verification** — match evidence to the integrated revision, check missing criteria independently and return concrete failures for repair without rerunning unchanged proof by default. **Blocked** — assign a specific unblock action, dependency and next check; release the physical slot for other work while an external dependency is pending. **Backlog** — begin every safe independent step now. **Done** — retain existing evidence; reopen the same ID only for a proven regression or invalid evidence, lowering the reported count.

<a id="par-criteria"></a>

### 6.1 Plan 1 milestone: Parallel Architecture & Agent Readiness

Update these existing acceptance criteria in place. Preserve prior evidence and valid completed work. The [delivery order](#feature-rollout) governs all new assignments.

| Stable ID | Acceptance focus |
| --- | --- |
| PAR-01 | Map owners, features, use cases, dependencies, callers, transaction boundaries and collision hotspots from actual code and WIP, including the naming inventory in [ERPX Naming Convention and Unified CLI Architecture](#feature-first) |
| PAR-02 | Apply single-lead handoff and exclusive worker ownership to features, use cases and shared resources |
| PAR-03 | Enforce and measure workspace-local build caches under **Zero Unnecessary Build and Cache Generation** (section 2.5): leased central-queue admission, exact-fingerprint reuse, trial GiB budgets and SSD floors, no per-worker/external caches; preserving workspace, cache and lock resolution under package and binary names; one canonical synthetic PostgreSQL seed source shared only by new Development provisioning and isolated disposable test clones, materialized as a persisted immutable migrated+seeded baseline per compatible track/profile and reused only on an exact fingerprint match (rebuild only relevant drift or integrity failure); never access, copy or use live Dev as a template or test target, never overwrite or reseed existing Dev, and never copy real data or secrets or share mutable state; this sets acceptance criteria only and claims no runtime adoption |
| PAR-04 | Serialize focused Cargo verification batches per lane target (one queued run per lane target, one Cargo writer per lane) under **Zero Unnecessary Build and Cache Generation** (section 2.5): one dedicated verification lease per batch with recorded purpose/acceptance, coalesced duplicates and full build metrics in receipts; target `erpx` commands (`--help`, `--version`, read-only `status` and `doctor`) run through existing public interfaces with no duplicate supervisor or placeholders; disposable database lanes clone only from that immutable baseline on their own leases, preserving raw migration tests, Holding permission isolation and real commit/retry checks, and clean up only verified owned disposable clones; each batch receipt records baseline fingerprint, equivalence, isolation, reuse, timing, rebuild reason and recovery outcome, with no runtime adoption claimed |
| PAR-05 | **Backend Vertical Slice Decomposition** — Group backend responsibilities by business feature with inward dependencies and preserved transactions, using short internal business names and `erpx-<owner>` packages |
| PAR-06 | **Dioxus Feature and Use Case Decomposition** — Group Dioxus screens, state and interactions by matching business feature, with the same short use-case names as the backend |
| PAR-07 | **Feature-owned Ports and Adapters** — Keep capability-specific ports and adapters with the owning feature and verify callers; explicit namespaces only at real external boundaries |
| PAR-08 | **Shared UI and Component Ownership** — Separate shared UI by component and responsibility, keeping business UI with its owner |
| PAR-09 | **Composition and Registration Boundaries** — Partition Composition, Launcher routing and registration by product and feature; one user-facing `erpx` CLI, desktop display name always ERPX, and `erpx-launcher` internal only if separate |
| PAR-10 | **Generated SQL and Registry Partition** — Partition generated SQL and registries by feature and prove statement and positional-binding equivalence |
| PAR-11 | **Logical Architecture Validation** — Check feature boundaries, dependency direction, ownership and conflicting edits across transition layouts, including package, library-alias and executable naming |
| PAR-12 | **AI Capability Boundaries** — Limit AI extensions to authorized public feature contracts |
| PAR-13 | Safely retire superseded instructions, paths and obsolete caches after caller and recovery checks, retiring old names and aliases only under their recorded condition |
| PAR-14 | **Parallel Development Validation** — Compare both pilots and demonstrate parallel human and AI development within modules, within products and across products |
| PAR-15 | **Full Architecture Certification** — Certify the full Architecture Gate across all workspace members with independent evidence, including the naming inventory and preserved `erpx-server` and legacy-binary contracts |

Split child issues by owner and product only where real work exists, using IDs such as `PAR-05-FINANCE` and `PAR-06-PEOPLE`. Check existing issues before creating any, prevent duplicates, and use GitHub parent/dependency relationships. Keep the PAR denominator separate from Foundation, ARCH, GRAPH and BUILD.

### 6.2 Plan 2 milestones

Plan 2 uses the existing milestones: P04 Shell readiness; P05 Product delivery; P07 AI extensions and licensing; ARCH — Independent products, shared Rust and workflow cutover; Generic Graph Workflow Engine; AI Application & Workspace Builder; and P08 Release readiness. Create an issue only for a workflow or acceptance criterion that still has no owner.

### 6.3 Progress reporting

The Lead reports to the owner in Thai every 15 minutes, separately on: Architecture readiness; Rust Backend implementation; Dioxus UI implementation; AI Builder and Workflow Engine; Verification; Release readiness; Migration; TypeScript/Next.js retirement; Active Workers, Ready Queue, Integration Queue and dirty paths; and GitHub Board Done with the verified SHA. Board Done comes only from Project #1 read-backs in its own dimension and never drives allocation. Never present commit counts, worker counts or created files as workflow success, and surface the oldest blocker with its next unblock action. A report is never a stopping point.

## 7. Cleanup and preservation

### 7.1 Governing documents

| File | Role after cleanup |
| --- | --- |
| `GOAL.md` | Master Goal 5.1, architecture, agent execution and exit criteria |
| `AGENTS.md` | Working rules and permissions |
| `docs/production-plan.md` | Delivery sequence and acceptance gates |
| `CONTEXT.md` | Business vocabulary |
| `CONTEXT-MAP.md` | Relationships and ownership |
| `docs/adr/` | Architecture decisions |
| GitHub Project #1 | Live status and work sequencing |

Repository and GitHub documents use English; owner reports use Thai.

### 7.2 Retire superseded plans

- Master Goal 5.1 updates 5.0 in place. Keep prior integrations and migration progress. Never keep multiple active GOAL versions.
- Remove instructions that conflict with Master Goal 5.1 from active documentation.
- Fold still-valid handoff content into the single resume procedure above.
- Retired: `plans/central-core-rust-wave.md` removed from the active path after reference and Git status checks; recoverable at `4c841be58fc37b30f7b079572606f13c1fd75969`. Remove other expired plans from the active path.
- Move any still-valid condition from `p04-ready-plan.md` into the governing plan and its issue before retiring that document.
- Retire the spent community conversion plan from active instructions.
- Preserve immutable evidence, checksum-protected files, ADR history and migration-branch data that must stay separate.
- Verify and repair every link before deleting any document.

These removals are sequenced PAR-13 follow-up work under exclusive grants and Lead authorization; rewriting this file does not itself delete another path.

### 7.3 One-time build-cache reset

Preserve evidence of the original one-time decision. Updating the architecture does not authorize another reset. If the original reset is still outstanding, verify that fact and follow the existing serialized procedure once.

1. Inspect processes, working directories, Git WIP and resource leases.
2. Stop only ERPX build workers using the cache.
3. Separate still-needed binaries, credential evidence and unintegrated work.
4. Produce a dry-run deletion list with sizes and canonical paths.
5. Clear the old root build target (approximately 215 GB at decision time) and any old cache with proven ERPX ownership.
6. Clear stale isolated build caches inside the project.
7. Clear only the cache portion of `.scratch/dev/`.
8. Configure the new root target and sccache (section 2.5).
9. Verify cold build and warm build.
10. Verify development services are working again to specification.

**Never delete every directory named `target` by blanket search:** the project contains real Next.js business routes named `target`. Never delete databases, credentials, `.env` files, pending work, the machine's dependency cache, or another project's cache.

**Additional special reset (owner-authorized, this round only).** The owner authorized one additional special reset under PAR-03 (#358), overriding the one-time limit above for this round only; the historical one-time limit and its procedure remain in force as written. Any future reset defaults to dry-run first (sized, canonical-path list, lease/process/WIP inspection) and proceeds only under a separate serialized grant. This policy text authorizes no deletion, automation, build or service change by itself, and grants no automatic or concurrent prune: section 2.5 budgets, exclusive drain and recheck govern every prune.

## 8. Verification and Definition of Done

### 8.1 Every integration batch

- Focused `cargo check` and `cargo test` for changed crates with `--locked`, consolidated into one queued run per lane target with one Cargo writer per lane and no duplicate unchanged rebuilds; independent disposable-database lanes run in parallel on separate leases where safe.
- Affected-caller checks for every changed contract or shared path.
- Architecture, catalogue, documentation and `bun run structure:check` checks.
- Contract compatibility and authorization checks, including permission failures and approved public feature interfaces.
- Database migration safety and transaction integrity, including preserved transaction boundaries, duplicate commands, retries, rollback and uncertain outcomes. For SQL changes prove statement and positional-binding equivalence.
- Browser interaction for any UI actually changed, through the user's existing authenticated session when available; never bypass authentication, and report explicitly if login prevents verification.
- Independent review and a verified remote SHA before acceptance.

Run these focused checks now. Security and data-integrity gates are never deferred and never waived.

<a id="parallel-work-and-final-ci-policy"></a>
### 8.2 Parallel work and final CI policy

- **Deferred register (explicit).** Defer exhaustive browser-workflow verification, platform parity, broad regression/E2E/TypeScript-parity suites, comprehensive database sweeps, readiness/release proof and final CI to stable architecture at late P08, unless cutover safety, security or data integrity requires earlier proof. Record every deferred item with a stable ID, owner, checks, reason, stage, risk and next action, plus scope/dimension and prerequisite. A deferred, waived or unverified item is never Done and never counts as passed.
- **During implementation.** An authorized dispatched worker commits reviewed, approved paths only, with `[skip ci]` in the commit message, through the serialized Git queue; pushes `codex/erpx-dioxus-foundation` while holding the single Git lock; and compares `git rev-parse HEAD` with `git ls-remote origin refs/heads/codex/erpx-dioxus-foundation`. Keep the Git lane continuously fed and track Integration-to-remote-SHA age in the 15-minute report. Never force-push, stage broadly, reset destructively or commit unreviewed shared changes; on rejection, preserve local work and reconcile safely through a dispatched worker.
- **Final CI entry.** Requires all planned implementation through P08, including product migration and Next.js retirement, integrated locally, with only final validation, fixes and sign-off remaining, all writers returned and an exact candidate SHA identified. No percentage, phase or worker result triggers CI.
- **Final CI.** Run the full local CI equivalent once on that candidate, including workspace, architecture, catalogue, documentation, structure, application and platform checks; fix failures locally and revalidate affected checks. Push one fresh clean candidate without any skip marker through the serialized queue, confirm the open Foundation PR runs CI for that head, and avoid duplicate dispatches. A skipped or missing check is pending. Record remote results separately from local evidence; never dispatch production acceptance to obtain a CI result.

Evidence tiers preserved: Tier 1 requires committed implementation, independent review, focused green checks and security evidence recorded on the board card. Tier 2 requires every applicable acceptance gate, including live product data, Shell parity and deferred P08 checks; only then may a card be marked Done, confirmed by Lead read-back on a verified SHA. Do not require unrelated tasks to wait for P08.

### 8.3 AI Builder verification

- A notification page is built successfully from a prompt.
- Preview sends no real data to the model.
- SQL, executable payloads and Core modification are rejected.
- Cross-Holding data and unpermitted fields are rejected.
- A changed binding or action requires fresh approval.
- Permission withdrawal after Publish takes effect.
- Inbox and email never send duplicates.
- A provider timeout causes no resend without reconciling the original outcome.
- Rollback restores the prior revision without wrongly reversing business effects that already occurred.

Integration flow for every change:

```text
Implementation
      ↓
Independent Review
      ↓
Focused Verification
      ↓
Lead Authorization
      ↓
Serialized Git Commit [skip ci]
      ↓
Push + Remote SHA Verification
      ↓
GitHub Update + Read-back
```

Interactive UI issues require a reviewed, sanitized GIF from an actual functional click-through using synthetic fixtures, attached to the GitHub issue at closure with owner approval before publishing, linked to the commit and focused checks. Never use mock or fabricated images, and create no parallel evidence register.

### 8.4 Master Goal 5.1 exit conditions

<a id="exit-conditions"></a>

- [ ] Architecture Gate passes for every product and Backend (section 2.6)
- [ ] Parallel work is supported with no unresolved shared-file collision
- [ ] Build cache lives in the workspace per section 2.5
- [ ] Foundation 141/141
- [ ] ARCH 34/34
- [ ] GRAPH 24/24
- [ ] BUILD 21/21
- [ ] PAR and workflow issues pass acceptance on evidence
- [ ] AI Builder creates pages and notification rules in real use
- [ ] Inbox and Email pass authorization and duplicate-send checks
- [ ] Product services and database ownership are verified
- [ ] Next.js and TypeScript business runtime reach zero
- [ ] Web and macOS Native are verified
- [ ] The final clean candidate passes CI without `[skip ci]`
- [ ] Active documentation carries no conflicting superseded instruction

Final acceptance also requires all applicable milestones closed, verified installation, upgrade, rollback and restoration, zero outstanding owned dirty paths, and a verified local and remote SHA, with release readiness recorded separately from release authorization. The goal is blocked only when no safe independent work can advance; one blocked card never stops other lanes. Under this goal, never merge into `development`, force-push, publish packages, run full production acceptance, touch staging, deploy, change production or Cloudflare routes, or alter unrelated services without separate owner authorization. Escalate decisions that change user rights, public scope, pricing or irreversible data behavior, and continue unaffected work.

## 9. Future Plan

<a id="future-plan"></a>

Humans define the goals. AI handles the work. Humans retain control.

People should be able to describe a business goal by voice or text and follow it through to a verified outcome without operating each ERP screen. They can inspect, correct, pause or stop the work at any time.

Consider these proposals only after both Plan 1 and Plan 2 are complete. Recording them adds no work or changes to either plan’s acceptance criteria. Implementation requires a separate decision. Levels 5 and 6 are working labels without milestone approval or industry-standard status. See the [production plan](docs/production-plan.md#future-plan).

<a id="horizontal-scaling-readiness"></a>

### Future Capability — Horizontal Scaling Readiness

**Status: Planned — Not Started.** This capability sits outside Plan 1, Plan 2 and Future Plan 3. It adds no phase, gate, acceptance criterion or implementation now, and no scale, high-availability or performance claim is made. Any future decision on it is based on actual demand. There is no set phase, order, or gate for that decision. It uses the Rust backend and Dioxus feature-first vertical slices, preserved naming and the single `erpx` CLI. Full detail: [production plan — Horizontal Scaling Readiness](docs/production-plan.md#horizontal-scaling-readiness).

ERPX targets user-managed single-server operation first (one independent product binary and product-owned database per product), then enterprise multi-instance operation on an operator-managed substrate. ERPX owns business logic, application security, permissions, authorization, transaction integrity, multi-instance correctness, health and configuration contracts, safe concurrency and observability. Built-in replica or node management, automatic node scheduling (automatic placement of instances on nodes; not a general scheduling feature), a custom cluster manager, a distributed scheduler or supervisor, load balancing, autoscaling, an orchestrator and a Kubernetes controller are out of scope for ERPX Core; the operator's external infrastructure owns replicas, node registration and automatic node scheduling, load balancing, autoscaling, self-healing, clusters, orchestration, networking, database replication, high availability and resource allocation. There are no `erpx scale`, `erpx cluster`, `erpx node join`, `erpx node drain`, or `erpx autoscale` commands. Optional deployment choices, each distinct, are: an optional native binary, Linux, a virtual machine (VM), Docker, and Docker Compose. No claim precedes the multi-instance verification evidence listed in the production plan.

<a id="future-plan-3"></a>

### Future Plan 3 — Adaptive AI ERP (Level 5)

**Planned — Not Started**

The Level 5 Adaptive ERP proposal uses evidence from completed work to improve workflows under human control.

- **Process Mining** — reconstructs actual workflow paths, handoffs and timing from recorded work so bottlenecks and rework become visible.
- **Business Knowledge Graph** — links processes, roles, policies, data and outcomes into one navigable map of how the business actually operates.
- **AI Process Optimization** — proposes targeted changes to steps, routing or timing from observed patterns and stated goals.
- **Simulation Engine** — tests each proposal against recorded and forecast conditions before any change touches live work.
- **Policy Engine** — checks every proposal and action against authority, limits, separation of duties and business rules before approval is requested.
- **Human Approval** — keeps a named accountable person able to inspect, amend, accept or reject each proposal before publish.
- **Versioning** — publishes every accepted workflow as an immutable numbered version with its evidence and approval record.
- **Rollback** — restores the prior approved version promptly when measured results or policy checks fail after publish.
- **Continuous Feedback Loop** — compares live outcomes with the simulated expectation and feeds measured results into the next improvement cycle.

### Level 6 Autonomous ERP — voice-first goal delegation

**Planned — Not Started**

ERPX would interpret spoken or written goals and constraints, plan across modules and execute only authorized actions. It would track outstanding work, reconcile uncertain outcomes and report verified results and exceptions. It would ask for clarification when the answer materially affects the outcome or authority.

For example, "Keep stock available this week while maintaining at least THB 2 million in cash." ERPX checks stock, demand and cash commitments. It compares suppliers and prepares orders. It executes only within delegated limits. It escalates conflicting constraints and required approvals. It tracks delivery and reports outstanding exceptions. Order submission alone does not establish delivery.

Human control and safeguards remain in place. Use verified identity, active role, Holding and company scope. Voice alone grants no authority. Support observation, suggestions, drafts, approval-required execution, policy-limited automation and ongoing delegation. Recheck authority at action time. Enforce separation of duties. Honor revocation. Prevent duplicate effects. Keep an audit trail. Reconcile uncertain results before retrying. Handle irreversible effects explicitly. Keep human controls accessible through the UI.
