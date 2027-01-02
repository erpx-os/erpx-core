# ERPX Foundation 1.5

Requirements for the new development base. Use [Project #1](https://github.com/orgs/erpx-os/projects/1) for current status. Follow [Master Goal 5.1](../../../GOAL.md#feature-first) and [ADR-060](../../adr/ADR-060-feature-first-architecture.md) for feature and use-case placement. Keep existing sound boundaries.

## Scope of the redesign

**Both legacy Rust and new code may be changed.** The count of 42 is reference data as of the branch-merge date; there is no requirement to keep the same number. Keep the single Cargo workspace. Split a crate only with evidence from dependencies or measured build costs. Explain the rationale and impact on ADR-052 and ADR-058 before approving the new structure.

| Area | Package goal | Scope to verify |
| --- | --- | --- |
| Repo root `erpx/` | Cargo.toml as a virtual workspace, Cargo.lock, rust-toolchain.toml, and .cargo/config.toml | Define resolver 3, central versions, lints, and profiles. A coordinator owns changes to shared files. |
| `platform/contracts/` | Shared types for context, window, command ID, API version, and manifest | No SQLx, Axum, Dioxus, or storage details |
| `modules/<owner>/contracts/` | Proposed extraction of command and result types crossing client/server, owned by the module owner | Extract only when genuinely shared; preserve N and N−1 conversion; do not duplicate DTOs in two sets |
| `modules/<owner>/server/` | Business rules, application work, and data access | Preserve data-owner boundaries; extract a pure-Rust domain only with rationale and evidence |
| `modules/<owner>/ui/` | Dioxus business screens and window-local state | Call the owner via contract and client; never link server or database into WASM |
| `platform/ui/`, `platform/client/`, `platform/runtime/ui/` | Design System, typed client, and platform adapters | Dioxus and renderers only where used; select Web Blitz, Web DOM, or Native at the app edge |
| `platform/composition/` and `platform/runtime/server/` | Compose Rust services and queue jobs per installed modules | Backend builds must not pull in renderers; add no endpoint that bypasses authorization |
| `products/<id>/ui/` and `apps/<id>/` | Compose screens and entry points selected for separate builds | Open standalone and in Shell from the same screen set; apps added after install still go through P03-CAT without rebuilding Core |

**POS example.** Propose that `erpx-pos-contracts` define the commands and results used by both `erpx-pos-server` and `erpx-pos-ui`. A UI color change then needs no server change. If the contract changes, test all supported caller versions. Refund approval always remains on the server.

**Migration register required in P01-OWN.** Record the old path and crate name, new target, rationale, consumers inside and outside the workspace, relevant permissions, test results before and after, and rollback method. Preserve published product codes, events, and permissions. Separate file-move PRs from behavior-change PRs so results remain reviewable.

## Architecture for every product

**DDD assigns business-rule ownership.** Use Domain-Driven Design to define Bounded Contexts where each term and rule has a definite meaning. Record vocabulary in `CONTEXT.md` and relationships in `CONTEXT-MAP.md`. Each context names its data owner, the data sets that must change together, and invariants that must always hold. One app may compose several contexts: for example, POS accepts sale orders, while PMS decides whether a room can accept an additional charge.

**Hexagonal Architecture: Ports and Adapters.** The business layer defines what the system does and what it must request externally. HTTP, UI, queue, and database adapters conform to this contract. Apply this to Core, Account, standalone apps, Shell, Customer, and Enterprise extensions according to each part's role.

These are logical boundaries within a feature. A cohesive file can serve a small use case. Split a complex operation internally only where that helps the owner maintain, test or review it. Reuse the same domain rules across slices.

| Boundary | Responsibility | Verifiable by |
| --- | --- | --- |
| Domain model and rules | Business rules, data types, and valid state transitions | Test in Rust without opening a database, network, or UI |
| Command use case | Accept state-change intent; check permission; coordinate rules, transaction, and resubmission | A re-submitted duplicate command causes no duplicate business effect |
| Query use case | Check read permission; fetch display data and filter fields | Re-reading causes no business-state change or hidden command |
| Feature API and application ports | Expose inbound call points; name outbound capabilities the work requires | External callers use the published contract and never access another owner's tables directly |
| Inbound and outbound adapters | Convert HTTP and queue messages into commands or read requests; connect SQLx and external APIs | Swap the adapter for a fake and reuse the same contract test suite |
| `platform/composition/` | Compose the adapters actually used in each install form | A standalone install pulls in no other app or Enterprise implicitly |

**CQRS separates writes from reads by function.** Use it as the default in every use case. Start with read and write modules in the same service; using the same PostgreSQL database is allowed. Simple modules may use straightforward functions and types. Each product moves to its own service and database in Plan 2. CQRS itself requires no extra service, queue or Event Sourcing per use case. Add read summary tables only when measurement or offline requirements show the maintenance cost is justified.

### POS example: posting a 1,500 baht food charge to a room

```text
Dioxus POS on web or Mac
  ├─ Send room food-charge command → POS checks permission and records command ID
  │                     → POS port → local or cross-server adapter
  │                                      → PMS checks the stay and posts the charge once
  └─ Read status by the same ID → POS returns known status and last-check time
```

When the destination save succeeds but the response is lost, the screen shows awaiting result. A background reconciliation job asks the owner for the result by the same ID and issues a status-adjustment command on confirmation. Re-opening the report must never charge again. If standalone POS runs without PMS, disable the room-posting capability and keep normal sales.

**Shared acceptance criteria.** Swap adapters without changing business rules. Test reads and writes separately for: a user without permission, a different company, and resubmission. Check both the success result and error type. When read data lags, show status and known-at time. Never let stale summary data decide permissions or confirm totals in place of the command owner.

## Rust reuse and maintenance

**Do this with the work that finds duplication.** Let Muse inspect callers and rules to preserve before writing new code. Reuse existing equivalent code if present. If several copies must change together, consolidate them under the appropriate owner, move callers, test, then delete the copies that lose all users in that same work. Separate refactoring from behavior change so results remain reviewable and reversible.

**Shared-code boundary.** Start with the original owner's function or module. Promote to a shared crate only when callers in different modules truly share rules, contract, and error handling. If several boundaries must change, Codex immediately creates joint work and reserves a single writer; Muse on other work may prepare caller migration and tests in parallel. Preserve N and N−1, including independent per-app builds.

**Example.** POS and Finance may share an amount converter when unit and decimal places match. Tax rounding and cash-payment rounding stay separate per their owning rules, even when formulas sometimes agree.

**Reuse and refactor order.** Reuse first, then consolidate duplication in the owner module. Extract to shared code only when multiple consumers must change for the same reason, such as Dioxus components, manifest reading, API callers, duplicate-command checks, and contract test suites. Business-specific rules call through their owner. Name a maintainer and a real usage example for every shared piece.

**Continuously reduce maintenance surface.** Let Muse inspect duplicated code, build configuration, CI, test data, and documentation in every job. Move callers batch by batch, then delete unused old paths. Measure copy count, dependencies, and edit points before and after. If consolidation forces many per-app conditionals or breaks standalone installs, split it back. Prefer in-crate modules before creating new crates or traits. Separate behavior change from structural moves.

## Small Dev Container for every app

**One Community base.** Use the [Foundation workspace](../../../.devcontainer/foundation/README.md#contributor-quickstart) for the lead and all workers. The root demo container has a separate source lifecycle. Each product declares only its package and required capabilities. CI shares steps and image layers with development machines. Enterprise private tools live in a private repo.

| Proposed set | Installed | When required |
| --- | --- | --- |
| Rust base | Tested small Linux; pinned Rust; only Cargo, rustc, Git, certificates, and actually required system tools | One root for all work; check rustfmt and Clippy from the shared toolset |
| Web | Add WASM target, Dioxus CLI, and web tools at tested versions | Enable for web work or full-app tests; all apps share the same layers |
| Database | PostgreSQL and seed data as separate services | Enable for integration checks or database-backed apps |
| Test and specialist work | Browser, OCR, PDF, images, and large analysis tools, split per job | Enable only when actually used; do not install in every product |
| macOS Native | Mac toolchain and SDK | Test Native apps on a Mac, separate from the Linux Container |

**Size cuts from the legacy base.** Check Node and Bun callers before removing them from the Rust base after the frontend switch. Extract still-needed tools per job. Use multi-stage image builds to avoid keeping temporary install files. Trim unrelated files from the build context, and never bake project source, caches, or a developer machine's `target/` into image layers.

**Shared cache.** Use compatible dependency and compile caches per the rules below. Do not create an image or `target/` copy for Muse every round. Separate only resources with write conflicts or differing architecture, toolchain, and permissions.

**Smallest-set criteria in P03-DEV.** Compare the legacy base against equivalent alternatives from a clean checkout on ARM64 and AMD64. Measure registry pull size, on-disk size including shared layers, additional download until ready, and time and space after first and repeat builds. Report volume and cache figures separately; include the sizes of services the job requires.

Select the set with the smallest total space among equivalently tested groups: backend-only, web, and shared-service sets. Record results per set and architecture. Use the accepted result as the CI baseline; when size grows, show the responsible dependency and rationale. No MB figure or speedup rate is set until measured.

## Cache and build rules

[Cargo Workspaces](https://doc.rust-lang.org/cargo/reference/workspaces.html) implicitly share a lockfile and build-output location. Each member package has its own manifest. Pin versions in `workspace.dependencies`, then let members select only what they need. Choose package and renderer explicitly; avoid enabling all-platform features at once.

| Stored | How shared | What is separated |
| --- | --- | --- |
| Cargo registry and Git sources | Reuse downloaded files in permitted development environments | No tokens or credentials in cache; never pull Enterprise into public CI |
| Root `target/` | Backend and Dioxus share one root within a compatible checkout; Cargo decides unit reusability | Separate physical checkout, host OS, CPU, and toolchain; use the real target triple and profile; never reuse a Linux volume on Mac |
| `sccache` | Defaults as baseline; verify tool readiness and report hits, misses, and uncached jobs | Link-stage caching is not expected universally; verify together with incremental compilation and the dx wrapper |
| `dx` output and distribution packages | Build from the selected package and renderer; keep evidence per app and version | Separate web WASM, DOM, and macOS Native files, including signed packages; never use stale output as install evidence |

**Limits from pinned-version source.** [dx reads the target directory from Cargo metadata](https://github.com/DioxusLabs/dioxus/blob/v0.8.0-alpha.4/packages/dx/src/workspace.rs#L65-L83) and [sets RUSTC_WORKSPACE_WRAPPER during the build step](https://github.com/DioxusLabs/dioxus/blob/v0.8.0-alpha.4/packages/dx/src/build/request.rs#L1624-L1666), which affects workspace-member hashes, so separate compilation from cargo build, check, or Clippy may appear even in the same folder. Verify real behavior before changing the wrapper. Further reading: [Cargo build cache](https://doc.rust-lang.org/cargo/reference/build-cache.html) and [sccache limits](https://github.com/mozilla/sccache/blob/main/docs/Rust.md).

**Dev Container and CI.** Use one volume per checkout and a compatible toolset for backend and web. Store registry and Git caches separately from target on CI. Keys must account for trust boundary, operating system, CPU, rustc version, target triple, profile, features, flags, dx, and lockfile. Forks must never write caches trusted by release jobs, and builds must succeed with no cache.

**Cache use when Muse works in parallel.** In a single checkout, Codex consolidates build requests sharing target and compile settings, and queues jobs contending on a lock or writing the same output. Meanwhile, run analysis, documentation, and test work on non-conflicting resources. Use the normal `target/`; separate only jobs that truly require it. Keep evidence at distinct paths by task ID and round, so results can be re-checked without overwriting each other.

## Cache acceptance criteria in P03

| Experiment | What to observe |
| --- | --- |
| First and repeat build on the same SHA | Use a separate test checkout and an initially empty cache; never wipe the team target. Verify Cargo and dx see the correct workspace; compare repeat results per command. |
| Single-point POS UI edit | List rebuilt crates; a screen change must not pull in POS, Finance, or PMS servers to compile. |
| Shared POS contract change | Check UI-side and server-side contract consumers in their own targets; test N and N−1 without relying on stale output. |
| Renderer and platform switch | Check web Blitz, web DOM, and Mac Native; switch back to the original settings and verify correctness; no file mixing across targets. |
| Fresh container with caches disabled | On reopening in the same environment, reuse appears where conditions allow; with no cache, builds succeed from source and lockfile. |

**Evidence required.** Check that `cargo metadata` and `dx` logs reference the planned root and build-output locations. Use `cargo build --timings` together with Fresh and Compiling lists to distinguish rebuilt work. Record SHA, tool versions, and exact commands. Compare first-build time against the median of three repeat builds. Keep reused and rebuilt unit lists, `sccache --show-stats` results before and after, and space used; split results by machine and renderer. Judge correctness and rebuilt scope before drawing speed conclusions. No measurements exist yet, and no speedup percentage is certified.

# File placement

| If changing | Target location | Decision rule |
| --- | --- | --- |
| Program startup | `apps/<id>/src/main.rs` and `launch.rs` | Select platform and open the app; keep the Apps ID at the launcher |
| Multi-module page assembly | `products/<product>/ui/src/<feature>/` or a cohesive feature file and thin routes | Use matching use-case names for standalone and Shell. Retain `ui-dioxus/` until legacy `ui/` retires safely |
| Module-specific business screens | `modules/<owner>/ui/src/<feature>/` or a feature file | Input boxes, page-local state, and drafts separated per window |
| Rules and data | `modules/<owner>/server/src/` | Find the feature by name. Its application use cases coordinate domain rules and ports behind a narrow public API |
| Contracts and API callers | `modules/<owner>/contracts/`, `platform/contracts/`, and `platform/client/` | Module contracts stay with their owner; extract shared types and API callers; UI never accesses the database directly |
| Design and navigation | `platform/ui/`, `platform/workplace/`, `platform/front/` | Separate shared components from Shell and storefront pages |
| Operating system | `platform/runtime/ui/src/web/` and `macos/` | Separate window, file, printing, and notifications from business screens |
| Service composition | `platform/composition/` and `platform/runtime/server/` | Wire owner contracts and existing infrastructure |
| Tests and fixture data | `tests/<lane>/<suite-owner>/` and `fixtures/<owner>/` | Follow the tests/catalogue register; verify results with the owner |
| New commercial capability | `erpx-enterprise/` as a separate repo | Call the Community public API; create no reverse dependency |

## Designing Dioxus screens from user tasks

**The migration unit is one capability.** For example, finding a receipt and requesting a refund. Record relationships between features and all legacy entry points in the [test-case table](trace/cases.csv) and [per-task intent](intents/). Multiple paths may map to one task, and one legacy page may contain several tasks. Use the legacy page count only to check for omissions; never use it as the target for the new page count.

| Recorded per feature | Evidence for the decision |
| --- | --- |
| Goal, user, role, and task start conditions | The tester can describe the task without knowing legacy menu names |
| Success outcome, prohibitions, and effects on data and other systems | Check totals, status, permissions, required confirmations, history, and duplicate-submission prevention |
| Legacy entry point and Dioxus destination | State move, merge, split, or shared use; certified external links still reach the correct task and organization; retiring a capability requires rationale and a decision-maker |
| Intended improvements | Show removed steps, fields that need no re-entry, or easier task discovery, with rationale for the change |
| Per-platform verification | Web Blitz, fallback DOM, and macOS pass success, rejection, error, and resume cases where fitting; record results per window size and input method |

**Development order.** Separate the task's commands and read requests first. Choose reusable Horizon + Pulse components. Build one Dioxus business screen set for standalone and Shell; let adapters handle platform differences. If web or Mac lacks a device capability, propose an equivalent way to complete the task or record the limitation before release.

**Usability check.** Define observable scenarios and endpoints before designing. Measure unaided completion, step count, time, and errors for key tasks under comparable conditions. Separate automated test results from real-user observation. Without baseline data, capture starting values from the first prototype and state what remains unproven.

## Horizon and Pulse screen-design acceptance criteria

**Stunning quality is part of acceptance.** Use the selected Horizon + Pulse references in the ERPX 1.5 plan as the direction. Build standard examples of key screens in P02, and verify them on working Dioxus web and Mac from P03.

| Screen group | Must be visible in real work |
| --- | --- |
| Start page and overview | Horizon conveys service character; Pulse data sheets and Inbox surface key numbers, urgent work, and next actions at first glance |
| POS, ledgers, and dense-data work | Type scale, spacing, and numeric alignment for fast reading; clearly visible selected row and totals; decorative imagery must not crowd the work area |
| Forms and approvals | The eye moves immediately from data to review to the primary command; long forms opened from the current page use a right-side panel and expand full-width on narrow screens |
| Core, Account, Shell, Customer, and add-on menus | One standard from login and company selection through loading, empty, error, offline, and resume states |
| Motion | Immediate press feedback; detail opens from the selected item; return to the same position; full state comprehension under reduced-motion settings |

**Screen evidence before acceptance.** Use real-app images with short clips of core tasks. Compare narrow and wide screens, web Blitz, fallback web DOM, and Mac. Check Thai language, font scaling, keyboard use, focus, color contrast, and resizing during work. Reviewers must judge overall quality against the chosen prototype and complete the task end to end. If screens still use temporary components, text is truncated, primary commands are missing, or motion disrupts flow, record and fix these before closing the work.

# Proposed structure

Use ADR-058, ADR-060 and CONTEXT-MAP.md to map current owners and their use cases. These examples do not prescribe a layer tree. Code that lets one app run both standalone and inside ERPX must have a single source. Users must not have to learn new steps merely because they open through Shell.

```text
erpx/
  Cargo.toml · Cargo.lock · rust-toolchain.toml
  .cargo/config.toml
  apps/<app>/                  entry point and platform selection
  products/<product>/ui/src/  assemble feature use cases and thin routes
  modules/<owner>/
    README.md                  purpose, owner, use cases, interfaces, tests and extension guide
    contracts/                 commands and results shared when necessary
    ui/src/<feature>/          reusable business UI
    server/src/
      lib.rs                   registration and published interface
      invoices/                illustrative business feature
        approve.rs             application command
        list.rs                authorized query
        rules.rs               domain invariants used across operations
        ports.rs               required capabilities
        postgres.rs            persistence adapter
  platform/
    contracts/ · client/      shared contracts and API callers
    ui/ · workplace/ · front/  design system and Shell
    runtime/ui/               web and OS adapters
    runtime/server/           base services and queue jobs
    composition/              compose Rust services
  migrations/postgres/        schema history to preserve
  .devcontainer/              shared base and per-job toolsets
  tests/<lane>/<owner>/       test suites per register
  fixtures/<owner>/           fixture data
  docs/                       contracts, decisions, and evidence
  target/                     build output excluded from Git

erpx-enterprise/              private repo and workspace
```

**Call direction.** The app entry point opens product screens. Product screens compose module UIs. UI sends commands via contract to the service that owns the data. The composition layer wires the required services. Apps must never use another app's internal code directly.

**Work-trace example.** When POS sells an item, open the sales document to find its command and permission, then open the POS, Inventory, and Finance contracts to check who posts the sale, who changes stock, and who records accounting. Editing the sales screen must add no new posting point.

**When adding a new product.** State the product code, owner, required install set, supported contract versions, permission-check method, and app-open path. Test installation on a Core created before that product, preserving other apps' data and permissions. Verify standalone opening, opening in Shell, and detached windows.
