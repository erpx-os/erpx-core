# P08-MATRIX · Readiness matrix design and current-state inventory

Task `P08-MATRIX` ("Build a readiness matrix by app, version, operating system, and install mode") in [queue.json](../queue.json), on branch `codex/erpx-dioxus-foundation`. Inventory taken at HEAD `9e1f5abb9fbd50ac860b3165845e5126f63ec10d` (2026-12-16, "foundation: claim P06/P07/P08 discovery audits [skip ci]") — dated inventory; current state is the block below, rebound at its stated HEAD.

This document is the design and the current fill state only. It records no pass mark that the queue does not support: every cell below that lacks reviewed queue evidence reads `unrun` or `blocked`, never `pass`. Development readiness and release approval stay separate throughout, per the P08 row in [GOAL.md](../../../../GOAL.md) ("P08-RELEASE records readiness and approval status. Never infer release authorization") and the `P08-RELEASE` row in [queue.json](../queue.json) ("Separate release approval from development completion").

**Current-state update at HEAD `2f4956ff74c6014d86a84bcc6fc8cc88886b4fb1` (2026-12-21; supersedes the `ce92d43ab8` block; sections 3–5 below remain the dated inventory at `9e1f5abb9f` and must not be lifted as current; schema in sections 1–2 unchanged).** Live board sampled read-only 2026-12-21 (lane 613): `P08-MATRIX` Verification, `P08-UPGRADE` In Progress, `P08-NOTES` Verification, `P08-RELEASE` Backlog, `P04-READY` Blocked; `P05-POS-04`, `P05-PEOPLE-04` and `P05-CUSTOMER-04` **Done** (board); `P05-PEOPLE-03` **Done** (board); every `-05` Blocked. Result unchanged: **0 of 216 cells pass, 0 fail, 216 pending (blocked/unrun; HEAD rerun owed); approval `not-submitted` 18/18.** Historical queue.json recompute at this HEAD (53 done / 73 review / 7 in_progress / 6 planned / 1 blocked / 1 waived) retained for reference only and diverges from the board where they conflict (queue.json never governs). Upgrade mechanism (0 cells): lane 438 schema legs and lane 441 dump/restore data leg vintages stand — no newer install/upgrade/restore rehearsal exists in lane 5xx/6xx reports; carried risks unchanged (skip-green vacuity, PG tools 18.7/18.6 skew, frozen-candidate rerun with pinned 18.6 tools owed, HoldingWrite data leg owed). P06: lane 553 converge-to-persist+held-Ok landed (`d1f71e3f06`, `0893d4fa6e`; board `P06-REVOKE` Verification, `P06-OFF` In Progress) superseding the lane 544 spec; lane 545 RETRY timing spec stands. Per-family live-leg evidence below refreshes the bounded `36228d915a`–`1e5b5ef48c` trips with lane 5xx/6xx browser drives and write round trips — every vintage still owed a same-SHA HEAD rerun before quoting as current. Lane 646 rehearsal slice at executed HEAD `e74362a4d5` (briefed `48b24a27ff`; drift to `fb552029f7` during the lane verified docs/package-only, rehearsal paths untouched): executable harness rerun PASS both tracks — Control 45→46 (delta `0046`), HoldingWrite embedded 437→438 (delta `1125`), both validator rejections observed, idempotent re-migrate, restored-N validation, no `p08upg_%`/`erpx_test_r441_%` leftovers; Control dump→restore data leg PASS (`P08_DATA_RECONCILE verdict=MATCH`, tamper detected) with Homebrew 18.7 client tools against the 18.6 server, so the pinned-18.6 frozen rerun stays owed; disposable probe of the disk-only delta: holding-write files ≤1123 applied (436), one stale field-sharing row seeded, migration `1126` backfilled it (`fresh_until=effective_at+1`, version 1→2), then `1124`+`1125` applied clean (stale=0) — proving the 1126 SQL path; at that executed HEAD `1126` was not yet in the embedded `HOLDING_WRITE_MIGRATIONS` list (runtime inventory then still ended at `1125`). Since that slice `1126` has been embedded (`platform/runtime/server/src/adapters/postgres/migrations.rs:580`, commit `23d6fa7b9d`), and at `c85c6fcafe` the embedded holding-write list runs through `1141_graph_subflow_steps.sql` with embedded=disk=453, so embedding no longer blocks quoting the current holding-write N (the 439-file count was the disk count at `1c68da05`). HoldingWrite dump/restore data leg still owed (harness data leg is Control-only). Zero cells earned: mechanism legs only, counts unchanged at 0/216 pass, 0 fail, 216 pending, approval `not-submitted` 18/18 (lane 646, `.scratch/dev/ember-native/lane646/REPORT.md`).

Per-product readiness at this HEAD (each row: 12 cells = 2 version relations × 3 OS × 2 install modes; every cell pending with its gate):

| Product | Standalone `-02` | Shell `-03` | Correctness `-04` | Submission `-05` | Cells | Approval |
| --- | --- | --- | --- | --- | --- | --- |
| APPS | Verification — pending | Verification — pending; gate `P04-READY` Blocked | Verification — pending | Blocked — pending | 0/12 pending | `not-submitted` |
| POS | Verification — pending | Verification — pending; gate `P04-READY` Blocked | Done (board) — pending | Blocked — pending | 0/12 pending | `not-submitted` |
| PMS | Verification — pending | Verification — pending; gate `P04-READY` Blocked | Verification — pending | Blocked — pending | 0/12 pending | `not-submitted` |
| FINANCE | Verification — pending | Verification — pending; gate `P04-READY` Blocked | Verification — pending | Blocked — pending | 0/12 pending | `not-submitted` |
| PEOPLE | Verification — pending | Done (board); gate `P04-READY` Blocked — pending | Done (board) — pending | Blocked — pending | 0/12 pending | `not-submitted` |
| SALES | Verification — pending | Verification — pending; gate `P04-READY` Blocked | Verification — pending | Blocked — pending | 0/12 pending | `not-submitted` |
| SUPPLY | Verification — pending | Verification — pending; gate `P04-READY` Blocked | Verification — pending | Blocked — pending | 0/12 pending | `not-submitted` |
| ASSETS | Verification — pending | Verification — pending; gate `P04-READY` Blocked | Verification — pending | Blocked — pending | 0/12 pending | `not-submitted` |
| PROJECTS | Verification — pending | Verification — pending; gate `P04-READY` Blocked | Verification — pending | Blocked — pending | 0/12 pending | `not-submitted` |
| RECRUIT | Verification — pending | Verification — pending; gate `P04-READY` Blocked | Verification — pending | Blocked — pending | 0/12 pending | `not-submitted` |
| LEARN | Done (board) — pending | Verification — pending; gate `P04-READY` Blocked | Verification — pending | Blocked — pending | 0/12 pending | `not-submitted` |
| SUPPORT | Done (board) — pending | Verification — pending; gate `P04-READY` Blocked | Verification — pending | Blocked — pending | 0/12 pending | `not-submitted` |
| SERVICE | Verification — pending | Verification — pending; gate `P04-READY` Blocked | Verification — pending | Blocked — pending | 0/12 pending | `not-submitted` |
| LEGAL | Verification — pending | Verification — pending; gate `P04-READY` Blocked | Verification — pending | Blocked — pending | 0/12 pending | `not-submitted` |
| MANUFACTURING | Done (board) — pending | Verification — pending; gate `P04-READY` Blocked | Verification — pending | Blocked — pending | 0/12 pending | `not-submitted` |
| IT | Done (board) — pending | Verification — pending; gate `P04-READY` Blocked | Verification — pending | Blocked — pending | 0/12 pending | `not-submitted` |
| CRM | Verification — pending | Verification — pending; gate `P04-READY` Blocked | Verification — pending | Blocked — pending | 0/12 pending | `not-submitted` |
| CUSTOMER | Done (board) — pending | Verification — pending; gate `P04-READY` Blocked | Done (board) — pending | Blocked — pending | 0/12 pending | `not-submitted` |

