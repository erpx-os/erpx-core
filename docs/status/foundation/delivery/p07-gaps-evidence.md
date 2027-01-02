# P07 gaps · Evidence after the Unknown, visibility, and money implementations

Evidence lane only. No code was edited. This file records the per-gap status
of [p07-review-evidence.md](p07-review-evidence.md) criteria C1–C8 after the
implementations that addressed its three named failures (C3 Unknown approval
deadlock, C5 menu-level permission, C8 money-write gate) plus the item-level
gap C6, cross-checked against [p07-menu.md](p07-menu.md) /
[p07-menu-evidence.md](p07-menu-evidence.md) (gaps G1–G12, invariants
I1–I11), [p07-bill.md](p07-bill.md) / [p07-bill-evidence.md](p07-bill-evidence.md),
and [p07-ent.md](p07-ent.md) / [p07-ent-evidence.md](p07-ent-evidence.md).
Contract authority: [extensions.md](../contracts/extensions.md).

- Checkout HEAD moved during this lane (other writers committing); last
  observed HEAD: `a359776eeb3ff07a83bd7fae17db062fd6aa5116`. The p07-review
  baseline was `6777bc0fd500ca4a67e1f903b378ca71992503be`.
- The Unknown completion code is committed and clean against HEAD
  (`application/supplementary_menu.rs` unmodified in the working tree).
  The composition read-context code is committed in `9613e33251`
  ("pair field masking, supplementary menu read context and receipt
  lookup [skip ci]") and clean. The HTTP-adapter visibility/record/money
  enforcement is in the **uncommitted working-tree change** to
  `modules/agent/server/src/adapters/supplementary_menu_http.rs`
  (+449/−11 at last observation, another writer's lane); this lane did
  not edit it and its tests below compiled that tree as found.
- Queue state: `P07-REVIEW` is `in_progress` (worker `muse-lead`);
  `P07-MENU`, `P07-BILL`, and `P07-ENT` are `review` in
  [queue.json](../queue.json). This file is evidence for lead review,
  not a closure claim for any of them.

## Overall verdict: PARTIAL — C3 fixed, C5/C6/C8 improved at the adapter layer, mounted money-write not wired

Unknown-impact drafts can now complete after human approval (C3 FAIL →
PASS). Menu visibility is now an explicit grant checked at the HTTP
adapter, and record reads drop other actors' rows by default (C5/C6
FAIL → PARTIAL). Money read/export are mounted with server-derived
flags and a money-write gate now exists in the adapter (C8 PARTIAL,
split: logic PASS, mounted money-write NOT WIRED — composition supplies
no `money_write`, so the dirty tree does not compile the composition
crate, and none of the new `agent.menu.*` permission strings except
`agent.menu.publish` exists in the permission catalogue).

| Criterion (p07-review-evidence) | Was | Now | Decisive evidence |
| --- | --- | --- | --- |
| C1 Impact classification | PASS, qualified | PASS, qualified (unchanged) | Classifier file clean; qualifications in §C1 carried forward |
| C2 Approval gate Low/Medium/High | PASS | PASS (unchanged) | `gate_menu_publish` order, application tests |
| C3 Unknown completes after human review | FAIL | PASS | `gate_unknown_allowed_only_when_approved`, `publish_unknown_blocked_until_approved_then_publishes_exact_draft` |
| C4 Re-review triggers on pending drafts | PASS | PASS (unchanged, plus money gate on review) | Stored-draft/hash/moved-version tests; `review_money_write_gates_money_affecting_pending_draft` |
| C5 Menu-level permission, independent | FAIL | PARTIAL | `visible_menu_ids` grant checked in adapter; composition still derives visibility from write fields for published/list |
| C6 Item/record-level permission | FAIL | PARTIAL | `record_visible` own-or-`read_all` post-filter in adapter read/export; storage and application layers unchanged |
| C7 Field read/write/export independence | PARTIAL | PARTIAL (mounted read/export now wired) | Composition `read_context` derives read/export fields; audience fallbacks unchanged |
| C8 Money field protection | PARTIAL | PARTIAL, split (read/export PASS mounted; write gate adapter-only) | `visible_values` money exclusion + composition money flags; adapter `money_write` gates; no composition `money_write` supply, no catalogue entries |

## Environment and exact commands

All Cargo runs in this lane used the Foundation container, never the
host: Docker context `colima-erpx-foundation`,
`ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`,
`docker-compose -f .devcontainer/foundation/compose.yaml exec -T`
with `-e ERPX_BUN_BIN=/usr/local/bin/bun -e CARGO_BUILD_JOBS=1` on the
`workspace` service in `/workspace/erpx`. Exact results are recorded in
[Checks](#checks-this-lane) below; verdicts that rest on code reading
alone say so.

## C1. Impact classification — PASS, qualified (unchanged)

`modules/agent/server/src/domain/menu_impact.rs` and the domain
definition file are clean against HEAD; no classifier change landed.
The two qualifications from p07-review-evidence stand verbatim: High
at the classifier covers only `core`-segment bindings (backstopped by
parse + approved-extension-field validation), and the contract's other
High cases (main-screen replacement, core command, executable code)
are denied at parse/validation, not classified. The G11 real
approved-field registry still does not exist; composition accepts a
caller-configured scoped set defaulting to empty (fail-closed).

## C2. Approval gate by level — PASS for Low/Medium/High (unchanged)

`gate_menu_publish` (`application/supplementary_menu.rs:109-163`)
keeps the same order: identity mismatch denied; High denied; explicit
`PublishDenied` denied; any decision other than `PublishApproved`
requires review; missing publish permission denied; missing/blank
actor denied; otherwise allowed. The only order change versus the
review baseline is inside the requires-review arm: Unknown no longer
has its own pre-decision block (see C3). Low/Medium/High behavior and
tests are as recorded in p07-review-evidence C2.

## C3. Unknown after human review — PASS (was FAIL)

The approval deadlock is resolved at two layers:

- Gate level: `gate_unknown_allowed_only_when_approved` (application
  tests) proves Unknown + `PublishApproved` + permission + actor →
  `Allowed`/`ApprovedToPublish`; without permission → `Denied`/
  `MissingPermission`; `Pending`/`SentForReview` → `RequiresReview`/
  `UnknownImpact`; `PublishDenied` → `Denied`/`PublishDenied`.
- Publish level: `publish_menu_definition` downgrades an `Allowed`
  Unknown gate to `RequiresReview`/`UnknownImpact` only when no
  pending record exists (`stored_gate.is_none()`,
  `application/supplementary_menu.rs:687-698`), so a first approval
  call never auto-publishes — it lands the exact draft in pending
  review with the approved decision recorded. Completion then occurs
  by publishing the exact stored pending draft: the stored decision
  is honored, the downgrade no longer applies, and the draft saves as
  published with the full Unknown gate record (hash, actor, version
  in use). `publish_unknown_blocked_until_approved_then_publishes_exact_draft`
  proves the sequence (`Pending`, `SentForReview` → prior version 1
  still serving, pending recorded; then `PublishApproved` → v2
  published, pending cleared). `publish_unknown_approved_without_permission_persists_nothing`
  and `publish_with_pending_unknown_tampered_content_hash_fails_closed`
  prove the fail-closed edges.
- Review level: `review_decision_http` calls the same gate with no
  Unknown block, so an approval decision there publishes directly
  (`Allowed` → `save_published`). This completion is test-proven for
  a money-affecting pending draft in
  `review_money_write_gates_money_affecting_pending_draft`
  (denied without money-write, published to v2 with it). Qualification:
  no test *named* for a pure Unknown draft through the HTTP review
  endpoint exists; the HTTP review tests still seed Low pending drafts
  (`seed_low_pending`, `http_review_and_published_flow_scoped_and_fail_closed`,
  `http_review_fails_closed_on_tampered_or_unapproved_pending`).

Contract sentence (recorded 2026-12-19, lane 312): An Unknown-impact
draft never auto-publishes: a first publish-approved action lands the
exact draft in pending review at requires-review/unknown-impact with
the prior version still serving, and only a second human action on
that exact stored draft — a review decision approving it at the version
in use — publishes it (allowed/approved-to-publish, Unknown assessment
recorded, pending cleared). The HTTP-level proof is
`http_review_completes_pure_unknown_after_first_approval_lands_pending`
(lane 312, no seed_low_pending shortcut).

## C4. Re-review triggers on pending drafts — PASS (unchanged)

Forged-body, tampered-hash, moved-published-version, persisted
approval/denial, and caller-denial-override behavior are unchanged
from p07-review-evidence C4 (application + HTTP tests cited there).
One addition: `review_decision_http` now refuses a money-affecting
pending draft without money-write permission before re-gating,
leaving the pending record and published version intact (C8 below).

## C5. Menu-level permission — PARTIAL (was FAIL)

An independent menu-visibility grant now exists and is enforced at
the HTTP adapter, but mounted published/list visibility still also
depends on write-audience fields in composition.

What landed:

- Adapter (working tree): `MenuPublishContext.visible_menu_ids` and
  `MenuReadContext.visible_menu_ids`. `published_http` returns `None`
  for an invisible menu; `list_published_http` excludes invisible
  menus; `read_menu_submissions_http`/`export_menu_submissions_http`
  return `404 MENU_NOT_VISIBLE` before any row read. Tests:
  `published_http_hides_menu_without_visibility_grant` (also proves
  visibility is independent of publish permission),
  `list_published_http_excludes_invisible_menus`,
  `read_submissions_denied_without_visible_menu`.
- Composition (committed `9613e33251`): `visible_grants` parses
  `agent.menu.visible:<menu-id>` permission strings from the server
  context header set — bounded menu ids (≤180 chars, no whitespace or
  controls), malformed entries skipped, more than 512 grants fails
  closed to the empty set (`context_visible_grants_fail_closed_when_unknown`,
  `visible_grants_skip_malformed_ids`, `visible_grants_oversize_fails_closed`).
  `read_context` preserves base grants and additionally inserts the
  menu when the actor has at least one read/export-permitted field.

What remains partial:

- No catalogue entry: `agent.menu.visible:*` (and the C6/C8 strings
  below) appear only as composition constants. Both catalogue copies
  (`modules/identity-access/server/resources/permissions.v1.json`,
  `platform/contracts/src/permission-catalog.generated.json`) contain
  exactly one `agent.menu*` permission, `agent.menu.publish`. The
  grants are therefore header-derived (same trust boundary as the
  existing publish permission), with no Live/catalogue metadata a
  role assignment could be checked against.
- Mounted published/list still infer visibility from *write* fields:
  composition inserts ids into `visible_menu_ids` based on
  `permitted_fields` (write audience) in `collect_published_page`
  and the published handler, and `redact_published` returns `None`
  when no write-permitted field exists — even for an actor holding an
  explicit `agent.menu.visible:<id>` grant with read access only. The
  adapter-level independence test does not cover this mounted path.
- `MenuDefinition` still has no menu-level audience field; the grant
  lives in permission strings, not in the definition type.

## C6. Item/record-level permission — PARTIAL (was FAIL)

A record-scope rule now exists at the HTTP adapter; the storage and
application layers underneath are unchanged.

What landed:

- Adapter (working tree): `MenuReadContext.read_all_records`.
  `record_visible` keeps a row only when `read_all_records` is true
  or the row's `actor_id` equals the context actor (trimmed,
  non-empty). `read_menu_submissions_http` and
  `export_menu_submissions_http` filter after the application read,
  on top of the C5 visibility check. Default is own-rows-only.
  Tests: `read_submissions_drop_denied_records_and_keep_allowed`
  (other actor's row dropped on read and export; kept with
  `read_all_records`), `read_submissions_denied_without_visible_menu`.
- Composition (committed `9613e33251`): `read_all_records` derives
  from the `agent.menu.records.read_all` permission string, and
  `list_submissions`/`export_submissions` are now implemented on
  `SupplementaryMenuBackend` and mounted (the C8 gap from the review
  baseline), routing through the adapter functions above via
  `run_submission_read`.

What remains partial:

- The filter is post-fetch in the adapter only.
  `visible_menu_submissions` (application) still returns every stored
  row field-filtered, and `PgSupplementaryMenu::stored_submissions`
  still selects by `company_id + menu_id + menu_version` ordered by
  id with `LIMIT 50` (`MENU_SUBMISSION_READ_LIMIT`) — so the record
  filter runs after the company-wide limit: an own-rows actor whose
  rows fall beyond the first 50 company rows sees nothing, and any
  direct application-layer caller bypasses `record_visible` entirely.
- The rule is binary (own rows vs all rows). There is still no
  branch, department, team, or record-owner scope, and no
  item-audience concept in the definition type.
- Item *write/edit* still does not exist as an operation: submissions
  are append-only creates against the published version. Item-level
  edit permission remains unenforced because the operation is absent.
- Read-all rows still disclose every submitter's `actor_id` to the
  reader (unchanged from the review baseline).

Lead decision — record scope (2026-12-19, Ember lead; lane 316
STOP-report, gaps D1–D8): placement is captured on the submission at
create time from the submitter's assignment (branch + department;
rows have no placement today, so legacy rows carry NULL placement).
Visibility: submitter always; `read_all`/`write_all` tiers as today;
otherwise a reader sees the record only when reader branch AND
reader department both equal the record's stored placement
(conjunctive exact-node; no subtree inheritance, no manager
override — fail-closed, inheritance is a later explicit decision).
NULL-placement legacy rows are visible only to submitter + tiers.
`actor_id` is disclosed to the submitter and the read-all/write-all
tiers; same-scope readers receive it redacted. The same scope gates
read, export, and edit (edit additionally requires write_all or
ownership as today). New catalogue strings are NOT introduced for
scope itself — existing assignment placement facts are the input.

