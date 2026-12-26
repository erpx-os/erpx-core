//! Pin/parity tests for the native Field record-purchases port against
//! the retained Records callsites: `serviceSourceReadScope` (fragment,
//! no binds), `requireServiceWorkspaceRecordRead` (fail-closed guard;
//! `field_service` short-circuits the probe) and
//! `serviceMetricHistoryAccess` (one outcome under all three metric
//! keys), plus the owner-side plan handler for the registered Records
//! kinds. Dispatch is in-process via fakes; composition wiring of the
//! Records plan route to this handler is the lead's step.
use erpx_field_service_server::public::record_purchases::{
    FIELD_RECORD_NATIVE_UNIT_CODE, FIELD_SERVICE_SOURCE_SCOPE_BIND_COUNT,
    FIELD_WORKSPACE_RECORD_PROBE_BIND_COUNT, FRAG_FIELD_SERVICE_SOURCE_RECORDS, FieldMetricHistory,
    FieldRecordPurchasesExecution, FieldRecordPurchasesFuture, FieldRecordPurchasesPlan,
    FieldRecordPurchasesRead, FieldRecordScopeSurface, FieldReportAccessPort, METRIC_HISTORY_KEYS,
    PROBE_SOURCE_READ_SCOPE, PROBE_WORKSPACE_RECORD, RD_FIELD_WORKSPACE_RECORD_PROBE,
    execute_field_record_purchases, plan_field_record_purchases,
    require_service_workspace_record_read, service_metric_history_access,
    service_source_read_scope,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::sync::Mutex;

const SCOPE_PROBE: &str = "SELECT 1 FROM (SELECT id FROM field_service_agreements UNION SELECT id FROM field_service_orders) native_field_record WHERE native_field_record.id=workspace_records.id";
const RECORD_PROBE: &str = "SELECT 1 FROM (SELECT id FROM field_service_agreements UNION SELECT id FROM field_service_orders) native_field_record WHERE id=?";

struct Fake {
    matched: bool,
    report: bool,
    probe_calls: Mutex<Vec<String>>,
}

impl Fake {
    fn new(matched: bool, report: bool) -> Self {
        Self {
            matched,
            report,
            probe_calls: Mutex::new(Vec::new()),
        }
    }
}

impl FieldRecordPurchasesRead for Fake {
    fn source_read_scope_probe(&self) -> &'static str {
        SCOPE_PROBE
    }
    fn workspace_record_probe(&self) -> &'static str {
        RECORD_PROBE
    }
    fn workspace_record_probe_matched<'a>(
        &'a mut self,
        id: &'a str,
    ) -> FieldRecordPurchasesFuture<'a, bool> {
        self.probe_calls.lock().unwrap().push(id.to_owned());
        let matched = self.matched;
        Box::pin(async move { Ok(matched) })
    }
}

impl FieldReportAccessPort for Fake {
    fn report_accessible<'a>(&'a mut self) -> FieldRecordPurchasesFuture<'a, bool> {
        let report = self.report;
        Box::pin(async move { Ok(report) })
    }
}

#[test]
fn scope_fragment_is_the_partition_wrapper_with_no_binds() {
    let fake = Fake::new(false, true);
    let scope = service_source_read_scope(&fake, FieldRecordScopeSurface::Records);
    assert_eq!(
        scope.where_clause,
        format!("(workspace_records.module_id<>'field_service' AND NOT EXISTS({SCOPE_PROBE}))")
    );
    assert!(scope.args.is_empty());
    assert_eq!(PROBE_SOURCE_READ_SCOPE, "sourceReadScopeProbe");
    assert_eq!(PROBE_WORKSPACE_RECORD, "workspaceRecordProbe");
}

