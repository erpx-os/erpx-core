pub mod port;
pub mod screens;

use std::sync::Arc;

use dioxus::prelude::*;

pub use port::{
    AUTOMATION_CROSS_COMPANY_MANAGE, AUTOMATION_MANAGE_MODULE, Access, AccountInvitation,
    AdminError, AdminPort, Agent, AgentAction, AgentChange,
    AgentVersion, Assignment, AssignmentChange, BILLING_AUDIT_LIMIT, BILLING_LIMIT,
    BILLING_REASON_LIMIT,
    BILLING_VERSION_LIMIT, BRAND_HISTORY_LIMIT, BRAND_LIMIT, BRAND_REASON_LIMIT,
    BRAND_VERSION_LIMIT, BillingAccount, BillingAudit, BillingChange, BillingCost,
    BillingCostDraft, BillingEnrollment, BillingInvoice, BillingJob, BillingLegacy, BillingPeriod,
    BillingPlan, BillingWorkspace, BrandActive, BrandCategory, BrandChange, BrandDraft,
    BrandEvent, BrandIdentity, BrandLock, BrandLockChange, BrandMedia, BrandRollbackChange,
    BrandVersion, BrandWorkspace, DirectoryWork, DirectoryWorkJob, DirectoryWorkStep,
    BetaFeedbackRow, BetaReportRow,
    EvidenceWorkspace, ExecutiveUsage, FEEDBACK_BODY_LIMIT, FEEDBACK_REPORTS_LIMIT,
    FEEDBACK_ROWS_LIMIT, FeedbackWorkspace, UsageGroup, UsageItem, can_read_feedback_reports,
    FieldSyncChange,
    FieldSyncDirection,
    FieldSyncDraft, FieldSyncImpact, FieldSyncPreview, FieldSyncReceipt, Fut,
    GovernanceWorkspace, HttpAdminPort, IAM_LIMIT, IAM_REASON_LIMIT, IAM_ROLE_ID_LIMIT,
    IAM_ROLE_NAME_LIMIT, IAM_ROLE_PERMISSION_LIMIT, IAM_USER_SESSIONS_LIMIT, IAM_VERSION_LIMIT,
    IamAssignment, IamChange, IamReviewDecision, IamReviewDraft, IamReviewReceipt, IamRole,
    IamRoleDraft, IamRoleSaveReceipt, IamUserAction, IamUserChange,
    INVITATION_ID_LIMIT, INVITATION_LIMIT, INVITE_ROLES, InviteDraft, InviteReceipt,
    InvitationReceipt, IamWorkspace, Invocation, MIGRATION_TRACK, OrganizationIndexRecord,
    OPS_DEAD_LIMIT,
    OPS_DISPLAY_LIMIT,
    OPS_ERROR_LIMIT, OPS_EVENT_LIMIT, OPS_HOLDING_ID_LIMIT, OPS_HOLDING_LIMIT, OPS_PENDING_LIMIT,
    OPS_REASON_LIMIT, OPS_ROW_LIMIT, OPS_SLUG_LIMIT, OPS_SLOT_LIMIT, OperationsWorkspace,
    PlatformDeadLetterRow, PlatformHoldingOp, PlatformProvisionRow, PlatformSlot, Pool,
    PoolAction, PoolChange, ProvisionHoldingDraft, ProvisionHoldingResult,
    RecoverDeadLetterDraft, RecoverDeadLetterResult, RunMigrationDraft, RunMigrationResult,
    ops_holding_id_ok, ops_slug_ok, usage_company_ok, usage_month_ok,
    PreviewEmployee, ProvisioningChange, ProvisioningDraft, ProvisioningPreview,
    READINESS_FILES_LIMIT, READINESS_REASON_LIMIT, READINESS_VERSION_LIMIT,
    ReadinessEvidenceEntry, ReadinessEvidenceFile, ReadinessGate, ReadinessInputs,
    ReadinessRelease, ReadinessReviewDraft, ReadinessReviewReceipt, ReadinessReviewState,
    ReadinessRevokeDraft, ReadinessRevokeReceipt, ReadinessScope, ReadinessSubmitDraft,
    ReadinessSubmitReceipt, ReadinessWorkspace, RecordDetail,
    RecordKind, Session, SessionAction, SessionChange, TECH_ENGAGEMENT_LIMIT, TECH_EXCLUDE_CHARS,
    TECH_EXCLUDE_LIMIT, TECH_FIELD_CHANGE_LIMIT, TECH_FIELD_NAME_LIMIT, TECH_FIELD_VALUE_LIMIT,
    TECH_ID_LIMIT, TECH_LIMIT, TECH_OPERATION_LIMIT, TECH_REASON_LIMIT, TECH_REVOKE_LIMIT,
    USAGE_COMPANY_LIMIT, USAGE_GENERATION_LIMIT, USAGE_HOLDING_LIMIT, USAGE_ID_LIMIT,
    USAGE_ITEM_LIMIT, USAGE_NAME_LIMIT,
    TECH_VERSION_LIMIT, TechnologyApplication, TechnologyOperation, TechnologyWorkspace,
    VersionAction, VersionChange, invite_date_ok, organization_index_record,
    readiness_criterion_permission,
};
pub use screens::{
    AccessPoliciesScreen, AccessSettingsScreen, AdminEntry, AdminSection, AdminWorkRoleChoices,
    AdminWorkRoleOption, AdminWorkRoleScreen, AdminWorkRoleStep, AdminWorkRoleTarget, AgentRecord,
    ApprovalsScreen, ApprovalsTemplatesScreen, AssignmentRecord,
    AssignmentRecordSection,
    BillingCostRecord, BillingSection,
    BillingStatementRecord, BillingStatementRecordSection, BillingWorkspaceScreen,
    BranchRecordSection, BrandDraftRecord, BrandSection, CommercialPackagesScreen,
    CommercialPackagesSection, CompanyRecordSection, DirectoryObjectsScreen,
    DirectoryObjectsSection, DirectoryWorkScreen, DirectoryWorkSection, LevelRecordSection,
    PersonRecord, PositionRecord, SettingsSection, TeamRecord,
    VersionRecordSection, port_scope, scope_key,
    BrandVersionRecord, BrandWorkspaceScreen, EvidenceSection, EvidenceWorkspaceScreen,
    FeedbackSettingsScreen,
    GovernanceSection, GovernanceWorkspaceScreen, IamAssignmentRecord, IamAssignmentRecordSection,
    IamSection, OperationsSection, OperationsWorkspaceScreen,
    IamWorkspaceScreen, InvocationRecord, InvocationRecordSection, OrganizationWorkspaceScreen,
    PoolRecord, PoolRecordSection,
    ReadinessSection, ReadinessWorkspaceScreen,
    Row, SessionRecord, TechnologySection,
    TechnologyWorkspaceScreen, UsageGroupRecord, UsageItemRecord, UsageSection,
    UsageWorkspaceScreen, VersionRecord, View,
    admin_work_role_step, admin_work_role_target, agent_action_key, agent_action_note,
    agent_invocation_record_section_ok,
    agent_create_key, agent_create_ready, agent_row, assignment_action_key,
    automation_boundary_rows, automation_manage_note,
    assignment_action_note, assignment_record_section_ok, billing_audit_row, billing_complete_key,
    billing_complete_note,
    billing_cost_note, billing_cost_row, billing_delete_key, billing_invoice_row, billing_money,
    billing_period_row, billing_reason_ready, billing_record_key, billing_record_note,
    billing_record_ready, billing_rows, brand_cancel_key, brand_cancel_note, brand_draft_row,
    brand_event_row, brand_identity_ready, brand_lock_key, brand_lock_note, brand_lock_row,
    brand_media_row, brand_publish_key, brand_publish_note, brand_reason_ready,
    brand_rollback_key, brand_rollback_note, brand_save_key, brand_save_note, brand_version_row,
    directory_work_apply_note, directory_work_manage_note, directory_work_read_note,
    directory_work_review_note, directory_work_row, directory_work_rows, error_line,
    feedback_key, feedback_ready, feedback_report_href, feedback_report_label,
    feedback_saved_line,
    governance_rows, iam_assignment_row, iam_group_id_parts, iam_reason_ready, iam_revoke_key,
    iam_revoke_note, iam_review_key, iam_review_line, iam_review_note, iam_review_ready,
    iam_role_list, iam_role_row, iam_role_save_draft, iam_role_save_key, iam_role_save_line,
    iam_role_save_note, iam_role_save_ready, iam_role_version, iam_rows, iam_user_change_line,
    iam_user_id_ready,
    iam_user_note, iam_user_restore_key, iam_user_rows, iam_user_sessions_key,
    invite_draft, invite_key, invite_line, invite_ready, invitation_change_line,
    invitation_manage_note, invitation_note, invitation_retry_key, invitation_retry_note,
    invitation_revoke_key, invitation_revoke_note, invitation_row, invitation_rows,
    invocation_row, needs_refresh,
    ops_dead_row, ops_dead_rows, ops_holding_row, ops_holding_rows, ops_manage_note,
    ops_migration_draft, ops_migration_key, ops_migration_line, ops_migration_ready,
    ops_provision_draft, ops_provision_key, ops_provision_line, ops_provision_ready,
    ops_provision_row, ops_provision_rows, ops_read_note, ops_reason_ready, ops_recover_draft,
    organization_directory_note, organization_level_rows, organization_people_rows,
    organization_position_rows, organization_unit_rows,
    ops_recover_key, ops_recover_line, ops_recover_ready, ops_slot_row, ops_slot_rows,
    readiness_evidence_row, readiness_files_render, readiness_files_text, readiness_gate_row,
    readiness_reason_ready, readiness_review_draft, readiness_review_key, readiness_review_line,
    readiness_review_note, readiness_review_ready, readiness_revoke_draft, readiness_revoke_key,
    readiness_revoke_line, readiness_revoke_note, readiness_revoke_ready, readiness_submit_draft,
    readiness_submit_key, readiness_submit_line, readiness_submit_note, readiness_submit_ready,
    pool_action_key, pool_action_note, pool_create_key, pool_create_note, pool_create_ready,
    pool_members, pool_row, replay_held, retryable, section_detail, session_action_key,
    session_action_note, session_reason_ready, session_row, tech_apply_key, tech_application_row,
    tech_draft, tech_draft_ready, tech_employee_row, tech_field_change_row, tech_field_draft,
    tech_field_draft_ready, tech_field_note, tech_field_preview_key, tech_field_rows,
    tech_field_sync_key, tech_id_list, tech_operation_row, tech_preview_key, tech_provision_note,
    tech_reason_ready, tech_retry_key, tech_retry_note, tech_workspace_rows, usage_detail,
    usage_group_row, usage_month_of, usage_note, usage_ready, usage_row, usage_selected,
    version_action_key,
    version_action_note, version_row, view,
    workspace_rows,
};

