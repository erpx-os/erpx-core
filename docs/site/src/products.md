# Products

> **Status: Migration in progress.** Every product below exists in this repository, but presence in the tree is not proof of migration. Foundation code is not a migrated business backend or production acceptance. Each product page will state its own verified status before release; until then, treat all products as incomplete.

ERPX separates three things that are easy to confuse:

- A **product** in `products/` composes screens and entry points for separate builds. The same screen set opens standalone and in the Shell.
- An **application** in `apps/` is a legacy Next.js entry point that remains only during migration. The launcher in `apps/launcher/` is the stable apps identity.
- A **module** in `modules/` owns business rules, data, and decisions. A product presents workflows from one or more modules, and each module retains ownership of its records and decisions.

## Product list

The repository currently contains 24 product directories:

`account`, `admin`, `apps`, `assets`, `booking`, `crm`, `customer`, `finance`, `forms`, `it`, `learn`, `legal`, `legal-portal`, `manufacturing`, `people`, `pms`, `portal`, `pos`, `projects`, `recruit`, `sales`, `service`, `supply`, and `support`.

Their current state differs, so this page groups them honestly instead of implying one uniform status:

| Group | Products | What it means |
| --- | --- | --- |
| Dioxus product UI in the Rust workspace | `assets`, `crm`, `customer`, `finance`, `it`, `legal`, `manufacturing`, `pms`, `pos`, `projects`, `sales`, `support` (under `ui/`) and `apps`, `learn`, `people`, `recruit`, `service`, `supply` (under `ui-dioxus/`) | A Rust UI crate exists. It does not by itself prove the product journey, permissions, or data round trip. |
| Legacy TypeScript UI only | `account`, `admin`, `booking`, `forms`, `legal-portal`, `portal` | No Cargo UI member yet. These remain on the legacy runtime during migration. |

Reconcile any count against `Cargo.toml` and the `products/` listing before quoting it publicly. The sets are not identical: `products/` additionally contains `apps`, `crm`, and `customer`, while `apps/` additionally contains `launcher`.

## What done means for a product

A product is not finished when its screens exist. Before this documentation calls a product supported, its journey must show:

1. Defined scope, traced to legacy intent.
2. Working standalone use with fictional data.
3. The same work opening in the Shell and through valid deep links, with company, branch, and role unchanged.
4. Correctness for allowed and denied roles, including per-field permission denials.
5. Release review, separate from development completion.

Each product family follows those five steps in order. Products still in review are not yet supported, however complete they look. See [Roadmap](roadmap.md) for sequencing and [User Guide](user-guide.md) for the planned guides.

## Business owners behind the products

Each owner keeps its rules under a domain, application, adapters, and public layout. Consumers use named public exports rather than reaching into another owner's implementation. Shared contracts, UI, runtime, and the Rust composition root live in `platform/`, and typed owner ports are bound in `platform/composition/`. Identical semantics use one shared adapter there, not product-local copies. See [Architecture](architecture.md).
