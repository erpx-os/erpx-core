# P07-MENU · Evidence: AI menu generation (BYOK / Local / ERPX AI, synthetic data only)

Evidence lane only. No code was edited. This lane verified three claims from
[p07-menu.md](p07-menu.md) and [extensions.md](../contracts/extensions.md):
(1) no live records reach any generator, (2) product Core stays protected, and
(3) generated drafts are schema-bounded and never published by the generation
path. Providers in scope: BYOK, Local inference, and metered ERPX AI.

- Checkout HEAD: `6777bc0fd500ca4a67e1f903b378ca71992503be`.
- Working tree was dirty at run time, including all four menu-generation files
  named below. The tree also moved during this lane (another writer landed
  publish-gate and HTTP changes in
  `modules/agent/server/src/application/supplementary_menu.rs`, 3550 → 3701
  lines); the generation hunks were re-checked after that move and were
  unchanged. No file in the tree was changed by this lane.
- Queue state: `P07-MENU` is `review` (worker `muse-lead`) in
  [queue.json](../queue.json), resources `modules/agent/server`. This file is
  evidence for lead review, not a closure claim.

## Overall verdict: PARTIAL — safe by construction, not yet reachable when mounted

The orchestrated generation path (`generate_menu_draft`) cannot send live
records to a provider: it accepts only a menu definition, strips everything
except per-field-permitted schema structure before the provider call, and
adds only synthetic rows. Drafts are forced to `draft` state, validated
server-side against the approved extension-field set, and saved only through
the draft store. But the mounted composition backend wires an empty
field-access map, so mounted generation always fails closed with
`MENU_GENERATION_NO_PERMITTED_FIELDS` before any provider is resolved — no
BYOK, Local, or ERPX AI generation can succeed through the mounted router
today. The uncommitted WIP simulation double in
`modules/agent/server/src/adapters/menu_generation.rs` is not wired into
composition at all.

| Criterion | Verdict | Decisive evidence |
| --- | --- | --- |
| M1 No live records reach generators | PASS (orchestrated path) | `project_schema` + `synthetic_rows` are the only payload inputs; no submission/record read exists in the generation path |
| M2 Disclosure boundary (locked / money / unreadable denied) | PASS | `project_schema` filters before serialisation; `generate_prompt_excludes_unpermitted_fields` asserts absence in the wire body |
| M3 Synthetic rows only, tagged, no copied values | PASS | `synthetic_rows` rejects defaults/audiences, never copies labels or production values; wire type rejects non-synthetic rows |
| M4 Schema-bounded drafts (unknown/executable/Core rejected) | PASS, qualified | `deny_unknown_fields` + `validate` + approved-field set; qualification on collection naming and the WIP simulation shortcut (M8) |
| M5 Drafts only, never published by generation | PASS | `generate_menu_draft` forces `Draft`, calls only `save_draft`; published version untouched in tests |
| M6 Funding separation: BYOK, Local, ERPX AI | PASS at application/adapter layer | Explicit `funding_source` on snapshot; BYOK never falls back to deployment; Local is loopback-only by validator; simulation never reserves |
| M7 Mounted end-to-end generation works | FAIL (fail-closed) | Composition sets `field_access: BTreeMap::new()`, `money_read: false`; every mounted request stops at no-permitted-fields |
| M8 WIP simulation double (`simulation_draft`) | PARTIAL | Deterministic and tenant-checked, but clones request fields without schema-only validation and is unwired in composition |

## Environment and exact commands

All Cargo ran in the Foundation container, never on the host: Docker context
`colima-erpx-foundation`,
`ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`,
`docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace`
in `/workspace/erpx`, with `ERPX_BUN_BIN=/usr/local/bin/bun` and
`CARGO_BUILD_JOBS=1` inside the container (rustc/cargo 1.99.1 verified).

```sh
for f in menu_generation schema_projection synthetic_rows supplementary_menu; do
  cargo test -p erpx-agent-server --lib $f
done
cargo test -p erpx-agent-server --lib local
```

