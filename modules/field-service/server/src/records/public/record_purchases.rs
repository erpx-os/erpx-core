//! Native Field record-purchases partition port.
//!
//! Successor of the retired TypeScript public barrel
//! `public/record-purchases.ts` (`serviceSourceReadScope`,
//! `requireServiceWorkspaceRecordRead`, `serviceMetricHistoryAccess`).
//! The scope fragment and point-read guard execute the owner-fixed
//! probes of [`crate::public::record_probe`] — the same statements the
//! TypeScript spliced/executed — through [`PgFieldRecordPurchases`] on
//! the caller's unit; no new SQL is introduced here.
//!
//! Binding state: the Records crate registers the plan kinds
//! `records_frag_field_service_source_records` and
//! `records_rd_field_workspace_record_probe` ([`FRAG_FIELD_SERVICE_SOURCE_RECORDS`] /
//! [`RD_FIELD_WORKSPACE_RECORD_PROBE`]), and the retained Records
//! TypeScript callsites (`fieldServiceSourceReadScope` /
//! `requireFieldServiceWorkspaceRecordRead` in `records.ts`) already
//! resolve through that plan route. [`plan_field_record_purchases`] is
//! the owner-side handler for the same kinds (fragment: no binds;
//! probe: one non-empty id), so composition can dispatch the Records
//! callsites to this crate and retire the Records-crate byte copies.
//! [`FieldReportAccessPort`] remains composition-bound to the
//! executive-access resolution (the `nativeFieldReportAccess`
//! successor) capturing the selected actor; its current TypeScript
//! consumer (`fieldServiceMetricHistoryAccess` in the runtime
//! executive metrics) already resolves through the native executive
//! report (`accessOnly`). The single-order source read itself already
//! lives in [`crate::public::source_record`] and is not duplicated here.

pub use crate::records::adapters::record_purchases::{
    PROBE_SOURCE_READ_SCOPE, PROBE_WORKSPACE_RECORD, PgFieldRecordPurchases,
};
pub use crate::records::application::record_purchases::{
    FieldRecordPurchasesExecution, FieldRecordPurchasesFuture, FieldRecordPurchasesPlan,
    FieldRecordPurchasesRead, FieldReportAccessPort, execute_field_record_purchases,
    plan_field_record_purchases, require_service_workspace_record_read,
    service_metric_history_access, service_source_read_scope,
};
pub use crate::records::domain::record_purchases::{
    FIELD_RECORD_NATIVE_UNIT_CODE, FIELD_RECORD_NATIVE_UNIT_MESSAGE, FIELD_SERVICE_MODULE_ID,
    FIELD_SERVICE_SOURCE_SCOPE_BIND_COUNT, FIELD_WORKSPACE_RECORD_PROBE_BIND_COUNT,
    FRAG_FIELD_SERVICE_SOURCE_RECORDS, FieldMetricHistory, FieldRecordScopeSurface,
    FieldSourceReadScope, METRIC_HISTORY_KEYS, RD_FIELD_WORKSPACE_RECORD_PROBE, is_native_module,
    native_unit_required, partition_where, record_probe_unavailable,
    record_purchases_plan_invalid, require_fail_closed, service_metric_history,
};
