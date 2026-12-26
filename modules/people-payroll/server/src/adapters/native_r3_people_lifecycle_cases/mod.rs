//! Native R3 owner slice for the retained people lifecycle
//! case family: `previewLifecycle` / `saveLifecycle`
//! (`POST .../people/lifecycle/{placements,cases}/{preview,draft,submit}`),
//! placement batch (`POST .../people/lifecycle/placements/batch/{preview,submit}`)
//! and preparation-task completion
//! (`POST .../people/lifecycle/tasks/{id}/complete`).
//! Owner reads, one-transaction staged commits (org-snapshot
//! guard, legacy-supersede effects, case-version guard, case
//! upsert/snapshot, outgoing cutoff, prepared-package guard,
//! clearance/generic tasks, planned retirement notifications)
//! and the workflow ledger live here; the Organization graph
//! snapshot + staffing validation, the Collaboration
//! notification planner and the Calendar task command stay
//! composition ports. Packages, position bind and
//! request-access (IAM command envelope) remain TS-only.
//! No TypeScript SQL or fallback is added.

mod application;
mod domain;
mod http;
mod postgres;

pub use crate::adapters::native_r3_people_lifecycle_writes::LifecycleActor;
pub use application::{
    BatchChildPlan, CalendarTaskPort, CaseFuture, CasePorts, CaseReads, CaseUnit, NotificationPort,
    OrgGraphGuardPort, RetirementNotifyRequest, StaffOrgError, StaffOrgFacts,
    StaffOrganizationPort, complete_task, preview_batch, preview_case, save_case, submit_batch,
};
pub use domain::{
    BatchInput, BatchItem, BatchItemPreview, BatchPreview, BatchResult, Binding, ClearanceTask,
    CurrentCase, CurrentEmployee, EngagementRow, GenericTask, LegacyCaseRow, LegacyPlan,
    LegacySupersede, LifecycleInput, OldGrant, PlannedStatement, PreviewPositionRow, PreviewResult,
    RecommendedLeave, RecommendedPay, SavePlan, SavePosition, SaveResult, SettingsDef,
    SupersedeRef, TaskResult, assemble_preview, batch_input_json, batch_key_gate, batch_token,
    changed, clearance_label, clearance_permission, dyn_message, err, evaluate_engagement,
    evaluate_legacy, evaluate_save, lifecycle_input_json, parse_batch_input, parse_lifecycle_input,
    parse_package_def, parse_settings_def, parse_supersede, parse_task_body, prepare_batch_items,
    preview_token, require_batch_authority, require_company, require_people_manage,
    require_readable, save_payload_json,
};
pub use http::{CaseTarget, router_with_case_ports, router_with_ports};
pub use postgres::{
    ALL_STATEMENTS, GUARD_CASE_CURRENT, GUARD_CASE_NOOP, GUARD_CLEARANCE_OWNER, GUARD_LEGACY_CASE,
    GUARD_ORG_GRAPH, GUARD_PREPARED_PACKAGE, GUARD_PROTECTED_PERSON, PgCaseWrites, SQL_ACTIVE_CASE,
    SQL_BATCH_PEOPLE, SQL_BATCH_POSITIONS, SQL_BINDING, SQL_CLEARANCE_OWNER, SQL_CURRENT_CASE,
    SQL_ENGAGEMENT, SQL_LEGACY_CASE, SQL_LINKED_ACCOUNTS, SQL_MANAGER_USER, SQL_OLD_ASSIGNMENTS,
    SQL_POSITION_TASK, SQL_PREVIEW_POSITION, SQL_PROTECTED_OWNER, SQL_RECOMMENDED_LEAVE,
    SQL_RECOMMENDED_PAY, SQL_REPLAY, SQL_REVISION, SQL_SAVE_POSITION, SQL_SETTINGS_DEF,
    STMT_AUDIT_SUPERSEDE, STMT_FAIL_REVIEW, STMT_REVOKE, STMT1_LEGACY_CANCEL, STMT2_LEGACY_TASKS,
    STMT3_CASE_UPSERT, STMT4_SNAPSHOT, STMT5_CUTOFF, STMT6_DEPARTURE, STMT7_CLEARANCE_TASK,
    STMT8_GENERIC_TASK,
};

#[cfg(test)]
mod tests {
    use super::domain::parse_task_body;
    use serde_json::json;

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert_eq!(parse_task_body(&json!({"expectedVersion": 3})).unwrap(), 3);
        assert!(parse_task_body(&json!({"expectedVersion": 0})).is_err());
    }
}
