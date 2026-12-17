# Roadmap

> **Status: In progress.** Sequencing follows dependency, not calendar dates. No due dates are promised on this page. The task register in this repository is the engineering source of truth, and its generated views are snapshots that must be rechecked before quoting.

The public roadmap mirrors the delivery phases from the Foundation baseline through release readiness. The organization project is the ERPX Community Roadmap for `erpx-os/erpx-core`, with milestones mirroring each phase below. GitHub status alone never certifies completion. Progress is reported in five separate dimensions: implementation, verification, release readiness, migration, and Next.js retirement.

## Phases

| Phase | Aim |
| --- | --- |
| M00 Foundation baseline | Integrate the current tree with auditable source revisions, conflict ownership, and remote verification. A development baseline, not production acceptance. |
| P00 Discovery baseline | Record the merged baseline and trace it back to migration evidence. |
| P01 Project structure | Organize the repository hub, the single Rust workspace, vocabulary and boundaries, branch rules, and the Community and Enterprise split. |
| P02 Contracts | Fix the shared contracts for installation, authorization, data, transactions, UI, AI extensions, operations, and testing before product work fans out. |
| P03 Runtime transition | Establish the Rust and Dioxus base, prove the development workspace from a fresh clone, and verify rendering with automatic fallback. |
| P04 Shared base ready | Bootstrap the first administrator, prove role-based Tiles and Inbox with deep links, and test standalone, server, and LAN modes. Product implementation waits for reviewed readiness evidence. |
| P05 Products and Next.js exit | Deliver each product family through scope, standalone use, Shell integration, correctness, and release review, then retire legacy routes only after replacements are proven. |
| P06 Cross-server operation | Prove pairing, delegated field policies, offline reconciliation, rollback, idempotent recovery, and permanent separation rehearsals. |
| P07 Extensions and AI | Verify additive menus with schema and synthetic data, impact-based approval, protected Core, and simulated billing. |
| P08 Release readiness | Produce the readiness matrix, install and upgrade results, restore evidence, release notes, and known issues. Record an approval decision per product. Readiness never infers release authorization. |

## How to read status

- A task marked done in the register means its reviewed scope passed its own criteria. It does not certify a whole product or a release.
- Work in review is not done. Waived items stay visible and are never counted as done.
- Deferred verification, including broad suites and final CI, stays pending until the final gate. Pending is never reported as passed.
- Migration progress, engineering verification, and Company release acceptance are three different claims. This site keeps them separate.

For live state, read `docs/status/foundation/queue.json` and the generated `docs/status/foundation/progress.md` in this repository, and recheck them at the revision you care about. For the public summary, only approved Community fields may be published, after rechecking against the register.

## Community participation

New community requests enter triage before becoming approved engineering work. Ready items labelled `good first issue` or `help wanted` are for contributors only when the register shows them unclaimed. See [Contributing](contributing.md) before starting.