## C7. Field read/write/export — PARTIAL (mounted read/export now wired)

Field logic is unchanged (write audience + `authorized_fields`
intersection; `read_permitted`/`export_permitted` in
`domain/supplementary_menu.rs:171-185` still fall back
read←write and export←read when the narrower audience list is empty,
so the actor-level inference noted in the review baseline remains,
review-gated by the classifier but present).

What changed is mounting: composition `read_context` now derives
`read_authorized_fields`/`export_authorized_fields` server-side from
the published definition via `read_fields` (read vs export
permission), instead of leaving them caller-supplied, and
`list_submissions`/`export_submissions` call the enforcing adapter
functions. Tests:
`read_context_derives_visible_records_and_money_from_permissions`,
`read_context_fails_closed_without_definition_or_audience`.
Verdict stays PARTIAL for the same fallback reason as the baseline,
plus the C6 storage-layer caveat on rows reaching the field filter.

## C8. Money fields — PARTIAL, split (read/export PASS mounted; write gate adapter-only)

- Read/export: `visible_values` excludes a money field entirely when
  money is not allowed (`domain/supplementary_menu.rs:701-703`),
  unchanged. Composition now derives `money_read` from
  `agent.menu.money.read` and `money_export` from
  `agent.menu.money.export` permission strings and passes them through
  `read_context` (committed `9613e33251`). As with C5, neither string
  exists in the permission catalogue.
