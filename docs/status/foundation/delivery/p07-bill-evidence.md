# P07-BILL evidence · Auditable AI charge simulation and creator/admin licensing boundary

**Scope of this lane:** independent verification only. Sources read were
[GOAL.md](../../../../GOAL.md), [AGENTS.md](../../../../AGENTS.md),
[p07-bill.md](p07-bill.md), the contract in
[extensions.md](../contracts/extensions.md), `CONTEXT.md`, billing and agent code
under `modules/agent/server` and `modules/billing/server`, and the cited
migrations. No code was edited. Tested SHA:
`6777bc0fd500ca4a67e1f903b378ca71992503be`. The rating files cited below are
clean against that SHA (`git diff --stat HEAD` over `quota.rs`, `governance.rs`,
`application/governance.rs`, `application/providers.rs`, `target.rs`,
`target_pricing.rs`, `actor.rs`, `billing-pricing.ts` was empty); the checkout
as a whole carries unrelated dirty work from other lanes, and the container
tests ran against that mounted working tree.

## Verdicts

| Claim | Verdict |
| --- | --- |
| Auditable charge simulation (ERPX AI at verified provider cost plus fee) | **Mechanism verified** at the rating boundary in both owners; production fee still undefined, so no production charge is proven |
| Creator/admin licensing boundary at the rating boundary | **Not enforced there.** Admin separation and creator-independent review exist in code; an automation creator/administrator license entitlement check does not exist in the agent quota or billing rating paths |

## 1. Auditable charge simulation

Two independent implementations of the same rule exist and agree. Neither rates
a successful request by itself.

### Agent owner: `FundingSource::rate_cost_plus`

`modules/agent/server/src/domain/quota.rs:24-29` classifies funding as
`Erpx`/`Byok`/`Local` (`as_str()` at lines 32-38, strict parse at 40-47);
only `Erpx` is ERPX-funded (`is_erpx_funded`, lines 49-51). Rating at
lines 54-132 refuses, in order:

- non-ERPX funding — `AI_COST_PLUS_FUNDING_NOT_CHARGEABLE` (lines 64-68), so
  BYOK and Local can never become an ERPX charge here;
- a non-succeeded request — `AI_COST_PLUS_REQUEST_NOT_SUCCEEDED` (70-74);
- unreconciled cost — `AI_COST_PLUS_COST_NOT_RECONCILED` (76-80);
- a missing or unbounded price revision — `AI_COST_PLUS_PRICE_REVISION_REQUIRED`
  (87-94);
- a missing markup — `AI_COST_PLUS_PRICE_UNAVAILABLE` (95-100), i.e. no
  contractual price inputs, no amount;
- markup outside 0-100 — `AI_COST_PLUS_MARKUP_INVALID` (101-106), and a
  verified cost outside the safe-integer range (107-112).

The rated amount is `verified × (100 + markup) + 50) / 100` (lines 113-116),
rounded half-up, and the result `AiRatedCostPlusCharge` (lines 135-144)
carries the audit facts: `request_id`, `provider_statement_id`,
`funding_source`, `verified_provider_cost_satang`, `markup_percent`,
`price_revision_id`, `rated_charge_satang`. A BYOK/Local reservation also
contributes zero (`effective_reservation_satang`, lines 233-239).

### Billing owner: target-period rating

The billing meter carries `funding_source` per row
(`modules/billing/server/src/domain/target.rs:124`). Measured evidence
classifies each AI source before rating (`target.rs:648-666`): unknown,
unattributed, or reserved is `price_unavailable`, failed is
`excluded_failed`, simulation and BYOK keep their own statuses, Local is
`local` (lines 660-661), and only ERPX succeeded plus reconciled is
`verified_cost`. The rating loop (`target.rs:1311-1393`) then rates only when
the attempt is not excluded, not BYOK, not Local, `request_status ==
"succeeded"`, `funding_source == "erpx"`, the meter's reconciled verified cost
matches a provider cost row, and a statement for that provider/currency exists
with matching totals (lines 1340-1365). The amount is
`rate_target_ai(price, cost_satang)` (line 1360), which applies
`verified × (100 + markup) / 100` rounded half-up with markup capped at 100
(`modules/billing/server/src/domain/target_pricing.rs:189-204`, rounding at
63-68). Unreconciled or statement-mismatched ERPX usage produces a `missing`
entry and `amount_satang = None`, never an amount (lines 1348-1356).

The rated line is exactly 13 fields (`TargetRatedLine`,
`target.rs:172-188`): kind, description, amount, source key, measured
quantity, verified cost, evidence ID, statement ID, reconciliation status,
provider, funding source, request status, provider units. A credential-bearing
URL planted in the meter model does not leak into the serialized line
(test at `target.rs:2052`).

### Boundary proven per funding (tests run this lane, §4)

