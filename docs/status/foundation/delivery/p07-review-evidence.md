# P07-REVIEW · Evidence: impact of editing menus; menu, item, and field permissions

Evidence lane only. No code was edited. Scope is the handoff in
[p07-menu.md](p07-menu.md) section 5 to P07-REVIEW: G8 classifier outputs and
stored decisions, G9 enforcement points, acceptance invariants I5 (impact
outcomes) and I6 (three-level authorization) from p07-menu.md section 4, and
the Approval by Impact and Per-menu/per-item/per-field sections of
[extensions.md](../contracts/extensions.md).

- Checkout HEAD: `6777bc0fd500ca4a67e1f903b378ca71992503be`.
- Working tree at run time was dirty in two in-scope files from other writers
  (`modules/agent/server/src/application/supplementary_menu.rs`,
  `modules/agent/server/src/domain/supplementary_menu.rs`). Tests below compiled
  that tree as found; no file in it was changed by this lane.
- Queue state: `P07-REVIEW` is `in_progress` (worker `muse-lead`) in
  [queue.json](../queue.json). This file is evidence for lead review, not a
  closure claim.

## Overall verdict: PARTIAL — do not close P07-REVIEW on this evidence

Impact classification and the publish gate are fail-closed and well tested.
Menu-level and item-level independence are not implemented as independent
checks, money-write has no money gate, and the mounted composition backend
does not implement record read/export at all (fail-closed unavailable, not
enforcement). Unknown-impact drafts also have no completion path: human
approval is recorded, but the gate returns `requires-review` forever.

| Criterion | Verdict | Decisive evidence |
| --- | --- | --- |
| C1 Impact classification (Low/Medium/High/Unknown) | PASS, qualified | 34/34 `menu_impact` tests; executable/main-screen cases are rejected at parse/validate, not classified High (see C1) |
| C2 Approval gate by level (Low direct, Medium prior serving, High denied, Unknown never auto) | PASS for Low/Medium/High | `gate_low_matrix`, `gate_medium_matrix`, `gate_high_always_denied`, publish persistence tests |
| C3 Unknown can complete after human review | FAIL | `gate_unknown_never_allowed`, `publish_requires_review_unknown_never_allows`; no override path exists |
| C4 Re-review triggers on pending drafts | PASS | forged body, tampered hash, moved published version, persisted denial/approval tests |
| C5 Menu-level permission, independent | FAIL | No menu-view permission exists; visibility is inferred from writable fields in composition |
| C6 Item/record-level permission | FAIL | SQL and read path filter by company+menu+version only; every row is returned field-filtered |
| C7 Field read/write/export independence | PARTIAL | Write and authorized-field intersection pass; read/export fall back to write/read when unset |
| C8 Money field protection | PARTIAL | Read/export exclude money entirely without the flag; write has no money gate; mounted read/export unwired |

## Environment and exact commands

All Cargo ran in the Foundation container, never on the host:
Docker context `colima-erpx-foundation`,
`ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`,
`docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace`
in `/workspace/erpx`, with `ERPX_BUN_BIN=/usr/local/bin/bun` and
`CARGO_BUILD_JOBS=2` inside the container (rustc/cargo 1.99.1 verified).

```sh
cargo test -p erpx-agent-server --lib menu_impact
cargo test -p erpx-agent-server --lib supplementary_menu
cargo test -p erpx-platform-composition --lib supplementary   # blocked, see below
```

Exact results:

- `menu_impact`: **34 passed; 0 failed; 0 ignored; 252 filtered out** (lib total 286 at run time).
- `supplementary_menu`: **98 passed; 0 failed; 0 ignored; 188 filtered out**.
  The two filters are disjoint (impact tests live under `domain::menu_impact`),
  so 132 distinct focused tests passed. The 98 include application gate/publish
  tests, domain definition/submission tests, HTTP adapter tests, and 9
  generation tests (`generate_*`) used only for the never-publishes-itself check.
