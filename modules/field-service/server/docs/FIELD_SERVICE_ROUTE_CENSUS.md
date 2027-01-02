# Field-service route census: retained families vs Rust routes

Scope: `modules/field-service/server/src`. Next/UI families are the
`field-service` API paths consumed by `modules/field-service/ui/src`
(`native-workspace`, `native-reserve-command`, `customer-preparation-command`,
`parts-setup-command`, `initial-physical-stock-count-command`,
`native-parts-setup`, `native-initial-count`). No Next route was deleted.

| Family (UI/Next path) | Rust route in this module | Status |
|---|---|---|
| `GET .../field-service/workspace` | Was composition-only; now `field_workspace_detail_router` (SQL: `lock_workspace_sources`+`read_workspace_rows`) | Closed by `workspace_detail_http` |
| `GET .../field-service/orders/{id}/detail` | Was composition-only; now same router (SQL: `lock_detail_sources`+`read_detail_rows`) | Closed by `workspace_detail_http` |
| `GET .../field-service/{order_id}/reservations/{reservation_id}` | `field_reservation_readback_router` (`reservation_read_http`) | Covered |
| `GET .../field-service/{order_id}/parts-reservations/{reservation_id}` | `field_part_reservation_router` (`reservation_part_http`, owner SQL store) | Covered |
| `POST .../field-service` (request/create/visit/parts/billing/agreement commands) | Composition core owns dispatch; module ports: `parts`, `request_order`, `request_agreement`, `agreement_create`, `agreement_review`, `visit` | Covered (composition-mounted) |
| `GET/POST .../field-service/customer-preparation[/confirmations]` | Composition-owned; module domain ports only | Covered (composition-mounted) |
| `GET/POST .../field-service/parts-setup/**` | Composition-owned; module `service_parts_posting` SQL port | Covered (composition-mounted) |
| `GET/POST .../field-service/initial-physical-stock/**` | Composition-owned transport; module ports only | Covered (composition-mounted) |
| `GET .../field-service/executive` | Module-local `field_executive_router` (`executive_http`: closed registered query keys + domain bounds, `{context,data}`/data-kind pin; SQL: `read_field_executive_candidates`/`read_field_evidence_candidates`) | Closed by `executive_http` |
| `POST .../field-service/executive-evidence/{action}`, `GET .../work`, `orders/{id}/source-record`, `billings/{key}`, `agreements/{reviews,creates}/{key}`, `requests/{key}`, `orders/{key}` | Composition-mounted reads; module SQL/domain ports (`work`, `source_record`, `detail` billing link, `agreement_review/create`, `request_*`, `executive_evidence`) | Covered (composition-mounted) |
| `GET/POST .../field-service/{operations,collaboration,inbox-candidates,inbox/{id}/state,support/{ticket_id}}`, `attachment-sets` | Composition/other-owner routes using module ports where applicable | Covered (composition-mounted, outside this crate's router scope) |

The two module-local router gaps were workspace and detail: their SQL and
domain flags already lived here (`adapters/workspace.rs`,
`adapters/detail.rs`, `domain/workspace.rs`) but no HTTP handler did.
`workspace_detail_http` closes them following the `reservation_read_http`
pattern (registered Host/Holding target, Origin check, no query/body,
`{context,data}` envelope pin, detail `data.order.id` pin). Composition still
own creating the backend (session/scope + serializable SQL unit) and mounting
the router. Parity pinned by `server/tests/workspace_detail_http.rs`
(`workspace_detail_http` test) and adapter unit tests.

The next module-local gap was executive: its SQL, query policy and aggregate
already lived here (`adapters/executive.rs`, `domain/executive.rs`) but no
in-crate HTTP handler did. `executive_http` closes it following the same
pattern (registered Host/Holding target, Origin check, empty body), except
the registered query keys are parsed in the application layer and admitted
only through the domain bounds; the domain witness pins the retained
`{context,data}` envelope and the data kind (`available`/`evidence`/`raw`).
Parity pinned by `server/tests/executive_http.rs` (`executive_http` test)
plus domain/application/adapter unit tests. Server TypeScript in this module
was already zero files at census time; no TS was deleted by either slice.

The record-purchases port (`record_purchases`: scope fragment, point-read
guard, metric-history access) is not an HTTP route: its retained consumers
are the Records TypeScript callsites in `records.ts`
(`fieldServiceSourceReadScope` → `records_frag_field_service_source_records`,
`requireFieldServiceWorkspaceRecordRead` →
`records_rd_field_workspace_record_probe`) and the runtime executive
`fieldServiceMetricHistoryAccess` (now via the executive `accessOnly` read
above). The owner-side handler `plan_field_record_purchases` resolves those
registered kinds against the owner-fixed probes in
`record-probe-sources.json`, and `execute_field_record_purchases` executes
the point-probe kind by id on the caller's unit (fragment kinds return the
partition payload without probing; bad binds and unknown kinds fail closed
without probing); dispatching the Records plan route to it (and
retiring the Records-crate byte copies) is the lead's composition step.
Parity pinned by `server/tests/record_purchases.rs` plus
domain/application/adapter unit tests. No TypeScript was deleted: the
field-service server already had zero TS files, and the `records.ts` /
`metrics.ts` successors have live in-file consumers.
