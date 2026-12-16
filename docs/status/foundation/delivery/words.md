# Shared Vocabulary Guide P01 — ERPX Foundation 1.5

Status: Completed design document for P01-WORDS on `codex/erpx-dioxus-foundation` (`done` status in [queue.json](../queue.json) means design document, not a working runtime). This document consolidates vocabulary from [CONTEXT.md](../../../../CONTEXT.md) and the context map in [CONTEXT-MAP.md](../../../../CONTEXT-MAP.md), following the DDD architecture in [architecture.md](../architecture.md) and ownership boundaries in [boundaries.md](boundaries.md). Never claim from this document that the new runtime works; treat [CONTEXT.md](../../../../CONTEXT.md) as the primary definition source on any conflict.

## How to Use This Guide

Use English terms with the exact spelling in [CONTEXT.md](../../../../CONTEXT.md) in every contract, code, and document. Each term has one meaning within its stated scope only. If new work needs another meaning, propose amending [CONTEXT.md](../../../../CONTEXT.md) and [CONTEXT-MAP.md](../../../../CONTEXT-MAP.md) in the same change. Never create a new synonym in code without recording it.
Work-group or product IDs in test documents that are absent from this map are test-reference labels only, not bounded contexts or data owners, until recorded here.

## Core Organization and Permission Terms

| Term | Meaning per the approved map | Term owner and data writer |
| --- | --- | --- |
| Holding | Top-level organization and business-data isolation boundary; may be a customer or ERPX itself; public address uses an immutable slug | Identity and Access (organization scope) owns access and WorkspaceScope |
| Company | Legal entity and data-policy boundary within a Holding; selected within the Holding Workspace and inherited from the lineage in a Local Workspace; not a URL and not an assignable role level | Identity and Access together with Organization owns lineage; real users act under the selected or inherited Company |
| Branch | Local organization node representing a physical or logical place; a Local level paired with Department | Organization owns nodes and lineage; Identity and Access owns permission grants |
| Department | Local organization node directly under Holding or under Branch; a Local level paired with Branch | Organization owns it as with Branch |
| WorkspaceScope | Resolved context as Platform, Holding, Branch, or Department, with public slug, opaque ID, effective Company lineage, and selected Assignment | Identity and Access resolves the context; other modules read only |
| AuthorityScope | Exactly three permission levels: Platform, Holding, and Local, with Branch and Department as an equal pair | Identity and Access |
| Business Role | Application responsibility set granted through Assignment, separate from Position, Staff Level, and reporting line | Identity and Access owns Business Role and Role Revision |
| Assignment | Granting a Business Role to a Principal for a must-expire period; Holding inherits to descendants, Branch inherits to nested Departments, Department is limited to its own subtree | Identity and Access is the sole writer |
| Role Revision | Approved, immutable version of a Business Role specifying permissions and delegation ceiling | Identity and Access |
| Position | A Company-defined job in an organization unit with a title, starting level, and expected reporting relation; exists without an occupant | People / HR owns Position, not Business Role |

## Context Map and Data Ownership

DDD requires each Bounded Context to have a data owner, the datasets that must change together, and rules that must always hold. One app may compose several contexts but does not take over the original owner's write rights, per [architecture.md](../architecture.md) and [CONTEXT-MAP.md](../../../../CONTEXT-MAP.md).

| Context | Owns | Cross-context contract used |
| --- | --- | --- |
| Identity & scope | Holding, Company, Branch, Department, WorkspaceScope, Business Role, Assignment | Owner's public contract; checks permissions on every server command; defines permission scope only, not pricing |
| People | Person, Engagement, Position, Internal People Directory | People owns persons and employment; Business Role and Assignment belong to Identity, not People |
| Sales | Customer-visible selling activities and sales process | Consumes results from Commerce and documents from Finance through published interfaces |
| Commerce | Purchase-order delivery, sales-order delivery, order versions, and links between delivery and inventory valuation | `receipt` and `sales_delivery` |
| Inventory | Stock movements, quantities, lots, and reservation results | Stock receipt and issue results to Commerce |
| Finance | Accounting rules, valuation for posting, and posted accounting entries | Inventory-accounting interface to Commerce |
| POS | POS Sale, Register, Cash Session, bill and payment status | POS owns the bill and payment; room charges are decided by PMS and posted by Finance, never by POS itself |
| PMS | Property, Hotel Reservation, Stay, Guest Account, room charges, service charges, and pricing rules | PMS owns reservations, stays, guest accounts, and pricing; POS submits a command for PMS to decide exactly once |
| Quality | Receipt-hold decisions | Hold decisions to Inventory's receiving connector |
| Products / Extensions | Products present work from several Modules; Plugin installation is enabled per Holding within allowed Companies only | The Module always remains owner of records and decisions |

## Decision Rationale

Holding is separated from Company because Holding is the top-level address and data-isolation boundary, while Company is the legal-entity and data-policy boundary. Merging the two would mix legal rules across affiliated companies and prevent moving a branch across companies.

Branch and Department are equal Local levels and AuthorityScope has only three levels because a four-level permission hierarchy duplicates inheritance and complicates auditing. Lineage still records full placement without adding a permission level.

Business Role is separated from Position and Staff Level because Position and seniority level are HR people matters, while Business Role is application permission granted through Assignment and able to expire. Using one term would make promotion automatically grant permission, behavior the plan rejects.

Keep a single data owner per context per DDD because cross-module transactions must know who decides finally: for example POS receives the sales command while PMS decides whether stay charges may be added. A product may present pages but never takes over the owner's write rights.

## Prohibitions and Non-Interchangeable Terms

Never use Company for Holding when referring to addresses or customer-level data isolation, and never use Holding for Company when referring to the legal entity issuing documents. Never treat Branch as a new Company, never treat Position as granting application permission, and never let Platform Role inherit into authorizing business data in a Holding.

## References

[CONTEXT.md](../../../../CONTEXT.md) · [CONTEXT-MAP.md](../../../../CONTEXT-MAP.md) · [architecture.md](../architecture.md) · [queue.json](../queue.json) IDs P01-WORDS and P02-AUTH
