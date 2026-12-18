# P02-TEST · Test Design: Binding User Tasks, Permissions, and Business Outcomes to Evidence

**Owner** Quality jointly with module owners and the Foundation coordinator · Status: design contract only; this document provides no runtime, measurements, or certification
**Base** `codex/erpx-dioxus-foundation`, task `P02-TEST` (see [queue.json](../queue.json)). All examples use fictitious data to review reading and case-design method; they are not real test results

## 1. The Three Sources of Truth Every Test Case Must Bind

This document creates no work items of its own. Work items, permissions, and expected outcomes come from the registers and contracts below. Each test case must reference all three axes. Never design a test from a page name alone:

| Axis | Source | What is taken |
| --- | --- | --- |
| Work and permissions | [`../trace/`](../trace/) | Trace row ID, user task, role, Company/Branch, the three permission types, expected business outcome |
| Mounts and routes | [`../mounts/`](../mounts/) | Rust registration IDs and file locations; then verify against the app contract the opening surface, deep link, and API version |
| Sibling contracts | [`access.md`](access.md) [`app.md`](app.md) [`data.md`](data.md) [`transactions.md`](transactions.md) [`ui.md`](ui.md) [`extensions.md`](extensions.md) [`operations.md`](operations.md) | Per-field permission rules, manifest, share/revoke, transactions and unknown outcomes, visuals and motion, extension menus, development baseline and release |

Binding rules applicable to every case:

- Example IDs in this document follow `T-<product code>-<two digits>`, e.g. `T-POS-04`, and are a writing template only. Real IDs use the `case_id` from [intents/](../intents/) and [trace/cases.csv](../trace/cases.csv). A case counts as complete only when it binds a mount from [mounts/inventory.json](../mounts/inventory.json) with confirmed status, or records the reason when no endpoint exists, e.g. a device-side layout. Unconfirmed mounts do not count as complete.
- Each trace row has at least one positive case, one denial case, and one failure/recovery case for each applicable type. Read-only work needs no write-command failure case, but must include no-read-permission and stale-data cases.
- Write expected outcomes from the data owner's result, not from the screen. Correct display of that result is separate. Never pass a case merely because the page opened or a smoke check passed.
- Record every unrun case as `unrun` with reason and next step. Never report it as passed or omit it silently.
- The examples in §5 are a case-writing template only. Real files now exist in [trace/](../trace/), [mounts/](../mounts/), and [intents/](../intents/), but the examples do not yet bind real `case_id` values. Before running, replace IDs, examples, and fictitious values with values from those files without changing the binding structure.

## 2. Mandatory Fields for One Test-Case Record

| Field | Must specify |
| --- | --- |
| Case ID and source | `T-...` paired with the row ID in `../trace/` and the ID in `../mounts/` |
| User task and success outcome | Goal in user language, and observable business outcome (amounts, status, documents) |
| Context and permissions | Holding, Company, Branch/Department, role, and applicable shared/configure/act permissions, with permission version |
| Command type | Command or Query, stated explicitly; a Query must not change business state or send a hidden command |
| Steps and initial data | Reproducible fictitious data, preconditions/outcomes before action, and the actual sequence clicked or sent |
| Expected result: positive/denial/failure | Verifiable success result, denial reason and error type, or recovery path and residual state |
| Surface and platform | Standalone/Shell/separate window; Blitz Web, fallback Web DOM, or macOS Native; window size |
| Evidence | Confirmed SHA, actual command, tool versions, observed result, reviewer, and residual gaps |

## 3. The Three Outcome Types That Must All Be Designed

| Type | Meaning | Must be visible in evidence |
| --- | --- | --- |
| Positive | Authorized actor completes the action and obtains the data owner's defined result | Before/after results for every affected owner; entry counts exactly one-to-one with commands |
| Denial | No permission; different Company/Branch; locked or out-of-range field; self-approval; expired permission; or outside the N/N−1 range | Server-side denial, error type, and unchanged data state; never rely on hiding a button |
| Failure (failure/recovery) | Network loss; unknown outcome; duplicate submission; destination timeout; migration failure; or surface switch mid-task | Original command ID retained; awaiting-result state with last-checked time; and confirmation path or investigation-case opening |

## 4. Reference Product Matrix

