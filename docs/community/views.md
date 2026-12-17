# ERPX Community Roadmap — project views

This document is the maintainer procedure for the fifteen named views of the
public [ERPX Community Roadmap](https://github.com/orgs/erpx-os/projects/1)
project (`erpx-os` project 1, linked to `erpx-os/erpx-core`).

It records what a maintainer must create by hand in the GitHub web UI. It does
not claim that any view listed here already exists. GitHub Projects views are
UI-only objects: they cannot be created or updated through the repository, the
GitHub CLI project commands used by the sync loop, or
[`sync.py`](../../scripts/community/sync.py). The sync tool manages
milestones, issues and fields only. Never fabricate that a view exists, and
never report progress from a view — the engineering source of truth remains
[`queue.json`](../status/foundation/queue.json), and the five-dimension counts
live in [progress.md](progress.md).

State at source revision `553be661c898b77fb7499aefaf4a3b6e56b6ac60` on
branch `codex/erpx-dioxus-foundation`: this document remains procedure
only. The queue at that revision has no task that records view creation,
so whether any of the fifteen views exists in the live project is
unknown from this repository until a maintainer opens the project,
creates the missing views, verifies each one renders its intended
items, and records the date and creator in the handoff. Do not treat
the names below as existing views in the meantime, and do not derive
any progress count from them. GitHub Pages enablement for the public
site is separate maintainer work and is likewise unknown from the
queue at this revision.

## Before creating any view

1. Sign in as a maintainer with write access to the `erpx-os` organization
   project. Contributors and workers never create or rename views.
2. Open [project 1](https://github.com/orgs/erpx-os/projects/1) and confirm
   the title is "ERPX Community Roadmap" and that `erpx-os/erpx-core` items
   are linked. If the project is missing or has a different title, stop and
   reconcile with the lead instead of creating a replacement under a personal
   account.
3. Open the project settings and read the live field list first. A prior
   recording listed 29 fields at creation, including a seven-state
   `Status`, `Priority`, `Phase`, `Product`, `Work Type`, `Risk`,
   `Implementation Status`, `Verification Status`, `Release Readiness`,
   `Migration Status` and `Stable Task ID`; that recording is not live
   proof, so recheck it against the settings now. Use the field and option names exactly as they appear in
   the live settings when you build filters. If a field or option below does
   not exist, fix the field first through the normal sync loop or stop and
   ask the lead — do not invent a look-alike field in a view.
4. Create views with the `+` button next to the existing view tabs, choose
   the layout named for each view below, set the name exactly as written,
   then apply the grouping, filtering and sorting described. Save after each
   change; GitHub saves view configuration from the configure panel, not from
   the filter bar alone.
5. After all fifteen views exist, open each one once, confirm it renders the
   intended items, and state in the handoff which views were created, on
   which date, and by whom. Until that check happens, every name below is a
   target name, not an existing view.

Filters in this document are written as field-and-value intent. In the UI,
pick the field from the filter builder and pick the value from its list;
type a filter only with the exact syntax the builder shows for that field.
Do not filter on free text such as a phase code typed into search.

## Roadmap views

### 1. Roadmap — All phases

Purpose: the whole M00 and P00 to P08 sequence in dependency order.

1. Add a view named `Roadmap — All phases` with the **Roadmap** layout.
2. Set the date field to the project's milestone or date field only if the
   live project has one with real values. The Foundation plan sequences
   phases by dependency, not by calendar date, and milestones carry no due
   dates, so leave dates empty rather than inventing them.
3. Group or order by `Phase` in the order M00, P00, P01, P02, P03, P04, P05,
   P06, P07, P08 and the Community preparation work. If the Roadmap layout
   cannot order groups, keep this view as a milestone timeline and rely on
   view 5 for phase order.

### 2. Roadmap — Product families

Purpose: the eighteen P05 product families and their five-step order.

At source revision `553be661c898b77fb7499aefaf4a3b6e56b6ac60` the queue
carries eighteen P05 families (Apps, Assets, CRM, Customer, Finance,
IT, Learn, Legal, Manufacturing, People, PMS, POS, Projects, Recruit,
Sales, Service, Supply, Support), each with a scope task closed and its
four later steps in `review`. That is a queue statement about product
steps only; several module servers outside those families also ship
with focused tests at this revision (see [progress.md](progress.md)),
and they must not be folded into this view as closed product steps.

1. Add a view named `Roadmap — Product families` with the **Roadmap** layout.
2. Filter to `Phase` = P05.
3. Group by `Product`, using the live `Product` option names exactly as
   they appear in project settings; the family names above are queue
   names, so confirm the mapping in the UI instead of inventing
   look-alike options. Each family stays in its own lane; do not merge
   families into one bar, because each family closes only through its own
   scope, standalone, Shell, correctness and release-review steps.

### 3. Roadmap — Next.js exit track

Purpose: the separate retirement track, kept apart from the product totals.

1. Add a view named `Roadmap — Next.js exit track` with the **Roadmap**
   layout.
2. Filter to the items whose `Stable Task ID` is in the `P05-EXIT-NEXT`
   family, or to the exit parent issue if the live fields group it that way.
   Confirm the grouping against [`mapping.json`](mapping.json) before saving.
3. Do not add the exit items to view 2; the goal weights the exit track
   separately from the products.

### 4. Roadmap — Community contributions

Purpose: work a community contributor may pick up without private knowledge.

1. Add a view named `Roadmap — Community contributions` with the **Roadmap**
   layout, or a Table layout if the live project has no usable date values.
2. Filter to items labelled `good first issue` or `help wanted`.
3. Exclude any item the queue shows as claimed or in progress. An item
   leaves this view when it is claimed, not when someone merely opens it.

## Board views

### 5. Board — Status board

Purpose: day-to-day movement across the seven-state `Status` field.

1. Add a view named `Board — Status board` with the **Board** layout.
2. Group columns by `Status` using every live option, in the live order.
3. Do not rename or remove a column to make the board look finished. A card
   in a later column is a claim by the person who moved it, not evidence.

### 6. Board — Ready to pick up

Purpose: unclaimed work a contributor may start.

1. Add a view named `Board — Ready to pick up` with the **Board** layout.
2. Filter to `Status` = the live option that means ready, and labelled
   `good first issue` or `help wanted`.
3. Cross-check against [`queue.json`](../status/foundation/queue.json):
   actively claimed work is never shown as available, even if its project
   status was not updated.

### 7. Board — In progress

Purpose: claimed work currently being executed.

1. Add a view named `Board — In progress` with the **Board** layout.
2. Filter to `Status` = the live option that means in progress.
3. Sort within each column by `Priority`. Leave assignees and claims to the
   issues themselves; the board does not assign work.

### 8. Board — Blocked, waived and at risk

Purpose: everything that must stay visible instead of being hidden.

1. Add a view named `Board — Blocked, waived and at risk` with the **Board**
   layout.
2. Filter to `Status` = the live blocked option, or `Risk` = the live
   high-risk option. Waived queue tasks stay visible in the parent issue
   checklist and must never be filtered out of the project to look clean.
3. Name the blocker on the issue itself. This view only surfaces it.

### 9. Board — By product family

Purpose: one column per P05 family plus the shared phases.

1. Add a view named `Board — By product family` with the **Board** layout.
2. Group columns by `Product`, then by `Phase` if the live layout allows a
   second grouping. Families with no items show an empty column; that is
   honest, not a configuration error.

### 10. Board — By priority and work type

Purpose: sequencing help for a maintainer refilling lanes.

1. Add a view named `Board — By priority and work type` with the **Board**
   layout.
2. Group columns by `Work Type` and sort groups by `Priority`.
3. Do not use this view to reprioritise work: priority changes are reviewed
   queue decisions first, then synced, never made only in the UI.

## Readiness views

### 11. Readiness — Implementation

Purpose: implementation state, kept separate from verification.

1. Add a view named `Readiness — Implementation` with the **Table** layout.
2. Show `Stable Task ID`, `Phase`, `Product`, `Implementation Status`,
   `Status` and `Priority`. Sort by `Phase`, then `Stable Task ID`.
3. `review` in the queue means awaiting lead review. It must never be shown
   in this view as done.

### 12. Readiness — Verification

Purpose: verification state, kept separate from implementation.

1. Add a view named `Readiness — Verification` with the **Table** layout.
2. Show `Stable Task ID`, `Phase`, `Product`, `Verification Status` and
   `Status`. Sort by `Phase`, then `Stable Task ID`.
3. The queue has no separate verification field, so this view must not be
   filled by copying `Status`. Until a reviewed verification value exists,
   leave the column as the project defines it and say so in
   [progress.md](progress.md).

### 13. Readiness — Release readiness

Purpose: P08 readiness and approval, kept separate from development.

1. Add a view named `Readiness — Release readiness` with the **Table**
   layout.
2. Filter to `Phase` = P08, then show `Stable Task ID`, `Product`,
   `Release Readiness` and `Status`. Sort by `Product`.
3. Development completion never implies release approval in this view. A
   product with no recorded approval stays unapproved here.

### 14. Readiness — Migration and Next.js retirement

Purpose: migration state and the exit track, without hiding legacy work.

1. Add a view named `Readiness — Migration and Next.js retirement` with the
   **Table** layout.
2. Show `Stable Task ID`, `Phase`, `Product`, `Migration Status` and
   `Status`. Sort by `Phase`, then `Product`, then `Stable Task ID`.
3. Include the `P05-EXIT-NEXT` items at the end of the P05 group, labelled
   by their task IDs, so retirement is visible next to the products that
   block it. Do not claim a legacy route is retired from this view alone;
   retirement requires the exit-map evidence in
   [`../status/foundation/delivery/p05-exit-next.md`](../status/foundation/delivery/p05-exit-next.md).

### 15. Triage — Needs review and unclaimed

Purpose: the maintainer's inbox for items needing a decision.

1. Add a view named `Triage — Needs review and unclaimed` with the **Table**
   layout.
2. Filter to `Status` = the live option that means review, or to items with
   no assignee and a ready option. Sort by `Priority`, then `Risk`.
3. Work this view down only by updating the queue and syncing. Dragging a
   card here without a queue change creates drift that the next sync
   reconciliation will flag.

## Maintaining the views

- Only a maintainer creates, renames or deletes views, in the web UI, and
  records the change in the handoff. No worker, contributor or sync run
  changes views.
- Keep the fifteen names exactly as written above so documentation, handoffs
  and screenshots refer to the same view. If a view is renamed in the UI,
  update this document in the same reviewed change.
- The default views GitHub creates are not counted among the fifteen. Leave
  them or hide them per project settings; never present a default view as
  one of the named views above.
- After any field rename or option change in the project, reopen every
  affected view and repair its filters in the UI. A filter pointing at a
  renamed option silently shows nothing, which reads as "no work" and is
  wrong.
- Human-edited content outside managed sections is preserved. Views never
  override the queue: if a view and [`queue.json`](../status/foundation/queue.json)
  disagree, the queue wins and the view is fixed or restated as unknown.
