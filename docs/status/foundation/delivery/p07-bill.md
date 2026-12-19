# P07-BILL · Mock AI billing mechanism at the rating boundary

**Verdict: mechanism proven, production fee undefined.** One attempt per funding
(BYOK, Local, ERPX AI) was driven through the target rating boundary and produced
the auditable record the contract requires. The production ERPX service fee is
not defined by this work: [extensions.md](../contracts/extensions.md) lines 38-45
leave the BYOK/Local service fee and the ERPX charge undefined ("do not interpret
as 0"), and lines 42-44 bind charging to Measured Usage, Verified Provider Cost
with complete statement reconciliation, and Rated Charge — never to a successful
request by itself. Nothing here defines a production price, markup, or fee.

## Funding flow at the rating boundary

- Agent quota classifies funding explicitly since MENU G3:
  `modules/agent/server/src/domain/quota.rs:11-25` (`Erpx`/`Byok`/`Local`,
  `Local.as_str() == "local"`), persisted by `quota_postgres.rs` with a zero
  reservation for BYOK and Local.
- Commercial usage projection carries the funding string into the billing meter
  rows; billing reads `funding_source` per meter
  (`modules/billing/server/src/domain/target.rs:124`).
- Measured evidence classifies each AI source before rating
  (`measured_evidence`, `target.rs:648-664`): unknown/reserved/unattributed is
  `price_unavailable`, failed is `excluded_failed`, simulation and BYOK keep
  their own statuses, ERPX succeeded+reconciled is `verified_cost`.
- The rating loop (`target.rs:1298-1393`) rates only when the attempt is not
  excluded, not BYOK, not Local, `request_status == "succeeded"`,
  `funding_source == "erpx"`, the meter's reconciled verified cost matches a
  provider cost row, and a statement for that provider/currency exists with
  matching totals (`target.rs:1340-1365`). The rated amount is
  `rate_target_ai(price, cost_satang)` (`target.rs:1360`), which applies
  `verified × (100 + markup) / 100` rounded half-up, markup capped at 100
  (`modules/billing/server/src/domain/target_pricing.rs:188-203`).

## Local funding arms added this round

Local previously fell through to `price_unavailable` in measured evidence and
to `missing` with `ai_attribution_missing` in rating (never to an ERPX amount,
but it held the period open and misclassified the cost status). Explicit arms
now mirror BYOK for cost treatment while keeping their own label:

| Site | Arm |
| --- | --- |
| `modules/billing/server/src/domain/target.rs:660-661` | measured `billable_status` = `local` |
| `modules/billing/server/src/domain/target.rs:1314,1328,1374-1375` | rated line 0 / `not_required`, description "Local AI (customer machine)" |
| `modules/billing/server/src/application/target.ts` (measured + rating) | same two arms in the TypeScript oracle mirror |
| `modules/billing/server/src/domain/target.ts:46,67,97` | unions widened with `local` |
| `modules/commercial/server/src/adapters/usage_report.rs:1696,1736` | `costStatus` = `not_applicable`, `pricingStatus` = `local` |
| `modules/commercial/server/src/application/holding-usage.ts:57,69` | same two arms (legacy TS path) |
| `modules/commercial/server/src/application/projection.ts:74-75` | funding/pricing allowlists accept `local` |
| `modules/commercial/server/src/domain/usage.ts`, `projection.ts`, `holding-usage.ts` | unions widened with `local` |

No new union was invented where none existed; `MeasuredAi` gained no counter
field, so a Local source is counted through its `sources` entry
(`funding_source` + `billable_status`) rather than a new aggregate.

## Boundary proven per funding

Tests in `modules/billing/server/src/domain/target.rs` (beside the existing
`ready_period_has_complete_money_and_evidence` and the TypeScript oracle test),
driving `calculate_target_period` on the existing ready-source fixture:

| Case | Test | Proven boundary |
| --- | --- | --- |
| ERPX succeeded + reconciled + verified statement | `erpx_ai_line_rates_verified_cost_plus_markup_and_caps_markup` (`target.rs:1887`) | 1000 satang verified cost at 10% markup → 1100; rounding 5 satang → 6 (half-up); markup 100 → 2000; markup 101 → error, never an amount above the cap. Line carries `verified`, `evidenceId`, `statementId`, provider, funding, request status. |
| BYOK | `byok_ai_line_is_zero_not_required` (`target.rs:1920`) | amount 0, `not_required`, no verified cost/evidence/statement; measured status `byok`. |
| Local | `local_ai_line_is_zero_not_required` (`target.rs:1943`) | amount 0, `not_required`, no verified cost/evidence/statement; measured status `local`; no `missing` entry for the source and the period stays ready — Local never rates and never holds the period open as missing ERPX usage. |
| ERPX unreconciled | `unreconciled_erpx_ai_line_is_missing_without_amount` (`target.rs:1975`) | cost not reconciled → `provider_cost_missing:<key>`, amount `None`, status `missing`; statement total mismatch → `statement_mismatch:<key>`, amount `None`. Unreconciled usage produces missing, never an amount. |
| Failed simulation attempt | `failed_simulation_ai_attempt_is_not_rated` (`target.rs:2010`) | failed + simulation → 0 / `not_required`, counted failed+simulation, measured `excluded_failed`; succeeded simulation also 0 / `not_required`. |
| No secret material in the record | `rated_ai_line_carries_no_prompt_credential_or_url_material` (`target.rs:2052`) | with a credential-bearing URL planted in the meter model, the serialized rated line contains no key, host, URL, or prompt text, and its key set is exactly the 13 ledger fields; `providerUnits` stays numeric token counts. |

Measured Usage is not a charge and Verified Provider Cost becomes rateable
only after complete statement reconciliation
([CONTEXT.md](../../../../CONTEXT.md) lines 341-343); the tests above hold
exactly that line: success alone never rates, reconciliation plus a verified
statement does.

## Sandbox vs production fee divergence

- The rating mechanism is parameterized: markup comes from the assigned price
  row (`ai_markup_percent` on `PriceRow`), capped at 100 in `rate_target_ai`.
  No production value is asserted by the mechanism.
- The TypeScript UI sandbox hypothesis carries **20%**
  (`modules/billing/ui/src/lib/billing-pricing.ts:26`, self-described
  read-only sandbox hypothesis, `sellable: false`, lines 3-8). The Rust test
  fixtures use **10%**
  (`modules/billing/server/src/domain/target_pricing.rs:274`,
  `modules/billing/server/src/domain/target.rs` test `price()`).
- These are two sandbox figures, not a production fee. The extensions contract
  (lines 38-45) defines no ERPX service fee and forbids reading BYOK/Local 0
  sandbox lines as a fee definition. The 20% vs 10% divergence is recorded
  here as divergence, not resolved: a separately approved Commercial Catalog
  agreement must fix one production value before any real Rated Charge uses it.

## G10 hook absence

No menu-generation usage hook exists yet, so no menu attempt reaches this
boundary today. G10 (Measured Usage emission on the generation path, feature
`menu-generation`) depends on G3 and G7
([p07-menu.md](p07-menu.md) lines 232-250); the agent supplementary-menu
application module currently only parses and validates definitions
(`modules/agent/server/src/application/supplementary_menu.rs`, 62 lines, no
quota/gateway writer calls), and a search for `menu-generation` across
`modules/` and `platform/` returns zero hits. This round proves the receiving
boundary only; the emitting hook lands with MENU G7+.

## Remaining gaps

- **Production fee agreement**: price revision pricing, the ERPX service fee
  (including whether BYOK/Local is 0 as a fee), statement cycle, and billing
  timing are contract-undefined ([extensions.md](../contracts/extensions.md)
  line 45). Verdict stays capped at mechanism proof.
- **G10 hook** (above): until MENU G7+, no supplementary-menu generation
  attempt emits Measured Usage, so this boundary receives no menu traffic.

## Local funding persistence

Control migration `0023_local_ai_usage_projection.sql` and Holding migrations
`1110_ai_provider_local_preset.sql` and `1117_local_ai_funding.sql` support
Local usage. Two PostgreSQL tests exercise stored values and rejection of
invalid inputs across the control meter, provider usage, gateway requests,
connection revisions and supplementary menu drafts.

Run `cargo test --locked -p erpx-billing-server --test billing_postgres _local_ -- --test-threads=1`
with a leased test database administrator. This verifies persistence only.
Production pricing and live menu metering remain separate decisions.

## Checks

Foundation container (`colima-erpx-foundation`), edited files synced into the
dest named-volume copy first, `ERPX_BUN_BIN=/usr/local/bin/bun` set for the
TypeScript-oracle tests:

```text
$ cargo test --locked -p erpx-billing-server
test result: ok. 330 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
  (library suite; includes the six new P07-BILL tests and both oracle tests:
   target_period_matches_actual_typescript_oracle,
   pricing_matches_actual_typescript_oracle)
test result: ok. 12 passed; 0 failed
test result: ok. 2 passed; 0 failed
test result: ok. 7 passed; 0 failed
test result: ok. 22 passed; 0 failed
test result: ok. 9 passed; 0 failed
--test billing_invoice_postgres: FAILED. 0 passed; 8 failed
  panicked: ERPX_TEST_ADMIN_URL required for isolated native Postgres tests: NotPresent

$ cargo test --locked -p erpx-commercial-server
test result: ok. 88 passed; 0 failed   (library suite)
test result: ok. 6 passed; 0 failed
postgres integration: FAILED. 0 passed; 3 failed
  panicked at tests/support/rust-postgres.rs:14: ERPX_TEST_ADMIN_URL required

$ cargo check --locked -p erpx-platform-composition
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 3m 48s
```

The two PostgreSQL-backed binaries are blocked only on the missing leased
test-database admin URL (`ERPX_TEST_ADMIN_URL`), the same precondition on any
HEAD; they do not exercise the changed rating/classification paths and were
not run. Without `ERPX_BUN_BIN` set, the two oracle tests panic with
"pinned Bun required: NotPresent" before any assertion; with it set they pass.
No other billing or commercial test changed expectation for the new `local`
arm, because no pre-existing fixture carried a `local` meter.

## License gate fix (P07-BILL follow-up)

Independent review found the `rate-target` license gate correctly placed but
wired to nothing, and a blanket Invalid-to-Unavailable reclassification. Lead
decisions and their current state:

- **License-before-replay ordering stays.** The gate runs in
  `execute_rate_target` before digest, locks and receipt replay
  (`modules/billing/server/src/application/target_rate_command.rs:160`), so a
  revoked actor cannot replay a stored receipt. This ordering is kept even
  though the entitlement source below is an administrator derivation, not a
  separate license record.
- **Approve-target gets no license gate in this slice.** Approval already
  requires the platform-admin cost-command gate and refuses every assignment
  whose mode is not `sandbox_invoice`
  (`modules/billing/server/src/application/approve_target.rs:461`), so only a
  sandbox-labelled month can be approved. Residual risk: if a production
  (non-sandbox) assignment mode is ever approved through this path, no license
  check stands in front of it; the gate must be revisited before any
  production mode is enabled here.
- **Entitlement source: administrator derivation (lead decision 2026-12-19).**
  The gate message requires an "automation creator or administrator license
  entitlement" (`modules/billing/server/src/domain/target_rate_command.rs:93`),
  but no record, port or catalogue entry defines a separate license: the
  Commercial catalogue (`modules/commercial/server/resources/packages.v1.json`)
  has no billing product and no automation/license capability, and the Billing
  actor has no Company dimension (`modules/billing/server/src/domain/actor.rs:11`).
  Per the lead decision, entitlement is derived NOW from the administrator
  actor: composition issues the proof only after the existing session
  Holding+Company scope check (`platform/composition/src/billing.rs:723`) and
  derives `entitled` from the actor's real role at
  `platform/composition/src/billing.rs:731` (non-platform `holding_owner` with
  `actor.holding_id` equal to the target Holding). The role source is
  `WorkAssignmentFact.role`
  (`modules/identity-access/server/src/domain/work_context.rs:85`) via
  `CurrentWorkSelection.assignment()` (`work_context.rs:136-138`), copied onto
  `BillingActor.role` by `billing_actor`
  (`platform/composition/src/billing.rs:304`; the platform branch reads
  `platform_assignments.role` at `platform/composition/src/billing.rs:287`).
  No first-admin flag exists on the work context: the first administrator is a
  bootstrap-CLI identity (`products/account/ui/src/port.rs:1121-1128`), not a
  role on the actor, so it is not used. Composition passes a proof value
  `LicenseProof { actor_user_id, holding_id, entitled }`
  (`modules/billing/server/src/adapters/target.rs:126`) built by
  `PgTargetBillingRepository::license_proof` (`target.rs:145`) into the renamed
  constructor `new_with_license_proof` (`target.rs:153`);
  `license_entitled` (`target.rs:680`, match at `target.rs:687`) returns true
  only when the serializable transaction holds, a proof is present, `entitled`
  is set, and the proof actor and Holding match the presented actor and target
  — absent or mismatched proof stays fail-closed with `LICENSE_REQUIRED`. The
  bare-bool constructor `new_with_license_entitlement` stays removed; the
  proof-less `new` constructor is retained for the period read and approve
  wrappers and remains denied at the gate. The automation-creator capability
  is the recorded future source: no capability code exists yet (Commercial has
  generic package-grant machinery reading `company_package_grants` at
  `modules/commercial/server/src/adapters/capability_decision_postgres.rs:221`,
  but no capability code names this license), so no capability is mapped now.
  Integration: the allowed/replay/held/stale/cross expectations in
  `rate_target_appends_runs_and_replaces_only_unapproved_periods` now run
  through the administrator proof (`run_rate_administrator`,
  `tests/integration/billing/rust-billing-postgres.test.rs:182`) with every
  expectation verbatim; the platform case still fails `FORBIDDEN` from
  `require_target_command` before the license gate; the unentitled case
  (`rate_target_without_license_entitlement_is_denied_without_run_or_receipt`,
  `tests/integration/billing/rust-billing-postgres.test.rs:2500`) stays on the
  proof-less path and proves zero rating-run/receipt rows and no version
  change. Residual risk: a Holding owner who passes `require_target_command`
  (`modules/billing/server/src/domain/actor.rs:146`) is entitled by this
  derivation, so the gate currently separates proof-bearing composition calls
  from proof-less ones rather than consulting a license record; re-point the
  derivation at the automation-creator capability when that code lands.
- **Error narrowing.** `INVALID_BILLING_MONTH` and `INVALID_TARGET_RATE`
  (client input) now return Invalid/422 consistently
  (`modules/billing/server/src/domain/target_pricing.rs:41`); source-invalid
  errors stay Unavailable/503, and the approve HTTP test expectation is back
  to 422. The `number()` 2^53 tightening in
  `modules/billing/server/src/domain/target.rs` is kept unchanged.

Next action for the lead: verify with cargo (billing server and composition
checks/tests, plus the PostgreSQL integration suite under
`ERPX_TEST_ADMIN_URL`) that the administrator-proof path passes the retained
expectations, then re-point the derivation at the automation-creator
capability when capability code exists, and revisit the approve-target gate
before any production assignment mode is approved through that path.