The detailed examples in §5 cover Core and the first eight products in the [queue.json](../queue.json) work-group order. The remaining P05 groups in queue.json (Apps, Recruit, Learn, Support, Service, Legal, Manufacturing, IT, CRM, and Customer) use exactly the same binding structure and outcome types: bind new cases to real trace and intents rows for that product and never borrow another product's cases. Booking, Forms, and Portal have no P05 work in queue.json yet; treat them as ownerless, unsupported gaps and do not invent matrix rows for them. Account and Admin belong to Core P04 work per the CORE row below, not to P05.

| Code | Product/scope | Register work group | Rule owner deciding the outcome |
| --- | --- | --- | --- |
| CORE | Core, Shell, account, and Tiles + Inbox | P03, P04-LOGIN, P04-SHELL | Identity and Access, Organization |
| POS | Cash point of sale and receipts | P05-POS, P02-TX | POS (no row yet in [words.md](../delivery/words.md); bind the owner per trace) |
| PMS | Reservations, stays, and guest accounts | P05-PMS, P02-TX | PMS (no row yet in words.md; bind the owner per trace) |
| FIN | Accounts, tax, and periods | P05-FINANCE | Finance |
| PPL | People, payroll, and benefits | P05-PEOPLE | People/HR and Identity and Access |
| SAL | Sales and customers | P05-SALES, P05-CRM, P05-CUSTOMER | Sales (Customer has no row yet in words.md; bind per trace) |
| SUP | Purchasing, stock, and supply chain | P05-SUPPLY | Inventory and Quality |
| AST | Assets and maintenance | P05-ASSETS | Owner binding in words.md and trace pending |
| PRJ | Projects and tasks | P05-PROJECTS | Owner binding in words.md and trace pending |

The abbreviations FIN, PPL, SAL, SUP, AST, and PRJ in the table and §5 examples are document-local template codes only, not official product codes. Before running, rely on the work-group codes in queue.json and the owners in trace/intents.

## 5. Per-Product Case Examples (All Fictitious; No Real Runs Yet)

Every example below follows the §2 mandatory fields in abbreviated form and does not yet bind a real `case_id` or mount. Source files exist in [`../trace/`](../trace/), [`../mounts/`](../mounts/), and [`../intents/`](../intents/); bind them before running every case. Never treat these examples as runs or count them toward coverage.

### 5.1 CORE — Sign-in, Company selection, and role-based start page (`T-CORE-*`)

| Case | Type | Permissions and steps (brief) | Expected result |
| --- | --- | --- | --- |
| T-CORE-01 | Positive | Person with an Assignment in the selected Company opens Shell via a valid deep link | Sees role-based Tiles and the urgent-work Inbox; numbers and last-known times match the owner; the first window's draft is unchanged |
| T-CORE-02 | Denial | User opens a product or Company without permission, or uses context after switching Company | Server-side denial; no other Company's data visible; stale callbacks after a context switch are denied |
| T-CORE-03 | Failure | Same task opened standalone, in Shell, and in a separate window; connection lost mid-task | Drafts stay separate per window; awaiting-result state visible and work can resume once the owner confirms; never confirm amounts from stale data |

### 5.2 POS — Sale, payment, room-charge posting, and refund (`T-POS-*`)

| Case | Type | Permissions and steps (brief) | Expected result |
| --- | --- | --- | --- |
| T-POS-01 | Positive | Authorized cashier submits a THB 1,500 room-charge command with a command ID | POS records one command; PMS posts the room entry once; the receipt closes only that bill; before/after totals reconcile |
| T-POS-02 | Denial | Refund requested without approval authority, or the same command ID reused with THB 1,400 / a different room | Server denies direct-access approval; opens an investigation case for ID reuse with a different payload; no additional posting |
| T-POS-03 | Failure | PMS receipt missing or wait timed out; POS opened standalone without PMS | Retains awaiting-result state; poll with the same ID until confirmed; standalone POS disables room-posting and sells normally at the counter; re-reading the report does not re-charge |

### 5.3 PMS — Reservation, stay, and guest account (`T-PMS-*`)

