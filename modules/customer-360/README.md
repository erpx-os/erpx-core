# customer-360
## Purpose
Bounded staff Customer 360 read projection: federated timeline/activity, executive activity metric, directory pagination, sales summary, customer notes, and the external customer-portal projection plus idempotent acknowledgement (`modules/customer-360/server/src/lib.rs`).
## Business owner
customer-360 owns only this projection and portal acknowledgement facts; Commerce, Sales, CRM, Support, Field Service, Finance and Legal remain authoritative for their source records (`modules/customer-360/server/src/domain/timeline.rs`).
## Feature map
- Staff reads: `directory/timeline/timeline_activity/executive_timeline/sales_summary` in `domain/`, `application/`, `adapters/*_http.rs`.
- Writes: customer notes (`domain/notes.rs`, `adapters/notes_http.rs`) and portal acknowledgement (`domain/portal.rs`, `application/portal.rs`, `adapters/portal.rs`).
- Portal satellites: attachments, quick-access preferences, package obligations (`adapters/portal_attachments_http.rs`, `adapters/portal_quick_access_http.rs`, `adapters/package_obligations_http.rs`); native read/lock plans in `adapters/native_360_read_sql.rs`.
- UI (legacy TS): `modules/customer-360/ui/src/components/customer-*.tsx`; census in `modules/customer-360/server/docs/CUSTOMER360_ROUTE_CENSUS.md`.
## Public interfaces
`pub mod public` (`modules/customer-360/server/src/public/mod.rs`): per-feature types plus `*_http_router` constructors (e.g. `customer_timeline_http_router`, `customer_notes_http_router`, `customer_portal_http_router`). Callers: `platform/composition/src/customer_360.rs`, `platform/composition/src/customer_portal.rs`, `platform/composition/src/native_lane_mounts.rs`.
## Dependencies
Cargo (`modules/customer-360/server/Cargo.toml`): `erpx-identity-access-server`, `erpx-platform-shared-server`, `erpx-platform-runtime-server`, `sqlx`, `serde`. Portal session proof comes from `erpx_customer_authority_server::public::portal_session`; purchase scope and Support-history entitlement arrive via composition ports, never re-evaluated here.
## Business invariants
Staff reads require `commerce.read` and unexpired selected context (`WORK_CONTEXT_CHANGED`); per-source gates: Support needs `support.read` plus purchase, Field Service needs its module, Finance/Legal need `finance.read`/`legal.read` (`domain/timeline.rs:require_read`).
Pages are bounded/keyset-cursored (timeline default 30/max 100; directory 1..201); every event shape is validated and disabled sources are neither read nor advertised.
Notes require exactly one of order/customer source and an expected version (`domain/notes.rs`); portal commands require a verified `PortalCustomerActor`, current binding and an 8..180-char idempotency key, replaying an identical key instead of double-recording (`domain/portal.rs`).
## Transaction boundaries
Reads and notes run on the caller's serializable Holding transaction; adapters fail closed without it (`adapters/portal.rs:serializable`, `adapters/notes.rs:lock_customer_note_sources`). No source record is written; portal acknowledgement records one action row after revalidating source/identity. Quick-access preferences are the exception: its backend opens its own `PgUnitOfWork` (`adapters/portal_quick_access.rs`).
## Relevant tests
`tests/unit/customer_360/rust-customer-timeline.test.rs`, `rust-customer-directory-page.test.rs`, `rust-customer-portal.test.rs`; HTTP/Postgres in `tests/integration/customer_360/rust-customer-{timeline,notes,portal,directory}-*.test.rs` (registered in `server/Cargo.toml`).
## How to extend
Add one feature slice: `domain/<feature>.rs` (actor, gates, bounds) → `application/<feature>.rs` (use case over a repository port) → `adapters/<feature>{,_http}.rs` (Postgres/Axum) → re-export in `public/mod.rs` → register tests in `server/Cargo.toml` → wire only from `platform/composition/`. Keep queries write-free and reuse the caller transaction.
