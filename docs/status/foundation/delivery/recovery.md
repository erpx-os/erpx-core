# P00-RECOVERY · Recovery Guide and Rollback Rehearsal for Base `d1f9fee6ee`

**Status** This document is an approved plan to prepare, not evidence that recovery or rollback has succeeded, and it does not cover a live installation. This work corresponds to `P00-RECOVERY`, status `done` for the rollback-base definition; rollback rehearsal execution remains unproven until §6 evidence is recorded, in [queue.json](../queue.json). See [README.md](../README.md) and [architecture.md](../architecture.md). This base is a development base the owner approved for merging code, with existing limitations recorded; it is not a certification of production quality.

## 1. Identity of the Base to Pin

| Item | Recorded value |
| --- | --- |
| Merge | `d1f9fee6ee1be2b888a6421271c0c0aa555f23da` |
| First parent (previous development base) | `fce92bf47917402423add1dfbc269c7f47158548` |
| Second parent (source merged in) | `c97eefea8b7dec6421db00f0f8a102ebe9ab3ee3` |
| Resulting tree | `a5aaebbcd70558a106405a68fad730eae76f95fb` |
| Previous local development base | `84d3a4ae99` is an ancestor of the source; recorded for history tracing only |

Before starting each time, record the real SHA of the current work separately from the table above. Never treat any one number as interchangeable with another, and never use a command that rewrites shared branch history.

## 2. What to Record Before Recovery or Rehearsal

1. Record the branch-merge result, the source base with its signed digest of the previous release, the supported major API versions, and the database schema version number, together with a reference to the private file copy. Record only these identifiers in protected evidence. Never record credentials or customer data rows.
2. Identify the data owner for each scope per the structure in architecture.md. Stop recovery work with no clear owner and send the lead to assign responsibility first.
3. Verify that the database and file copies come from the same point in time. If they differ, treat them as unusable for recovery until they are re-paired.

## 3. Data, Files, and Schema

1. Restore the database and private files together as a single set from a disposable tool. Never restore only one side and go live, because row-to-attachment relationships would be corrupted.
2. The schema history in `migrations/postgres/` is the source of truth. A destructive schema downgrade or wholesale replacement of current data is not the default in this plan.
3. After restoring data, compare representative relationships, file or search-text digests, cash totals, account totals, moving balance counts, outstanding receipts, and key totals against the pre-rehearsal values.
4. Verify that supported existing links and paths still open records the user is authorized to see, and check client versions N and N−1 under the contract guarantees.
5. Before opening restored data to the system, always apply the field-hiding rules and permanent sign-out rules to the restored data first. Never resurrect removed values through cache, late events, or restoration.

## 4. Rollback Rehearsal Steps

1. When a branch merge causes a defect, stop work depending on that part immediately. Compare affected paths against both parents and choose a targeted fix as the first option.
2. If the lead approves a full rollback, revert the merge against the first parent in a separate request, then retest all subsequent changes in a disposable environment.
3. During rehearsal, route only test traffic back to the compatible counterpart program that most recently passed checks. The live running system must not be touched.
4. Stop the rehearsal and do not promote when restoration fails, a data owner is missing, client N−1 is unsupported, policy state is stale, or financial results remain uncertain.

## 5. Once Real Writes Have Begun

1. Before recovery, block commands that could conflict, reconcile posted entries, then confirm the user's durable receipt. Replaying the same command must not post the business result twice.
2. Keep newly posted data. Corrections must be forward-only, with reconciliation records approved by an administrator. Never roll back data implicitly.
3. Record remaining differences after reconciliation and outstanding follow-up work in the evidence. Never conclude that recovery is complete while financial or permission differences remain undecided.

## 6. Evidence Required to Close P00-RECOVERY

Record the operator, environment, versions attempted and version recovered, actual test results, remaining differences, and next actions, together with the SHAs in section 1 and the checks in sections 3–4. This document defines the method only; there are no rehearsal results until the work is run and recorded in this form.

See [data management requirements](../contracts/data.md) before restoring a copy.
