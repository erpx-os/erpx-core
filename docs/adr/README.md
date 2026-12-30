# Architecture decisions

Current development reading order on `codex/erpx-dioxus-foundation`: [ADR-060 Feature-first architecture](ADR-060-feature-first-architecture.md), [ADR-059 Dioxus Foundation](ADR-059-dioxus-foundation.md), then [ADR-052 Rust backend and domain-aligned frontend](ADR-052-rust-backend-and-domain-aligned-frontend.md), then [ADR-051 Holding addresses](ADR-051-holding-addresses-and-workspace-paths.md), [ADR-050 Apps/Work](ADR-050-apps-feed-and-work-retirement.md), and [ADR-049 independent apps](ADR-049-product-app-workspaces-and-development-verification.md) where not superseded below. Historical decisions retain their original text; supersession notices identify the parts that no longer govern development. [README recovery](../../README.md#recovery) replaces the removed standalone cutover document.

Reviewed 2026-12-30. Decisions retain their identifiers and original rationale; implementation acceptance is recorded separately. ADR-060 supersedes only ADR-052's prescribed internal layer directories and retains ADR-058 owner placement. Current direction: ADR-059 (Dioxus foundation) over ADR-052 (Rust modular monolith); ADR-020/024 describe the retained Next.js runtime during migration, not the target stack on this branch; configured file storage: ADR-035/036; Sandbox pricing: ADR-037; manual currencies and immutable money snapshots: ADR-038.

| Decision | Current disposition |
| --- | --- |
| [ADR-001: Holding isolation](ADR-001-holding-isolation.md) | Holding isolation retained; routing superseded by ADR-023; customer-hosted activation remains a separate architectural target |
| [ADR-003: No long-term dual writes](ADR-003-no-long-term-dual-writes.md) | Retained decision; apply current owner contract |
| [ADR-004: Universal expiring RBAC](ADR-004-expiring-rbac.md) | Retained decision; apply current owner contract |
| [ADR-005: Audited global reads](ADR-005-global-read-auditing.md) | Retained decision; apply current owner contract |
| [ADR-006: Customer-approved support capabilities](ADR-006-support-capabilities.md) | Retained decision; apply current owner contract |
| [ADR-007: Stripe authority for commercial state](ADR-007-stripe-authority.md) | Stripe authority retained; offering narrowed to Sandbox by ADR-028/037 |
| [ADR-008: Operations context boundaries](ADR-008-operations-boundaries.md) | Retained decision; apply current owner contract |
| [ADR-009: Marketing and CRM boundaries](ADR-009-marketing-crm-boundaries.md) | Retained decision; apply current owner contract |
| [ADR-011: Customer-hosted data plane and outbound agent](ADR-011-customer-data-plane-agent.md) | Architectural target; no current customer-agent runtime acceptance; directory boundary amended by ADR-025 |
| [ADR-012: Governed Three-Layer Corporate Identity](ADR-012-three-layer-corporate-identity.md) | Retained decision; apply current owner contract |
| [ADR-013: Holding-plus-branch database isolation and scoped directory authority](ADR-013-holding-branch-database-and-directory-authority.md) | Holding isolation retained; Rust physical branch-pair procedures archived; directory assumptions amended by ADR-025 |
| [ADR-015: Retire n8n as an ERPX runtime dependency](ADR-015-retire-n8n-and-unify-local-runtime.md) | Retained decision; apply current owner contract |
| [ADR-017: Universal record collaboration and human-approved AI](ADR-017-universal-record-collaboration-and-human-approved-ai.md) | Retained decision; apply current owner contract |
| [ADR-018: Modular AI and separately reviewed hosted commercial offerings](ADR-018-open-source-modular-ai-and-hosted-stepper-pricing.md) | Product boundaries retained; prices superseded by ADR-028/037 |
| [ADR-019: Typed record mentions and human-reviewed field proposals](ADR-019-universal-record-mentions-and-per-module-field-ai.md) | Retained decision; apply current owner contract |
| [ADR-020: Next.js App Router stack](ADR-020-nextjs-stack.md) | Retained only for legacy Next.js routes during migration; target direction is ADR-052/059 |
| [ADR-021: Social engagement layer (ERP as social network)](ADR-021-social-engagement-layer.md) | Retained decision; apply current owner contract |
| [ADR-022: Cloudflare runtime and persistence](ADR-022-cloudflare-runtime.md) | Runtime superseded by ADR-024 |
| [ADR-023: Three-level workspace authorization and canonical slug routing](ADR-023-three-level-workspace-routing.md) | Retained decision; apply current owner contract |
| [ADR-024: Local Node.js and PostgreSQL behind Cloudflare Tunnel](ADR-024-local-postgresql-runtime.md) | Legacy Next.js runtime during migration; topology/storage amended by ADR-032/035; target stack superseded by ADR-052/059 |
| [ADR-025: Multiple identity providers and scoped identity replacement](ADR-025-multiple-identity-providers-and-scoped-replacement.md) | Retained decision; apply current owner contract |
| [ADR-026: Reviewed local access policies](ADR-026-reviewed-local-access-policies.md) | Retained decision; apply current owner contract |
| [ADR-027: Separate product, workspace and legal document identity](ADR-027-workspace-and-document-branding.md) | Retained decision; apply current owner contract |
| [ADR-028: Sandbox billing: reviewed actual costs plus Support](ADR-028-sandbox-cost-plus-support-billing.md) | Historical Support billing retained; future offering ADR-037 |
| [ADR-029: POS separates bills, fulfillment and provider settlement](ADR-029-pos-fulfillment-and-direct-charges.md) | Retained decision; apply current owner contract |
| [ADR-030: Temporary Samba directory authority on Apple Silicon](ADR-030-temporary-samba-directory-authority.md) | Retained decision; apply current owner contract |
| [ADR-031: ERPX Holding and dual authority for ERPX Management](ADR-031-erpx-holding-and-dual-authority.md) | Retained decision; apply current owner contract |
| [ADR-032: Shared local PostgreSQL cluster for ERPX environments](ADR-032-shared-local-postgresql-cluster.md) | Retained decision; apply current owner contract |
| [ADR-033: Company scoped staff Inbox events and deliveries](ADR-033-company-scoped-staff-inbox-events.md) | Retained decision; apply current owner contract |
| [ADR-034: Inherited GPO rules and atomic Position moves](ADR-034-inherited-gpo-and-atomic-position-moves.md) | Retained decision; apply current owner contract |
| [ADR-035: MinIO for file content; PostgreSQL for configuration state](ADR-035-minio-object-and-configuration-boundary.md) | Retained decision; apply current owner contract |
| [ADR-036: Canonical file sources with policy-bound links](ADR-036-canonical-file-sources-and-policy-bound-links.md) | Retained decision; apply current owner contract |
| [ADR-037: Sandbox AI Gateway and rated Holding billing](ADR-037-sandbox-ai-gateway-and-rated-holding-billing.md) | Retained decision; apply current owner contract |
| [ADR-038: Company manual currencies and immutable money snapshots](ADR-038-company-manual-currency-and-money-snapshots.md) | Retained decision; apply current owner contract |
| [ADR-039: Atomic secondary book projection](ADR-039-finance-book-projection-boundary.md) | Deferred PostgreSQL projection, reviewed openings and independently owned noncontrol book adjustments; same functional currency initially |

Historical Rust terms and dated rollout evidence in older decisions apply to that archived implementation. Use [owner contracts](../contracts/next/README.md) and [catalogue workflows](../contracts/next/catalogue.md) for current coverage, not old phase or workspace counts.

[Contract policy](../contracts/policy.md) requires a new ADR and [cutover](../../README.md#recovery) entry for a breaking interface. Unrelated documentation changes do not require schema/traceability changes. Cutover retains verified recovery refs for the removed Rust maps and plans.

- [ADR-040 — Hospitality module ownership and Guest Accounts](ADR-040-hospitality-module-ownership-and-guest-accounts.md)

- [ADR-041 — Transaction-local command assertions](ADR-041-transaction-local-command-assertions.md)

- [ADR-042 — Canonical command receipt partitions](ADR-042-canonical-command-receipt-partitions.md)

- [ADR-043 — Products, packages and host-bound identity](ADR-043-products-packages-and-host-bound-identity.md)

- [ADR-044 — Retained package history rights](ADR-044-retained-package-history-rights.md)

- [ADR-045 — Service intake case ownership](ADR-045-service-intake-case-ownership.md)

- [ADR-046 — Finance confirmation of a fully warranted Service visit](ADR-046-service-no-charge-confirmation.md)

- [ADR-047 — Source-bound worker preparation foundation](ADR-047-source-bound-worker-preparation-foundation.md)

- [ADR-048 — Ticket-bound Support Portal](ADR-048-ticket-bound-support-portal.md)

- [ADR-049 — Product app workspaces and development verification](ADR-049-product-app-workspaces-and-development-verification.md)

| [ADR-050: Apps Feed and Work retirement](ADR-050-apps-feed-and-work-retirement.md) | Accepted for development; Cloudflare retirement requires current administration access. |

- [ADR-051: Holding addresses and workspace paths](ADR-051-holding-addresses-and-workspace-paths.md) — development host identity, explicit scope and shared app namespaces.

- [ADR-052: Rust modular monolith and domain-aligned frontend](ADR-052-rust-backend-and-domain-aligned-frontend.md) — internal layout partially superseded by [ADR-060](ADR-060-feature-first-architecture.md). Owner boundaries and transaction guarantees remain in force.

- [ADR-053: Explicit PDF seed Key Usage prohibitions](ADR-053-explicit-pdf-seed-key-usage-prohibitions.md) — preserve explicit prohibitions and record the narrow legacy-oracle security exception.

- [ADR-054: Competing delta CRLs](ADR-054-preserve-proved-revocation-across-competing-delta-crls.md) — preserve independently proved revocation and record its separate legacy-oracle exception.

- [ADR-058: Module-first workspaces](ADR-058-module-first-workspaces.md)

- [ADR-059 — Dioxus Foundation](ADR-059-dioxus-foundation.md)

- [ADR-060 — Feature-first architecture and vertical use cases](ADR-060-feature-first-architecture.md)

- [ADR-061 — Additive naming and one unified CLI](ADR-061-naming-and-unified-cli.md) — short internal business names, explicit external namespaces, retained legacy names and read-only CLI scope.
