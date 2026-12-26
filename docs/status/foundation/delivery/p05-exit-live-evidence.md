# P05 exit live-pilot evidence: live round-trip Postgres files vs composition registration

Evidence lane only. This document maps every
`tests/integration/*/rust-*-live-round-trip-postgres.test.rs` file to the P05
product family it proves and to its registration (or absence) in
[platform/composition/Cargo.toml](../../../../platform/composition/Cargo.toml).
It changes no code and claims no test pass: file existence and Cargo
registration are mapped, execution is not re-proven here (see §5).

Checkout HEAD for every count: `e17cdbbf4913065c34508aebe5a2daccbc135e8b`
(`git rev-parse HEAD`, branch `codex/erpx-dioxus-foundation`). Snapshot taken
2026-12-18T10:20+07:00 in a working tree with active writers from other
lanes. One registration (`booking_live_round_trip_postgres`) appeared in
`platform/composition/Cargo.toml` during this lane (registered count 6 → 7),
so re-run the §1 queries before the lead relies on any count below.

## 1. Method

- File inventory: `tests/integration/*/rust-*-live-round-trip-postgres.test.rs`
  plus a recursive `find tests/integration -name
  "rust-*-live-round-trip-postgres.test.rs"`. Both return the same 15 files;
  no deeper nesting exists.
- Registration inventory: every `[[test]]` block in
  `platform/composition/Cargo.toml` whose `path` contains
  `live-round-trip`, parsed two independent ways — host-side text parse and
  `tomllib` parse inside the Foundation workspace container
  (`DOCKER_CONTEXT=colima-erpx-foundation`,
  `ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`,
  `docker-compose -f .devcontainer/foundation/compose.yaml exec -T
  -e ERPX_BUN_BIN=/usr/local/bin/bun -e CARGO_BUILD_JOBS=1 workspace`).
  Both parses agree at the snapshot: 7 registrations, 0 pointing at a
  missing file. No cargo command was run in this lane, so none ran on the
  host either.
- Family universe: the 18 product families in [queue.json](../queue.json)
  (`P05-<FAMILY>-01` … `-05`, 90 tasks). The five `P05-EXIT-NEXT-*` tasks are
  exit plumbing, not product families, and are excluded from the denominator.
- Family assignment per file is corroborated three ways, not by filename
  alone: the entry test function name, the owning server crate imported at
  the top of the file, and the family-to-owner mapping in the matching
  [p05-\<family\>.md](p05-supply.md) scope document. No live file carries a
  `P05-` task ID in its text.

## 2. Registered pilots (7 files)

Every registration below is a `[[test]]` block with
`required-features = ["existing-business"]` at the end of
`platform/composition/Cargo.toml`. Every pilot follows the same shape: one
`#[tokio::test]`-style entry function that writes and re-reads a record
through the real HTTP/router and Postgres stack (`*_live_*_round_trip_*`)
and asserts a denied outcome for a wrong role, holding or actor
(`*_and_denied_*`).

| File | P05 family | Cargo test name (Cargo.toml line) | Proves (entry test) |
| --- | --- | --- | --- |
| `tests/integration/apps/rust-apps-live-round-trip-postgres.test.rs` | APPS | `apps_live_round_trip_postgres` (L895) | `apps_live_notice_round_trip_and_denied_broadcast` |
| `tests/integration/assets/rust-assets-live-round-trip-postgres.test.rs` | ASSETS | `assets_live_round_trip_postgres` (L880) | `assets_live_register_place_round_trip_and_denied_role` |
| `tests/integration/customer_360/rust-customer-live-round-trip-postgres.test.rs` | CUSTOMER | `customer_live_round_trip_postgres` (L890) | `customer_live_note_round_trip_and_denied_role` |
| `tests/integration/it/rust-it-live-round-trip-postgres.test.rs` | IT | `it_live_round_trip_postgres` (L885) | `it_live_round_trip_entries_detail_denied_and_foreign` |
| `tests/integration/learning/rust-learn-live-round-trip-postgres.test.rs` | LEARN | `learn_live_round_trip_postgres` (L875) | `learn_live_course_assignment_completion_round_trip_and_denied_role` |
| `tests/integration/pos/rust-pos-live-round-trip-postgres.test.rs` | POS | `pos_live_round_trip_postgres` (L870) | `pos_live_sale_round_trip_and_denied_role` |
| `tests/integration/pms/rust-booking-live-round-trip-postgres.test.rs` | PMS (booking slice) | `booking_live_round_trip_postgres` (L900) | `booking_live_guest_round_trip_and_denied_access` |

Working-tree state of the registered files at the snapshot: `assets`,
`customer_360`, `learning` and `pos` are tracked and clean; `apps` and `it`
are tracked with other lanes' modifications; `pms/rust-booking-…` is
untracked WIP from another lane (its registration above is likewise
uncommitted). Registration in a dirty `Cargo.toml` is not yet committed
evidence.

## 3. Files with no registration (8 files)

`platform/composition/Cargo.toml` sets `autotests = false` (L8), so a live
file with no `[[test]]` block is never compiled or run by Cargo. These eight
pilots currently prove nothing in any suite until the lead registers them.

