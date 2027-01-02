# Ecommerce

## Purpose
- Company storefront channels/listings catalog, channel/listing drafts, retitle, review transitions, and cart/checkout facts (`modules/ecommerce/server/src/lib.rs`).

## Business owner
- Ecommerce owner in `modules/ecommerce/server/`; callers in `platform/composition/src/ecommerce.rs`, `platform/composition/src/ecommerce_listing.rs`, `platform/composition/src/ecommerce_route.rs`; UI in `modules/ecommerce/ui/src/components/ecommerce-console.tsx`.

## Feature map
- Catalog reads: `server/src/catalog/application/catalog.rs` over `catalog/domain/catalog.rs` channel/listing rows.
- Drafts and review: `server/src/channel/application/channel.rs`, `server/src/listing/application/listing.rs`, `server/src/review/application/review.rs` with `channel/domain/channel.rs`, `listing/domain/listing.rs`, `review/domain/review.rs` (activate/publish/reject/retire).
- Cart/checkout wave2: `cart/domain/cart.rs`, `checkout/domain/checkout_derivation.rs`, `checkout/application/wave2.rs`; sales-order creation and Finance quoting stay other-owner ports with typed id/version inputs.

## Public interfaces
- `server/src/public/mod.rs` is the supported Rust surface; representative entries `create_channel` in `server/src/channel/application/channel.rs`, review/catalog/wave2 use cases, HTTP adapters in `server/src/http/adapters/ecommerce_http.rs` and `server/src/cart/adapters/ecommerce_cart_http.rs`.

## Dependencies
- `erpx_platform_shared_server::public` types/errors; Postgres adapters in `server/src/channel/adapters/command.rs` and `server/src/checkout/adapters/wave2_postgres.rs`; retained TypeScript in `server/src/domain/commerce.ts` / `server/src/adapters/ecommerce.ts` — see those files, not a duplicated inventory.

## Business invariants
- Company-scoped rows; `shared/domain/actor.rs` requires live `ecommerce` module context, read `commerce.read`, write `commerce.sales`, and review `commerce.approve` with Company assignment only (no branch/department).
- Review is independent of creator except retire by creator; exact expected-version CAS; reason and hash bounds in `review/domain/review.rs` / `shared/domain/command.rs`; idempotent receipt replay, hash-conflict rejection, and readback validation before return.

## Transaction boundaries
- This module opens no transaction: the caller's serializable Holding transaction is the unit (`server/src/channel/adapters/command.rs` checks in-transaction and `serializable`); draft/review insert, receipt, audit, outbox, and readback commit atomically there; catalog queries read on the caller transaction.

## Relevant tests
- No `server/tests/` directory; inline tests in `server/src/checkout/adapters/native_checkout_detail/http.rs`, `server/src/listing/adapters/native_listing_detail/*`, `server/src/read_tail/adapters/ecommerce_read_tail_r32.rs`, and domain/application modules.

## How to extend
- Add short business-named `<feature>/domain/<feature>.rs` facts and `<feature>/application/<feature>.rs` use case, port in `server/src/shared/application.rs`, adapter under `server/src/<feature>/adapters/`, export via `server/src/<feature>/public/` and `server/src/public/mod.rs`, then wire the composition caller; UI mirrors the same feature name under `modules/ecommerce/ui/src/`.
