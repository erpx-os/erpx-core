# P02-AI · AI supplementary menus, approval by impact, and per-field/per-item permissions

**Owner** Agent jointly with Policy and Billing · Document status: design complete (`P02-AI` in `queue.json` = `done` for the contract document only) · Runtime: built (supplementary-menu approval, per-field permission, and chart projection in `modules/agent/server`); `P07-MENU` and `P07-BILL` are integrated (`review`) and `P07-REVIEW` is `in_progress` in `queue.json` — built and unit-exercised, not certified and not Done by this document alone

## Scope

Only screens, forms, and separately stored data in declarative form added to the main menu are allowed; never replace main screens or change core system commands.
This document is the contract for the built runtime; schema and mock data remain the design-review fixtures, and runtime behavior is pinned by the owning tests.
Send an AI provider only the schema portion granted per-field permission under Permissions below (default-deny: locked fields, money fields, and fields without read permission must never be sent, even if the field name is visible on screen) and fictitious sample data only. Never send real data, field values, or structure of unpermitted fields. Seeing schema on screen is not per-field permission.
Menu definitions must always pass server-side validation; never rely on client-side checks alone.
Published menus must remain usable without calling AI and without depending on any provider.

## Approval by Impact

| Impact level | Example | Approval outcome |
| --- | --- | --- |
| Low (presentation only) | Spacing, layout, or display labels, without changing field values, defaults, validation, requiredness, visibility, permissions, data binding, schema structure, money fields, or audience | The human editor with publish permission may publish directly; AI must never publish itself |
| Medium | New field, wider audience, changed read/write/export permission | Previous version remains in use until new approval |
| High / prohibited | Replaces main screen, changes core command, executable code | Deny before publishing |
| Unknown or mixed | Mixed impacts across levels, or impact cannot be clearly assessed | Send for human review; never auto-publish |

Publishing is always a human action under organizational rules and role. AI may propose but cannot decide in place of a human. The low-level editor is the human publisher under this paragraph, not AI.
The low scope above is a presentation-only exception. Any doubt classifies as `Unknown or mixed`: send for human review; never auto-publish.
AI proposals touching field values (Field Suggestion) require explicit human confirmation or rejection item by item per [CONTEXT.md](../../../../CONTEXT.md); never blanket-approve all field values in one approval.
For a medium change, the new draft awaits approval while the published version keeps running uninterrupted.

## Per-menu, per-item, and per-field permissions

Check all three levels together for read, write, and export.
Menu-level permission determines who sees a supplementary menu; item-level determines which rows may be viewed and edited.
Per-field permission determines whether each field may be read, written, or exported. Never infer one level from another.
Users without money-field permission must not see, copy, or export that value, even if they can see the same item.

## Billing: BYOK, Local, and ERPX AI

| Channel | Who pays the provider | ERPX service fee |
| --- | --- | --- |
| BYOK (customer's own key) | Customer pays the provider directly | Not defined in this contract (do not interpret as 0); refer to the Commercial Catalog and a separately approved agreement |
| Local AI on the customer's own machine | Customer incurs no external provider call cost | Not defined in this contract (do not interpret as 0); refer to the Commercial Catalog and a separately approved agreement |
| ERPX AI (system pays on customer's behalf) | ERPX pays the provider first | Not yet defined in this contract; any user charge (if any) arises later only as defined below |

This contract does not define per-request charging. Monetary definitions follow [CONTEXT.md](../../../../CONTEXT.md) as follows: Measured Usage is not a charge amount; it is only an observation record bound to its source.
Verified Provider Cost requires statement evidence and complete reconciliation against the full statement before it may be charged; never charge from successful requests individually in place of reconciliation.
Rated Charge is the immutable result of applying the effective price revision to complete Measured Usage and Verified Provider Cost only, and is not an invoice. Invoice issuance and payment via Stripe are governed by CONTEXT.
This contract does not yet define price revision pricing, the ERPX service fee (including whether BYOK/Local is 0), the statement reconciliation cycle, or billing timing; these await a separate agreement and evidence. Mock data at design stage creates no Measured Usage or real cost, and the provider must never be switched without notifying the user.

## Allowed cases

1. A manager drafts a fictitious shift-record form and submits it for review; personnel review and publish by role.
2. A human editor with publish permission may immediately publish spacing or layout changes meeting the low definition (presentation only; no change to field values, defaults, validation, visibility, permissions, or schema structure).
3. A published supplementary menu remains readable and completable even if the AI call fails or the ERPX AI channel is not used.

## Denied cases

1. Replacing the main shift-close screen or changing core refund/posting commands is always denied before publishing.
2. Uploading executable code is denied; accept only declarative definitions verifiable server-side.
3. Sending real data or pulling real data via prompt or error is denied; send only per-field-permitted schema portions and fictitious data. Never send structure, names, or descriptions of fields without read permission, even if the screen shows that field name.
4. Unknown or mixed-level impact: send for human review; never auto-publish or silently drop.
5. Attempting to read, write, or export an unpermitted field is denied server-side on every channel. In an approved chart, an existing field that is not permitted in scope fails with `WORKSPACE_CHART_HIDDEN_FIELD` and a generic message that reveals no label, kind, or value; unknown, malformed, or duplicate chart fields fail with `WORKSPACE_CHART_INVALID`, non-numeric permitted fields with `WORKSPACE_CHART_NOT_AGGREGATE`, and fields whose extension binding is unapproved with `WORKSPACE_CHART_UNAPPROVED_FIELD`.
6. Applying or publishing an AI field-value proposal (Field Suggestion) without explicit human confirmation or rejection item by item is denied.

## Expected evidence

`P07-MENU` and `P07-BILL` are integrated (`review`) and `P07-REVIEW` is `in_progress` in `queue.json`; this document records their contract and the evidence their packets cite — it does not by itself certify any case Done.
Evidence must show each menu-definition version, impact level, human decision, and the version still in use.
Financial evidence must show source-bound Measured Usage, full-statement evidence and reconciliation to Verified Provider Cost, the price revision used, and Rated Charge (not an invoice); never present per-successful-request charging in place of statement reconciliation.
Evidence must show every per-field denial, its reason, and the channel used (BYOK, Local, ERPX AI).

## Limits

Design complete at document level. The supplementary-menu runtime (menu builder, approval gate, per-field permission, and chart projection) is built and covered by unit legs; Measured Usage measurement, statement reconciliation, and Rated Charge calculation are not yet built. Never claim certification or Done from this document alone; board status and packet evidence govern.
This document does not define the AI provider, price revision pricing, the ERPX service fee (including whether BYOK/Local is 0), the statement cycle, or model versions; these await a separate agreement and evidence. Never reuse the prior per-request charging rule.
Supplementary menus may touch only separately stored data and approved fields; never access core tables or commands directly.
