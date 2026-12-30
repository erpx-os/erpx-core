# customer-authority
## Purpose
Customer authority decisions: source-bound portal access grants, duplicate review/merge, identity-change proposals, and the verified external portal proof (session, enrollment, invitation, binding, support threads) consumed by Support, Files and customer-360 portal reads (`modules/customer-authority/server/src/lib.rs`).
## Business owner
customer-authority owns access bindings, duplicate reviews, identity proposals and portal enrollment facts; Sales owns the quotation/order source, Identity Access verifies sessions, and Commerce owns purchase facts — all consumed via ports, never inferred here.
## Feature map
- Staff decisions: `access` (request/decision, 90-day window), `duplicates` (request/decision/reopen/merge), `identity` (immutable before/after proposal) in `domain/`, `application/`, `adapters/*_http.rs`.
- Reads: access sources, sales review counts, executive metric/duplicate/identity reads (`adapters/access_sources_postgres.rs`, `adapters/sales_review_counts_postgres.rs`, `adapters/executive_postgres.rs`).
- Portal lifecycle: `portal_session`, `portal_enrollment`, `portal_invitations`/`portal_invitation_delivery`, `portal_binding`, `portal_support_threads`/`portal_support_commands` (`application/portal_*.rs`).
- UI (legacy TS): `modules/customer-authority/ui/src/components/customer-portal-*.tsx`, `portal-support-*.tsx`, `support-ticket-portal.tsx`.
## Public interfaces
`pub mod public` (`modules/customer-authority/server/src/public/mod.rs`): decision types/plans, `customer_access_http_router`, `customer_duplicate_http_router`, `customer_identity_http_router`, `portal_*_router`s, `resolve_portal_customer` proof. Callers: `platform/composition/src/customer_authority.rs`, `customer_portal.rs`, `customer_portal_locks.rs`, `work_probe.rs`.
## Dependencies
Cargo (`modules/customer-authority/server/Cargo.toml`): `erpx-platform-shared-server`, `erpx-platform-runtime-server`, `erpx-commercial-server`, `erpx-identity-access-server`, `sqlx`, `reqwest`/`ring`/`sha2` (invitation tokens). Session proof: Identity Access verifies the session, this owner verifies durable enrollment in the exact Holding (`domain/portal_session.rs`).
## Business invariants
Authorization is in-domain: `AccessActor` requires unexpired context plus `commerce.read` (reads/requests), `commerce.sales` (Sales actions) or `commerce.approve` (independent decision), and Holding/Company/branch/department scope (`domain/access.rs:require_read/require_sales/require_approve`).
Access binds to exactly one approved Sales quotation/order for 90 days; nothing is inferred from following, mentions or an unverified email (`domain/access.rs`). Identity apply/reject requires an independent eligible sales manager and rechecks change + customer-master versions (`domain/identity.rs`).
Commands carry idempotency keys with conflict-on-reuse errors and version checks (`CUSTOMER_*_IDEMPOTENCY_CONFLICT`, `*_CHANGED`); portal proof never accepts a header, caller email or unverified token claim.
## Transaction boundaries
Decision/merge adapters require the caller's serializable Holding transaction and perform no commit themselves (`adapters/access.rs`, `adapters/duplicates.rs` headers); a merge repoints references inside that same transaction. Enrollment/invitation/signup/support commands likewise execute on caller-supplied connections/pools via `application/` ports — atomicity is the composition caller's, not this owner's.
## Relevant tests
`tests/unit/customer_authority/rust-customer-{access,duplicates}.test.rs`, `rust-portal-{session,enrollment,invitations,support}.test.rs`; Postgres in `tests/integration/customer_authority/rust-portal-*-postgres.test.rs`; in-crate `modules/customer-authority/server/tests/{executive,portal_binding}.test.rs`.
## How to extend
Add one decision slice: `domain/<feature>.rs` (actor gates, bounds, operation constant like `customer.access.request`) → `application/<feature>.rs` (command/query over repository ports) → `adapters/<feature>{,_postgres,_http}.rs` → re-export in `public/mod.rs` → register tests in `server/Cargo.toml` → wire only from `platform/composition/`. Keep reads side-effect free; never mint sessions, permissions or purchase state in HTTP adapters.
