# Architecture Decisions

> **Status: Index.** Decisions retain their identifiers and original rationale. Implementation acceptance is recorded separately from the decisions themselves. A retained decision does not mean its runtime is built or verified.

Architecture decision records (ADRs) live in `docs/adr/` in this repository. The index there records the current disposition of every decision, including which parts are retained, superseded, amended, or retained only for the legacy runtime during migration.

## Current reading order

On the Foundation branch, read in this order:

1. ADR-059, Dioxus Foundation: the Dioxus foundation direction over the earlier domain-aligned frontend decision.
2. ADR-052, Rust backend and domain-aligned frontend: the Rust modular monolith direction.
3. ADR-051, Holding addresses: holding addresses and workspace paths.
4. ADR-050, Apps and Work: the apps feed and work retirement.
5. ADR-049, Independent apps: product app workspaces and development verification, where not superseded.

Current direction in one line: ADR-059 over ADR-052. ADR-020 and ADR-024 describe the retained Next.js runtime during migration, not the target stack. Historical decisions keep their original text, and supersession notices identify the parts that no longer govern development.

## Decisions worth knowing first

| Decision | Current disposition |
| --- | --- |
| ADR-001 Holding isolation | Retained. Routing superseded by ADR-023. Customer-hosted activation remains a separate architectural target. |
| ADR-003 No long-term dual writes | Retained. Apply the current owner contract. |
| ADR-004 Universal expiring RBAC | Retained. Apply the current owner contract. |
| ADR-011 Customer-hosted data plane and outbound agent | Architectural target. No current customer-agent runtime acceptance. |
| ADR-020 Next.js App Router stack | Retained only for legacy routes during migration. Target is ADR-052 and ADR-059. |
| ADR-035 and ADR-036 File storage | Configured file storage remains current. Content and configuration stay separated. |
| ADR-052 Rust backend | Current backend direction, under ADR-059 for the frontend. |
| ADR-059 Dioxus Foundation | Current foundation direction. Runtime evidence starts with rendering verification, not with this contract. |

This table is a summary. The index in `docs/adr/README.md` governs, with a per-decision disposition for every record from ADR-001 onward. Numbering has gaps, so never infer a count from the highest number.

## How decisions change

Material decisions go through a proposal and, when the tradeoff qualifies, a new ADR. Ordinary pull requests target the development line without authorizing deployment, publication, or history replacement. Governance, including the maintainer-led model and decision routes, is recorded in `docs/community/GOVERNANCE.md`.

See [Architecture](architecture.md) for how the current decisions compose into boundaries.
