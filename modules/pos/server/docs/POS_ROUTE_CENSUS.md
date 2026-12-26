# POS route census — Next families vs native Rust (erpx-pos-server)

Scope of this worker: `modules/pos/**` only. Next routes are retained, not deleted.
Composition mounts are the lead's step and were not touched.

## Covered by native Rust routers (public, mounted by composition)

| Next family | Native Rust |
| --- | --- |
| `GET /pos` workspace/tab views | `read_http`: `pos/workspace`, `pos/front-workspace`, `pos/backoffice-workspace`, `pos/catalogue-settings`, `pos/day-report` |
| `POST /pos/[...path]` commands (`sale.*`, `shift.*`, `payment.*`, `refund.*`, `kitchen.*`, `connection.create/refresh`, `settings.*`, `accounting.*`, `table.create`, `register.save`, `catalog.save`) | `commands_http`: `pos/commands/{operation}` (`domain::commands::PosOperation`) |
| `POST` cash movement | `cash_movement_http`: `pos/cash/create` |
| `POST day.prepare/day.confirm` | `day_close_http`: `pos/day/{operation}` |
| `POST pos/stripe/webhook` (holding-scoped) | `stripe_http`: `pos/stripe/webhook` |
| Owner-write workflows (incl. room-charge reversal writes) | `owner_writes_http`: `pos/owner-write`, `companies/{id}/pos/owner-write` |
| `GET pos/customers/search`, `pos/room-charge-reversals`, evidence/day-closes reads | `native_customer_search`, `native_room_charges`, `native_lane_25` (mounted in composition `native_lane_mounts.rs`) |

## Implemented by this worker

| Family | Native Rust |
| --- | --- |
| `GET /pos/startup` POS-owned subset (settings prepared state + registers) | `startup_facts` (wired orphan `native_r3_l10_startup_facts`): `GET pos/startup/facts`, owner SQL `SETTINGS_SQL`/`REGISTERS_SQL`. Branch binds `NULL` at Company scope, matching retained `scope.branch`/`branch2` |
| `GET /pos/checkout/return` (Stripe hosted-checkout return page) | `native_checkout_return`: `GET pos/checkout/return`, byte-identical retained HTML/CSP, registered-target fail-closed, no SQL (presentation only) |

Pinned in crate tests: `modules/pos/server/tests/missing_routes_http.rs` (`pos_missing_routes_http`).

## Hospitality reads (IMPL-POS-SERVER-02)

| Family | Native Rust |
| --- | --- |
| `PosHospitalityPort` reads behind `room_charge_reversal.request`, `sale.charge_to_room`, `sale.reverse_room_charge`, refund room-charge gate and hotel-day checks | `hospitality_pg`: `PgPosHospitality` on the caller serializable unit. `hotel_day_open` locks the PMS property day `FOR SHARE` and requires `state='open'` with the exact business date; `room_charge_exists` probes the `pos:{sale}:{sale}` PMS source within the prepared Company; `pms_property` / `pms_source_property` reuse the closed `pms_properties` / `pms_sources` shapes with Company (and Branch) predicates. Guest-account apply/reverse writes stay the PMS-owner composition port (`apply_room_charge` / `reverse_room_charge` defaults fail closed). |

Pinned in crate tests: `hospitality_pg` unit tests (SQL shapes, bind counts, tenant predicates, source-key shape). Composition binding of `PgPosHospitality` is the lead step.

## Finance validation reads (IMPL-POS-SERVER-03)

| Family | Native Rust |
| --- | --- |
| `PosFinancePort` validation reads behind `settings.save`/`accounting.prepare`, `settings.service_policy` gratuity account, and provider `payment.create` Stripe clearing account | `settlement_finance`: `PgPosSettlementFinance` now overrides `validate_settings`, `validate_service_policy_account` and `validate_provider_account` on the caller serializable unit (prepared-Company fence, `FOR SHARE` setup reads). Predicates mirror the Finance owner's `validate_pos_setup_accounts` / `validate_pos_service_charge_account` shapes (`finance_rd_pos_account_id_active`, `finance_rd_fin5_chart_currency`) and the Commerce currency read (`commerce_rd_currency_by_company`), all tenant-scoped by `company_id`. Journal/receipt/invoice/money writes stay the composition Finance queue (`source_required` on this source). |

Pinned in crate tests: `settlement_finance` unit tests (SQL shapes, bind counts, tenant predicates, accounts-json parsing). Composition binding of the validation overrides (alongside the existing Finance queue writes) is the lead step.

## Exception commands (second worker)

| Family | Native Rust |
| --- | --- |
| `exception.attach_provider`, `exception.retry` (`POST /pos/[...path]` commands) | `commands_http` `PosOperation::ExceptionAttachProvider`/`ExceptionRetry` + domain parse + application handlers + Pg adapter owner SQL (kinds `core_readposjobs2lock_555`, `core_readposrefundpayments2_460`, `core_readpospayments14_464`, `core_writeposjobs3_468`, `core_writeposjobs4_483`, `core_writeposrefunds1_476`, `core_readposrefundpayments4_479`, `core_readposrefundpayments3lock_556`). Legacy TS job payloads take the retained merge; native `stripe_native_*` payloads (strict `deny_unknown_fields` worker contract) requeue byte-identical, with attach bind + native check enqueue for checkout/refund native kinds whose `record_id` is the payment/refund-payment id. Native refund email correction fails closed (`POS_PROVIDER_LOOKUP_REQUIRED`): the native payload has no attempts field. Native check/cancel action records stay fail-closed for attach (`POS_PROVIDER_TYPE`). |

Pinned in crate tests: `modules/pos/server/tests/exception_commands.rs` (`pos_exception_commands`). TS branches retained: UI still sends both operations (`modules/pos/ui/src/components/pos-backoffice-console.tsx:345`, `standard-pos-backoffice-console.tsx:349`) and the TS `posCommand` path still serves them, so deletion is not proven zero-consumer.

## Blockers / not POS-owned here (no handler invented)

- **Stripe TH realm mount + `GET pos/connect/callback`** — OAuth finish needs the composition-supplied `StripeRealm` (TH/THB), provider client and admin handoff redirect. Skipped per instruction; needs composition.
- **`POST /api/pos/stripe/webhook`** (top-level, host-routed) — holding resolution happens in composition; only the holding-scoped webhook router exists here.
- **`POST pos/images/upload`, `GET pos/images/{id}`, `catalog.image`** — Files attachment owner (set/file reserve, scan, object bytes) plus POS image rows; cross-owner, not SQL-only.
- **`GET /pos/startup` full payload + `POST /pos/startup/*`** — Finance prerequisites/posting setup and Commerce masters; POS owns only the facts subset above.
- **`GET|POST pos/initial-physical-stock/*`** — Inventory-owned count workspace/commands.
- **TS-only command operations** with no `PosOperation` in Rust: `settlement.refresh|match|map_external`, `customer.create`, `settings.bootstrap`, `sale.charge_to_room`, `sale.reverse_room_charge`, `connection.oauth` (`exception.*` is now native, above). These need Stripe/Finance/PMS ports beyond the nearest POS pattern; not stubbed.