| Case | Test | Result |
| --- | --- | --- |
| ERPX succeeded + reconciled + verified statement | `erpx_ai_line_rates_verified_cost_plus_markup_and_caps_markup` (`target.rs:1887`) | 1000 satang at 10% → 1100; 5 → 6 half-up; markup 100 → 2000; markup 101 → error, never an amount above the cap |
| BYOK | `byok_ai_line_is_zero_not_required` (`target.rs:1920`) | 0 / `not_required`, no verified cost, evidence, or statement |
| Local | `local_ai_line_is_zero_not_required` (`target.rs:1943`) | 0 / `not_required`, measured status `local`, period stays ready — Local never rates and never holds the period open as missing ERPX usage |
| ERPX unreconciled / statement mismatch | `unreconciled_erpx_ai_line_is_missing_without_amount` (`target.rs:1975`) | `amount_satang = None`, status `missing`, `provider_cost_missing:<key>` / `statement_mismatch:<key>` |
| Failed and succeeded simulation | `failed_simulation_ai_attempt_is_not_rated` (`target.rs:2010`) | 0 / `not_required` either way; failed counted as failed + simulation, measured `excluded_failed` |
| No secret material | `rated_ai_line_carries_no_prompt_credential_or_url_material` (`target.rs:2052`) | Serialized line contains no key, host, URL, or prompt text; key set is exactly the 13 ledger fields |
| Agent-side refuses | `byok_and_local_are_never_rated_as_an_erpx_charge` (`quota.rs:340`), `failed_or_unreconciled_erpx_cost_is_never_rated` (`quota.rs:361`), `erpx_cost_without_contractual_price_inputs_is_never_rated` (`quota.rs:395`) | Each refusal returns its distinct error code above, never an amount |
| Agent-side arithmetic | `erpx_cost_plus_rounds_half_up_and_carries_audit_facts` (`quota.rs:446`) | 1000 at 10% → 1100, 5 → 6, 0% → 1000, 100% → 2000, with request/statement/price-revision facts carried |

This holds the line in `CONTEXT.md:341-343`: Measured Usage is not a charge,
Verified Provider Cost becomes rateable only after complete statement
reconciliation, and a Rated Charge is the immutable result of applying one
effective price revision — not an invoice.

### Production fee remains undefined

The mechanism is parameterized by the assigned price row
(`ai_markup_percent`, `target_pricing.rs:18`). The TypeScript UI sandbox
hypothesis carries 20% with `sellable: false`
(`modules/billing/ui/src/lib/billing-pricing.ts:26`); the Rust test fixtures
use 10% (`target_pricing.rs:275`). The extensions contract
([extensions.md](../contracts/extensions.md) billing table) leaves the BYOK,
Local, and ERPX service fees undefined and forbids reading a sandbox 0 as a
fee definition. The 20% vs 10% divergence is recorded, not resolved: a
separately approved agreement must fix one production value. This lane proves
the simulation mechanism only.

### Callers and the menu-generation hook

`calculate_target_period` is reached from the billing application target read
(`modules/billing/server/src/application/target.rs:200`), and
`rate_cost_plus` has one non-test caller found by search, in composition
(`platform/composition/src/agent_ai_gateway.rs:203`), outside this lane's
granted modules and not test-verified here.

[p07-bill.md](p07-bill.md) stated that no `menu-generation` hook existed and
that `application/supplementary_menu.rs` was 62 lines. That is stale: the file
now defines `MENU_GENERATION_FEATURE = "menu-generation"`
(`modules/agent/server/src/application/supplementary_menu.rs:314`) and a
funding enum including Local and Simulation (line 318), with quota
reserve/finish exercised in its tests. Whether that generation path emits
Measured Usage rows that reach the billing meter projection was not verified
in this lane and is not claimed here.

### Persistence gap for Local (unchanged)

DB CHECK constraints still exclude `local`: `funding_source` in
`migrations/postgres/control/0022_usage_meter_projection.sql:25` and
`migrations/postgres/holding-write/0341_usage_meter_provenance.sql:7`, and
`ai_gateway_requests.funding_source IN ('erpx','byok')` in
`migrations/postgres/holding-write/0342_ai_gateway.sql:31`. Local is proven at
the in-memory rating boundary on read rows, not end-to-end persistence.

## 2. Creator/admin licensing boundary

The product direction is in [GOAL.md](../../../../GOAL.md):33 — "License
automation creators and administrators. The organization owns automations" —
and cross-company automation is Enterprise even on a shared database. Verifying
that boundary in the rating code gives a split result.

### Enforced in code: admin separation and creator-independent review

- **Billing cost mutations are platform-admin only.** `require_cost_command`
  (`modules/billing/server/src/domain/actor.rs:120-142`) admits only a
  platform `platform_admin`; a Holding owner cannot mark actual costs complete
  or edit provider evidence. Target price assignment is the mirror image:
  `require_target_command` (lines 144-162) admits only the Holding owner of the
  exact target Holding — a platform administrator cannot assign a target
  offering to a customer Holding. Reads are platform admin/auditor or the
  exact-Holding owner (lines 90-118); evidence download is platform-private and
  upload is platform-admin (lines 204-240); an expired assignment fails closed
  with `WORK_CONTEXT_CHANGED` (lines 80-88).