Exact results: the run was stopped by the session exec wait limit before it
finished. Only the first filter completed and was observed:

- `menu_generation`: **11 passed; 0 failed; 0 ignored; 281 filtered out**,
  finished in 0.04s. This covers `adapters::menu_generation` (funding/snapshot
  mapping, tenant-fenced `snapshot_holds`, the three WIP simulation tests,
  transport delegation) and `adapters::menu_generation_http` tests.
- `schema_projection`, `synthetic_rows`, `supplementary_menu`, and `local`
  filters: **not observed** — the job was still running the second filter when
  stopped. Their verdicts below rest on code reading and on test names cited
  from source, not on executed results in this lane. Rerun required (see
  Remaining risks).

## M1. No live records reach generators — PASS

`generate_menu_draft`
(`modules/agent/server/src/application/supplementary_menu.rs:463-557` at read
time) is the only orchestration entry, and its inputs are closed:

- `MenuGenerationInput` carries a source `MenuDefinition`, a field-access
  map, a money flag, an instruction string, and a synthetic row count. There
  is no record, submission, or row-source parameter.
- The provider payload is built in exactly one place,
  `generation_messages` (lines 442-461): a fixed system prompt, plus one user
  message containing `instruction`, `menuId`, `companyId`, `sourceVersion`,
  `projectedSchema`, and `syntheticRows`. Nothing else is serialised into the
  request.
- No generation file reads stored submissions. `stored_submissions` appears
  only in the trait definition, the separate read use case, and test fakes;
  `PgMenuGeneration::resolve` reads provider settings/connections through
  `resolve_ai_endpoint` only, and `snapshot_holds` re-checks the provider
  snapshot. There is no query against `erpx_menu_form_submissions` or any
  record table on the generation path.
- The HTTP ingress (`adapters/menu_generation_http.rs`) accepts only
  `source`, `instruction`, and `syntheticRowCount` (128 KiB body limit,
  exact keys enforced, client actor/company/holding claims rejected). The
  source definition is parsed server-side against the context's approved
  extension fields before use, and its company must match the context
  company.
- The one free-text channel is `instruction` (bounded to 4000 chars, sent
  verbatim). It is operator-authored text, not a record read; a user who
  pastes live values into it is outside what the code can prevent. This is
  the same residual as any prompt field and is noted for the lead, not
  counted as a live-record leak.

## M2. Disclosure boundary — PASS

`project_schema` (`modules/agent/server/src/domain/schema_projection.rs:215-256`)
is the disclosure boundary and it fails closed at every step:

- It first validates the source definition (so a Core-bound or malformed
  source is rejected before projection, with a typed error that does not echo
  field facts).
- A field is emitted only if the access map grants it (`access.get` — missing
  grant means excluded), it is not locked, it is readable, and — for money
  kinds — `money_read` is true.
- Emitted fields are rebuilt schema-only: `default: None`, all audiences
  emptied, validation bounds trimmed to what the field kind supports. Names,
  labels, and extension bindings of excluded fields appear nowhere in the
  output.
- The wire form is enforced too: `ProjectedSchema` deserialisation rejects
  unknown fields, any field carrying a default or audience, and field-type
  catalogues inconsistent with the fields present.

Test evidence in source: `emits_only_the_readable_unlocked_field_without_money_permission`
asserts the serialised payload contains none of the locked, money, unreadable
field names, labels, bindings, the planted default value, or audience tags;
`defaults_to_deny_for_missing_and_unreadable_grants` covers missing grants;
`generate_prompt_excludes_unpermitted_fields` asserts the same absence in the
actual provider wire body. (Execution of the `schema_projection` filter was
not observed in this lane; see Environment.)

`generate_menu_draft` adds one more gate after projection: an empty
projection returns `MENU_GENERATION_NO_PERMITTED_FIELDS` (Forbidden) before
`resolve()` is ever called, so a fully-denied actor cannot even probe provider
state.

