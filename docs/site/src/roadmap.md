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

## Current state

State below is read from `docs/status/foundation/queue.json` at source revision `553be661c898b77fb7499aefaf4a3b6e56b6ac60` on branch `codex/erpx-dioxus-foundation`. Recheck that register at the revision you care about before quoting any of it. No completion percentage and no status badge is shown on this page, because the register reports task states, not earned credit.

- Queue tasks in total: 141. Of those, 43 are `done`, 83 are in `review`, 7 are `in_progress`, 6 are `planned`, 1 is `blocked` (`P03-QUALITY`) and 1 is `waived` (`M00-CHECK`). Work in `review` is not done, and a `waived` item is never counted as done.
- Product families in P05: 18 families, 90 product tasks. The 18 scope tasks are `done`; the other 72 product tasks (standalone use, Shell integration, correctness, release review) are in `review`. No family is complete on this evidence.
- Shared base in P04: 1 task `done`, 3 in `review`. `P04-READY`, which certifies the shared base for per-app teams, is still in `review`, so that certification has not been recorded yet.
- Next.js exit track: 5 tasks, none `done` — 1 `in_progress` (the exit map) and 4 `planned`. Legacy routes remain in the tree until a tested replacement is proven per surface, so the remaining dependency count is unknown from the register alone.
- Release readiness in P08: 4 tasks, none `done` — 2 in `review`, 1 `in_progress`, 1 `planned`. No product has a recorded release approval in this register, and development completion never implies release approval.

At module-server level, every module server tree has been audited at this revision, and the following areas ship with focused tests: Finance, Sales, Supply, Assets, Projects, People, Recruit, Learn, Support, Service, Legal, Manufacturing, IT, CRM, Customer, POS, PMS, Apps, Commerce, Files, Collaboration, Brand, Benefits, Ecommerce, Learning, Procurement, Planning, Operations, Organization, Records, Quality, Talent, Commercial, Maintenance, Manage, Marketing, Platform Administration, Customer Authority and Work Projection. A server shipping with focused tests is implementation evidence for that server only. It does not close the family's P05 product steps, which stay in `review` until the lead reviews and closes them.

Remaining work at this revision:

- Files pre-existing failures remain open; their count is unknown from the register, which has no test-failure field.
- Finance has 18 remaining runtime failures. That counts runtime test failures, not queue tasks.
- Composition pool wiring remains open.
- Operator runtime remains open.
- `P04-READY` remains in `review`.
- GitHub Pages enablement for this public site is not recorded in the queue, so its state is unknown from the register alone.
- The fifteen named views of the public GitHub project are maintainer work in the GitHub web UI. This repository records the procedure for them; whether each view already exists in the live project is unknown from the register until a maintainer creates and verifies it there.

Verification across the whole register is unknown from the queue alone, because the register has no verification field. Broad test sweeps and the final CI gate are deferred by policy until late P08. A pending or missing hosted result is never reported as passed.

## How to read status

- A task marked done in the register means its reviewed scope passed its own criteria. It does not certify a whole product or a release.
- Work in review is not done. Waived items stay visible and are never counted as done.
- Deferred verification, including broad suites and final CI, stays pending until the final gate. Pending is never reported as passed.
- Migration progress, engineering verification, and Company release acceptance are three different claims. This site keeps them separate.

For live state, read `docs/status/foundation/queue.json` and the generated `docs/status/foundation/progress.md` in this repository, and recheck them at the revision you care about. For the public summary, only approved Community fields may be published, after rechecking against the register.

## Community participation

New community requests enter triage before becoming approved engineering work. Ready items labelled `good first issue` or `help wanted` are for contributors only when the register shows them unclaimed. See [Contributing](contributing.md) before starting.
