# ERPX context map

The [business glossary](CONTEXT.md) defines shared terminology. This map describes ownership and the boundaries between contexts. [ADR-052](docs/adr/ADR-052-rust-backend-and-domain-aligned-frontend.md) defines dependency direction. [ADR-060](docs/adr/ADR-060-feature-first-architecture.md) places each feature and its use cases inside the owning context.

## Finding the owner of a use case

Start with a business decision, identify the Module that owns its invariants, then follow the feature and use case by name. A Product can present several owners without acquiring authority over their records. A vertical slice traces one operation across the owning application, its domain rules, required ports, public contract, Dioxus interaction and tests.

| Business question | Owner and operation | Boundary to preserve |
| --- | --- | --- |
| Who can approve an invoice? | Finance → invoices → approve | The command authorizes and records the decision. Listing invoices never approves one. |
| Can a Company use a purchased capability? | Commercial → packages → check entitlement | Package rights do not replace the user's separate authority or the business owner's own checks. |
| Who changes stock when a sale is delivered? | Commerce → sales delivery calls Inventory → stock issue | Inventory owns stock effects. Finance owns posting. The caller preserves the atomic transaction described below. |

These examples explain responsibility. They make no claim of migration or acceptance. Keep Commercial package policy separate from Commerce fulfillment. When a shared rule serves several operations, keep it under the owner and document the reason and consumers. Other contexts depend only on public interfaces.

Use each module's short English guide as it is introduced. Generate discoverable feature paths, public exports, dependencies and reverse callers from the [workspace inventory](scripts/testing/rust_workspace_inventory.py). Review ambiguous ownership, invariants, transaction boundaries, affected tests and extension steps with the owner. Keep the same feature and use-case names in the UI, backend and registered tests. Naming follows short internal feature/use-case names with explicit external namespaces only when needed (for example the Finance-owned `erpx_finance` database); see [business glossary](CONTEXT.md) and [production plan naming](docs/production-plan.md#naming).

## Commercial fulfillment and accounting

| Context | Owns | Shared contract |
| --- | --- | --- |
| Sales | Sales activity and the customer-facing sales process | Consumes Commerce fulfillment results and Finance document results through their published interfaces |
| Commerce | Order fulfillment, order versions and the recorded link between fulfillment and goods valuation | [Purchase receipt](modules/commerce/server/src/public/receipt.rs) and [sales delivery](modules/commerce/server/src/public/sales_delivery.rs) |
| Inventory | Stock movements, quantities, lots and reservation effects | Provides the stock receipt and stock issue effects used by Commerce |
| Finance | Ledger rules, functional valuation for posting and posted journal entries | Provides the [goods journal interface](modules/finance/server/src/public/commerce_goods_journal.rs) |
| Quality | Receipt hold decisions | Provides the hold decision used by the [Inventory receipt adapter](modules/inventory/server/src/public/commerce_receipt.rs) |

For goods or mixed sales delivery, Commerce loads the order, Inventory applies the stock issue, Finance posts the delivery journal, and Commerce advances the order version. The native command runs these effects, its receipt, audit record and outbox in one caller-owned serializable transaction. Purchase receipt uses the Inventory receipt and Quality hold ports before the Finance goods journal. Composition binds the concrete adapters to these interfaces. These relationships describe the public Rust contracts. For current Foundation work use [Project #1](https://github.com/orgs/erpx-os/projects/1). The [migration delivery register](docs/status/rust-delivery-bundles.json) belongs to the separate migration branch.

## Products and extensions

A Product presents workflows from one or more business Modules. Each Module retains ownership of its records and decisions. A Commercial Package grants a Company access to a set of capabilities under its entitlement policy.

A future Plugin Release is a version of external functionality approved in the Platform catalogue. A Plugin Installation enables an approved release for a Holding within explicitly permitted Companies and capabilities. The plugin host checks installation scope and current user authority before calling an owner. Inventory remains the authority for stock queries exposed to a plugin.
