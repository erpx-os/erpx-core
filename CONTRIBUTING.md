# Contributing to ERPX

ERPX uses one Cargo workspace for the Rust backend and shared Dioxus interface. Independent product services and databases are planned for Plan 2. Existing Next.js routes remain until their replacements pass verification. Follow [ADR-060](docs/adr/ADR-060-feature-first-architecture.md) and the [current delivery plan](docs/production-plan.md#foundation). A foundation, passing smoke test or historical receipt does not establish that a business owner has migrated.

## Start here

For development start with the [Foundation Dev Container](.devcontainer/foundation/README.md#contributor-quickstart). Use the separate [Service Count quickstart](docs/start-here.md) to run an example with fictional data. Use [Find the code](docs/find-the-code.md) to trace a screen to its owner and run a focused test. The [documentation index](docs/TOC.md) links to the business glossary, repository instructions, and community policies.

Write maintained engineering and community documentation in English. Preserve exact business names, source quotations, and immutable historical evidence.

Use Issues for reproducible bugs and focused feature proposals. Use a proposal issue before changing an owner boundary, public API, schema, authorization rule, licensing policy or deployment topology. Discuss the decision and add an ADR when the tradeoff meets the repository's ADR criteria. Report vulnerabilities through [SECURITY.md](.github/SECURITY.md), with no exploit or credential in a public issue.

## Local development

Run development commands inside the shared Linux workspace, the default for all contributors. Required to start: a Git checkout and a running Docker engine with Compose — see the [Foundation quickstart](.devcontainer/foundation/README.md#contributor-quickstart) and the [environment guide](docs/development/environment.md). Use macOS only for tasks requiring Apple frameworks or native interaction. Optional and task-scoped: add tools to a shared container layer only when a task needs them. For remaining JavaScript or database tasks use the versions pinned by the repository, including Bun 1.4.3, Node.js 26.11.1, PostgreSQL 18.6 and the Rust toolchain declared by `rust-toolchain.toml` when present; install JavaScript dependencies with `bun install --frozen-lockfile`. Cloudflare is operator-only and not a prerequisite; the host dev gateway on `3100` and private API on `3197` remain authoritative until a verified cutover. Follow the [local seed guide](docs/local-seed.md) for seed data.

Create private local configuration from `.env.example`, replace secret placeholders with generated values, and use separate disposable development databases. Examples are not deployment credentials. Keep provider adapters disabled or use their documented synthetic test adapters when no provider account is available. Do not use an operator's saved credentials, production data, private manifests or live provider account to make a public contribution pass.

For the qualified Rust Service Count, use the scoped [Dev Container quickstart](docs/contracts/next/service-count-devcontainer.md). It declares tested host, exact HTTPS origins, synthetic accounts, runtime ownership and remaining transitional dependencies. Other applications are not implicitly qualified. Existing operator-specific instructions describe that installation and are not prerequisites for contributors.

Ports `3000`, `3001` and `8080` belong to other projects. The development gateway uses `3100`; app processes use `3200`–`3299`. Inspect existing listeners before starting anything and reuse a healthy authorized process. Staging and production changes require their own explicit scope.

## Feature names, renames, and the `erpx` CLI

Use short business names internally, with the same feature and use-case name for the Rust backend and Dioxus — for example `invoices/void.rs` — and explicit namespaces only where an external contract needs one. Before any rename, inventory old → new, owner, consumers, compatibility, and the retirement condition (including aliases) across manifests, imports, build/Dioxus output, dev/runtime, CI, tests, fixtures, architecture, docs, deploy, and external callers. See [naming](docs/production-plan.md#naming); no rename is authorized by naming alone, and `erpx-server` and legacy binaries stay preserved.

Build the Unified CLI locally without starting any service, then run each read-only check separately from the checkout root:

```sh
python3 scripts/local/workspace_build.py -- cargo build --locked -p erpx-platform-composition --bin erpx
target/debug/erpx --help
target/debug/erpx --version
target/debug/erpx status
target/debug/erpx doctor
```

These checks do not start services or call live health endpoints, and they promise no broader delivery.

## Make a focused change

- Keep business rules and committed calculations in the owning Rust backend. Frontend domains own interaction state, not a duplicate business authority.
- Find the [feature and use case](GOAL.md#feature-first) by business name. Keep the simplest cohesive structure that preserves inward dependencies. Use the owner's public API, keep rules in one place and match the use-case name across Rust, Dioxus and tests.
- Put executable tests in their registered `tests/<lane>/<suite-owner>/` location. Keep fixtures fictional and helpers outside executable suite folders.
- Update the current owner contract when behavior changes. Keep [docs/production-plan.md](docs/production-plan.md) as the sole active delivery plan and link new documentation from [docs/TOC.md](docs/TOC.md).
- Do not rewrite dated evidence, checksums or historical acceptance statements to describe a new implementation.
- Disclose copied code, generated material and relevant AI assistance. Contributors remain responsible for understanding, testing and having the right to submit their changes.

Run checks that cover the behavior and owner you changed. Start with `bun run test:dev --app=<app-id>` or the registered suite, and run `bun run structure:check`, `bun run test:catalogue`, `bun run architecture:check` and `bun run docs:check` where applicable. Rust changes also use the repository's locked Cargo format, lint, test and architecture checks. Do not run production acceptance as a daily development check.

For a clean CI candidate, use `bun run test:ci --base=<sha> --head=<sha>` from the exact checked-out commit. Report skipped or unavailable provider/browser checks honestly. UI changes require actual browser inspection through normal authentication, using fictional test accounts.

## GitHub project workflow

The [ERPX Community Roadmap](https://github.com/orgs/erpx-os/projects/1)
is the sole live source of work, ownership, priorities and progress. Local
queues, mapping snapshots and generated reports are historical. Never sync
their status back to GitHub.

- **Picking up work.** Look for unclaimed `Ready` items labelled `good first issue` or `help wanted`. Ask in the issue when ownership is unclear.
- **Project updates.** Return evidence in your pull request or report. The Active Lead coordinates review and confirms the result of serialized, authorized GitHub updates after remote-SHA verification. Keep temporary assignments private.
- **Views are UI-only.** The fifteen named roadmap, board and readiness views
  are configured by a maintainer in the GitHub web UI following
  [`docs/community/views.md`](docs/community/views.md). They cannot be
  created from this repository or the sync tool, so never claim a view exists
  because it is documented here, and never report progress from a view.
- **Progress.** Report implementation, verification, release readiness, migration and Next.js retirement separately, with explicit unknowns. Board status alone cannot prove workflow correctness or production readiness.
- **Stay safe to publish.** Before anything public is proposed, scan for
  credentials, private hostnames, customer data, operational logs and agent
  transcripts. New community requests enter triage before becoming approved
  engineering work.

## Pull requests and review

Use a `codex/` branch for agent work unless the maintainer requests another name. Give the PR a concrete problem, resulting behavior and relevant validation. Link the issue or ADR and identify remaining migration work. Keep commits at reviewable milestones; do not combine generated evidence with claims that it accepts an unrelated release.

Fork PR verification must work with a read-only token and disposable fixtures. It must not require deployment secrets, a private hostname or a maintainer's local environment. Ordinary PRs do not deploy, publish images, rewrite history or run production acceptance. Do not use `pull_request_target` to execute untrusted contribution code.

Follow the configured review, required-check and merge-queue rules. Do not bypass protections or replace failing checks with receipts from a different SHA. The maintainer decides merge timing; see [GOVERNANCE.md](docs/community/GOVERNANCE.md).

## Sign off your contributions

Use `git commit -s` to add `Signed-off-by: Your Name <your public contribution email>`. This records your certification under the [Developer Certificate of Origin 1.1](https://developercertificate.org/) that you have the right to submit the contribution under its license. Use your own identity; do not fabricate another person's sign-off. Choose an appropriate public email because Git history retains it.

There is no project-specific copyright assignment or CLA. A sign-off on a new contribution does not retroactively clear historical code. Follow [LICENSING.md](docs/community/LICENSING.md) for third-party and historical material.
