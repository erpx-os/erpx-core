# P01 Bounds Guide — Bounded Contexts and Rust Package Migration

**Status:** `P01-OWN` = `done` in [queue.json](../queue.json) means this plan was delivered; it does not confirm that new crates exist or that the runtime works. · The document baseline is `d1f9fee6ee1be2b888a6421271c0c0aa555f23da` in queue.json; `b0b7373957` was HEAD at drafting time, not the register baseline. · References: [architecture.md](../architecture.md) [README.md](../README.md) [words.md](words.md) [ADR-052](../../../adr/ADR-052-rust-backend-and-domain-aligned-frontend.md) [ADR-058](../../../adr/ADR-058-module-first-workspaces.md)

## 1. Bounded Context (DDD) — one owner, one write authority

| Context | Deciding owner | Data changed atomically | Prohibited |
|---|---|---|---|
| POS | Cash sales, tables/drawers, bills, payment collection | POS bill + payment status + idempotency command id | Posting to Finance itself, or deciding PMS room availability |
| Finance | Ledger, tax, periods, posting | journal + balances + posting status | Editing source stock/bills, or approving refunds |
| PMS | Reservations, stays, guest accounts, room/service charges | guest account + stay charges + stay status | Taking cash for POS, or posting accounts itself |
| Cross-context | Inventory / Identity·Access | Owner stock / Holding·Company·Branch·permissions | Writing another owner's tables; calling tables directly |

- Separate permissions from pricing rules: Identity·Access and the Holding/Branch policy setters decide grants and permitted price ceilings; PMS decides only stay charges within that ceiling. Never use stale data to decide permissions in place of the permission owner.
- This table is the P01-OWN owner table for POS/Finance/PMS within this plan's scope only. · Central names follow [words.md](words.md) and [CONTEXT-MAP.md](../../../../CONTEXT-MAP.md); where words.md has no row yet, treat this table as authoritative within P01-OWN scope and update the core vocabulary in the same work when names or owners change. · People/HR owns Position per words.md, not Business Role.
- Vocabulary follows [CONTEXT.md](../../../../CONTEXT.md)/[CONTEXT-MAP.md](../../../../CONTEXT-MAP.md): Holding > Company > Branch, Product ≠ Module, one app may compose multiple contexts.
- CQRS: `commands/` changes state, checks permissions, and prevents duplicate submission; `queries/` is read-only with no hidden commands; lagging reads must show their observation time.
- Hexagonal: `domain/` holds pure rules, `application/{commands,queries,ports}`, `adapters/` for HTTP·queues·SQLx, `public/` as the single entry point for callers.

## 2. Proposed package migration (P01-OWN) — separate structural PRs from behavior PRs

| From→To | Crate name | Rationale/conditions |
|---|---|---|
| Root `Cargo.toml` (virtual) | — | `resolver=3`, `workspace.dependencies` centralizes versions, central lint/profile, Lead owns the shared file |
| `platform/contracts/` | `erpx-platform-contracts` | Shared manifest/API-version types; no SQLx·Axum·Dioxus |
| `modules/pos/contracts/` (new when a shared consumer exists) | `erpx-pos-contracts` | POS commands/results shared by UI+server; preserve N/N-1 |
| `modules/pos/server/` keeps its existing name | `erpx-pos-server` | domain/application/adapters/public stay with the owner; rename only if necessary |
| `modules/pos/ui/` | `erpx-pos-ui` | Dioxus business UI; call through the owner's contracts/public; never link server/DB into WASM |
| `modules/finance/{contracts,server,ui}` | `erpx-finance-contracts/-server/-ui` | Split under the same conditions as POS; the ledger belongs only to Finance |
| `modules/pms/{contracts,server,ui}` | `erpx-pms-contracts/-server/-ui` | e.g. `charge_room`: PMS decides and records once; POS stores the receipt reference |
| `platform/{ui,client,runtime/ui}` | `erpx-ui`, `erpx-client`; `platform/runtime/ui` is TypeScript (`@erpx/platform-runtime-ui`, no Cargo crate) | Choose the renderer at the app edge; do not mix Blitz/DOM/Native. · `platform/ui` and `platform/client` both exist today; `platform/ui` depends on `erpx-client` through its port |
| `platform/composition/` + `runtime/server/` | Existing (coordination) | Compose owner ports only; no new business rules; do not pull a renderer into the backend |
| `products/<id>/ui/` + `apps/<id>/src/{main,launch}.rs` | `erpx-<product>-product-ui`, `erpx-<app>-app` | Thin entry point; the same product UI for standalone+Shell |

- P01-OWN register entry per migration: old→new path/crate, rationale, consumers inside and outside the workspace, permissions, before/after results, and rollback method; preserve published product/event/permission.
- POS→PMS example: POS sends `charge_room(1,500)` → PMS validates the stay and records it once → Finance posts when POS confirms payment received. Without PMS, disable the room-charge feature; keep normal sales.

## 3. Dependency direction (allowed → prohibited)

| Caller | May depend on | Must not |
|---|---|---|
| ui (POS/Finance/PMS) | Its own contracts/public, `platform/ui`, `platform/client` (port) | SQLx, server, peer tables, filesystem |
| server domain | Its own values+rules | UI·HTTP·DB·time/network side effects |
| application | domain + declared ports | Real transport, another owner's private state |
| adapters/composition | ports + shared runtime | Bypassing write authority for peer tables, new business rules |
| enterprise (separate repo) | Community public API | Community private DB, reverse dependencies |

- Structure: `apps→products/ui→modules/ui→(contracts/public)→modules/server→composition`; no app imports another app's internal code directly. · `platform/client` (`erpx-client`) exists and `platform/ui` already depends on it; UI still must not link server or database code into WASM.
- Reuse existing code first; consolidate duplicates in the owner module before creating a central crate/trait; move centrally only when multiple callers change for the same reason (money: units/decimals may be shared; tax/cash rounding remains per rule).

## 4. Rollback

- Structural migration: revert only the structural PR (paths+crate names+manifests) without touching behavior/migrations; data: never roll back schema silently — use a new migration only.
- If a migration affects behavior: stop dependent work; compare affected paths against both parents (per README M00); fix narrowly first; do not reset a shared branch.
- Verify all callers before deleting the old copy; measure copies/dependencies/edit points before and after; if per-app conditions must be added until single ownership is lost, split it back out.

## 5. CI checks (P01 only; do not run the whole workspace)

- Structure: `cargo metadata` matches the plan, `structure:check` + inventory diff per README, no WASM pulling in the server (editing one UI point must not compile the Finance/PMS server).
- Contracts: test N/N-1, unauthorized/cross-company/duplicate submission idempotency, success results+error types, queries do not change state.
- Cache/build: `cargo build --timings` separating Fresh/Compiling, record SHA+actual commands, stale results are not evidence of a fresh install, separate targets by checkout/OS/CPU/toolchain.

**Limitations:** `done` in [queue.json](../queue.json) means the P01-OWN plan document was delivered; it does not by itself confirm that every proposed crate exists, that an app works, or that the new runtime is ready; runtime changes begin in P03 per [README.md](../README.md). · Separate evidence from a structural PR is required before the migration counts as complete.
