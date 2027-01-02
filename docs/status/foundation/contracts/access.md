# P02-AUTH · Offline Branch Identity, Roles, and Per-Field Permissions

**Owner** Identity and Access jointly with Organization · Status: design document completed; no supporting runtime yet. Do not interpret this as a working runtime · Owner-scope reference at [boundaries.md](../delivery/boundaries.md)

## Scope

Bind together the individual, Holding account, company, branch, department where relevant, role, grant revision, and window-specific context. Enforce boundaries on every server-side command and, when offline, at the branch. Always keep the three permission kinds separate: shared permission, configuration permission, and action permission. A window ID is only a navigation key; never use it in place of permission. This contract defines only the permission scope — who may do what, where, and whether it is still fresh. Room prices and service charges belong to PMS per [boundaries.md](../delivery/boundaries.md); Identity does not set prices.

## Offline Branch Identity (HQ Branch Offline)

A disconnected branch uses a separately approved branch identity to keep working on its LAN without waiting for HQ. Condition per individual user: that user must hold an approved, unexpired full grant. Freshness of organisational evidence follows ADR-025, and the scope applies only to that same branch; never extend it to another branch or company. Values known to be outside the most recent fresh permission range must be rejected immediately, even offline; never approve provisionally and review later.

| Role | Configurable | Actionable | Notes |
| --- | --- | --- | --- |
| HQ Admin | Locks fields, defines permission ranges, delegates authority to branches | Approves replacement permissions | Owner of per-field permission scope; not owner of PMS room prices |
| Branch Manager | Configures within delegated fields and ranges | Records bookings at PMS prices and rules within delegated permission | Usable offline when the full grant is fresh and unexpired |
| Branch Staff | No | Enters data in unlocked fields | Must not set policy |
| Auditor | No | Read and audit history only | Must not modify business data |

## Per-Field Authorization

HQ chooses per field among three options: lock the field, define a bounded allowed value range, or delegate that specific field to the branch to configure. A locked field rejects every write; a ranged field rejects out-of-range values. Delegation must state the field, range, and grant revision explicitly; never imply that permission for one field covers another. These ranges are permission scope only. Prices and PMS room-price/service-charge rules belong to PMS; price figures in this document are illustrative examples, not pricing policy.

## Replacement Permissions Exit Matrix

| Exit scenario | Existing permission | Replacement permission | End condition |
| --- | --- | --- | --- |
| Role holder resigns / transfers branch | Existing permission no longer usable | HQ-approved successor, per field | Effective when recorded and the new grant revision is published |
| Permission expires while offline | Stop writing immediately | No automatic replacement; wait to reconnect | Request new permission only after reconnecting |
| HQ revokes delegation | Branch can no longer use the previous range | Reverts to the HQ-locked value | Enforced immediately on the next connection round |
| Same individual uses a second account to approve self | Self-approval rejected | Second approver, a different individual | Exits when approval by two individuals is complete |
| Window/company context changes | Previous command unusable | Must request permission for the new context | Stale callbacks after a context change are rejected |

Identity and Access owns this matrix. Replacement permission is issued only with complete evidence of individual, time period, and grant revision. Every replacement must be revertible to HQ policy when that party revokes it.

## Allowed Cases

1. Offline Branch Manager sets a room price of 2,500 baht within the most recent fresh range of 2,000–3,000 baht — succeeds (illustrative example, not a pricing criterion).
2. HQ locks the discount field; Staff edits other unlocked fields as usual.
3. A second window uses the Auditor role read-only, without changing the draft in the first window.

## Denied Cases

1. Staff edits a locked field, or Manager sets a price of 3,500 baht outside the 2,000–3,000 baht range — rejected (illustrative example, not a pricing criterion).
2. Expired permission or stale organisational evidence — no writes until freshly valid per ADR-025.
3. The same individual uses a second account to approve their own item — rejected; a second approver is required.
4. Stale callback sent after a window or company context change — rejected immediately.
5. A value known to be outside the most recent fresh permission range, even offline and unexpired — rejected immediately; never approve now and review after reconnecting.

## Expected Evidence

Verify with P04-LOGIN, P04-SHELL, and P06-OFF when the pilot-usage stage opens. Time case (illustrative example; figures are not pricing criteria): if the lowest price of the permission range changes to 2,300 baht at 10:15, a booking of 2,100 baht at 10:10 that was within the then-fresh range stands. Booking of 2,100 baht at 10:30: if the branch already knows the new range and evidence is still fresh per ADR-025, reject immediately — never approve and review later; if the branch does not yet know the new range and the user holds an approved, unexpired full grant, decide against the most recent fresh range known at that time. Correcting the price after reconnecting is a PMS matter, not this contract's. Evidence must always show the per-field denial record, the grant revision used, and the most recent time known.

## Limitations

This contract is a design only; do not claim that runtime, permission storage, or synchronisation already works. Offline identity applies only to the LAN of the approved branch; it does not cross companies or other branches. Permission ranges and per-field scope must come from the latest verifiable HQ source, while prices and pricing rules belong to PMS; stale data must never decide permission in place of its owner.
