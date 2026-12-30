# ERPX Master Goal 5.0 — AI-First Architecture & Complete Rust/Dioxus Migration

<a id="erpx-master-goal-50-parallel-architecture-and-complete-rust-dioxus-migration"></a>
<a id="erpx-master-goal-v41-codex-orchestrator-64-muse-ember-workers"></a>
<a id="erpx-master-goal-v34-for-the-muse-ember-11-lead-and-native-subagents"></a>
<a id="owner-command-for-muse-ember-11"></a>

## Owner command — ERPX Master Goal 5.0: one active lead, direct Muse workers only

Master Goal 5.0 is the sole active goal on `codex/erpx-dioxus-foundation`. It supersedes Master Goal v4.4, v4.3, v4.2 and v4.1 and every conflicting active instruction from those versions, including migration-first sequencing before the Architecture Gate, Astra workers, competing leads and Codex-only wording that forbids the owner-directed lead handoff in section 5.4. Legacy anchors for those versions are retained below only so inbound links keep resolving; they confer no active authority.

Work proceeds in two large plans in strict order. **Plan 1 — Parallel Architecture** restructures Frontend, Backend, Platform and Build so every product and Backend passes the Architecture Gate. **Plan 2 — Complete Migration** then moves the Next.js and TypeScript business runtime to Rust/Dioxus with the AI Builder, until every workflow works in production use and Next.js is removed. When Plan 1 passes the full gate, the Lead starts Plan 2 immediately without waiting for a new order.

The end state is Rust + Axum Backend; Dioxus for Web/WASM and macOS Native through Blitz; DDD, Hexagonal Architecture and CQRS; one independent service and one database per product; AI-built screens and notification rules only through approved capabilities; Muse Ember 1.1 direct workers up to 64; GitHub Project #1 as the sole live task tracker; and no Next.js or TypeScript business runtime remaining at migration exit. Repository and GitHub content is English. Owner progress reports are Thai.

<a id="throughput-recovery-v42--10-closest-closures-parallel-safe-verification-consolidated-builds"></a>
<a id="direct-migration-v44--vertical-rust-and-dioxus-workflows"></a>
<a id="migration-first-v43--rust-backend-then-dioxus-ui-then-architecture-and-typescript-retirement"></a>

The four anchors above are legacy inbound links retained for compatibility and now resolve to this Master Goal 5.0. Every acceptance, security, data-integrity, enterprise-identity, independent-review, serialized Git/GitHub, four-service, local-default and final-CI safeguard that remains valid under sections 2–8 is preserved; conflicting sequencing and staffing rules from v4.1–v4.4 are not.

## 1. Main goal

| Plan | Goal | Exit criterion |
| --- | --- | --- |
| **Plan 1 — Parallel Architecture** | Restructure Frontend, Backend, Platform and Build for parallel agent work | Every product and Backend passes the Architecture Gate |
| **Plan 2 — Complete Migration** | Migrate the Next.js and TypeScript business runtime to Rust/Dioxus with the AI Builder system | Every workflow works in real use and Next.js is removed |

<a id="approved-direction"></a>

Approved direction, preserved unless a section below states the Plan 1/Plan 2 timing:

- One Cargo workspace and lockfile for server, shared crates and Dioxus, using the pinned toolchain and the shared root Cargo target. Pin each external dependency once in workspace dependencies and consume it through a shared adapter in `platform/`. Record license, maintenance, security advisories, platform support (Web/WASM, macOS Blitz) and measured footprint before adoption. Reuse before writing: owning public exports, shared `platform/` crates, other in-repo owners, maintained upstream libraries, then new code only for a proven gap. Never vendor, fork or copy upstream code without Lead authorization.
- DDD bounded contexts, Hexagonal Architecture (Ports and Adapters) and CQRS with commands and queries separated; queries never change business state. Dependencies point inward. Each business rule stays with its owning bounded context.
- One independent service and database per product, with the actual database-ownership separation delivered in Plan 2 (section 3.3). Develop and verify under the mandatory local-default workflow first. Cross-product actions never wait on a remote service inside a database transaction; Plan 1 file separation preserves existing transaction boundaries.
- Total Dioxus cutover with no retained Next.js business runtime at exit. Targets are responsive Web/WASM and macOS Native (Blitz) only; keep platform-specific behavior behind adapters and one Dioxus business UI for standalone and Shell.
- Legacy Next.js/TypeScript is a read-only specification during migration: edit it only for essential integration wiring, safe retirement/deletion, development availability, security, data or financial integrity, migration interoperability, or a concrete named blocker, recording rationale and retirement path in the receipt. No TypeScript refactors, header/cleanup churn or legacy-only tests.
- English for all repository content: documentation, plans, commits, code, tests and diagnostics. Preserve localized product strings, Unicode fixtures, legal identifiers and immutable evidence. Add no code comments; express intent through names, types, small functions and executable tests, with rationale in `docs/` and ADRs.
- Keep contributor settings unchanged. Preserve the four-service policy, reserved ports, staging prohibition and secret-handling safeguards in the next section and in [AGENTS.md](AGENTS.md).

