# P08-MATRIX evidence · Readiness matrix skeleton by product, version, OS, and install mode

Lane: `P08-MATRIX` (evidence only). Design and CSV spec: [p08-matrix.md](p08-matrix.md) sections 1–2.
This file fills that skeleton from the live queue and family docs. It passes no cell and sets no
approval state. Development readiness and release approval stay separate throughout
([GOAL.md](../../../../GOAL.md) P08 row; `P08-RELEASE` in [queue.json](../queue.json)).

## Evidence header

```text
candidate_sha: 6777bc0fd500ca4a67e1f903b378ca71992503be   (HEAD; working tree dirty — see Blockers B2)
branch: codex/erpx-dioxus-foundation
queue: version 1.5, 141 tasks — 60 done / 66 review / 7 in_progress / 6 planned / 1 blocked / 1 waived
weighted reviewed completion (GOAL.md weights): 35.89% (recomputed below; cannot trigger final CI)
dirty tree: 158 modified paths at extraction time, including Cargo.lock; no run in this lane binds to a clean candidate
execution: queue extraction ran in the Foundation workspace container (Docker context colima-erpx-foundation,
ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1, docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace
in /workspace/erpx; ERPX_BUN_BIN=/usr/local/bin/bun, CARGO_BUILD_JOBS=1). No cargo command was run in this lane.
tester: P08-MATRIX evidence worker lane   reviewer: foundation lead (pending)   tested_at: 2026-12-18
```

Overall result: **0 of 216 cells pass; 0 fail; 216 blocked/unrun. Approval `not-submitted` for all 18 products.**
`review` and `in_progress` earn no credited cells ([GOAL.md](../../../../GOAL.md): no credit for dispatch or
pending review). Deferred verification is recorded explicitly below; nothing unverified is marked passed.

Sources read: [GOAL.md](../../../../GOAL.md); [AGENTS.md](../../../../AGENTS.md);
[queue.json](../queue.json) (recomputed in-container); generated [progress.md](../progress.md)
(corrobates the recompute row-for-row); [p08-matrix.md](p08-matrix.md);
[p08-upgrade.md](p08-upgrade.md) and [p08-upgrade-evidence.md](p08-upgrade-evidence.md);
[p08-notes.md](p08-notes.md); the 18 family docs `p05-<family>.md` listed in section 4;
[p03.md](p03.md), [p04-login.md](p04-login.md), [p04-local.md](p04-local.md),
[p04-ready-plan.md](p04-ready-plan.md), [p05-exit-next.md](p05-exit-next.md).
The inventory in [p08-matrix.md](p08-matrix.md) section 3 was taken at HEAD `9e1f5abb9fbd50ac860b3165845e5126f63ec10d`
and is stale against the live queue; section 3 below supersedes its counts, not its schema.

## 1. Blockers first, in dependency order

