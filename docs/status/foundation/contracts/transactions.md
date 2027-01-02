# P02-TX · Transaction, retry, and unknown-outcome contract

Status: design document only — items §9 lists as undecided are not conclusions. Runtime is not built and not certified as live.

## 1. Owners and scope

- Source-command owner: POS owns the command ID, company/branch scope, and posting intent.
- Destination-record owner: PMS owns the stay, room charges, and destination commit outcome.
- The transaction coordinator owns command status and creating an Inbox case when the outcome cannot be confirmed.
- This scope covers cross-system commands only; it does not change read permissions, ledger entries, or day-close rules.
- The Finance ledger-posting step and inventory/revenue are outside this contract (see [owner boundaries](../delivery/boundaries.md)). This contract does not define the third step in §3 and does not guarantee those owners' outcomes.
- Standalone POS without PMS must disable room food-charge posting and continue selling normally.

## 2. Command ID and payload identity rules

- Define a stable command ID, source scope, and payload identifier before the first send. Never recreate them between retries.
- Store the command-ID/payload pair in the caller's transaction before every send, even with a shared database.
- With a shared database, keep the single existing caller transaction and commit the destination outcome together with the source outcome.
- With separate servers, automatically query the original receipt by the same ID, even after a program restart.
- A status lookup by the same ID must never create a new business command or duplicate an entry.

## 3. Example workflow: POS posts a food charge to a room (1,500 baht is a hypothetical example amount, not a threshold)

1. POS checks company/branch authorization, records the 1,500-baht command with its ID and payload, then sends it through the port.
2. PMS checks the stay and posts once to the specified room under the same command ID. An explicitly addressed charge carries its property, account, and stay in the signed envelope; the destination posts only to that address within its bound property and denies any other property instead of substituting its configured room. A charge_to_room envelope without an explicit signed address is denied; the destination never substitutes its configured room for a POS charge, and a changed address for the same command is conflicted rather than reposted. The signed address is bound into the payload hash and stored with the command intent on both installations, so a repeat after restart returns the stored receipt without executing the destination owner again, while a changed address is detected from the stored binding and conflicted.
3. PMS returns the receipt to POS to close that bill's command and perform the next in-contract step exactly once (the Finance ledger step is outside this contract per §1).
4. If the receipt is lost, POS shows awaiting-outcome status and keeps the amount pending. Do not treat as succeeded or failed without evidence.
5. Background reconciliation queries PMS by the same ID and updates POS status only once the outcome is confirmed.

## 4. Local and remote retry

**Local retry** means resending the same command within POS scope without creating a new PMS entry.

- Resend only when command ID and payload are exactly identical and no destination confirmation exists yet.
- Same ID but different amount, room, company, or branch: deny immediately and open a review case; do not forward.
- Clear pre-send errors, such as failed authorization or incomplete data, end as denied; do not retry automatically.

**Remote retry** means calling PMS again with the same ID when the network or destination times out.

- Never debit or post again merely because the response timed out; treat it as an unknown outcome first.
- Proposed example retry times for status reads only are 5, 15, and 60 seconds after an unknown outcome. These are proposed examples, not certified defaults, and are not yet mandatory.
- Maximum query attempts and stop conditions are undecided (§9); do not claim automatic stop after any number of attempts is settled.
- The system must never automatically decide an unknown outcome as succeeded or failed. Keep awaiting-outcome/conflicted status and open an Inbox case for human review per §6.
- Both owners must approve timing and attempt counts in writing before live use. Do not use example values claiming they are certified.

## 5. Unknown outcomes under CQRS

- Keep six distinct statuses: not yet sent, awaiting outcome, denied, partial, confirmed, and conflicted. Never merge awaiting-outcome with denied, or conflicted with awaiting-outcome.
- Write commands are decided only by the command owner. Lagging read summaries cannot confirm amounts.
- Status reads must return the latest known status with its check time, under the original company/branch authorization.
- Re-reading, reopening a report, or refreshing a screen must not charge or post again.
- If the two systems disagree on the outcome, keep conflicted status pending confirmation. Never pick a side automatically.

## 6. Compensation and Inbox

- Compensation is allowed only when the destination posted successfully but the source step is stuck or failed, and only after the destination outcome is confirmed.
- Compensation must be a new command with a new ID referencing the original ID. Never delete or retroactively edit the destination receipt.
- For a wrong payload, such as posting to the wrong room, this contract provides no compensation path (§9). Do not substitute the path above; open an Inbox case for human decision.
- Open one Inbox case per unknown-outcome command ID when the outcome cannot be confirmed or systems conflict. Company/branch is supporting case data only, not a case-merging key.
- A second unknown-outcome command in the same company/branch must open its own separate case. Never merge over or discard the other command's payload. Merging multiple commands into one case (if done) is undecided (§9).
- Never close a case or decide an outcome automatically; a person must review it per the case assignee.
- An Inbox case stores command ID, payload, company/branch scope, send time, latest query time, and review assignee.
- A late-arriving receipt updates the same case; do not open a duplicate. Reading a case must not close reconciliation by itself.
- Day-close with pending unknown-outcome commands must suspend steps dependent on that outcome and record the reason in the case.

## 7. Allowed and disallowed cases (amounts and rooms in the table are hypothetical examples, not thresholds)

| Case | Designed outcome |
|---|---|
| POS sends 1,500 baht; PMS commits, receipt lost | Keep awaiting outcome, query same ID; room amount increases once. |
| Resend same ID and payload after timeout | Allowed. Query only, or idempotent resend only. |
| Reuse same ID with 1,400 baht or another room | Disallowed. Deny and open a review case. |
| PMS clearly denies: no such stay | Ends as denied. Do not retry posting automatically. |
| Network drops before reaching PMS, provably unsent | May send first time once under the same ID. |
| Partial success: PMS only, POS unconfirmed | Keep partial status. Do not day-close or double-count revenue. |
| Re-read report many times with same ID | Allowed. Read-only; amount unchanged every time. |
| Open standalone POS without PMS | Disable room-posting button; sell at counter normally. |

## 8. Future expected evidence (no measurements or test results yet)

- Future P06-RETRY test results: after restart, duplicate receipt, destination unreachable, and partial outcome.
- The guarantee this contract can make is limited to the PMS room amount increasing exactly once per command ID. Inventory, PMS revenue, and Finance ledger posting are evidence owned by those owners, not guarantees of this contract.
- Records of one Inbox case per unknown-outcome command ID, with query times and updates when receipts arrive late, including a separate case for a second command in the same scope.
- Tests separating commands from reads; unauthorized cases; different-company cases; and resends that both succeed and are denied.
- 5, 15, and 60 seconds are proposed example values only. Written approval of attempt counts and timing from both owners is required before live use.

## 9. Undecided limits

- Maximum query attempts, retry stop conditions, receipt retention period, and who may close an Inbox case in the live system are not yet set. While undecided, never decide an unknown outcome automatically; keep the status and open an Inbox case for human review.
- Merging multiple command IDs into one Inbox case by scope is undecided (currently one case per command ID per §6).
- Notification channels, compensation/reversal for wrong-room/wrong-payload postings, and cross-day-close reconciliation are undecided. These cases must go through an Inbox case until a separate decision exists.
- All examples are hypothetical design data. No measurements or runtime certification exist yet.
- If this contract changes, test every supported caller version N and N-1 per the main specification.

References: [Foundation architecture](../architecture.md) · [owner boundaries](../delivery/boundaries.md) · [Foundation work queue](../queue.json)