- Money write (new, working tree): `MenuPublishContext.money_write`
  and `MenuSubmissionContext.money_write` gate all four write entry
  points in the adapter — `publish_initial_http`, `publish_http`,
  `review_decision_http` (via `publish_is_money_affecting`: initial
  publication with any money field, a `MoneyFieldChanged` impact
  reason, a changed money-field name set, or any changed field
  involving money on either side; a title-only change that leaves
  money fields untouched is explicitly allowed without the flag) and
  `validated_submission_http`/`submit_menu_http` (any submitted money
  field key without the flag → `403 MENU_SUBMISSION_MONEY_WRITE_DENIED`;
  non-money submissions proceed). Denial codes:
  `MENU_PUBLISH_MONEY_WRITE_DENIED`, `MENU_SUBMISSION_MONEY_WRITE_DENIED`.
  Tests: `submission_money_write_requires_money_permission`,
  `publish_money_write_gates_initial_and_money_affecting_drafts`,
  `review_money_write_gates_money_affecting_pending_draft`.
- Mounted money-write: **not wired.** Composition defines no
  `agent.menu.money.write` constant and neither `context()` nor
  `submission_context()` sets `money_write` (both constructions omit
  the field), so at committed HEAD the gate does not exist in the
  mounted API, and against the working-tree adapter the composition
  crate does not compile. The money-write lane and its composition
  supply must land together; until then C8 money-write is proven only
  against adapter fakes, exactly the caveat the review baseline
  recorded for read/export.