| # | Blocker | Live state | Cells / scope affected | Smallest unblock step |
| --- | --- | --- | --- | --- |
| B1 | `P03-QUALITY` quality gate over the shared base | `blocked` (the only blocked task in the queue) | All 216 cells stand on this base | Close the items in [p03-quality.md](p03-quality.md); lead review, then queue transition by the lead |
| B2 | Dirty working tree: 158 modified paths including `Cargo.lock` | Uncommitted at extraction | Every candidate-bound claim; catalog diagnostics in [p08-upgrade-evidence.md](p08-upgrade-evidence.md) were run on HEAD+dirty and earn 0 cells | Lead lands or shelves the tree at one chosen candidate SHA with rehearsed paths clean, then re-runs any rehearsal filter on that SHA |
| B3 | `P04-READY` shared-base certification chain | `P04-LOGIN` `done`; `P04-SHELL`, `P04-LOCAL`, `P04-READY` all `review` (0 credited until `done`) | 108 `shell` cells directly, all 216 indirectly; [GOAL.md](../../../../GOAL.md) requires reviewed `P04-READY` evidence before dispatching product implementation | Close K1/K2 in [p08-notes.md](p08-notes.md): 3 proven / 8 partial readiness rows (C1–C3 proven, C4–C11 partial; C2 proven on a HEAD-built binary on a leased database, not a from-source destination build) and no live `--load` receipt on a clean Mac |
| B4 | Native Linux AMD64 and WSL 2 measurement; renderer proof | `P03-DEV` `in_progress`; `P03-RENDER` `review` | 72 `linux` + 72 `wsl2` cells, and native-AMD64 rows inside `macos` cells; emulation timings never count as native | Repeat the clean-fork protocol natively on Linux AMD64 and WSL 2; reviewed Blitz/Web-fallback evidence per [p03.md](p03.md) |
| B5 | `P08-UPGRADE` rehearsal itself: no rows exist | `in_progress`; no CSV register file exists (spec only, [p08-matrix.md](p08-matrix.md) section 2) | All five sub-results in all 216 cells | Lead claims one cell, corrects [p08-upgrade.md](p08-upgrade.md) section 6.1 (verify plane is now auth-gated; anonymous probes cannot return `valid`), provisions an isolated PostgreSQL tools service (the `workspace` container has no `pg_dump`/`pg_restore`/`psql`), and rehearses on a clean candidate SHA |
| B6 | Own-family chain `-02`/`-03`/`-05` for every product, plus `-04` for APPS and POS | `review` ×56 across P05 products (see section 4); no `planned` product tasks remain | 12 cells per affected product | Lead review to `done` per family; `-05` must reach `done` before a product may even enter `submitted-for-review` ([p08-matrix.md](p08-matrix.md) section 1.3) |
| B7 | Sharing, offline, revocation, separation proof | `P06-OFF` `planned`; `P06-LINK`, `P06-REVOKE`, `P06-EXIT` `in_progress`; `P06-RETRY` `review` | `restore` and `data_verification` sub-results (revoked values must not resurrect via restore) | Finish `P06-LINK` pairing/field-policy definition, then the offline, rollback, revocation, and separation rehearsals |
| B8 | Next.js retirement / clean-install path | `P05-EXIT-NEXT-MAP` `in_progress`; `-RUNTIME`, `-DEPS`, `-BUILD`, `-VERIFY` `planned` | Clean-install claims inside all 216 cells; today the only release builder builds Next | Finish `-MAP` review, then retire runtimes, dependencies, and build requirements in queue order; `-VERIFY` runs only at the final gate |
| B9 | AI-menu boundary | `P07-MENU`, `P07-BILL`, `P07-ENT` `review`; `P07-REVIEW` `in_progress` | Only AI-menu claims inside cells; every product either completes P07 or records the limitation in `known_limitations` / [p08-notes.md](p08-notes.md) | Lead decision per product; never let an unbuilt AI surface silently pass or fail a cell |
| B10 | `P08-RELEASE` decisions and final CI | `P08-RELEASE` `planned`; final CI deferred by policy | All 18 approval states; certification of every cell | Terminal step only: one recorded decision per product plus the single final-CI candidate run; readiness never sets `approved` |

Unchanged hard limits corroborated in [p08-upgrade-evidence.md](p08-upgrade-evidence.md) sections 1, 6, 8:
live trust-key supply to a running host unproven; opening a catalog-installed product from the running
Shell unproven; catalog `enable` does not execute product data migrations. A cell whose product declares
a manifest migration cannot pass `upgrade_result` on catalog evidence alone.

## 2. Required gates inside every cell (schema owned by p08-matrix.md sections 1–2)

One cell is one combination of product × version relation (`N`, `N-1`) × operating system
(`macos`, `linux`, `wsl2`) × install mode (`standalone`, `shell`) at one candidate SHA.
Denominator is fixed at **12 cells per product, 216 total**, unless a row gains a justified,
reviewer-signed `not-applicable` record. Architecture (`arm64`/`amd64`), renderer
(`web-blitz`/`web-dom`/`macos-native`), and opening surface (`standalone`/`shell`/`separate-window`)
are evidence attributes inside the cell: a missing architecture stays `unrun`, never implied.