## M3. Synthetic rows only — PASS

`synthetic_rows` (`modules/agent/server/src/domain/synthetic_rows.rs:131-214`)
generates rows from schema alone:

- Input must be schema-only fields: any field with a `default` or a non-empty
  `audience` is rejected immediately (`MENU_SYNTHETIC_ROWS_INVALID`), so mixed
  user data cannot enter through the generator's inputs.
- Values are deterministic functions of field name, kind, bounds, and row
  index (`synthetic {field} {row}`, bounded numbers, alternating booleans,
  `2026-01-DD` dates). Labels are never read; the test
  `never_copies_labels_or_planted_record_ids` plants a production-looking
  label and asserts it and the extension binding never appear in the payload.
- Every row carries `synthetic: true` and an id matching `synthetic-%04d`
  (1..=100). The wire deserializer rejects real-looking ids, `synthetic:
  false`, empty or untyped values, and unknown keys
  (`wire_rejects_real_unknown_and_untyped_rows`, 12 rejected shapes).
- A Core-bound extension field is rejected with
  `MENU_SYNTHETIC_ROWS_CORE_BINDING` before generation.

## M4. Schema-bounded drafts and protected Core — PASS, qualified

- Executable content is unrepresentable, not filtered: `MenuDefinition`,
  `MenuField`, `MenuFieldRule`, and `MenuStorageBinding` all use
  `deny_unknown_fields`, so `script`, `html`, `url`, and similar keys fail at
  parse (`rejects_executable_content_at_parse` covers script/html/url
  fixtures). Provider output passes through the same parse plus
  `definition.validate(approved)` in `parse_menu_definition` — generation
  cannot smuggle what a hand-written definition could not contain.
- Core bindings are rejected typed: `core_reference` (first `.`/`_`/`-`
  segment exactly `core`) on both the storage collection and every extension
  field returns `MENU_DEFINITION_CORE_BINDING`; any extension field outside
  the caller-supplied approved set returns
  `MENU_DEFINITION_UNAPPROVED_FIELD`. The generation test
  `generate_core_bound_draft_rejected_and_not_saved` proves a provider reply
  bound to `core_shift_records` is refused and nothing is stored.
- Storage is fixed-table, never dynamic: drafts insert into
  `supplementary_menu_generation_drafts` and submissions into
  `erpx_menu_form_submissions` with `collection` as a bound column value
  (`adapters/supplementary_menu_postgres.rs:435-475`, `:222`). No SQL
  identifier is built from the definition, so even a hostile collection name
  cannot become a table name. `save_draft` additionally requires an enclosing
  transaction and takes the per-menu advisory lock.
- Qualification 1: `validate` does not require the `ext_` prefix seen in all
  fixtures; it requires only the binding shape and non-Core first segment. A
  collection such as `finance_records` would pass validation. Impact is
  naming confusion inside the fixed submissions table, not Core writes, but
  the `ext_` convention is currently fixture discipline, not an enforced rule.
- Qualification 2: the approved-field set is still caller/config supplied.
  Composition passes a scoped configured set defaulting to empty
  (fail-closed: nothing can be generated or published until configured), per
  the p07-menu.md addendum. G11's real registry remains owed, so in a
  misconfigured mount the guarantee degrades to "whatever the mount lists".

## M5. Drafts only, never published — PASS

`generate_menu_draft` after a successful provider reply: parses and
re-validates the definition, checks identity (`id` and `companyId` must match
the request, else `MENU_GENERATION_IDENTITY_MISMATCH` and nothing is saved),
forces `state = Draft` regardless of what the provider returned, stamps
provenance (snapshot id, funding, provider, model, feature
`menu-generation`, connection, revision, settings version, source version),
and calls only `store.save_draft`. It never calls `save_published` or
`save_pending_review`. Tests assert the published version and content are
unchanged after generation (`generate_byok_saves_draft_and_reserves_once`
re-reads published v1) and that failures at every stage — stale snapshot
before generation, stale snapshot after, core-bound reply, identity mismatch,
unavailable credential — save no draft at all. Publishing stays behind
`gate_menu_publish` and its human-decision requirements (P07-REVIEW scope).