| Case | Type | Permissions and steps (brief) | Expected result |
| --- | --- | --- | --- |
| T-PMS-01 | Positive | Authorized Front Desk opens a stay and receives an additional POS entry with the same ID after a retry | Guest account increases once; stay status and balance match the receipt; resubmission with the same payload yields the same result |
| T-PMS-02 | Denial | Posts to a guest with no stay, a closed room, or across Company/Branch | PMS clearly denies: no stay permission in that scope; creates no entry and does not retry posting automatically |
| T-PMS-03 | Failure | Partial result: PMS committed but POS has not confirmed; day-end close attempted while pending | Retains partial state; suspends dependent steps; records the reason in a single Inbox case; does not double-count revenue or close the day on behalf of the result |

### 5.4 FIN — Posting, tax, and period close (`T-FIN-*`)

| Case | Type | Permissions and steps (brief) | Expected result |
| --- | --- | --- | --- |
| T-FIN-01 | Positive | Accountant posts from a confirmed source document in an open period | Journal and balances change together per Finance rules; source document identifiable; re-reading does not re-post |
| T-FIN-02 | Denial | Directly edits/deletes a posted entry, edits source stock/bills, or posts across a closed period | Denied and directed to the owner's correction/void command per owner rules; never silently changes balances retroactively |
| T-FIN-03 | Failure | Period has pending unknown-outcome transactions, or a cross-system command yielded only a partial result | Suspends period close for the dependent portion; shows pending items with last-checked time; does not count the period as closed |

### 5.5 PPL — People, positions, access rights, and payroll (`T-PPL-*`)

| Case | Type | Permissions and steps (brief) | Expected result |
| --- | --- | --- | --- |
| T-PPL-01 | Positive | HR creates a Position and grants a person an Assignment with an expiry window | Position grants no app rights itself; Assignment grants scoped rights expiring as scheduled; applied permission version visible |
| T-PPL-02 | Denial | Uses an expired/revoked Assignment, or self-approves via a second account | Server denies immediately; a second, distinct approver is required; no automatic substitute permission while offline |
| T-PPL-03 | Failure | Payroll or leave Query retried while read data is stale | Read-only; changes no state and sends no hidden command; shows last-known time and never uses stale amounts to decide pay eligibility |

### 5.6 SAL — Sales, customers, and delivery (`T-SAL-*`)

| Case | Type | Permissions and steps (brief) | Expected result |
| --- | --- | --- | --- |
| T-SAL-01 | Positive | Authorized seller creates a sales order and reads the customer view from the Customer owner | One sales order links Commerce and Finance documents via published contracts; never writes another owner's tables directly |
| T-SAL-02 | Denial | Reads/edits customers/orders across Holding or Company, and calls an N+1 provider version | Server-side denial; retains the working version; does not open menus of the denied version |
| T-SAL-03 | Failure | N−1 consumer uses original fields after the provider moves to N, with stale summary data | N−1 semantics retained per manifest; shows last-known time; never copies DTOs into two sets |

### 5.7 SUP — Purchasing, receiving, stock, and quality hold (`T-SUP-*`)

| Case | Type | Permissions and steps (brief) | Expected result |
| --- | --- | --- | --- |
| T-SUP-01 | Positive | Authorized receiver receives goods against a purchase order and records the stock movement | On-hand quantities and lots match the goods receipt; resubmission with the same ID does not duplicate stock |
| T-SUP-02 | Denial | Receives despite a Quality lot hold, or lacks cost-field read permission | Receiving connector denies per the hold decision; fields without read/write/export permission are denied per field |
| T-SUP-03 | Failure | Stock destination unresponsive after receiving, or branch split while a Field still lacks a share decision | Retains unknown outcome and stops sharing unregistered Fields by default; never sends to await a later result |

### 5.8 AST — Assets, repairs, and fault reports (`T-AST-*`)

| Case | Type | Permissions and steps (brief) | Expected result |
| --- | --- | --- | --- |
| T-AST-01 | Positive | Custodian registers an asset and opens a repair task per permissions in own Branch | Asset register and task history created once; related tasks linked without writing Maintenance tables across owners |
| T-AST-02 | Denial | Edits assets or closes tasks across Branch/Company without act permission | Server-side denial; original history retained; Auditor read-only permission cannot change business data |
| T-AST-03 | Failure | Task pending across a branch split, or destination result lost during closure | Transferred task needs owner and approvers on both sides; late receipt adjusts the original case; no duplicate task opened |

