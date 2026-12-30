# pms
## Purpose
Hospitality PMS: properties, reservations/stays/rooms, front desk, public booking/mail, guest accounts/cashier, night audit, inventory/reports/import. Entry `modules/pms/server/src/lib.rs`; UI `modules/pms/ui/src/components/booking-flow.tsx`.
## Business owner
`modules/pms/server/src/domain/` owns hospitality rules; cross-owner use only via `modules/pms/server/src/public/mod.rs`.
## Feature map
- Booking: `modules/pms/server/src/domain/booking.rs`, `modules/pms/server/src/application/booking.rs`, `modules/pms/server/src/public/booking.rs`.
- Reservation/stay: `modules/pms/server/src/domain/reservation.rs`, `modules/pms/server/src/domain/stay_lifecycle.rs`, `modules/pms/server/src/domain/room_board.rs`.
- Close/money: `modules/pms/server/src/domain/night_audit.rs`, `modules/pms/server/src/domain/cashier.rs`, `modules/pms/server/src/domain/guest_account.rs`; setup: `modules/pms/server/src/domain/hospitality_setup.rs`.
## Public interfaces
`pub mod public` in `modules/pms/server/src/lib.rs` re-exports booking/reservation/night-audit/guest/cashier/inventory slices; callers: `platform/composition/src/pms_owner_write.rs`, `platform/composition/src/pms_night_audit_guard.rs`, `platform/composition/src/native_lane_mounts.rs`.
## Dependencies
`modules/pms/server/Cargo.toml`: `erpx-platform-shared-server`, `erpx-platform-runtime-server`, `erpx-platform-administration-server`, `sqlx`, `jiff`. Retained TS in `modules/pms/server/src/adapters/pms.ts` and `modules/pms/ui/src/adapters/server/native-pms.ts`.
## Business invariants
Domain never reads Account session/Finance balance/provider credential (`modules/pms/server/src/domain/booking.rs`); composition supplies authority/secret/transport/unit. Bounded reads fail closed (e.g. `MAX_STAYS` in `modules/pms/server/src/domain/night_audit.rs`); night posting fails closed `PMS_NIGHT_POSTING_PORT_REQUIRED` without Finance port.
## Transaction boundaries
Adapters run on caller-owned serializable connection and never commit/retry (`modules/pms/server/src/adapters/reservation_postgres.rs`, `modules/pms/server/src/adapters/night_audit_postgres.rs`); booking mail uses 120s lease `FOR UPDATE SKIP LOCKED` (`modules/pms/server/src/application/booking.rs`). No self-opened tx in those adapters.
## Relevant tests
`tests/unit/pms/rust-pms-reservation.test.rs`, `tests/integration/pms/rust-pms-reservation-postgres.test.rs`, `tests/integration/pms/rust-pms-night-audit-postgres.test.rs`, `tests/unit/pms/rust-pms-front-desk.test.rs`; registered in `modules/pms/server/Cargo.toml`.
## How to extend
Add domain facts in `modules/pms/server/src/domain/`, orchestrate in `application/`, persist in `adapters/*_postgres.rs` on caller unit, export minimally from `public/`, add unit+postgres tests; grep composition callers before changing exports.
