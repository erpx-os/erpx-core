# ERPX master goal and Muse Code entry point

**Paused for owner handoff on 2026-12-16.** Resume only when the owner starts the next Muse Code session. Use **Muse Ember 1.1** for both roles. One lead session coordinates parallel subagent sessions. This document grants no release or deployment approval.

## Goal to give Muse Code

> Act as the sole Muse Ember 1.1 lead for ERPX Foundation 1.5 on `codex/erpx-dioxus-foundation`. Read AGENTS.md and the [resume checklist](docs/status/foundation/delivery/muse-handoff.md) before making changes. Preserve the dirty checkout, reconcile the unpublished commit, then stabilize native worker CI, the private API build, and affected development verification. Finish the two migration exceptions with evidence. Complete P03 and advance P04–P08 through the existing 136-task register. Delegate independent implementation to Muse Ember 1.1. Own shared contracts, integration, review, status and Git. Keep every test and permission boundary meaningful. Record what passed, what remains, and the next executable action after each batch. Stop before release or any staging or production change.

## Approved direction

- One Rust workspace and lockfile for server, shared crates and Dioxus. Use the pinned toolchain, shared default Cargo target within this checkout, and the small Foundation Dev Container. Keep native macOS compilation on the host.
- Use domain-driven bounded contexts, hexagonal architecture, ports and adapters, and separate command and query paths. Refactor reusable Rust during delivery. Share stable behavior and infrastructure while keeping business rules with the owning product.
- Replace Next.js across Core and every product with Dioxus 0.8.0-alpha.4. Preserve user outcomes, permissions, links and data. Deliver web and macOS first with Blitz as primary renderer and Dioxus Web as fallback. Keep other platforms behind adapters. Retire a legacy route only after proving its replacement.
- Use the Horizon + Pulse visual direction, responsive Tiles + Inbox, purposeful motion, reduced motion, keyboard support and accessible contrast. Share one product interface across standalone, embedded and detached windows. Keep company, branch and role independent per window. Let users choose among role-allowed start pages.
- Support independently installed products without rebuilding Core, N and N−1 API compatibility, standalone servers, centralized management and continued local operation under unexpired grants. Follow the [contracts](docs/status/foundation/README.md) for delegation, field policies, reconnection, conflict review and permanent separation.
- Keep Community in this monorepo and Enterprise separate. Community includes consolidated reporting, branch deep links, LAN sharing and same-company transactions across servers. Cross-company automation is Enterprise even on a shared database. License automation creators and administrators. The organization owns automations.
- AI may create extra menus, forms and extension data only. Protect product Core. Use schema and synthetic data during generation, impact-based approval, and menu, record and field authorization. Support BYOK, local inference and metered ERPX AI at cost plus service fee.
- English for engineering artifacts, prompts, code, commits and reports. Preserve intended localization and immutable evidence. Do not add code comments. Explain decisions in docs and tests.

## Delivery order

1. [Resume the local work](docs/status/foundation/delivery/muse-handoff.md). A fresh clone omits substantial changes.
2. Follow the [active plan](docs/production-plan.md#foundation), [Foundation index](docs/status/foundation/README.md), [architecture](docs/status/foundation/architecture.md), [task register](docs/status/foundation/queue.json) and [progress checklist](docs/status/foundation/progress.md).
3. Finish Foundation, Account and Shell readiness before running product lanes in parallel. Release each beta independently after its own evidence and approval. Keep product scope in the register. Do not create a competing queue.
