//! Field/Operations/Collaboration/Files projection: the retained TS projector creates
//! no work_items/provider effects for these finite families. My actions uses
//! authoritative owner reads. Only the read receipt/checkpoint and write lease
//! acknowledgement are projected, preserving commit-before-ack recovery.
use crate::service_count_worker::{ProjectionScope, run_once_with_scope};
use sqlx::PgPool;
pub(crate) fn predicates() -> (String, String) {
    let q = format!(
        "({}) OR ({}) OR ({}) OR ({}) OR ({})",
        erpx_field_service_server::public::field_outbox::QUARANTINE,
        erpx_operations_server::public::field_outbox::QUARANTINE,
        erpx_collaboration_server::public::field_outbox::QUARANTINE,
        erpx_files_server::public::field_outbox::QUARANTINE,
        erpx_finance_server::public::field_outbox::QUARANTINE
    );
    let source = format!(
        "({}) OR ({}) OR ({})",
        erpx_field_service_server::public::field_outbox::ELIGIBLE,
        erpx_operations_server::public::field_outbox::ELIGIBLE,
        erpx_collaboration_server::public::field_outbox::ELIGIBLE
    );
    let eligible = format!(
        "(({source}) AND ({})) OR (({}) AND ({})) OR ({})",
        erpx_workflow_server::public::field_outbox::COMMAND_EVIDENCE,
        erpx_files_server::public::field_outbox::ELIGIBLE,
        erpx_workflow_server::public::field_outbox::FILES_COMMAND_EVIDENCE,
        erpx_finance_server::public::field_outbox::ELIGIBLE
    );
    (q, eligible)
}
pub(crate) fn ambiguous() -> &'static str {
    erpx_inventory_server::public::service_count_outbox::SERVICE_COUNT_OUTBOX_AMBIGUOUS
}
pub async fn run_once(
    write: &PgPool,
    read: &PgPool,
    token: &str,
    now: i64,
) -> Result<bool, sqlx::Error> {
    let (q, e) = predicates();
    run_once_with_scope(
        write,
        read,
        token,
        now,
        ProjectionScope {
            quarantine: &q,
            eligible: &e,
            ambiguous: ambiguous(),
        },
    )
    .await
}
#[cfg(any(feature = "private-field-api", test))]
fn scoped(pairs: &[(PgPool, PgPool)]) -> bool {
    !pairs.is_empty()
}
#[cfg(feature = "private-field-api")]
pub(crate) async fn run(
    pairs: Vec<(PgPool, PgPool)>,
    shutdown: impl std::future::Future<Output = ()> + Send,
) {
    if !scoped(&pairs) {
        panic!("FIELD_DEPENDENCY_WORKER_TARGET_REQUIRED");
    }
    let (q, e) = predicates();
    let writes: Vec<PgPool> = pairs.iter().map(|(write, _)| write.clone()).collect();
    tokio::select! {
        _=shutdown=>{},
        _=crate::service_count_worker::run_with_scope(pairs,std::future::pending(),ProjectionScope{quarantine:&q,eligible:&e,ambiguous:ambiguous()})=>{
            panic!("FIELD_DEPENDENCY_PROJECTION_SUPERVISOR_STOPPED");
        },
        _=crate::field_reservation_alerts::run(writes.clone())=>{
            panic!("FIELD_DEPENDENCY_ALERT_SUPERVISOR_STOPPED");
        },
        _=crate::inventory_reservation_alerts::run(writes)=>{
            panic!("FIELD_DEPENDENCY_ALERT_SUPERVISOR_STOPPED");
        },
    }
}
#[cfg(test)]
mod tests {
    use super::{ambiguous, predicates, scoped};
    #[test]
    fn unscoped_worker_is_not_ready() {
        assert!(!scoped(&[]));
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://127.0.0.1:1/erpx_field_dependency_test")
            .expect("lazy pool");
        assert!(scoped(&[(pool.clone(), pool)]));
    }
    #[test]
    fn quarantine_covers_every_owner_family() {
        let (quarantine, eligible) = predicates();
        for fragment in [
            erpx_field_service_server::public::field_outbox::QUARANTINE,
            erpx_operations_server::public::field_outbox::QUARANTINE,
            erpx_collaboration_server::public::field_outbox::QUARANTINE,
            erpx_files_server::public::field_outbox::QUARANTINE,
            erpx_finance_server::public::field_outbox::QUARANTINE,
        ] {
            assert!(quarantine.contains(fragment));
        }
        assert!(eligible.contains(erpx_workflow_server::public::field_outbox::COMMAND_EVIDENCE));
        assert!(eligible.contains(erpx_workflow_server::public::field_outbox::FILES_COMMAND_EVIDENCE));
        assert!(eligible.contains(erpx_finance_server::public::field_outbox::ELIGIBLE));
    }
    #[test]
    fn ambiguous_uses_inventory_predicate() {
        assert!(!ambiguous().trim().is_empty());
        assert_ne!(ambiguous().trim(), "FALSE");
        assert_eq!(
            ambiguous(),
            erpx_inventory_server::public::service_count_outbox::SERVICE_COUNT_OUTBOX_AMBIGUOUS
        );
    }
    #[test]
    fn quarantine_fits_supervisor_target() {
        let (quarantine, _) = predicates();
        assert!(!quarantine.trim().is_empty());
        assert!(quarantine.len() <= 16 * 1024);
    }
    #[cfg(feature = "private-field-api")]
    #[tokio::test]
    #[should_panic(expected = "FIELD_DEPENDENCY_WORKER_TARGET_REQUIRED")]
    async fn unscoped_worker_fails_fast() {
        super::run(vec![], std::future::pending()).await;
    }
}
