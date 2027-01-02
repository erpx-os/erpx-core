# API Reference

> **Status: Planned.** There is no published public API yet. This page will document versioned Community contracts when they ship. Until then, do not code against endpoints listed in legacy material as if they were stable.

## What will be published

Community code exposes typed contracts, not database access. Each business owner publishes inbound call points in its `public` boundary and names the outbound capabilities it requires. UI and external callers use those contracts and clients only. Business rules and approvals always remain on the owner's server.

Planned reference material, per owner:

- Command and query contracts, with permission requirements per menu, item, and field.
- Versioning and compatibility rules, including the N and N-1 guarantee for independently installed products.
- Idempotency behavior: every write carries a command ID, resubmission causes no duplicate business effect, and result reads by the same ID report the known status and last-checked time.
- Error types, so callers can distinguish denial, conflict, awaiting-result, and validation failure.

## Legacy contracts during migration

> **Status: Legacy only.** Behavior contracts and generated OpenAPI files for the current Next.js runtime live under `docs/contracts/next/` in this repository. They describe current behavior during migration. They are not the target API, and copying them into a new integration will create rework when the owner migrates.

Use legacy contracts to understand present behavior, and the owner contract in `docs/status/foundation/contracts/` for target boundaries. When an owner migrates, its published contract replaces the legacy description, and this page will link the versioned reference.

## Compatibility commitments to expect

- Publishing or changing a contract records its consumers, permissions, and test results before and after.
- Supported caller versions N and N-1 keep working through conversion at the adapter boundary. Duplicate DTO sets are not maintained.
- Extracting a shared contract type requires genuine sharing across client and server. Otherwise the type stays with its owner.

## Until the reference ships

If you need behavior today, read the owning module's contract and tests in this repository, and propose changes through the process in [Contributing](contributing.md). Do not depend on operator services, private hosts, or undocumented endpoints. Examples in this documentation use fictional data only.