Live-leg evidence per family at this HEAD (bounded trips only; a trip is evidence toward `-04`, never a cell pass — cells additionally need install/upgrade/restore/data/denial on one candidate SHA per OS × version relation). `MISSING` = no executed real PG/HTTP/browser proof in native-wave reports (`native/*/REPORT.md`) or proof commits; crate and fake-transport greens do not count. Refreshed from the `fam*34` lane reruns at `36228d915a`–`1e5b5ef48c` plus lane 5xx/6xx browser drives (lane 519 spot-drive on `f2d25afd4c` bundles; lane 525–561 family drives; lane 565/569–573 re-drives on `638cb4b339` bundles; lane 578–584 write round trips; lane 586–603 fixes with re-drives owed as noted). Scratch reports are lead-held evidence, not commits; each binds its executed HEAD. HEAD rerun owed before quoting any vintage as current.

| Family | Live-leg state | Pointer |
| --- | --- | --- |
| APPS | PROVEN (bounded): PG round trip 1/1 at `fde2d457b1` (famapps34); browser Posts/Calendar FAILs (lane 560) closed by lane 563/564 fixes and lane 572 re-drive PASS on lane 565 bundles | famapps34; lane560; lane572 (`638cb4b339`) |
| ASSETS | PROVEN (bounded): PG trip 1/1 at `36228d915a` (famassets34); browser PASS all cards after lane 520/521 gateway closure and lane 523 parser fix (lane 532) | famassets34; lane521; lane532 |
| CRM | PROVEN (bounded): HTTP round trip 1/1 at `36228d915a` (famcrm34); browser reads PASS (lane 527); browser write create + held-key replay PASS but no-context/stale denial legs FAIL-created (lane 579) — lane 586 fix committed, browser denial re-drive owed | famcrm34; lane527; lane579; lane586 (`655cca99c7`) |
| CUSTOMER | PROVEN (bounded): cust31/famcustomer34 vintage stands; lane 529 browser drive D1 identity/access defects closed by lane 531/533 fixes, lane 573 re-drive PASS both panels | cust31; famcustomer34; lane529; lane573 |
| FINANCE | PROVEN (bounded): PG trip 1/1 + exit-proof 5/5 at `fde2d457b1` (famfinance34); lane 526 standalone browser drive PASS all legs. Literal beacon-co remains unreachable by construction pending the PDA development-config shape | finlive32; famfinance34; lane526 |
| IT | PROVEN (bounded, with exception): lane 549 browser drive reads PASS (entries/assignments/agents) superseding the famit34 executed-fail vintage for those legs; approvals gateway-404 FAIL closed by lane 571 re-drive PASS. Readiness tile/tab still exact-state 422 at lane 571 — lane 574/588/591 fixes committed, post-restart readiness re-drive owed | lane549; lane571; lane574 (`b6b78d8ef6`); lane588 (`f72d214146`); lane591 (`e2670b4f74`) |
| LEARN | PROVEN (bounded): PG round trip 1/1 at `1533437154` (famlearn34); lane 554 course-detail FAIL closed by lane 558 fix, lane 571 re-drive PASS | famlearn34; lane554; lane571 |
| LEGAL | PROVEN (bounded): PG HTTP pilot 1/1 at `36228d915a` (famlegal34); lane 535 reads PASS; lane 583 browser writes PASS (create/transition/replay/stale-refusal). Legal-portal data-route leg 404 traced to PDA launch provisioning, owner code sound — lead restart provisioning owed (lane 598) | famlegal34; lane535; lane583; lane598 |
| MANUFACTURING | PROVEN (bounded): PG suite 1/1 with live CAS (fammfg34); lane 561 browser drive all legs PASS | fammfg34; lane561 |
| PEOPLE | PROVEN (bounded): PG 1/1 + exit-proof 4/4 (peoplelive31); lane 471 browser re-drive home/directory/payroll PASS, leave PASS via gateway (setup-required fixture), Benefits leg FAIL sign-in-required with no later fix drive — rerun owed. Shell browser leg history (inbox settle) superseded for probed legs by lane 471/519 | peoplelive31; lane471; lane519 |
| PMS | PROVEN (bounded): PG round trip 1/1 (fampms34); lane 559 housekeeping FAIL closed by lane 562 fix, lane 573 re-drive PASS | fampms34; lane559; lane573 |
| POS | PROVEN (bounded): pair HTTP 16/16 + live sale trip 1/1 at `60001a8d80` (fampos34); lane 536 reads PASS-empty, front-workspace FAIL closed by lane 546 registration + lane 569 PASS; lane 582 browser writes PASS retail legs, lane 590 stocked-fixture payment + sale-complete PASS live. Hospitality-port leg fix landed STOP-before-restart (lane 589) — post-restart re-probe owed | fampos34; lane536; lane569; lane582; lane589; lane590 |
| PROJECTS | PROVEN (bounded, with exception): PG trip 1/1 at `36228d915a` (famprojects34); lane 537 reads PASS, members FAIL closed by lane 552 registration + lane 570 PASS; lane 584 PDA-direct create/milestone PASS but browser create GW-404 FAIL — lane 587 registration committed, browser-create re-drive owed | famprojects34; lane537; lane570; lane584; lane587 (`eee71162c0`) |
| RECRUIT | PROVEN (bounded): requisition→candidate→application trip at `36228d915a` (famrecruit34); lane 538 home FAIL (gateway `talent/workspace` unregistered) closed by lane 552 registration + lane 570 PASS home. Browser write drive owed (POST registration landed lane 580) | famrecruit34; lane538; lane570; lane580 (`0816304350`) |
| SALES | PROVEN (bounded, reads): PG price-list trip 1/1 at `1e5b5ef48c` (famsales34); lane 525 reads PASS with editor-options FAIL, lane 530 fix + lane 532 typed-409 PASS. Create-form remains fixture-blocked (no approved defaults) and write commands are executor-less live (lane 597) — write leg owed, no restore claim | saleslive31; famsales34; lane525; lane532; lane597 |
| SERVICE | PROVEN (bounded, PG leg only): `service_live_round_trip_postgres` PASS 1/1 (famservice34). Lane 548 browser drive is typed-403 DENIED with no PASS-with-data claim — browser data leg owed on a permitted fixture | famservice34; lane548 |
| SUPPLY | PROVEN (bounded): composition trip PASS 1/1 at `fde2d457b1` (famsupply34); lane 555 browser FAILs (401s) addressed by lane 557/575 gateway fixes, lane 572 re-drive PASS RFQ/bills rows. Lane 600 transfer-detail dual-mode fix STOP-before-restart — post-restart probe owed | famsupply34; lane555; lane572; lane600 |
| SUPPORT | PROVEN (bounded, with exception): PG 1/1 + exit-read 6/6 (supportlive31/32); lane 539 unmounted-404 legs closed via lane 550/551/567/568 mount+registration, lane 573 PASS; lane 578 browser create PASS + in-session verbatim replay PASS, reload duplicate FAIL — lane 585 held-key retention fix + lane 594 sibling rollout committed, browser reload re-drive owed | supportlive31/32; lane539; lane573; lane578; lane585 (`bf1ae3f704`); lane594 |

