# Introduction

> **Status: Foundation in progress.** ERPX is moving from Next.js and TypeScript to a shared Rust workspace with Dioxus and PostgreSQL. Legacy routes remain during the transition. Migration completion and production acceptance are not yet verified, so treat this site as documentation for work in progress, not as a release claim.

ERPX is an open operations platform for finance, purchasing, inventory, and field service. You can build and run the work of your organization on software you can inspect, self-host, and extend, without surrendering your data or your workflows to a vendor.

## Why ERPX

- **You own the deployment.** Run standalone, on a local network, or centrally. Products keep working locally under their grants instead of stopping because a central service is unreachable.
- **Modules are products, not lock-in.** Sales, Commerce, Inventory, Finance, Quality, and People are domain-owned modules behind explicit public contracts. Install a product without rebuilding Core, and keep API compatibility across versions.
- **Permissions go down to the field.** Access is checked per menu, per item, and per field for read, write, and export. Money fields are never exposed on the strength of screen visibility alone.
- **AI proposes. Humans decide.** Guarded AI can draft supplementary menus, forms, and field suggestions under your permissions. It cannot approve, post, or pay a transaction in your place. Bring your own key, run locally, or use metered ERPX AI, with evidence to reconcile what was spent.
- **Open core, open governance.** Community code lives in this repository under Apache-2.0. Enterprise offerings stay separate. There is no copyright assignment and no CLA. Contributions carry a Developer Certificate of Origin sign-off. See [License and provenance](faq.md#how-is-erpx-licensed) and [Contributing](contributing.md).

## What ERPX covers

ERPX is an operations platform for organizations that manage work across companies and branches. Its bounded contexts include:

| Area | What it owns |
| --- | --- |
| Sales | Customer-facing sales activity and the sales process |
| Commerce | Order fulfillment, order versions, delivery and purchase receipts |
| Inventory | Stock movements, lots, reservations, and valuation effects |
| Finance | Ledger rules, goods valuation, and posted journal entries |
| Quality | Receipt holds and quality decisions |
| People and access | Companies, branches, roles, and per-field authorization |

The full ownership map is recorded in `CONTEXT-MAP.md` in this repository, and the shared business vocabulary is recorded in `CONTEXT.md`. Coverage is being migrated module by module. See [Products](products.md) for the current product list and [Roadmap](roadmap.md) for what comes next.

## How to use this documentation

- New here? Start with [Getting Started](getting-started.md).
- Ready to run code? Follow [Installation](installation.md) and [Development](development.md).
- Planning a rollout? Read [Self-Hosting](self-hosting.md) and [Release Notes](release-notes.md) before relying on any capability.
- Checking a design decision? See [Architecture Decisions](architecture-decisions.md).
