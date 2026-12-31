# POS
## Purpose
Point-of-sale registers, shifts, sales, cash movements, day close/report, kitchen, refunds, room charges, startup and Stripe payment facts for one Holding; see `modules/pos/server/src/lib.rs`.
## Business owner
Owner `pos` (`erpx-pos-server` in `modules/pos/server/Cargo.toml`); Rust callers are composition in `platform/composition/src/` (e.g. `work_probe.rs`, `pos.rs`), Commerce (`modules/commerce/server/Cargo.toml:14`; `adapters/posting_setup.rs`, `application/pos_posting_setup.rs`), and Operations (`modules/operations/server/Cargo.toml:26`; `adapters/queue_source_visibility.rs`).
## Feature map
Slices by use case under `modules/pos/server/src/{domain,application,adapters}/`: `commands.rs`, `cash_movement.rs`, `day_close.rs`, `pos_work.rs`, `stripe.rs` span all three layers; `day_report` via `domain/day_report.rs` + `application/day_report.rs` with reads via `adapters/day_report_reads.rs`/`day_report_source.rs`, startup via `domain/startup.rs` + `domain/startup_commands.rs` + `application/startup_workspace.rs` + `adapters/startup_*_pg.rs`, `front`/`images` via domain+application with `adapters/images_pg.rs`; plus read adapters (`*_reads.rs`, `read.rs`). Room charges ride `commands` (types re-exported in `public/commands.rs`) with the standalone slice at `adapters/native_room_charges/`.
## Public interfaces
Only `pub mod public` in `modules/pos/server/src/lib.rs` / `modules/pos/server/src/public/mod.rs` (`commands`, `commands_http`, `cash_movement(+_http)`, `read(+_http)`, `front`, `record_source`, startup/day/Stripe HTTP); Dioxus UI at `products/pos/ui/src/` (`lib.rs`, `port.rs` `HttpPosPort`, `screens.rs`); legacy Next routes remain at `modules/pos/ui/src/routes/holdings/[holdingSlug]/pos/` with TS client `modules/pos/ui/src/lib/workspace-command.ts`.
## Dependencies
Server deps in `modules/pos/server/Cargo.toml` (`erpx-platform-shared-server`, `erpx-platform-runtime-server`, `erpx-workflow-server`, `sqlx`); Commerce/Inventory/Finance effects are composition ports, not invented here (per `modules/pos/server/src/lib.rs`); many retained `.ts` files remain beside Rust in `src/{adapters,application,domain,public}/`.
## Business invariants
`PosActor::require_scope` in `modules/pos/server/src/domain/commands.rs` enforces expiry/scope plus per-command permission (`pos.sell`, `pos.approve`, `pos.configure`, `pos.kitchen`, `finance.approve`/`finance.write`, `pms.approve`, accounting prepare/approve, refund/payment/kitchen rights); Holding/company/branch must match the actor in adapters.
## Transaction boundaries
Adapters require the caller's serializable Holding transaction and do not commit (`require_serializable` in `modules/pos/server/src/adapters/cash_movement.rs`; `ready()` isolation check in `modules/pos/server/src/adapters/commands.rs`); composition owns commit/rollback, so cross-owner Commerce/Finance effects stay outside this crate's transaction.
## Relevant tests
`modules/pos/server/tests/` (`exact_pos_http.rs`, `exception_commands.rs`, `room_charge_commands.rs`, `startup_commands_http.rs`, `workspace_modes.rs`) and Cargo-registered `tests/unit/pos/rust-pos-commands.test.rs`, `tests/unit/pos/rust-pos-room-charges.test.rs` (`pos_room_charges`, `modules/pos/server/Cargo.toml`), `tests/unit/pos/rust-cash-movement.test.rs`, `tests/integration/pos/rust-pos-commands-postgres.test.rs`.
## How to extend
Add the use case as `domain/<feature>.rs` + `application/<feature>.rs` + `adapters/<feature>.rs` with a command/query split, export it only via `modules/pos/server/src/public/mod.rs`, wire it in `platform/composition/src/`, and register tests in `modules/pos/server/Cargo.toml`.