- **Creator cannot approve their own record.** `assert_independent_review`
  (`modules/agent/server/src/domain/governance.rs:495-509`) rejects Approve or
  Reject when `created_by == actor`; it is applied after replay, status, and
  version checks in `modules/agent/server/src/application/governance.rs:668`
  against the stored `created_by` and the actor's user ID. Retire and Revoke
  are not blocked by this rule.
- **Provider configuration requires an administrator.** `require_admin`
  (`modules/agent/server/src/application/providers.rs:43`, error at line 49)
  returns `AI_ADMIN_REQUIRED` unless the actor is a company owner or IT
  administrator.

### Not enforced in code: automation license entitlement at rating

A search for `license` across `modules/agent/server/src`,
`modules/billing/server/src`, and the composition gateway caller returned zero
hits. Neither rating signature takes an entitlement input: `rate_cost_plus`
takes funding, outcome, reconciled flag, request/statement IDs, verified cost,
markup, and price revision (`quota.rs:54-63`), and the billing rating loop
takes meter fields and a price row (`target.rs:1293-1360`). The rating
boundary therefore trusts the meter's `funding_source` string and the assigned
price row — cross-checked against provider cost rows and statement totals —
with no check that the automation creator or administrator holds a license.

**Consequence:** the creator/admin licensing boundary is contract-level
direction, not a rating-boundary gate. Anyone who can write a meter row and a
price row that satisfy the reconciliation cross-checks can produce a rated
simulation line without any license verification in these two owners. If the
license must gate generation or charging, enforcement has to live upstream of
rating (entitlement/gateway) or be added at this boundary; that location was
not verified in this lane, and this evidence must not be read as claiming the
license gate exists.

## 3. What was not run

- PostgreSQL-backed billing/commercial suites: not run. They require a leased
  `ERPX_TEST_ADMIN_URL`, the same precondition recorded in
  [p07-bill.md](p07-bill.md); they do not exercise the changed
  rating/classification paths.
- Broad workspace sweeps, TypeScript parity beyond the two oracle tests quoted
  below, E2E, and CI: deferred to the final P08 gate per GOAL.md. The
  composition caller of `rate_cost_plus` and the menu-generation emission path
  (§1) were read/searched only, not executed.

## 4. Checks (Foundation container, this lane)

Environment: Docker context `colima-erpx-foundation`,
`ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`,
`docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace` in
`/workspace/erpx`, with `ERPX_BUN_BIN=/usr/local/bin/bun` and
`CARGO_BUILD_JOBS=1`. No cargo ran on the host. (A `bash -lc` invocation lost
the container PATH and found no cargo; the runs below used plain `sh -c`.)

```text
$ cargo test --locked -p erpx-billing-server --lib -- \
    erpx_ai_line_rates_verified_cost_plus_markup_and_caps_markup \
    byok_ai_line_is_zero_not_required local_ai_line_is_zero_not_required \
    unreconciled_erpx_ai_line_is_missing_without_amount \
    failed_simulation_ai_attempt_is_not_rated \
    rated_ai_line_carries_no_prompt_credential_or_url_material \
    ready_period_has_complete_money_and_evidence \
    pricing_matches_actual_typescript_oracle \
    target_period_matches_actual_typescript_oracle
    Finished `test` profile in 7m 34s
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 342 filtered out

$ cargo test --locked -p erpx-agent-server --lib -- quota
    Finished `test` profile in 11m 21s
test result: ok. 15 passed; 0 failed; 0 ignored; 0 measured; 277 filtered out
```

The agent run emitted one pre-existing warning outside the scoped files
(non-snake-case `lockBody` at
`modules/agent/server/src/adapters/owner_write_http.rs:625`); this lane edited
nothing. Both oracle tests passed with `ERPX_BUN_BIN` set, matching the
TypeScript pricing and target-period implementations.

### Lane 325 verdict (2026-12-19): implementation complete, tier-2 acceptance only

STOP-report inventory (no code changed): rating loop at modules/billing/server/src/domain/target.rs:1360 with markup cap at target_pricing.rs:188; six per-funding tests at target.rs:1889-2054; license gate before replay at application/target_rate_command.rs:160 with fail-closed proof at adapters/target.rs:680 (acece5787a). Local persistence gaps already closed by migrations 0023/1117/1110; approve-target license gate is a recorded lead decision not to add. Remaining: acceptance paperwork, contract-undefined production fee, env-blocked PG suites. Focused verify: 10 passed (six P07-BILL + two license + two TS-oracle). Evidence: .scratch/dev/ember-native/lane325/REPORT.md.
