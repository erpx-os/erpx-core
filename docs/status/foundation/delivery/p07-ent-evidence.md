# P07-ENT · Enterprise boundary evidence: cross-company automation, central commands, automation ownership

Evidence lane for `P07-ENT` in [queue.json](../queue.json) ("Check central commands by app, module, and field, separating Enterprise and Community permissions"), companion to [p07-ent.md](p07-ent.md) (central-command authorization matrix over `authorize_effective_work_tagged`). This file covers only the Enterprise boundary for automation and central commands, against [community.md](community.md) and [GOAL.md](../../../../GOAL.md). Inspection only: no production code was changed. Checkout HEAD at run time: `6777bc0fd500ca4a67e1f903b378ca71992503be` (working tree carried unrelated pre-existing modifications; this lane wrote only this file).

## Verdict (capped)

**The Enterprise boundary holds today by absence plus server-side company scoping, not by an edition runtime.** No Enterprise/edition gate, no cross-company automation runtime, no central-dashboard control path, and no automation creator licensing exist in this repository. What does exist denies cross-company reach at the owner boundary: pairing refuses any second company, commercial capability is granted per exact `company_id`, workflow routes/defaults are company-owned rows, and the one multi-company automation surface (directory operations) rechecks authority separately for every affected company at submit, review, and drain. The organization — not the creator person — owns the persisted automation configuration in both workflow and directory rows; execution authority is nevertheless revalidated against the original creator's current assignment at drain time and fails closed if it changed. Any future Enterprise runtime (edition gate, creator licensing, cross-company automatic action, central control) is unbuilt and must arrive with its own gate and tests; nothing below proves such a runtime.

## Requirement mapping

| Requirement | Source | Verdict today |
| --- | --- | --- |
| Direct control from a central Dashboard is Enterprise, even with a single branch | [community.md:10](community.md) | No central-dashboard path exists; the real authorizer ([effective_authority.rs](../../../../modules/identity-access/server/src/application/effective_authority.rs)) gates by module, catalogue permission, and workspace scope only. Holds by absence. |
| Automatic action across companies is Enterprise, even on the same database | [community.md:11](community.md); [GOAL.md:33](../../../../GOAL.md) | No cross-company automatic action exists. Pairing, commercial grants, workflow routing, and directory apply each deny or reauthorize per company (section 2). Holds by absence plus owner-side denial. |
| Automation creators/administrators are licensed; rules stay owned by the organization after the creator leaves | [community.md:12](community.md); [GOAL.md:33](../../../../GOAL.md) | No creator licensing exists (no such capability or charge in commercial code). Configuration rows are company/connection-owned, not person-owned (section 4). Licensing half holds by absence only. |
| Enterprise lives in a separate repo, calls only the public Community API, never a reverse dependency; a single-app install never implicitly pulls Enterprise | [community.md:17](community.md); [app.md:89-91](../contracts/app.md) | Confirmed structurally: no `erpx-enterprise/` directory, no Enterprise Cargo dependency, no implicit pull-in (section 1). |

## 1. No Enterprise runtime in this repository

- Case-insensitive search for `enterprise`/`edition` over `modules/commercial/server/src`, `modules/identity-access/server/src/domain` and `src/application`, `modules/workflow/server/src/domain`, `platform/composition/src/commercial.rs`, and `platform/composition/src/identity_access.rs` returns no hits. Nothing branches on edition.
- There is no `erpx-enterprise/` directory and no Enterprise dependency in the commercial, identity-access, or composition Cargo manifests.
- The commercial catalogue ([packages.v1.json](../../../../modules/commercial/server/resources/packages.v1.json)) has 38 packages (`base`/`addon` kinds only): 15 product bases and 23 product addons. No package or capability names automation, central control, or Enterprise; the capability list contains no `*automation*`, `*enterprise*`, or `*central*` entry, so there is no purchasable capability that licenses an automation creator or administrator.
- The permission catalogue ([permissions.v1.json](../../../../modules/identity-access/server/resources/permissions.v1.json)) has 201 permissions (189 customer, 12 platform; 195 live, 6 preview). No permission id contains `enterprise`, `automation`, or `central`. Directory automation uses ordinary customer permissions (`iam.directory.manage`, `iam.directory.apply`, plus platform-namespace variants), not an edition tier.
- `PermissionMetadata` ([permission_catalog.rs:18-31](../../../../modules/identity-access/server/src/domain/permission_catalog.rs)) carries module, namespace (`Customer|Platform`), `permitted_scopes`, `Live|Preview`, and `identity_based` only — no edition field. This restates the capped finding in [p07-ent.md:93-110](p07-ent.md); this lane independently rechecked the commercial and workflow owners.