Snapshot fencing is double: `snapshot_holds` is checked before the provider
call (stale ⇒ `MENU_GENERATION_SNAPSHOT_CHANGED`, provider never called,
nothing reserved) and again after (stale ⇒ conflict, nothing saved), matching
invariant I10 (no silent provider switch). One asymmetry: the mounted
composition backend's `snapshot_holds`
(`platform/composition/src/agent_menu_generation.rs:108-127`) compares only
the snapshot id, while `PgMenuGeneration::snapshot_holds`
(`adapters/menu_generation.rs:248-265`) also checks stored and requested
company against its own company. The mounted backend resolves its snapshot
for its own company, so the weaker check is not reachable as a cross-tenant
switch today, but the two implementations have drifted and should be one.

## M6. Funding separation: BYOK / Local / ERPX AI — PASS at application/adapter layer

Funding is stated, not inferred, on the snapshot
(`AiProviderSnapshot.funding_source` in `guided_intake_ports.rs`), and
`menu_provider_snapshot` (`adapters/menu_generation.rs:42-68`) maps it to
`MenuGenerationFunding::Erpx | Byok | Local | Simulation` (simulation digest
wins first). `usage_funding_source` returns the matching billing label, with
tests pinning `local` distinct from `byok` and `erpx`, including legacy
rows that derive BYOK/ERPX from connection/digest presence.

- BYOK: `resolve_ai_endpoint` returns `EndpointFacts::Byok` for a custom
  connection; `byok_endpoint` opens the sealed credential only when the
  deployment ring is supplied and fails closed with
  `credential_unavailable` otherwise (`AuthMode::None` needs no key). There
  is no deployment-endpoint fallthrough: the facts enum is the only channel
  selection. Test: `generate_byok_without_credential_never_calls_provider`
  (no provider call, no reservation, no draft).
- ERPX AI: deployment selection is gated before resolution (platform
  kill-switch / opt-in handling in `resolve_ai_provider_facts`), and the
  application layer attaches `AiGatewayScope` with `FundingSource::Erpx`
  only for billable fundings, so reservation happens inside
  `generate_provider_json` before provider I/O and finishes exactly once.
  Test: `generate_erpx_saves_draft_and_reserves_once` (reserve 1, finish 1
  succeeded, scope feature/request/company asserted).
- Local: `ProviderPreset::Local` routes connection definition to
  `local_base_url`, which accepts only plain-HTTP loopback literals
  (`127.0.0.1`, `[::1]`, `localhost`) with an explicit port — no DNS names,
  no credentials/query/fragment, no `..` tricks (15 rejected shapes in
  `local_validator_rejects_non_loopback_and_tricks`). At transport time,
  `endpoint_base` pins the loopback literal and skips DNS entirely, while
  non-loopback hosts must resolve exclusively to public addresses
  (`resolve_public_host`); the remote BYOK validator (`ai_base_url`) rejects
  localhost/IP/private hosts at definition time. So a BYOK URL that is
  loopback is denied when the connection is defined, and a Local URL reaches
  only the loopback literal. Residual qualification: funding-vs-loopback is
  enforced at definition/resolution (preset ⇒ facts ⇒ funding), not
  re-asserted against the URL at generation time; a hand-corrupted revision
  row could desync the label from the address class. No code path in this
  lane writes such a row.
- Local billing shape: `FundingSource::Local` is distinct from `Byok` and
  `Erpx`, is not ERPX-funded, and passes the gateway exactly as BYOK does,
  matching the G3 design in p07-menu.md. Application-layer generation tests
  cover BYOK and ERPX reserve-once; there is no dedicated Local generation
  test in `generate_*` (Local appears in mapping and quota tests).