- Composition run: **0 tests executed — build failed before testing** in an
  unrelated crate at HEAD: `erpx-manufacturing-server` E0433
  (`erpx_commerce_server` unresolved at
  `modules/manufacturing/server/src/adapters/posting_setup_family_postgres.rs:7`).
  That file was not dirty and is outside this lane. Composition wiring verdicts
  below rest on code reading, not on a test run; the composition suite must be
  rerun by the owning lane once that crate compiles.

## C1. Impact classification — PASS, qualified

`classify_menu_impact` in `modules/agent/server/src/domain/menu_impact.rs`
maps each reason to a level (`MenuImpactReason::level`, lines 91-115) and takes
the maximum by rank Low(0) < Medium(1) < Unknown(2) < High(3), so mixed
Low+Medium is Medium, Unknown dominates Medium, and High dominates all
(tests `menu_impact_mixed_low_and_medium_is_medium`,
`menu_impact_unknown_dominates_medium`, `menu_impact_high_dominates_other_changes`).

- Low is a closed presentation-only set: `NoChange`, `TitleChanged`,
  `FieldLabelChanged`, `FieldOrderChanged`. No-change and version-bump-only
  are Low (`menu_impact_identical_definitions_are_low_no_change`,
  `menu_impact_version_bump_only_is_low_no_change`); audience-tag reorder only
  is Low (`menu_impact_audience_reorder_only_is_no_change`). This matches the
  contract's Low clause (presentation only, without changing values, defaults,
  validation, requiredness, visibility, permissions, binding, schema, money,
  or audience).
- Medium is exactly `FieldAdded` and non-universal `AudienceWidened`
  (audience, read audience, and export audience widening all feed it;
  `menu_impact_wider_audience_is_medium`,
  `menu_impact_read_and_export_narrowing_is_unknown` widened arm).
- Unknown is the fail-closed remainder: field removed/renamed, kind change,
  money-kind change both ways, required, validation, default, binding
  (non-core), storage change, audience narrowed (including universal-to-named
  and empty-to-named), named-to-universal widening, cross-menu, cross-company,
  version not advancing, and malformed definitions (duplicate names/bindings/
  audience tags, empty fields, blank title). Each has a dedicated passing test
  in the 34-test run; the narrower-than-contract choices (narrowing and
  universal widening are Unknown, not Medium) err toward human review, which
  the contract permits ("any doubt classifies as Unknown or mixed").
- Qualification 1: High has only two reasons, `CoreStorageBinding` and
  `CoreFieldBinding`, detected when the first `.`/`_`/`-` segment is exactly
  `core` (`core_reference` in `domain/supplementary_menu.rs:61-63`). A binding
  such as `shift.core_records` is not High by the classifier. In the publish
  path this is backstopped: `parse_menu_definition` server-validates against
  the approved-extension-field set before classification, so core and
  unapproved bindings are rejected (`MENU_DEFINITION_CORE_BINDING`,
  `MENU_DEFINITION_UNAPPROVED_FIELD`;
  `publish_high_core_binding_never_persists_even_when_approved`).
- Qualification 2: the contract's other High cases (replaces a main screen,
  changes a core command, executable code) have no classifier reason. They are
  denied earlier: `deny_unknown_fields` on
  `MenuDefinition`/`MenuField`/`MenuFieldRule`/`MenuStorageBinding` makes
  executable keys unrepresentable at parse
  (`rejects_executable_content_at_parse`), and the approved-field set is the
  only binding channel. So High-at-the-gate is defense in depth for
  hand-buildable assessments; the enforceable wall is parse + approved fields.
  G11's real approved-field registry still does not exist: composition accepts
  a caller-configured scoped set (`config.supplementary_menu_approved()` in
  `private_development_api.rs`, `approved_for` in `agent_supplementary_menu.rs`),
  defaulting to empty (fail-closed) when unconfigured, as p07-menu.md's
  addendum already records.

## C2. Approval gate by level — PASS for Low/Medium/High

`gate_menu_publish` (`application/supplementary_menu.rs:109-164`) is the single
gate. Order: identity mismatch denied; High denied; explicit `PublishDenied`
denied; Unknown requires review; any decision other than `PublishApproved`
requires review; missing publish permission denied; missing/blank actor denied;
otherwise allowed.

