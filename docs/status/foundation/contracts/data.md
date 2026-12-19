# P02-DATA · Data sharing, per-field retention, revocation, and permanent detachment

**Status** Design draft only; not yet a runtime, schema, or API specification, nor evidence of actual use
**Owner** Originating data owner jointly with branch operator; the head-office approver must be the person authorized under the agreement
**References** `docs/status/foundation/architecture.md`, `docs/status/foundation/queue.json` Task `P02-DATA`. All examples use fictitious data.

## 1. Scope and definitions

This contract defines, for one application, one record type, and one stable Field ID, whether it may be shared with head office, how long the central copy is retained, when the central copy is revoked, and what a detached branch may take with it for continued use.
Shared keys alone do not create joint ownership; the responsible party must be named in the signed agreement, together with contributor scope and effective date.
Terms specific to this contract: sharing, retention, revocation / withdrawal of the central copy, permanent detach, and portability.

## 2. Per-field register to decide before sharing

Every field sent to head office must have the following entries in the agreement register. Missing any entry means undecided; stop per Section 4.

| Item | Required specification |
| --- | --- |
| Application and record type | e.g. `customer` in the CRM application |
| Stable Field ID | e.g. `customer.phone`, `customer.date_of_birth`; do not change meaning without amending the register |
| Sharing | Shareable, shareable masked, or not shareable, with purpose |
| Central-copy retention | Retain, apply existing deletion/anonymization rule, or per-field period |
| On branch detachment | Keep at centre, revoke central copy, or take to branch for continued use |
| Approver and effective date | Approving person or role, start date, and change conditions |

## 3. Allowed cases

- A signed branch sends `customer.phone` to head office for contact under the agreed purpose; the originating data owner still decides amendment and revocation.
- When retention conditions expire, the central copy is anonymized or deleted under that field's existing rule, without creating a case-specific rule.
- On detachment, use standard revocation by default, with per-field exceptions allowed — e.g. delete the central `customer.phone` copy while the existing `customer.date_of_birth` rule continues anonymizing without amendment.
- A detached branch takes only register-permitted portable data, per a pre-approved appendix, with replacement users able to sign in before cutover.
- Open work is closed, reconciled, or approved for carry-over item by item before cutover per Section 6.

## 4. Denied or stop cases

- Default deny unknown or unregistered fields; never send to see what happens.
- Stop sharing or detachment immediately if required data is undecided in the register; record the open work without copying deleted or unauthorized values.
- Never resurrect revoked values via cache, late events, index, backups, or restore; finding such values is a contract violation — remove them and record the cause.
- Never delete or alter shared evidence under hold; keep the original evidence and record the pending action instead.
- End users must not self-approve per-field exceptions; use the agreement approvers from both sides.

## 5. Permanent detachment

Permanent detachment covers both extracting data from the shared store and decommissioning the branch server. Prepare a rehearsal manifest, the agreed approvers, and pre-approved replacement access.
Before cutover, confirm the two sides are separated, totals reconcile, retained evidence remains readable, there is a single writer authority per write point, and a rollback plan exists.
After permanent detachment, neither the former branch nor head office may overwrite the other's data. Reconnection requires a new agreement, not implicit cancellation of revocation.

## 6. Open work policy

Outstanding stock and finance work must be resolved before cutover: unreconciled inventory, open purchase or sales orders, unpaid invoices, and transactions with unconfirmed outcomes.
Each carried-over item must name its owner, carried amount, approvers from both sides, and closure date. Never carry over unreconciled items implicitly or items without an owner.
During detachment rehearsal, do not start new outstanding items within the detachment scope unless recorded in the rehearsal manifest with outcome owner and original order ID.

## 7. Expected evidence

Relevant acceptance tasks: `P06-REVOKE` for revocation and `P06-EXIT` for permanent detachment. Minimum expected evidence:

- Signed agreement with per-field register, approvers, contributor scope, and effective date
- Detachment rehearsal manifest and pre-cutover reconciliation results, including the pre-cutover rollback plan
- Two-sided separation check, reconciled totals, retained shared evidence, and holds still respected
- Evidence of replacement sign-in, single writer authority, and no resurrection of revoked values via cache, late events, index, or restore
- Record of open work closed or carried over item by item with both sides' approvers

## 8. Limits and open work

Design only. This contract does not certify that runtime, actual deletion, anonymization, or detachment mechanisms exist, and does not define schema, API, per-field retention periods, or backup/restore methods.
Retention periods, critical decision values, and hold scope must be defined in the per-field register and agreement for each use case before implementation.
Open decisions remain: what counts as service-essential data, per-field exceptions beyond Section 3 examples, and how to prove caches, indexes, and backups do not resurrect revoked values.
