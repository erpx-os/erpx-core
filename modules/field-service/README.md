# Field Service

## Purpose
- Field orders, visits, parts reservations, agreements, workspace/detail/executive reads, and record-purchase probes (`modules/field-service/server/src/lib.rs`; route truth in `server/docs/FIELD_SERVICE_ROUTE_CENSUS.md`).

## Business owner
- Field Service owner in `modules/field-service/server/`; composition caller/mount in `platform/composition/src/field_service_parts/command.rs` and related `platform/composition/src/field_service_*.rs`; UI in `modules/field-service/ui/src/components/field-service-console.tsx`.

## Feature map
- Visits: `server/src/visits/domain/visit.rs` schedule/dispatch/start/complete/exception/resume/cancel/release-billing with warranty-aware pricing.
- Parts: `server/src/parts/domain/parts.rs`, `server/src/parts/application/parts.rs`, `server/src/adapters/parts/` reserve/issue and reservation reads in `server/src/reservations/adapters/reservation_read.rs`.
- Agreements/requests/workspace/executive: `server/src/agreements/domain/agreement_review.rs`, `server/src/workspace/domain/work.rs`, `server/src/workspace/adapters/workspace.rs`, `server/src/executive/adapters/executive.rs`, `server/src/records/domain/record_purchases.rs`.

## Public interfaces
- `server/src/public/mod.rs` re-exports `parts`, `visit`, `work`, `workspace`, `detail`, `executive`, `reservation_part`, `record_purchases`, and related ports; module-local routers in `server/src/workspace/adapters/workspace_detail_http.rs`, `server/src/executive/adapters/executive_http.rs`, `server/src/reservations/adapters/reservation_read_http.rs` (composition still mounts routers and owns session/scope unit).

## Dependencies
- `erpx_platform_shared_server::public` errors/types; Postgres/HTTP adapters under `server/src/adapters/`; retained UI/TypeScript callers under `modules/field-service/ui/src/` — census in `server/docs/FIELD_SERVICE_ROUTE_CENSUS.md` is the pointer, not duplicated here.

## Business invariants
- Facts never confer authority (`server/src/visits/domain/visit.rs`, `server/src/parts/domain/parts.rs`): parts require exact technician user + eligibility or eligible reviewer; visit release-billing requires independent reviewer; state must allow the action or `FIELD_SERVICE_STATE_CHANGED`.
- Reservation expiry must be future (`require_future_reservation`); record-purchases fails closed to the native Records transaction unless the owner-fixed probe matches (`server/src/records/domain/record_purchases.rs`).

## Transaction boundaries
- Reads own no transaction and accept no wire SQL (`server/src/executive/application/executive_http.rs`, `server/src/reservations/application/reservation_read_http.rs`); record probes run on the caller's already-open Holding unit (`server/src/records/application/record_purchases.rs`); parts application prepares data/effects only — persistence requires the caller's actual unit, composition-mounted per census.

## Relevant tests
- `server/tests/workspace_detail_http.rs`, `server/tests/executive_http.rs`, `server/tests/record_purchases.rs`, plus inline tests in `server/src/visits/domain/visit.rs`, `server/src/parts/domain/parts.rs`, and `server/src/parts/adapters/parts/source.rs`.

## How to extend
- Add short business-named `domain/<feature>.rs` policy and `application/<feature>.rs` use case, port/adapter under `server/src/adapters/`, export via `server/src/public/mod.rs`, mount/wire in composition, mirror UI name under `modules/field-service/ui/src/`; update census only when a route family changes.