## Cross-checks against the menu, billing, and enterprise lanes

- **P07-MENU (generation).** Unchanged by these implementations.
  M7 from p07-menu-evidence still stands: mounted generation builds
  `MenuGenerationContext` with `field_access: BTreeMap::new()` and
  `money_read: false` (`platform/composition/src/agent_menu_generation.rs:338-339`,
  rechecked this lane), so BYOK/Local/ERPX AI generation through the
  mounted router still fails closed with
  `MENU_GENERATION_NO_PERMITTED_FIELDS`. The read-context derivation
  in C7/C8 does not feed the generation context. G12 cross-provider
  conformance remains unrun.
- **P07-BILL.** Unchanged. The rating-boundary mechanism verdicts in
  p07-bill-evidence stand (ERPX reconciled rates verified cost plus
  markup; BYOK/Local zero/`not_required`; unreconciled never rates;
  simulation excluded; no secret material). The production fee
  remains undefined (20% UI sandbox vs 10% fixtures divergence
  unresolved). The Local persistence gap was rechecked this lane:
  `funding_source` CHECKs still exclude `local` in
  `migrations/postgres/control/0022_usage_meter_projection.sql:25`,
  `migrations/postgres/holding-write/0341_usage_meter_provenance.sql:7`,
  and `0342_ai_gateway.sql:31`. Menu money-write permission (C8) is an
  authoring/submission gate and has no billing effect.