- Simulation: `MenuGenerationFunding::Simulation` has `billable() == None`,
  so no gateway scope is attached and nothing is reserved
  (`generate_simulation_never_reserves`). In the WIP adapter, a simulation
  snapshot never reaches the transport at all (M8).

## M7. Mounted end-to-end generation — FAIL (fail-closed, not a leak)

The mounted composition backend
(`platform/composition/src/agent_menu_generation.rs:320-340`) builds
`MenuGenerationContext` with `field_access: BTreeMap::new()` and
`money_read: false` for every request. `project_schema` under an empty access
map returns zero fields, so `generate_menu_draft` returns
`MENU_GENERATION_NO_PERMITTED_FIELDS` before resolving any provider. Every
mounted generation request therefore fails closed: no provider call, no
draft, no usage. This is the safe direction, but it means BYOK/Local/ERPX AI
generation is currently unreachable in the mounted development API, and the
passing application tests prove the use case against fakes, not the mount.
The fix is a composition lane: derive per-field access and money-read from
server-side grants (the same derivation problem P07-REVIEW recorded for
read/export contexts), then re-run this lane's checks against the mount.

Related drift: composition has its own `MenuGenerationBackend` instead of
using `PgMenuGeneration` from the agent adapter. The two `resolve` paths are
equivalent today except for the `snapshot_holds` company check noted in M5,
and only the adapter copy carries the WIP simulation double.

## M8. WIP simulation double (`simulation_draft`) — PARTIAL

The uncommitted change to `adapters/menu_generation.rs` (+205/−18 in the diff
stat at lane start) replaces `MENU_GENERATION_SIMULATION_UNAVAILABLE` with a
deterministic local double:

- `generate` branches on `is_simulation_snapshot` before touching the
  transport; the transport call counter stays empty in all three new tests.
- Tenant fence: the snapshot's company must equal the port's company, and
  the request's `companyId` inside the message payload must equal it too,
  else `MENU_GENERATION_COMPANY_MISMATCH` (Forbidden) with no transport call
  (`generate_simulation_rejects_foreign_tenant_without_transport` covers both
  directions).
- The reply is a fixed-shape draft (`state: "draft"`, tokens 0/0,
  `ext_`-prefixed collection derived from the menu id) built from the last
  text message; malformed requests return `MENU_GENERATION_SIMULATION_INVALID`
  (`generate_simulation_rejects_malformed_request_without_transport`), and
  two calls return byte-identical results
  (`generate_simulation_is_deterministic_without_transport`), which then
  passes the real `parse_menu_definition` against the approved set.
- Qualification: `simulation_draft` clones `projectedSchema.fields` from the
  raw JSON message without itself enforcing schema-only shape (no
  default/audience rejection, no `ProjectedSchema` deserialisation). In the
  orchestrated path this is harmless — `generate_menu_draft` builds the
  message from `project_schema` output and re-validates the reply with
  `parse_menu_definition` before saving — but the double trusts its caller.
  If anything else ever calls `PgMenuGeneration::generate` directly with
  hand-built messages, a field carrying a default value would pass through
  the double and survive definition validation. The double should parse the
  payload through `ProjectedSchema`/`SyntheticRow` wire types, as the real
  path's inputs already are.
- Wiring gap: the mounted composition backend does not use `PgMenuGeneration`
  and still returns `MENU_GENERATION_SIMULATION_UNAVAILABLE` for simulation
  snapshots (`agent_menu_generation.rs:134-144`). So the WIP double changes
  only the agent-crate adapter's behaviour (and its tests), not the mounted
  service. Until composition adopts the adapter (or the double), simulation
  menu generation is unavailable in the native service, exactly as the old
  error said. Failing closed here is safe; claiming simulation generation in
  the mounted API would not be.

## Remaining risks and next actions for the lead