## 2. Cross-company automation stays out: owner-side denial, company by company

### 2.1 Pairing / field sharing (the cross-server path)

Community pairing is same-company only, enforced in the domain, not in UI:

- `propose_pair` rejects when `initiator_company_id` or `peer_company_id` differs from the bond `company_id` ([field_sharing.rs:421-424](../../../../modules/identity-access/server/src/domain/field_sharing.rs)), returning `CROSS_COMPANY_PAIRING_FORBIDDEN` ([field_sharing.rs:1474-1480](../../../../modules/identity-access/server/src/domain/field_sharing.rs)).
- The same check repeats in `decide_field_sharing` (:478), `field_access_gate` (:543), publication/admission paths (:1046, :1399, :2001, :2034), so a cross-company pair cannot be proposed, activated, published, or admitted even if a caller bypasses the first gate.
- The database enforces the same bond: `CHECK (initiator_company_id = company_id AND peer_company_id = company_id)` plus distinct installations and distinct approvers in [1107_installation_pairs.sql:25-31](../../../../migrations/postgres/holding-write/1107_installation_pairs.sql).
- Composition mirrors it before any owner call: pair-command transport returns `cross_company_forbidden` for a cross-company destination ([pair_command_transport.rs:563](../../../../platform/composition/src/pair_command_transport.rs)).

Executed proof in this lane (section 6): `cross_company_pair_is_refused` (:2619), `cross_company_publication_and_pair_are_refused` (:3142), and `offline_cross_company_pair_never_shares` (:5226) all pass, alongside the two assignment cross-company-row tests selected by the same filter.

### 2.2 Commercial capability is per exact company

- `purchased_capability` filters grants to `g.company_id == company` before any capability test, for both new-work and history purposes ([packages.rs:118-121](../../../../modules/commercial/server/src/domain/packages.rs), history filter at :131-139). A grant held by company A can never satisfy company B; states, periods, and dependencies are evaluated only inside that filter.
- `validate_dependencies` likewise scopes dependents and parents to `grant.company_id` (:243-263); a cross-company dependency does not count as satisfied.
- `effective_capability_decision` ([capability_decision.rs:113-146](../../../../modules/commercial/server/src/domain/capability_decision.rs)) intersects purchase with release, authority, and record-policy gates and fails closed on missing revisions. A commercial grant alone never supplies personal authority, so a purchased package in one company cannot become a central command in another.
- The retained test `malformed_or_foreign_facts_fail_closed` ([rust-capability-decision.test.rs:432](../../../../tests/unit/commercial/rust-capability-decision.test.rs)) proves foreign-company grant facts are rejected as `COMMERCIAL_PURCHASE_FACTS_INVALID`, and `revision_is_the_sha256_of_the_exact_retained_canonical_source` (:376) pins that a foreign company's grant is excluded from the company's capability revision source. Execution of the commercial lib check in this lane is recorded in section 6.

### 2.3 Workflow automation (flow routes/defaults) is company-owned

- `flow_defaults` and `flow_routes` are keyed by `company_id` ([0007_workflow_handoffs.sql:6-19](../../../../migrations/postgres/holding-write/0007_workflow_handoffs.sql)); defaults are append-only revisions ("a new revision applies to new document routes only").
- Every flow advance joins routes to the document on `r.company_id = d.company_id` and binds the document's own `company_id` ([flow_advance.rs:31-61](../../../../modules/workflow/server/src/domain/flow_advance.rs)). A route defined in company A therefore cannot advance, reroute, or approve a record belonging to company B, even on a shared database — the exact Enterprise line in [community.md:11](community.md) is respected by construction, and same-company routing across servers remains the Community path.
- Reads follow the same key: `WHERE company_id=$1 AND kind=... AND record_id=$2` (for example [field_journal_flow.rs:98](../../../../modules/workflow/server/src/adapters/field_journal_flow.rs), [journal_post_flow.rs:95](../../../../modules/workflow/server/src/adapters/journal_post_flow.rs)).

### 2.4 Directory automation: multi-company impact is rechecked per company, three times

Directory operations are the only automation in this tree whose impact preview can enumerate several companies (one person linked to identities/positions in multiple companies under a holding; preview builds the company set at [directory_operation_postgres.rs:932-941](../../../../modules/identity-access/server/src/adapters/directory_operation_postgres.rs)). That enumeration is not authority. Authority is rechecked per affected company at each stage:

- **Configure** (`configure_automation`, :1312): requires `iam.directory.manage` (`allowed`, :1321), fresh MFA, a tested inventory at the connection's current version, and attributes selected only from the actor's own company (`WHERE company_id=$1`, :1381-1382). The connection itself is loaded with `WHERE id=$1 AND company_id=$2` ([connection_row:256-260](../../../../modules/identity-access/server/src/adapters/directory_operation_postgres.rs)), so one company's connection cannot be configured from another company's workspace.
- **Submit** (`submit_change`, :1500): direct mode requires `direct_company_authority` for every company in the preview evidence (:1577-1580), which demands a holding-scope assignment in *that* company with `iam.directory.apply` (:655-672). Account-disable across multiple companies additionally requires an explicit acknowledgement per affected company (`DIRECTORY_IMPACT_ACK_REQUIRED`, :1555-1572).
- **Review**: a non-actor company's reviewer must hold holding-scope `iam.directory.manage` in that company (`review_company_authority`, :674-691; enforced at :1706-1710), and a beneficiary cannot approve their own change.
- **Drain/apply** (`execute`, :2008 onward): the original assignment (`job.assignment_id`, `job.created_by`) is revalidated as still active with the required role in the job company (:2040-2061, else `DIRECTORY_AUTHORITY_CHANGED`); direct mode then rechecks `iam.directory.apply` per affected company (:2082-2093), reviewed mode rechecks the reviewer's `iam.review` + `iam.directory.manage` per company (:2114-2122, `current_review_authority` :693-713), and any change to identity links or affected companies since review fails closed (`DIRECTORY_IDENTITY_CHANGED`, :2125-2134).

Consequence: there is no single central actor who can automatically act on another company. A holding-scope administrator still needs a separate assignment row, with the right role, in every affected company, rechecked at execution time. This is per-company authorization composed over a holding-wide impact preview — the Community-compatible shape — not the central-dashboard direct control that [community.md:10](community.md) reserves for Enterprise.

## 3. Central commands