<a id="dev-container-first"></a>
<a id="native-macos-development-and-linux-containers"></a>
## Four-service policy

On the operator Mac, only **PostgreSQL, MinIO, Nginx and Cloudflare Tunnel (cloudflared)** run in Docker, in the existing `colima-erpx-foundation` context. Keep the current instances and preserve the Compose networking in [compose.yaml](ops/cloudflare/erpx-local/compose.yaml) and Nginx routing in [nginx.conf](ops/cloudflare/erpx-local/nginx.conf): the tunnel shares the Nginx network namespace (`network_mode: service:proxy`, `depends_on: proxy`) and both containers and their routing are preserved as one routing dependency. Do not remove, replace, move, duplicate or prune them, expose a new host listener, bypass the proxy, or change remote Cloudflare configuration, DNS or tokens. Reuse healthy services; do not restart the stack merely to inventory it.

Run every other ERPX workload directly on macOS: lead coordination, dispatched workers, Git, GitHub CLI, Rust, Cargo, dx, Blitz, Web, APIs, jobs, the development gateway on port 3100, scanners, migration and fixture drivers, browser automation, tests and release builds. No Dev Containers or per-lane Compose stacks on this Mac; contributor-container documentation remains separate for other contributors. Check the existing development gateway and public development health before starting services, preserve unknown-host 404 behavior, and never start ERPX or any ERPX helper on reserved ports 3000, 3001 or 8080, which belong to other projects. Private production port 3101 is loopback only and is never used for development.