A cell passes only when all five sub-results are `pass` on the same candidate SHA, each with its
own evidence link, tester, and a different reviewer:

| Sub-result | Must show | Blocked today by |
| --- | --- | --- |
| `install_result` | Signed package installs and enables only after signature, digest, dependent-module, API-range, and migration checks; install permission separate from use permission | B3, B5, B6 (`-02`/`-03`), B8 |
| `upgrade_result` | `N-1 → N` upgrade succeeds; `N` consumer works against `N` and `N-1` providers per manifest; interrupted upgrade keeps the previously enabled version and its data | B5, B6 (`-03`), B8 |
| `restore_result` | Schema-plus-files backup taken before upgrade restores after a failed/interrupted upgrade; writes stopped until the restored set verifies read-only | B5, B7 |
| `data_verification_result` | Before/after comparison from the data owner reconciles one-to-one per command ID; revoked values do not return via cache, late events, index, or restore | B5, B6 (`-04`), B7 |
| `denial_probe_result` | `N-2` consumer, `N+1` provider, unsigned/digest-mismatched package, and missing/out-of-range dependent module each rejected before activation with a verifiable reason | B5 |

Product-level approval ([p08-matrix.md](p08-matrix.md) section 1.3) is separate: `not-submitted` →
`submitted-for-review` (needs `-05` `done`) → `ready-for-owner-review` (needs all 12 cells `pass`
or approved not-applicable, plus CORE gate, P06/P07 conditions, and final-CI entry) → `approved` /
`rejected` / `waived` only by an explicit decision record. No product has left `not-submitted`.

## 3. Queue recompute at HEAD 6777bc0f (supersedes p08-matrix.md section 3.1 counts)

Counted directly from [queue.json](../queue.json) in-container; identical to the generated
[progress.md](../progress.md) phase table (two independent reads of the same register agree).

| Phase | Done | Waived | Blocked | In progress | Review | Planned | Total |
| --- | --- | --- | --- | --- | --- | --- | --- |
| M00 | 5 | 1 | 0 | 0 | 0 | 0 | 6 |
| P00 | 4 | 0 | 0 | 0 | 0 | 0 | 4 |
| P01 | 6 | 0 | 0 | 0 | 0 | 0 | 6 |
| P02 | 8 | 0 | 0 | 0 | 0 | 0 | 8 |
| P03 | 2 | 0 | 1 | 1 | 1 | 0 | 5 |
| P04 | 1 | 0 | 0 | 0 | 3 | 0 | 4 |
| P05 products | 34 | 0 | 0 | 0 | 56 | 0 | 90 |
| P05-EXIT-NEXT | 0 | 0 | 0 | 1 | 0 | 4 | 5 |
| P06 | 0 | 0 | 0 | 3 | 1 | 1 | 5 |
| P07 | 0 | 0 | 0 | 1 | 3 | 0 | 4 |
| P08 | 0 | 0 | 0 | 1 | 2 | 1 | 4 |
| **Total** | **60** | **1** | **1** | **7** | **66** | **6** | **141** |

Weighted reviewed completion ([GOAL.md](../../../../GOAL.md) weights; fraction = reviewed `done` in group):
M00 5/6 × 5 = 4.17, P00 4/4 × 2 = 2.00, P01 6/6 × 3 = 3.00, P02 8/8 × 5 = 5.00,
P03 2/5 × 15 = 6.00, P04 1/4 × 10 = 2.50, P05 products 34/90 × 35 = 13.22, all other groups 0.
**Total 35.89%** (was 21.17% at the [p08-matrix.md](p08-matrix.md) inventory HEAD). The percentage
cannot trigger the final CI gate. Open work is 80 tasks (141 − 60 done − 1 waived).

