# P01-BRANCH: Git Branch Structure after Foundation Integration

For current Foundation execution follow the [parallel work and final CI policy](../../../../GOAL.md#parallel-work-and-final-ci-policy). The lead pushes each reviewed milestone with `[skip ci]` and verifies its remote SHA. Use focused checks until the integrated P08 candidate, then push the final verified candidate without the skip marker. Earlier CI and push procedures are historical.


Register status: `P01-BRANCH` = `done` in [queue.json](../queue.json) means this design document was delivered; it does not confirm that the new runtime or a separate branch has started work.
Document reference baseline: `codex/erpx-dioxus-foundation` baseline `d1f9fee6ee1be2b888a6421271c0c0aa555f23da` in [queue.json](../queue.json) and [README](../README.md) · Architecture principles in [architecture.md](../architecture.md) · `b0b7373957` in [boundaries.md](boundaries.md) was HEAD at drafting time, not the register baseline and not the default for a new grant.

Decision authority for work on this branch has a single source: [queue.json](../queue.json), the Foundation section of [AGENTS.md](../../../../AGENTS.md), and a written grant from the Muse Ember 1.1 lead. · Integration into `codex/erpx-dioxus-foundation` is by lead fast-forward only. · The legacy Rust migration register is historical evidence only; never claim work, edit that register, or assert rights over this branch from it. · Where handoff steps in other documents conflict with a grant or queue.json, the grant and queue.json prevail.

## 1. Planned branch structure

| Branch | Starts from | Owner | Permitted work |
| --- | --- | --- | --- |
| `codex/erpx-dioxus-foundation` | Full SHA in the grant (current HEAD confirmed by the lead, not automatically the old baseline) | Muse Ember 1.1 lead only | Lead fast-forward integration only, shared contracts, composition, root Cargo, CI |
| `codex/dioxus-<app>` | The single full SHA the foundation grant assigns to that app | App team holding a grant | Work in `modules/<owner>/`, `products/<id>/ui/`, `apps/<id>/` within the reserved scope |

- Never create a branch by guessing a SHA; never merge, push, force-push, or edit the central register without a lead grant.
- Each writer has one path and resource set per task; paths must not overlap work in progress elsewhere.
- Separate structural-migration PRs from behavior-change PRs, for reviewability and clean rollback.
- These shared resources each have a single writer and must be reserved separately: root `Cargo.toml`/lockfile, `platform/composition/`, shared contracts, gateway, migration track, CI, and the Foundation register.

## 2. Parallel-writer rules

1. The lead issues a written grant: task ID in [queue.json](../queue.json), target branch, full starting SHA, files and resources that may be edited, files that must not be touched, check commands, return conditions, and integration method — lead fast-forward only.
2. Parallel work must have non-overlapping files and resources; if several scopes must change together, the lead coordinates the joint work and reserves a single writer.
3. Expiring rights never transfer automatically; never guess an owner and never start work without a grant.
4. Recorded external WIP belonging to others must be preserved; never delete or overwrite it to do your own work.
5. Return actual results: base SHA, files changed, check commands and results, cases not yet checked, and the next step that can be taken immediately.

## 3. Conflicts and resolution

| Case | Practice |
| --- | --- |
| Two writers request the same file | Grant only one writer; the other reads the new revision and chooses a non-overlapping scope |
| Different files but the same migration track/root Cargo | Suspend the colliding scope first; wait for the lead to assign the shared-resource writer |
| Register data changes during work | Stop editing conflicting files; read the new authoritative revision, re-scope, then resume |
| A writer disappears after recording a draft | Keep the draft and WIP; check prior activity before assigning a successor; never transfer rights by timer |

## 4. Rollback

1. If foundation integration introduces a regression, stop dependent work immediately and compare only affected paths against both merge parents.
2. Use a focused fix first; keep prior evidence and check results separate from the new round's results.
3. If a full rollback is authorized, revert the merge against one parent as a separate PR and retest the following work.
4. Never `reset` a shared branch and never roll back data implicitly; data rollback requires separate work and rights.

## 5. Test examples (planning examples; use to check before starting real work)

```bash
git rev-parse HEAD
git diff --name-only <base-sha>...HEAD
git merge-base HEAD codex/erpx-dioxus-foundation
```

Results must match the full SHA in the grant; changed files must lie within the reserved scope; and the merge base must equal the SHA in the grant.

| Example | Expected result |
| --- | --- |
| Two writers request `modules/pos/ui/` at once | Approve one; the other moves to a non-overlapping scope |
| POS UI and Finance edited in different files but collide on the lockfile | Suspend the lockfile portion; the lead is its sole writer |
| Per-app work starts from a different base SHA | `merge-base` check does not equal the grant SHA: stop and request a new base |
| HEAD has moved beyond baseline `d1f9fee6` | Use the full SHA in the grant as the deciding base; do not treat the old baseline as current HEAD |

## 6. Minimum handoff record

```text
Task ID in queue.json / full SHA in grant / target branch / writer / reviewer
Files that may be edited / files that must not be touched / reserved shared resources
Check commands / actual results / cases not yet checked
Integration method: lead fast-forward only / blocker / return method / one next step
```

Plan references: [README](../README.md) · [architecture.md](../architecture.md) · [queue.json](../queue.json) task `P01-BRANCH` · [AGENTS.md](../../../../AGENTS.md) · [production-plan.md](../../../production-plan.md)