1. Rerun the stopped suites in the container
   (`schema_projection`, `synthetic_rows`, `supplementary_menu`, `local`
   filters). Only `menu_generation` (11 passed) was observed in this lane;
   M2/M3/M6 test verdicts above cite test source that was read, not executed.
2. Wire mounted generation (M7): derive `field_access` and `money_read`
   server-side in composition instead of the empty map/false constants, and
   add a mounted-path test proving one BYOK, one Local, and one ERPX AI
   draft end to end (gap G12 in p07-menu.md still needs the
   cross-provider conformance run).
3. Collapse the duplicate backends (M5/M8): make composition use
   `PgMenuGeneration`, or port the company check and the simulation double
   into `MenuGenerationBackend` and delete one copy. Until then every fix
   must be made twice and the two `snapshot_holds` predicates can drift.
4. Harden `simulation_draft` (M8): deserialize the request payload through
   the `ProjectedSchema` and `SyntheticRow` wire types and reject
   non-schema-only fields inside the double itself.
5. Decide the `ext_` collection prefix (M4): enforce it in
   `MenuDefinition::validate` or document that the collection is a label in
   the fixed submissions table and any binding-shaped name is acceptable.
6. Add a Local generation test at the application layer (M6): reserve/finish
   counts and gateway scope for `FundingSource::Local`, mirroring the BYOK
   and ERPX tests, plus a transport test that a Local snapshot with a
   non-loopback stored URL cannot be produced through the definition
   validators.
7. Deferred per foundation policy: no broad workspace suite, composition
   build, DB dest-lane proof, or UI verification was run in this lane. The
   Postgres `save_draft` path (transaction-required, advisory lock) was
   code-read only.

## Evidence index

- Orchestration and payload construction:
  `modules/agent/server/src/application/supplementary_menu.rs`
  (`generate_menu_draft`, `generation_messages`,
  `MENU_GENERATION_SYSTEM_PROMPT`, `MenuGenerationInput`,
  `MenuGenerationFunding::billable`).
- Disclosure boundary: `modules/agent/server/src/domain/schema_projection.rs`
  (`project_schema`, `ProjectedSchema` wire validation).
- Synthetic generation: `modules/agent/server/src/domain/synthetic_rows.rs`
  (`synthetic_rows`, `SyntheticRow` wire validation).
- Definition and Core protection:
  `modules/agent/server/src/domain/supplementary_menu.rs`
  (`MenuDefinition::parse/validate`, `core_reference`, `deny_unknown_fields`).
- Agent adapter and WIP simulation double:
  `modules/agent/server/src/adapters/menu_generation.rs`
  (`PgMenuGeneration`, `menu_provider_snapshot`, `simulation_draft`).
- HTTP ingress: `modules/agent/server/src/adapters/menu_generation_http.rs`
  (`parse_generation_input`, `generate_http`).
- Funding resolution and BYOK/Local endpoints:
  `modules/agent/server/src/adapters/guided_intake_ports.rs`
  (`resolve_ai_endpoint`, `endpoint_for_facts`, `byok_endpoint`,
  `usage_funding_source`); validators in
  `modules/agent/server/src/domain/providers.rs` (`ai_base_url`,
  `local_base_url`); transport pinning in
  `modules/agent/server/src/application/transport.rs` (`endpoint_base`,
  `resolve_public_host`, `generate_provider_json`).
- Draft persistence: `modules/agent/server/src/adapters/supplementary_menu_postgres.rs`
  (`save_draft`, `load_draft`, `submit_form`).
- Mounted wiring and its gaps: `platform/composition/src/agent_menu_generation.rs`
  (`MenuGenerationBackend`, `MenuGenerationHttpBackendImpl` context at
  lines 320-340).
- Contract and discovery: `docs/status/foundation/contracts/extensions.md`
  (scope lines 8-9, billing table, denied case 3);
  `docs/status/foundation/delivery/p07-menu.md` invariants I1-I4, I8, I10, I11
  and gaps G1-G12.