Cell accounting at this HEAD: 216 required (108 `N` + 108 `N-1`; 108 `standalone` + 108 `shell`;
72 per operating system; 12 per product) — `pass` 0, `fail` 0, `blocked`/`unrun` 216.
No rehearsal has been run to fail, so absence of a run is never recorded as `fail`.
No readiness CSV register exists yet; the only foundation CSVs are community, crate/migration
inventories, intents, and trace files, none of which carry cell rows.

CORE gate (prerequisite row-set, not a 19th product in the 216): 3 of 9 tasks `done`.

| Task | Live status | Evidence |
| --- | --- | --- |
| `P03-CUT` | `done` | [p03.md](p03.md) |
| `P03-CAT` | `done` | [p03.md](p03.md) |
| `P03-DEV` | `in_progress` | [p03.md](p03.md) |
| `P03-RENDER` | `review` | [p03.md](p03.md) |
| `P03-QUALITY` | `blocked` | [p03-quality.md](p03-quality.md) |
| `P04-LOGIN` | `done` | [p04-login.md](p04-login.md) |
| `P04-SHELL` | `review` | [p04-shell-convergence.md](p04-shell-convergence.md) |
| `P04-LOCAL` | `review` | [p04-local.md](p04-local.md) |
| `P04-READY` | `review` | [p04-shell-convergence.md](p04-shell-convergence.md) |

Every product cell inherits this gate: sign-in, Shell opening, and install modes are not yet
certified (`done`), so no cell can be evidenced standalone or in Shell on a certified base.
Prototype evidence in [p03.md](p03.md) is real but uncredited until review closes.

## 4. Per-product skeleton: required gates and current state

Every product has the same required gates: its own `-02` (standalone use), `-03` (open in ERPX),
`-04` (correctness), and `-05` (release review) must reach reviewed `done`; then all 12 cells must
pass the five sub-results in section 2 via `P08-UPGRADE` rehearsals on one candidate SHA, subject to
B1–B10. Scope `-01` evidences row identity only, never a cell pass. Cells below read `pass` 0/12 and
approval `not-submitted` for every product, because `-02`/`-03`/`-05` are uniformly `review`
(0 credited cells) and `P08-UPGRADE` has produced no rows.

| Product | `-01` scope | `-02` standalone | `-03` in ERPX | `-04` correctness | `-05` release review | Cells | Approval | Family evidence |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| APPS | `done` | `review` | `review` | `review` | `review` | 0/12 | `not-submitted` | [p05-apps.md](p05-apps.md) |
| POS | `done` | `review` | `review` | `review` | `review` | 0/12 | `not-submitted` | [p05-pos.md](p05-pos.md) |
| PMS | `done` | `review` | `review` | `done` | `review` | 0/12 | `not-submitted` | [p05-pms.md](p05-pms.md) |
| FINANCE | `done` | `review` | `review` | `done` | `review` | 0/12 | `not-submitted` | [p05-finance.md](p05-finance.md) |
| PEOPLE | `done` | `review` | `review` | `done` | `review` | 0/12 | `not-submitted` | [p05-people.md](p05-people.md) |
| SALES | `done` | `review` | `review` | `done` | `review` | 0/12 | `not-submitted` | [p05-sales.md](p05-sales.md) |
| SUPPLY | `done` | `review` | `review` | `done` | `review` | 0/12 | `not-submitted` | [p05-supply.md](p05-supply.md) |
| ASSETS | `done` | `review` | `review` | `done` | `review` | 0/12 | `not-submitted` | [p05-assets.md](p05-assets.md) |
| PROJECTS | `done` | `review` | `review` | `done` | `review` | 0/12 | `not-submitted` | [p05-projects.md](p05-projects.md) |
| RECRUIT | `done` | `review` | `review` | `done` | `review` | 0/12 | `not-submitted` | [p05-recruit.md](p05-recruit.md) |
| LEARN | `done` | `review` | `review` | `done` | `review` | 0/12 | `not-submitted` | [p05-learn.md](p05-learn.md) |
| SUPPORT | `done` | `review` | `review` | `done` | `review` | 0/12 | `not-submitted` | [p05-support.md](p05-support.md) |
| SERVICE | `done` | `review` | `review` | `done` | `review` | 0/12 | `not-submitted` | [p05-service.md](p05-service.md) |
| LEGAL | `done` | `review` | `review` | `done` | `review` | 0/12 | `not-submitted` | [p05-legal.md](p05-legal.md) |
| MANUFACTURING | `done` | `review` | `review` | `done` | `review` | 0/12 | `not-submitted` | [p05-manufacturing.md](p05-manufacturing.md) |
| IT | `done` | `review` | `review` | `done` | `review` | 0/12 | `not-submitted` | [p05-it.md](p05-it.md) |
| CRM | `done` | `review` | `review` | `done` | `review` | 0/12 | `not-submitted` | [p05-crm.md](p05-crm.md) |
| CUSTOMER | `done` | `review` | `review` | `done` | `review` | 0/12 | `not-submitted` | [p05-customer.md](p05-customer.md) |