- Low publishes only as a human action: `PublishApproved` + publish permission
  + recorded actor (`gate_low_matrix`, `gate_requires_recorded_actor_to_allow`,
  `publish_allowed_low_persists_published_with_record`). AI generation only
  saves drafts (`generate_*` tests pass; `generate_menu_draft` calls
  `store.save_draft`, never `save_published`), so AI never publishes itself.
- Medium without approval lands pending and the previous version keeps
  serving: `publish_requires_review_medium_lands_pending_with_record` asserts
  published stays version 1 with original content while version 2 sits in
  pending review with the full gate record. Medium with approval + permission
  + actor publishes (`publish_allowed_medium_persists_published`,
  `gate_medium_matrix`).
- High is denied for every decision and permission combination
  (`gate_high_always_denied` iterates all four decisions × both permissions).
- Denied persists nothing except an explicit human `PublishDenied` with an
  actor (`publish_denial_persists_only_explicit_publish_denied`); other denied
  outcomes write neither published nor pending records.
- Every gate record carries the contract facts — menu, company, impact level
  and reasons, published/draft versions, decision, actor, permission flag,
  version in use, and the draft `content_hash`
  (`gate_record_carries_contract_facts`, `menu_impact_decision_record_carries_contract_facts`,
  `menu_impact_assessment_binds_exact_draft_content`). Approval for one exact
  content never gates substituted content with identical impact
  (`gate_approval_for_one_content_never_gates_substituted_content`,
  `gate_identity_mismatch_never_allowed` for menu/company/version-in-use drift).
- Initial publication is a separate human operation, not a loophole in the
  diff gate: `publish_initial_menu_definition` requires `PublishApproved` +
  permission + actor, is recorded at Unknown /
  `initial-publication-no-baseline` with `published_version` 0, and fails
  closed when a published version already exists. All 7 initial tests pass
  (`publish_initial_*`), and the diff path without a baseline fails closed
  (`publish_without_published_version_fails_closed`).

## C3. Unknown after human review — FAIL (approval deadlock)

Unknown never auto-publishes — that half passes
(`gate_unknown_never_allowed`: Pending, SentForReview, and PublishApproved all
return `requires-review`; `publish_requires_review_unknown_never_allows` and
`publish_universal_field_narrowed_by_audience_requires_review` assert the
prior version stays published and the draft lands pending, twice in a row).

But no path ever converts a pending Unknown draft to published:

- `gate_menu_publish` checks `Unknown` before the decision branch, so even a
  persisted `PublishApproved` re-gates to `requires-review`.
- `review_decision_http`
  (`adapters/supplementary_menu_http.rs:577-644`) rebuilds the record from the
  stored assessment and calls the same gate, so an approval decision there
  also lands back in pending review.
- The HTTP review tests only seed Low pending drafts
  (`seed_low_pending`, `http_review_and_published_flow_scoped_and_fail_closed`,
  `http_review_fails_closed_on_tampered_or_unapproved_pending`); no test
  publishes an Unknown or Medium draft through a review decision to
  completion, and by the gate code Medium completes but Unknown cannot.

The contract says Unknown/mixed is "send for human review; never
auto-publish" — it does not say "never publishable". Failing closed is safe,
but as built a role-expansion-to-universal, a field removal, or any
Unknown-classified edit is permanently unpublishable without editing the draft
back to a known level. Lead decision needed: either an explicit reviewed
override for Unknown (recorded decision + permission + actor, prior version
retained until then), or a documented rule that Unknown drafts must be
revised and reclassified. Until then this criterion fails.

## C4. Re-review triggers on pending drafts — PASS

Once a draft is pending, `publish_menu_definition` requires the exact stored
draft and re-derives identity before any publish:

- Forged/substituted body ≠ stored draft → conflict, nothing persists
  (`publish_with_pending_forged_body_fails_closed_and_persists_nothing`).
- Stored draft content no longer matching the recorded `content_hash` →
  conflict, nothing persists
  (`publish_with_pending_tampered_content_hash_fails_closed_and_persists_nothing`;
  matching hash publishes the stored draft,
  `publish_with_pending_matching_content_hash_publishes_stored_draft`).
  One deliberate exception: a legacy empty recorded hash publishes via exact
  structural equality instead of hash comparison
  (`publish_with_pending_legacy_empty_content_hash_publishes_via_equality`).