- **P07-ENT.** Unchanged in substance.
  `authorize_effective_work_tagged` and its catalogue are untouched by
  these implementations (clean against HEAD). No edition gate was
  added. One new fact for the ENT record: the C5/C6/C8 permission
  strings are parsed from context headers in composition without
  catalogue `Live` metadata, so the authorizer matrix in p07-ent.md
  (held + in-catalogue + Live) does not cover `agent.menu.visible:*`,
  `agent.menu.records.read_all`, `agent.menu.money.read`,
  `agent.menu.money.export` (and the future money-write string). They
  sit at the same server-derived-header trust boundary as the
  pre-existing `agent.menu.publish`, but a lead decision should record
  whether they become catalogue permissions or stay header grants.

## Remaining risks and next actions for the lead

1. Land the working-tree adapter change together with composition
   `money_write` supply (new `agent.menu.money.write` constant in
   `context()` and `submission_context()`); the tree currently does
   not compile `erpx-platform-composition` against the dirty adapter
   (see Checks). Decide catalogue entries for all new `agent.menu.*`
   strings.
2. Record the Unknown completion rule (C3) in the contract lane this
   file cannot edit — first approval lands pending, second action on
   the exact stored draft or a review decision publishes — and add a
   pure-Unknown HTTP review completion test.
3. C5 mounted path: base published/list visibility and
   `redact_published` on the explicit grant / read audience instead
   of write-audience `permitted_fields`, so a read-only actor with a
   visible grant can actually see the menu definition when mounted.