### 5.9 PRJ — Projects, tasks, and project costs (`T-PRJ-*`)

| Case | Type | Permissions and steps (brief) | Expected result |
| --- | --- | --- | --- |
| T-PRJ-01 | Positive | Authorized project lead opens a project, logs tasks, and records costs against the approved budget | Tasks and costs bind to a single project; cost reports read from the owner without reading Finance tables directly |
| T-PRJ-02 | Denial | Posts costs beyond a locked budget, changes a superseded task version, or crosses Branch | Denied for locked/out-of-range field or version mismatch; must request permission or a new version in the current context |
| T-PRJ-03 | Failure | Two windows edit the same cost concurrently, or a report Query repeats during writing | Latest version wins per owner rules; the other window sees a clear conflict; repeated Query changes no amounts |

## 6. Cross-Platform Checks: Visuals and Motion

This group uses the criteria in [`ui.md`](ui.md) and is not a pass until run on a working prototype from P03-RENDER onward. Every product must submit the same evidence set, split by surface.

| Dimension | What to exercise | Pass criteria | Fail criteria that must not pass |
| --- | --- | --- | --- |
| Platform | Dioxus Blitz Web, fallback Web DOM, and macOS Native on the same primary task; same scenarios and pass criteria on every surface, including the duplicate-write ban and the visual/motion criteria in this table | Task, permissions, and results match on every surface; never select the web renderer before fallback Web DOM checks finish, per [architecture.md](../architecture.md) and ADR-059 | One surface duplicates writes, truncates permissions, returns a different owner result, or fails the same visual/motion criterion as another surface |
| Window size | 360, 768, and 1,440 CSS px, resized live during work | Narrow screen places Inbox below Tiles; primary commands and selected rows remain; focus does not jump | Text truncated, totals/primary commands lost, or layout breaks when font size increases |
| Horizon + Pulse visuals | Compare against the chosen prototype on key pages: POS start page/dense tables; Core/Account/Shell forms and approvals | Fast to read; aligned numerals; selected row and totals prominent; imagery never obscures numerals or primary commands | Temporary components used, decorative imagery obscures errors, or still copies the Next structure one-to-one |
| Motion | Reduced-motion mode; open from selected item; return to original position; resize during motion | Immediate response on activation; state and focus complete without relying on hover or drag | Primary task requires hover/drag/motion to complete, or focus is lost after opening/closing details |
| Input | Keyboard-only; keyboard search; paste IME Thai text; long text | Draft never lost; focus returns to the original or error field; primary task completable by every input method | Draft leaks across windows/Companies, or IME corrupts text with no recovery |
| Screen states | Loading, empty, error, offline, resumable, and awaiting-result | Never relies on color alone; shows last-known time for stale data | Uses stale results to confirm amounts/permissions, or merges awaiting-result with denial into one state |

Required visual/motion evidence: screenshots from the real app and short clips of the primary task on Blitz Web, fallback Web DOM, and macOS, comparing narrow and wide screens, with success, denial, error, and resume outcomes split by window size and input method; and comparison of identical data, role, window size, and business state across standalone, hosted, and separate-window views

## 7. Metrics and Reading Results

Quantitative targets (file size, load time, beauty score) are not yet set until measured on a working prototype per [`../architecture.md`](../architecture.md) and [`operations.md`](operations.md). This contract's metrics therefore primarily measure binding completeness and behavior:

| Metric | How counted | Reading |
| --- | --- | --- |
| Binding coverage | Rows in [`../trace/cases.csv`](../trace/cases.csv) with a real `case_id` from intents/trace and a confirmed ID in [`../mounts/inventory.json`](../mounts/inventory.json), versus all rows for that product | Any row missing an axis — including unbound `T-<product>-*` templates in §5 — counts as open, not covered, and stays out of the coverage fraction |
| Outcome-type balance | Count of Positive, Denial, and Failure cases per trace row and per product | A product with positives only and no denial or failure is incompletely designed |
| Real-run results by type | Pass/fail/unrun split by Positive, Denial, and Failure, and by platform | Each `unrun` needs reason, reviewer, and next step; never fold into pass |
| Cross-owner reconciliation | Before/after results for every owner a single command affects; entries counted per command ID | Must be one-to-one; resubmission or re-opening a report must not add entries |
| Visual/motion quality | §6 checklist per dimension, per product and window size | Failing any dimension's fail criteria fails that dimension; never average it away |
| New-flow ease | Steps and repeated fields versus the original entry in the trace row; record the reason for change | Fewer steps must not reduce permissions or confirmation results; this checks design, not release readiness |
| N and N−1 compatibility | Caller cases for both versions against changed contracts per [`app.md`](app.md) | N−2 and N+1 must be denied before activation, retaining the current version |