Do not touch staging unless the owner explicitly instructs it: no staging visits, health checks, deployments, builds in staging directories, migrations, or configuration or route changes. Keep `.env` and `.env.local` ignored and out of Git, never commit credentials or raw agent logs, and never print secrets from logs. Development browser credentials live only in ignored `.scratch/dev/credentials/console-dev.json` with mode `0600`; never print, commit or copy them to another environment. Repeat no completed data transfer; if a proven schema dependency remains, use only the minimum required development databases from `erpx_dev_*` under the [operations safeguards](docs/status/foundation/contracts/operations.md#erpx-development-infrastructure-migration), preserving originals and verifying backup and rollback.

<a id="start-or-resume"></a>
<a id="checkpoint-and-recovery"></a>

## Resume the local WIP

This is the single resume procedure for Master Goal 5.0. No other resume, restart or checkpoint procedure in active documentation overrides it.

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
   docker --context colima-erpx-foundation ps -a --format '{{.Names}} {{.Status}}'
   ```

   Inspect the owners of running workers and commands, the shared root Cargo target, coordination and lease state under `.scratch/dev/coordination/` and `.scratch/dev/leases/`, ports, browser sessions and database fixtures. Inspect untracked files separately. Compare the latest diff and receipts with their tested base. Preserve existing WIP and other contributors' changes: never reset, clean, stash, blindly replay patches, stage the whole tree, overwrite unrelated edits or publish scratch files. Keep credentials, local database details and raw logs private.
4. Resume existing work before allocating a replacement: reuse valid prior work, close only the remaining gaps, and retire instructions superseded by verified commits. Confirm there is exactly one active Lead, that the previous Lead has stopped dispatching before any handoff (section 5.4), and that no lane holds overlapping write paths or resource leases. Dispatch under Plan 1 first (section 2); start no Plan 2 front until the Architecture Gate passes in full, after which the Lead starts Plan 2 immediately.
5. Classify blockers and assign technical repairs immediately: fix stale fixtures, missing dependencies, schema issues, permission failures and integration gaps, then retry the original task. When an external device or decision is unavailable, finish independent prerequisites and keep other lanes working; request an owner decision only when genuinely required. Use disposable PostgreSQL fixtures on separate leases for database lanes and confirm the executed test count, including filtered and skipped cases. Never use real business databases for tests.
6. Before stopping or handing off, record the tested SHA, stable task IDs, changed paths, exact checks and outcomes, retained legacy callers, remaining risks, active grants and leases, blockers, and the next executable command with its expected result; append a short resume entry with those facts to the [handoff](docs/status/foundation/delivery/muse-handoff.md). Record CI as deferred until the final gate, then link results to the tested SHA. Keep credentials and raw logs out of Git. An owner stop overrides continuous execution: stop dispatch, preserve work and checkpoint promptly.

## 2. Plan 1 — Architecture for Parallel AI Agents

### 2.1 Project structure

Use one Cargo workspace. Keep business-owner boundaries per [ADR-052](docs/adr/ADR-052-rust-backend-and-domain-aligned-frontend.md), [ADR-058](docs/adr/ADR-058-module-first-workspaces.md) and [ADR-059](docs/adr/ADR-059-dioxus-foundation.md), and separate the inside of each owner by workflow. The target tree recorded in this file is:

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
│       ├── contracts/
│       │   └── src/<workflow>/
│       ├── server/
│       │   └── src/
│       │       ├── domain/
│       │       │   └── <workflow>/
│       │       ├── application/
│       │       │   ├── commands/<workflow>/
│       │       │   ├── queries/<workflow>/
│       │       │   └── ports/<workflow>/
│       │       ├── adapters/
│       │       │   ├── http/<workflow>/
│       │       │   ├── postgres/<workflow>/
│       │       │   └── jobs/<workflow>/
│       │       └── public/<workflow>/
│       └── ui/
│           └── src/<workflow>/
│               ├── components/
│               ├── state/
│               ├── actions/
│               └── views/
│
├── products/
│   └── <product>/
│       └── ui/
│           └── src/
│               ├── routes/
│               ├── pages/<workflow>/
│               ├── ports/<workflow>/
│               └── navigation/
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
│   │       ├── products/<product>/
│   │       ├── owners/<owner>/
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

This tree is the Rust/Dioxus target. Keep still-called Legacy in place during migration.

- Create a module-level `contracts/` only when a contract must genuinely be shared.
- Use Rust modules inside the existing crate first; split out a new crate only on dependency or build-time evidence. Avoid creating one crate per file or per agent.
- For the 11 products using `ui-dioxus/`, separate workflows inside the current location first, then unify the name to `ui/` only when the Legacy holder of that location is safely removed.

### 2.2 Backend architecture

```text
                     Authenticated Request
                              │
                              ▼
                       Axum HTTP Adapter
                              │
                              ▼
                    Owner Public Interface
                              │
                  ┌───────────┴───────────┐
                  ▼                       ▼
               Command                  Query
                  │                       │
                  ▼                       ▼
             Domain Rules           Read Projection
                  │                       │
                  └───────────┬───────────┘
                              ▼
                       Application Ports
                              │
                              ▼
                     PostgreSQL Adapter
                              │
                              ▼
                    Product-owned Database
```

Each workflow has its own edit boundary. Finance example:

```text
modules/finance/server/src/
├── domain/
│   ├── invoices/
│   ├── payments/
│   ├── journals/
│   ├── receivables/
│   └── bank_reconciliation/
├── application/
│   ├── commands/
│   │   ├── invoices/
│   │   ├── payments/
│   │   └── journals/
│   ├── queries/
│   │   ├── invoices/
│   │   └── receivables/
│   └── ports/
├── adapters/
│   ├── http/
│   ├── postgres/
│   └── jobs/
└── public/
    ├── invoices/
    ├── payments/
    └── journals/
```

Rules:

- Domain does not depend on Axum, SQL, Dioxus or the network.
- Commands own state change, authorization checks and idempotency. Queries read without changing business state.
- Other modules call only through the public interface and approved contracts.
- Composition assembles dependencies and routes; it holds no business implementation.
- Cross-product work uses published contracts, outbox and reconciliation as appropriate.
- Never wait on a remote service inside a database transaction.
- Generated SQL must be fixed at the generator source so output is partitioned by workflow, with statement and positional-binding equivalence verified.

Plan 1 file separation preserves existing behavior and transaction boundaries. Actual database-ownership separation is Plan 2 work.

### 2.3 Frontend architecture

Finance example:

```text
products/finance/ui/src/
├── lib.rs
├── routes/
│   ├── invoices.rs
│   ├── payments.rs
│   └── journals.rs
├── pages/
│   ├── invoices/
│   │   ├── list.rs
│   │   ├── detail.rs
│   │   ├── editor.rs
│   │   └── filters.rs
│   ├── payments/
│   └── journals/
├── ports/
│   ├── invoices/
│   ├── payments/
│   └── journals/
└── navigation/
```

- Split `screens.rs` by workflow.
- Split `port.rs` into capability-specific traits and adapters.
- Keep a compatibility facade for existing callers until migration completes.
- Move reusable business components to `modules/<owner>/ui/`.
- Split `foundation.rs` by UI component group.
- Split the Launcher by product, with each product assembling its own routes.
- Use one business UI set for Standalone and Shell.
- Use `FormDrawer` for long forms opened from the current page, per the standing UI rule in [AGENTS.md](AGENTS.md): fixed header, scrolling body, full viewport width on small screens; dedicated full-page forms stay inline and small confirmations, search and pickers may remain dialogs.

### 2.4 Reduce file collisions

Give each workflow separate file ownership from the start:

| Worker | Writable scope |
| --- | --- |
| Finance Invoice Backend | `domain/invoices/` and related application/adapters |
| Finance Payment Backend | `domain/payments/` and related application/adapters |
| Finance Invoice UI | `pages/invoices/` and `ports/invoices/` |
| Finance Journal UI | `pages/journals/` and `ports/journals/` |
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

Pre-split registration by owner and workflow so editing an already-registered workflow never requires touching root registration again. Extend the existing Rust architecture checks to verify dependency direction, workflow boundaries, files combining multiple responsibilities and the reintroduction of collision points. Use line count only as a signal together with responsibility count and editor count; never split files by a number alone.

### 2.5 Workspace and build cache

Use one workspace and one root target for the whole project:

```text
erpx/
├── target/
│   ├── debug/
│   ├── release/
│   ├── wasm32-unknown-unknown/
│   ├── dx/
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
CARGO_TARGET_DIR="$WORKSPACE_ROOT/target"
SCCACHE_DIR="$WORKSPACE_ROOT/target/sccache"
```

- Resolve absolute paths from the real workspace. Force Cargo, Dioxus and sccache output inside the root `target/`.
- Use the machine's normal installed dependency cache and toolchain.
- Never create per-worker targets or new worktrees. Use one Cargo writer per shared target and batch related focused compile and test work into a single queued run per integration batch.
- Enable parallel compilation inside Cargo according to measured CPU and memory. Serialize Dioxus renderer builds that write the same output.
- Verify the live sccache server writes to the configured location and prevent accidental use of an external cache server.
- Measure cold build, warm build, cache hit rate, queue wait and disk size before and after the change.

Batch related focused compile and test work through `rust:batch` (`scripts/local/workspace_build.py --batch`). One batch holds the single workspace build lock for its whole run: every command in the batch runs sequentially under that one lock, and later batches queue behind it. Pass one JSON list of argv vectors, forwarded as an argument:

```bash
bun run rust:batch -- '[["cargo","check","--workspace","--all-targets","--locked"],["cargo","test","-p","<crate>","--locked"]]'
```

or on stdin:

```bash
bun run rust:batch -- - <<'JSON'
[["cargo","check","--workspace","--all-targets","--locked"],["cargo","test","-p","<crate>","--locked"]]
JSON
```

Each vector must invoke `cargo` with `check`, `test`, `build` or `clippy`, and must carry `--locked`. Keep the grouped check and tests for one integration batch together in a single queued `rust:batch` run. Use the raw single-command form only for one ad-hoc command, separately from the grouped batch — for example `bun run rust:check`, which wraps `workspace_build.py -- cargo check ... --locked`; a raw run takes the same workspace lock for that one command.

Workers may write code, investigate and prepare tests in parallel while compile work queues centrally.

### 2.6 Architecture Gate

**Every item must pass before Plan 2 starts.**

- [ ] Every workspace member audited, including modules, products, platform and launcher
- [ ] Every Backend owner has separated its independent workflows
- [ ] Every product UI has separated screens and ports by workflow
- [ ] Shared Platform and Composition hold no multi-workflow business implementation gathered into central files
- [ ] Registration and shared contracts have clear owners
- [ ] Every workflow has a verifiable file boundary and dependency boundary
- [ ] Concurrent edits to multiple workflows are tested inside one product and across products
- [ ] No overlapping file writes and no build target created outside the project
- [ ] Focused compile, tests, affected callers and architecture checks pass
- [ ] Independent review passes for every changed part
- [ ] Integration and GitHub evidence is traceable to a verified SHA

Genuinely generated output or shared infrastructure must name its reason and owner. An exception never covers a business-workflow collision point.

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
| M05 | Separate product services, database ownership and cross-product orchestration |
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

Add issues for the AI-generated overdue-invoice dashboard, scheduled notifications, authorized recipients and delivery reconciliation, linked to the existing BUILD and GRAPH work. Plan 1 prepares the boundaries and interfaces; real AI Builder delivery is Plan 2 work.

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
- All executable work uses direct local Muse workers. Workers never spawn nested workers. No competing Leads, additional supervisors or new worktrees.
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
Workflow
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

### 6.1 Plan 1 milestone: Parallel Architecture & Agent Readiness

| Stable ID | Work |
| --- | --- |
| PAR-01 | Establish ownership and dependency inventory |
| PAR-02 | Introduce single-lead handoff and worker coordination |
| PAR-03 | Enforce workspace-local build caches |
| PAR-04 | Establish serialized Cargo verification |
| PAR-05 | Decompose backend workflows |
| PAR-06 | Decompose product Dioxus screens |
| PAR-07 | Split client ports and adapters |
| PAR-08 | Decompose shared UI and design system |
| PAR-09 | Decompose composition and launcher routing |
| PAR-10 | Partition generated SQL and registries |
| PAR-11 | Enforce architecture and ownership checks |
| PAR-12 | Establish AI extension boundaries |
| PAR-13 | Remove superseded goals, plans and caches |
| PAR-14 | Validate concurrent agent execution |
| PAR-15 | Certify architecture across all workspace members |

Split child issues by owner and product only where real work exists, using IDs such as `PAR-05-FINANCE` and `PAR-06-PEOPLE`. Check existing issues before creating any, prevent duplicates, and use GitHub parent/dependency relationships. Keep the PAR denominator separate from Foundation, ARCH, GRAPH and BUILD.

### 6.2 Plan 2 milestones

Plan 2 uses the existing milestones: P04 Shell readiness; P05 Product delivery; P07 AI extensions and licensing; ARCH — Independent products, shared Rust and workflow cutover; Generic Graph Workflow Engine; AI Application & Workspace Builder; and P08 Release readiness. Create an issue only for a workflow or acceptance criterion that still has no owner.

### 6.3 Progress reporting

The Lead reports to the owner in Thai every 15 minutes, separately on: Architecture readiness; Rust Backend implementation; Dioxus UI implementation; AI Builder and Workflow Engine; Verification; Release readiness; Migration; TypeScript/Next.js retirement; Active Workers, Ready Queue, Integration Queue and dirty paths; and GitHub Board Done with the verified SHA. Board Done comes only from Project #1 read-backs in its own dimension and never drives allocation. Never present commit counts, worker counts or created files as workflow success, and surface the oldest blocker with its next unblock action. A report is never a stopping point.

## 7. Cleanup — restart from correct data

### 7.1 Governing documents

| File | Role after cleanup |
| --- | --- |
| `GOAL.md` | Master Goal 5.0, architecture, agent execution and exit criteria |
| `AGENTS.md` | Working rules and permissions |
| `docs/production-plan.md` | Delivery sequence and acceptance gates |
| `CONTEXT.md` | Business vocabulary |
| `CONTEXT-MAP.md` | Relationships and ownership |
| `docs/adr/` | Architecture decisions |
| GitHub Project #1 | Live status and work sequencing |

Repository and GitHub documents use English; owner reports use Thai.

### 7.2 Retire superseded plans

- This rewrite replaces GOAL v4.4 with Master Goal 5.0 as the single versioned goal. Never keep multiple active GOAL versions.
- Remove instructions that conflict with Master Goal 5.0 from active documentation.
- Fold still-valid handoff content into the single resume procedure above.
- Retired: `plans/central-core-rust-wave.md` removed from the active path after reference and Git status checks; recoverable at `4c841be58fc37b30f7b079572606f13c1fd75969`. Remove other expired plans from the active path.
- Move any still-valid condition from `p04-ready-plan.md` into the governing plan and its issue before retiring that document.
- Retire the spent community conversion plan from active instructions.
- Preserve immutable evidence, checksum-protected files, ADR history and migration-branch data that must stay separate.
- Verify and repair every link before deleting any document.

These removals are sequenced PAR-13 follow-up work under exclusive grants and Lead authorization; rewriting this file does not itself delete another path.

### 7.3 One-time build-cache reset

As decided, clear the existing ERPX build cache once and rebuild from zero, in this order:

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

## 8. Verification and Definition of Done

### 8.1 Every integration batch

- Focused `cargo check` and `cargo test` for changed crates with `--locked`, consolidated into one queued run on the shared root target with one Cargo writer and no duplicate unchanged rebuilds; independent disposable-database lanes run in parallel on separate leases where safe.
- Affected-caller checks for every changed contract or shared path.
- Architecture, catalogue, documentation and `bun run structure:check` checks.
- Contract compatibility and authorization checks.
- Database migration safety and transaction integrity, including duplicate commands, retries and uncertain outcomes.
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

### 8.4 Master Goal 5.0 exit conditions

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
