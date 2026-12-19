# ERPX Community progress

> Historical snapshot. Read and update tasks only on the [ERPX Community Roadmap](https://github.com/orgs/erpx-os/projects/1). Use the Stable Task ID field to find individual tasks. Local publication is disabled.

Progress is reported in five separate dimensions: implementation,
verification, release readiness, migration, and Next.js retirement. The
dimensions are never combined into one number, and no agent percentage,
commit count or elapsed time is used as evidence. Every queue count below
comes from [`queue.json`](../status/foundation/queue.json) at source
revision `553be661c898b77fb7499aefaf4a3b6e56b6ac60` on branch
`codex/erpx-dioxus-foundation`. Re-read that file before relying on any
count here; it remains the only source of truth for queue state, and the
[public roadmap](https://github.com/orgs/erpx-os/projects/1) never
certifies completion by itself.

Queue states mean: `done` is reviewed and closed in the register,
`review` means finished work awaiting lead review and is never counted as
done, `waived` stays visible and never counts as done, and `blocked`,
`in_progress` and `planned` are open states.

## Counts by phase

| Phase | Tasks | done | review | in_progress | planned | blocked | waived |
| --- | --- | --- | --- | --- | --- | --- | --- |
| M00 | 6 | 5 | 0 | 0 | 0 | 0 | 1 |
| P00 | 4 | 4 | 0 | 0 | 0 | 0 | 0 |
| P01 | 6 | 6 | 0 | 0 | 0 | 0 | 0 |
| P02 | 8 | 8 | 0 | 0 | 0 | 0 | 0 |
| P03 | 5 | 1 | 2 | 1 | 0 | 1 | 0 |
| P04 | 4 | 1 | 3 | 0 | 0 | 0 | 0 |
| P05 products | 90 | 18 | 72 | 0 | 0 | 0 | 0 |
| P05-EXIT-NEXT | 5 | 0 | 0 | 1 | 4 | 0 | 0 |
| P06 | 5 | 0 | 1 | 3 | 1 | 0 | 0 |
| P07 | 4 | 0 | 3 | 1 | 0 | 0 | 0 |
| P08 | 4 | 0 | 2 | 1 | 1 | 0 | 0 |
| Total | 141 | 43 | 83 | 7 | 6 | 1 | 1 |

## Module server state at this revision

Every module server tree has been audited at this revision. The following
areas ship with focused tests: Finance, Sales, Supply, Assets, Projects,
People, Recruit, Learn, Support, Service, Legal, Manufacturing, IT, CRM,
Customer, POS, PMS, Apps, Commerce, Files, Collaboration, Brand,
Benefits, Ecommerce, Learning, Procurement, Planning, Operations,
Organization, Records, Quality, Talent, Commercial, Maintenance, Manage,
Marketing, Platform Administration, Customer Authority and Work
Projection.

Shipping with focused tests is implementation evidence for the owning
server. It is not a queue state: it does not close any P05 product step,
and this page derives no queue count from it. The queue counts above
remain the only task counts used here.

Remaining work at this revision, none of which is hidden inside the
counts above:

- Files pre-existing failures remain open. Their count is unknown from
  `queue.json`, because the register carries no test-failure field.
- Finance has 18 remaining runtime failures. That number counts runtime
  test failures, not queue tasks, so it is kept out of the table above.
- Composition pool wiring remains open.
- Operator runtime remains open.
- `P04-READY` remains in `review`, so the shared base is not yet
  certified for per-app teams in this register.
- GitHub Pages enablement for the public site is not recorded in the
  queue, so its state is unknown from this register alone.
- The fifteen named GitHub project views are maintainer UI work. Their
  live existence is unknown from this repository until a maintainer
  creates and verifies them in the project UI; see
  [views.md](views.md).

Unknown: work outside the queue, and the size of any task inside it, are
not measured by these counts. Unknown also: whether any `review` task
will pass review unchanged.

## 1. Implementation

- Closed in the register: 43 of 141 tasks are `done`.
- Awaiting review: 83 tasks are in `review`. Review is not done, so these
  tasks claim no completion credit here.
- Open: 7 `in_progress`, 6 `planned`, 1 `blocked` and 1 `waived` task; the
  waived task is `M00-CHECK` and the blocked task is `P03-QUALITY`.
- Per product family, 18 of 90 P05 tasks are `done`. Those 18 are the
  scope task of each of the 18 families. No family has a later step closed
  in the register, so no family is implemented-complete on this evidence,
  even where its module server ships with focused tests (see the module
  server state above).

## 2. Verification

Unknown from the queue alone. The register has no verification field, so
this dimension has no verified-pass count that can be derived from
`queue.json`, and none is claimed here.

What the queue does show:

- 83 tasks await lead review, including 72 P05 product tasks.
- 1 task is `blocked` on a quality gate: `P03-QUALITY`.
- 1 check is `waived`, not passed: `M00-CHECK`.

Known open failures at this revision, recorded outside the queue counts:

- Finance: 18 runtime failures remain.
- Files: pre-existing failures remain; the count is unknown from the
  register.

Verification evidence lives with each task's record, not in a queue
field. Until a task leaves `review` through reviewed evidence, its
verification count for this dimension is unknown, not zero and not
passed. Broad test sweeps and the final CI gate are deferred by policy
until late P08, so a missing hosted result is pending, never a pass.
Focused tests shipped with the module servers listed above are evidence
for those servers only; they do not certify the linked product steps,
which stay in `review` until the lead closes them.

## 3. Release readiness

- P08 has 4 tasks: 0 `done`, 2 `review` (`P08-MATRIX`, `P08-NOTES`),
  1 `in_progress` (`P08-UPGRADE`) and 1 `planned` (`P08-RELEASE`).
- Release approval is recorded separately from development completion,
  and no P08 task is closed, so the count of products with recorded
  release approval in this register is 0.
- Operator runtime and GitHub Pages enablement remain open items at this
  revision; neither is a queue task, so neither changes that count.

Unknown: per-product readiness by version, operating system and install
mode. The matrix task is in `review`, not closed, so no product-level
readiness row is certified by these counts. Whether GitHub Pages is
enabled for the public site is likewise unknown from the queue. CI for a
final candidate has not run under the deferred-gate policy, so hosted
verification for release is unknown, not passed.

## 4. Migration

- Product migration in P05: 18 of 90 product tasks are `done`, all of
  them family scope tasks. The remaining 72 product tasks are in
  `review`: standalone use, Shell integration, correctness and release
  review for each of the 18 families.
- Runtime transition in P03: 1 of 5 tasks is `done`, 2 are in `review`,
  1 is `in_progress` and 1 is `blocked`.
- Shared base in P04: 1 of 4 tasks is `done` and 3 are in `review`,
  including `P04-READY`, so the shared base is not yet certified for
  per-app teams in this register.
- Module servers: every module server tree has been audited, and the
  areas listed in the module server state above ship with focused tests.
  This is migration implementation evidence at server level only. It
  does not close the P05 product steps for any family, and two of the
  shipped areas still carry open failures: Files (pre-existing failures,
  count unknown) and Finance (18 runtime failures).

Unknown: how many legacy routes, handlers and jobs have tested Dioxus
replacements. That mapping lives in the Foundation trace and inventory
records, not in queue task counts, so no route-retirement number is
derived here. Treating an inventory row as migrated would be wrong.

## 5. Next.js retirement

- The exit track has 5 tasks: 0 `done`, 1 `in_progress`
  (`P05-EXIT-NEXT-MAP`), and 4 `planned` (`P05-EXIT-NEXT-RUNTIME`,
  `P05-EXIT-NEXT-DEPS`, `P05-EXIT-NEXT-BUILD`, `P05-EXIT-NEXT-VERIFY`).
- Legacy Next.js routes remain in the tree during the transition, and no
  exit task is closed, so the count of retired runtimes in this register
  is 0 closed exit steps.

Unknown: the exact remaining count of active Next.js and TypeScript
runtime dependencies. The exit map must prove a replacement per legacy
surface before removal, and that proof is the in-progress map task.
Until it closes, any specific remaining-dependency number quoted from
the queue alone would be invented, so none is quoted.

## How to refresh this page

1. Re-read [`queue.json`](../status/foundation/queue.json) at the current
   checkout revision and recount every state and phase.
2. Replace each count in the table and the five sections. Keep `review`
   separate from `done`, keep `waived` and `blocked` visible, and keep
   unknowns written as unknown rather than filling them with an
   estimate. Keep test-failure numbers (such as the Finance runtime
   failures) outside the queue table, labelled as what they count.
3. Record the new source revision here, then let the lead sync the
   public roadmap in one batch and verify the remote state
   independently.