#[allow(non_snake_case)]
pub fn AdminRoot(
    port: Arc<dyn AdminPort>,
    holding_slug: String,
    detail_kind: Option<String>,
    detail_id: Option<String>,
) -> Element {
    let scope = format!(
        "{}\u{1f}{}\u{1f}{}",
        scope_key(&holding_slug, &port),
        detail_kind.as_deref().unwrap_or_default(),
        detail_id.as_deref().unwrap_or_default()
    );
    rsx! {
        div { key: "{scope}",
            {AdminEntry(port, holding_slug, detail_kind, detail_id)}
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        Access, AccessPoliciesScreen, ApprovalsScreen, ApprovalsTemplatesScreen, DirectoryWork,
        DirectoryWorkScreen, directory_work_apply_note, directory_work_manage_note,
        directory_work_read_note, directory_work_review_note, directory_work_rows,
    };

    #[test]
    fn root_directory_work_exports_gate_read_and_flags() {
        let _policies = AccessPoliciesScreen;
        let _approvals = ApprovalsScreen;
        let _templates = ApprovalsTemplatesScreen;
        let _work_screen = DirectoryWorkScreen;
        assert!(directory_work_read_note(&Access::none()).is_some());
        let denied = DirectoryWork {
            jobs: Vec::new(),
            can_apply: false,
            can_manage: false,
            can_review: false,
        };
        assert!(directory_work_apply_note(&denied).is_some());
        assert!(directory_work_manage_note(&denied).is_some());
        assert!(directory_work_review_note(&denied).is_some());
        assert!(directory_work_rows(&denied, None).is_empty());
        let allowed = DirectoryWork {
            can_apply: true,
            can_manage: true,
            can_review: true,
            ..denied
        };
        assert_eq!(directory_work_apply_note(&allowed), None);
        assert_eq!(directory_work_manage_note(&allowed), None);
        assert_eq!(directory_work_review_note(&allowed), None);
    }
}