4. C6 storage path: push the record predicate into
   `stored_submissions` (before `LIMIT 50`), or raise/filter in the
   application layer so non-HTTP callers cannot bypass it; decide
   branch/department scope and `actor_id` disclosure; record
   edit/update remains undesigned.
5. M7 generation context derivation (`field_access`, `money_read`)
   is still the empty map/false constants; wire it from the same
   server-side grants as C7/C8 or keep generation fail-closed by
   explicit decision.
6. Deferred per foundation policy: no broad workspace suite, DB
   dest-lane proof, or UI review-experience verification was run in
   this lane. `extensions.md` status lines still describe the runtime
   as not built; that contract text is stale against the queue states
   above and wants a docs-lane refresh (not this file's scope).

## Checks (this lane)

```text
$ cargo test --locked -p erpx-agent-server --lib supplementary_menu
test result: ok. 107 passed; 0 failed; 0 ignored; 0 measured; 188 filtered out
```

Run in the Foundation container (see Environment) against the working
tree as found, including the uncommitted adapter change. The 107 cover
the application gate/publish/submission tests, domain tests, and HTTP
adapter tests, including the seven new visibility/record/money tests
named in C5/C6/C8 (the review baseline recorded 98 under the same
filter). `menu_impact` was not re-run separately in this lane; C1 rests
on the classifier file being clean against HEAD plus the baseline run
cited in p07-review-evidence. A composition
`cargo check --locked -p erpx-platform-composition --lib` in the same
container with `CARGO_BUILD_JOBS=1` was started this lane but had not
finished when the session exec wait limit stopped it (no output was
captured; its tail was buffered), so it is **not** claimed as run; the
C8 mounted money-write verdict rests on the struct-literal inspection
in C8 (missing `money_write` field is a hard compile error for the
composition constructions as written). The lead should rerun that
check when landing the adapter + composition change together.

## Evidence index

- Gate and Unknown completion:
  `modules/agent/server/src/application/supplementary_menu.rs`
  (`gate_menu_publish`, `publish_menu_definition` downgrade at
  `stored_gate.is_none()`, tests `gate_unknown_allowed_only_when_approved`,
  `publish_unknown_blocked_until_approved_then_publishes_exact_draft`).
- Visibility, record scope, money-write enforcement:
  `modules/agent/server/src/adapters/supplementary_menu_http.rs`
  (working tree; `menu_visible`, `record_visible`,
  `publish_is_money_affecting`, `require_submission_money_write`,
  tests `published_http_hides_menu_without_visibility_grant`,
  `list_published_http_excludes_invisible_menus`,
  `read_submissions_drop_denied_records_and_keep_allowed`,
  `read_submissions_denied_without_visible_menu`,
  `submission_money_write_requires_money_permission`,
  `publish_money_write_gates_initial_and_money_affecting_drafts`,
  `review_money_write_gates_money_affecting_pending_draft`).
- Field fallbacks and money exclusion:
  `modules/agent/server/src/domain/supplementary_menu.rs`
  (`read_permitted`/`export_permitted`, `visible_values`).
- Mounted read context (committed `9613e33251`):
  `platform/composition/src/agent_supplementary_menu.rs`
  (`visible_grants`, `read_context`, `run_submission_read`,
  `list_submissions`, `export_submissions`).
- Generation mount gap: `platform/composition/src/agent_menu_generation.rs`
  (`field_access: BTreeMap::new()`, `money_read: false`).
- Catalogue state:
  `modules/identity-access/server/resources/permissions.v1.json`,
  `platform/contracts/src/permission-catalog.generated.json`
  (single `agent.menu.publish` hit each).
- Baselines: [p07-review-evidence.md](p07-review-evidence.md) C1–C8,
  [p07-menu-evidence.md](p07-menu-evidence.md) M1–M8,
  [p07-bill-evidence.md](p07-bill-evidence.md),
  [p07-ent-evidence.md](p07-ent-evidence.md),
  [extensions.md](../contracts/extensions.md).
