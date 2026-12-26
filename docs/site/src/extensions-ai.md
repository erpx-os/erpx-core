# Extensions and AI

> **Status: Planned. Design complete, runtime not built.** The rules on this page are the approved design contract. Building menus and forms with AI, approval by impact, simulated billing, and the Community and Enterprise boundary are planned work and are not certified.

## What AI may do

AI may create extra menus, forms, and extension data only. It protects product Core:

- Only screens, forms, and separately stored data in declarative form added to the main menu are allowed. AI never replaces main screens and never changes core system commands.
- Menu definitions must always pass server-side validation. Client-side checks alone are never sufficient.
- Published menus must remain usable without calling AI and without depending on any provider.
- Uploading executable code is denied. Only declarative definitions that can be verified on the server are accepted.

## What is sent to a provider

> **Planned safeguard.** Send a provider only the schema portion granted by per-field permission, plus fictitious sample data. Never send real data or real field values.

Default-deny applies. Locked fields, money fields, and fields without read permission are never sent, even if the field name is visible on screen. Seeing schema on screen is not per-field permission. Structure, names, and descriptions of unpermitted fields stay out of prompts and errors.

## Approval by impact

Publishing is always a human action under organizational rules and role. AI proposes and cannot publish itself. The previous version stays in use until a change is approved.

| Impact | Example | Outcome |
| --- | --- | --- |
| Low, presentation only | Spacing, layout, or display labels with no change to values, defaults, validation, visibility, permissions, data binding, schema, money fields, or audience | A human editor with publish permission may publish directly |
| Medium | New field, wider audience, or changed read, write, or export permission | Previous version remains in use until new approval |
| High or prohibited | Replaces a main screen, changes a core command, or includes executable code | Denied before publishing |
| Unknown or mixed | Impact cannot be clearly assessed | Sent for human review. Never auto-published |

Field-value suggestions require explicit human confirmation or rejection item by item. Blanket approval is denied.

## Permissions at three levels

Menu, item, and field permissions are checked together for read, write, and export. None is inferred from another:

- Menu level decides who sees a supplementary menu.
- Item level decides which rows may be viewed and edited.
- Field level decides whether each field may be read, written, or exported.

A user without money-field permission cannot see, copy, or export that value, even when they can see the same item. Denials are enforced on the server on every channel.

## Providers and billing

Three channels are planned. The customer chooses:

| Channel | Who pays the provider | ERPX service fee |
| --- | --- | --- |
| BYOK, the customer's own key | The customer pays the provider directly | Not defined in the current contract. Do not interpret this as zero. |
| Local AI on the customer's own machine | No external provider call cost | Not defined in the current contract. Do not interpret this as zero. |
| ERPX AI, metered | ERPX pays the provider first, then charges under an approved agreement | Not yet defined. Any charge requires reconciled evidence first. |

Measured usage is an observation record, not a charge. A charge requires verified provider cost from statement evidence and complete reconciliation. Mock data at design stage creates no usage and no real cost, and the provider is never switched without notifying the user. The organization owns automations, and automation creators and administrators are licensed accordingly.

## Community and Enterprise boundary

Community includes consolidated reporting, branch deep links, LAN sharing, and same-company transactions across servers. Cross-company automation is Enterprise even on a shared database. Enterprise stays in a separate repository and calls only the public Community API. Private implementation details never enter this documentation.

See `docs/status/foundation/contracts/extensions.md` in this repository for the full contract.
