//! Field record-purchases partition policy; plain facts only, no SQL text.
//!
//! Native successor of the decision half of the retired TypeScript
//! `adapters/record-purchases.ts` (`serviceSourceReadScope`,
//! `requireServiceWorkspaceRecordRead`, `serviceMetricHistoryAccess`).
//! The generic Records engine must never expose Field rows through its
//! list/search/page reads, and a point read of a Field document — under
//! the `field_service` module or under any aliased module whose id is an
//! actual Field order/agreement — fails closed to the native Records
//! transaction. The two owner-fixed probe statements themselves live in
//! `adapters/record-probe-sources.json` (see `crate::records::adapters::record_probe`);
//! this module only assembles the fixed partition wrapper around the
//! scope probe the caller supplies and decides fail-closed outcomes.
//! No purchase witness is constructed here: history admission for the
//! metric map arrives as the already-resolved `allowed` fact from the
//! application port (the retained `nativeFieldReportAccess` outcome).

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Records module identity partitioned away from generic workspace reads.
pub const FIELD_SERVICE_MODULE_ID: &str = "field_service";

/// Fail-closed error code of the retired TypeScript guard, unchanged.
pub const FIELD_RECORD_NATIVE_UNIT_CODE: &str = "FIELD_RECORD_SOURCE_NATIVE_UNIT_REQUIRED";

/// Fail-closed error message of the retired TypeScript guard, unchanged.
pub const FIELD_RECORD_NATIVE_UNIT_MESSAGE: &str =
    "This Field document requires the native Records transaction.";

/// Records command-plan fragment kind for the list/search partition
/// (binds: none). Registered in the Records crate's plan route
/// (`records_frag_field_service_source_records`); the owner-side handler
/// in the application port resolves the same kind.
pub const FRAG_FIELD_SERVICE_SOURCE_RECORDS: &str = "records_frag_field_service_source_records";

/// Records command-plan point-probe kind for the cross-module guard
/// (binds `[id]`). Registered in the Records crate's plan route
/// (`records_rd_field_workspace_record_probe`); the owner-side handler
/// in the application port resolves the same kind.
pub const RD_FIELD_WORKSPACE_RECORD_PROBE: &str = "records_rd_field_workspace_record_probe";

/// Bind count of the fragment kind: the partition predicate carries no
/// binds (`args: []` in the retired TypeScript).
pub const FIELD_SERVICE_SOURCE_SCOPE_BIND_COUNT: usize = 0;

/// Bind count of the point-probe kind: `[id]`.
pub const FIELD_WORKSPACE_RECORD_PROBE_BIND_COUNT: usize = 1;

/// Metric keys answered by `serviceMetricHistoryAccess`, in TS order.
pub const METRIC_HISTORY_KEYS: [&str; 3] = [
    "open-service-orders",
    "service-billing-releases",
    "field-visit-completion",
];

/// Closed list surface a Field source id can be read through. The retired
/// TypeScript literal was `"records"` only; the partition predicate is
/// surface-independent, so the variant is carried for signature parity
/// with the retained Records callsites and never widens the scope.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FieldRecordScopeSurface {
    /// Generic Records list/search/page reads (`workspace_records`).
    Records,
}

impl FieldRecordScopeSurface {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Records => "records",
        }
    }
}

/// Scope fragment: `?`-dialect predicate text plus its binds in caller
/// order, ready to splice at a Records fragment marker. The retained
/// Field fragment binds nothing (`args: []` in TS).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldSourceReadScope {
    pub where_clause: String,
    pub args: Vec<Option<String>>,
}

/// Per-metric history admission. The retired TypeScript returned one
/// shared `allowed` boolean under all three metric keys.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FieldMetricHistory {
    pub open_service_orders: bool,
    pub service_billing_releases: bool,
    pub field_visit_completion: bool,
}

pub fn is_native_module(module_id: &str) -> bool {
    module_id == FIELD_SERVICE_MODULE_ID
}

/// The 503 fail-closed error (`FIELD_RECORD_SOURCE_NATIVE_UNIT_REQUIRED`).
pub fn native_unit_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        FIELD_RECORD_NATIVE_UNIT_CODE,
        FIELD_RECORD_NATIVE_UNIT_MESSAGE,
    )
}

pub fn record_purchases_plan_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "FIELD_RECORD_PURCHASES_PLAN_INVALID",
        "Review the Field record plan request.",
    )
}