- The surface [p07-ent.md](p07-ent.md) verified remains the only central gate: `authorize_effective_work_tagged` denies ungranted modules (`MODULE_UNAVAILABLE`, [effective_authority.rs:241-251](../../../../modules/identity-access/server/src/application/effective_authority.rs)), not-held/absent/Preview permissions (`PERMISSION_REQUIRED`, :260-273), and derives workspace scope from the sealed selection (department → branch → holding, :252-258) matched against `permitted_scopes` (`holding|branch|department|platform`, [permission_catalog.rs:45-50](../../../../modules/identity-access/server/src/domain/permission_catalog.rs)). No branch reads an edition, a dashboard flag, or a cross-company grant.
- Search for a central-dashboard command path (`central.*dashboard`, `direct control`) over identity-access, commercial, and composition sources returns nothing. Consolidated multi-server *reading* with action only by opening the branch app ([community.md:10](community.md)) is the Community side; no code in this lane's scope performs a central write into a branch or company context the actor was not separately authorized for.
- The `SelectedAssignment` delegation caveat from [p07-ent.md](p07-ent.md) (owner-unit check is the caller's obligation) is unchanged and applies here: a future central dispatcher using that variant without its owner-unit check would widen reach. That is a review obligation on new callers, not an Enterprise gate that exists today.

## 4. The organization owns automations (creator licensing does not exist)

- **Directory configuration** persists in `people_directory_state`, keyed by `connection_id` with its own `company_id`, `version`, and `tested_version` ([0029_people_directory_operations.sql:1-5](../../../../migrations/postgres/holding-write/0029_people_directory_operations.sql)). Configuration survives any one person's session; changing it requires current `iam.directory.manage` authority, fresh MFA, and a retested inventory.
- **Directory operations** persist as company + connection rows (`people_directory_operations.company_id`, `connection_id`, `created_by`, `assignment_id`, :6-13). `created_by` is an execution witness, not ownership: at drain time the creator's assignment and role are revalidated and execution stops (`DIRECTORY_AUTHORITY_CHANGED`) if they changed. So the configuration and queued work belong to the organization/company, while a departed creator's stale authority cannot keep driving provider writes — and, by the same code, there is no automatic successor-transfer at drain; a new authorized administrator must create or take over work through a fresh authorized command. That gap is acceptable for Community (no silent authority inheritance) and must be designed explicitly if Enterprise creator licensing is ever built.
- **Workflow configuration** persists as company-owned, append-only `flow_defaults` revisions and per-record `flow_routes` rows (section 2.3). `created_by` is recorded on a default revision, but resolution keys on `(company_id, kind, step_key)` at the current revision, not on the creator person.
- **No creator/administrator licensing charge exists.** Commercial code has no creator-based metering (no `creator` charge path in `modules/commercial/server/src`); seat metering measures distinct users ([seats.ts](../../../../modules/commercial/server/src/domain/seats.ts)), and no package capability (section 1) prices automation authorship. Per [community.md:12](community.md) that licensing is Enterprise scope; its absence here is consistent — Community participants work within granted permissions — but it also means the Enterprise charging model is entirely unbuilt and unproven.

## 5. Counterexamples checked and why they do not falsify the boundary

- **Finance intercompany pairs** ([intercompany_command.rs](../../../../modules/finance/server/src/adapters/intercompany_command.rs)) name a `target_company_id` and distinct source/target companies (:76-103, distinct-company validation :566-577). This is the nearest cross-company surface in Community code. It is not automation: it is manually prepared and confirmed accounting documents, each side evidenced under its own company ([pair_side_evidence:992-1020](../../../../modules/finance/server/src/adapters/intercompany_command.rs)), with no automatic action, no central bypass of the target company, and no creator licensing. [p06-link.md](p06-link.md) already records that intercompany pairs must not be reused as the pairing/automation transport; this lane concurs and adds: they must also not be cited as cross-company *automation* precedent.
- **Directory impact previews list multiple companies** (section 2.4). Enumeration without per-company authority at submit, review, and drain would be a central command; with those rechecks it is not. The falsifier to watch in review: any future change that drops the per-company loops at :1577, :1706, :2082, or :2114 converts this surface into Enterprise-scope central control inside Community code.
- **Platform-namespace permissions exist** (12 in the catalogue, including platform directory variants), but the effective-work authorizer's scope derivation is holding/branch/department and the directory adapter checks customer assignments per company. No platform permission in the inspected paths acted on a customer company without that company's assignment row. Platform administration remains a separate, already-audited surface ([p07-ent.md](p07-ent.md)).

## 6. Checks run in this lane

All cargo ran in the Foundation container, never on the host: Docker context `colima-erpx-foundation`, `ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`, `docker-compose -f .devcontainer/foundation/compose.yaml exec -T -e ERPX_BUN_BIN=/usr/local/bin/bun -e CARGO_BUILD_JOBS=1 workspace` in `/workspace/erpx`, escalated only to reach the host Docker socket.

```text
$ cargo test --locked -p erpx-identity-access-server --lib cross_company
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 880 filtered out
```

The 7 selected tests are the assignment cross-company-row tests and the field-sharing refusals named in section 2.1.

```text
$ cargo test --locked -p erpx-commercial-server --lib capability_decision
Finished `test` profile [unoptimized] target(s) in 13m 22s
running 2 tests
test application::capability_decision::tests::capability_bound_counts_unicode_scalars ... ok
test application::capability_decision::tests::purchase_fact_id_bounds_count_unicode_scalars ... ok
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 125 filtered out
```

That filter selects only the commercial lib's capability-decision bounds tests; it does not execute the retained foreign-facts harness in [rust-capability-decision.test.rs:432](../../../../tests/unit/commercial/rust-capability-decision.test.rs). The per-company filter claim in section 2.2 therefore rests on the code citations there plus that retained test file, whose execution in this lane remains deferred verification for the lead to append — it is not claimed as run here. No other checks were run; broad suites and CI stay deferred to the final P08 gate per [GOAL.md](../../../../GOAL.md).

## 7. What would falsify this verdict (review obligations)

1. Any edition/Enterprise branch, package capability, or permission that gates automation or central commands without a matching Enterprise-repo boundary decision.
2. Any automatic action whose target company differs from the actor's authorized company, or any removal of the per-company authority loops in directory submit/review/drain.
3. Any automation configuration row owned by a person (keyed by creator) instead of by company/connection, or drain execution that trusts the creator's authority at creation time without revalidation.
4. Any central-dashboard write path that reaches a branch/company context without the target context's own assignment and permission checks in the owner unit.
5. Reuse of Finance intercompany pairs as an automation or pairing transport.

Until such a change is proposed with its own runtime gate, tests, and lead-reviewed scope decision, cross-company automation, central direct control, and automation creator licensing remain Enterprise-only by absence, and the Community tree's company-scoped owners (pairing, commercial grants, workflow routes, directory operations) are the enforcement points that keep them out.