- Published version moved since review → recomputed assessment no longer
  matches the stored decision → denied `identity-mismatch`, pending record
  untouched (`publish_with_pending_published_moved_since_review_fails_closed`).
- Persisted approval publishes the exact stored draft even if the caller
  passes `Pending` (`publish_with_pending_persisted_approval_publishes_exact_draft`);
  persisted denial never publishes on caller approval
  (`publish_with_pending_persisted_denial_never_publishes_on_caller_approval`);
  a caller `PublishDenied` overrides a persisted approval
  (`publish_with_pending_caller_denial_overrides_persisted_approval`).
- At the HTTP review surface, tampered stored assessment (reclassification
  ≠ stored gate assessment) → 409 `MENU_PUBLISH_STORED_ASSESSMENT_MISMATCH`,
  and unapproved pending fields → 422, both leaving the published version in
  place (`http_review_fails_closed_on_tampered_or_unapproved_pending`).
  Client-forged actor/company/permission fields are rejected at parse
  (`parse_rejects_client_actor_company_and_permission_claims`,
  `parse_review_rejects_claims_and_nonterminal_decisions`); actor, company,
  roles, and `agent.menu.publish` membership are derived server-side from
  gateway context headers in composition (`context()` in
  `agent_supplementary_menu.rs:289-311`, missing/duplicate headers fail closed).

Postgres persistence of these records (advisory lock, pending cleared on
publish) was not re-run in this lane; p07-menu.md's addendum cites a dest-lane
DB proof. The application-port behavior above is what the focused lib tests
prove.

## C5. Menu-level permission — FAIL (inferred, not independent)

The contract requires menu, item, and field checks together, never inferring
one level from another. There is no independent menu-level check:

- The permission catalog has no menu-view/read permission for supplementary
  menus; the only menu permission is `agent.menu.publish`
  (`permission-catalog.generated.json`, `agent.menu.publish` entry). Nothing
  in composition derives a per-menu visibility grant.
- Published-definition reads are company-scoped and actor-required only
  (`published_http`, `list_published_http`). Visibility filtering happens in
  composition `redact_published`/`collect_published_page`
  (`agent_supplementary_menu.rs:173-252`): a menu is visible iff the actor has
  at least one *write*-permitted field (`permitted_fields` over write
  audience), and the returned definition is field-redacted on the same basis.
  Composition tests for this exist (`redact_published_*`,
  `collect_published_page_filters_denied_and_cursor_encodes_only_visible`)
  but could not be executed in this lane (build block above).
- Consequences: (a) an actor with read permission but no write permission on
  any field cannot see the menu at all, even to read; (b) menu visibility
  changes whenever field audiences change, with no menu-level audience in the
  definition type (`MenuDefinition` has no menu audience field).
- Pending-review visibility is the one genuinely menu-scoped gate:
  `pending_hidden` hides pending drafts from authenticated actors without
  publish permission. That protects review state, not menu visibility.

Fail-closed direction (hidden rather than leaked) does not satisfy
independence. Needs a lead design: a menu-level audience/permission in the
definition or catalog, checked in the application/port layer, distinct from
field audiences.

## C6. Item/record-level permission — FAIL (absent)

No row-level predicate exists anywhere in the read or write path:

- Storage: `PgSupplementaryMenu::stored_submissions`
  (`adapters/supplementary_menu_postgres.rs:512-561`) selects by
  `company_id + menu_id + menu_version` only, ordered by id, limited.
  `actor_id` is returned but never used as a filter.