#[tokio::test]
async fn native_module_fails_closed_without_executing_the_probe() {
    let mut fake = Fake::new(false, true);
    let error = require_service_workspace_record_read(&mut fake, "field_service", "order-1")
        .await
        .unwrap_err();
    assert_eq!(error.kind, FailureKind::Unavailable);
    assert_eq!(error.code, FIELD_RECORD_NATIVE_UNIT_CODE);
    assert_eq!(error.code, "FIELD_RECORD_SOURCE_NATIVE_UNIT_REQUIRED");
    assert!(fake.probe_calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn cross_module_probe_match_fails_closed_and_unmatched_admits() {
    let mut fake = Fake::new(true, true);
    let error = require_service_workspace_record_read(&mut fake, "projects", "native-1")
        .await
        .unwrap_err();
    assert_eq!(error.code, FIELD_RECORD_NATIVE_UNIT_CODE);
    assert_eq!(
        *fake.probe_calls.lock().unwrap(),
        vec!["native-1".to_owned()]
    );

    let mut fake = Fake::new(false, true);
    require_service_workspace_record_read(&mut fake, "projects", "generic-1")
        .await
        .unwrap();
    assert_eq!(
        *fake.probe_calls.lock().unwrap(),
        vec!["generic-1".to_owned()]
    );
}

#[tokio::test]
async fn metric_history_answers_one_outcome_under_all_three_keys() {
    assert_eq!(
        METRIC_HISTORY_KEYS,
        [
            "open-service-orders",
            "service-billing-releases",
            "field-visit-completion"
        ]
    );
    let mut fake = Fake::new(false, true);
    assert_eq!(
        service_metric_history_access(&mut fake).await.unwrap(),
        FieldMetricHistory {
            open_service_orders: true,
            service_billing_releases: true,
            field_visit_completion: true,
        }
    );
    let mut fake = Fake::new(false, false);
    assert_eq!(
        service_metric_history_access(&mut fake).await.unwrap(),
        FieldMetricHistory {
            open_service_orders: false,
            service_billing_releases: false,
            field_visit_completion: false,
        }
    );
}

#[test]
fn plan_handler_resolves_registered_kinds_and_rejects_bad_binds() {
    assert_eq!(
        FRAG_FIELD_SERVICE_SOURCE_RECORDS,
        "records_frag_field_service_source_records"
    );
    assert_eq!(
        RD_FIELD_WORKSPACE_RECORD_PROBE,
        "records_rd_field_workspace_record_probe"
    );
    assert_eq!(FIELD_SERVICE_SOURCE_SCOPE_BIND_COUNT, 0);
    assert_eq!(FIELD_WORKSPACE_RECORD_PROBE_BIND_COUNT, 1);

    let fake = Fake::new(false, true);
    match plan_field_record_purchases(&fake, FRAG_FIELD_SERVICE_SOURCE_RECORDS, &[]) {
        Some(FieldRecordPurchasesPlan::Fragment(scope)) => {
            assert_eq!(
                scope.where_clause,
                format!(
                    "(workspace_records.module_id<>'field_service' AND NOT EXISTS({SCOPE_PROBE}))"
                )
            );
            assert!(scope.args.is_empty());
        }
        other => panic!("fragment kind must resolve, got {other:?}"),
    }
    match plan_field_record_purchases(
        &fake,
        RD_FIELD_WORKSPACE_RECORD_PROBE,
        &["order-1".to_owned()],
    ) {
        Some(FieldRecordPurchasesPlan::WorkspaceRecordProbe { sql, id }) => {
            assert_eq!(sql, RECORD_PROBE);
            assert_eq!(sql.matches('?').count(), 1);
            assert_eq!(id, "order-1");
        }
        other => panic!("probe kind must resolve, got {other:?}"),
    }
    for (kind, binds) in [
        (FRAG_FIELD_SERVICE_SOURCE_RECORDS, vec!["x".to_owned()]),
        (RD_FIELD_WORKSPACE_RECORD_PROBE, vec![]),
        (
            RD_FIELD_WORKSPACE_RECORD_PROBE,
            vec!["a".to_owned(), "b".to_owned()],
        ),
        (RD_FIELD_WORKSPACE_RECORD_PROBE, vec![String::new()]),
        ("records_frag_unknown", vec![]),
        ("records_rd_unknown", vec!["x".to_owned()]),
        ("sourceReadScopeProbe", vec![]),
    ] {
        assert_eq!(
            plan_field_record_purchases(&fake, kind, &binds),
            None,
            "{kind}"
        );
    }
    assert!(fake.probe_calls.lock().unwrap().is_empty());
    let _ = BusinessError::new(
        FailureKind::Unavailable,
        FIELD_RECORD_NATIVE_UNIT_CODE,
        "probe",
    );
}

#[tokio::test]
async fn execute_runs_the_probe_by_id_with_the_full_payload() {
    let mut fake = Fake::new(true, true);
    assert_eq!(
        execute_field_record_purchases(
            &mut fake,
            RD_FIELD_WORKSPACE_RECORD_PROBE,
            &["order-1".to_owned()]
        )
        .await
        .unwrap(),
        FieldRecordPurchasesExecution::WorkspaceRecordProbe {
            sql: RECORD_PROBE,
            id: "order-1".to_owned(),
            matched: true,
        }
    );
    assert_eq!(
        *fake.probe_calls.lock().unwrap(),
        vec!["order-1".to_owned()]
    );

    let mut fake = Fake::new(false, true);
    assert_eq!(
        execute_field_record_purchases(
            &mut fake,
            RD_FIELD_WORKSPACE_RECORD_PROBE,
            &["generic-1".to_owned()]
        )
        .await
        .unwrap(),
        FieldRecordPurchasesExecution::WorkspaceRecordProbe {
            sql: RECORD_PROBE,
            id: "generic-1".to_owned(),
            matched: false,
        }
    );
}

#[tokio::test]
async fn execute_fragment_and_bad_binds_never_probe() {
    let mut fake = Fake::new(true, true);
    match execute_field_record_purchases(&mut fake, FRAG_FIELD_SERVICE_SOURCE_RECORDS, &[])
        .await
        .unwrap()
    {
        FieldRecordPurchasesExecution::Fragment(scope) => {
            assert_eq!(
                scope.where_clause,
                format!(
                    "(workspace_records.module_id<>'field_service' AND NOT EXISTS({SCOPE_PROBE}))"
                )
            );
            assert!(scope.args.is_empty());
        }
        other => panic!("fragment kind must execute, got {other:?}"),
    }
    for (kind, binds) in [
        (FRAG_FIELD_SERVICE_SOURCE_RECORDS, vec!["x".to_owned()]),
        (RD_FIELD_WORKSPACE_RECORD_PROBE, vec![]),
        (RD_FIELD_WORKSPACE_RECORD_PROBE, vec![String::new()]),
        ("records_rd_unknown", vec!["x".to_owned()]),
    ] {
        let error = execute_field_record_purchases(&mut fake, kind, &binds)
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput, "{kind}");
        assert_eq!(
            error.code, "FIELD_RECORD_PURCHASES_PLAN_INVALID",
            "{kind}"
        );
    }
    assert!(fake.probe_calls.lock().unwrap().is_empty());
}