/// Adapter-boundary failure for an unexecutable probe (the talent-work
/// `source_invalid` precedent): persistence failures never leak SQL or
/// storage detail across the port, and never read as "not native".
pub fn record_probe_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FIELD_RECORD_PURCHASES_UNAVAILABLE",
        "The Field record probe is unavailable.",
    )
}

/// Assemble the partition predicate around the owner-fixed scope probe:
/// `(workspace_records.module_id<>'field_service' AND NOT EXISTS(<probe>))`,
/// byte-identical to the retired TypeScript fragment. The probe is the
/// closed `sourceReadScopeProbe` statement from `record_probe`; callers
/// never supply SQL text beyond selecting that fixed kind.
pub fn partition_where(source_read_scope_probe: &str) -> String {
    format!(
        "(workspace_records.module_id<>'field_service' AND NOT EXISTS({source_read_scope_probe}))"
    )
}

/// The retained point-read decision: fail closed when the requested
/// module is `field_service` or the cross-module probe matched an actual
/// Field order/agreement id; admit otherwise.
pub fn require_fail_closed(module_id: &str, probe_matched: bool) -> Result<(), BusinessError> {
    if is_native_module(module_id) || probe_matched {
        return Err(native_unit_required());
    }
    Ok(())
}

/// Map the resolved executive-access outcome onto the three history
/// metrics, exactly as the retired TypeScript object literal did.
pub fn service_metric_history(allowed: bool) -> FieldMetricHistory {
    FieldMetricHistory {
        open_service_orders: allowed,
        service_billing_releases: allowed,
        field_visit_completion: allowed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;

    const PROBE: &str = "SELECT 1 FROM (SELECT id FROM field_service_agreements UNION SELECT id FROM field_service_orders) native_field_record WHERE native_field_record.id=workspace_records.id";

    #[test]
    fn partition_where_keeps_the_retained_wrapper_around_the_owner_probe() {
        assert_eq!(
            partition_where(PROBE),
            format!("(workspace_records.module_id<>'field_service' AND NOT EXISTS({PROBE}))")
        );
        assert!(!partition_where(PROBE).contains(';'));
    }

    #[test]
    fn native_module_identity_is_exact() {
        assert!(is_native_module("field_service"));
        assert!(!is_native_module("projects"));
        assert!(!is_native_module(""));
        assert!(!is_native_module("field_service "));
        assert_eq!(FieldRecordScopeSurface::Records.as_str(), "records");
    }

    #[test]
    fn fail_closed_decision_covers_module_match_probe_match_and_admission() {
        for (module_id, matched) in [
            ("field_service", false),
            ("field_service", true),
            ("projects", true),
        ] {
            let error = require_fail_closed(module_id, matched).unwrap_err();
            assert_eq!(
                error.kind,
                FailureKind::Unavailable,
                "{module_id}/{matched}"
            );
            assert_eq!(
                error.code, FIELD_RECORD_NATIVE_UNIT_CODE,
                "{module_id}/{matched}"
            );
            assert_eq!(
                error.message, FIELD_RECORD_NATIVE_UNIT_MESSAGE,
                "{module_id}/{matched}"
            );
        }
        assert!(require_fail_closed("projects", false).is_ok());
        assert!(require_fail_closed("", false).is_ok());
        let error = native_unit_required();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "FIELD_RECORD_SOURCE_NATIVE_UNIT_REQUIRED");
        assert_eq!(
            error.message,
            "This Field document requires the native Records transaction."
        );
    }

    #[test]
    fn metric_history_maps_one_outcome_onto_all_three_keys() {
        assert_eq!(
            service_metric_history(true),
            FieldMetricHistory {
                open_service_orders: true,
                service_billing_releases: true,
                field_visit_completion: true,
            }
        );
        assert_eq!(
            service_metric_history(false),
            FieldMetricHistory {
                open_service_orders: false,
                service_billing_releases: false,
                field_visit_completion: false,
            }
        );
        assert_eq!(
            METRIC_HISTORY_KEYS,
            [
                "open-service-orders",
                "service-billing-releases",
                "field-visit-completion"
            ]
        );
        let error = record_probe_unavailable();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "FIELD_RECORD_PURCHASES_UNAVAILABLE");
    }

    #[test]
    fn plan_invalid_is_the_closed_execution_rejection() {
        let error = record_purchases_plan_invalid();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "FIELD_RECORD_PURCHASES_PLAN_INVALID");
        assert_eq!(error.message, "Review the Field record plan request.");
    }
}