Counts: LIVE-PROVEN (bounded, at least one executed leg) 18 · CRATE-ONLY / MISSING live-leg 0 · DOCS-ONLY 0. The 18 count is a live-leg inventory only: every family's 12 cells stay `blocked`/`unrun` and every approval stays `not-submitted` regardless of this table, and each family carries the leg exceptions and reruns noted in its row. No leg-level FAIL above is a cell `fail`: no cell rehearsal (install/upgrade/restore/data/denial on one candidate SHA) has been run to fail, so the cell counts stay 0 pass / 0 fail / 216 pending. Owed classes, in dependency order: (1) `P08-UPGRADE` rehearsal producing all five sub-results per cell — 216 cells; (2) native `linux`/`wsl2` execution — 144 cells (macOS-host results never convert); (3) same-SHA HEAD rerun of every bounded vintage above; (4) named leg re-drives (CRM denial in browser, Support reload, Projects browser-create, IT readiness post-restart, Legal-portal provisioning, Sales executor + create-form fixture, Supply transfer-detail post-restart, POS hospitality post-restart, People benefits, Service browser data fixture, Recruit browser write).

Evidence basis for every row above: board states from the lane 613 read-only board sample at this HEAD (2026-12-21; no board writes); local [queue.json](../queue.json) recompute at this HEAD (53 `done` / 73 `review` / 7 `in_progress` / 6 `planned` / 1 `blocked` / 1 `waived`, historical only and divergent from the board as noted); [p08-matrix-evidence.md](p08-matrix-evidence.md) section 7 (same 0/12 per product at `3a6a6ab39c`); `fam*34` lane reports executed at `36228d915a`–`1e5b5ef48c` for the PG-trip vintages; lane 5xx/6xx reports in `.scratch/dev/ember-native/` for the browser-drive, write-round-trip, and fix-landed pointers above (each binds its executed HEAD/bundle; fixes marked committed cite the landing commit and still owe their re-drive); lane 613 live read-only health verification (PDA pid 69368 and gateway pid 68922, `/api/health` 200 on both at lane start; no sign-in attempted and no serving-DB writes by this lane); [GOAL.md](../../../../GOAL.md) snapshot; family docs `p05-<family>.md` for `-01` scope identity only. Install and N/N−1 upgrade status at this HEAD: **all pending, no cell rehearsed** — `install_result` gated on `-02`/`-03` reaching `done` on the board plus `P04-READY` and a `P08-UPGRADE` rehearsal row; `upgrade_result` (N and N−1→N, interrupted-upgrade retention, rollback) gated on `P08-UPGRADE` with no CSV register rows yet (catalog-plane diagnostics in [p08-upgrade-evidence.md](p08-upgrade-evidence.md) earn 0 cells until re-run on a clean candidate with the authenticated verify plane and the data plane); `restore_result` and `data_verification_result` additionally gated on P06 sharing/revocation proof and executed data-migration evidence (catalog `enable` does not run product migrations, [p08-upgrade.md](p08-upgrade.md) section 1); `denial_probe_result` gated on per-cell probe records from the same rehearsal. Final CI remains deferred by policy ([GOAL.md](../../../../GOAL.md) final-CI entry); a skipped or missing check at that gate reads pending, never pass.

