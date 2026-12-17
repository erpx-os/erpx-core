# Architecture

> **Status: Target architecture under migration.** The boundaries below define the target that current work is building toward. Legacy Next.js routes remain during migration, and a contract being complete does not certify runtime behavior that has not yet been built and verified.

## Shape of the system

One Rust workspace and lockfile serve the server, shared crates, and Dioxus clients. Dependencies point inward toward each business owner:

- `modules/<owner>/` holds business rules with their bounded context. Each owner uses `domain`, `application`, `adapters`, and `public` directories.
- `products/<product>/ui/` composes screens from one or more modules. Product-specific page assembly lives there.
- `platform/` holds shared contracts, the design system, the typed client, runtime adapters, and the Rust composition root in `platform/composition/`.
- `apps/<id>/src/app/` holds legacy Next.js routes only during migration. Never import another app's implementation.

The Cargo workspace manifest is authoritative for membership. Directory listings must be reconciled with it before any count is quoted, because product, app, and crate sets deliberately differ.

## Domain-driven boundaries

Domain-Driven Design assigns business-rule ownership. Each bounded context names its data owner, the data sets that must change together, and the invariants that must always hold. Vocabulary lives in `CONTEXT.md`, and relationships plus the shared contracts for the commercial fulfilment chain across Sales, Commerce, Inventory, Finance, and Quality live in `CONTEXT-MAP.md`.

One product may compose several contexts. For example, Point of Sale accepts sale orders, while Property Management decides whether a room can accept an additional charge.

## Hexagonal architecture

The business layer defines what the system does and what it must request externally. HTTP, UI, queue, and database adapters conform to that contract:

| Boundary | Responsibility |
| --- | --- |
| `domain/` | Business rules, data types, and valid state transitions, testable without a database, network, or UI |
| `application/commands/` | Accept state-change intent, check permission, coordinate rules and transaction, and make resubmission safe |
| `application/queries/` | Check read permission, fetch display data, and filter fields without changing business state |
| `public/` and ports | Expose inbound call points and name outbound capabilities, so callers never access another owner's tables directly |
| `adapters/` | Convert transport messages and connect storage or external APIs behind the same contract tests |

`platform/composition/` binds the adapters actually used in each install form. A standalone install pulls in no other app implicitly, and no endpoint bypasses authorization.

## Commands and queries

Commands and queries are separated by function, as the default in every use case. Reads and writes may start in the same service and the same PostgreSQL database. Separate databases, services, queues, or Event Sourcing are not mandatory. Add read summary tables only when measurement shows the maintenance cost is justified.

When a destination save succeeds but the response is lost, the caller shows an awaiting-result state with the last-checked time. Reconciliation asks the owner for the result by the original command ID. Reopening never repeats the charge, and switching renderers or networks never resends the write.

## Visual direction: Horizon plus Pulse

Horizon provides service character and contextual imagery without obscuring numbers. Pulse provides type, spacing, Tiles, tables, navigation, focus, and motion. Every surface, from landing and sign-in to loading, empty, error, and offline states, uses the same visual language, on web and macOS, standalone and in the Shell.

The design system lives in `platform/ui/`. Electric Blue (`#2F69F5`) is the brand color. E, R, and P always share one color in the wordmark, and X stays at 48% opacity. Never let decorative imagery obscure numbers, totals, errors, or primary actions, and never require motion, hover, or drag to complete primary work.

## Further reading in this repository

- `docs/status/foundation/architecture.md` for package goals and shared acceptance criteria.
- `docs/status/foundation/contracts/` for the access, data, extension, operations, testing, transaction, and UI contracts.
- [Architecture Decisions](architecture-decisions.md) for the recorded rationale behind each direction.
