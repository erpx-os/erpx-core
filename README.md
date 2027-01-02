<div align="center">

# ERPX

**The open operations platform for finance, purchasing, inventory, and field service.**

Build and run the work of your organization on software you can inspect,
self-host, and extend — without surrendering your data or your workflows
to a vendor.

[Quick start](#quick-start) · [Why ERPX](#why-erpx) · [Architecture](#architecture) · [Public roadmap](https://github.com/orgs/erpx-os/projects/1) · [Community guidelines](#community-guidelines) · [Contributing](#contributing) · [License](#license)

</div>

> **Project status — Foundation 1.5 in progress**
>
> ERPX is actively moving from Next.js and TypeScript to a shared Rust
> workspace with Dioxus and PostgreSQL. Legacy routes remain during the
> transition, and migration completion and production acceptance are not
> yet verified. Start from the [Foundation handoff](docs/status/foundation/README.md)
> and the [live progress register](docs/status/foundation/progress.md)
> rather than treating this README as a release claim. The public
> [Community Roadmap](https://github.com/orgs/erpx-os/projects/1) mirrors the
> same register for outside readers, and [Community progress](docs/community/progress.md)
> reports it in five separate dimensions. Neither one certifies a release.

## Why ERPX

Most ERP suites ask an organization to adapt to one closed, all-or-nothing
system. ERPX takes the opposite direction:

- **You own the deployment.** Run standalone, on a local network, or
  centrally. Products keep working locally under their grants instead of
  stopping because a central service is unreachable.
- **Modules are products, not lock-in.** Sales, Commerce, Inventory,
  Finance, Quality, and People are domain-owned modules behind explicit
  public contracts. Install a product without rebuilding Core, and keep
  API compatibility across versions.
- **Permissions go down to the field.** Access is checked per menu, per
  item, and per field for read, write, and export. Money fields are never
  exposed on the strength of screen visibility alone.
- **AI proposes. Humans decide.** Guarded AI can draft supplementary
  menus, forms, and field suggestions under your permissions. It cannot
  approve, post, or pay a transaction in your place. Bring your own key,
  run locally, or use metered ERPX AI — your choice, with the evidence
  to reconcile what was spent.
- **Open core, open governance.** Community code lives in this
  repository under Apache-2.0. Enterprise offerings stay separate. No
  copyright assignment, no CLA — contributions carry a Developer
  Certificate of Origin sign-off.

## What ERPX covers

ERPX is an operations platform for organizations that manage work across
companies and teams. Its bounded contexts include:

| Area | What it owns |
| --- | --- |
| Sales | Customer-facing sales activity and the sales process |
| Commerce | Order fulfillment, order versions, delivery and purchase receipts |
| Inventory | Stock movements, lots, reservations, and valuation effects |
| Finance | Ledger rules, goods valuation, and posted journal entries |
| Quality | Receipt holds and quality decisions |
| People and access | Companies, branches, roles, and per-field authorization |

The full ownership map is in [CONTEXT-MAP.md](CONTEXT-MAP.md), and the
shared business vocabulary is in [CONTEXT.md](CONTEXT.md). Coverage is
being migrated module by module. The
[progress register](docs/status/foundation/progress.md) is the live source for
what is done, in review, or still planned.

## Ecosystem overview

The repository inventory behind that coverage is:

| Tree | What is in it |
| --- | --- |
| `products/` | 24 product areas, from Account and Admin to Sales, Service and Support. Product page assembly lives here. |
| `apps/` | 21 legacy Next.js applications still in the tree during migration, plus the stable `apps/launcher` identity. |
| `modules/` | 39 business owners, each with a Rust server crate — Sales, Commerce, Inventory, Finance, Quality, People, Field Service, and the rest. Business rules stay with their owner. |
| `platform/` | Shared contracts, UI, client, runtime, catalogue and composition. Typed owner ports are bound in `platform/composition/`. |

One Cargo workspace ties the Rust side together: 65 members made up of the
launcher, 7 platform crates, 39 module servers and 18 product UIs. Six
products still have TypeScript UIs only, and every product family is being
migrated module by module rather than all at once. The detailed inventory,
with the method used to produce it, is in the
[discovery report](docs/community/discovery.md).

## Supported platforms

Delivery is web and macOS first. The same Dioxus screen set runs standalone
and inside the Shell, with the Blitz renderer as the primary web renderer
and Dioxus Web as the fallback. Other platforms stay behind platform
adapters and are not yet delivered product surfaces, so treat any other
platform as a target behind an adapter, not a supported release.

| Surface | Status |
| --- | --- |
| Web (Blitz primary, Dioxus Web fallback) | First delivery target |
| macOS native | First delivery target |
| Linux and WSL 2 | Contributor Dev Container hosts under test; that check is still in progress and uncertified |
| Other native platforms | Behind adapters, not yet delivered |

## Current development status

ERPX is mid-transition, and this README makes no release claim. The
Foundation register holds 141 tasks: 43 `done`, 83 in `review`, 7 in
progress, 6 planned, 1 blocked and 1 waived. A task in review is finished
work waiting for lead review, not completed work. Per product family, only
the scope step is closed so far. The Next.js exit track has no closed step
yet, legacy routes remain in the tree, and no product carries a recorded
release approval. [Community progress](docs/community/progress.md) breaks
this down into implementation, verification, release readiness, migration
and Next.js retirement, with explicit unknowns where the register cannot
answer. Broad verification and CI are deferred to the final Phase 08 gate
by policy, except for security and data-integrity checks, which are never
deferred.

## Architecture

```mermaid
flowchart LR
  U["Users<br/>web · macOS · PDA"] --> P["Dioxus products<br/>Tiles + Inbox"]
  P --> C["Public contracts<br/>ports · commands · queries"]
  C --> M["Domain modules<br/>Sales · Commerce · Inventory"]
  M --> F["Finance<br/>ledger · journals"]
  M --> Q["Quality & Field Service"]
  M --> DB[("PostgreSQL<br/>jobs · outbox · audit")]
  AI["Guarded AI<br/>proposals only"] -->|"human approval"| C
```

Design rules that keep the platform coherent:

- One Rust workspace and lockfile for server, shared crates, and Dioxus,
  with domain-driven bounded contexts behind ports and adapters.
- Commands and queries are separate. Queries never change business state.
- The frontend owns interaction state. Business rules and calculations
  stay in the owning Rust backend.
- Users choose a role-allowed start page. Tiles and Inbox share one
  interface across standalone, embedded, and detached windows, with
  keyboard support and accessible contrast.

### Naming and the `erpx` CLI

Use short business names internally, with the same feature and use-case
name for the Rust backend and Dioxus — for example `invoices/void.rs` —
and explicit namespaces only where an external contract needs one. Before
any rename, inventory old → new, owner, consumers, compatibility, and the
retirement condition (including aliases) across manifests, imports,
build/Dioxus output, dev/runtime, CI, tests, fixtures, architecture,
docs, deploy, and external callers. See
[naming](docs/production-plan.md#naming): no rename is authorized by
naming alone, and `erpx-server` and legacy binaries stay preserved. The
Unified CLI is the single `erpx` command (Desktop displays as `ERPX`);
build it locally without starting any service, then run each read-only
check separately from the checkout root:

```sh
python3 scripts/local/workspace_build.py -- cargo build --locked -p erpx-platform-composition --bin erpx
target/debug/erpx --help
target/debug/erpx --version
target/debug/erpx status
target/debug/erpx doctor
```

The decisions behind this design are recorded as ADRs, starting with
[ADR-052](docs/adr/ADR-052-rust-backend-and-domain-aligned-frontend.md),
[ADR-059](docs/adr/ADR-059-dioxus-foundation.md) and
[ADR-060](docs/adr/ADR-060-feature-first-architecture.md). The
[documentation index](docs/TOC.md) is the map to everything else.

## Documentation and public roadmap

Start from the [documentation index](docs/TOC.md), the map to contracts,
ADRs and evidence. Use the [ERPX Community Roadmap](https://github.com/orgs/erpx-os/projects/1)
as the sole live source for work, ownership, priorities and progress.
The [Foundation register](docs/status/foundation/queue.json) and generated
summaries are historical references. For a change, start with the
[feature and use-case guide](GOAL.md#feature-first).
GitHub status alone never certifies completion: implementation,
verification, release readiness, migration and Next.js retirement are
reported separately from reviewed deliverables only. The fifteen named
project views are maintainer-configured in the GitHub UI; the steps are in
[views.md](docs/community/views.md), including the honest note that views
cannot be created from this repository.

## Community and Enterprise

Community code lives in this repository. Enterprise is a separate
repository that calls only the public Community API and must not create a
reverse dependency, and a single-app Community installation must not pull
in Enterprise implicitly. The split below mirrors the approved scope
record; it adds no new terms, and licensing itself stays as written in
[LICENSE](LICENSE) and [LICENSING.md](docs/community/LICENSING.md).

| Capability | Community | Requires Enterprise |
| --- | --- | --- |
| Single app, Local Mode, LAN, roles, app installation | Install and use independently, without private dependencies | Paid add-on services such as hosting, backup and support |
| Multi-server reporting | Read data you are authorised for, then open a branch app to act | Direct control from a central dashboard, even with a single branch |
| Cross-app transactions | Combine within a single verified company, across multiple servers | Automatic action across companies, even on the same database |
| Automation | Participants work normally within granted permissions | Charging the rule creator and administrator within their permissions, with rules owned by the organisation after the creator leaves |
| Extensions and AI | Bring your own key or a local provider | ERPX AI, where ERPX pays the provider first and any user charge is calculated afterwards |

## Quick start

**To contribute:** Start in the shared Foundation Dev Container. It is the
default Linux workspace for source changes and focused checks. A Git
checkout and a running Docker engine with Compose are sufficient to start.
The pinned Bun, Node.js, PostgreSQL, and Rust toolchains come from the
relevant container layers for tasks that need them. Editor attach is
optional. Use native macOS only for work that needs Apple frameworks.
Cloudflare is operator only and is not a prerequisite.

For a first contribution, [start the Foundation Dev Container](.devcontainer/foundation/README.md#contributor-quickstart).
Then use [Find the code](docs/find-the-code.md) to trace a screen to its
owner and run its focused test. The [environment guide](docs/development/environment.md)
covers setup and check commands. It also records that the host gateway on
`3100` and the private API on `3197` remain authoritative until a verified
cutover.

**Demo only:** The command below starts the separate Service Count demo.
It uses fictional data for evaluation. It is not the contributor path and
it does not qualify other applications.

```sh
# Demo only. Run from the root of your checkout.
export ERPX_DEV_WORKSPACE_KEY=my-count-arm64-rust1991
export ERPX_DEV_SOURCE_REF=$(git rev-parse HEAD)
scripts/local/dev-container up --app=service
```

The first run installs locked dependencies and prepares fictional data in
isolated PostgreSQL databases. Then open
<https://acme.erpx.localhost:3443> and sign in as **Synthetic Count maker**.
Select Company `acme-co` and create a draft count under Field Service. The
full walkthrough and recovery commands are in the [Service Count quickstart](docs/start-here.md).

| I want to… | Start here |
| --- | --- |
| Evaluate the separate Service Count demo | [Service Count quickstart](docs/start-here.md) |
| Set up your environment or run checks | [Foundation quickstart](.devcontainer/foundation/README.md#contributor-quickstart) and [environment guide](docs/development/environment.md) |
| Understand who owns a business rule | [Context map](CONTEXT-MAP.md) and [owner contracts](docs/contracts/next/README.md) |
| Contribute code, tests, or docs | [Contributing](#contributing) below and [CONTRIBUTING.md](CONTRIBUTING.md) |
| See current work and pick a task | [Public roadmap](https://github.com/orgs/erpx-os/projects/1) and [Foundation plan](docs/production-plan.md#foundation) |
| Report a vulnerability | [SECURITY.md](.github/SECURITY.md) — privately, never in a public issue |
| Understand a past decision | [ADR index](docs/adr/README.md) and [recovery guide](docs/recovery.md) |

## Community guidelines

ERPX grows by people running it, breaking it honestly, and improving it
in the open. These guidelines apply to users, contributors, and
maintainers alike.

### For everyone using ERPX

- **Start fictional, stay disposable.** Evaluate with demo or synthetic
  data in disposable databases. Never rehearse with production data,
  production credentials, or a live provider account.
- **Keep secrets yours.** Create local configuration from `.env.example`,
  replace every placeholder with a generated value, and never commit
  credentials, private manifests, or raw agent logs.
- **Pick a deployment you can operate.** Standalone, LAN, and central
  modes trade convenience for control. Inspect existing listeners before
  starting services — the development gateway uses port `3100` and apps
  use `3200`–`3299` — and reuse a healthy authorized process instead of
  starting a duplicate.
- **Report what you observed.** A useful bug report names the exact
  steps, the expected and actual behavior, and the commit you ran.
  Screenshots and fictional-data reproductions help maintainers most.

### For contributors building ERPX

- **Work in the owning context.** Keep business rules in the owning Rust
  backend, preserve the `domain`, `application`, `adapters`, and
  `public` boundaries, and depend on public facades and ports — never on
  another module's implementation.
- **Write in English, preserve the evidence.** Engineering and community
  documentation is English. Preserve localized product strings, exact
  business names, and immutable dated evidence. Add new evidence instead
  of rewriting history.
- **Explain in docs and tests, not code comments.** Decisions belong in
  ADRs and owner contracts. Behavior belongs in registered tests under
  `tests/<lane>/<suite-owner>/` with fictional fixtures.
- **Update the contract, not just the code.** When behavior changes,
  update the affected owner contract, keep the [production plan](docs/production-plan.md)
  as the single delivery plan, and link new documentation from the
  [documentation index](docs/TOC.md).
- **Sign off and disclose.** Commits use `git commit -s` (Developer
  Certificate of Origin 1.1). Disclose copied code, generated material,
  and relevant AI assistance — you remain responsible for understanding
  and testing what you submit.
- **Prove it with focused checks.** Run the checks that cover what you
  changed — for example `bun run test:dev --app=<app-id>`,
  `bun run structure:check`, `bun run architecture:check`, and
  `bun run docs:check` where applicable — and report skipped checks
  honestly instead of claiming a pass you did not run.

### Proposing larger changes

Discuss boundary, public API, schema, authorization, licensing, or
deployment-topology changes in an issue before implementing them. When
a decision is hard to reverse and rests on a real tradeoff, record it
as an ADR. ERPX is maintainer-led for now: the maintainer owns release
and merge decisions, and the community path to maintaining an area
opens through sustained, reviewed work in it. Read
[GOVERNANCE.md](docs/community/GOVERNANCE.md), the
[CODE_OF_CONDUCT.md](.github/CODE_OF_CONDUCT.md), and
[CODEOWNERS](.github/CODEOWNERS) before your first review.

## Contributing

The short version: start in the Dev Container, make one focused change
in one owning context, test it with fictional data, and open a pull
request that states the problem, the resulting behavior, and the
validation you actually ran. Ordinary pull requests target
`development`, must pass verification with a read-only token and
disposable fixtures, and never deploy or publish anything by merging.

The complete rules — local setup, pinned versions, review, and sign-off —
are in [CONTRIBUTING.md](CONTRIBUTING.md), including the
[GitHub project workflow](CONTRIBUTING.md#github-project-workflow): the
[public roadmap](https://github.com/orgs/erpx-os/projects/1) mirrors the
Foundation register, only the lead and maintainers update GitHub, and
contributors pick up `Ready` items labelled `good first issue` or
`help wanted` only when the register shows them unclaimed. New to the codebase? The
[Foundation handoff](docs/status/foundation/README.md) explains where
the work stands and what to read next.

## Recovery

The [repository recovery guide](docs/recovery.md) lists the Git commits
used to recover earlier implementations and documentation.

## License

ERPX-owned current source code and documentation are available under
the [Apache License 2.0](LICENSE), with attribution in [NOTICE](NOTICE).
Third-party code, fonts, and assets keep their own licenses and notices.
The Apache-2.0 grant is not a claim that every historical snapshot or
dependency has already been reviewed. See [LICENSING.md](docs/community/LICENSING.md)
and the [open-source preparation guide](docs/community/open-source.md)
for the full scope, and [SECURITY.md](.github/SECURITY.md) for private
vulnerability reporting.

<div align="center">

**Run it. Break it honestly. Build it with us.**

[Documentation index](docs/TOC.md) · [Public roadmap](https://github.com/orgs/erpx-os/projects/1) · [Community progress](docs/community/progress.md) · [Contributing](CONTRIBUTING.md) · [Governance](docs/community/GOVERNANCE.md) · [License](LICENSE)

</div>