- Application: `visible_menu_submissions` (`application/supplementary_menu.rs:937-1012`)
  iterates every stored row for the company/version and field-filters its
  values; rows whose every field filters out are still returned (with empty
  values and the submitting actor's id). The passing test proves the gap:
  `read_submissions_filter_by_audience_money_and_authorization` has a
  `staff` actor reading `editor-1`'s row (note visible, amount filtered).
  There is no own-rows, branch, department, or record-owner condition, and
  no test asserts one.
- Write side has no record-targeting at all: submissions are append-only
  creates against the published version (`submit_menu_submission`,
  `submit_form` in the Postgres adapter). There is no record edit/update
  endpoint, so item-level edit permission is not merely unenforced — the
  operation does not exist.
- Version discipline does work and is separate from item permission: stale
  version reads/writes are rejected
  (`submission_rejects_stale_published_revision`,
  `read_submissions_reject_version_mismatch_and_default_port`,
  `parse_read_version_accepts_only_version`).

Until a row-ownership/scope rule is designed (the definition type has no
item-audience concept today), any actor granted a field can read that field
on every record in the Company. That is the opposite of the contract's
item level.

## C7. Field read/write/export — PARTIAL

What passes (domain + application + HTTP-fake tests, all in the 98):

- Write: `MenuField::write_permitted` over write audience, plus the
  server-derived `authorized_fields` intersection. Domain validation rejects
  writes to non-permitted fields (`field_not_permitted`,
  `constrains_fields_by_actor_role_audience`); application validation rejects
  fields outside `authorized_fields` before domain validation
  (`submission_filters_to_authorized_fields`,
  `submission_drops_unauthorized_defaults_from_validated_output` — defaults
  for unauthorized fields are stripped from validated output).
- Composition derives `authorized_fields` server-side from the published
  definition's write audiences and ignores any client header
  (`submission_context` starts empty; `submit` fills it via
  `authorized_fields(&definition, &actor_roles)`; code-read, test blocked).
- Read: `MenuField::read_permitted` over read audience; export:
  `export_permitted` over export audience; both intersected with
  `authorized_fields` in `visible_values`
  (`visible_values_split_read_export_and_money`,
  `read_submissions_filter_by_audience_money_and_authorization`,
  `export_submissions_require_export_audience`,
  `read_and_export_http_filter_money_and_audiences`).
- Form surface: `form_fields` shows only writable, authorized fields and
  gates money defaults behind read+money
  (`form_fields_show_only_writable_fields_and_gate_defaults`).

What is partial:

- Fallback inference inside the field level: empty `read_audience` inherits
  write permission; empty `export_audience` inherits read permission
  (`read_permitted`/`export_permitted` in `domain/supplementary_menu.rs:171-185`;
  pinned by `read_and_export_audiences_follow_write_fallbacks`). The contract
  says per-field permission determines read/write/export and changed
  read/write/export permission is Medium; the classifier does treat
  unset→set and set→unset changes as impact (Unknown/Medium respectively), so
  the inference is at least review-gated. But an actor-level inference remains:
  granting write audience silently grants read, and granting read silently
  grants export, unless the definition sets the narrower lists.
- `authorized_fields` for read/export are caller-supplied sets at the
  application layer (the HTTP adapter takes them from `MenuReadContext`).
  The domain/application enforcement is real, but no production derivation
  of read/export authorized fields exists in composition (see C8).

## C8. Money fields — PARTIAL (logic passes, mounted runtime does not)

- Read/export logic: `visible_values` excludes a money field entirely when
  `money_allowed` is false — not redacted, absent — so there is nothing to
  see, copy, or export in the JSON surface, even when the item is visible and
  the field audience passes (`visible_values_split_read_export_and_money`:
  auditor without money sees 1 field, amount absent; with money, 2).
  Export uses the separate `money_export` flag via `MenuReadContext`
  (`submission_read_input`, `export_submissions_require_export_audience`).
  This part meets the contract sentence.
- Money write: **no gate**. `validate_submission` /
  `validate_submission_value_for_version` take roles and authorized fields
  but no money permission, and composition's `authorized_fields` derivation
  is audience-only. An actor with write audience on a money field can submit
  money values without any money permission. No test covers money-write
  denial, because the parameter does not exist.
- Mounted runtime: composition `SupplementaryMenuBackend` implements publish,
  initial publish, pending review, published, list, review decision, and
  submit — but **not** `list_submissions`/`export_submissions`. Those fall
  back to the trait defaults returning unavailable
  (`adapters/supplementary_menu_http.rs:191-205`), even though the router
  mounts `GET .../submissions` and `GET .../submissions/export`. So in the
  mounted development API, record read/export fail closed with unavailable
  rather than enforcing C7/C8. The passing HTTP tests use a test backend that
  implements read/export by hand (`read_and_export_http_filter_money_and_audiences`,
  `http_submission_reads_require_version_and_return_visible_values`) — they
  prove the adapter logic, not the mounted wiring. There is also no
  composition derivation of `MenuReadContext` (read/export authorized fields,
  `money_read`, `money_export`) anywhere; no `agent.menu.*` money permission
  exists in the catalog to derive them from.

## Remaining risks and next actions for the lead

1. Decide the Unknown completion rule (C3): reviewed override path or
   must-revise rule, then add a test that publishes a pending Unknown/Medium
   draft through `review_decision_http` to completion. Today Medium approval
   completion exists in code in both paths but is test-proven only via
   `publish_menu_definition`; Unknown never completes in either path.
2. Design independent menu-level and item-level permission (C5, C6) before
   claiming I6: a menu audience/permission distinct from field write
   audiences, and a row-scope rule (owner, branch, or explicit item audience)
   enforced in the Postgres query, not by post-filtering returned rows.
   Note read/export currently also disclose `actor_id` of every row
   submitter to any reader with a field grant.
3. Wire mounted read/export (C8): implement `list_submissions`/
   `export_submissions` on `SupplementaryMenuBackend` with a server-derived
   `MenuReadContext` (roles, read/export authorized fields, money flags from
   catalog permissions), and add the money-write gate to submission
   validation. Add tests at the composition level, not only HTTP fakes.
4. Replace caller-supplied approved-extension-field sets with the G11
   registry (already owed per p07-menu.md addendum); until then every
   definition-level guarantee depends on mount configuration being non-empty
   and correct, and empty means nothing can publish (fail-closed, but a
   silent outage class).
5. Rerun composition supplementary tests once `erpx-manufacturing-server`
   compiles at HEAD (E0433 above); C5/C7 composition sub-verdicts are
   code-read only until then.
6. Deferred per foundation policy: no broad workspace suite, DB dest-lane
   proof, or UI review-experience verification was run in this lane. No
   editor UI for pending review exists under `modules/agent/ui/` (only
   `package.json`, `src`, `tsconfig.json`; no supplementary-menu surface), so
   the human approval experience itself remains unverified beyond the HTTP
   decision endpoint.

## Evidence index

- Classifier and reasons: `modules/agent/server/src/domain/menu_impact.rs`
  (`classify_menu_impact`, `MenuImpactReason::level`).
- Definition, audiences, money/visibility logic:
  `modules/agent/server/src/domain/supplementary_menu.rs`
  (`MenuField::write_permitted/read_permitted/export_permitted`,
  `validate_submission`, `visible_values`, `form_fields`).
- Gate and publish/submit/read use cases:
  `modules/agent/server/src/application/supplementary_menu.rs`
  (`gate_menu_publish`, `publish_menu_definition`,
  `publish_initial_menu_definition`, `validate_menu_submission`,
  `submit_menu_submission`, `read_menu_submissions`,
  `export_menu_submissions`).
- HTTP surface and review decision:
  `modules/agent/server/src/adapters/supplementary_menu_http.rs`
  (`review_decision_http`, `submission_read_input`, router).
- Storage queries:
  `modules/agent/server/src/adapters/supplementary_menu_postgres.rs`
  (`stored_submissions`, `save_submission`).
- Mounted wiring (or its absence):
  `platform/composition/src/agent_supplementary_menu.rs`
  (`SupplementaryMenuBackend`, `redact_published`, `authorized_fields`,
  `pending_hidden`), mounted in
  `platform/composition/src/private_development_api.rs`.
- Contract: `docs/status/foundation/contracts/extensions.md`
  (Approval by Impact; Per-menu, per-item, and per-field permissions).
- Discovery and invariants I5/I6:
  `docs/status/foundation/delivery/p07-menu.md` sections 4-5 and addenda.
