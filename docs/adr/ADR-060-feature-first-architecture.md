# Organize business capabilities by feature and use case

Accepted for the Foundation plan on 2026-12-30 under [Master Goal 5.1](../../GOAL.md#feature-first). This records the design decision. Implementation and certification require separate evidence.

## Context

A change to invoice approval can require opening unrelated layer directories and editing shared registration files. Splitting every operation into the same directory tree adds more places to search and more handoffs. We want a contributor or AI worker to find the owner, trace the operation, change it and identify the affected callers with a small, explicit scope.

## Decision

Use Domain-Driven Design to identify the owner, Feature First to locate the capability, Vertical Slice Architecture to group a use case, Hexagonal Boundaries to keep dependencies inward and CQRS to distinguish commands from queries. Use business names that reveal the use case across Rust, Dioxus and tests. This is the intent of Screaming Architecture.

For example, look for invoice approval under Finance, then `invoices/approve`. Its application use case coordinates authorization, idempotency and the transaction. It reuses the feature's rules and model. Queries check read permission and leave business state unchanged. Domain rules stay independent of HTTP, storage, network and UI. The application owns ports when effects are needed. Adapters implement those ports. Other owners use only published contracts. Composition wires dependencies and routes.

Keep the shallowest cohesive implementation, from a single business-named file to separate operations and optional subdirectories within the feature. The [examples](../../GOAL.md#feature-first) are illustrative. Keep existing sound boundaries. Do not add empty layers, forwarding files beyond necessary public interfaces or compatibility, unused abstractions, duplicated rules, or a crate or service for every feature. Require dependency or measured build evidence for any crate split. Shared code needs an owner, reason and actual consumers.

## Partial supersession

- This decision partially supersedes [ADR-052](ADR-052-rust-backend-and-domain-aligned-frontend.md) on the physical separation of domain, application, adapters and public code into top-level directories. Preserve its logical dependencies, public facades, authorization and atomic cross-owner transactions.
- [ADR-058](ADR-058-module-first-workspaces.md) continues to govern top-level module ownership, routes, product assembly, package identity and catalogue registration. This decision specifies placement within those owners.
- [ADR-059](ADR-059-dioxus-foundation.md) continues to govern the shared Dioxus experience, product independence, typed contracts and safe client transition. Group UI operations by feature within the existing product root, including `ui-dioxus/` until its legacy counterpart can retire.

No published interface, permission, transaction, schema or deployment changes under this decision. The single Cargo workspace remains. Service and database ownership change by product in Plan 2.

## Consequences and validation

A vertical slice can make common rules harder to see if implemented repeatedly. Keep one source of truth for each invariant and expose a narrow API. Shared registration still needs a serialized grant. A short module guide explains decisions and refers to generated source facts, tests and extension points.

Retain working code and migration evidence. Use the [Foundation delivery order](../production-plan.md#foundation) to inventory, pilot both Finance and Commercial in Rust and Dioxus, review comparable results independently, then extend only proven approaches. Check live callers, dependency direction, permissions, SQL and bindings, behavior and transactions before accepting a move. Layout detection alone never certifies the [Architecture Gate](../../GOAL.md#architecture-gate).