The remote status-polling retry proposal of 5, 15, and 60 seconds in [`transactions.md`](transactions.md) is only a proposal. Written approval from both owners is required before it can serve as a pass criterion; never report a pass on this cadence without approval.

## 8. Retirement Signoff for Legacy Work

Retirement signoff confirms a legacy capability can be retired safely, separately from P08-RELEASE approval and from development completion. If signoff is incomplete, retain the legacy work and record the gap; never delete it to improve numbers.

| Condition | Minimum evidence | Expected signatory |
| --- | --- | --- |
| Every trace row for the capability has Positive, Denial, and Failure cases actually run on the confirmed SHA | §2 records with observed results and reviewer, split by platform and surface | Data owner jointly with Quality |
| Mount bindings complete and legacy deep links open with the same result | Trace and mount IDs in every case record; no `unrun` without a reason remains | Product owner jointly with the Foundation coordinator |
| No cross-Company/Branch, per-field, or N/N−1 permission escape passes | Server-side Denial cases on every path, including direct API entry | Identity and Access, or that permission's owner |
| Unknown outcomes, resubmissions, and partials create no duplicate entries | Reconciled before/after for every affected owner; one Inbox case per scope | Command owner and destination owner |
| Revoked values do not revive via cache, late events, index, or backup | P06-REVOKE and P06-EXIT results per [`data.md`](data.md) where applicable | Source data owner |
| Residual gaps declared explicitly | `unrun` list, limitations, and replacement work with owner and legacy-deletion conditions | Accepting reviewer and next-work owner |

Retirement sequence: record the reason and approver before deletion. Never retire a capability because a new page file exists or a smoke check passed. One new page may replace several legacy entries and one task may accept several entries; record many-to-one or one-to-many mappings explicitly in trace before signing.

## 9. Expected Evidence and Limitations

Minimum evidence per product at review: complete §2 case records on a confirmed SHA; pass/fail/unrun list split by outcome type and platform; §6 screenshots and clips; cross-owner amount impacts; and residual gaps. Related runtime work sits in P03-RENDER, P03-CAT, P04-LOGIN, P04-SHELL, P05-<product>-04, P06-OFF, P06-RETRY, P06-REVOKE, P06-EXIT, P07-MENU, P07-REVIEW, P07-BILL, and P08-MATRIX per each task's scope. Never cite this P02 document in place of those results.

Limitations of this version:

- Design contract only. `done` status for P02-TEST in queue.json means design complete; it certifies no working renderer, surface, or cross-platform behavior, and contains no measurements or size/time figures. Real runs start at P03 onward.
- §5 examples use fictitious data with deliberately abbreviated steps and no real-row binding yet. Replace them with real rows from [`../trace/`](../trace/), [`../intents/`](../intents/), and confirmed points from [`../mounts/`](../mounts/) before running; never substitute them for permission tests against real customer data.
- Fallback Web DOM must pass the same scenarios and criteria as Blitz on every §6 dimension, including the duplicate-write ban. Grant no exception for the duplicate-write ban alone and lower no visual/motion criteria. Enterprise in the private repo is out of scope and reachable only via public contracts.
- If trace or mounts change product codes, owners, or outcome meanings, update the bound cases in the same task; never edit this document separately from both sources.

References: [Foundation architecture](../architecture.md) · [work register](../queue.json) · contracts [`access.md`](access.md) [`app.md`](app.md) [`data.md`](data.md) [`transactions.md`](transactions.md) [`ui.md`](ui.md) [`extensions.md`](extensions.md) [`operations.md`](operations.md) · files created by other workers [`../trace/`](../trace/) [`../mounts/`](../mounts/)