Product-specific notes (queue state above is authoritative; limitations from [p08-notes.md](p08-notes.md) K6):

- APPS and POS are the only families whose `-04` correctness task is still `review`; the other 16
  families have `-04` `done`. A `done` `-04` still earns 0 cells while `-02`/`-03`/`-05` sit in
  `review` and no `P08-UPGRADE` row exists for the product.
- MANUFACTURING, CRM, CUSTOMER, and IT still carry product record stubs in some crate ports
  (spec/scenario, activity, document, and assignment reads render the error block with zero rows),
  so their `data_verification_result` cannot pass until the owning reads return records.
- POS reads additionally need the signed module/destination context stamp before records return.
- The `identity_access`, `learning`, and `talent` sections are granted to no business role
  server-side today, which constrains denied/allowed-role evidence inside LEARN-adjacent cells
  until the grant lands in the owning workspaces.
- Each family doc appends its `-02` to `-05` evidence sections to the `-01` scope; reviewers must
  read those appended sections, not the scope gaps alone, before transitioning any task.

## 5. What can be evidenced today, exactly

- 18/18 product scope rows (`-01` `done`) with evidence links; 16/18 `-04` correctness tasks `done`.
- Design contracts `P02-APP`, `P02-OPS`, `P02-TEST` (all `done`, design only per their own status lines).
- Catalog-plane diagnostics: all 14 exact-filter conformance runs passed in-container on HEAD+dirty
  ([p08-upgrade-evidence.md](p08-upgrade-evidence.md) run record). Diagnostics on a dirty tree;
  they earn no cell credit and must be re-run on a clean candidate before any sub-result is recorded.
- This skeleton, the [p08-matrix.md](p08-matrix.md) schema/CSV spec, and the recomputed counts above.

Everything else — all 216 cells, all five sub-results per cell, all 18 approvals, all release
notes beyond the [p08-notes.md](p08-notes.md) draft — stays `unrun`/`blocked`/`not-submitted`.

## 6. Next executable step (lead-owned)

```sh
git rev-parse HEAD && git status --short   # must be empty in rehearsed paths incl. Cargo.lock, on the chosen candidate
export DOCKER_CONTEXT=colima-erpx-foundation ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1
export ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1
docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace sh -c \
  'cargo test -p erpx-catalog --test catalog -- --exact failed_upgrade_keeps_previous_version_and_rollback_restores_it'
```

Expected on a clean candidate: exit `0` with `1 passed` — necessary diagnostics only. No
sub-result may be recorded until the same SHA also carries the authenticated verify probes, the
isolated data-plane backup/restore/data-comparison steps from [p08-upgrade.md](p08-upgrade.md)
section 7, and lead review of the family's `-02`/`-03`/`-05` chain. Until then: **216 cells
unrun/blocked, 0 pass, approvals not-submitted; deferred verification recorded, nothing passed.**