Sources read for this inventory: the P08 row, exit conditions, progress weighting, and final-CI policy in [GOAL.md](../../../../GOAL.md); all 141 tasks in [queue.json](../queue.json); the generated [progress.md](../progress.md) (note: there is no `delivery/progress.md` in this checkout; the generated progress table lives at `docs/status/foundation/progress.md`); [operations.md](../contracts/operations.md), [testing.md](../contracts/testing.md), and [app.md](../contracts/app.md) under `docs/status/foundation/contracts/` (the brief's `contracts/operations.md` resolves to that directory); [architecture.md](../architecture.md); [p03.md](p03.md); [p04-local.md](p04-local.md); [p05-exit-next.md](p05-exit-next.md); [verification.md](verification.md); and the existing release/install tooling named in section 3.4.

## 1. Matrix schema

### 1.1 Grain: one row per tested combination

One matrix row (one cell) is one rehearsed combination of product, API version relation, operating system, and install mode, at one candidate SHA. A cell is not a product summary: a product with 12 cells has 12 rows, and the product is ready only when every required cell passes or carries a justified, approved non-applicable record (section 1.4).

| Axis | Values in this schema | Grounding |
| --- | --- | --- |
| Product | The 18 P05 families in [queue.json](../queue.json) order: APPS, POS, PMS, FINANCE, PEOPLE, SALES, SUPPLY, ASSETS, PROJECTS, RECRUIT, LEARN, SUPPORT, SERVICE, LEGAL, MANUFACTURING, IT, CRM, CUSTOMER. CORE (Account, Holding, Shell) is a prerequisite gate row-set, tracked in section 3.3, not a 19th product. | Queue groups `P05-<FAMILY>-01..05`; [testing.md](../contracts/testing.md) section 4 ("Account and Admin belong to Core P04 work, not to P05") |
| Version relation | `N`, `N-1` (install/upgrade and consumer compatibility). `N-2` and `N+1` are denial probes inside a cell, never pass cells. | [app.md](../contracts/app.md) "Compatibility Rules for N and N−1" (current N assumed 3, range stated per manifest); [GOAL.md](../../../../GOAL.md) P08 row ("install and N/N−1 upgrade results") |
| Operating system | `macos`, `linux`, `wsl2` (host OS where the install is exercised) | [operations.md](../contracts/operations.md) "Machine matrix"; `P03-DEV` title in [queue.json](../queue.json) |
| Install mode | `standalone`, `shell` (product installed and opened on its own, or added into an existing Shell without rebuilding Core) | [app.md](../contracts/app.md) allowed case 1 and "Standalone, in Shell, and in Separate Windows"; queue task titles `P05-<FAMILY>-02` "Standalone use" and `-03` "Open in ERPX" |

Two further axes are recorded on every row as evidence attributes, not as multipliers of the cell count, because the contracts bind them per execution rather than per product:

| Attribute | Values | Grounding |
| --- | --- | --- |
| Architecture | `arm64`, `amd64` | [operations.md](../contracts/operations.md) "Machine matrix" (AMD64 and ARM64); `P03-DEV` |
| Renderer | `web-blitz`, `web-dom`, `macos-native` (a `macos` cell must evidence `macos-native` plus both web renderers where the product ships web; a `linux`/`wsl2` cell evidences the web renderers) | [architecture.md](../architecture.md) renderer rows; [testing.md](../contracts/testing.md) section 6 (same scenarios and pass criteria on every surface) |
| Opening surface | `standalone`, `shell`, `separate-window` (per-window Company/Branch/role independence inside the `shell` install mode) | [app.md](../contracts/app.md) "Standalone, in Shell, and in Separate Windows" |

Deployment mode (Local machine, Server, free LAN sharing from [operations.md](../contracts/operations.md) and [p04-local.md](p04-local.md)) is **not** a cell axis in this schema: it is a CORE/P04 property that gates whether any install can be rehearsed at all (gap G3 in section 4). Recording it per product cell now would multiply 216 cells by a mode that does not exist yet and hide the real blocker. When P04-LOCAL lands a mode, the lead adds it as a recorded attribute column (already reserved in the CSV spec as `deployment_mode`) without changing the grain.

Excluded rows, deliberately: Booking, Forms, and Portal have no P05 work in [queue.json](../queue.json) yet and are "ownerless, unsupported gaps" per [testing.md](../contracts/testing.md) section 4 — no matrix rows are invented for them. If the queue gains tasks for them, their rows are added by the same 12-cell rule. Enterprise extensions live in a private repository and are out of Community P08 scope ([community.md](community.md)); AI-created menus are P07 scope and stay out of these cells until `P07-MENU`, `P07-REVIEW`, `P07-BILL`, and `P07-ENT` close, or the cell records the limitation explicitly (gap G10).

### 1.2 Required sub-results inside every cell

A cell passes only when all five sub-results are `pass` on the same candidate SHA, each with its own evidence link. One green sub-result never covers another.

| Sub-result | What must be shown | Source |
| --- | --- | --- |
| Install | Signed package installs, enables only after signature, digest, dependent-module, API-range, and migration checks; install permission and use permission stay separate | [app.md](../contracts/app.md) "Installation, Enabling, and Uninstalling" |
| Upgrade | N−1 → N upgrade succeeds, and an N consumer works against both N and N−1 providers per manifest; interrupted upgrade keeps the previously enabled version and its data, with no rejected-version menus | [app.md](../contracts/app.md) allowed case 5, rejected case 6; [GOAL.md](../../../../GOAL.md) P08 row |
| Restore | Schema-plus-files backup set taken before upgrade restores after a failed or interrupted upgrade; writes stay stopped until the restored set verifies read-only; no version is skipped without a tested migration path | [operations.md](../contracts/operations.md) "Recovery from a failed upgrade" |
| Data verification | Before/after comparison from the data owner (counts, amounts, statuses reconcile one-to-one per command ID); revoked values do not return via cache, late events, index, or backup restore | [testing.md](../contracts/testing.md) sections 2–3 and 7; [data.md](../contracts/data.md) |
| Denial probes | N−2 consumer, N+1 provider, unsigned or digest-mismatched package, and missing/out-of-range dependent module are each rejected before activation, keeping the working version, with a verifiable reason and no secret disclosure | [app.md](../contracts/app.md) "Cases That Must Be Rejected"; [testing.md](../contracts/testing.md) section 3 (Denial type) |

### 1.3 Approval state (per product, never per cell, never inferred)

Approval is a product-level decision recorded separately from cell results, per [GOAL.md](../../../../GOAL.md) ("Prepare a separate approval decision for each product" and "separate development readiness from approval"):

| State | Meaning | Entry condition |
| --- | --- | --- |
| `not-submitted` | No release-review submission exists | Default for every product today |
| `submitted-for-review` | Product submitted its evidence package | `P05-<FAMILY>-05` done |
| `ready-for-owner-review` | Development readiness complete, approval pending | All 12 cells `pass` (or approved not-applicable), plus CORE gate, P06/P07 conditions in section 4, and final-CI entry (section 5) |
| `approved` | Owner decision recorded for this product only | Explicit decision record linked in `approval_decision_ref`; readiness alone never sets this |
| `rejected` | Owner decision recorded against release | Decision record linked; failed cells stay visible |
| `waived` | Requirement waived with remediation tracked separately | Named waiver, visible in counts, never folded into pass (per [GOAL.md](../../../../GOAL.md) progress rules) |

### 1.4 Result values and the pass rule

Every sub-result and every approval transition uses the closed set `pass | fail | unrun | blocked | not-applicable`. Rules, from [testing.md](../contracts/testing.md) sections 2, 7, and 8 and [GOAL.md](../../../../GOAL.md):

- `unrun` always carries a reason and a next step; it is never reported as passed and never omitted to improve a fraction.
- `blocked` names the blocking task IDs (section 3.2). A cell blocked on a `review` or `in_progress` task is still not `pass`: [GOAL.md](../../../../GOAL.md) counts "no credit for dispatch or pending review", and this matrix applies the same rule to cells.
- `not-applicable` requires a written justification and reviewer sign-off in the row; it is excluded from the denominator only by that record, never by silence.
- The product denominator is fixed at 12 cells (2 version relations × 3 operating systems × 2 install modes) unless a row gains a justified `not-applicable` record. Architecture and renderer splits are evidence inside the cell, so a cell evidenced only on ARM64 does not pass for AMD64: the missing architecture stays `unrun` with reason `P03-DEV` until measured.

## 2. Machine-readable CSV spec

The CSV register is the machine-readable form of this matrix. This task delivers the spec only; the register file itself is created by `P08-UPGRADE` when rehearsals start producing rows (creating 216 `unrun` rows today would manufacture evidence-shaped noise, and [testing.md](../contracts/testing.md) requires unrun rows to carry a reason produced by a real attempt). Until then, section 3 is the inventory of record.

Header row (exact, in order):

```csv
product_id,product_family,queue_tasks,release_version,package_digest_sha256,api_major,version_relation,candidate_sha,operating_system,architecture,renderer,install_mode,opening_surface,deployment_mode,install_result,upgrade_result,restore_result,data_verification_result,denial_probe_result,cell_result,evidence_install,evidence_upgrade,evidence_restore,evidence_data,evidence_denial,tested_at,tester,reviewer,blocker_task_ids,known_limitations,approval_state,approval_decision_ref,approval_date
```

| Column | Type | Allowed values / format | Required when |
| --- | --- | --- | --- |
| `product_id` | string | Immutable manifest product ID from [app.md](../contracts/app.md); queue family code until a manifest exists | Always |
| `product_family` | enum | One of the 18 P05 family codes in section 1.1, or `CORE` for gate rows | Always |
| `queue_tasks` | string | Semicolon-separated task IDs evidencing this row, e.g. `P05-POS-02;P05-POS-04;P08-UPGRADE` | Always |
| `release_version` | string | Manifest release version; unreleased rows read `unreleased` | Always |
| `package_digest_sha256` | string | Lowercase hex SHA-256 of exact package bytes, or empty until a package exists | `install_result` is `pass` or `fail` |
| `api_major` | integer | Provider/consumer major tested; current N assumed 3 per [app.md](../contracts/app.md) | Always |
| `version_relation` | enum | `N`, `N-1` | Always |
| `candidate_sha` | string | Full 40-character commit SHA the evidence was produced on | Any sub-result is `pass` or `fail` |
| `operating_system` | enum | `macos`, `linux`, `wsl2` | Always |
| `architecture` | enum | `arm64`, `amd64` (one row per architecture actually exercised; the other stays a separate `unrun` row) | Always |
| `renderer` | enum | `web-blitz`, `web-dom`, `macos-native` | Always |
| `install_mode` | enum | `standalone`, `shell` | Always |
| `opening_surface` | enum | `standalone`, `shell`, `separate-window` | Cell is exercised |
| `deployment_mode` | enum | `local`, `server`, `lan`, or `not-yet-built` (reserved; see section 1.1) | Cell is exercised |
| `install_result`, `upgrade_result`, `restore_result`, `data_verification_result`, `denial_probe_result` | enum | `pass`, `fail`, `unrun`, `blocked`, `not-applicable` (section 1.2) | Always |
| `cell_result` | enum | Derived: `pass` only when all five sub-results are `pass`; otherwise the weakest sub-result. Never hand-set to `pass` | Always (derived by the writer, checked by review) |
| `evidence_install`, `evidence_upgrade`, `evidence_restore`, `evidence_data`, `evidence_denial` | string | Repository-relative evidence path or receipt ID per sub-result; empty only when that sub-result is `unrun` or `blocked` | Sub-result is `pass` or `fail` |
| `tested_at` | date-time | ISO 8601 UTC timestamp of the run | Any sub-result is `pass` or `fail` |
| `tester`, `reviewer` | string | Named roles/persons; reviewer must differ from tester for a `pass` | Any sub-result is `pass` |
| `blocker_task_ids` | string | Semicolon-separated blocking task IDs from [queue.json](../queue.json); empty iff `cell_result` is `pass` | `cell_result` is `blocked` or `unrun` |
| `known_limitations` | string | Free text limitation, or empty; a stated limitation on a passing cell must also appear in `P08-NOTES` material | Always (empty allowed) |
| `approval_state` | enum | Section 1.3 states, repeated identically on all rows of a product | Always |
| `approval_decision_ref`, `approval_date` | string, date | Decision record path and ISO date; both empty unless `approval_state` is `approved`, `rejected`, or `waived` | Approval decision exists |

## 3. Current fill state, derived from the queue

> Dated inventory at `9e1f5abb9f` (2026-12-16) — historical; current state is the block at the top of this document.

### 3.1 Queue totals at HEAD

Counted directly from [queue.json](../queue.json) (version 1.5, 141 tasks); identical to the generated [progress.md](../progress.md) phase table.

| Phase | Done | Waived | Blocked | In progress | Review | Planned | Total |
| --- | --- | --- | --- | --- | --- | --- | --- |
| M00 | 5 | 1 | 0 | 0 | 0 | 0 | 6 |
| P00 | 4 | 0 | 0 | 0 | 0 | 0 | 4 |
| P01 | 6 | 0 | 0 | 0 | 0 | 0 | 6 |
| P02 | 8 | 0 | 0 | 0 | 0 | 0 | 8 |
| P03 | 0 | 0 | 2 | 1 | 2 | 0 | 5 |
| P04 | 0 | 0 | 0 | 3 | 0 | 1 | 4 |
| P05 | 18 | 0 | 0 | 0 | 1 | 76 | 95 |
| P06 | 0 | 0 | 0 | 1 | 0 | 4 | 5 |
| P07 | 0 | 0 | 0 | 1 | 0 | 3 | 4 |
| P08 | 0 | 0 | 0 | 1 | 0 | 3 | 4 |
| **Total** | **41** | **1** | **2** | **7** | **3** | **87** | **141** |

Open work is 99 tasks (141 − 41 done − 1 waived). Weighted reviewed completion under the [GOAL.md](../../../../GOAL.md) weights (M00 5%, P00 2%, P01 3%, P02 5%, P03 15%, P04 10%, P05 products 35%, P05-EXIT-NEXT 5%, P06 10%, P07 5%, P08 5%; fraction = reviewed tasks done in group; no credit for dispatch or pending review) is **21.17%**: M00 5/6 × 5 = 4.17, P00 4/4 × 2 = 2.00, P01 6/6 × 3 = 3.00, P02 8/8 × 5 = 5.00, P05 products 18/90 × 35 = 7.00, all other groups 0. P08 contributes 0 of its 5% until `P08-MATRIX` is reviewed done; this in-progress document earns no credit. The percentage cannot trigger the final CI gate ([GOAL.md](../../../../GOAL.md) final-CI entry rule).

### 3.2 Cell inventory: 216 required, 0 pass

Required cells: 18 products × 2 version relations (`N`, `N-1`) × 3 operating systems (`macos`, `linux`, `wsl2`) × 2 install modes (`standalone`, `shell`) = **216 cells**. Sub-counts: 108 `N` cells and 108 `N-1` cells; 108 `standalone` and 108 `shell`; 72 per operating system; 12 per product.

| Cell state today | Count | Basis |
| --- | --- | --- |
| `pass` | 0 | No product has any of `P05-<FAMILY>-02..05` done; `P08-UPGRADE` is `planned`; [GOAL.md](../../../../GOAL.md) gives no credit for `in_progress` or `review` |
| `fail` | 0 | No P08 rehearsal has been run to fail; absence of a run is `unrun`/`blocked`, not `fail` |
| `blocked` / `unrun` | 216 | Every cell; blockers per subset below |

Blocker attribution (a cell lists every applicable blocker; counts are cells affected):

| Blocker | State in [queue.json](../queue.json) | Cells affected |
| --- | --- | --- |
| Own-family `P05-<FAMILY>-02`, `-03`, `-04`, `-05` (72 `planned` tasks, 4 per product) | `planned` ×72 | 216 (all; 12 per product) |
| `P08-UPGRADE` (install/upgrade/restore rehearsal itself) | `planned` | 216 (all five sub-results) |
| `P04-READY` (shared-base certification; [GOAL.md](../../../../GOAL.md) requires it before dispatching product implementation) | `planned` | 216 |
| `P04-SHELL` | `in_progress` | 108 `shell` cells |
| `P04-LOGIN`, `P04-LOCAL` | `in_progress` | 216 (sign-in and Local/Server/LAN modes gate any install) |
| `P03-CUT`, `P03-DEV` | `blocked` ×2 | 216 (HTTP/SSO base; native AMD64 and WSL 2 measurement) |
| `P03-RENDER`, `P03-CAT` | `review` ×2 | Prototype evidence exists in [p03.md](p03.md) but earns 0 credited cells until reviewed `done` |
| `P03-QUALITY` | `in_progress` | 216 (quality gate over the base the cells stand on) |
| `P06-OFF`, `P06-RETRY`, `P06-REVOKE`, `P06-EXIT` | `planned` ×4 | 216 restore/data sub-results (revoked values must not resurrect via restore) |
| `P05-EXIT-NEXT-RUNTIME`, `-DEPS`, `-BUILD`, `-VERIFY` | `planned` ×4 (`-MAP` in `review`) | Final-gate build/install cleanliness for all 216 (gap G8) |
| `P07-MENU`, `P07-REVIEW`, `P07-BILL`, `P07-ENT` | `in_progress` ×1, `planned` ×3 | Only AI-menu claims inside cells; products without AI menus record the limitation instead (gap G10) |

Distinct open tasks behind the matrix: 98 excluding `P08-MATRIX` itself (P03 5 + P04 4 + P05 77 + P06 5 + P07 4 + P08 3). No cell can pass while its product's `-02..-05` chain is open, so the binding constraint today is not test capacity but the 72 planned product tasks.

### 3.3 Per-product summary and the CORE gate

Scope (`-01`) is the only P05 step done for any product: **18 of 18** scope definitions are `done` with evidence files. That evidences row identity (what the product is and who owns it), never a cell pass.

| Product | Scope `-01` | `-02..-05` | Cells pass / 12 | Approval |
| --- | --- | --- | --- | --- |
| APPS | done ([p05-apps.md](p05-apps.md)) | planned ×4 | 0/12 | not-submitted |
| POS | done ([p05-pos.md](p05-pos.md)) | planned ×4 | 0/12 | not-submitted |
| PMS | done ([p05-pms.md](p05-pms.md)) | planned ×4 | 0/12 | not-submitted |
| FINANCE | done ([p05-finance.md](p05-finance.md)) | planned ×4 | 0/12 | not-submitted |
| PEOPLE | done ([p05-people.md](p05-people.md)) | planned ×4 | 0/12 | not-submitted |
| SALES | done ([p05-sales.md](p05-sales.md)) | planned ×4 | 0/12 | not-submitted |
| SUPPLY | done ([p05-supply.md](p05-supply.md)) | planned ×4 | 0/12 | not-submitted |
| ASSETS | done ([p05-assets.md](p05-assets.md)) | planned ×4 | 0/12 | not-submitted |
| PROJECTS | done ([p05-projects.md](p05-projects.md)) | planned ×4 | 0/12 | not-submitted |
| RECRUIT | done ([p05-recruit.md](p05-recruit.md)) | planned ×4 | 0/12 | not-submitted |
| LEARN | done ([p05-learn.md](p05-learn.md)) | planned ×4 | 0/12 | not-submitted |
| SUPPORT | done ([p05-support.md](p05-support.md)) | planned ×4 | 0/12 | not-submitted |
| SERVICE | done ([p05-service.md](p05-service.md)) | planned ×4 | 0/12 | not-submitted |
| LEGAL | done ([p05-legal.md](p05-legal.md)) | planned ×4 | 0/12 | not-submitted |
| MANUFACTURING | done ([p05-manufacturing.md](p05-manufacturing.md)) | planned ×4 | 0/12 | not-submitted |
| IT | done ([p05-it.md](p05-it.md)) | planned ×4 | 0/12 | not-submitted |
| CRM | done ([p05-crm.md](p05-crm.md)) | planned ×4 | 0/12 | not-submitted |
| CUSTOMER | done ([p05-customer.md](p05-customer.md)) | planned ×4 | 0/12 | not-submitted |

CORE is not counted in the 216. Its gate state at `1533437154`: `P04-READY` **Blocked** on the device gate (0 certified rows; C2/C3 proven-now modulo a leased rerun, C1 proven on both bootstrap shapes, C9 launchd + health-full legs proven, Blitz/native/device (R2/R3/R5) and canonical clean-fork (R4) rows still missing — verifier lane `p04ready31`); `P04-LOCAL`/`P04-SHELL` Blocked with it. `P03-CAT` library contract PASS (persist/rollback/trust mechanism) but deployment **OPEN**: live trust-key supply to a running host external/unproven (`p03cat31`), so no `install_result` may pass on catalog evidence alone. `P03-DEV` infrastructure legs PASS on the macOS host only (four containers, PostgreSQL, MinIO, Nginx — `p03dev31`); native Linux AMD64 and WSL 2 product runs do not exist and macOS-host results never convert. `P03-RENDER` Blitz/DOM fallback executed on macOS with named defects (Blitz no text semantics, loading state gap — `render31`). Every product cell inherits this gate: a product cannot be evidenced standalone or in Shell on a base whose certification, trust supply, and install modes are uncertified. Prototype evidence (catalog install/rollback/trust tests, Blitz and DOM rendering, edge proxy cases) is real but uncredited until review closes; it must not be copied into cells as pass marks.

What can be evidenced today, exactly: (a) 18/18 product scope rows with evidence links; (b) the design contracts `P02-APP`, `P02-OPS`, `P02-TEST` (all `done`, design only per their own status lines); (c) the schema, CSV spec, counts, and gap order in this document. Everything else — all 216 cells, all 5 sub-results per cell, all 18 approvals — is `unrun`/`blocked`/`not-submitted` as tabled above.


Platform gate rows at `1533437154` (prerequisites for any cell pass; none is a 19th product):

| Gate row | State | Cells affected |
| --- | --- | --- |
| `P04-READY` (device gate) | Blocked; 0 certified (see above) | All 216 indirectly; 108 `shell` directly |
| `P03-CAT` deployment trust | OPEN — external trust material, running-host supply unproven | `install_result` in all 216 |
| `P08-UPGRADE` rehearsal | No CSV rows; catalog-plane filters + synthetic dump/restore mechanism only (`p08upg31`, 0 cells) | All five sub-results in all 216 |
| `P06-*` sharing/offline/revocation | Unproven on product data (revoked values must not resurrect via restore) | `restore_result`, `data_verification_result` |
| `P07-*` AI menus/Enterprise | Open; limitations recorded per product or P07 completed (G10) | `known_limitations` only |
| `P05-EXIT-NEXT-*` | Runtime/deps/build retirement queued; only builder still builds Next | Clean-install claims in all 216 |
| `linux` / `wsl2` execution | No native run exists (macOS-host infra PASS ≠ OS cell) | 72 + 72 cells |
| Final CI | Deferred by policy to the single candidate gate (section 5) | Certification of every cell |

Must-not-be-ready (binding until each named gate closes with same-SHA evidence): all 216 cells and all 18 approvals — including POS and CUSTOMER, whose In Review board state is not Done and whose `-05` cards are Blocked; IT, the one family without an executed live trip, whose `-04` card must not advance on crate evidence (its live leg executed-failed; see the current-state block above); PEOPLE's Shell dimension (browser leg BLOCKED, inbox settle); every `linux`/`wsl2` cell (no native run); every `shell` cell while `P04-READY` is Blocked. Approval transitions follow section 1.3 only; readiness evidence in this document never sets `approved`.

### 3.4 Existing release/install tooling: what it is and is not

Searched `scripts/`, `ops/`, and `docs/` for install, upgrade, N−1, release-notes, and readiness-matrix tooling. Findings, so `P08-UPGRADE` reuses patterns without mistaking legacy machinery for Foundation evidence:

| Tooling | What it actually is | Usable as P08 cell evidence? |
| --- | --- | --- |
| [build-release.ts](../../../../scripts/local/build-release.ts) | Legacy Next.js release builder: requires pinned Node, copies `next.config.ts` inputs, runs `next build`, bundles TS tools | No. It proves the retained Next runtime builds; [p05-exit-next.md](p05-exit-next.md) tasks its removal (`P05-EXIT-NEXT-BUILD`). Pattern only (source fingerprint, file manifest, schema hash). |
| [engineering-release-verification.ts](../../../../scripts/testing/engineering/engineering-release-verification.ts) | TS engineering-gate harness over a compiled candidate: migration-upgrade and encrypted-recovery receipts, browser cohorts | No, not directly. Its receipt discipline (candidate SHA/fingerprint binding, per-gate artifacts) is the pattern `P08-UPGRADE` should mirror for Dioxus packages. |
| [install.py](../../../../ops/macos/install.py), [erpxctl.py](../../../../ops/macos/erpxctl.py) | Legacy installed-service machinery for the retired isolated cluster (port 5433) and shared-service operations | No. Header states "not for the shared 5432 deployment"; the Foundation has no installer yet ([p04-local.md](p04-local.md) gap G1). |
| [upgrade-front-staging.py](../../../../ops/macos/upgrade-front-staging.py) | Staging code-only deploy with schema-change refusal | No. Staging is out of scope for this goal unless the owner explicitly instructs it ([GOAL.md](../../../../GOAL.md) exit rules); its schema-refusal check is a useful pattern for the upgrade sub-result. |
| [nextjs.yml](../../../../.github/workflows/nextjs.yml) | The sole workflow: `push` to `development` only, `pull_request`, `merge_group`, and `workflow_dispatch` (production acceptance) | Context for section 5: Foundation-branch pushes trigger nothing; the PR head is the CI surface. |
| Any Dioxus product installer, N/N−1 rehearsal runner, readiness-matrix register, or release-notes generator | Does not exist in the searched tree | No. These are `P08-UPGRADE`/`P08-NOTES` deliverables (gaps G11–G12). |

## 4. Gaps in dependency order toward P08-UPGRADE, P08-NOTES, and P08-RELEASE

> Dated inventory at `9e1f5abb9f` (2026-12-16) — historical; current state is the block at the top of this document.

Ordered by dependency: each gap lists the smallest next step that unblocks the following ones. Task counts are queue counts at the HEAD above; no step below is claimed started beyond its queue status.

**G1 — Unblock the two `blocked` base tasks (`P03-CUT`, `P03-DEV`).** Smallest step: close the remaining open checkboxes recorded in [p03.md](p03.md) — for `P03-CUT`, verify signed-in requests, cookie boundaries, logout, replay, and rollback through a real browser session (edge-level denial is already proven); for `P03-DEV`, repeat the clean-fork protocol natively on Linux AMD64 with the editor and on WSL 2 (ARM64 native and AMD64-under-emulation numbers already recorded; emulation timings must not be reported as native). Unblocks: every OS/architecture claim in the matrix (72 `linux` + 72 `wsl2` cells, and native AMD64 rows inside `macos` cells).

**G2 — Close the two `review` prototype tasks and the quality task (`P03-RENDER`, `P03-CAT`, `P03-QUALITY`).** Smallest step: lead review of the recorded evidence in [p03.md](p03.md) against GOAL P03 outcomes (Blitz rendering with automatic Web fallback; product added outside the Core build set with host hash unchanged), plus the remaining quality checks (platform matrix, release bundle size, real service adapters). Unblocks: credited prototype evidence that `P08-UPGRADE` rehearsal patterns can cite; until then these stay at 0 credited cells.

**G3 — Finish P04 and certify the shared base (`P04-LOGIN`, `P04-SHELL`, `P04-LOCAL` → `P04-READY`).** Smallest step: execute the ordered gaps G1–G6 already specified in [p04-local.md](p04-local.md) (Local supervised unit first, then one client configuration contract, then LAN opt-in, device authentication, transport security, offline behavior), and the login/Shell work those gaps depend on; then record reviewed `P04-READY` evidence. Unblocks: the `P04-READY` precondition [GOAL.md](../../../../GOAL.md) sets before dispatching product implementation, hence all 108 `shell` cells directly and all 216 indirectly. `P04-READY` is `planned` today; no product `-02` dispatch is compliant before it.

**G4 — Standalone use for 18 products (`P05-<FAMILY>-02`, 18 `planned`).** Smallest step per product: one Dioxus screen set opening standalone with real owner round trips (allowed and denied roles, data round trip), per the product's `-01` scope document. Unblocks: the 108 `standalone` cells' install sub-result foundation. A scaffold or screenshot alone cannot close any of these ([GOAL.md](../../../../GOAL.md) P05 row).

**G5 — Shell integration for 18 products (`P05-<FAMILY>-03`, 18 `planned`).** Smallest step per product: the same screens opening in ERPX Shell and in a separate window with per-window Company/Branch/role, deep link reopening the same work. Unblocks: the 108 `shell` cells.

**G6 — Correctness verification for 18 products (`P05-<FAMILY>-04`, 18 `planned`).** Smallest step per product: Positive, Denial, and Failure cases bound to real trace/intent rows and run on a confirmed SHA per [testing.md](../contracts/testing.md) sections 2–3, including cross-owner before/after reconciliation; retirement sign-off evidence per its section 8 where a legacy capability is replaced. Unblocks: data-verification and denial-probe sub-results inside every cell of that product.

**G7 — Release-review submission for 18 products (`P05-<FAMILY>-05`, 18 `planned`).** Smallest step per product: assemble the evidence package (section 3.3 row plus G4–G6 records) and move the product to `submitted-for-review`. This is explicitly not approval ([GOAL.md](../../../../GOAL.md): "A scaffold or screenshot alone cannot close a product"; P05 row ends at "release review"). Unblocks: `P08-RELEASE` decisions (G13). `P08-UPGRADE` rehearsals (G11) may start per product once its `-02..-04` close, without waiting for all 18 `-05` submissions.

**G8 — Next.js retirement in queue order (`P05-EXIT-NEXT-MAP` → `-RUNTIME` → `-DEPS` → `-BUILD` → `-VERIFY`).** Smallest step: finish review of `-MAP` ([p05-exit-next.md](p05-exit-next.md)), then remove runtimes, TS business dependencies, and build/deployment requirements in that order; `-VERIFY` (clean Web and macOS builds and installation) runs only at the final gate and must not be pulled forward to manufacture a green result. Unblocks: clean-install claims inside cells — today the only release builder builds Next ([build-release.ts](../../../../scripts/local/build-release.ts)), so no Foundation install evidence can exist until the Dioxus build path replaces it.

**G9 — Sharing, offline, revocation, and separation proof (`P06-LINK`, `P06-OFF`, `P06-RETRY`, `P06-REVOKE`, `P06-EXIT`).** Smallest step: finish `P06-LINK` pairing/field-policy definition, then simulate branch-offline policy change, rollback with automated result verification, revoked-data non-resurrection via stale queues and backup restore, and permanent separation rehearsals. Unblocks: restore and data-verification sub-results (a restore that resurrects revoked values fails the cell per [data.md](../contracts/data.md)).

**G10 — AI-menu boundary (`P07-MENU`, `P07-REVIEW`, `P07-BILL`, `P07-ENT`).** Smallest step: either complete P07, or record per product that AI-created menus are out of the released cell scope with the limitation carried into `P08-NOTES` known issues. Never let an unbuilt AI surface silently pass or fail a product cell. Unblocks: honest `known_limitations` values; P07 carries its own 5% weight and is not a predecessor of G11 for products without AI menus.

**G11 — `P08-UPGRADE` rehearsal harness and first rows.** Smallest step: build the signed-package install/upgrade/restore rehearsal for one product on one OS (mirroring the receipt discipline in section 3.4: candidate SHA + package digest + per-sub-result artifacts), run install, N−1 → N upgrade, interrupted-upgrade retention, rollback, restore, data comparison, and the five denial probes, and write the first CSV rows under the section 2 spec. Then repeat across the 216-cell grid by product family in parallel lanes. Unblocks: every `pass` value in this matrix; without it the matrix stays 0/216 by construction.

**G12 — `P08-NOTES` release material.** Smallest step per product: release notes, install guide, known issues (seeded from each cell's `known_limitations` and every `fail`/`unrun` reason), and issue-reporting instructions referencing the product's manifest owner/publisher channel from [app.md](../contracts/app.md). Unblocks: supportable release; also the only place limitations from passing cells become user-visible.

**G13 — `P08-RELEASE` per-product approval decisions.** Smallest step: one recorded decision per product (`approved`, `rejected`, or `waived` with remediation tracked) linked from `approval_decision_ref`, taken only when that product reads `ready-for-owner-review` under section 1.3. Development completion never auto-approves. Unblocks: nothing downstream in this goal — it is the terminal record, and the goal forbids publishing or deploying on its basis ([GOAL.md](../../../../GOAL.md) owner command: "Do not publish a release or deploy").

**G14 — Final CI gate.** Smallest step: satisfy the entry checklist in section 5, run the full local CI equivalent once on the exact candidate, then the single unmarked candidate commit and PR CI confirmation. Unblocks: certification of everything above; until then all CI remains recorded as deferred.

Dependency summary: G1 → G2 → G3 → (G4 → G5 → G6 → G7 per product, in parallel across families) with G8, G9, G10 as cross-cutting predecessors → G11 → G12 → G13, and G14 certifying the candidate on which G11–G13 evidence was produced. `P08-MATRIX` (this document) is the design predecessor of G11 only; it unblocks no product task.

## 5. Final-CI-gate entry checklist, in GOAL.md terms

> Dated inventory at `9e1f5abb9f` (2026-12-16) — historical; current state is the block at the top of this document.

Mapped term-for-term to "Parallel work and final CI policy" in [GOAL.md](../../../../GOAL.md). Nothing in this section has been run by this task; during implementation CI stays deferred and intermediate milestones push with `[skip ci]` (current HEAD itself carries the marker).

| # | GOAL.md term | Entry requirement | State at HEAD |
| --- | --- | --- | --- |
| 1 | "all planned implementation through P08 integrated locally" | Every task through `P08-RELEASE` integrated in this checkout; only final validation, fixes, and sign-off may remain | Not met: 99 open tasks (section 3.1); P03 0/5 done, P04 0/4, P05 products 18/90, P06 0/5, P07 0/4, P08 0/4 done |
| 2 | "Confirm all writers have returned" | No active worker/writer holds any claimed resource | Not met while any `in_progress` claim stands (7 today, including this task's `w-p08`) |
| 3 | "identify the exact candidate SHA" | One full SHA named as the candidate; all evidence bound to it | Not met: no candidate exists; current HEAD `9e1f5abb9fbd50ac860b3165845e5126f63ec10d` is a claim milestone, not a candidate |
| 4 | "A percentage, completed phase or worker result cannot trigger CI" | 21.17% weighted completion and any single-task completion are explicitly non-triggers | Recorded here so the gate is not entered early on either |
| 5 | "full local CI equivalent once on that candidate, including workspace, architecture, catalogue, documentation, structure, application and platform checks" | Run once, locally, on the candidate SHA: workspace checks, architecture checks, catalogue checks, documentation checks (e.g. [check-documentation.ts](../../../../scripts/docs/check-documentation.ts), [foundation-progress.py](../../../../scripts/docs/foundation-progress.py)), structure check, application checks, platform checks (e.g. [check.py](../../../../scripts/testing/foundation/check.py)); fix failures locally and revalidate affected checks | Deferred by policy during implementation; do not run broad suites to "preview" the gate |
| 6 | "Reserve a fresh final candidate commit without any skip marker" | Skip-marker removal: the candidate commit message carries no `[skip ci]`; intermediate `[skip ci]` pushes stand until this commit | Not done; HEAD carries `[skip ci]` |
| 7 | "Verify ancestry and local checks against that candidate, then fast-forward push it" | Candidate descends from the verified remote tip; never force-push; reconcile divergence safely on rejection | Lead-only step |
| 8 | "confirm the open Foundation PR runs CI for that head" | The PR for `codex/erpx-dioxus-foundation` shows CI actually running (not skipped) for the candidate SHA; per [nextjs.yml](../../../../.github/workflows/nextjs.yml) the triggers are `pull_request`/`merge_group` (branch pushes to `development` only trigger), so the PR head is the surface to confirm | Pending the candidate; a skipped or missing check reads as pending, never pass |
| 9 | "Never dispatch production acceptance to obtain a CI result" | The workflow's `workflow_dispatch` acceptance job is not a CI substitute and stays undispatched for gate purposes | Binding constraint recorded |
| 10 | "Avoid duplicate workflow dispatches. Repeat only for necessary candidate fixes" | One final run; further runs only for candidate fixes, each a fresh candidate | Binding constraint recorded |
| 11 | "Record remote results separately from local evidence" | Handoff/verification records keep local-equivalent results and remote PR CI results as separate lines against the tested SHA | Binding constraint recorded |

Entry rule restated: final CI begins only when rows 1–4 hold. Rows 5–11 then execute once, in order, on the single candidate SHA. `P05-EXIT-NEXT-VERIFY` ("clean Web and macOS builds and installation at the final gate") is part of row 5's platform checks, not a preliminary to it.

## 6. Maintenance rules for this matrix

- The lead owns this file, the CSV register, and the queue transitions; workers fill their own product rows only inside a claimed scope, mirroring the claim discipline in [GOAL.md](../../../../GOAL.md).
- Every row change cites candidate SHA, evidence path, tester, and reviewer (section 2). A row without them is `unrun` by definition.
- Counts in section 3 are recomputed from [queue.json](../queue.json) whenever the queue changes; [progress.md](../progress.md) is regenerated by its generator, never hand-edited ([foundation-progress.py](../../../../scripts/docs/foundation-progress.py)).
- Waived requirements stay visible with remediation tracked separately; they never increment any pass count ([GOAL.md](../../../../GOAL.md) progress rules).
- Approval transitions follow section 1.3 only. In particular, `ready-for-owner-review` is computed from cell results plus the CORE/P06/P07/final-CI conditions — it is never set because a phase percentage looks high.