| File | P05 family | Proves (entry test) |
| --- | --- | --- |
| `tests/integration/field_service/rust-service-live-round-trip-postgres.test.rs` | SERVICE | `service_live_reserve_round_trip_replay_and_denied_role` |
| `tests/integration/manufacturing/rust-manufacturing-live-round-trip-postgres.test.rs` | MANUFACTURING | `manufacturing_live_specification_round_trip_and_denied_role` |
| `tests/integration/people_payroll/rust-people-live-round-trip-postgres.test.rs` | PEOPLE | `people_live_payroll_round_trip_and_denied_role` |
| `tests/integration/pms/rust-pms-live-round-trip-postgres.test.rs` | PMS (guest reservation) | `pms_live_guest_reservation_round_trip_and_denied_role` |
| `tests/integration/projects/rust-projects-live-round-trip-postgres.test.rs` | PROJECTS | `projects_live_create_edit_read_round_trip_and_denied_role` |
| `tests/integration/sales/rust-sales-live-round-trip-postgres.test.rs` | SALES | `sales_live_price_list_round_trip_and_denied_role` |
| `tests/integration/support/rust-support-live-round-trip-postgres.test.rs` | SUPPORT | `support_live_ticket_round_trip_and_denied_roles` |
| `tests/integration/talent/rust-recruit-live-round-trip-postgres.test.rs` | RECRUIT | `recruit_live_requisition_round_trip_and_denied_role` |

Working-tree state at the snapshot: `manufacturing` and `pms` (guest
reservation) are tracked (`manufacturing` modified by another lane, `pms`
clean); the other six are untracked files from other lanes. Two of the eight
are therefore committed sources that Cargo silently skips today.

## 4. Gap lists

### 4.1 File but no registration

Eight files, seven families with no registered pilot plus one half-covered
family (full list in §3):

- SERVICE — `rust-service-live-round-trip-postgres.test.rs`
- MANUFACTURING — `rust-manufacturing-live-round-trip-postgres.test.rs`
- PEOPLE — `rust-people-live-round-trip-postgres.test.rs`
- PROJECTS — `rust-projects-live-round-trip-postgres.test.rs`
- SALES — `rust-sales-live-round-trip-postgres.test.rs`
- SUPPORT — `rust-support-live-round-trip-postgres.test.rs`
- RECRUIT — `rust-recruit-live-round-trip-postgres.test.rs`
- PMS (partial) — `rust-pms-live-round-trip-postgres.test.rs` is
  unregistered while the family's booking slice (§2) is registered.

### 4.2 Registration but no file

None. All 7 `live-round-trip` registrations in
`platform/composition/Cargo.toml` resolve to an existing file (verified by
path join against the §1 inventory in both parses).

### 4.3 No live pilot at all

Four of the 18 queue families have no `rust-*-live-round-trip-postgres`
file under any owner directory:

| Family | Nearest registered proof today | Why it is not a live pilot |
| --- | --- | --- |
| FINANCE | `finance_exit_read_proof_postgres` (Cargo.toml L740) | Exit read-proof only; no round-trip write/read pilot |
| SUPPLY | `inventory_exit_read_proof_postgres` (L760) | SUPPLY spans inventory/procurement/quality owners (p05-supply.md §1); none has a live round-trip file |
| LEGAL | `legal_exit_read_proof_postgres` (L770) | Exit read-proof only; no round-trip write/read pilot |
| CRM | `crm_exit_read_proof_postgres` (L745) | Exit read-proof only; the `customer_360` live file proves CUSTOMER, not CRM |

### 4.4 Family rollup (18 families)

| Family | Live files | Registered | Queue `-04` status at snapshot |
| --- | --- | --- | --- |
| APPS | 1 | 1 | review |
| ASSETS | 1 | 1 | done |
| CRM | 0 | 0 | done |
| CUSTOMER | 1 | 1 | done |
| FINANCE | 0 | 0 | done |
| IT | 1 | 1 | done |
| LEARN | 1 | 1 | review |
| LEGAL | 0 | 0 | review |
| MANUFACTURING | 1 | 0 | done |
| PEOPLE | 1 | 0 | done |
| PMS | 2 | 1 of 2 | done |
| POS | 1 | 1 | review |
| PROJECTS | 1 | 0 | done |
| RECRUIT | 1 | 0 | done |
| SALES | 1 | 0 | done |
| SERVICE | 1 | 0 | done |
| SUPPLY | 0 | 0 | done |
| SUPPORT | 1 | 0 | done |

Totals: 15 files, 14 families covered by a file, 7 files registered,
6 families fully registered, 1 family half-registered (PMS), 7 families
with a file but no registration, 0 registrations without a file,
4 families with no live pilot at all.

## 5. Caveats and next actions for the lead

- Existence and registration are not a pass. No pilot was executed in this
  lane; the 7 registered pilots still need focused runs in the Foundation
  container (serialized `CARGO_BUILD_JOBS=1`, Postgres test environment)
  before any of them counts as correctness evidence for `-04`. Several
  `-04` tasks already read `done` in the queue (§4.4) on other evidence;
  this map does not re-certify them.
- The eight unregistered files (§3) need eight `[[test]]` blocks in
  `platform/composition/Cargo.toml` following the existing pattern
  (`required-features = ["existing-business"]`, names
  `<family>_live_round_trip_postgres`). That file is lead-owned; this lane
  did not touch it.
- FINANCE, SUPPLY, LEGAL and CRM (§4.3) need new live round-trip pilots
  before P05 exit can claim a live write/read + denied-role proof per
  family; their registered exit read-proofs do not cover the write half.
- Re-run §1 at integration time: the tree is dirty with other lanes' WIP
  and the registered count already moved once during this snapshot.