## Addendum — 2026-12-19: M7 verdict superseded at HEAD `d696f593ac`

The dated body above stays unchanged as the historical record. Its M7
verdict is **FAIL** ("Mounted end-to-end generation works — FAIL
(fail-closed)"), predicated on the mounted composition backend wiring an
empty field-access map (`field_access: BTreeMap::new()`, `money_read:
false`). That predicate no longer holds at HEAD, so the M7 verdict is
superseded by this addendum. No other dated verdict in the body above is
changed by this addendum, and this addendum makes no closure claim:
`P07-MENU` remains `review` in [queue.json](../queue.json) until the lead
marks it.

### Why M7 is superseded

1. **Derivation landed (lane 190, commit `f01d41ef2b`).** The mounted
   composition backend in
   [`agent_menu_generation.rs`](../../../../platform/composition/src/agent_menu_generation.rs)
   now derives access server-side instead of constants:
   `generation_field_access(source, approved, company_id, roles)` parses
   the source against the approved set, fails closed to an empty map for
   a foreign company or an invalid/unapproved source, and grants only
   fields whose `read_permitted(roles)` holds;
   `generation_money_read(permissions)` requires the
   `agent.menu.money.read` permission. Both are wired into
   `MenuGenerationHttpBackendImpl::generate` (lines 263-285 at HEAD) and
   unit-tested in the same file (`field_access_grants_only_read_permitted_fields`,
   `field_access_fails_closed_for_foreign_or_invalid_source`,
   `money_read_requires_the_money_permission`,
   `projected_schema_honours_derived_access_and_money_gate`). Those
   composition unit tests were read here, not re-run in this lane.
2. **G11 v1 field set decided and recorded (lane 192, commit
   `bc2658a7cc`).** The approved extension fields are `shift.note`,
   `shift.hours`, `shift.amount`, `shift.reviewed`, and
   `shift.starts_on`, config-scoped per `(holding_slug, company_id)` in
   the `supplementaryMenuExtensionFields` config document, with operator
   example [`g11-approved-fields.example.json`](g11-approved-fields.example.json)
   and decision recorded in [p07-menu.md](p07-menu.md). The dated body's
   qualification that the approved set defaults to empty pending a real
   registry is superseded for v1 by this decision; money permissions for
   `shift.amount` remain header-only and inert fail-closed, and the
   catalogue decision for money fields is deferred (see below).
3. **Mounted proof landed (lane 194, commit `d696f593ac`, catalogue
   2788).**
   [`rust-agent-menu-mounted-generation.test.rs`](../../../../tests/integration/agent/rust-agent-menu-mounted-generation.test.rs)
   mounts `supplementary_menu_generation_router` over a real socket and
   proves, per its landing record (2 passed; not re-run in this lane):
   `mounted_generation_three_funding_legs_and_role_derivation` — one
   200 draft per funding (BYOK, Local, ERPX AI) with the
   managers+money context projecting all five G11 fields including
   `shift.amount` into the provider payload, provenance and gateway
   scope per funding, published version untouched and no
   published/pending saves; the no-money variant excludes
   `shift.amount` and the no-role variant excludes `shift.amount` and
   `shift.reviewed` from the payload — and
   `mounted_generation_negative_sources_rejected_before_generation` —
   unapproved (`422 MENU_DEFINITION_UNAPPROVED_FIELD`), Core-bound
   (`422 MENU_DEFINITION_CORE_BINDING`), and executable
   (`422 MENU_DEFINITION_INVALID`) sources rejected with zero resolves,
   provider calls, and reservations, and no draft saved.

### Stopped suites rerun at HEAD (workspace A harness)

The four filters the dated lane could not observe were re-run at HEAD
`d696f593ac6b1a1a2344d6ebd1885155f531a6f3` in the Foundation workspace A
container (`erpx-foundation-checkout-arch-rust1991-workspace-1`,
`/workspace/erpx`, `CARGO_BUILD_JOBS=1`, cargo/rustc 1.99.1). No sccache
EPERM occurred, so no `RUSTC_WRAPPER=` override was needed.

```sh
cargo test -p erpx-agent-server --lib schema_projection
cargo test -p erpx-agent-server --lib synthetic_rows
cargo test -p erpx-agent-server --lib supplementary_menu
cargo test -p erpx-agent-server --lib local
```

Verbatim results (each filter is a substring match over
`erpx-agent-server` unit-test paths):

| Filter | Result |
| --- | --- |
| `schema_projection` | `test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 288 filtered out; finished in 0.00s` |
| `synthetic_rows` | `test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 289 filtered out; finished in 0.00s` |
| `supplementary_menu` | `test result: ok. 111 passed; 0 failed; 0 ignored; 0 measured; 188 filtered out; finished in 0.01s` |
| `local` | `test result: ok. 14 passed; 0 failed; 0 ignored; 0 measured; 285 filtered out; finished in 0.00s` |

The `supplementary_menu` filter includes the application generation
tests (BYOK, Local, and ERPX AI reserve-once, snapshot fencing,
Core-bound and identity-mismatch rejections) and `local` includes
`generate_local_saves_draft_and_reserves_once` and
`generate_local_with_public_endpoint_denied_without_provider_call`. The
dated lane's M2, M3, and M6 test citations are therefore now executed
results at HEAD, not source reading only.

### What remains open for P07-MENU tier-1

1. **Mounted browser proof of the editor.** Lane 194 proves the mounted
   HTTP generation router; it does not drive the G9 MenuEditor in a
   browser through the standalone or Shell mounts. The G9 review below
   was read-only static inspection (its 21 tests verified by reading,
   not execution), so a mounted browser proof of the editor remains
   owed before tier-1 can call the UI leg proven end to end.
2. **Money catalogue decision deferred.** Per the G11 record,
   `agent.menu.money.read`/`export`/`write` remain header-only gates and
   inert fail-closed; no catalogue entry grants money access from this
   record, and no publish path gains money access from G11. The v1
   decision deliberately leaves that catalogue decision open.
3. **Native-Origin topology note (G9 review).** The independent review
   in [p07-g9-review.md](p07-g9-review.md) (lane 193, commit
   `3b03558ab9`, verdict: sound, no blockers) records a medium
   operational finding: a native client on the default loopback base
   derives `Origin: http://127.0.0.1:3100`, which the routers reject
   (`403 ORIGIN_FORBIDDEN`) against registered `https://{holding.host}`
   origins; browser/https-base paths are unaffected. The intended
   native topology (https base + Host header) still needs lead
   confirmation in the smoke record.

### Tier-1 legs, for the lead's decision

| Leg | State at HEAD | Evidence |
| --- | --- | --- |
| Committed | Met | Derivation `f01d41ef2b`, G9 review `3b03558ab9`, G11 `bc2658a7cc`, mounted proof `d696f593ac` are all ancestors of HEAD. |
| Review | Met for the G9 portion | [p07-g9-review.md](p07-g9-review.md) is accepted as the tier-1 independent-review leg for the G9 MenuEditor UI portion; sound, no blockers, follow-ups non-blocking. |
| Focused-green | Met for agent-server filters; mounted leg on landing record | Rerun table above (11 + 10 + 111 + 14 passed, 0 failed); mounted proof 2 passed per lane 194 landing record at `d696f593ac`, not re-run in this lane; composition derivation unit tests read, not re-run. |
| Security | Met with recorded residuals | Fail-closed derivation and money gate in composition; mounted negatives reject before any provider resolve/call; G9 review found no client-side authority and no secrets. Residuals: deferred money catalogue decision, browser editor proof owed, native-Origin topology unconfirmed. |

This addendum assesses eligibility only. Whether P07-MENU meets
committed + review + focused-green + security for a tier-1 mark, given
the three open items above, is the lead's decision; the queue entry is
not changed here.

