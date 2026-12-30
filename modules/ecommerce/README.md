# Ecommerce

## Purpose
- Company storefront channels/listings catalog, channel/listing drafts, retitle, review transitions, and cart/checkout facts (`modules/ecommerce/server/src/lib.rs`).

## Business owner
- Ecommerce owner in `modules/ecommerce/server/`; callers in `platform/composition/src/ecommerce.rs`, `platform/composition/src/ecommerce_listing.rs`, `platform/composition/src/ecommerce_route.rs`; UI in `modules/ecommerce/ui/src/components/ecommerce-console.tsx`.

## Feature map
- Catalog reads: `server/src/application/catalog.rs` over `domain/catalog.rs` channel/listing rows.
- Drafts and review: `server/src/application/channel.rs`, `server/src/application/listing.rs`, `server/src/application/review.rs` with `domain/channel.rs`, `domain/listing.rs`, `domain/review.rs` (activate/publish/reject/retire).
- Cart/checkout wave2: `domain/cart.rs`, `domain/checkout_derivation.rs`, `application/wave2.rs`; sales-order creation and Finance quoting stay other-owner ports with typed id/version inputs.

## Public interfaces
- `server/src/public/mod.rs` is the supported Rust surface; representative entries `create_channel` in `server/src/application/channel.rs`, review/catalog/wave2 use cases, HTTP adapters in `server/src/adapters/ecommerce_http.rs` and `server/src/adapters/ecommerce_cart_http.rs`.

## Dependencies
- `erpx_platform_shared_server::public` types/errors; Postgres adapters in `server/src/adapters/command.rs` and `server/src/adapters/wave2_postgres.rs`; retained TypeScript in `server/src/domain/commerce.ts` / `server/src/adapters/ecommerce.ts` — see those files, not a duplicated inventory.

## Business invariants
- Company-scoped rows; `domain/actor.rs` requires live `ecommerce` module context, read `commerce.read`, write `commerce.sales`, and review `commerce.approve` with Company assignment only (no branch/department).
- Review is independent of creator except retire by creator; exact expected-version CAS; reason and hash bounds in `domain/review.rs` / `domain/command.rs`; idempotent receipt replay, hash-conflict rejection, and readback validation before return.

## Transaction boundaries
- This module opens no transaction: the caller's serializable Holding transaction is the unit (`server/src/adapters/command.rs` checks in-transaction and `serializable`); draft/review insert, receipt, audit, outbox, and readback commit atomically there; catalog queries read on the caller transaction.

## Relevant tests
- No `server/tests/` directory; inline tests in `server/src/adapters/native_checkout_detail/http.rs`, `server/src/adapters/native_listing_detail/*`, `server/src/adapters/ecommerce_read_tail_r32.rs`, and domain/application modules.

## How to extend
- Add short business-named `domain/<feature>.rs` facts and `application/<feature>.rs` use case, port in `server/src/application/mod.rs`, adapter under `server/src/adapters/`, export via `server/src/public/mod.rs`, then wire the composition caller; UI mirrors the same feature name under `modules/ecommerce/ui/src/`.
