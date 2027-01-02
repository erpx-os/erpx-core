use crate::adapters::control_read_plan_execute::{
    ControlReadExecutePort, ControlReadExecuteRequest,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::post,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use crate::adapters::private_file_denial_postgres::SQL_PRIVATE_FILE_DENIAL_IMAGE;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::{collections::BTreeMap, sync::{Arc, LazyLock}};

pub const PC_REVOKED_SESSION: &str = "pc_revoked_session";
pub const PC_PLATFORM_ASSIGNMENTS: &str = "pc_platform_assignments";
pub const PC_PLATFORM_SELF_ASSIGNMENTS: &str = "pc_platform_self_assignments";
pub const PC_FINANCE_SETUP_CANDIDATES: &str = "pc_finance_setup_candidates";
pub const PC_FINANCE_SETUP_INDEPENDENT: &str = "pc_finance_setup_independent";
pub const PC_APPROVAL_OVERRIDE_AUTHORITY: &str = "pc_approval_override_authority";
const SQL_APPROVAL_OVERRIDE_AUTHORITY: &str = r#"EXISTS(SELECT 1 FROM assignments a WHERE a.id=? AND a.company_id=? AND a.user_id=? AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (iam_role_allows(a.role,a.company_id,'workflow.people_manager') AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=? OR a.scope_kind='department' AND a.scope_node_id=?) OR EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id WHERE s.company_id=a.company_id AND s.kind IN ('ceo','hr') AND iam_same_person(p.user_id,a.user_id,a.company_id) AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint)))"#;
pub const PC_APPROVAL_OVERRIDE_CURRENT: &str = "pc_approval_override_current";
const SQL_APPROVAL_OVERRIDE_CURRENT: &str = r#"EXISTS(SELECT 1 FROM assignments a WHERE a.id=? AND a.company_id=? AND a.user_id=? AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (iam_role_allows(a.role,a.company_id,'workflow.people_manager') AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=? OR a.scope_kind='department' AND a.scope_node_id=?) OR EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=a.company_id AND s.kind IN ('ceo','hr') AND iam_same_person(p.user_id,a.user_id,a.company_id) AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint)))"#;
pub const PC_APPROVAL_SCOPED_ROLE: &str = "pc_approval_scoped_role";
const SQL_APPROVAL_SCOPED_ROLE: &str = r#"EXISTS(SELECT 1 FROM assignments WHERE user_id=? AND company_id=? AND iam_role_allows(role,company_id,'workflow.'||?) AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>? AND
    (scope_kind='holding' OR (?='hr_admin' AND ((scope_kind='branch' AND scope_node_id=?) OR (scope_kind='department' AND scope_node_id=?)))) )"#;
pub const PC_APPROVAL_DECISION_ROLE: &str = "pc_approval_decision_role";
const SQL_APPROVAL_DECISION_ROLE: &str = r#"EXISTS(SELECT 1 FROM assignments WHERE id=? AND iam_role_allows(role,company_id,'workflow.'||?))"#;
pub const PC_PEOPLE_ACCESS_IDENTITIES: &str = "pc_people_access_identities";
pub const PC_PEOPLE_ACCESS_EXTERNAL_ORGS: &str = "pc_people_access_external_orgs";
pub const PC_PEOPLE_ACCESS_EXTERNAL_TEAMS: &str = "pc_people_access_external_teams";
pub const PC_PEOPLE_ACCESS_EXTERNAL_SUBJECTS: &str = "pc_people_access_external_subjects";
pub const PC_PEOPLE_ACCESS_ROLES: &str = "pc_people_access_roles";
pub const PC_PEOPLE_ACCESS_ASSIGNMENTS: &str = "pc_people_access_assignments";
pub const PC_PEOPLE_ACCESS_PARENT_ASSIGNMENT: &str = "pc_people_access_parent_assignment";
pub const PC_PEOPLE_ACCESS_MEMBERS: &str = "pc_people_access_members";
pub const PC_PEOPLE_ACCESS_INTERNAL_SUBJECTS: &str = "pc_people_access_internal_subjects";
pub const PC_PEOPLE_ACCESS_HIERARCHIES: &str = "pc_people_access_hierarchies";
pub const PC_LOCK_IAM_PERMISSIONS_SHARE: &str = "pc_lock_iam_permissions_share";
pub const PC_ACCESS_DIAGNOSIS_NODE: &str = "pc_access_diagnosis_node";
pub const PC_ACCESS_DIAGNOSIS_PARENT: &str = "pc_access_diagnosis_parent";
pub const PC_PROFILE_ACCOUNT_USER: &str = "pc_profile_account_user";
pub const PC_DIRECTORY_USER_NAME_EMAIL: &str = "pc_directory_user_name_email";
pub const PC_PROJECT_CURRENT_AUTHORITY: &str = "pc_project_current_authority";
pub const PC_PROJECT_CURRENT_WORK_AUTHORITY: &str = "pc_project_current_work_authority";
pub const PC_LEGAL_EVIDENCE_SAME_PERSON: &str = "pc_legal_evidence_same_person";
pub const PC_RECORDS_ASSIGNMENT_EXISTS: &str = "pc_records_assignment_exists";
pub const PC_AGENT_ASSIGNMENT_PROBE: &str = "pc_agent_assignment_probe";
pub const PC_PAYROLL_ACTIVE_GRANT: &str = "pc_payroll_active_grant";
pub const PC_INBOX_AUDIENCE_RECIPIENTS: &str = "pc_inbox_audience_recipients";
pub const PC_INBOX_ACTIVE_FANOUT: &str = "pc_inbox_active_fanout";
pub const PC_COLLAB_TEXT_MENTION_ACCOUNTS: &str = "pc_collab_text_mention_accounts";
pub const PC_MEMBER_DIRECTORY_MEMBER_IDS: &str = "pc_member_directory_member_ids";
pub const PC_CAPTURE_JOB_ASSIGNMENT_VERSION: &str = "pc_capture_job_assignment_version";
pub const PC_POS_HOLDING_ASSIGNMENT_ROLE: &str = "pc_pos_holding_assignment_role";
pub const PC_PRINCIPAL_SEARCH_PEOPLE: &str = "pc_principal_search_people";
pub const PC_RETIREMENT_DIRECTORY_EVIDENCE: &str = "pc_retirement_directory_evidence";
pub const PC_RETIREMENT_CLEARANCE_OWNERS: &str = "pc_retirement_clearance_owners";
pub const PC_PMS_SOURCE_RECIPIENTS: &str = "pc_pms_source_recipients";
pub const PC_LEGAL_PEOPLE_SOURCE: &str = "pc_legal_people_source";
pub const PC_LOCK_MIGRATION_PERSON: &str = "pc_lock_migration_person";
pub const PC_ATTACHMENT_WORKSPACE_LOCK: &str = "pc_attachment_workspace_lock";
pub const PC_ATTACHMENT_ASSIGNMENT_SHARE: &str = "pc_attachment_assignment_share";
pub const PC_EXECUTIVE_ACTIVE_GRANT: &str = "pc_executive_active_grant";
pub const PC_FINANCE_DUE_ASSIGNMENT: &str = "pc_finance_due_assignment";
pub const PC_PUSH_SESSION_GUARD: &str = "pc_push_session_guard";
pub const PC_ACCOUNT_DIRECTORY_GATE: &str = "pc_account_directory_gate";
pub const PC_PUSH_SESSION_EXISTS: &str = "pc_push_session_exists";
pub const PC_FINANCE_DELEGATED_ASSIGNMENT: &str = "pc_finance_delegated_assignment";
pub const PC_FINANCE_ATTACHMENT_REVIEW_VERSION: &str = "pc_finance_attachment_review_version";
pub const PC_FINANCE_ATTACHMENT_MIGRATION_VERSION: &str = "pc_finance_attachment_migration_version";
pub const PC_OPERATIONS_WORKSPACE_CANDIDATES: &str = "pc_operations_workspace_candidates";
pub const PC_PAYROLL_ADVANCE_ALERT_TARGET: &str = "pc_payroll_advance_alert_target";
pub const PC_PAYROLL_CORRECTION_ALERT_TARGET: &str = "pc_payroll_correction_alert_target";
pub const PC_EXECUTIVE_CURRENT_AUTHORITY: &str = "pc_executive_current_authority";
pub const PC_SSO_CENTRAL_BINDING: &str = "pc_sso_central_binding";
pub const PC_SSO_PARENT_SESSION: &str = "pc_sso_parent_session";
pub const PC_ATTACHMENT_REVIEW_IMAGE: &str = "pc_attachment_review_image";
pub const PC_ATTACHMENT_MIGRATION_IMAGE: &str = "pc_attachment_migration_image";
pub const PC_LEGACY_COMPANY_EXISTS: &str = "pc_legacy_company_exists";
pub const PC_LEGACY_ASSIGNMENTS_ROWS: &str = "pc_legacy_assignments_rows";
pub const PC_LEGACY_DIRECTORY_STALE: &str = "pc_legacy_directory_stale";
pub const PC_LEGACY_WITNESS_VALID: &str = "pc_legacy_witness_valid";
pub const PC_LEGACY_TRANSITION_DEADLINE: &str = "pc_legacy_transition_deadline";
pub const PC_STAFF_COMPANY_AUTHORITY: &str = "pc_staff_company_authority";
pub const PC_STAFF_PERSON_ASSIGNMENT_GUARD: &str = "pc_staff_person_assignment_guard";
pub const PC_STAFF_COMPANY_AUTHORITY_GUARD: &str = "pc_staff_company_authority_guard";
pub const PC_IAM_CURRENT_AUTHORITY_GUARD: &str = "pc_iam_current_authority_guard";
pub const PC_HR_APPOINTMENT_GUARD: &str = "pc_hr_appointment_guard";
pub const PC_OPERATIONS_EXCEPTIONS_GUARD: &str = "pc_operations_exceptions_guard";
pub const PC_OPERATIONS_REVIEW_AUTHORITY_GUARD: &str = "pc_operations_review_authority_guard";
pub const PC_ACTIVE_DECISION_ROLE_GUARD: &str = "pc_active_decision_role_guard";
pub const PC_LOCK_QUEUED_AUTHORITY_SHARE: &str = "pc_lock_queued_authority_share";
pub const PC_STAFF_REQUEST_ROUTE: &str = "pc_staff_request_route";
pub const PC_LEGACY_LOCK_TIMEOUT: &str = "pc_legacy_lock_timeout";
pub const PC_LEGACY_TABLE_LOCK: &str = "pc_legacy_table_lock";
pub const PC_WORKER_STARTUP_JOB_AUTHORITY: &str = "pc_worker_startup_job_authority";
pub const PC_EMPLOYEE_REQUEST_ACT_ON: &str = "pc_employee_request_act_on";
pub const PC_MY_ACCESS_ASSIGNMENTS: &str = "pc_my_access_assignments";
pub const PC_DIRECTORY_PERSON_ASSIGNMENTS: &str = "pc_directory_person_assignments";
pub const PC_EXEC_RECIPIENT_PREVIEW_ASSIGNMENTS: &str = "pc_exec_recipient_preview_assignments";
pub const PC_EXEC_RECIPIENT_ACTIVE_CONTEXTS: &str = "pc_exec_recipient_active_contexts";
pub const PC_EXEC_RECIPIENT_CONTEXT: &str = "pc_exec_recipient_context";
pub const PC_MANAGE_ERPX_GRANTS: &str = "pc_manage_erpx_grants";
pub const PC_IAM_SERVICE_NODES: &str = "pc_iam_service_nodes";
pub const PC_IAM_MAPPINGS_ALL: &str = "pc_iam_mappings_all";
pub const PC_IAM_MAPPINGS_SCOPED: &str = "pc_iam_mappings_scoped";
pub const PC_IAM_REVIEWS_SCOPED: &str = "pc_iam_reviews_scoped";
pub const PC_IAM_REVIEWS_PLATFORM: &str = "pc_iam_reviews_platform";
pub const PC_WORKFLOW_ROLE_POOLS: &str = "pc_workflow_role_pools";
pub const PC_WORKFLOW_ROLE_USERS: &str = "pc_workflow_role_users";
pub const PC_EMPLOYEE_REQUEST_LIST: &str = "pc_employee_request_list";
pub const PC_IAM_AUTHORITY_PLATFORM: &str = "pc_iam_authority_platform";
pub const PC_IAM_AUTHORITY_COMPANY: &str = "pc_iam_authority_company";
pub const PC_IAM_ASSIGNMENTS_PLATFORM: &str = "pc_iam_assignments_platform";
pub const PC_IAM_ASSIGNMENTS_COMPANY: &str = "pc_iam_assignments_company";
pub const PC_IAM_ASSIGNMENTS_SCOPED: &str = "pc_iam_assignments_scoped";
pub const PC_STAFF_ACTIVE_PERSON: &str = "pc_staff_active_person";
pub const PC_ACCOUNT_AUTHORITY_SNAPSHOT: &str = "pc_account_authority_snapshot";
pub const PC_EXEC_ACTIVE_EVIDENCE_HOLDING: &str = "pc_exec_active_holding";
pub const PC_EXEC_ACTIVE_EVIDENCE_BRANCH: &str = "pc_exec_active_branch";
pub const PC_EXEC_ACTIVE_EVIDENCE_DEPARTMENT: &str = "pc_exec_active_department";
pub const PC_EXEC_PENDING_EVIDENCE_HOLDING: &str = "pc_exec_pending_holding";
pub const PC_EXEC_PENDING_EVIDENCE_BRANCH: &str = "pc_exec_pending_branch";
pub const PC_EXEC_PENDING_EVIDENCE_DEPARTMENT: &str = "pc_exec_pending_department";
pub const PC_PAYROLL_CANCELLATION_GRANT: &str = "pc_payroll_cancellation_grant";
pub const PC_PAYROLL_RECOVERY_GRANT: &str = "pc_payroll_recovery_grant";
pub const PC_PAYROLL_RECOVERY_GRANT_GUARD: &str = "pc_payroll_recovery_grant_guard";
pub const PC_PAYROLL_CANCELLATION_GRANT_GUARD: &str = "pc_payroll_cancellation_grant_guard";
pub const PC_EXEC_REPORT_TARGET_GUARD: &str = "pc_exec_report_target_guard";
pub const PC_WORKFLOW_CONTEXT_GUARD: &str = "pc_workflow_context_guard";
pub const PC_WORKFLOW_ASSIGNMENT_VERSION_GUARD: &str = "pc_workflow_assignment_version_guard";
pub const PC_WORKFLOW_ASSIGNMENT_GUARD: &str = "pc_workflow_assignment_guard";
pub const PC_CALENDAR_ACTIVE_RECIPIENTS: &str = "pc_calendar_active_recipients";
pub const PC_SYSTEM_EVIDENCE_LOCK_IAM_REVIEW: &str = "pc_system_evidence_lock_iam_review";
pub const PC_SYSTEM_EVIDENCE_LOCK_IAM_MIGRATION: &str = "pc_system_evidence_lock_iam_migration";
pub const PC_SYSTEM_EVIDENCE_LOCK_PEOPLE_PROVISION_OPERATION: &str = "pc_system_evidence_lock_people_provision_operation";
pub const PC_SYSTEM_EVIDENCE_UPDATE_IAM_REVIEW: &str = "pc_system_evidence_update_iam_review";
pub const PC_SYSTEM_EVIDENCE_UPDATE_IAM_MIGRATION: &str = "pc_system_evidence_update_iam_migration";
pub const PC_SYSTEM_EVIDENCE_UPDATE_PEOPLE_PROVISION_OPERATION: &str = "pc_system_evidence_update_people_provision_operation";
pub const PC_EXEC_ACTIVE_EVIDENCE_SEARCH: &str = "pc_exec_active_evidence_search";
pub const PC_EXEC_PENDING_EVIDENCE_SEARCH: &str = "pc_exec_pending_evidence_search";
pub const PC_BRANCH_COVERS_REVIEW: &str = "pc_branch_covers_review";
pub const PC_UM_ATTACHMENT_COMPANIES: &str = "pc_um_attachment_companies";
pub const PC_WORKER_STARTUP_SUBJECT_OPTIONS: &str = "pc_worker_startup_subject_options";
pub const PC_FINANCE_ATTACHMENT_REVIEW_GUARD: &str = "pc_finance_attachment_review_guard";
pub const PC_FINANCE_ATTACHMENT_MIGRATION_GUARD: &str = "pc_finance_attachment_migration_guard";
pub const PC_PEOPLE_DIRECTORY_MEMBER_LINK_GUARD: &str = "pc_people_directory_member_link_guard";
pub const PC_GRANT_SCOPE_NODE: &str = "pc_grant_scope_node";
pub const PC_ADMIN_WORKSPACE_ACTOR_SCOPE: &str = "pc_admin_workspace_actor_scope";
pub const PC_ADMIN_WORKSPACE_ACTOR_SCOPE_HR: &str = "pc_admin_workspace_actor_scope_hr";
pub const PC_BETA_TEAM_INVITATION_ACTIVE: &str = "pc_beta_team_invitation_active";
pub const PC_KNOWN_DIRECTORY_GROUP: &str = "pc_known_directory_group";
pub const PC_QUEUED_PERMISSION_AUTHORITY: &str = "pc_queued_permission_authority";
pub const PC_QUEUED_ACCOUNT_AUTHORITY: &str = "pc_queued_account_authority";
pub const PC_QUEUED_ACCOUNT_AUTHORITY_CONTEXT: &str = "pc_queued_account_authority_context";
pub const PC_QUEUED_ACCOUNT_HR: &str = "pc_queued_account_hr";
pub const PC_QUEUED_ACCOUNT_CONTEXT_HR: &str = "pc_queued_account_context_hr";
pub const PC_ATTACHMENT_REVIEW_VERSION_STEP: &str = "pc_attachment_review_version_step";
pub const PC_ATTACHMENT_MIGRATION_VERSION_STEP: &str = "pc_attachment_migration_version_step";
pub const PC_PMS_ASSIGNEE_SCOPE: &str = "pc_pms_assignee_scope";
pub const PC_MESSAGING_PEOPLE: &str = "pc_messaging_people";
pub const PC_MESSAGING_PEOPLE_TEAM: &str = "pc_messaging_people_team";
pub const PC_DIRECTORY_USER_EMAIL: &str = "pc_directory_user_email";
pub const PC_DIRECTORY_USER_ID_NAME_EMAIL: &str = "pc_directory_user_id_name_email";
pub const PC_USER_IDS_NAME_EMAIL_JSON: &str = "pc_user_ids_name_email_json";
pub const PC_PMS_COMMAND_RECIPIENTS: &str = "pc_pms_command_recipients";
pub const PC_WORKER_STARTUP_SUBJECTS: &str = "pc_worker_startup_subjects";
pub const PC_ATTACHMENT_READ_LOCKS: &str = "pc_attachment_read_locks";
pub const PC_LEGAL_AI_ASSIGNMENT: &str = "pc_legal_ai_assignment";
pub const PC_LEGAL_AI_CONTEXT: &str = "pc_legal_ai_context";
pub const PC_LEGAL_AI_LEASE: &str = "pc_legal_ai_lease";
pub const PC_LEGAL_AI_AFTER_GENERATION: &str = "pc_legal_ai_after_generation";
pub const PC_CALENDAR_COMMAND_AUTHORITY: &str = "pc_calendar_command_authority";
pub const PC_CALENDAR_SAME_PERSON: &str = "pc_calendar_same_person";
pub const PC_ELIGIBLE_ROLE_USERS: &str = "pc_eligible_role_users";
pub const PC_PROVIDER_CONTEXT: &str = "pc_provider_context";
pub const PC_WORKSPACE_PREFERENCE: &str = "pc_workspace_preference";
pub const PC_CONTEXT_RECEIPT: &str = "pc_context_receipt";
pub const PC_CONNECTION_ROUTE: &str = "pc_connection_route";
pub const PC_MFA_ENABLED: &str = "pc_mfa_enabled";
pub const PC_INVITATION_WAITING: &str = "pc_invitation_waiting";
pub const PC_DELIVERABLE_INVITATION: &str = "pc_deliverable_invitation";
pub const PC_FRESH_MFA: &str = "pc_fresh_mfa";
pub const PC_PREF_BINDING_PROBE: &str = "pc_pref_binding_probe";
pub const PC_PREF_SESSION_SHARE: &str = "pc_pref_session_share";
pub const PC_PREF_SESSION_IMAGE: &str = "pc_pref_session_image";
pub const PC_PREF_BINDING_SHARE: &str = "pc_pref_binding_share";
pub const PC_PREF_PARENT_BINDING_SHARE: &str = "pc_pref_parent_binding_share";
pub const PC_WORKFLOW_ACTIVE_CONTEXT: &str = "pc_workflow_active_context";
pub const PC_QUEUED_ASSIGNMENT_VERSION: &str = "pc_queued_assignment_version";
pub const PC_DIAGNOSIS_PLATFORM_ASSIGNMENTS: &str = "pc_diagnosis_platform_assignments";
pub const PC_DIAGNOSIS_MEMBER_PROBE: &str = "pc_diagnosis_member_probe";
pub const PC_DIAGNOSIS_ASSIGNMENTS: &str = "pc_diagnosis_assignments";
pub const PC_WORKER_STARTUP_MEMBERS: &str = "pc_worker_startup_members";
pub const PC_WORKER_STARTUP_LINKAGE: &str = "pc_worker_startup_linkage";
pub const PC_WORKER_STARTUP_RETAINED: &str = "pc_worker_startup_retained";
pub const PC_WORKER_STARTUP_EVIDENCE: &str = "pc_worker_startup_evidence";
pub const PC_ASSIGNMENT_WORKFLOW_APPROVER: &str = "pc_assignment_workflow_approver";
pub const PC_ASSIGNMENT_LIFECYCLE_CLEARANCE: &str = "pc_assignment_lifecycle_clearance";
pub const PC_PAYROLL_MAPPING_REVIEW: &str = "pc_payroll_mapping_review";
pub const PC_PAYROLL_RUN_REVIEW: &str = "pc_payroll_run_review";
pub const PC_PAYROLL_BATCH_REVIEW: &str = "pc_payroll_batch_review";
pub const PC_UM_GROUP_TECHNOLOGY: &str = "pc_um_group_technology";
pub const PC_UM_GROUP_LIFECYCLE: &str = "pc_um_group_lifecycle";
pub const PC_PROTECTED_PERSON_OWNER: &str = "pc_protected_person_owner";
pub const PC_PROTECTED_PERSON_GUARD: &str = "pc_protected_person_guard";
pub const PC_POS_ASSIGNMENT_LOCK: &str = "pc_pos_assignment_lock";
pub const PC_PMS_HOSPITALITY_ROLES: &str = "pc_pms_hospitality_roles";
pub const PC_MIGRATION_BATCH_LOCK: &str = "pc_migration_batch_lock";
pub const PC_FRESH_REVIEWED_CONNECTION: &str = "pc_fresh_reviewed_connection";
pub const PC_RECOVERY_ADMINISTRATORS: &str = "pc_recovery_administrators";
pub const PC_PLATFORM_IDENTITY_PROBE: &str = "pc_platform_identity_probe";
pub const PC_LIFECYCLE_PREVIEW_ASSIGNMENTS: &str = "pc_lifecycle_preview_assignments";
pub const PC_LIFECYCLE_WORK_REVIEWS: &str = "pc_lifecycle_work_reviews";
pub const PC_LIFECYCLE_ROLE_REVISION: &str = "pc_lifecycle_role_revision";
pub const PC_LIFECYCLE_CONNECTION_PROBE: &str = "pc_lifecycle_connection_probe";
pub const PC_TECHNOLOGY_CONNECTION_INVENTORY: &str = "pc_technology_connection_inventory";
pub const PC_TECHNOLOGY_DIRECTORY_MEMBERS: &str = "pc_technology_directory_members";
pub const PC_TECHNOLOGY_OPERATOR_AUTHORITY: &str = "pc_technology_operator_authority";
pub const PC_COMMERCIAL_SESSION_BINDING: &str = "pc_commercial_session_binding";
pub const PC_COMMERCIAL_PROVIDER_SELECTION: &str = "pc_commercial_provider_selection";
pub const PC_INDEPENDENT_REVIEW_LOCK: &str = "pc_independent_review_lock";
pub const PC_ROLE_POLICY_LOCK: &str = "pc_role_policy_lock";
pub const PC_ASSIGNMENT_ACTIVE_PROBE: &str = "pc_assignment_active_probe";
pub const PC_DIRECTORY_STATE_LOCK: &str = "pc_directory_state_lock";
pub const PC_DIRECTORY_STATE: &str = "pc_directory_state";
pub const PC_MIGRATION_UNLINKED_IDENTITY: &str = "pc_migration_unlinked_identity";
pub const PC_TECHNOLOGY_PARENT_EXPIRY: &str = "pc_technology_parent_expiry";
pub const PC_TECHNOLOGY_MEMBERSHIP_SOURCES: &str = "pc_technology_membership_sources";
pub const PC_TECHNOLOGY_DIRECTORY_CHILDREN: &str = "pc_technology_directory_children";
pub const PC_COMMERCIAL_CURRENT_AUTHORITY: &str = "pc_commercial_current_authority";
pub const PC_TRANSACTION_DIRECTORY_IDENTITY: &str = "pc_transaction_directory_identity";
pub const PC_TRANSACTION_RECEIPT: &str = "pc_transaction_receipt";
pub const PC_TRANSACTION_RECEIPT_RECORD: &str = "pc_transaction_receipt_record";
pub const PC_IAM_MIGRATIONS_PAGE: &str = "pc_iam_migrations_page";
pub const PC_IAM_RECENT_AUDIT: &str = "pc_iam_recent_audit";
pub const PC_LIFECYCLE_GPO_ACCOUNTS: &str = "pc_lifecycle_gpo_accounts";
pub const PC_DIRECTORY_PREVIEW_CONNECTION: &str = "pc_directory_preview_connection";
pub const PC_DIRECTORY_PREVIEW_LIFECYCLE: &str = "pc_directory_preview_lifecycle";
pub const PC_DIRECTORY_PREVIEW_VERIFIED_ACCOUNT: &str = "pc_directory_preview_verified_account";
pub const PC_DIRECTORY_PREVIEW_RELATED_CONNECTIONS: &str = "pc_directory_preview_related_connections";
pub const PC_DIRECTORY_PREVIEW_PROTECTED_ACCOUNT: &str = "pc_directory_preview_protected_account";
pub const PC_DIRECTORY_PREVIEW_COMPANIES: &str = "pc_directory_preview_companies";
pub const PC_SRC_ASSIGNMENTS: &str = "pc_src_assignments";
pub const PC_SRC_IAM_MEMBERS: &str = "pc_src_iam_members";
pub const PC_SRC_GPO_RULES: &str = "pc_src_gpo_rules";
pub const PC_SRC_IAM_IDENTITIES: &str = "pc_src_iam_identities";
pub const PC_SRC_PD_OPERATIONS: &str = "pc_src_pd_operations";
pub const PC_SRC_GPO_CLAIMS: &str = "pc_src_gpo_claims";
pub const PC_SRC_PD_MEMBERSHIPS: &str = "pc_src_pd_memberships";
pub const PC_SRC_POSITION_POLICIES: &str = "pc_src_position_policies";
pub const PC_SRC_IAM_ROLES: &str = "pc_src_iam_roles";
pub const PC_SRC_IAM_ROLE_REVISIONS: &str = "pc_src_iam_role_revisions";
pub const PC_SRC_POSITION_JOBS: &str = "pc_src_position_jobs";
pub const PC_SRC_IAM_REVIEWS: &str = "pc_src_iam_reviews";
pub const PC_GUARD_ASSIGNMENT_READ_HEAD: &str = "pc_guard_assignment_read_head";
pub const PC_GUARD_ACTOR_SCOPE_BASE: &str = "pc_guard_actor_scope_base";
pub const PC_GUARD_ACTOR_SCOPE_AUTHORITY: &str = "pc_guard_actor_scope_authority";
pub const PC_GUARD_MESSAGING_ACTIVE_ACCOUNT_HEAD: &str = "pc_guard_messaging_active_account_head";
pub const PC_GUARD_SOCIAL_ASSIGNMENT_HEAD: &str = "pc_guard_social_assignment_head";
pub const PC_GUARD_PMS_SOURCE_READABLE_HEAD: &str = "pc_guard_pms_source_readable_head";
pub const PC_GUARD_ORG_CHANNEL_ASSIGNMENT: &str = "pc_guard_org_channel_assignment";
pub const PC_GUARD_REVOKED_SESSION_PROBE: &str = "pc_guard_revoked_session_probe";
pub const PC_GUARD_REVOKED_SESSION_PROBE_HEAD: &str = "pc_guard_revoked_session_probe_head";
pub const PC_TAIL_R34_MEMBER_VERSION_CAST: &str = "pc_tail_r34_member_version_cast";
pub const PC_TAIL_R34_MEMBER_VERSION_PLAIN: &str = "pc_tail_r34_member_version_plain";
pub const PC_TAIL_R34_MEMBER_VERSION_GRANT: &str = "pc_tail_r34_member_version_grant";
pub const PC_TAIL_R34_MEMBER_VERSION_REPORT: &str = "pc_tail_r34_member_version_report";
pub const PC_TAIL_R34_MEMBER_VERSION_INTERP_HEAD: &str = "pc_tail_r34_member_version_interp_head";
pub const PC_TAIL_R35_HR_SEAT_HEAD: &str = "pc_tail_r35_hr_seat_head";
pub const PC_TAIL_R36_REVOKED_SESSION_HEAD: &str = "pc_tail_r36_revoked_session_head";
pub const PC_QUEUED_SOCIAL_ASSIGNMENT_EXISTS: &str = "pc_queued_social_assignment_exists";
pub const PC_QUEUED_SOCIAL_ACTIVE_CONTEXT_EXISTS: &str =
    "pc_queued_social_active_context_exists";
pub const PC_SAME_PERSON_QUERY: &str = "pc_same_person_query";
pub const PC_MEMBER_FOR_SHARE: &str = "pc_member_for_share";
pub const PC_ASSIGNMENT_ACTIVE_QUERY: &str = "pc_assignment_active_query";
pub const PC_ROLE_ALLOWS_ALLOWED: &str = "pc_role_allows_allowed";
pub const PC_ROLE_ALLOWS_OK: &str = "pc_role_allows_ok";
pub const PC_EMERGENCY_MEMBER_PAIR: &str = "pc_emergency_member_pair";
pub const PC_ROLE_LOCK: &str = "pc_role_lock";
pub const PC_USER_ID_ATTRIBUTE: &str = "pc_user_id_attribute";
pub const PC_REVOKED_SESSION_QUERY: &str = "pc_revoked_session_query";
pub const PC_WORK_CONTEXT_LOCK: &str = "pc_work_context_lock";
pub const PC_ACTIVE_IAM_ROLE_REVISION: &str = "pc_active_iam_role_revision";
pub const PC_TECHNOLOGY_ADVISORY_LOCK: &str = "pc_technology_advisory_lock";
pub const PC_CONNECTION_LOOKUP: &str = "pc_connection_lookup";
pub const PC_LIFECYCLE_GROUP_PROBE: &str = "pc_lifecycle_group_probe";
pub const PC_LIFECYCLE_REVIEW_CASE_PROBE: &str = "pc_lifecycle_review_case_probe";
pub const PC_LIFECYCLE_WORKER_AUTHORITY: &str = "pc_lifecycle_worker_authority";
pub const PC_RETIREMENT_CLEARANCE_OWNER: &str = "pc_retirement_clearance_owner";
pub const PC_MIGRATION_MFA_PROBE: &str = "pc_migration_mfa_probe";
pub const PC_PROTECTED_MIGRATION_IDENTITY: &str = "pc_protected_migration_identity";
pub const PC_MIGRATION_IDENTITY_LOCK: &str = "pc_migration_identity_lock";
pub const PC_MFA_ENABLED_PROBE: &str = "pc_mfa_enabled_probe";
pub const PC_SESSION_EXISTS: &str = "pc_session_exists";
pub const PC_POLICY_GRANT_REVIEW_PROBE: &str = "pc_policy_grant_review_probe";
pub const PC_PENDING_INVITATION_PROBE: &str = "pc_pending_invitation_probe";
pub const PC_SESSION_IDS_BY_USER: &str = "pc_session_ids_by_user";
pub const PC_SUSPENDED_MEMBER_PROBE: &str = "pc_suspended_member_probe";
pub const PC_MEMBER_LOCK: &str = "pc_member_lock";
pub const PC_GRANT_PARENT_GRANTABLE: &str = "pc_grant_parent_grantable";
pub const PC_GRANT_TARGET_MEMBER: &str = "pc_grant_target_member";
pub const PC_PUBLISHED_ROLE_GRANT: &str = "pc_published_role_grant";
pub const PC_GRANT_MODULE_PERMISSIONS: &str = "pc_grant_module_permissions";
pub const PC_LIFECYCLE_DIRECTORY_GUARD: &str = "pc_lifecycle_directory_guard";
pub const PC_BEGIN_SERIALIZABLE: &str = "pc_begin_serializable";
pub const PC_BEGIN_REPEATABLE_READ_ONLY: &str = "pc_begin_repeatable_read_only";
pub const PC_COMMIT: &str = "pc_commit";
pub const PC_ROLLBACK: &str = "pc_rollback";
pub const PC_ASSIGNMENT_LOCK_COMPANY: &str = "pc_assignment_lock_company";
pub const PC_ASSIGNMENT_LOCK_PLATFORM: &str = "pc_assignment_lock_platform";
pub const PC_RECOVERY_ADMIN_COMPANY: &str = "pc_recovery_admin_company";
pub const PC_RECOVERY_ADMIN_PLATFORM: &str = "pc_recovery_admin_platform";
pub const PC_ADMIN_LOCK_COMPANY: &str = "pc_admin_lock_company";
pub const PC_ADMIN_LOCK_PLATFORM: &str = "pc_admin_lock_platform";
pub const PC_REVOKE_ASSIGNMENT_COMPANY: &str = "pc_revoke_assignment_company";
pub const PC_REVOKE_ASSIGNMENT_PLATFORM: &str = "pc_revoke_assignment_platform";
pub const PC_PROPOSER_AUTHORITY_COMPANY: &str = "pc_proposer_authority_company";
pub const PC_PROPOSER_AUTHORITY_PLATFORM: &str = "pc_proposer_authority_platform";
pub const PC_REVIEWER_AFFECTED_COMPANY: &str = "pc_reviewer_affected_company";
pub const PC_REVIEWER_AFFECTED_PLATFORM: &str = "pc_reviewer_affected_platform";
pub const PC_INVALIDATE_ROLE_COMPANY: &str = "pc_invalidate_role_company";
pub const PC_INVALIDATE_ROLE_PLATFORM: &str = "pc_invalidate_role_platform";
pub const PC_TRANSACTION_ASSIGNMENT_COMPANY: &str = "pc_transaction_assignment_company";
pub const PC_TRANSACTION_ASSIGNMENT_PLATFORM: &str = "pc_transaction_assignment_platform";
pub const PC_RECOVERY_AUTHORITY_COMPANY: &str = "pc_recovery_authority_company";
pub const PC_RECOVERY_AUTHORITY_PLATFORM: &str = "pc_recovery_authority_platform";
pub const PC_RECOVERY_OWNER_COMPANY: &str = "pc_recovery_owner_company";
pub const PC_RECOVERY_OWNER_PLATFORM: &str = "pc_recovery_owner_platform";
pub const PC_GRANT_PARENT_LOCK_COMPANY: &str = "pc_grant_parent_lock_company";
pub const PC_GRANT_PARENT_LOCK_PLATFORM: &str = "pc_grant_parent_lock_platform";
pub const PC_GRANT_REVIEWER_EXPIRY_COMPANY: &str = "pc_grant_reviewer_expiry_company";
pub const PC_GRANT_REVIEWER_EXPIRY_PLATFORM: &str = "pc_grant_reviewer_expiry_platform";
pub const PC_API_USER_ASSIGNMENT_COMPANY: &str = "pc_api_user_assignment_company";
pub const PC_API_USER_ASSIGNMENT_PLATFORM: &str = "pc_api_user_assignment_platform";
pub const PC_API_USER_GRANT_LOCKS_COMPANY: &str = "pc_api_user_grant_locks_company";
pub const PC_API_USER_GRANT_LOCKS_PLATFORM: &str = "pc_api_user_grant_locks_platform";
pub const PC_DIRECTORY_REVOKE_COMPANY: &str = "pc_directory_revoke_company";
pub const PC_DIRECTORY_REVOKE_PLATFORM: &str = "pc_directory_revoke_platform";
pub const PC_IAM_AUDIT_FEED: &str = "pc_iam_audit_feed";
pub const PC_REVIEW_CAMPAIGN_PAGE: &str = "pc_review_campaign_page";
pub const PC_DIRECTORY_IDENTITY_LINKS: &str = "pc_directory_identity_links";
pub const PC_DIRECTORY_AFFECTED_POSITIONS: &str = "pc_directory_affected_positions";
pub const PC_DIRECTORY_COMPANY_NAMES: &str = "pc_directory_company_names";
pub const PC_DIRECTORY_AFFECTED_PEOPLE: &str = "pc_directory_affected_people";
pub const PC_DIRECTORY_MEMBERSHIP_CLAIMS: &str = "pc_directory_membership_claims";
pub const PC_USER_ID_NAME_EMAIL_JSON: &str = "pc_user_id_name_email_json";
pub const PC_USER_ID_NAME_JSON: &str = "pc_user_id_name_json";
pub const PC_PRINCIPAL_DISPLAY_IDS: &str = "pc_principal_display_ids";
pub const PC_USER_ID_NAME_EMAIL_NAMES: &str = "pc_user_id_name_email_names";
pub const PC_ACTIVE_RECIPIENTS_JSON: &str = "pc_active_recipients_json";
pub const PC_EXEC_ACTIVE_CONTEXT_ASSIGNMENTS_JSON: &str = "pc_exec_active_context_assignments_json";
pub const PC_CAMPAIGN_ITEMS_JSON: &str = "pc_campaign_items_json";
pub const PC_COMMERCIAL_SEAT_ACCOUNTS_JSON: &str = "pc_commercial_seat_accounts_json";
pub const PC_SESSION_IDS_LOCK_JSON: &str = "pc_session_ids_lock_json";
pub const PC_IAM_ROLES_JSON: &str = "pc_iam_roles_json";
pub const PC_BETA_REVIEWED_ROLE_GUARD: &str = "pc_beta_reviewed_role_guard";
pub const PC_SESSION_LOCAL_SHARE: &str = "pc_session_local_share";
pub const PC_PLATFORM_ASSIGNMENT_SHARE: &str = "pc_platform_assignment_share";
pub const PC_WORKFLOW_ACTIVE_CONTEXT_LOCK: &str = "pc_workflow_active_context_lock";
pub const PC_ASSIGNMENT_SHARE: &str = "pc_assignment_share";
pub const PC_WORKFLOW_ACTIVE_GRANT: &str = "pc_workflow_active_grant";
pub const PC_DIRECTORY_REFRESH_MEMBER: &str = "pc_directory_refresh_member";
pub const PC_PAYROLL_CANCELLATION_LOCK: &str = "pc_payroll_cancellation_lock";
pub const PC_PRIVATE_START_SESSION_EMAIL: &str = "pc_private_start_session_email";
pub const PC_PRIVATE_FILE_DENIAL_IMAGE: &str = "pc_private_file_denial_image";
/// Caller-unit rendering of the denial witness image: the runtime converts
/// `?` markers to PostgreSQL placeholders before execution.
static SQL_PRIVATE_FILE_DENIAL_IMAGE_PLAN: LazyLock<String> = LazyLock::new(|| {
    let mut sql = SQL_PRIVATE_FILE_DENIAL_IMAGE.to_owned();
    for index in 1..=5 {
        sql = sql.replace(&format!("${index}"), "?");
    }
    sql
});
pub const PC_DEVICE_ACTIVE_SESSION: &str = "pc_device_active_session";
pub const PC_IAM_AUTH_DIRECTORY_IDENTITY: &str = "pc_iam_auth_directory_identity";
pub const PC_BEGIN_READ_COMMITTED: &str = "pc_begin_read_committed";
pub const PC_SET_LOCK_TIMEOUT: &str = "pc_set_lock_timeout";
pub const PC_LOCK_SESSION_EXCLUSIVE: &str = "pc_lock_session_exclusive";
pub const PC_SAVEPOINT_PROVIDER_CONTEXT: &str = "pc_savepoint_provider_context";
pub const PC_LOCK_PROVIDER_CONTEXTS: &str = "pc_lock_provider_contexts";
pub const PC_RELEASE_SAVEPOINT_PROVIDER_CONTEXT: &str = "pc_release_savepoint_provider_context";
pub const PC_ROLLBACK_TO_SAVEPOINT_PROVIDER_CONTEXT: &str = "pc_rollback_to_savepoint_provider_context";
pub const PC_LOCK_PLATFORM_COMMERCIAL_SHARE: &str = "pc_lock_platform_commercial_share";
pub const PC_LOCK_SSO_BINDINGS_SHARE: &str = "pc_lock_sso_bindings_share";
pub const PC_PLATFORM_CONTEXT_ASSIGNMENTS: &str = "pc_platform_context_assignments";
pub const PC_INSPECTOR_MEMBER_PERSON: &str = "pc_inspector_member_person";
pub const PC_INSPECTOR_MEMBER_ALIASES: &str = "pc_inspector_member_aliases";
pub const PC_BETA_ACCEPTED_ASSIGNMENT: &str = "pc_beta_accepted_assignment";
pub const PC_BETA_REVIEWED_INVITATION: &str = "pc_beta_reviewed_invitation";
pub const PC_BETA_INVITER_GUARD: &str = "pc_beta_inviter_guard";
pub const PC_BETA_REVIEWED_PARENT_GUARD: &str = "pc_beta_reviewed_parent_guard";
pub const PC_SAME_PERSON_PROBE: &str = "pc_same_person_probe";
pub const PC_ASSIGNMENT_VERSION_BY_COMPANY_USER: &str = "pc_assignment_version_by_company_user";
pub const PC_EXECUTIVE_CONNECTION_SELECTED_GRANT: &str = "pc_executive_connection_selected_grant";
pub const PC_USER_EXTENDED_NAME_EMAIL: &str = "pc_user_extended_name_email";
pub const PC_ROLE_ALLOWS_QUERY: &str = "pc_role_allows_query";
pub const PC_IAM_PUBLISHED_ROLE: &str = "pc_iam_published_role";
pub const PC_DIRECTORY_MAPPING_PREVIEW: &str = "pc_directory_mapping_preview";
pub const PC_PLATFORM_REVOKED_SESSION: &str = "pc_platform_revoked_session";
pub const PC_EXEC_ACTIVE_METRIC_DEFAULT_HOLDING: &str = "pc_exec_active_metric_default_holding";
pub const PC_EXEC_ACTIVE_METRIC_DEFAULT_BRANCH: &str = "pc_exec_active_metric_default_branch";
pub const PC_EXEC_ACTIVE_METRIC_DEFAULT_DEPARTMENT: &str = "pc_exec_active_metric_default_department";
pub const PC_EXEC_ACTIVE_METRIC_STATUS_HOLDING: &str = "pc_exec_active_metric_status_holding";
pub const PC_EXEC_ACTIVE_METRIC_STATUS_BRANCH: &str = "pc_exec_active_metric_status_branch";
pub const PC_EXEC_ACTIVE_METRIC_STATUS_DEPARTMENT: &str = "pc_exec_active_metric_status_department";
pub const PC_EXEC_ACTIVE_METRIC_BRANCH_HOLDING: &str = "pc_exec_active_metric_branch_holding";
pub const PC_EXEC_ACTIVE_METRIC_BRANCH_BRANCH: &str = "pc_exec_active_metric_branch_branch";
pub const PC_EXEC_ACTIVE_METRIC_BRANCH_DEPARTMENT: &str = "pc_exec_active_metric_branch_department";
pub const PC_EXEC_ACTIVE_METRIC_DEPARTMENT_HOLDING: &str = "pc_exec_active_metric_department_holding";
pub const PC_EXEC_ACTIVE_METRIC_DEPARTMENT_BRANCH: &str = "pc_exec_active_metric_department_branch";
pub const PC_EXEC_ACTIVE_METRIC_DEPARTMENT_DEPARTMENT: &str = "pc_exec_active_metric_department_department";
pub const PC_EXEC_PENDING_METRIC_DEFAULT_HOLDING: &str = "pc_exec_pending_metric_default_holding";
pub const PC_EXEC_PENDING_METRIC_DEFAULT_BRANCH: &str = "pc_exec_pending_metric_default_branch";
pub const PC_EXEC_PENDING_METRIC_DEFAULT_DEPARTMENT: &str = "pc_exec_pending_metric_default_department";
pub const PC_EXEC_PENDING_METRIC_STATUS_HOLDING: &str = "pc_exec_pending_metric_status_holding";
pub const PC_EXEC_PENDING_METRIC_STATUS_BRANCH: &str = "pc_exec_pending_metric_status_branch";
pub const PC_EXEC_PENDING_METRIC_STATUS_DEPARTMENT: &str = "pc_exec_pending_metric_status_department";
pub const PC_EXEC_PENDING_METRIC_BRANCH_HOLDING: &str = "pc_exec_pending_metric_branch_holding";
pub const PC_EXEC_PENDING_METRIC_BRANCH_BRANCH: &str = "pc_exec_pending_metric_branch_branch";
pub const PC_EXEC_PENDING_METRIC_BRANCH_DEPARTMENT: &str = "pc_exec_pending_metric_branch_department";
pub const PC_EXEC_PENDING_METRIC_DEPARTMENT_HOLDING: &str = "pc_exec_pending_metric_department_holding";
pub const PC_EXEC_PENDING_METRIC_DEPARTMENT_BRANCH: &str = "pc_exec_pending_metric_department_branch";
pub const PC_EXEC_PENDING_METRIC_DEPARTMENT_DEPARTMENT: &str = "pc_exec_pending_metric_department_department";

/// Byte-identical successors of the TypeScript statements pinned in the
/// identity_access read-tail oracles. `?` markers are preserved for the
/// caller's `SqlDatabase.prepare`.
pub const SQL_REVOKED_SESSION: &str =
    "SELECT 1 FROM iam_revoked_sessions revocation WHERE revocation.company_id='platform' AND revocation.user_id=? AND revocation.session_id IN(?,(SELECT parent_session_id FROM sso_session_bindings WHERE session_id=?))";
pub const SQL_PLATFORM_ASSIGNMENTS: &str =
    "SELECT assignment.id,assignment.role,assignment.version FROM platform_assignments assignment WHERE assignment.user_id=? AND iam_assignment_active(assignment.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(assignment.user_id,'platform',floor(extract(epoch FROM clock_timestamp())*1000)::bigint) ORDER BY assignment.valid_until,assignment.id";
pub const SQL_PLATFORM_SELF_ASSIGNMENTS: &str =
    "SELECT *,iam_assignment_active(id,?) active FROM platform_assignments WHERE user_id=?";
pub const SQL_FINANCE_SETUP_CANDIDATES: &str =
    "SELECT DISTINCT user_id,role FROM assignments WHERE company_id=? AND scope_kind='holding' AND revoked_at IS NULL AND valid_from<=? AND valid_until>? AND iam_assignment_active(id,?) AND iam_principal_active(user_id,company_id,?) ORDER BY user_id,role";
pub const SQL_FINANCE_SETUP_INDEPENDENT: &str =
    "SELECT EXISTS(SELECT 1 FROM jsonb_array_elements_text(?::jsonb) p CROSS JOIN jsonb_array_elements_text(?::jsonb) a WHERE NOT iam_same_person(p.value,a.value,?)) ready";
pub const SQL_PEOPLE_ACCESS_IDENTITIES: &str =
    "SELECT i.*,c.provider,c.health,c.status connection_status,c.last_sync_at FROM iam_identities i JOIN iam_connections c ON c.id=i.connection_id AND c.company_id=i.company_id WHERE i.company_id=?";
pub const SQL_PEOPLE_ACCESS_HIERARCHIES: &str =
    "SELECT h.* FROM iam_directory_hierarchies h JOIN iam_connections c ON c.id=h.connection_id WHERE c.company_id=?";
pub const SQL_PEOPLE_ACCESS_EXTERNAL_ORGS: &str =
    "SELECT id,name,kind,version FROM iam_external_organizations WHERE company_id=? ORDER BY name,id";
pub const SQL_PEOPLE_ACCESS_EXTERNAL_TEAMS: &str =
    "SELECT id,name,organization_id AS \"organizationId\",department_id AS \"departmentId\",version FROM iam_external_teams WHERE company_id=? ORDER BY name,id";
pub const SQL_PEOPLE_ACCESS_EXTERNAL_SUBJECTS: &str =
    "SELECT id,name,email,kind,user_id AS \"userId\",person_id AS \"personId\",NULL::text AS \"departmentId\",organization_id AS \"organizationId\",team_id AS \"teamId\",sponsor_person_id AS \"sponsorPersonId\",expires_at AS \"expiresAt\",status,version FROM iam_access_subjects WHERE company_id=? AND kind='external' ORDER BY name,id";
pub const SQL_PEOPLE_ACCESS_ROLES: &str =
    "SELECT r.id,r.name,r.built_in AS \"builtIn\",r.published_revision AS revision,v.permissions_json AS permissions,v.grantable_json AS grantable,v.scopes_json AS scopes FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.company_id IN ('*',?) AND r.status='active' ORDER BY r.name,r.id";
pub const SQL_PEOPLE_ACCESS_ASSIGNMENTS: &str =
    "SELECT id,user_id AS \"userId\",role AS \"roleId\",scope_kind AS \"scopeKind\",scope_node_id AS \"scopeNodeId\",valid_until AS \"validUntil\",version,iam_assignment_active(id,?) AS active FROM assignments WHERE company_id=? AND revoked_at IS NULL ORDER BY user_id,id";
pub const SQL_PEOPLE_ACCESS_PARENT_ASSIGNMENT: &str =
    "SELECT valid_until FROM assignments WHERE id=? AND company_id=?";
pub const SQL_PEOPLE_ACCESS_MEMBERS: &str =
    "SELECT user_id,person_id,login_policy FROM iam_members WHERE company_id=?";
pub const SQL_PEOPLE_ACCESS_INTERNAL_SUBJECTS: &str =
    "SELECT id,status,user_id,name,email,person_id,version FROM iam_access_subjects WHERE company_id=? AND kind='internal'";
pub const SQL_LOCK_IAM_PERMISSIONS_SHARE: &str = "LOCK TABLE iam_permissions IN SHARE MODE";
pub const SQL_ACCESS_DIAGNOSIS_NODE: &str = r#"SELECT n.id,n.parent_id,n.company_id,n.status FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.kind=? AND n.slug=?
            AND (?::text IS NULL OR n.kind='branch' OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b WHERE b.id=n.branch_id AND b.slug=?))
            AND EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=? AND a.company_id=n.company_id AND (a.scope_kind='holding' OR a.scope_node_id=n.id OR a.scope_node_id=n.branch_id OR (n.kind='branch' AND a.branch_id=n.id))) LIMIT 1"#;
pub const SQL_ACCESS_DIAGNOSIS_PARENT: &str = r#"SELECT id,parent_id,company_id,status FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=? AND company_id=?"#;
pub const SQL_PROFILE_ACCOUNT_USER: &str = r#"SELECT id,name FROM "user" WHERE id=?"#;
pub const SQL_DIRECTORY_USER_NAME_EMAIL: &str = r#"SELECT name,email FROM "user" WHERE id=?"#;
pub const SQL_PROJECT_CURRENT_AUTHORITY: &str = "SELECT 1 FROM assignments WHERE id=? AND company_id=? AND user_id=? AND role=? AND iam_assignment_active(id,?) AND iam_principal_active(user_id,company_id,?) AND iam_role_allows(role,company_id,'records.read')";
pub const SQL_PROJECT_CURRENT_WORK_AUTHORITY: &str = "SELECT 1 FROM assignments WHERE id=? AND company_id=? AND user_id=? AND role=? AND iam_assignment_active(id,?) AND iam_principal_active(user_id,company_id,?)";
pub const SQL_LEGAL_EVIDENCE_SAME_PERSON: &str = "SELECT 1 WHERE iam_same_person(?,?,?)";
pub const SQL_RECORDS_ASSIGNMENT_EXISTS: &str = "SELECT 1 AS ok FROM assignments WHERE user_id=? AND revoked_at IS NULL AND valid_from<=? AND valid_until>? LIMIT 1";
pub const SQL_AGENT_ASSIGNMENT_PROBE: &str = r#"EXISTS(SELECT 1 FROM assignments WHERE id=? AND user_id=? AND company_id=? AND role=? AND (?::bigint IS NULL OR version=?) AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?)"#;
pub const SQL_PAYROLL_ACTIVE_GRANT: &str = "SELECT 1 FROM assignments a WHERE a.id=? AND a.company_id=? AND a.user_id=? AND a.role=? AND iam_assignment_active(a.id,?) AND iam_principal_active(a.user_id,a.company_id,?) AND iam_role_allows(a.role,a.company_id,?) AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=? OR a.scope_kind='department' AND a.scope_node_id=?)";
pub const SQL_INBOX_AUDIENCE_RECIPIENTS: &str = r#"SELECT DISTINCT a.user_id FROM assignments a
        LEFT JOIN hr_people p ON p.company_id=a.company_id AND p.user_id=a.user_id AND p.merged_into_id IS NULL
 LEFT JOIN hr_engagements h ON h.company_id=p.company_id AND h.person_id=p.id AND h.status='active'
        WHERE a.company_id=? AND a.revoked_at IS NULL AND iam_assignment_active(a.id,?)
        AND iam_principal_active(a.user_id,a.company_id,?)
        AND (?='company' OR (?='branch' AND (a.scope_node_id=? OR h.branch_id=?))
             OR (?='department' AND (a.scope_node_id=? OR h.department_id=?)))
        ORDER BY a.user_id LIMIT 10001"#;
pub const SQL_INBOX_ACTIVE_FANOUT: &str = r#"SELECT 1 FROM assignments WHERE company_id=? AND user_id=? AND revoked_at IS NULL
      AND iam_assignment_active(id,?) AND iam_principal_active(user_id,company_id,?) LIMIT 1"#;
pub const SQL_COLLAB_TEXT_MENTION_ACCOUNTS: &str = "SELECT DISTINCT user_id FROM assignments WHERE company_id=? AND revoked_at IS NULL AND valid_from<=? AND valid_until>?";
pub const SQL_MEMBER_DIRECTORY_MEMBER_IDS: &str = r#"SELECT DISTINCT user_id FROM assignments WHERE company_id=? AND user_id IS NOT NULL AND ((revoked_at IS NULL AND valid_from<=? AND valid_until>?) OR ?=1) AND (?::text IS NULL OR scope_kind='holding' OR COALESCE(branch_id,(SELECT branch_id FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=scope_node_id))=?) ORDER BY user_id"#;
pub const SQL_CAPTURE_JOB_ASSIGNMENT_VERSION: &str = "SELECT version FROM assignments WHERE id=? AND user_id=? AND company_id=? AND iam_assignment_active(id,?)";
pub const SQL_POS_HOLDING_ASSIGNMENT_ROLE: &str = "SELECT role FROM assignments WHERE id=? AND user_id=? AND company_id=? AND scope_kind='holding' AND revoked_at IS NULL AND valid_from<=? AND valid_until>?";
pub const SQL_PRINCIPAL_SEARCH_PEOPLE: &str = "SELECT user_id,display_name FROM principals WHERE status='active' AND lower(display_name) LIKE ? ORDER BY display_name LIMIT 8";
pub const SQL_RETIREMENT_DIRECTORY_EVIDENCE: &str = r#"SELECT count(*) total,count(*) FILTER(WHERE EXISTS(SELECT 1 FROM people_directory_operations o WHERE o.company_id=m.company_id AND o.connection_id=i.connection_id AND o.status='completed' AND o.result->>'verified'='true' AND o.definition->'action'->>'caseId'=? AND o.definition->'action'->>'objectId'=i.external_id AND o.definition->'action'->>'kind'='account.disable')) verified FROM iam_members m JOIN iam_identities i ON i.id=m.identity_id AND i.company_id=m.company_id JOIN (SELECT "id", "company_id", "person_id", "engagement_id", "kind", "status", "version", "effective_at", "package_id", "package_revision", "attempts", "next_attempt_at", "last_error", "definition", "review_snapshot", "authorizing_assignment_id", "created_by", "updated_at", "departure_reason", "workflow" FROM people_lifecycle_cases) c ON c.company_id=m.company_id AND c.person_id=m.person_id WHERE c.id=? AND c.company_id=? AND m.status='active'"#;
pub const SQL_RETIREMENT_CLEARANCE_OWNERS: &str = r#"SELECT DISTINCT a.user_id id,coalesce(p.legal_name,a.user_id) name,k.kind FROM assignments a LEFT JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id AND p.merged_into_id IS NULL CROSS JOIN (VALUES ('hr','people.manage'),('handover',NULL),('equipment',NULL),('directory','iam.directory.manage'),('payroll','payroll.prepare'),('finance','finance.write')) k(kind,permission) WHERE a.company_id=? AND iam_assignment_active(a.id,?) AND (k.permission IS NULL OR iam_role_allows(a.role,a.company_id,k.permission)) AND (k.kind NOT IN ('payroll','finance','directory') OR a.scope_kind='holding') ORDER BY name"#;
pub const SQL_PMS_SOURCE_RECIPIENTS: &str = r#"SELECT DISTINCT a.user_id id,COALESCE(h.legal_name,a.user_id) name FROM assignments a LEFT JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) h ON h.user_id=a.user_id AND h.company_id=a.company_id
    AND h.status='active' AND h.merged_into_id IS NULL
    WHERE a.company_id=? AND a.user_id<>? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>?
    AND iam_assignment_active(a.id,?) AND iam_principal_active(a.user_id,a.company_id,?)
    AND a.scope_kind IN ('holding','branch') AND (?::text IS NULL OR a.scope_kind='holding' OR a.scope_node_id=?)
    AND iam_role_allows(a.role,a.company_id,'pms.read') ORDER BY name,a.user_id LIMIT 100"#;
pub const SQL_LEGAL_PEOPLE_SOURCE: &str = r#"SELECT DISTINCT a.user_id id,coalesce(p.legal_name,a.user_id) name,a.role
    FROM assignments a LEFT JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id AND p.merged_into_id IS NULL
    WHERE a.company_id=? AND legal_person_eligible(a.company_id,a.user_id,?,?,?)
    AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=? OR a.scope_kind='department' AND a.scope_node_id=?)
    AND (?::text IS NULL OR iam_role_allows(a.role,a.company_id,?))
    AND (?::text IS NULL OR a.role=?)
    AND (?='' OR strpos(lower(coalesce(p.legal_name,a.user_id)),lower(?))>0)
    AND (?::text IS NULL OR ?!='reviewer' OR EXISTS(SELECT 1 FROM (SELECT "item_id", "user_id", "access" FROM legal_members) m WHERE m.item_id=? AND m.user_id=a.user_id))
    ORDER BY name,id,a.role LIMIT 100"#;
pub const SQL_LOCK_MIGRATION_PERSON: &str = r#"SELECT * FROM (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=? AND user_id=? FOR UPDATE"#;
pub const SQL_ATTACHMENT_WORKSPACE_LOCK: &str = "SELECT assignment_id,assignment_version,revision,expires_at,user_id FROM active_work_contexts WHERE session_id=? AND company_id=? FOR UPDATE";
pub const SQL_ATTACHMENT_ASSIGNMENT_SHARE: &str = r#"SELECT id FROM assignments a WHERE a.id=? AND a.version=? AND a.user_id=? AND a.role=? AND a.company_id=?
      AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint
      AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?) OR (a.scope_kind='department' AND a.scope_node_id=?))
      AND EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) company WHERE company.id=a.company_id AND company.status='active')
      AND (a.scope_kind='holding' OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) node WHERE node.id=a.scope_node_id AND node.company_id=a.company_id AND node.status='active'
        AND (node.branch_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) branch WHERE branch.id=node.branch_id AND branch.company_id=a.company_id AND branch.status='active'))))
      FOR SHARE"#;
pub const SQL_EXECUTIVE_ACTIVE_GRANT: &str = r#"SELECT a.id,a.role,a.version,a.scope_kind,a.scope_node_id,a.branch_id,a.modules_json,a.valid_until
    FROM assignments a JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) c ON c.id=a.company_id AND c.status='active' AND c.kind='company'
    WHERE a.id=? AND a.company_id=? AND a.user_id=? AND a.role=? AND a.version=? AND a.scope_kind=?
      AND a.scope_node_id IS NOT DISTINCT FROM ?::text AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>?
      AND iam_assignment_active(a.id,?) AND iam_principal_active(a.user_id,a.company_id,?)
      AND EXISTS(SELECT 1 FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision
        WHERE r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active' AND v.scopes_json @> jsonb_build_array(a.scope_kind))"#;
pub const SQL_FINANCE_DUE_ASSIGNMENT: &str = r#"SELECT a.version FROM assignments a JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n ON n.id=a.company_id AND n.status='active' WHERE a.id=? AND a.user_id=? AND a.company_id=? AND a.role=? AND a.scope_kind='holding' AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>?"#;
pub const SQL_PUSH_SESSION_GUARD: &str = r#"SELECT 1 FROM active_work_contexts c JOIN assignments a
    ON a.id=c.assignment_id AND a.company_id=c.company_id AND a.user_id=c.user_id
    WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.expires_at>?
    AND a.version=c.assignment_version AND a.revoked_at IS NULL
    AND iam_assignment_active(a.id,?) AND iam_principal_active(a.user_id,a.company_id,?)
    AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions r WHERE r.session_id=c.session_id
      AND r.company_id=c.company_id AND r.user_id=c.user_id) LIMIT 1"#;
pub const SQL_ACCOUNT_DIRECTORY_GATE: &str = r#"WITH revoked AS MATERIALIZED (
   SELECT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE company_id=? AND user_id=? AND session_id=?) blocked
 ) SELECT blocked revoked,(SELECT to_jsonb(c) FROM iam_members m
   JOIN iam_connections c ON c.id=m.connection_id JOIN iam_identities i ON i.id=m.identity_id
   WHERE NOT revoked.blocked AND m.company_id=? AND m.user_id=? AND m.status='active'
     AND m.login_policy='directory' AND c.status='active' AND i.observed_at<=? LIMIT 1) stale
 FROM revoked"#;
pub const SQL_PUSH_SESSION_EXISTS: &str = r#"SELECT 1 FROM session WHERE id=? AND "userId"=? AND "expiresAt">?"#;
pub const SQL_FINANCE_DELEGATED_ASSIGNMENT: &str = "SELECT version FROM assignments WHERE id=? AND user_id=? AND company_id=? AND role=? AND scope_kind='holding' AND revoked_at IS NULL AND valid_from<=? AND valid_until>?";
pub const SQL_FINANCE_ATTACHMENT_REVIEW_VERSION: &str = "SELECT company_id,NULL::text branch_id,NULL::text department_id,version FROM iam_reviews WHERE id=? AND company_id=?";
pub const SQL_FINANCE_ATTACHMENT_MIGRATION_VERSION: &str = "SELECT company_id,NULL::text branch_id,NULL::text department_id,version FROM iam_migrations WHERE id=? AND company_id=?";
pub const SQL_OPERATIONS_WORKSPACE_CANDIDATES: &str = r#"SELECT DISTINCT g.user_id id,COALESCE(p.legal_name,g.user_id) name FROM assignments g JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.user_id=g.user_id AND p.company_id=g.company_id WHERE g.company_id=? AND iam_assignment_active(g.id,?) AND iam_principal_active(g.user_id,g.company_id,?) AND p.status='active' AND p.merged_into_id IS NULL ORDER BY name"#;
pub const SQL_PAYROLL_ADVANCE_ALERT_TARGET: &str = r#"SELECT a.id FROM (SELECT "id", "company_id", "engagement_id", "person_id", "status", "version", "amount_minor", "installment_count", "first_deduction_period", "currency", "reason", "requested_by", "approved_by", "review_reason", "created_at", "reviewed_at", "updated_at", "recovery_id" FROM hr_payroll_advances) a JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=a.person_id
    WHERE a.id=? AND a.company_id=? AND (p.user_id=? OR EXISTS(
      SELECT 1 FROM assignments x WHERE x.company_id=a.company_id AND x.user_id=? AND x.scope_kind='holding' AND x.revoked_at IS NULL
      AND iam_assignment_active(x.id,?) AND iam_role_allows(x.role,x.company_id,'payroll.read')
    )) LIMIT 1"#;
pub const SQL_PAYROLL_CORRECTION_ALERT_TARGET: &str = r#"SELECT c.run_id FROM (SELECT "id", "run_id", "company_id", "status", "version", "run_version", "run_revision", "input_digest", "totals_json", "reason", "requested_by", "reviewed_by", "review_reason", "created_at", "reviewed_at", "updated_at" FROM hr_payroll_corrections) c JOIN assignments a ON a.company_id=c.company_id AND a.user_id=?
    WHERE c.id=? AND c.company_id=? AND a.scope_kind='holding' AND a.revoked_at IS NULL AND iam_assignment_active(a.id,?) AND iam_role_allows(a.role,a.company_id,'payroll.read') LIMIT 1"#;
pub const SQL_EXECUTIVE_CURRENT_AUTHORITY: &str = r#"SELECT 1 FROM assignments grant_row
    JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) c ON c.id=grant_row.company_id AND c.status='active'
    WHERE grant_row.id=? AND grant_row.company_id=? AND grant_row.user_id=? AND grant_row.role=?
    AND (grant_row.scope_kind='holding' OR (grant_row.scope_kind='branch' AND grant_row.scope_node_id=?) OR (grant_row.scope_kind='department' AND grant_row.scope_node_id=?))
    AND (grant_row.scope_kind='holding' OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=grant_row.scope_node_id AND n.company_id=grant_row.company_id AND n.status='active' AND (n.branch_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b WHERE b.id=n.branch_id AND b.company_id=grant_row.company_id AND b.status='active'))))
    AND grant_row.revoked_at IS NULL AND grant_row.valid_from<=? AND grant_row.valid_until>?
    AND (?::integer IS NULL OR grant_row.version=?)
    AND iam_assignment_active(grant_row.id,?) AND iam_principal_active(grant_row.user_id,grant_row.company_id,?)
    AND EXISTS(SELECT 1 FROM iam_roles r WHERE r.id=grant_row.role AND r.company_id IN ('*',grant_row.company_id) AND r.status='active' AND (?::integer IS NULL OR r.published_revision=?))
    AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=grant_row.company_id AND user_id=grant_row.user_id),0)=?)
    AND (?::bigint IS NULL OR ?::bigint>?)
    AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=grant_row.company_id AND user_id=grant_row.user_id)
    AND (?::text IS NULL OR EXISTS(SELECT 1 FROM active_work_contexts w WHERE w.session_id=? AND w.company_id=grant_row.company_id AND w.user_id=grant_row.user_id AND w.assignment_id=grant_row.id AND w.revision=? AND w.assignment_version=grant_row.version AND w.expires_at>?))"#;
pub const SQL_SSO_CENTRAL_BINDING: &str = r#"SELECT b.*,s."userId" AS user_id,s."expiresAt" AS session_expires_at
      FROM sso_session_bindings b JOIN session s ON s.id=b.session_id
      WHERE b.session_id=?"#;
pub const SQL_SSO_PARENT_SESSION: &str = r#"SELECT s.id,s."expiresAt",s."userId",b.*,u.name,u.email,u."emailVerified",u.image,u."createdAt" AS user_created_at,u."updatedAt" AS user_updated_at,
        p."expiresAt" AS parent_expires_at,p."userId" AS parent_user_id,pb.audience AS parent_audience,pb.environment AS parent_environment,pb.parent_session_id AS grandparent,
        pb.absolute_expires_at AS parent_absolute_expires_at,pb.authenticated_at AS parent_authenticated_at
        FROM session s JOIN sso_session_bindings b ON b.session_id=s.id JOIN "user" u ON u.id=s."userId"
        JOIN session p ON p.id=b.parent_session_id JOIN sso_session_bindings pb ON pb.session_id=p.id
        WHERE s.token=?"#;
pub const SQL_ATTACHMENT_REVIEW_IMAGE: &str = r#"SELECT jsonb_build_object('review',to_jsonb(review),'audit',(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.created_at,event.id) FROM iam_audit event WHERE event.company_id=review.company_id AND event.target_id=review.id))::text image FROM iam_reviews review WHERE review.id=? AND review.company_id=?"#;
pub const SQL_ATTACHMENT_MIGRATION_IMAGE: &str = r#"SELECT jsonb_build_object('migration',to_jsonb(migration),'connection',(SELECT to_jsonb(connection) FROM iam_connections connection WHERE connection.id=migration.connection_id AND connection.company_id=migration.company_id),
 'previews',(SELECT jsonb_agg(to_jsonb(preview) ORDER BY preview.version) FROM iam_connection_previews preview WHERE preview.connection_id=migration.connection_id),
 'mappings',(SELECT jsonb_agg(to_jsonb(mapping) ORDER BY mapping.id) FROM iam_mappings mapping WHERE mapping.connection_id=migration.connection_id AND mapping.company_id=migration.company_id),
 'audit',(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.created_at,event.id) FROM iam_audit event WHERE event.company_id=migration.company_id AND event.target_id=migration.id))::text image FROM iam_migrations migration WHERE migration.id=? AND migration.company_id=?"#;
pub const SQL_LEGACY_COMPANY_EXISTS: &str = r#"SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=? AND kind='company' AND status='active'"#;
pub const SQL_LEGACY_ASSIGNMENTS_ROWS: &str = r#"SELECT a.id,a.user_id,a.role,a.modules_json,a.scope_kind,a.scope_node_id,a.version,a.valid_until
    FROM assignments a LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n ON n.id=a.scope_node_id
    WHERE a.company_id=? AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (a.scope_kind='holding' OR (n.company_id=a.company_id AND n.status='active' AND n.kind=a.scope_kind
        AND (n.branch_id IS NULL OR n.kind='branch' OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b WHERE b.id=n.branch_id AND b.company_id=a.company_id AND b.status='active'))))
    ORDER BY a.id"#;
pub const SQL_LEGACY_DIRECTORY_STALE: &str = r#"SELECT 1 FROM assignments a JOIN iam_members m
      ON m.company_id=a.company_id AND m.user_id=a.user_id
    JOIN iam_connections c ON c.id=m.connection_id AND c.company_id=m.company_id
    JOIN iam_identities i ON i.id=m.identity_id AND i.company_id=m.company_id
    WHERE a.company_id=? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>?
      AND m.status='active' AND m.login_policy='directory' AND c.status='active' AND i.enabled
      AND i.observed_at<=? LIMIT 1"#;
pub const SQL_LEGACY_WITNESS_VALID: &str = r#"SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint < ?::bigint
      AND NOT EXISTS(SELECT 1 FROM jsonb_to_recordset(?::jsonb) AS witness(id text,version integer)
        LEFT JOIN assignments a ON a.id=witness.id AND a.company_id=?
        WHERE a.id IS NULL OR a.version<>witness.version
          OR NOT iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)) AS valid"#;
pub const SQL_LEGACY_TRANSITION_DEADLINE: &str = r#"WITH boundaries AS (
    SELECT valid_from AS stamp FROM assignments WHERE company_id=? AND revoked_at IS NULL
    UNION ALL SELECT valid_until FROM assignments WHERE company_id=? AND revoked_at IS NULL
    UNION ALL SELECT i.observed_at+300000 FROM iam_members m
      JOIN iam_identities i ON i.id=m.identity_id AND i.company_id=m.company_id
      WHERE m.company_id=? AND m.status='active' AND m.login_policy='directory'
    UNION ALL SELECT expires_at FROM iam_access_subjects WHERE company_id=? AND status='active' AND kind='external'
    UNION ALL SELECT CASE WHEN (definition->>'validUntil') ~ '^[0-9]+$' THEN (definition->>'validUntil')::bigint END
      FROM um_candidates WHERE company_id=? AND status IN ('pending','active','rejected','blocked')
  ) SELECT min(stamp) AS deadline FROM boundaries WHERE stamp>?"#;
pub const SQL_STAFF_COMPANY_AUTHORITY: &str = r#"SELECT 1 FROM assignments WHERE id=? AND company_id=? AND iam_role_allows(role,company_id,?) AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND scope_kind='holding' AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>? LIMIT 1"#;
pub const SQL_STAFF_PERSON_ASSIGNMENT_GUARD: &str = r#"(SELECT COUNT(*) FROM (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
    WHERE iam_same_person(p.user_id,?,p.company_id) AND p.company_id=? AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active'
    AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))=1
    AND EXISTS(SELECT 1 FROM assignments WHERE iam_same_person(user_id,?,company_id) AND company_id=? AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?)"#;
pub const SQL_STAFF_COMPANY_AUTHORITY_GUARD: &str = r#"EXISTS(SELECT 1 FROM assignments WHERE id=? AND company_id=? AND iam_role_allows(role,company_id,?) AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND scope_kind='holding' AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?)"#;
pub const SQL_IAM_CURRENT_AUTHORITY_GUARD: &str = r#"
 NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=?::text AND company_id=?::text AND user_id=?::text)
 AND (?::integer IS NULL OR EXISTS(SELECT 1 FROM assignments WHERE id=?::text AND version=?::bigint))
 AND iam_assignment_active(?::text,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
 AND NOT EXISTS(SELECT 1 FROM iam_members m LEFT JOIN iam_identities i ON i.id=m.identity_id LEFT JOIN iam_connections c ON c.id=m.connection_id WHERE m.company_id=?::text AND m.user_id=?::text AND (m.status!='active' OR (?::integer IS NOT NULL AND m.version!=?::bigint) OR (m.login_policy='directory' AND (i.enabled IS DISTINCT FROM true OR c.status IS DISTINCT FROM 'active' OR i.observed_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint-300000))))
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=?::text AND user_id=?::text),0)=?::bigint)
 AND EXISTS(SELECT 1 FROM iam_roles WHERE id=?::text AND company_id IN ('*',?::text) AND status='active' AND (?::integer IS NULL OR published_revision=?::bigint))
"#;
pub const SQL_HR_APPOINTMENT_GUARD: &str = r#" EXISTS(
      SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL
      JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active'
      WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
      AND iam_same_person(p.user_id,?,s.company_id))"#;
pub const SQL_OPERATIONS_EXCEPTIONS_GUARD: &str = r#"EXISTS(SELECT 1 FROM assignments g JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.user_id=g.user_id AND p.company_id=g.company_id JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) h ON h.person_id=p.id AND h.company_id=p.company_id
   WHERE g.company_id=? AND g.user_id=? AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
   AND iam_role_allows(g.role,g.company_id,?) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=? OR g.scope_kind='department' AND g.scope_node_id=?)
   AND p.status='active' AND p.merged_into_id IS NULL AND h.status='active' AND h.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (h.end_date IS NULL OR h.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))"#;
pub const SQL_OPERATIONS_REVIEW_AUTHORITY_GUARD: &str = r#"EXISTS(SELECT 1 FROM assignments WHERE id=? AND company_id=? AND user_id=? AND scope_kind='holding' AND iam_role_allows(role,company_id,'records.review'))"#;
pub const SQL_ACTIVE_DECISION_ROLE_GUARD: &str = r#"EXISTS(SELECT 1 FROM assignments WHERE id=? AND iam_role_allows(role,company_id,'workflow.'||?))"#;
pub const SQL_LOCK_QUEUED_AUTHORITY_SHARE: &str = r#"LOCK TABLE assignments,iam_roles,iam_role_revisions,iam_members,iam_identities,iam_connections,iam_revoked_sessions,iam_emergency_sessions,active_work_contexts,iam_access_subjects,um_attributes,um_values,um_groups,um_memberships,um_policies,um_attachments,um_candidates IN SHARE MODE"#;
pub const SQL_STAFF_REQUEST_ROUTE: &str = r#"SELECT 1 FROM assignments WHERE user_id=? AND company_id=? AND iam_role_allows(role,company_id,'workflow.people_manager') AND revoked_at IS NULL AND valid_from<=? AND valid_until>? AND iam_assignment_active(id,?) AND (scope_kind='holding' OR scope_kind='branch' AND scope_node_id=? OR scope_kind='department' AND scope_node_id=?)"#;
pub const SQL_LEGACY_LOCK_TIMEOUT: &str = "SET LOCAL lock_timeout='5s'";
pub const SQL_LEGACY_TABLE_LOCK: &str = r#"LOCK TABLE assignments,iam_roles,iam_role_revisions,iam_members,iam_identities,iam_connections,
    iam_access_subjects,um_attributes,um_values,um_groups,um_memberships,um_policies,um_attachments,um_candidates IN SHARE MODE"#;
pub const SQL_WORKER_STARTUP_JOB_AUTHORITY: &str = r#"SELECT a.* FROM assignments a WHERE a.id=? AND a.user_id=? AND a.company_id=? AND a.role=? AND a.scope_kind='holding' AND a.version=? AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'people.manage') AND iam_role_allows(a.role,a.company_id,'organization.manage') AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions r WHERE r.session_id=? AND r.company_id=a.company_id AND r.user_id=a.user_id)"#;
pub const SQL_EMPLOYEE_REQUEST_ACT_ON: &str = "SELECT DISTINCT user_id FROM assignments WHERE company_id=? AND iam_role_allows(role,company_id,'company.owner') AND scope_kind='holding' AND revoked_at IS NULL AND valid_from<=(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_until>(floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";
pub const SQL_MY_ACCESS_ASSIGNMENTS: &str = r#"SELECT a.*,n.display_name company_name,s.display_name scope_name,m.status identity_status,m.login_policy,iam_assignment_active(a.id,?) active FROM assignments a JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n ON n.id=a.company_id LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) s ON s.id=a.scope_node_id LEFT JOIN iam_members m ON m.user_id=a.user_id AND m.company_id=a.company_id WHERE a.user_id=? ORDER BY n.display_name,a.role"#;
pub const SQL_DIRECTORY_PERSON_ASSIGNMENTS: &str = "SELECT id,role,scope_kind,scope_node_id,company_id,valid_until,revoked_at FROM assignments WHERE user_id=? AND company_id=? ORDER BY role";
pub const SQL_EXEC_RECIPIENT_PREVIEW_ASSIGNMENTS: &str = r#"SELECT a.id,a.role,a.modules_json,a.company_id,a.branch_id,a.version,a.valid_until,a.scope_kind,a.scope_node_id,
      n.display_name scope_name,n.slug scope_slug,b.id scope_branch_id,b.display_name scope_branch_name,b.slug scope_branch_slug
    FROM assignments a JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) c ON c.id=a.company_id AND c.kind='company' AND c.status='active'
    LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n ON n.id=a.scope_node_id AND n.company_id=a.company_id
    LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b ON b.id=CASE WHEN a.scope_kind='branch' THEN a.scope_node_id WHEN a.scope_kind='department' THEN COALESCE(a.branch_id,n.branch_id) ELSE NULL END AND b.kind='branch' AND b.company_id=a.company_id AND b.status='active'
    WHERE a.company_id=? AND a.user_id=? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND iam_assignment_active(a.id,?)
      AND iam_principal_active(a.user_id,a.company_id,?) AND (a.scope_kind='holding' OR (n.status='active' AND ((a.scope_kind='branch' AND n.kind='branch') OR (a.scope_kind='department' AND n.kind='department' AND (n.branch_id IS NULL OR n.branch_id=b.id)))))
    ORDER BY a.scope_kind,a.role,a.id"#;
pub const SQL_EXEC_RECIPIENT_ACTIVE_CONTEXTS: &str = "SELECT assignment_id FROM active_work_contexts WHERE company_id=? AND user_id=? AND expires_at>? AND assignment_id IS NOT NULL ORDER BY updated_at DESC";
pub const SQL_EXEC_RECIPIENT_CONTEXT: &str = "SELECT session_id,revision,assignment_version FROM active_work_contexts WHERE company_id=? AND user_id=? AND assignment_id=? AND expires_at>? ORDER BY updated_at DESC LIMIT 1";
pub const SQL_MANAGE_ERPX_GRANTS: &str = r#"SELECT a.role,a.company_id FROM assignments a
    JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) c ON c.id=a.company_id AND c.kind='company' AND c.status='active'
    WHERE a.user_id=? AND a.scope_kind='holding' AND a.revoked_at IS NULL
      AND iam_assignment_active(a.id,?) AND iam_principal_active(a.user_id,a.company_id,?)
      AND a.valid_from<=? AND a.valid_until>?"#;
pub const SQL_IAM_SERVICE_NODES: &str = r#"SELECT id,display_name,kind,branch_id FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE company_id=? AND status='active' AND (?=1 OR id=? OR branch_id=?) ORDER BY kind,display_name"#;
pub const SQL_IAM_MAPPINGS_ALL: &str = "SELECT * FROM iam_mappings WHERE company_id=? ORDER BY id";
pub const SQL_IAM_MAPPINGS_SCOPED: &str = r#"SELECT * FROM iam_mappings WHERE company_id=? AND (scope_node_id=? OR scope_node_id IN (SELECT id FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE branch_id=? AND company_id=?)) ORDER BY id"#;
pub const SQL_IAM_REVIEWS_SCOPED: &str = r#"SELECT * FROM iam_reviews WHERE company_id=? AND (?=1 OR created_by=? OR (?=1 AND kind IN ('assignment.grant','invitation.authorize','mapping.activate','policy.grant') AND (payload->>'scopeNodeId'=? OR payload->>'scopeNodeId' IN (SELECT id FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE company_id=? AND branch_id=?)))) ORDER BY created_at DESC LIMIT 100"#;
pub const SQL_IAM_REVIEWS_PLATFORM: &str = r#"SELECT * FROM iam_reviews WHERE company_id=? AND (?=1 OR created_by=? OR (?=1 AND kind IN ('assignment.grant','invitation.authorize','mapping.activate','policy.grant') AND (payload->>'scopeNodeId'=? OR false AND ?::text IS NULL AND ?::text IS NULL))) ORDER BY created_at DESC LIMIT 100"#;
pub const SQL_WORKFLOW_ROLE_POOLS: &str = r#"SELECT staff.user_id,pool.workflow_role FROM (SELECT p.id person_id,p.user_id,p.legal_name,e.id engagement_id,e.version engagement_version,
  e.company_id,e.branch_id,e.department_id,e.worker_type,e.start_date,e.end_date,e.manager_person_id,e.level_id,l.name level_name,l.rank level_rank,l.level_number,e.position_id,pos.is_ceo,pos.roster_required,e.self_service_top_level
  FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
  LEFT JOIN (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id
  LEFT JOIN (SELECT "id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required" FROM organization_positions) pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1
  WHERE p.company_id=? AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL
  AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
  AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.user_id=p.user_id AND a.company_id=p.company_id
    AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=? AND a.valid_until>?)) staff
        CROSS JOIN (SELECT substring(id FROM 10) workflow_role FROM iam_permissions WHERE id LIKE 'workflow.%'
                    UNION ALL SELECT NULL::text) pool
        WHERE EXISTS (SELECT 1 FROM assignments a WHERE a.user_id=staff.user_id AND a.company_id=?
          AND (pool.workflow_role IS NULL OR iam_role_allows(a.role,a.company_id,'workflow.'||pool.workflow_role))
          AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
          AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
          AND a.valid_from<=? AND a.valid_until>?
          AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?) OR (a.scope_kind='department' AND a.scope_node_id=?)))
        AND (?::text IS NULL OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=? AND company_id=staff.company_id AND kind='branch' AND status='active'))
        AND (?::text IS NULL OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=? AND company_id=staff.company_id AND kind='department' AND status='active'))
        GROUP BY staff.user_id,pool.workflow_role HAVING COUNT(*)=1 ORDER BY staff.user_id"#;
pub const SQL_WORKFLOW_ROLE_USERS: &str = r#"SELECT staff.user_id FROM (SELECT p.id person_id,p.user_id,p.legal_name,e.id engagement_id,e.version engagement_version,
  e.company_id,e.branch_id,e.department_id,e.worker_type,e.start_date,e.end_date,e.manager_person_id,e.level_id,l.name level_name,l.rank level_rank,l.level_number,e.position_id,pos.is_ceo,pos.roster_required,e.self_service_top_level
  FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
  LEFT JOIN (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id
  LEFT JOIN (SELECT "id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required" FROM organization_positions) pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1
  WHERE p.company_id=? AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL
  AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
  AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.user_id=p.user_id AND a.company_id=p.company_id
    AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=? AND a.valid_until>?)) staff WHERE EXISTS (
    SELECT 1 FROM assignments a WHERE a.user_id=staff.user_id AND a.company_id=? AND (?::text IS NULL OR iam_role_allows(a.role,a.company_id,'workflow.'||?)) AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=? AND a.valid_until>?
    AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?) OR (a.scope_kind='department' AND a.scope_node_id=?)))
    AND (?::text IS NULL OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=? AND company_id=staff.company_id AND kind='branch' AND status='active'))
    AND (?::text IS NULL OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=? AND company_id=staff.company_id AND kind='department' AND status='active'))
    GROUP BY staff.user_id HAVING COUNT(*)=1 ORDER BY staff.user_id"#;
pub const SQL_EMPLOYEE_REQUEST_LIST: &str = r#"SELECT r.* FROM (SELECT "id","company_id","branch_id","department_id","kind","category","title","description","location","impact","needed_date","items_json","currency","requester_user_id","created_by","parent_request_id","state","team_id","assignee_user_id","routing_json","approval_json","blocked_reason","resolution","purchase_order_id","handover_json","version","evidence_version","created_at","updated_at","engagement_id" FROM employee_requests) r WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) AND
    (?=1 OR iam_same_person(requester_user_id,?,r.company_id) OR iam_same_person(created_by,?,r.company_id) OR EXISTS(SELECT 1 FROM (SELECT "company_id", "team_id", "user_id", "responsibility" FROM service_team_members) m WHERE m.team_id=r.team_id AND m.company_id=r.company_id AND m.user_id=?) OR EXISTS(SELECT 1 FROM erpx_json_each(r.approval_json,'$.pool') WHERE value=?) OR erpx_json_extract(r.approval_json,'$.decidedBy')=? OR EXISTS(SELECT 1 FROM jsonb_array_elements(COALESCE(r.approval_json::jsonb -> 'decisions','[]')) decision WHERE decision ->> 'userId'=?)) ORDER BY updated_at DESC,id LIMIT 150"#;

/// Renumber `?` placeholders to `$1..$n` in bind order (the same rendering
/// the composition probe applied to the registered plan).
pub(crate) fn renumber(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Bound candidate-scope identifiers exactly like the platform `RecordId`
/// rule other Identity list reads apply (nonempty, at most 200 UTF-16 code
/// units, no control characters); a malformed id fails closed with the
/// platform `INVALID_IDENTIFIER` InvalidInput error before any read.
fn validate_candidate_scope(
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    user_id: &str,
) -> Result<(), BusinessError> {
    RecordId::new(company_id)?;
    if let Some(branch_id) = branch_id {
        RecordId::new(branch_id)?;
    }
    if let Some(department_id) = department_id {
        RecordId::new(department_id)?;
    }
    RecordId::new(user_id)?;
    Ok(())
}

/// Execute the registered [`SQL_EMPLOYEE_REQUEST_LIST`] plan verbatim
/// (renumbered) on the caller's connection and return the candidate ids in
/// plan order (`updated_at DESC,id`, bounded by the plan's `LIMIT 150`).
/// Binds are exactly `[company_id, branch_id, branch_id, department_id,
/// department_id, owner ? 1 : 0, user_id ×6]`; `owner` (the caller's
/// holding-owner fact) bypasses the per-user relationship predicates, and
/// a `None` branch/department leaves that scope predicate open. No
/// authority is minted or rechecked here: the caller still applies
/// `requestAccess` visibility per candidate on the same connection.
pub async fn list_employee_request_candidate_ids(
    connection: &mut PgConnection,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    owner: bool,
    user_id: &str,
) -> Result<Vec<String>, PgTransactionError<BusinessError>> {
    validate_candidate_scope(company_id, branch_id, department_id, user_id)?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(renumber(SQL_EMPLOYEE_REQUEST_LIST)))
        .bind(company_id)
        .bind(branch_id)
        .bind(branch_id)
        .bind(department_id)
        .bind(department_id)
        .bind(if owner { 1i64 } else { 0i64 })
        .bind(user_id)
        .bind(user_id)
        .bind(user_id)
        .bind(user_id)
        .bind(user_id)
        .bind(user_id)
        .fetch_all(connection)
        .await?;
    let mut ids = Vec::with_capacity(rows.len());
    for row in &rows {
        ids.push(row.try_get("id")?);
    }
    Ok(ids)
}

/// The queued Work-context facts captured with the original actor
/// (`actor.authority` in the retained TS), when the caller carries them.
/// `revision`/`assignment_version` are the selection's revision and the
/// assignment version at capture time.
#[derive(Clone, Copy, Debug)]
pub struct QueuedWorkAuthority<'a> {
    pub session_id: &'a str,
    pub revision: i64,
    pub assignment_version: i64,
}

/// Inputs of the retained `requireQueuedCommandAuthority(db, actor,
/// permission)` permission branch for one queued actor, narrowed to the
/// facts the check binds. `queued_assignment_version` is the actor's
/// stamped assignment version (`actor.iam.queuedAssignmentVersion`):
/// `None` leaves the plan's version predicate open exactly like the TS
/// `?? null` binds. `authority` is `actor.authority`; when present its
/// session feeds both the plan's revoked-session binds and the
/// active-context revalidation below.
#[derive(Clone, Copy, Debug)]
pub struct QueuedPermissionAuthority<'a> {
    pub assignment_id: &'a str,
    pub user_id: &'a str,
    pub role: &'a str,
    pub permission: &'a str,
    pub queued_assignment_version: Option<i64>,
    pub company_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub authority: Option<QueuedWorkAuthority<'a>>,
}

fn queued_changed(message: &'static str) -> PgTransactionError<BusinessError> {
    BusinessError::new(FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED", message).into()
}

fn validate_queued_scope_ids(
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    user_id: &str,
    assignment_id: &str,
    session_id: Option<&str>,
) -> Result<(), BusinessError> {
    validate_candidate_scope(company_id, branch_id, department_id, user_id)?;
    RecordId::new(assignment_id)?;
    if let Some(session_id) = session_id {
        RecordId::new(session_id)?;
    }
    Ok(())
}

fn validate_queued_permission_scope(input: &QueuedPermissionAuthority<'_>) -> Result<(), BusinessError> {
    validate_queued_scope_ids(
        input.company_id,
        input.branch_id,
        input.department_id,
        input.user_id,
        input.assignment_id,
        input.authority.map(|authority| authority.session_id),
    )
}

/// Retained step 2 shared by both queued branches: when the actor carries
/// an `authority`, its captured Work context must still be the active one
/// (`SQL_WORKFLOW_ACTIVE_CONTEXT` revision/assignment/version match) and
/// the active grant must hold at `now` (`SQL_WORKFLOW_ACTIVE_GRANT`),
/// else `403 QUEUED_AUTHORITY_CHANGED` ("The original queued Work context
/// changed.").
async fn require_queued_work_context(
    connection: &mut PgConnection,
    authority: QueuedWorkAuthority<'_>,
    assignment_id: &str,
    user_id: &str,
    role: &str,
    company_id: &str,
    now: i64,
) -> Result<(), PgTransactionError<BusinessError>> {
    let context = sqlx::query(sqlx::AssertSqlSafe(renumber(SQL_WORKFLOW_ACTIVE_CONTEXT)))
        .bind(authority.session_id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    let context_current = context.as_ref().is_some_and(|row| {
        row.try_get::<i64, _>("revision").ok() == Some(authority.revision)
            && row.try_get::<String, _>("assignment_id").ok().as_deref() == Some(assignment_id)
            && row.try_get::<i64, _>("assignment_version").ok() == Some(authority.assignment_version)
    });
    let grant: Option<i32> = sqlx::query_scalar(sqlx::AssertSqlSafe(renumber(SQL_WORKFLOW_ACTIVE_GRANT)))
        .bind(authority.session_id)
        .bind(company_id)
        .bind(user_id)
        .bind(assignment_id)
        .bind(user_id)
        .bind(role)
        .bind(authority.assignment_version)
        .bind(now)
        .bind(now)
        .bind(now)
        .fetch_optional(&mut *connection)
        .await?;
    if !context_current || grant.is_none() {
        return Err(queued_changed("The original queued Work context changed."));
    }
    Ok(())
}

/// Retained final step shared by both queued branches:
/// [`SQL_QUEUED_ASSIGNMENT_VERSION`] binds `[assignment_id, company_id,
/// user_id, role]`; a missing (retained falsy, so also `0`) version is
/// `403 QUEUED_AUTHORITY_CHANGED` ("The original queued assignment is
/// unavailable."). Returns the current version for the caller to stamp.
///
/// This is the retained final step (step 8) of both queued branches,
/// exposed for phased composition: call it **after** the pre-version
/// phase and steps 6–7 (`super::queued_iam_authority`) so retained
/// TS precedence holds (plan → context → IAM fields → permission →
/// version). The combined `require_queued_*_authority` fns call it
/// last internally, preserving their landed order.
pub async fn queued_assignment_version(
    connection: &mut PgConnection,
    assignment_id: &str,
    company_id: &str,
    user_id: &str,
    role: &str,
) -> Result<i64, PgTransactionError<BusinessError>> {
    let version: Option<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(renumber(SQL_QUEUED_ASSIGNMENT_VERSION)))
        .bind(assignment_id)
        .bind(company_id)
        .bind(user_id)
        .bind(role)
        .fetch_optional(&mut *connection)
        .await?;
    match version {
        Some(version) if version != 0 => Ok(version),
        _ => Err(queued_changed("The original queued assignment is unavailable.")),
    }
}

/// Owner-local identity half of `requireQueuedCommandAuthority` for the
/// permission branch, executing the registered plans verbatim (renumbered)
/// on the caller's connection in the retained order:
///
/// 1. [`SQL_QUEUED_PERMISSION_AUTHORITY`] with binds
///    `[assignment_id, user_id, role, permission, user_id,
///    authority.session_id?, queued_assignment_version?, assignment_id,
///    queued_assignment_version?, company_id, branch_id?, department_id?]`
///    — denied is `403 QUEUED_AUTHORITY_CHANGED` ("The original queued
///    assignment or principal is no longer current."). The plan itself
///    revalidates the assignment/principal as active now (including the
///    queued version when stamped) and `iam_role_allows(role, company,
///    permission)` against the current published revision.
/// 2. When `authority` is present, the active Work context must still be
///    the captured one (`SQL_WORKFLOW_ACTIVE_CONTEXT` revision/assignment/
///    version match) and the active grant must hold at `now`
///    (`SQL_WORKFLOW_ACTIVE_GRANT`) — otherwise `403
///    QUEUED_AUTHORITY_CHANGED` ("The original queued Work context
///    changed."), the retained `workflowActiveContext`/
///    `workflowActiveGrant` step.
/// 3. [`SQL_QUEUED_ASSIGNMENT_VERSION`] binds `[assignment_id, company_id,
///    user_id, role]`; a missing (retained falsy, so also `0`) version is
///    `403 QUEUED_AUTHORITY_CHANGED` ("The original queued assignment is
///    unavailable."). The current version is returned for the caller to
///    stamp as the queued assignment version, mirroring the retained
///    `{...actor, iam: {...current, queuedAssignmentVersion: version}}`.
///
/// The remaining retained steps — the `loadIamAuthority` field
/// comparisons (step 6) and the `hasPermission` registry re-check
/// (step 7) — live in [`super::queued_iam_authority`], executed by
/// composition between this check's plan/context phase and the
/// assignment-version stamp (see that module's pairing docs). The
/// permission here must be `'inventory.read'`
/// for marked stock counts; the production-module assertions for the
/// marked kind (`assertProductionModuleEnabled` per module, PMS feature
/// availability) stay with the composition binding of inventory's
/// `MarkedCountAuthorityPort`, in retained order after this check. The
/// caller retains the queued source leases first
/// (`lockQueuedCommandAuthority`: `PC_LOCK_QUEUED_AUTHORITY_SHARE` plus the
/// organization/people locks); this fn only reads.
pub async fn require_queued_permission_authority(
    connection: &mut PgConnection,
    input: &QueuedPermissionAuthority<'_>,
    now: i64,
) -> Result<i64, PgTransactionError<BusinessError>> {
    require_queued_permission_authority_pre_version(connection, input, now).await?;
    queued_assignment_version(connection, input.assignment_id, input.company_id, input.user_id, input.role).await
}

/// Phase 1 of [`require_queued_permission_authority`]: scope
/// validation, the queued permission plan (step 1), and the shared
/// active-context revalidation (step 2) — **without** the version
/// stamp. Phased composition runs steps 6–7
/// (`super::queued_iam_authority`) after this phase and
/// [`queued_assignment_version`] last, reproducing retained TS
/// multi-failure precedence exactly; the combined fn above keeps
/// its landed plan → context → version order for existing callers.
pub async fn require_queued_permission_authority_pre_version(
    connection: &mut PgConnection,
    input: &QueuedPermissionAuthority<'_>,
    now: i64,
) -> Result<(), PgTransactionError<BusinessError>> {
    validate_queued_permission_scope(input)?;
    let session_id = input.authority.map(|authority| authority.session_id);
    let allowed: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(renumber(SQL_QUEUED_PERMISSION_AUTHORITY)))
        .bind(input.assignment_id)
        .bind(input.user_id)
        .bind(input.role)
        .bind(input.permission)
        .bind(input.user_id)
        .bind(session_id)
        .bind(input.queued_assignment_version)
        .bind(input.assignment_id)
        .bind(input.queued_assignment_version)
        .bind(input.company_id)
        .bind(input.branch_id)
        .bind(input.department_id)
        .fetch_one(&mut *connection)
        .await?;
    if !allowed {
        return Err(queued_changed("The original queued assignment or principal is no longer current."));
    }
    if let Some(authority) = input.authority {
        require_queued_work_context(
            connection,
            authority,
            input.assignment_id,
            input.user_id,
            input.role,
            input.company_id,
            now,
        )
        .await?;
    }
    Ok(())
}

/// Inputs of the retained `requireQueuedAccountAuthority(db, actor)`
/// account branch for one queued actor: the same actor facts the
/// permission branch binds, plus the captured IAM snapshot fields the
/// account plans bind (`identityVersion`, `roleRevision`,
/// `hrAppointmentVersion`, `emergencyUntil`, each `undefined` in TS when
/// absent → here `None`, leaving that plan predicate open). The entry
/// condition is exact: this fn is the permission-free branch — callers
/// that need a named permission use
/// [`require_queued_permission_authority`] instead.
#[derive(Clone, Copy, Debug)]
pub struct QueuedAccountAuthority<'a> {
    pub assignment_id: &'a str,
    pub user_id: &'a str,
    pub role: &'a str,
    pub company_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub authority: Option<QueuedWorkAuthority<'a>>,
    pub identity_version: Option<i64>,
    pub role_revision: Option<i64>,
    pub emergency_until: Option<i64>,
    pub hr_appointment_version: Option<i64>,
    pub queued_assignment_version: Option<i64>,
}

fn validate_queued_account_scope(input: &QueuedAccountAuthority<'_>) -> Result<(), BusinessError> {
    validate_queued_scope_ids(
        input.company_id,
        input.branch_id,
        input.department_id,
        input.user_id,
        input.assignment_id,
        input.authority.map(|authority| authority.session_id),
    )
}

/// Owner-local identity half of `requireQueuedAccountAuthority` (the
/// permission-free account branch of `requireQueuedCommandAuthority`),
/// executing the registered plan verbatim (renumbered) on the caller's
/// connection. The plan kind is selected by the exact retained entry
/// condition — `authority` present or not, then `hr_appointment_version`
/// defined or not:
///
/// | authority | hr version | plan |
/// |---|---|---|
/// | no | no | [`SQL_QUEUED_ACCOUNT_AUTHORITY`] |
/// | no | yes | [`SQL_QUEUED_ACCOUNT_HR`] |
/// | yes | no | [`SQL_QUEUED_ACCOUNT_AUTHORITY_CONTEXT`] |
/// | yes | yes | [`SQL_QUEUED_ACCOUNT_CONTEXT_HR`] |
///
/// Binds are the retained `currentAssignmentReadScope(actor,
/// 'workforce_actor_scope')` args followed by the shared tail
/// `[user_id, authority.session_id?, queued_assignment_version?,
/// assignment_id, queued_assignment_version?, company_id, branch_id?,
/// department_id?]`: scope `[assignment_id, user_id, role,
/// authority.assignment_version ?? queued_assignment_version? (×2),
/// role_revision? (×2), authority.session_id?, company_id, user_id,
/// identity_version?, company_id, user_id, identity_version?,
/// emergency_until? (×2)]`, then authority `[session_id, company_id,
/// user_id, assignment_id, revision, assignment_version]`, then HR
/// `[company_id, company_id, hr_appointment_version, user_id]`. Denied
/// is `403 QUEUED_AUTHORITY_CHANGED` ("The original queued assignment
/// or principal is no longer current."); the shared active-context and
/// assignment-version steps then run exactly as in
/// [`require_queued_permission_authority`] (same codes/messages).
/// The `loadIamAuthority` field-comparison step lives in
/// [`super::queued_iam_authority`] for the same pairing reason
/// documented above; the account plans bind the captured IAM fields
/// directly. The caller retains the queued source
/// leases first; this fn only reads.
pub async fn require_queued_account_authority(
    connection: &mut PgConnection,
    input: &QueuedAccountAuthority<'_>,
    now: i64,
) -> Result<i64, PgTransactionError<BusinessError>> {
    require_queued_account_authority_pre_version(connection, input, now).await?;
    queued_assignment_version(connection, input.assignment_id, input.company_id, input.user_id, input.role).await
}

/// Phase 1 of [`require_queued_account_authority`]: scope
/// validation, the selected queued account plan, and the shared
/// active-context revalidation — **without** the version stamp.
/// Phased composition runs steps 6–7
/// (`super::queued_iam_authority`, permission-free) after this
/// phase and [`queued_assignment_version`] last; the combined fn
/// above keeps its landed plan → context → version order.
pub async fn require_queued_account_authority_pre_version(
    connection: &mut PgConnection,
    input: &QueuedAccountAuthority<'_>,
    now: i64,
) -> Result<(), PgTransactionError<BusinessError>> {
    validate_queued_account_scope(input)?;
    let session_id = input.authority.map(|authority| authority.session_id);
    let version_fact = input
        .authority
        .map(|authority| authority.assignment_version)
        .or(input.queued_assignment_version);
    enum Bind<'a> {
        Text(Option<&'a str>),
        Int(Option<i64>),
    }
    use Bind::{Int, Text};
    let mut binds: Vec<Bind<'_>> = vec![
        Text(Some(input.assignment_id)),
        Text(Some(input.user_id)),
        Text(Some(input.role)),
        Int(version_fact),
        Int(version_fact),
        Int(input.role_revision),
        Int(input.role_revision),
        Text(session_id),
        Text(Some(input.company_id)),
        Text(Some(input.user_id)),
        Int(input.identity_version),
        Text(Some(input.company_id)),
        Text(Some(input.user_id)),
        Int(input.identity_version),
        Int(input.emergency_until),
        Int(input.emergency_until),
    ];
    if let Some(authority) = input.authority {
        binds.extend([
            Text(Some(authority.session_id)),
            Text(Some(input.company_id)),
            Text(Some(input.user_id)),
            Text(Some(input.assignment_id)),
            Int(Some(authority.revision)),
            Int(Some(authority.assignment_version)),
        ]);
    }
    if let Some(hr_version) = input.hr_appointment_version {
        binds.extend([
            Text(Some(input.company_id)),
            Text(Some(input.company_id)),
            Int(Some(hr_version)),
            Text(Some(input.user_id)),
        ]);
    }
    binds.extend([
        Text(Some(input.user_id)),
        Text(session_id),
        Int(input.queued_assignment_version),
        Text(Some(input.assignment_id)),
        Int(input.queued_assignment_version),
        Text(Some(input.company_id)),
        Text(input.branch_id),
        Text(input.department_id),
    ]);
    let sql = match (input.authority.is_some(), input.hr_appointment_version.is_some()) {
        (false, false) => SQL_QUEUED_ACCOUNT_AUTHORITY,
        (false, true) => SQL_QUEUED_ACCOUNT_HR,
        (true, false) => SQL_QUEUED_ACCOUNT_AUTHORITY_CONTEXT,
        (true, true) => SQL_QUEUED_ACCOUNT_CONTEXT_HR,
    };
    let mut query = sqlx::query(sqlx::AssertSqlSafe(renumber(sql)));
    for bind in binds {
        query = match bind {
            Text(value) => query.bind(value),
            Int(value) => query.bind(value),
        };
    }
    let allowed: bool = query.fetch_one(&mut *connection).await?.try_get("allowed")?;
    if !allowed {
        return Err(queued_changed("The original queued assignment or principal is no longer current."));
    }
    if let Some(authority) = input.authority {
        require_queued_work_context(
            connection,
            authority,
            input.assignment_id,
            input.user_id,
            input.role,
            input.company_id,
            now,
        )
        .await?;
    }
    Ok(())
}
pub const SQL_IAM_AUTHORITY_PLATFORM: &str = r#"WITH requested AS (
        SELECT ?::text company_id, ?::text user_id, ?::text role_id, ?::text session_id, ?::bigint observed_now
    ), member AS (
        SELECT m.*,i.enabled,i.observed_at,c.status connection_status FROM requested q
        JOIN iam_members m ON m.company_id=q.company_id AND m.user_id=q.user_id
        LEFT JOIN iam_identities i ON i.id=m.identity_id AND i.company_id=m.company_id
        LEFT JOIN iam_connections c ON c.id=m.connection_id AND c.company_id=m.company_id
    ), person AS (
        SELECT COALESCE((SELECT person_id FROM member), NULL::text) id FROM requested q
    ) SELECT
        (SELECT jsonb_build_object('id',r.id,'name',r.name,'companyId',r.company_id,
            'revision',r.published_revision,'builtIn',r.built_in,'permissions',v.permissions_json::jsonb,
            'grantablePermissions',v.grantable_json::jsonb,'scopes',v.scopes_json::jsonb,'status',r.status)
         FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id
            AND v.role_id=r.id AND v.revision=r.published_revision
         WHERE r.company_id IN ('*',q.company_id) AND r.id=q.role_id AND r.status='active' LIMIT 1) role,
        (SELECT to_jsonb(m) FROM member m) member,
        (SELECT id FROM person) person_id,
        COALESCE((SELECT jsonb_agg(m.user_id) FROM iam_members m
            WHERE m.company_id=q.company_id AND m.person_id=(SELECT id FROM person)), '[]'::jsonb) aliases,
        (SELECT jsonb_build_object('expires_at',expires_at) FROM iam_emergency_sessions
            WHERE session_id=q.session_id AND user_id=q.user_id AND company_id=q.company_id) emergency,
        NULL::jsonb hr_appointment
        FROM requested q"#;
pub const SQL_IAM_AUTHORITY_COMPANY: &str = r#"WITH requested AS (
        SELECT ?::text company_id, ?::text user_id, ?::text role_id, ?::text session_id, ?::bigint observed_now
    ), member AS (
        SELECT m.*,i.enabled,i.observed_at,c.status connection_status FROM requested q
        JOIN iam_members m ON m.company_id=q.company_id AND m.user_id=q.user_id
        LEFT JOIN iam_identities i ON i.id=m.identity_id AND i.company_id=m.company_id
        LEFT JOIN iam_connections c ON c.id=m.connection_id AND c.company_id=m.company_id
    ), person AS (
        SELECT COALESCE((SELECT person_id FROM member), CASE WHEN q.company_id <> 'platform' THEN
            (SELECT id FROM (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) hr_people
             WHERE company_id=q.company_id AND user_id=q.user_id AND merged_into_id IS NULL LIMIT 1)
        END) id FROM requested q
    ) SELECT
        (SELECT jsonb_build_object('id',r.id,'name',r.name,'companyId',r.company_id,
            'revision',r.published_revision,'builtIn',r.built_in,'permissions',v.permissions_json::jsonb,
            'grantablePermissions',v.grantable_json::jsonb,'scopes',v.scopes_json::jsonb,'status',r.status)
         FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id
            AND v.role_id=r.id AND v.revision=r.published_revision
         WHERE r.company_id IN ('*',q.company_id) AND r.id=q.role_id AND r.status='active' LIMIT 1) role,
        (SELECT to_jsonb(m) FROM member m) member,
        (SELECT id FROM person) person_id,
        COALESCE((SELECT jsonb_agg(m.user_id) FROM iam_members m
            WHERE m.company_id=q.company_id AND m.person_id=(SELECT id FROM person)), '[]'::jsonb) aliases,
        (SELECT jsonb_build_object('expires_at',expires_at) FROM iam_emergency_sessions
            WHERE session_id=q.session_id AND user_id=q.user_id AND company_id=q.company_id) emergency,
        (SELECT jsonb_build_object('version',s.version)
            FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s
            JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p
                ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL
            JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e
                ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active'
            WHERE q.company_id <> 'platform' AND s.company_id=q.company_id AND s.kind='hr'
                AND s.scope_id=q.company_id AND s.effective_at<=q.observed_now
                AND iam_same_person(p.user_id,q.user_id,s.company_id) LIMIT 1) hr_appointment
        FROM requested q"#;
pub const SQL_IAM_ASSIGNMENTS_PLATFORM: &str = r#"SELECT a.*,'platform' AS company_id,'platform' AS scope_kind,NULL AS scope_node_id,NULL AS branch_id,
                m.status identity_status,m.login_policy,m.person_id,m.connection_id,m.version identity_version,mp.group_id,mapping_group.name group_name,mp.connection_id mapping_connection_id,i.enabled directory_enabled,i.observed_at,c.status connection_status FROM platform_assignments a LEFT JOIN iam_members m ON m.user_id=a.user_id AND m.company_id=? LEFT JOIN iam_identities i ON i.id=m.identity_id LEFT JOIN iam_connections c ON c.id=m.connection_id LEFT JOIN iam_mappings mp ON a.source='directory' AND mp.id=a.source_id AND mp.company_id='platform' LEFT JOIN iam_groups mapping_group ON mapping_group.connection_id=mp.connection_id AND mapping_group.external_id=mp.group_id WHERE true AND (?::text IS NULL OR a.user_id=?) ORDER BY a.user_id,a.role"#;
pub const SQL_IAM_ASSIGNMENTS_COMPANY: &str = r#"SELECT a.*,
                m.status identity_status,m.login_policy,m.person_id,m.connection_id,m.version identity_version,mp.group_id,mapping_group.name group_name,mp.connection_id mapping_connection_id,i.enabled directory_enabled,i.observed_at,c.status connection_status FROM assignments a LEFT JOIN iam_members m ON m.user_id=a.user_id AND m.company_id=? LEFT JOIN iam_identities i ON i.id=m.identity_id LEFT JOIN iam_connections c ON c.id=m.connection_id LEFT JOIN iam_mappings mp ON a.source='directory' AND mp.id=a.source_id AND mp.company_id=a.company_id LEFT JOIN iam_groups mapping_group ON mapping_group.connection_id=mp.connection_id AND mapping_group.external_id=mp.group_id WHERE a.company_id=? AND (?::text IS NULL OR a.user_id=?) ORDER BY a.user_id,a.role"#;
pub const SQL_IAM_ASSIGNMENTS_SCOPED: &str = r#"SELECT a.*,
                m.status identity_status,m.login_policy,m.person_id,m.connection_id,m.version identity_version,mp.group_id,mapping_group.name group_name,mp.connection_id mapping_connection_id,i.enabled directory_enabled,i.observed_at,c.status connection_status FROM assignments a LEFT JOIN iam_members m ON m.user_id=a.user_id AND m.company_id=? LEFT JOIN iam_identities i ON i.id=m.identity_id LEFT JOIN iam_connections c ON c.id=m.connection_id LEFT JOIN iam_mappings mp ON a.source='directory' AND mp.id=a.source_id AND mp.company_id=a.company_id LEFT JOIN iam_groups mapping_group ON mapping_group.connection_id=mp.connection_id AND mapping_group.external_id=mp.group_id WHERE a.company_id=? AND (?::text IS NULL OR a.user_id=?) AND (a.scope_node_id=? OR a.scope_node_id IN (SELECT id FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE branch_id=? AND company_id=?)) ORDER BY a.user_id,a.role"#;
pub const SQL_STAFF_ACTIVE_PERSON: &str = r#"SELECT p.id person_id,p.user_id,p.legal_name,e.id engagement_id,e.version engagement_version,
  e.company_id,e.branch_id,e.department_id,e.worker_type,e.start_date,e.end_date,e.manager_person_id,e.level_id,l.name level_name,l.rank level_rank,l.level_number,e.position_id,pos.is_ceo,pos.roster_required,e.self_service_top_level
  FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
  LEFT JOIN (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id
  LEFT JOIN (SELECT "id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required" FROM organization_positions) pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1
  WHERE p.company_id=? AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL
  AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
  AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.user_id=p.user_id AND a.company_id=p.company_id
    AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=? AND a.valid_until>?) AND iam_same_person(p.user_id,?,p.company_id)"#;
pub const SQL_ACCOUNT_AUTHORITY_SNAPSHOT: &str = r#"WITH requested AS (
        SELECT ?::text company_id, ?::text user_id, ?::bigint observed_now, ?::text session_id, ?::bigint directory_cutoff
    ), revoked AS MATERIALIZED (
        SELECT EXISTS(SELECT 1 FROM requested q JOIN iam_revoked_sessions r
            ON r.company_id=q.company_id AND r.user_id=q.user_id AND r.session_id=q.session_id
            WHERE q.session_id IS NOT NULL) revoked
    ), readiness AS MATERIALIZED (
        SELECT r.revoked,(SELECT to_jsonb(c) FROM requested q JOIN iam_members m
            ON m.company_id=q.company_id AND m.user_id=q.user_id
            JOIN iam_connections c ON c.id=m.connection_id JOIN iam_identities i ON i.id=m.identity_id
            WHERE q.session_id IS NOT NULL AND NOT r.revoked AND m.status='active'
                AND m.login_policy='directory' AND c.status='active' AND i.observed_at<=q.directory_cutoff LIMIT 1) stale
        FROM revoked r
    ), grants AS MATERIALIZED (
        SELECT a.id,a.role,a.company_id,a.branch_id,a.modules_json::text modules_json,
            a.scope_kind,a.scope_node_id,a.version,a.valid_until,
            c.display_name company_name,n.display_name scope_name,b.display_name branch_name
        FROM requested q JOIN assignments a ON a.user_id=q.user_id AND a.company_id=q.company_id
        CROSS JOIN readiness ready
        JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) c ON c.id=a.company_id AND c.kind='company' AND c.status='active'
        LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n ON n.id=a.scope_node_id
        LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b ON b.id=n.branch_id AND b.id!=n.id
        WHERE (q.session_id IS NULL OR (NOT ready.revoked AND ready.stale IS NULL))
            AND a.revoked_at IS NULL
            AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
            AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
            AND a.valid_from<=q.observed_now AND a.valid_until>q.observed_now
            AND (a.scope_kind='holding' OR (n.company_id=a.company_id AND n.status='active'
                AND (n.branch_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b
                    WHERE b.id=n.branch_id AND b.company_id=a.company_id AND b.status='active'))))
    ) SELECT gate.revoked,gate.stale,COALESCE((SELECT jsonb_agg(to_jsonb(g) ORDER BY g.role,g.id) FROM grants g),'[]'::jsonb) grants,
        COALESCE((SELECT jsonb_agg(jsonb_build_object('id',r.id,'name',r.name,'companyId',r.company_id,
            'revision',r.published_revision,'builtIn',r.built_in,'permissions',v.permissions_json::jsonb,
            'grantablePermissions',v.grantable_json::jsonb,'scopes',v.scopes_json::jsonb,'status',r.status))
            FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id
                AND v.role_id=r.id AND v.revision=r.published_revision
            WHERE r.company_id IN ('*',q.company_id) AND r.status='active'
                AND r.id IN (SELECT role FROM grants)),'[]'::jsonb) roles FROM requested q CROSS JOIN readiness gate"#;
pub const SQL_ACTIVE_HOLDING: &str = r#"SELECT a.id,a.user_id,a.role,COALESCE(r.name,replace(a.role,'_',' ')) role_name,a.scope_kind,a.scope_node_id,
  CASE WHEN a.scope_kind='holding' THEN 'Company-wide' ELSE COALESCE(n.display_name,a.scope_node_id,'Unavailable scope') END scope_name,
  CASE WHEN a.scope_kind='holding' THEN 'Company-wide' WHEN a.scope_kind='branch' THEN COALESCE(n.display_name,a.scope_node_id,'Unavailable branch') ELSE COALESCE(b.display_name,n.display_name,a.scope_node_id,'Unavailable branch') END branch_name,
  a.source,a.valid_from,a.valid_until,a.version FROM assignments a
  LEFT JOIN LATERAL (SELECT r.name FROM iam_roles r WHERE r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active' ORDER BY (r.company_id=a.company_id) DESC LIMIT 1) r ON TRUE
  LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n ON n.id=a.scope_node_id AND n.company_id=a.company_id AND n.status='active'
  LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b ON b.id=CASE WHEN a.scope_kind='branch' THEN a.scope_node_id ELSE n.branch_id END AND b.company_id=a.company_id AND b.status='active'
  WHERE a.company_id=? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND iam_assignment_active(a.id,?) AND a.id=? LIMIT 1"#;
pub const SQL_ACTIVE_BRANCH: &str = r#"SELECT a.id,a.user_id,a.role,COALESCE(r.name,replace(a.role,'_',' ')) role_name,a.scope_kind,a.scope_node_id,
  CASE WHEN a.scope_kind='holding' THEN 'Company-wide' ELSE COALESCE(n.display_name,a.scope_node_id,'Unavailable scope') END scope_name,
  CASE WHEN a.scope_kind='holding' THEN 'Company-wide' WHEN a.scope_kind='branch' THEN COALESCE(n.display_name,a.scope_node_id,'Unavailable branch') ELSE COALESCE(b.display_name,n.display_name,a.scope_node_id,'Unavailable branch') END branch_name,
  a.source,a.valid_from,a.valid_until,a.version FROM assignments a
  LEFT JOIN LATERAL (SELECT r.name FROM iam_roles r WHERE r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active' ORDER BY (r.company_id=a.company_id) DESC LIMIT 1) r ON TRUE
  LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n ON n.id=a.scope_node_id AND n.company_id=a.company_id AND n.status='active'
  LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b ON b.id=CASE WHEN a.scope_kind='branch' THEN a.scope_node_id ELSE n.branch_id END AND b.company_id=a.company_id AND b.status='active'
  WHERE a.company_id=? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND iam_assignment_active(a.id,?) AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?) OR (a.scope_kind='department' AND a.scope_node_id IN (SELECT id FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE company_id=a.company_id AND branch_id=?))) AND a.id=? LIMIT 1"#;
pub const SQL_ACTIVE_DEPARTMENT: &str = r#"SELECT a.id,a.user_id,a.role,COALESCE(r.name,replace(a.role,'_',' ')) role_name,a.scope_kind,a.scope_node_id,
  CASE WHEN a.scope_kind='holding' THEN 'Company-wide' ELSE COALESCE(n.display_name,a.scope_node_id,'Unavailable scope') END scope_name,
  CASE WHEN a.scope_kind='holding' THEN 'Company-wide' WHEN a.scope_kind='branch' THEN COALESCE(n.display_name,a.scope_node_id,'Unavailable branch') ELSE COALESCE(b.display_name,n.display_name,a.scope_node_id,'Unavailable branch') END branch_name,
  a.source,a.valid_from,a.valid_until,a.version FROM assignments a
  LEFT JOIN LATERAL (SELECT r.name FROM iam_roles r WHERE r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active' ORDER BY (r.company_id=a.company_id) DESC LIMIT 1) r ON TRUE
  LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n ON n.id=a.scope_node_id AND n.company_id=a.company_id AND n.status='active'
  LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b ON b.id=CASE WHEN a.scope_kind='branch' THEN a.scope_node_id ELSE n.branch_id END AND b.company_id=a.company_id AND b.status='active'
  WHERE a.company_id=? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND iam_assignment_active(a.id,?) AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?) OR (a.scope_kind='department' AND a.scope_node_id=?)) AND a.id=? LIMIT 1"#;
pub const SQL_PENDING_HOLDING: &str = r#"SELECT i.id,i.campaign_id,i.assignment_id,i.assignment_version,i.user_id,i.role,i.scope_kind,i.scope_node_id,
  CASE WHEN i.scope_kind='holding' THEN 'Company-wide' ELSE COALESCE(n.display_name,i.scope_node_id,'Unavailable scope') END scope_name,
  CASE WHEN i.scope_kind='holding' THEN 'Company-wide' WHEN i.scope_kind='branch' THEN COALESCE(n.display_name,i.scope_node_id,'Unavailable branch') ELSE COALESCE(b.display_name,n.display_name,i.scope_node_id,'Unavailable branch') END branch_name,
  i.source,i.valid_until,i.decision,c.name campaign_name,c.status campaign_status,c.due_at campaign_due_at,c.version campaign_version,c.created_at campaign_created_at
  FROM iam_access_review_items i JOIN iam_access_review_campaigns c ON c.id=i.campaign_id AND c.company_id=i.company_id
  LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n ON n.id=i.scope_node_id AND n.company_id=i.company_id AND n.status='active'
  LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b ON b.id=CASE WHEN i.scope_kind='branch' THEN i.scope_node_id ELSE n.branch_id END AND b.company_id=i.company_id AND b.status='active'
  WHERE i.company_id=? AND i.decision='pending' AND c.status='open' AND i.id=? LIMIT 1"#;
pub const SQL_PENDING_BRANCH: &str = r#"SELECT i.id,i.campaign_id,i.assignment_id,i.assignment_version,i.user_id,i.role,i.scope_kind,i.scope_node_id,
  CASE WHEN i.scope_kind='holding' THEN 'Company-wide' ELSE COALESCE(n.display_name,i.scope_node_id,'Unavailable scope') END scope_name,
  CASE WHEN i.scope_kind='holding' THEN 'Company-wide' WHEN i.scope_kind='branch' THEN COALESCE(n.display_name,i.scope_node_id,'Unavailable branch') ELSE COALESCE(b.display_name,n.display_name,i.scope_node_id,'Unavailable branch') END branch_name,
  i.source,i.valid_until,i.decision,c.name campaign_name,c.status campaign_status,c.due_at campaign_due_at,c.version campaign_version,c.created_at campaign_created_at
  FROM iam_access_review_items i JOIN iam_access_review_campaigns c ON c.id=i.campaign_id AND c.company_id=i.company_id
  LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n ON n.id=i.scope_node_id AND n.company_id=i.company_id AND n.status='active'
  LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b ON b.id=CASE WHEN i.scope_kind='branch' THEN i.scope_node_id ELSE n.branch_id END AND b.company_id=i.company_id AND b.status='active'
  WHERE i.company_id=? AND i.decision='pending' AND c.status='open' AND (i.scope_kind='holding' OR (i.scope_kind='branch' AND i.scope_node_id=?) OR (i.scope_kind='department' AND i.scope_node_id IN (SELECT id FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE company_id=i.company_id AND branch_id=?))) AND i.id=? LIMIT 1"#;
pub const SQL_PENDING_DEPARTMENT: &str = r#"SELECT i.id,i.campaign_id,i.assignment_id,i.assignment_version,i.user_id,i.role,i.scope_kind,i.scope_node_id,
  CASE WHEN i.scope_kind='holding' THEN 'Company-wide' ELSE COALESCE(n.display_name,i.scope_node_id,'Unavailable scope') END scope_name,
  CASE WHEN i.scope_kind='holding' THEN 'Company-wide' WHEN i.scope_kind='branch' THEN COALESCE(n.display_name,i.scope_node_id,'Unavailable branch') ELSE COALESCE(b.display_name,n.display_name,i.scope_node_id,'Unavailable branch') END branch_name,
  i.source,i.valid_until,i.decision,c.name campaign_name,c.status campaign_status,c.due_at campaign_due_at,c.version campaign_version,c.created_at campaign_created_at
  FROM iam_access_review_items i JOIN iam_access_review_campaigns c ON c.id=i.campaign_id AND c.company_id=i.company_id
  LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n ON n.id=i.scope_node_id AND n.company_id=i.company_id AND n.status='active'
  LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b ON b.id=CASE WHEN i.scope_kind='branch' THEN i.scope_node_id ELSE n.branch_id END AND b.company_id=i.company_id AND b.status='active'
  WHERE i.company_id=? AND i.decision='pending' AND c.status='open' AND (i.scope_kind='holding' OR (i.scope_kind='branch' AND i.scope_node_id=?) OR (i.scope_kind='department' AND i.scope_node_id=?)) AND i.id=? LIMIT 1"#;
pub const SQL_PAYROLL_CANCELLATION_GRANT: &str = r#"SELECT 1 WHERE EXISTS(SELECT 1 FROM assignments a
  WHERE a.id=? AND a.company_id=? AND a.user_id=? AND a.role=? AND a.scope_kind='holding'
  AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
  AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
  AND iam_role_allows(a.role,a.company_id,'payroll.prepare')
  AND EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) c WHERE c.id=a.company_id AND c.status='active'))"#;
pub const SQL_PAYROLL_RECOVERY_GRANT: &str = r#"SELECT 1 WHERE EXISTS(SELECT 1 FROM assignments a WHERE a.id=? AND a.company_id=? AND a.user_id=? AND a.role=? AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,?))"#;
pub const SQL_PAYROLL_RECOVERY_GRANT_GUARD: &str = r#"EXISTS(SELECT 1 FROM assignments a WHERE a.id=? AND a.company_id=? AND a.user_id=? AND a.role=? AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,?))"#;
pub const SQL_PAYROLL_CANCELLATION_GRANT_GUARD: &str = r#"EXISTS(SELECT 1 FROM assignments a
  WHERE a.id=? AND a.company_id=? AND a.user_id=? AND a.role=? AND a.scope_kind='holding'
  AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
  AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
  AND iam_role_allows(a.role,a.company_id,'payroll.prepare')
  AND EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) c WHERE c.id=a.company_id AND c.status='active'))"#;
pub const SQL_EXEC_REPORT_TARGET_GUARD: &str = r#"EXISTS(SELECT 1 FROM assignments g JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) c ON c.id=g.company_id AND c.kind='company' AND c.status='active'
    JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.company_id=g.company_id AND p.user_id=g.user_id
    JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.company_id=p.company_id AND e.person_id=p.id JOIN (SELECT "id", "company_id", "code", "name", "rank", "active", "version", "created_at", "updated_at", "level_number" FROM staff_levels) l ON l.company_id=e.company_id AND l.id=e.level_id
    WHERE g.id=? AND g.company_id=? AND g.user_id=? AND g.role=? AND g.version=? AND g.scope_kind=? AND g.scope_node_id IS NOT DISTINCT FROM ?
      AND g.revoked_at IS NULL AND g.valid_from<=? AND g.valid_until>? AND iam_assignment_active(g.id,?) AND iam_principal_active(g.user_id,g.company_id,?)
      AND (g.scope_kind='holding' OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=g.scope_node_id AND n.company_id=g.company_id AND n.status='active'
        AND (n.branch_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b WHERE b.id=n.branch_id AND b.company_id=g.company_id AND b.status='active'))))
      AND l.active=1 AND l.level_number IN (1,2) AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')
      AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
      AND COALESCE((SELECT m.version FROM iam_members m WHERE m.company_id=g.company_id AND m.user_id=g.user_id),0)=?
      AND EXISTS(SELECT 1 FROM iam_roles r JOIN iam_role_revisions rv ON rv.company_id=r.company_id AND rv.role_id=r.id AND rv.revision=r.published_revision
        WHERE r.id=g.role AND r.company_id IN ('*',g.company_id) AND r.status='active' AND r.published_revision=? AND rv.scopes_json @> jsonb_build_array(?::text)
          AND rv.permissions_json @> '["executive.access","executive.report.create","executive.report.edit","executive.report.share"]'::jsonb))"#;
pub const SQL_WORKFLOW_CONTEXT_GUARD: &str = r#"EXISTS(SELECT 1 FROM active_work_contexts WHERE session_id=? AND company_id=? AND user_id=? AND assignment_id=? AND revision=? AND assignment_version=? AND expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#;
pub const SQL_WORKFLOW_ASSIGNMENT_VERSION_GUARD: &str = r#"EXISTS(SELECT 1 FROM assignments a WHERE a.id=? AND a.version=? AND a.user_id=? AND a.role=? AND a.company_id=?
         AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint
         AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?) OR (a.scope_kind='department' AND a.scope_node_id=?))
         AND EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) c WHERE c.id=a.company_id AND c.status='active')
         AND (a.scope_kind='holding' OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.status='active'
           AND (n.branch_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b WHERE b.id=n.branch_id AND b.company_id=a.company_id AND b.status='active')))))"#;
pub const SQL_WORKFLOW_ASSIGNMENT_GUARD: &str = r#"EXISTS(SELECT 1 FROM assignments WHERE id=? AND user_id=? AND role=? AND company_id=? AND (scope_kind='holding' OR (scope_kind='branch' AND scope_node_id=?::text) OR (scope_kind='department' AND scope_node_id=?::text)) AND revoked_at IS NULL AND valid_from<=(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_until>(floor(extract(epoch FROM clock_timestamp())*1000)::bigint))"#;
pub const SQL_CALENDAR_ACTIVE_RECIPIENTS: &str = r#"SELECT DISTINCT user_id FROM assignments WHERE company_id=? AND user_id = ANY(string_to_array(?::text,',')) AND revoked_at IS NULL AND iam_assignment_active(id,?) AND iam_principal_active(user_id,company_id,?)"#;
pub const SQL_SYSTEM_EVIDENCE_LOCK_IAM_REVIEW: &str = r#"SELECT version,status FROM iam_reviews WHERE id=$1 AND company_id=$2 FOR UPDATE"#;
pub const SQL_SYSTEM_EVIDENCE_LOCK_IAM_MIGRATION: &str = r#"SELECT version,status FROM iam_migrations WHERE id=$1 AND company_id=$2 FOR UPDATE"#;
pub const SQL_SYSTEM_EVIDENCE_LOCK_PEOPLE_PROVISION_OPERATION: &str = r#"SELECT version,status FROM people_provision_operations WHERE id=$1 AND company_id=$2 FOR UPDATE"#;
pub const SQL_SYSTEM_EVIDENCE_UPDATE_IAM_REVIEW: &str = r#"UPDATE iam_reviews SET version=version+1 WHERE id=$1 AND company_id=$2"#;
pub const SQL_SYSTEM_EVIDENCE_UPDATE_IAM_MIGRATION: &str = r#"UPDATE iam_migrations SET version=version+1 WHERE id=$1 AND company_id=$2"#;
pub const SQL_SYSTEM_EVIDENCE_UPDATE_PEOPLE_PROVISION_OPERATION: &str = r#"UPDATE people_provision_operations SET version=version+1,updated_at=$3 WHERE id=$1 AND company_id=$2"#;
pub const SQL_EXEC_ACTIVE_EVIDENCE_SEARCH: &str = r#"SELECT a.id,a.user_id,a.role,COALESCE(r.name,replace(a.role,'_',' ')) role_name,a.scope_kind,a.scope_node_id,
  CASE WHEN a.scope_kind='holding' THEN 'Company-wide' ELSE COALESCE(n.display_name,a.scope_node_id,'Unavailable scope') END scope_name,
  CASE WHEN a.scope_kind='holding' THEN 'Company-wide' WHEN a.scope_kind='branch' THEN COALESCE(n.display_name,a.scope_node_id,'Unavailable branch') ELSE COALESCE(b.display_name,n.display_name,a.scope_node_id,'Unavailable branch') END branch_name,
  a.source,a.valid_from,a.valid_until,a.version FROM assignments a
  LEFT JOIN LATERAL (SELECT r.name FROM iam_roles r WHERE r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active' ORDER BY (r.company_id=a.company_id) DESC LIMIT 1) r ON TRUE
  LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n ON n.id=a.scope_node_id AND n.company_id=a.company_id AND n.status='active'
  LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b ON b.id=CASE WHEN a.scope_kind='branch' THEN a.scope_node_id ELSE n.branch_id END AND b.company_id=a.company_id AND b.status='active'
  WHERE a.company_id=? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND iam_assignment_active(a.id,?) AND (?::int=0 OR (?::int=1 AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?) OR (a.scope_kind='department' AND a.scope_node_id IN (SELECT id FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE company_id=a.company_id AND branch_id=?)))) OR (?::int=2 AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?) OR (a.scope_kind='department' AND a.scope_node_id=?)))) AND (?::text IS NULL OR position(lower(?::text) in lower(concat_ws(' ',a.user_id,a.role,COALESCE(r.name,''),a.scope_kind,COALESCE(n.display_name,''),COALESCE(b.display_name,''),a.source)))>0) AND (?::text IS NULL OR (a.user_id>? OR (a.user_id=? AND (a.role>? OR (a.role=? AND a.id>?)))))
    ORDER BY a.user_id,a.role,a.id LIMIT ?"#;
pub const SQL_EXEC_PENDING_EVIDENCE_SEARCH: &str = r#"SELECT i.id,i.campaign_id,i.assignment_id,i.assignment_version,i.user_id,i.role,i.scope_kind,i.scope_node_id,
  CASE WHEN i.scope_kind='holding' THEN 'Company-wide' ELSE COALESCE(n.display_name,i.scope_node_id,'Unavailable scope') END scope_name,
  CASE WHEN i.scope_kind='holding' THEN 'Company-wide' WHEN i.scope_kind='branch' THEN COALESCE(n.display_name,i.scope_node_id,'Unavailable branch') ELSE COALESCE(b.display_name,n.display_name,i.scope_node_id,'Unavailable branch') END branch_name,
  i.source,i.valid_until,i.decision,c.name campaign_name,c.status campaign_status,c.due_at campaign_due_at,c.version campaign_version,c.created_at campaign_created_at
  FROM iam_access_review_items i JOIN iam_access_review_campaigns c ON c.id=i.campaign_id AND c.company_id=i.company_id
  LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n ON n.id=i.scope_node_id AND n.company_id=i.company_id AND n.status='active'
  LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b ON b.id=CASE WHEN i.scope_kind='branch' THEN i.scope_node_id ELSE n.branch_id END AND b.company_id=i.company_id AND b.status='active'
  WHERE i.company_id=? AND i.decision='pending' AND c.status='open' AND (?::int=0 OR (?::int=1 AND (i.scope_kind='holding' OR (i.scope_kind='branch' AND i.scope_node_id=?) OR (i.scope_kind='department' AND i.scope_node_id IN (SELECT id FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE company_id=i.company_id AND branch_id=?)))) OR (?::int=2 AND (i.scope_kind='holding' OR (i.scope_kind='branch' AND i.scope_node_id=?) OR (i.scope_kind='department' AND i.scope_node_id=?)))) AND (?::text IS NULL OR position(lower(?::text) in lower(concat_ws(' ',c.name,i.user_id,i.role,i.source,i.scope_kind,COALESCE(n.display_name,''),COALESCE(b.display_name,''))))>0) AND (?::bigint IS NULL OR (c.created_at<? OR (c.created_at=? AND i.id>?)))
    ORDER BY c.created_at DESC,i.id ASC LIMIT ?"#;
pub const SQL_BRANCH_COVERS_REVIEW: &str = r#"SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=$1 AND company_id=$2 AND branch_id=$3"#;
pub const SQL_UM_ATTACHMENT_COMPANIES: &str = r#"SELECT DISTINCT company_id FROM um_attachments ORDER BY company_id"#;
pub const SQL_WORKER_STARTUP_SUBJECT_OPTIONS: &str = r#"SELECT id,name,email FROM "user" WHERE id = ANY(string_to_array(?::text,',')) AND (?::text = '' OR position(lower(?::text) in lower(name||' '||email))>0) ORDER BY lower(name),id LIMIT 50"#;
pub const SQL_FINANCE_ATTACHMENT_REVIEW_GUARD: &str = r#"EXISTS(SELECT 1 FROM iam_reviews WHERE id=? AND company_id=? AND version=?)"#;
pub const SQL_FINANCE_ATTACHMENT_MIGRATION_GUARD: &str = r#"EXISTS(SELECT 1 FROM iam_migrations WHERE id=? AND company_id=? AND version=?)"#;
pub const SQL_PEOPLE_DIRECTORY_MEMBER_LINK_GUARD: &str = r#"EXISTS(SELECT 1 FROM assignments WHERE user_id=? AND company_id=? AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?) AND NOT EXISTS(SELECT 1 FROM (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) hr_people WHERE user_id=? AND company_id=? AND id!=? AND merged_into_id IS NULL)"#;
pub const SQL_GRANT_SCOPE_NODE: &str = r#"SELECT * FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=$1 AND company_id=$2 AND kind=$3 AND status='active'"#;
pub const SQL_ADMIN_WORKSPACE_ACTOR_SCOPE: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM assignments WHERE id=? AND company_id=? AND version=?)"#;
pub const SQL_ADMIN_WORKSPACE_ACTOR_SCOPE_HR: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id)) AND EXISTS(SELECT 1 FROM assignments WHERE id=? AND company_id=? AND version=?)"#;
pub const SQL_BETA_TEAM_INVITATION_ACTIVE: &str = r#"SELECT 1 FROM (SELECT "id", "email", "branch_id", "invited_by", "token_hash", "expires_at", "accepted_user_id", "accepted_at", "revoked_at", "created_at", "role" FROM beta_team_invitations) i JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b ON b.id=i.branch_id WHERE i.id=$1 AND b.company_id=$2 AND i.revoked_at IS NULL AND i.accepted_at IS NULL AND i.expires_at>$3"#;
pub const SQL_KNOWN_DIRECTORY_GROUP: &str = r#"SELECT 1 FROM iam_groups g JOIN iam_connections c ON c.id=g.connection_id WHERE c.company_id=$1 AND c.id=$2 AND g.external_id=$3"#;
pub const SQL_QUEUED_PERMISSION_AUTHORITY: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=queued_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,?)
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=queued_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=queued_scope.department_id)) AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions r WHERE r.company_id=queued_scope.company_id AND r.user_id=? AND r.session_id=?) AND (?::bigint IS NULL OR EXISTS(SELECT 1 FROM assignments a WHERE a.id=? AND a.version=?::bigint)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) queued_scope"#;
pub const SQL_QUEUED_ACCOUNT_AUTHORITY: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions r WHERE r.company_id=workforce_actor_scope.company_id AND r.user_id=? AND r.session_id=?) AND (?::bigint IS NULL OR EXISTS(SELECT 1 FROM assignments a WHERE a.id=? AND a.version=?::bigint)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope"#;
pub const SQL_QUEUED_ACCOUNT_AUTHORITY_CONTEXT: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions r WHERE r.company_id=workforce_actor_scope.company_id AND r.user_id=? AND r.session_id=?) AND (?::bigint IS NULL OR EXISTS(SELECT 1 FROM assignments a WHERE a.id=? AND a.version=?::bigint)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope"#;
pub const SQL_QUEUED_ACCOUNT_HR: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id)) AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions r WHERE r.company_id=workforce_actor_scope.company_id AND r.user_id=? AND r.session_id=?) AND (?::bigint IS NULL OR EXISTS(SELECT 1 FROM assignments a WHERE a.id=? AND a.version=?::bigint)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope"#;
pub const SQL_QUEUED_ACCOUNT_CONTEXT_HR: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id)) AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions r WHERE r.company_id=workforce_actor_scope.company_id AND r.user_id=? AND r.session_id=?) AND (?::bigint IS NULL OR EXISTS(SELECT 1 FROM assignments a WHERE a.id=? AND a.version=?::bigint)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope"#;
pub const SQL_ATTACHMENT_REVIEW_VERSION_STEP: &str = r#"UPDATE iam_reviews SET version=version+1 WHERE id=? AND version=?"#;
pub const SQL_ATTACHMENT_MIGRATION_VERSION_STEP: &str = r#"UPDATE iam_migrations SET version=version+1 WHERE id=? AND version=?"#;
pub const SQL_PMS_ASSIGNEE_SCOPE: &str = r#"SELECT 1 FROM assignments WHERE user_id=? AND company_id=? AND revoked_at IS NULL AND valid_from<=? AND valid_until>? AND (scope_kind='holding' OR (scope_kind='branch' AND scope_node_id=?))"#;
pub const SQL_MESSAGING_PEOPLE: &str = r#"SELECT DISTINCT a.user_id FROM assignments a WHERE a.company_id=? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? "#;
pub const SQL_MESSAGING_PEOPLE_TEAM: &str = r#"SELECT DISTINCT a.user_id FROM assignments a WHERE a.company_id=? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND EXISTS(SELECT 1 FROM messaging_team_members tm WHERE tm.team_id=? AND tm.user_id=a.user_id)"#;
pub const SQL_DIRECTORY_USER_EMAIL: &str = r#"SELECT id,email FROM "user" WHERE id=?"#;
pub const SQL_DIRECTORY_USER_ID_NAME_EMAIL: &str = r#"SELECT id,name,email FROM "user" WHERE id=?"#;
pub const SQL_USER_IDS_NAME_EMAIL_JSON: &str = r#"SELECT id,name,email FROM "user" WHERE id IN (SELECT jsonb_array_elements_text(?::jsonb)) ORDER BY name,id"#;
pub const SQL_PMS_COMMAND_RECIPIENTS: &str = r#"SELECT DISTINCT a.user_id id,COALESCE(h.legal_name,a.user_id) name FROM assignments a LEFT JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) h ON h.user_id=a.user_id AND h.company_id=a.company_id AND h.merged_into_id IS NULL WHERE a.company_id=? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?)) ORDER BY name"#;
pub const SQL_WORKER_STARTUP_SUBJECTS: &str = r#"SELECT DISTINCT a.user_id FROM assignments a WHERE a.company_id=? AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) ORDER BY a.user_id"#;
pub const SQL_ATTACHMENT_READ_LOCKS: &str = "LOCK TABLE iam_reviews,iam_migrations,iam_connections,iam_connection_previews,iam_mappings,iam_audit IN SHARE ROW EXCLUSIVE MODE";
pub const SQL_LEGAL_AI_ASSIGNMENT: &str = r#"SELECT 1 FROM assignments WHERE id=? AND user_id=? AND company_id=? AND role=?
    AND (?::bigint IS NULL OR version=?)
    AND (scope_kind='holding' OR scope_kind='branch' AND scope_node_id=? OR scope_kind='department' AND scope_node_id=?)
    AND iam_assignment_active(id,?) AND iam_principal_active(user_id,company_id,?)
    AND iam_role_allows(role,company_id,'legal.ai')"#;
pub const SQL_LEGAL_AI_CONTEXT: &str = r#"SELECT 1 FROM active_work_contexts WHERE session_id=? AND company_id=? AND user_id=?
    AND assignment_id=? AND revision=? AND assignment_version=? AND expires_at>?
    AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)"#;
pub const SQL_LEGAL_AI_LEASE: &str = "SELECT 1 FROM assignments WHERE id=? AND user_id=? AND revoked_at IS NULL AND valid_until>? AND valid_from<=?";
pub const SQL_LEGAL_AI_AFTER_GENERATION: &str = "SELECT 1 FROM assignments WHERE id=? AND user_id=? AND company_id=? AND role=? AND revoked_at IS NULL AND valid_from<=? AND valid_until>?";
pub const SQL_CALENDAR_COMMAND_AUTHORITY: &str = r#"SELECT 1 FROM assignments WHERE company_id=? AND user_id=? AND scope_kind='holding' AND iam_role_allows(role,company_id,'iam.directory.manage') AND iam_assignment_active(id,?) LIMIT 1"#;
pub const SQL_CALENDAR_SAME_PERSON: &str = r#"SELECT 1 WHERE iam_same_person(?,?,?)"#;
pub const SQL_ELIGIBLE_ROLE_USERS: &str = r#"SELECT DISTINCT user_id FROM assignments WHERE company_id=? AND iam_role_allows(role,company_id,'workflow.'||?) AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?
    AND (scope_kind='holding' OR (?='hr_admin' AND ((scope_kind='branch' AND scope_node_id=?) OR (scope_kind='department' AND scope_node_id=?)))) ORDER BY user_id"#;
pub const SQL_PLATFORM_REVOKED_SESSION: &str = "SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id='platform' AND user_id=?";
pub const SQL_PROVIDER_CONTEXT: &str =
    "SELECT user_id,assignment_id,revision,updated_at FROM admin_provider_contexts WHERE session_id=?";
pub const SQL_WORKSPACE_PREFERENCE: &str =
    "SELECT platform_assignment_id FROM account_workspace_preferences WHERE user_id=?";
pub const SQL_CONTEXT_RECEIPT: &str =
    "SELECT company_id,actor_id,request_hash,result FROM iam_receipts WHERE id=?";
pub const SQL_CONNECTION_ROUTE: &str =
    "SELECT * FROM iam_connection_routes WHERE connection_id=?";
pub const SQL_MFA_ENABLED: &str = "SELECT enabled FROM iam_mfa WHERE user_id=?";
pub const SQL_INVITATION_WAITING: &str =
    "SELECT id,invitation_id FROM account_invitation_delivery_jobs WHERE holding_id=? AND state='awaiting_approval' ORDER BY created_at LIMIT 100";
pub const SQL_DELIVERABLE_INVITATION: &str =
    "SELECT email,name,status,expires_at FROM account_invitations WHERE id=?";
pub const SQL_FRESH_MFA: &str =
    "SELECT 1 FROM iam_mfa_sessions f JOIN iam_mfa m ON m.user_id=f.user_id AND m.enabled=true JOIN session s ON s.id=f.session_id AND s.\"userId\"=f.user_id WHERE f.user_id=? AND f.session_id=? AND f.verified_at>? AND s.\"expiresAt\"::timestamptz>?::timestamptz";
/// Lock-aware account-preference session reads. The three `FOR SHARE` plans are
/// executed on the caller's own Control unit, so the parent-first lock order is
/// unchanged; the owner only pins the bytes and never opens a transaction.
pub const SQL_PREF_BINDING_PROBE: &str =
    "SELECT * FROM sso_session_bindings WHERE session_id=?";
pub const SQL_PREF_SESSION_SHARE: &str =
    "SELECT id FROM session WHERE id=? FOR SHARE";
pub const SQL_PREF_SESSION_IMAGE: &str =
    "SELECT \"userId\" user_id,\"expiresAt\" expires_at FROM session WHERE id=?";
pub const SQL_PREF_BINDING_SHARE: &str =
    "SELECT * FROM sso_session_bindings WHERE session_id=? FOR SHARE";
pub const SQL_PREF_PARENT_BINDING_SHARE: &str =
    "SELECT b.*,s.\"userId\" user_id,s.\"expiresAt\" expires_at\n    FROM sso_session_bindings b JOIN session s ON s.id=b.session_id WHERE b.session_id=? FOR SHARE OF b";
/// Cross-owner authorization-image reads used by the queued-command authority.
pub const SQL_WORKFLOW_ACTIVE_CONTEXT: &str =
    "SELECT revision,assignment_id,assignment_version FROM active_work_contexts WHERE session_id=? AND company_id=?";
pub const SQL_QUEUED_ASSIGNMENT_VERSION: &str =
    "SELECT version FROM assignments WHERE id=? AND company_id=? AND user_id=? AND role=?";
/// Access-diagnosis reads. The Control or Holding database is chosen by the
/// caller; the plan owns only the bytes and one bounded user-id bind.
pub const SQL_DIAGNOSIS_PLATFORM_ASSIGNMENTS: &str =
    "SELECT role,valid_from,valid_until,revoked_at FROM platform_assignments WHERE user_id=?";
pub const SQL_DIAGNOSIS_MEMBER_PROBE: &str =
    "SELECT 1 FROM assignments WHERE user_id=? LIMIT 1";
pub const SQL_DIAGNOSIS_ASSIGNMENTS: &str =
    "SELECT role,company_id,branch_id,scope_kind,scope_node_id,valid_from,valid_until,revoked_at FROM assignments WHERE user_id=?";
/// Project-worker startup subject reads. The caller supplies only the already
/// authorized Company/account (or Company/case) pair and executes the plan on
/// its own Holding unit; no membership is inferred from the bind values.
pub const SQL_WORKER_STARTUP_MEMBERS: &str =
    "SELECT a.* FROM assignments a WHERE a.company_id=? AND a.user_id=? AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) ORDER BY a.id";
pub const SQL_WORKER_STARTUP_LINKAGE: &str =
    "SELECT * FROM iam_members WHERE company_id=? AND user_id=? ORDER BY user_id";
pub const SQL_WORKER_STARTUP_RETAINED: &str =
    "SELECT * FROM assignments WHERE company_id=? AND user_id=? ORDER BY id";
pub const SQL_WORKER_STARTUP_EVIDENCE: &str =
    "SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id)::text image FROM iam_audit a WHERE a.company_id=? AND a.target_id=? AND a.action='people.lifecycle.applied'";
/// Assignment, group and protected-person read tails. The assertion-shaped
/// statements still execute through the caller's Workflow assertion writer on
/// its own open unit, preserving bind order, audit row and transaction.
pub const SQL_ASSIGNMENT_WORKFLOW_APPROVER: &str =
    "EXISTS(SELECT 1 FROM assignments WHERE company_id=? AND id=? AND iam_role_allows(role,company_id,'workflow.'||?) AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>? AND (scope_kind='holding' OR (scope_kind='branch' AND scope_node_id=?) OR (scope_kind='department' AND scope_node_id=?)))";
pub const SQL_ASSIGNMENT_LIFECYCLE_CLEARANCE: &str =
    "EXISTS(SELECT 1 FROM assignments WHERE company_id=? AND user_id=? AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (?::text IS NULL OR iam_role_allows(role,company_id,?)) AND (? NOT IN ('payroll','finance','directory') OR scope_kind='holding'))";
pub const SQL_PAYROLL_MAPPING_REVIEW: &str =
    "EXISTS(SELECT 1 FROM (SELECT \"id\", \"company_id\", \"pay_group_id\", \"chart_id\", \"accounts_json\", \"status\", \"version\", \"created_by\", \"approved_by\", \"created_at\", \"updated_at\" FROM hr_payroll_account_mappings) hr_payroll_account_mappings WHERE id=? AND company_id=? AND status='draft' AND version=? AND NOT iam_same_person(created_by,?,company_id))";
pub const SQL_PAYROLL_RUN_REVIEW: &str =
    "EXISTS(SELECT 1 FROM (SELECT \"id\", \"company_id\", \"pay_group_id\", \"country_pack_id\", \"period_start\", \"period_end\", \"pay_date\", \"currency\", \"mode\", \"status\", \"revision\", \"totals_json\", \"input_digest\", \"error_message\", \"version\", \"created_by\", \"approved_by\", \"posted_by\", \"created_at\", \"updated_at\", \"scope_engagement_id\", \"submitted_by\", \"submitted_digest\", \"submitted_at\", \"adjustment_of_run_id\" FROM hr_payroll_runs) hr_payroll_runs WHERE id=? AND company_id=? AND version=? AND status='in_review' AND submitted_by IS NOT NULL AND NOT iam_same_person(submitted_by,?,company_id) AND submitted_digest=input_digest AND input_digest IS NOT NULL)";
pub const SQL_PAYROLL_BATCH_REVIEW: &str =
    "EXISTS(SELECT 1 FROM (SELECT \"id\", \"company_id\", \"source_type\", \"source_id\", \"currency\", \"status\", \"format_code\", \"file_key\", \"file_checksum\", \"total_minor\", \"version\", \"created_by\", \"approved_by\", \"exported_at\", \"created_at\", \"updated_at\", \"bank_account_id\", \"retry_requested_by\" FROM hr_payment_batches) hr_payment_batches WHERE id=? AND company_id=? AND version=? AND status='draft' AND NOT iam_same_person(COALESCE(retry_requested_by,created_by),?,company_id))";
pub const SQL_UM_GROUP_TECHNOLOGY: &str =
    "SELECT 1 FROM um_groups WHERE company_id=$1 AND id=$2 AND NOT (definition->>'archived')::boolean AND um_person_in_unit($1,$3,definition->>'scopeNodeId')";
pub const SQL_UM_GROUP_LIFECYCLE: &str =
    "SELECT 1 FROM um_groups WHERE company_id=$1 AND id=$2 AND NOT (definition->>'archived')::boolean";
pub const SQL_PROTECTED_PERSON_OWNER: &str =
    "SELECT 1 FROM assignments a LEFT JOIN iam_members m ON m.company_id=a.company_id AND m.user_id=a.user_id WHERE a.company_id=? AND people_person_user(?,?,a.user_id) AND a.revoked_at IS NULL AND (a.role='holding_owner' OR m.login_policy='emergency')";
pub const SQL_PROTECTED_PERSON_GUARD: &str =
    "NOT people_person_user(?,?,?) AND NOT EXISTS(SELECT 1 FROM assignments a LEFT JOIN iam_members m ON m.company_id=a.company_id AND m.user_id=a.user_id WHERE a.company_id=? AND people_person_user(?,?,a.user_id) AND a.revoked_at IS NULL AND (a.role='holding_owner' OR m.login_policy='emergency'))";
/// r47 read-tail retirement: company-scoped assignment reads whose
/// TypeScript literals were deleted (POS lock read, PMS hospitality
/// roles). Each caller still opens its own unit, binds in the original
/// order, and executes the reply there; the FOR SHARE lock travels with
/// its statement.
pub const SQL_POS_ASSIGNMENT_LOCK: &str =
    "SELECT id FROM assignments WHERE id=? AND user_id=? AND company_id=? AND role=? AND revoked_at IS NULL AND valid_from<=? AND valid_until>? AND (scope_kind='holding' OR (scope_kind='branch' AND scope_node_id=?)) FOR SHARE";
pub const SQL_PMS_HOSPITALITY_ROLES: &str =
    "SELECT DISTINCT role,user_id FROM assignments WHERE company_id=? AND revoked_at IS NULL AND valid_from<=? AND valid_until>? AND (scope_kind='holding' OR (scope_kind='branch' AND scope_node_id=?))";
/// r36 read-tail retirement: complete fixed SELECTs whose TypeScript literals
/// were deleted. Each caller still opens its own unit, binds in the original
/// order, and executes the reply there; locks travel with their statement.
pub const SQL_MIGRATION_BATCH_LOCK: &str =
    "SELECT * FROM iam_migrations WHERE id=$1 AND company_id=$2 FOR UPDATE";
pub const SQL_FRESH_REVIEWED_CONNECTION: &str =
    "SELECT * FROM iam_connections WHERE id=$1 AND company_id=$2 AND status='active' AND last_sync_at>$3 FOR SHARE";
pub const SQL_RECOVERY_ADMINISTRATORS: &str =
    "SELECT m.user_id FROM iam_members m JOIN assignments a ON a.user_id=m.user_id AND a.company_id=m.company_id WHERE m.company_id=$1 AND m.login_policy='emergency' AND m.status='active' AND a.role='holding_owner' AND iam_assignment_active(a.id,$2)";
pub const SQL_PLATFORM_IDENTITY_PROBE: &str =
    "SELECT 1 FROM platform_assignments WHERE user_id=? AND revoked_at IS NULL";
pub const SQL_LIFECYCLE_PREVIEW_ASSIGNMENTS: &str =
    "SELECT a.id,a.role,a.source,a.version FROM assignments a WHERE a.company_id=? AND people_person_user(?, ?,a.user_id) AND a.revoked_at IS NULL ORDER BY a.id";
pub const SQL_LIFECYCLE_WORK_REVIEWS: &str =
    "SELECT id,reason,created_at FROM iam_reviews WHERE company_id=? AND status='pending' ";
pub const SQL_LIFECYCLE_ROLE_REVISION: &str =
    "SELECT r.published_revision,v.scopes_json FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.company_id IN ('*',$1) AND r.id=$2 AND r.status='active'";
pub const SQL_LIFECYCLE_CONNECTION_PROBE: &str =
    "SELECT 1 FROM iam_connections WHERE company_id=$1 AND id=$2 AND status='active' AND ($3='local' OR provider=$3)";
pub const SQL_TECHNOLOGY_CONNECTION_INVENTORY: &str =
    "SELECT c.version,s.inventory,s.write_enabled,s.tested_version,c.status FROM iam_connections c JOIN people_directory_state s ON s.connection_id=c.id WHERE c.id=$1 AND c.company_id=$2";
pub const SQL_TECHNOLOGY_DIRECTORY_MEMBERS: &str =
    "SELECT DISTINCT i.external_id FROM iam_identities i JOIN iam_members m ON m.identity_id=i.id AND m.user_id=i.user_id AND m.company_id=i.company_id WHERE i.connection_id=$1 AND m.company_id=$2 AND m.person_id=$3 AND m.status='active' ORDER BY i.external_id";
pub const SQL_TECHNOLOGY_OPERATOR_AUTHORITY: &str =
    "SELECT 1 FROM assignments WHERE id=$1 AND user_id=$2 AND company_id=$3 AND scope_kind='holding' AND iam_assignment_active(id,$4) AND iam_role_allows(role,company_id,'iam.directory.apply')";
pub const SQL_COMMERCIAL_SESSION_BINDING: &str =
    "SELECT b.parent_session_id FROM sso_session_bindings b WHERE b.session_id=$1\n      AND b.audience='admin' AND b.environment='development'";
pub const SQL_COMMERCIAL_PROVIDER_SELECTION: &str =
    "SELECT user_id,assignment_id FROM admin_provider_contexts WHERE session_id=$1";
pub const SQL_INDEPENDENT_REVIEW_LOCK: &str =
    "SELECT * FROM iam_reviews WHERE id=$1 AND company_id=$2 FOR UPDATE";
pub const SQL_ROLE_POLICY_LOCK: &str =
    "SELECT r.published_revision,v.grantable_json FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.id=$1 AND r.company_id IN ('*',$2) AND r.status='active' FOR SHARE OF r";
pub const SQL_ASSIGNMENT_ACTIVE_PROBE: &str =
    "SELECT iam_assignment_active(?,?) active";
pub const SQL_DIRECTORY_STATE_LOCK: &str =
    "SELECT * FROM people_directory_state WHERE connection_id=$1 FOR UPDATE";
pub const SQL_DIRECTORY_STATE: &str =
    "SELECT * FROM people_directory_state WHERE connection_id=$1";
/// Next Identity Access read-family retirement. Fixed SELECTs and the one
/// fixed commercial authority image keep their original bytes, bind order and
/// caller-owned unit; locks and dynamic table discriminators stay in TypeScript.
pub const SQL_MIGRATION_UNLINKED_IDENTITY: &str =
    "SELECT id FROM iam_identities WHERE id=$1 AND company_id=$2 AND connection_id=$3 AND enabled AND user_id IS NULL";
pub const SQL_TECHNOLOGY_PARENT_EXPIRY: &str =
    "SELECT valid_until FROM assignments WHERE id=$1";
pub const SQL_TECHNOLOGY_MEMBERSHIP_SOURCES: &str =
    "SELECT s.* FROM people_directory_membership_sources s JOIN iam_connections c ON c.id=s.connection_id WHERE c.company_id=$1 ORDER BY s.connection_id,s.group_id,s.member_id,s.source_id";
pub const SQL_TECHNOLOGY_DIRECTORY_CHILDREN: &str =
    "SELECT id,status,last_error FROM people_directory_operations WHERE provision_id=$1 ORDER BY id";
pub const SQL_COMMERCIAL_CURRENT_AUTHORITY: &str = r#"SELECT a.role,a.version,
        iam_assignment_active(a.id,$4) assignment_active,
        s."userId" AS user_id,p."userId" AS parent_user_id,s."expiresAt" AS expires_at,p."expiresAt" AS parent_expires_at,
        b.authenticated_at,b.absolute_expires_at,pb.authenticated_at AS parent_authenticated_at,pb.absolute_expires_at AS parent_absolute_expires_at,
        EXISTS(SELECT 1 FROM iam_revoked_sessions r WHERE r.company_id='platform' AND r.user_id=$2 AND r.session_id IN(s.id,p.id)) revoked,
        EXISTS(SELECT 1 FROM iam_mfa_sessions f JOIN iam_mfa m ON m.user_id=f.user_id AND m.enabled
          WHERE f.user_id=$2 AND f.session_id=s.id AND f.verified_at>$4-300000 AND f.verified_at<=$4) fresh_mfa
        FROM platform_assignments a JOIN session s ON s.id=$1 JOIN sso_session_bindings b ON b.session_id=s.id
        JOIN session p ON p.id=b.parent_session_id JOIN sso_session_bindings pb ON pb.session_id=p.id
        WHERE a.id=$3 AND a.user_id=$2 AND b.audience='admin' AND b.environment='development'
          AND pb.audience='account' AND pb.environment='development' AND pb.parent_session_id IS NULL"#;
pub const SQL_TRANSACTION_DIRECTORY_IDENTITY: &str =
    "SELECT i.enabled,i.observed_at,c.status FROM iam_identities i JOIN iam_connections c ON c.id=i.connection_id WHERE i.id=$1 AND i.user_id=$2 AND i.company_id=$3";
pub const SQL_TRANSACTION_RECEIPT: &str =
    "SELECT * FROM iam_receipts WHERE id=$1";
pub const SQL_TRANSACTION_RECEIPT_RECORD: &str =
    "INSERT INTO iam_receipts VALUES($1,$2,$3,$4,$5::jsonb,$6)";
pub const SQL_IAM_MIGRATIONS_PAGE: &str =
    "SELECT * FROM iam_migrations WHERE company_id=? ORDER BY created_at DESC LIMIT 100";
pub const SQL_IAM_RECENT_AUDIT: &str =
    "SELECT * FROM iam_audit WHERE company_id=? ORDER BY created_at DESC,id DESC LIMIT 100";
pub const SQL_LIFECYCLE_GPO_ACCOUNTS: &str =
    "SELECT DISTINCT m.person_id,i.connection_id,i.external_id\n    FROM iam_members m JOIN iam_identities i ON i.id=m.identity_id AND i.company_id=m.company_id AND i.user_id=m.user_id\n    WHERE m.company_id=? AND m.status='active' AND m.person_id IS NOT NULL AND i.enabled=true";
pub const SQL_DIRECTORY_PREVIEW_CONNECTION: &str =
    "SELECT * FROM iam_connections WHERE id=$1 AND company_id=$2";
pub const SQL_DIRECTORY_PREVIEW_LIFECYCLE: &str =
    "SELECT c.*,(people_case_active(c.id,$3) OR c.workflow='placement' AND c.status='completed' AND c.effective_at<=$3 AND EXISTS(SELECT 1 FROM people_applied_packages ap WHERE ap.company_id=c.company_id AND ap.person_id=c.person_id AND people_application_active(ap.id,$3))) active FROM people_lifecycle_cases c WHERE c.id=$1 AND c.company_id=$2";
pub const SQL_DIRECTORY_PREVIEW_VERIFIED_ACCOUNT: &str =
    "SELECT 1 FROM iam_identities i JOIN iam_members m ON m.identity_id=i.id AND m.user_id=i.user_id AND m.company_id=i.company_id WHERE i.connection_id=$1 AND i.external_id=$2 AND m.company_id=$3 AND m.person_id=$4 AND m.status='active'";
pub const SQL_DIRECTORY_PREVIEW_RELATED_CONNECTIONS: &str =
    "SELECT id,company_id FROM iam_connections WHERE config->>'authority'=$1";
pub const SQL_DIRECTORY_PREVIEW_PROTECTED_ACCOUNT: &str =
    "SELECT EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=$1 AND a.company_id=$2 AND a.role='holding_owner' AND iam_assignment_active(a.id,$3)) OR EXISTS(SELECT 1 FROM iam_members m WHERE m.user_id=$1 AND m.company_id=$2 AND m.login_policy='emergency' AND m.status='active') protected,iam_same_person($1,$4,$2) self";
pub const SQL_DIRECTORY_PREVIEW_COMPANIES: &str =
    "SELECT DISTINCT company_id FROM people_directory_operations WHERE status IN ('queued','retry','running','pending_review') ORDER BY company_id";
pub const SQL_SRC_ASSIGNMENTS: &str =
    "SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments";
pub const SQL_SRC_IAM_MEMBERS: &str =
    "SELECT \"company_id\",\"user_id\",\"principal_id\",\"person_id\",\"status\",\"login_policy\",\"connection_id\",\"identity_id\",\"version\",\"emergency_until\" FROM iam_members";
pub const SQL_SRC_GPO_RULES: &str =
    "SELECT \"id\",\"company_id\",\"target_kind\",\"target_id\",\"version\",\"revision\",\"connection_id\",\"gpo_id\",\"user_filter_group_id\",\"computer_target_ou_id\",\"active\",\"directory_config_status\",\"directory_config_error\",\"legacy_position_id\",\"last_actor_id\",\"last_reason\",\"updated_at\" FROM organization_gpo_rules";
pub const SQL_SRC_IAM_IDENTITIES: &str =
    "SELECT \"id\",\"company_id\",\"connection_id\",\"external_id\",\"username\",\"name\",\"email\",\"enabled\",\"groups_json\",\"observed_at\",\"user_id\",\"person_id\" FROM iam_identities";
pub const SQL_SRC_PD_OPERATIONS: &str =
    "SELECT \"id\",\"company_id\",\"connection_id\",\"connection_version\",\"state_version\",\"version\",\"status\",\"definition\",\"evidence\",\"review_id\",\"created_by\",\"assignment_id\",\"created_at\",\"updated_at\",\"attempts\",\"next_attempt_at\",\"last_error\",\"result\",\"approval_mode\",\"mfa_session_id\",\"steps\",\"provision_id\" FROM people_directory_operations";
pub const SQL_SRC_GPO_CLAIMS: &str =
    "SELECT \"connection_id\",\"group_id\",\"member_id\",\"source_id\",\"rule_id\",\"company_id\",\"position_id\",\"engagement_id\",\"person_id\",\"revision\",\"engagement_version\",\"gpo_id\",\"computer_target_ou_id\" FROM organization_gpo_membership_claims";
pub const SQL_SRC_PD_MEMBERSHIPS: &str =
    "SELECT \"connection_id\",\"group_id\",\"member_id\",\"source_id\",\"application_id\",\"created_at\" FROM people_directory_membership_sources";
pub const SQL_SRC_POSITION_POLICIES: &str =
    "SELECT \"company_id\",\"position_id\",\"version\",\"revision\",\"connection_id\",\"gpo_id\",\"user_filter_group_id\",\"computer_target_ou_id\",\"directory_config_status\",\"directory_config_error\",\"updated_at\" FROM position_gpo_policies";
pub const SQL_SRC_IAM_ROLES: &str =
    "SELECT \"company_id\",\"id\",\"name\",\"built_in\",\"published_revision\",\"status\" FROM iam_roles";
pub const SQL_SRC_IAM_ROLE_REVISIONS: &str =
    "SELECT \"company_id\",\"role_id\",\"revision\",\"permissions_json\",\"grantable_json\",\"scopes_json\",\"created_by\",\"created_at\" FROM iam_role_revisions";
pub const SQL_SRC_POSITION_JOBS: &str =
    "SELECT \"id\",\"company_id\",\"position_id\",\"person_id\",\"revision\",\"engagement_version\",\"connection_id\",\"gpo_id\",\"filter_group_id\",\"computer_target_ou_id\",\"desired_action\",\"status\",\"version\",\"attempts\",\"last_error\",\"directory_observed_at\",\"endpoint_observed_at\",\"created_at\",\"updated_at\",\"engagement_id\",\"account_id\",\"rule_id\",\"source_id\" FROM position_gpo_jobs";
pub const SQL_SRC_IAM_REVIEWS: &str =
    "SELECT id,company_id,status,version,reviewed_by FROM iam_reviews";
pub const SQL_GUARD_ASSIGNMENT_READ_HEAD: &str =
    "EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=";
pub const SQL_GUARD_ACTOR_SCOPE_BASE: &str =
    "EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint))";
pub const SQL_GUARD_ACTOR_SCOPE_AUTHORITY: &str =
    "EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";
pub const SQL_GUARD_MESSAGING_ACTIVE_ACCOUNT_HEAD: &str =
    "EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=";
pub const SQL_GUARD_SOCIAL_ASSIGNMENT_HEAD: &str =
    "EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=";
pub const SQL_GUARD_PMS_SOURCE_READABLE_HEAD: &str =
    "EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=";
pub const SQL_GUARD_ORG_CHANNEL_ASSIGNMENT: &str =
    "EXISTS(SELECT 1 FROM assignments oa WHERE oa.company_id=op.company_id AND oa.user_id=op.user_id AND oa.revoked_at IS NULL AND oa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND oa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";
pub const SQL_GUARD_REVOKED_SESSION_PROBE: &str =
    "SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?";
pub const SQL_GUARD_REVOKED_SESSION_PROBE_HEAD: &str =
    "SELECT 1 FROM iam_revoked_sessions WHERE session_id=";
pub const SQL_TAIL_R34_MEMBER_VERSION_CAST: &str =
    "SELECT version FROM iam_members WHERE company_id=?::text AND user_id=?::text";
pub const SQL_TAIL_R34_MEMBER_VERSION_PLAIN: &str =
    "SELECT version FROM iam_members WHERE company_id=? AND user_id=?";
pub const SQL_TAIL_R34_MEMBER_VERSION_GRANT: &str =
    "SELECT version FROM iam_members WHERE company_id=grant_row.company_id AND user_id=grant_row.user_id";
pub const SQL_TAIL_R34_MEMBER_VERSION_REPORT: &str =
    "SELECT m.version FROM iam_members m WHERE m.company_id=g.company_id AND m.user_id=g.user_id";
pub const SQL_TAIL_R34_MEMBER_VERSION_INTERP_HEAD: &str =
    "SELECT version FROM iam_members m WHERE m.company_id=";
pub const SQL_TAIL_R35_HR_SEAT_HEAD: &str = "SELECT 1";
pub const SQL_TAIL_R36_REVOKED_SESSION_HEAD: &str = "SELECT 1 FROM ";
pub const SQL_QUEUED_SOCIAL_ASSIGNMENT_EXISTS: &str = "EXISTS(SELECT 1 FROM assignments queued_assignment WHERE queued_assignment.id=((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->>'assignmentId') AND queued_assignment.user_id=((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->>'userId') AND queued_assignment.role=((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->>'role') AND queued_assignment.company_id=pending.company_id AND queued_assignment.version=(CASE WHEN ((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'queuedAssignmentVersion' ~ '^[0-9]{1,15}$' THEN (((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'queuedAssignmentVersion')::bigint END) AND iam_assignment_active(queued_assignment.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(queued_assignment.user_id,queued_assignment.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (queued_assignment.scope_kind='holding' OR queued_assignment.scope_kind='branch' AND queued_assignment.scope_node_id=((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->>'branchId') OR queued_assignment.scope_kind='department' AND queued_assignment.scope_node_id=((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->>'departmentId')) AND EXISTS(SELECT 1 FROM iam_roles queued_role WHERE queued_role.id=queued_assignment.role AND queued_role.company_id IN ('*',pending.company_id) AND queued_role.status='active' AND (((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'roleRevision' IS NULL OR queued_role.published_revision=(CASE WHEN ((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'roleRevision' ~ '^[0-9]{1,15}$' THEN (((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'roleRevision')::bigint END))))";
pub const SQL_QUEUED_SOCIAL_ACTIVE_CONTEXT_EXISTS: &str = "EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=(((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'authority')->>'sessionId') AND c.company_id=pending.company_id AND c.user_id=((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->>'userId') AND c.assignment_id=((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->>'assignmentId') AND c.revision=(CASE WHEN ((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'authority')->>'revision' ~ '^[0-9]{1,15}$' THEN (((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'authority')->>'revision')::bigint END) AND c.assignment_version=(CASE WHEN ((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'authority')->>'assignmentVersion' ~ '^[0-9]{1,15}$' THEN (((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'authority')->>'assignmentVersion')::bigint END) AND c.assignment_version=(CASE WHEN ((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'queuedAssignmentVersion' ~ '^[0-9]{1,15}$' THEN (((CASE WHEN pg_input_is_valid(pending.actor_json,'jsonb') THEN pending.actor_json::jsonb ELSE '{}'::jsonb END)->'iam')->>'queuedAssignmentVersion')::bigint END) AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";
/// Fixed probes and caller-lock reads shared by the IAM command, grant,
/// lifecycle, technology and directory transports. The caller still opens its
/// own unit; these rows only pin bytes, bind order and the original lock shape.
pub const SQL_SAME_PERSON_QUERY: &str = "SELECT iam_same_person($1,$2,$3) same";
pub const SQL_MEMBER_FOR_SHARE: &str =
    "SELECT * FROM iam_members WHERE company_id=$1 AND user_id=$2 FOR SHARE";
pub const SQL_ASSIGNMENT_ACTIVE_QUERY: &str =
    "SELECT iam_assignment_active($1,$2) ok";
pub const SQL_ROLE_ALLOWS_ALLOWED: &str =
    "SELECT iam_role_allows($1,$2,$3) allowed";
pub const SQL_ROLE_ALLOWS_OK: &str = "SELECT iam_role_allows($1,$2,$3) ok";
pub const SQL_EMERGENCY_MEMBER_PAIR: &str =
    "SELECT 1 FROM iam_members WHERE company_id=$1 AND user_id=$2 AND login_policy='emergency' AND status='active'";
pub const SQL_ROLE_LOCK: &str =
    "SELECT * FROM iam_roles WHERE company_id=$1 AND id=$2 FOR UPDATE";
pub const SQL_USER_ID_ATTRIBUTE: &str = "SELECT id FROM \"user\" WHERE id=?";
pub const SQL_REVOKED_SESSION_QUERY: &str =
    "SELECT 1 FROM iam_revoked_sessions WHERE session_id=$1 AND company_id=$2 AND user_id=$3";
pub const SQL_WORK_CONTEXT_LOCK: &str =
    "SELECT * FROM active_work_contexts WHERE session_id=$1 AND company_id=$2 FOR UPDATE";
pub const SQL_ACTIVE_IAM_ROLE_REVISION: &str =
    "SELECT 1 FROM iam_roles WHERE id=$1 AND company_id IN ('*',$2) AND status='active' AND published_revision=$3";
pub const SQL_TECHNOLOGY_ADVISORY_LOCK: &str =
    "SELECT pg_try_advisory_xact_lock(821039320) AS available";
pub const SQL_CONNECTION_LOOKUP: &str =
    "SELECT * FROM iam_connections WHERE company_id=? AND id=?";
pub const SQL_LIFECYCLE_GROUP_PROBE: &str =
    "SELECT 1 FROM iam_groups WHERE connection_id=$1 AND external_id=$2";
pub const SQL_LIFECYCLE_REVIEW_CASE_PROBE: &str =
    "SELECT 1 FROM iam_reviews WHERE company_id=$1 AND payload->>'caseId'=$2 AND status IN ('pending','approved')";
pub const SQL_LIFECYCLE_WORKER_AUTHORITY: &str =
    "SELECT 1 FROM assignments a WHERE a.id=$1 AND iam_assignment_active(a.id,$2) AND iam_role_allows(a.role,a.company_id,'people.manage')";
pub const SQL_RETIREMENT_CLEARANCE_OWNER: &str =
    "SELECT 1 FROM assignments a WHERE a.company_id=? AND a.user_id=? AND iam_assignment_active(a.id,?) AND (?::text IS NULL OR iam_role_allows(a.role,a.company_id,?)) AND (? NOT IN ('payroll','finance','directory') OR a.scope_kind='holding') LIMIT 1";
/// Fixed holding reads retired from `profile-membership`, `workflow-flow-routing-facts`
/// and `beta-access`. The cross-owner projections are expanded verbatim so the
/// caller executes one pinned statement on its open unit.
pub const PC_ACTIVE_HOLDING_PROFILE_MEMBER: &str = "pc_active_holding_profile_member";
pub const SQL_ACTIVE_HOLDING_PROFILE_MEMBER: &str = "SELECT 1 FROM assignments a JOIN (SELECT \"id\", \"kind\", \"slug\", \"display_name\", \"parent_id\", \"company_id\", \"branch_id\", \"status\", \"hierarchy_revision\" FROM organization_nodes) c ON c.id=a.company_id AND c.kind='company' AND c.status='active' WHERE a.user_id=? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND iam_assignment_active(a.id,?) AND iam_principal_active(a.user_id,a.company_id,?) LIMIT 1";
pub const PC_FLOW_ROUTING_MEMBERS: &str = "pc_flow_routing_members";
pub const SQL_FLOW_ROUTING_MEMBERS: &str = "SELECT DISTINCT a.user_id,COALESCE(p.legal_name,a.user_id) name FROM assignments a LEFT JOIN (SELECT \"id\", \"user_id\", \"company_id\", \"legal_name\", \"preferred_name\", \"email\", \"phone\", \"country_code\", \"status\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"merged_into_id\", \"work_email\", \"work_phone\" FROM hr_people) p ON p.company_id=a.company_id AND p.user_id=a.user_id AND p.merged_into_id IS NULL WHERE a.company_id=? AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=? AND a.valid_until>?";
pub const PC_BETA_ACCESS_POLICY: &str = "pc_beta_access_policy";
pub const SQL_BETA_ACCESS_POLICY: &str = "SELECT 1 FROM (SELECT \"company_id\", \"member_limit\", \"branch_limit\", \"ai_monthly_limit\", \"storage_bytes\", \"created_at\" FROM beta_policy) beta_policy WHERE company_id=?";
pub const PC_COMMERCIAL_SEAT_CANDIDATES: &str = "pc_commercial_seat_candidates";
pub const SQL_COMMERCIAL_SEAT_CANDIDATES: &str = "SELECT DISTINCT a.user_id FROM assignments a JOIN iam_roles r ON r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active' JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE a.scope_kind IN ('holding','branch','department') AND a.user_id !~* '^(system:|service:|platform:|bot:)' AND jsonb_array_length(v.permissions_json)>0 AND iam_assignment_active(a.id,?) AND iam_principal_active(a.user_id,a.company_id,?)";
pub const PC_ORGANIZATION_CHANGE_ASSIGNMENT_ACTIVE: &str = "pc_organization_change_assignment_active";
pub const SQL_ORGANIZATION_CHANGE_ASSIGNMENT_ACTIVE: &str = "SELECT 1 FROM assignments a JOIN (SELECT \"id\", \"kind\", \"slug\", \"display_name\", \"parent_id\", \"company_id\", \"branch_id\", \"status\", \"hierarchy_revision\" FROM organization_nodes) c ON c.id=a.company_id AND c.status='active' WHERE a.id=? AND a.user_id=? AND a.company_id=? AND a.role=? AND a.scope_kind='holding' AND a.revoked_at IS NULL AND iam_role_allows(a.role,a.company_id,'organization.manage') AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";
pub const PC_LOCK_IAM_REVIEWS_SHARE: &str = "pc_lock_iam_reviews_share";
pub const SQL_LOCK_IAM_REVIEWS_SHARE: &str = "LOCK TABLE iam_reviews IN SHARE MODE";
/// Caller-unit statement twins of the identity owner-write kinds
/// `w_lifecycle_revoke_case` / `w_lifecycle_revoke_case_pg` /
/// `w_79a0164b4d68`. Those kinds touch Holding-unit tables
/// (`assignments`, `people_lifecycle_grants`, `iam_reviews`
/// holding-write track), so the generic owner-write executor's
/// Control-unit transaction cannot run them; callers inside an
/// open Company unit plan and execute them there instead. SQL
/// literals mirror `identity_write_generated::generated_sql`.
pub const PC_LIFECYCLE_REVOKE_CASE_ASSIGNMENTS: &str = "pc_lifecycle_revoke_case_assignments";
pub const SQL_LIFECYCLE_REVOKE_CASE_ASSIGNMENTS: &str = "UPDATE assignments SET revoked_at=?,version=version+1 WHERE id IN (SELECT assignment_id FROM (SELECT \"id\", \"company_id\", \"case_id\", \"user_id\", \"grant_index\", \"definition\", \"review_id\", \"assignment_id\" FROM people_lifecycle_grants) people_lifecycle_grants WHERE case_id=?) AND revoked_at IS NULL";
pub const PC_LIFECYCLE_REVOKE_CASE_ASSIGNMENTS_PG: &str = "pc_lifecycle_revoke_case_assignments_pg";
pub const SQL_LIFECYCLE_REVOKE_CASE_ASSIGNMENTS_PG: &str = "UPDATE assignments SET revoked_at=$2,version=version+1 WHERE id IN (SELECT assignment_id FROM people_lifecycle_grants WHERE case_id=$1) AND revoked_at IS NULL";
pub const PC_IAM_REVIEW_INSERT: &str = "pc_iam_review_insert";
pub const SQL_IAM_REVIEW_INSERT: &str = "INSERT INTO iam_reviews(id,company_id,kind,payload,created_by,created_person,created_at,reason) VALUES($1,$2,$3,$4,$5,$6,$7,$8)";
/// Caller-unit statement twins of the remaining Holding-unit worker
/// effect kinds (`w_e02e16d099d9`, `w_39048208fdaf`,
/// `w_worker_effect_revoke`, `w_worker_effect_revoke_cutoff`,
/// `w_3ee473c1b14f`, `w_lifecycle_fail_review_case`); SQL literals
/// mirror `identity_write_generated::generated_sql` verbatim.
pub const PC_LIFECYCLE_WORKER_REVOKE_ASSIGNMENTS: &str = "pc_lifecycle_worker_revoke_assignments";
pub const SQL_LIFECYCLE_WORKER_REVOKE_ASSIGNMENTS: &str = "UPDATE assignments SET revoked_at=$3,version=version+1 WHERE company_id=$1 AND people_person_user($1,$2,user_id) AND revoked_at IS NULL";
pub const PC_LIFECYCLE_WORKER_CLEAR_ACTIVE_CONTEXTS: &str = "pc_lifecycle_worker_clear_active_contexts";
pub const SQL_LIFECYCLE_WORKER_CLEAR_ACTIVE_CONTEXTS: &str = "UPDATE active_work_contexts SET assignment_id=NULL,assignment_version=NULL,revision=revision+1 WHERE company_id=$1 AND people_person_user($1,$2,user_id)";
pub const PC_LIFECYCLE_WORKER_REVOKE_CASE_ASSIGNMENTS: &str = "pc_lifecycle_worker_revoke_case_assignments";
pub const SQL_LIFECYCLE_WORKER_REVOKE_CASE_ASSIGNMENTS: &str = "UPDATE assignments SET revoked_at=$3,version=version+1 WHERE company_id=$1 AND source='lifecycle' AND source_id IN (SELECT g.id FROM (SELECT \"id\", \"company_id\", \"case_id\", \"user_id\", \"grant_index\", \"definition\", \"review_id\", \"assignment_id\" FROM people_lifecycle_grants) g JOIN (SELECT \"id\", \"company_id\", \"person_id\", \"engagement_id\", \"kind\", \"status\", \"version\", \"effective_at\", \"package_id\", \"package_revision\", \"attempts\", \"next_attempt_at\", \"last_error\", \"definition\", \"review_snapshot\", \"authorizing_assignment_id\", \"created_by\", \"updated_at\", \"departure_reason\", \"workflow\" FROM people_lifecycle_cases) c ON c.id=g.case_id WHERE c.company_id=$1 AND c.person_id=$2 AND c.id<>$4 AND c.effective_at<=$3) AND revoked_at IS NULL";
pub const PC_LIFECYCLE_WORKER_REVOKE_CUTOFF: &str = "pc_lifecycle_worker_revoke_cutoff";
pub const SQL_LIFECYCLE_WORKER_REVOKE_CUTOFF: &str = "UPDATE assignments SET revoked_at=$3,version=version+1 WHERE company_id=$1 AND people_person_user($1,$2,user_id) AND revoked_at IS NULL AND NOT EXISTS (SELECT 1 FROM (SELECT \"id\", \"company_id\", \"case_id\", \"user_id\", \"grant_index\", \"definition\", \"review_id\", \"assignment_id\" FROM people_lifecycle_grants) g WHERE g.case_id=$4 AND g.assignment_id=assignments.id) AND EXISTS(SELECT 1 FROM (SELECT \"company_id\", \"person_id\", \"case_id\", \"effective_at\", \"cancelled_at\", \"restored_at\" FROM people_access_cutoffs) x WHERE x.company_id=$1 AND x.person_id=$2 AND x.effective_at<=$3 AND x.cancelled_at IS NULL AND x.restored_at IS NULL)";
pub const PC_LIFECYCLE_APPLIED_AUDIT_INSERT: &str = "pc_lifecycle_applied_audit_insert";
pub const SQL_LIFECYCLE_APPLIED_AUDIT_INSERT: &str = "INSERT INTO iam_audit VALUES($1,$2,'system:people-lifecycle','system:people-lifecycle','people.lifecycle.applied',$3,$4,$5)";
pub const PC_LIFECYCLE_FAIL_REVIEW_CASE: &str = "pc_lifecycle_fail_review_case";
pub const SQL_LIFECYCLE_FAIL_REVIEW_CASE: &str = "UPDATE iam_reviews SET status='failed',version=version+1 WHERE id IN (SELECT review_id FROM (SELECT \"id\", \"company_id\", \"case_id\", \"user_id\", \"grant_index\", \"definition\", \"review_id\", \"assignment_id\" FROM people_lifecycle_grants) people_lifecycle_grants WHERE case_id=?) AND status='pending'";
/// Caller-unit statement twin of the identity owner-write kind
/// `w_ae6018c55c7e` (`clearPublishedWorkSelections`). That kind touches
/// Holding-unit tables (`active_work_contexts`, `assignments`), so the
/// generic owner-write executor's Control-unit transaction cannot run
/// it; callers inside an open Company unit plan and execute it there
/// instead. SQL literal mirrors `identity_write_generated::generated_sql`.
pub const PC_IAM_CLEAR_PUBLISHED_WORK_SELECTIONS: &str = "pc_iam_clear_published_work_selections";
pub const SQL_IAM_CLEAR_PUBLISHED_WORK_SELECTIONS: &str = "UPDATE active_work_contexts SET assignment_id=NULL,assignment_version=NULL,revision=revision+1 WHERE company_id=$1 AND assignment_id IN (SELECT id FROM assignments WHERE role=$2 AND company_id=$1)";

pub const PC_CURRENT_ASSIGNMENT_POLICY: &str = "pc_current_assignment_policy";
pub const SQL_CURRENT_ASSIGNMENT_POLICY: &str = "SELECT a.role,a.modules_json, COALESCE((SELECT v.permissions_json FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active' ORDER BY (r.company_id=a.company_id) DESC LIMIT 1),'[]'::jsonb)::text role_permissions, COALESCE((SELECT jsonb_agg(p.id) FROM iam_permissions p WHERE iam_role_allows(a.role,a.company_id,p.id)),'[]'::jsonb)::text permissions FROM assignments a WHERE a.id=? AND a.company_id=? AND a.user_id=? AND a.role=? AND iam_assignment_active(a.id,?) AND iam_principal_active(a.user_id,a.company_id,?) AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=? OR a.scope_kind='department' AND a.scope_node_id=?) FOR SHARE OF a";
pub const PC_STAFF_TASK_CONFIGURE_GUARD: &str = "pc_staff_task_configure_guard";
pub const SQL_STAFF_TASK_CONFIGURE_GUARD: &str = "EXISTS(SELECT 1 FROM (SELECT \"id\", \"company_id\", \"branch_id\", \"department_id\", \"title\", \"description\", \"creator_user_id\", \"assignee_user_id\", \"due_at\", \"project_id\", \"completion_note\", \"start_approvers_json\", \"completion_approvers_json\", \"state\", \"blocked_reason\", \"revision\", \"version\", \"template_id\", \"template_version\", \"schedule_id\", \"occurrence_at\", \"created_at\", \"updated_at\" FROM staff_tasks) t LEFT JOIN staff_projects p ON p.id=t.project_id AND p.company_id=t.company_id WHERE t.id=? AND t.company_id=? AND (iam_same_person(t.creator_user_id,?,t.company_id) OR iam_same_person(p.owner_user_id,?,t.company_id)))";
pub const PC_COLLABORATION_HOME_PERSON_GUARD: &str = "pc_collaboration_home_person_guard";
pub const SQL_COLLABORATION_HOME_PERSON_GUARD: &str = "EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=? AND a.company_id=? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND (CASE WHEN ?::text IS NOT NULL THEN a.scope_kind='department' AND a.scope_node_id=? WHEN ?::text IS NOT NULL THEN a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?) OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=?)) ELSE TRUE END))";
pub const PC_DIRECTORY_ASSIGNMENT_FACTS: &str = "pc_directory_assignment_facts";
pub const SQL_DIRECTORY_ASSIGNMENT_FACTS: &str = "SELECT 1 FROM assignments a JOIN (SELECT \"id\", \"kind\", \"slug\", \"display_name\", \"parent_id\", \"company_id\", \"branch_id\", \"status\", \"hierarchy_revision\" FROM organization_nodes) c ON c.id=a.company_id AND c.kind='company' AND c.status='active' WHERE a.id=? AND a.user_id=? AND a.role=? AND a.company_id=? AND a.scope_kind=? AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=? AND a.valid_until>?";
pub const PC_ACCESS_REVIEW_ALERT_AUTHORITY: &str = "pc_access_review_alert_authority";
pub const SQL_ACCESS_REVIEW_ALERT_AUTHORITY: &str = "SELECT 1 FROM iam_access_review_campaigns c JOIN assignments a ON a.company_id=c.company_id AND a.user_id=? WHERE c.id=? AND c.company_id=? AND a.scope_kind='holding' AND a.revoked_at IS NULL AND iam_assignment_active(a.id,?) AND iam_role_allows(a.role,a.company_id,'iam.review') LIMIT 1";
pub const PC_INVITATION_REVIEW_STATUS: &str = "pc_invitation_review_status";
pub const SQL_INVITATION_REVIEW_STATUS: &str = "SELECT status FROM iam_reviews WHERE kind='invitation.authorize' AND payload->>'invitationId'=? ORDER BY created_at DESC LIMIT 1";
pub const PC_DIRECTORY_FIELD_STATE: &str = "pc_directory_field_state";
pub const SQL_DIRECTORY_FIELD_STATE: &str = "SELECT s.*,c.version connection_version FROM people_directory_state s JOIN iam_connections c ON c.id=s.connection_id WHERE s.connection_id=$1 AND s.company_id=$2 AND c.status='active'";
pub const PC_DIRECTORY_FIELD_IDENTITIES: &str = "pc_directory_field_identities";
pub const SQL_DIRECTORY_FIELD_IDENTITIES: &str = "SELECT i.* FROM iam_identities i WHERE i.connection_id=$1 AND i.company_id=$2 AND i.user_id IS NOT NULL AND people_person_user($2,$3,i.user_id) AND EXISTS(SELECT 1 FROM iam_members m WHERE m.company_id=i.company_id AND m.user_id=i.user_id AND m.identity_id=i.id AND m.status='active')";







/// Fixed IAM probe, row-lock and caller-unit transaction statements. Lock and
/// transaction-control bytes stay pinned here; the caller executes each reply on
/// its own connected unit, so transaction boundaries and lock order do not move.
pub const SQL_MIGRATION_MFA_PROBE: &str =
    "SELECT 1 FROM iam_mfa m JOIN account a ON a.\"userId\"=m.user_id WHERE m.user_id=? AND m.enabled AND a.\"providerId\"='credential' AND a.password IS NOT NULL";
pub const SQL_PROTECTED_MIGRATION_IDENTITY: &str =
    "SELECT 1 FROM iam_members WHERE company_id=$1 AND user_id=$2 AND (login_policy IN ('emergency','directory') OR status!='active')";
pub const SQL_MIGRATION_IDENTITY_LOCK: &str =
    "SELECT * FROM iam_identities WHERE id=$1 AND company_id=$2 AND connection_id=$3 AND enabled AND user_id IS NULL FOR UPDATE";
pub const SQL_MFA_ENABLED_PROBE: &str =
    "SELECT 1 FROM iam_mfa WHERE user_id=? AND enabled";
pub const SQL_SESSION_EXISTS: &str =
    "SELECT 1 FROM session WHERE id=? AND \"userId\"=?";
pub const SQL_POLICY_GRANT_REVIEW_PROBE: &str =
    "SELECT 1 FROM iam_reviews WHERE id=? AND company_id=? AND kind='policy.grant'";
pub const SQL_PENDING_INVITATION_PROBE: &str =
    "SELECT 1 FROM account_invitations WHERE id=? AND company_id=? AND status='pending' AND expires_at>?";
pub const SQL_SESSION_IDS_BY_USER: &str = "SELECT id FROM session WHERE \"userId\"=?";
pub const SQL_SUSPENDED_MEMBER_PROBE: &str =
    "SELECT * FROM iam_members WHERE company_id=$1 AND user_id=$2 AND status='suspended' AND version=$3";
pub const SQL_MEMBER_LOCK: &str =
    "SELECT * FROM iam_members WHERE company_id=$1 AND user_id=$2 FOR UPDATE";
pub const SQL_GRANT_PARENT_GRANTABLE: &str =
    "SELECT v.grantable_json FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.id=$1 AND r.company_id IN ('*',$2) AND r.status='active'";
pub const SQL_GRANT_TARGET_MEMBER: &str =
    "SELECT status,login_policy FROM iam_members WHERE company_id=$1 AND user_id=$2";
pub const SQL_PUBLISHED_ROLE_GRANT: &str =
    "SELECT r.*,v.permissions_json,v.grantable_json,v.scopes_json FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.company_id IN ('*',$1) AND r.id=$2 AND r.status='active'";
pub const SQL_GRANT_MODULE_PERMISSIONS: &str =
    "SELECT v.permissions_json FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.id=$1 AND r.company_id IN ('*',$2)";
pub const SQL_LIFECYCLE_DIRECTORY_GUARD: &str =
    "?::text IS NULL OR EXISTS(SELECT 1 FROM assignments WHERE company_id=? AND user_id=? AND scope_kind='holding' AND iam_role_allows(role,company_id,'iam.directory.manage') AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint))";
pub const SQL_BEGIN_SERIALIZABLE: &str = "BEGIN ISOLATION LEVEL SERIALIZABLE";
pub const SQL_BEGIN_REPEATABLE_READ_ONLY: &str =
    "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY";
pub const SQL_COMMIT: &str = "COMMIT";
pub const SQL_ROLLBACK: &str = "ROLLBACK";
/// Closed platform/company variants of the residual table-discriminator
/// statements, plus JSON-array binds for the directory preview lists. Each
/// variant is one pinned owner statement; the caller selects only the kind.
pub const SQL_ASSIGNMENT_LOCK_COMPANY: &str =
    "SELECT * FROM assignments WHERE id=$1 AND company_id=$2 FOR UPDATE";
pub const SQL_ASSIGNMENT_LOCK_PLATFORM: &str =
    "SELECT * FROM platform_assignments WHERE id=$1 FOR UPDATE";
pub const SQL_RECOVERY_ADMIN_COMPANY: &str =
    "SELECT 1 FROM iam_members m JOIN assignments a ON a.user_id=m.user_id WHERE m.company_id=$1 AND m.user_id!=$2 AND m.login_policy='emergency' AND m.status='active' AND a.role=$3 AND iam_assignment_active(a.id,$4) AND a.company_id=m.company_id";
pub const SQL_RECOVERY_ADMIN_PLATFORM: &str =
    "SELECT 1 FROM iam_members m JOIN platform_assignments a ON a.user_id=m.user_id WHERE m.company_id=$1 AND m.user_id!=$2 AND m.login_policy='emergency' AND m.status='active' AND a.role=$3 AND iam_assignment_active(a.id,$4)";
pub const SQL_ADMIN_LOCK_COMPANY: &str =
    "SELECT id FROM assignments WHERE role=$1 AND user_id!=$2 AND iam_assignment_active(id,$3) AND company_id=$4 FOR UPDATE";
pub const SQL_ADMIN_LOCK_PLATFORM: &str =
    "SELECT id FROM platform_assignments WHERE role=$1 AND user_id!=$2 AND iam_assignment_active(id,$3) FOR UPDATE";
pub const SQL_REVOKE_ASSIGNMENT_COMPANY: &str =
    "UPDATE assignments SET revoked_at=$1,version=version+1 WHERE id=$2";
pub const SQL_REVOKE_ASSIGNMENT_PLATFORM: &str =
    "UPDATE platform_assignments SET revoked_at=$1,version=version+1 WHERE id=$2";
pub const SQL_PROPOSER_AUTHORITY_COMPANY: &str =
    "SELECT a.role,v.grantable_json FROM assignments a JOIN iam_roles r ON r.id=a.role AND r.company_id IN ('*',$2) AND r.status='active' JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE a.id=$1 AND a.user_id=$3 AND iam_assignment_active(a.id,$4) AND iam_principal_active(a.user_id,$2,$4)";
pub const SQL_PROPOSER_AUTHORITY_PLATFORM: &str =
    "SELECT a.role,v.grantable_json FROM platform_assignments a JOIN iam_roles r ON r.id=a.role AND r.company_id IN ('*',$2) AND r.status='active' JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE a.id=$1 AND a.user_id=$3 AND iam_assignment_active(a.id,$4) AND iam_principal_active(a.user_id,$2,$4)";
pub const SQL_REVIEWER_AFFECTED_COMPANY: &str =
    "SELECT 1 FROM assignments WHERE role=$1 AND iam_assignment_active(id,$2) AND iam_same_person(user_id,$3,$4) AND company_id=$4";
pub const SQL_REVIEWER_AFFECTED_PLATFORM: &str =
    "SELECT 1 FROM platform_assignments WHERE role=$1 AND iam_assignment_active(id,$2) AND iam_same_person(user_id,$3,$4)";
pub const SQL_INVALIDATE_ROLE_COMPANY: &str =
    "UPDATE assignments SET version=version+1 WHERE role=$1 AND company_id=$2";
pub const SQL_INVALIDATE_ROLE_PLATFORM: &str =
    "UPDATE platform_assignments SET version=version+1 WHERE role=$1";
pub const SQL_TRANSACTION_ASSIGNMENT_COMPANY: &str =
    "SELECT * FROM assignments WHERE id=$1 AND user_id=$2 AND company_id=$3 FOR SHARE";
pub const SQL_TRANSACTION_ASSIGNMENT_PLATFORM: &str =
    "SELECT * FROM platform_assignments WHERE id=$1 AND user_id=$2 FOR SHARE";
pub const SQL_RECOVERY_AUTHORITY_COMPANY: &str =
    "SELECT 1 FROM iam_members m JOIN assignments a ON a.user_id=m.user_id AND a.company_id=m.company_id WHERE m.company_id=$1 AND m.status='active' AND m.login_policy='emergency' AND a.role=$2 AND iam_assignment_active(a.id,$3) LIMIT 1";
pub const SQL_RECOVERY_AUTHORITY_PLATFORM: &str =
    "SELECT 1 FROM iam_members m JOIN platform_assignments a ON a.user_id=m.user_id WHERE m.company_id=$1 AND m.status='active' AND m.login_policy='emergency' AND a.role=$2 AND iam_assignment_active(a.id,$3) LIMIT 1";
pub const SQL_RECOVERY_OWNER_COMPANY: &str =
    "SELECT id FROM assignments WHERE user_id=$1 AND role=$2 AND iam_assignment_active(id,$3) AND company_id=$4 FOR SHARE";
pub const SQL_RECOVERY_OWNER_PLATFORM: &str =
    "SELECT id FROM platform_assignments WHERE user_id=$1 AND role=$2 AND iam_assignment_active(id,$3) FOR SHARE";
pub const SQL_GRANT_PARENT_LOCK_COMPANY: &str =
    "SELECT * FROM assignments WHERE id=$1 FOR SHARE";
pub const SQL_GRANT_PARENT_LOCK_PLATFORM: &str =
    "SELECT * FROM platform_assignments WHERE id=$1 FOR SHARE";
pub const SQL_GRANT_REVIEWER_EXPIRY_COMPANY: &str =
    "SELECT valid_until FROM assignments WHERE id=$1";
pub const SQL_GRANT_REVIEWER_EXPIRY_PLATFORM: &str =
    "SELECT valid_until FROM platform_assignments WHERE id=$1";
pub const SQL_API_USER_ASSIGNMENT_COMPANY: &str =
    "SELECT 1 FROM assignments WHERE user_id=$1 AND company_id=$2";
pub const SQL_API_USER_ASSIGNMENT_PLATFORM: &str =
    "SELECT 1 FROM platform_assignments WHERE user_id=$1";
pub const SQL_API_USER_GRANT_LOCKS_COMPANY: &str =
    "SELECT * FROM assignments WHERE user_id=$1 AND company_id=$2 FOR UPDATE";
pub const SQL_API_USER_GRANT_LOCKS_PLATFORM: &str =
    "SELECT * FROM platform_assignments WHERE user_id=$1 FOR UPDATE";
pub const SQL_DIRECTORY_REVOKE_COMPANY: &str =
    "UPDATE assignments SET revoked_at=$1,version=version+1 WHERE source='directory' AND source_id=$2 AND revoked_at IS NULL";
pub const SQL_DIRECTORY_REVOKE_PLATFORM: &str =
    "UPDATE platform_assignments SET revoked_at=$1,version=version+1 WHERE source='directory' AND source_id=$2 AND revoked_at IS NULL";
pub const SQL_IAM_AUDIT_FEED: &str =
    "SELECT * FROM iam_audit WHERE company_id=? AND (action ILIKE ? OR actor_id ILIKE ? OR target_id ILIKE ?) AND (?::bigint IS NULL OR created_at<? OR (created_at=? AND id<?)) ORDER BY created_at DESC,id DESC LIMIT 101";
pub const SQL_REVIEW_CAMPAIGN_PAGE: &str =
    "SELECT * FROM iam_access_review_campaigns WHERE company_id=? ORDER BY created_at DESC LIMIT 50";
pub const SQL_DIRECTORY_IDENTITY_LINKS: &str =
    "SELECT i.*,c.company_id,c.config FROM iam_identities i JOIN iam_connections c ON c.id=i.connection_id WHERE c.config->>'authority'=$1 AND i.external_id IN (SELECT jsonb_array_elements_text($2::jsonb)) ORDER BY c.company_id,i.id";
pub const SQL_DIRECTORY_AFFECTED_POSITIONS: &str = "SELECT DISTINCT p.id,p.company_id,p.title FROM organization_positions p
         JOIN people_position_packages b ON b.position_id=p.id AND b.company_id=p.company_id
         JOIN people_package_revisions r ON r.package_id=b.package_id AND r.revision=b.revision AND r.company_id=b.company_id
         WHERE r.definition->>'connectionId' IN (SELECT jsonb_array_elements_text($1::jsonb)) AND (EXISTS(SELECT 1 FROM jsonb_array_elements_text(r.definition->'directoryGroupIds') g WHERE g IN (SELECT jsonb_array_elements_text($2::jsonb))) OR EXISTS(SELECT 1 FROM jsonb_array_elements(r.definition->'windowsPolicies') w WHERE w->>'id' IN (SELECT jsonb_array_elements_text($2::jsonb)))) ORDER BY p.title";
pub const SQL_DIRECTORY_COMPANY_NAMES: &str =
    "SELECT company_id id,display_name name FROM organization_nodes WHERE company_id IN (SELECT jsonb_array_elements_text($1::jsonb)) AND kind='company' ORDER BY company_id";
pub const SQL_DIRECTORY_AFFECTED_PEOPLE: &str =
    "SELECT DISTINCT p.legal_name FROM hr_people p LEFT JOIN iam_members m ON m.person_id=p.id AND m.company_id=p.company_id WHERE p.user_id IN (SELECT jsonb_array_elements_text($1::jsonb)) OR m.user_id IN (SELECT jsonb_array_elements_text($1::jsonb)) OR EXISTS(SELECT 1 FROM hr_engagements e WHERE e.person_id=p.id AND e.company_id=p.company_id AND e.position_id IN (SELECT jsonb_array_elements_text($2::jsonb)) AND e.status='active') ORDER BY p.legal_name";
pub const SQL_DIRECTORY_MEMBERSHIP_CLAIMS: &str =
    "SELECT s.member_id,s.source_id FROM people_directory_membership_sources s LEFT JOIN people_applied_packages ap ON ap.id=s.application_id WHERE s.connection_id=$1 AND s.group_id=$2 AND s.member_id IN (SELECT jsonb_array_elements_text($3::jsonb)) AND s.application_id IS NOT NULL AND ap.ended_at IS NULL";
/// JSON-list read families and remaining fixed IAM/session locks. The caller
/// binds a JSON string for each `json` slot; locks keep their original caller
/// unit and ordering.
pub const SQL_USER_ID_NAME_EMAIL_JSON: &str =
    "SELECT id,name,email FROM \"user\" WHERE id IN (SELECT jsonb_array_elements_text(?::jsonb))";
pub const SQL_USER_ID_NAME_JSON: &str =
    "SELECT id,name FROM \"user\" WHERE id IN (SELECT jsonb_array_elements_text(?::jsonb))";
pub const SQL_PRINCIPAL_DISPLAY_IDS: &str =
    "SELECT user_id,display_name FROM principals WHERE status='active' AND user_id IN (SELECT jsonb_array_elements_text(?::jsonb)) ORDER BY display_name,user_id";
pub const SQL_USER_ID_NAME_EMAIL_NAMES: &str =
    "SELECT id,name,email FROM \"user\" WHERE id IN (SELECT jsonb_array_elements_text(?::jsonb)) ORDER BY name,id";
pub const SQL_ACTIVE_RECIPIENTS_JSON: &str =
    "SELECT DISTINCT user_id FROM assignments WHERE company_id=? AND user_id IN (SELECT jsonb_array_elements_text(?::jsonb))\n      AND revoked_at IS NULL AND iam_assignment_active(id,?) AND iam_principal_active(user_id,company_id,?)";
pub const SQL_EXEC_ACTIVE_CONTEXT_ASSIGNMENTS_JSON: &str =
    "SELECT assignment_id FROM active_work_contexts WHERE company_id=? AND expires_at>? AND assignment_id IN (SELECT jsonb_array_elements_text(?::jsonb))";
pub const SQL_CAMPAIGN_ITEMS_JSON: &str =
    "SELECT i.* FROM iam_access_review_items i JOIN iam_access_review_campaigns c ON c.id=i.campaign_id AND c.company_id=i.company_id WHERE c.company_id=? AND c.id IN (SELECT jsonb_array_elements_text(?::jsonb)) ORDER BY c.created_at DESC,i.user_id,i.role";
pub const SQL_COMMERCIAL_SEAT_ACCOUNTS_JSON: &str =
    "SELECT u.id user_id,p.status,\n      EXISTS(SELECT 1 FROM platform_assignments x WHERE x.user_id=u.id) platform_identity\n      FROM \"user\" u LEFT JOIN principals p ON p.user_id=u.id\n      WHERE u.id IN (SELECT jsonb_array_elements_text(?::jsonb))";
pub const SQL_SESSION_IDS_LOCK_JSON: &str =
    "SELECT id FROM session WHERE id IN (SELECT jsonb_array_elements_text($1::jsonb)) ORDER BY id FOR SHARE";
pub const SQL_IAM_ROLES_JSON: &str =
    "SELECT r.id,r.name,r.company_id,r.published_revision,r.built_in,r.status,\n    v.permissions_json,v.grantable_json,v.scopes_json FROM iam_roles r\n    JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision\n    WHERE r.company_id IN ('*',?) AND r.id IN (SELECT jsonb_array_elements_text(?::jsonb)) AND r.status='active'";
pub const SQL_BETA_REVIEWED_ROLE_GUARD: &str =
    "EXISTS(SELECT 1 FROM iam_roles WHERE id=? AND company_id IN ('*',?) AND published_revision=?)";
pub const SQL_SESSION_LOCAL_SHARE: &str =
    "SELECT id FROM session WHERE id=? AND \"userId\"=? AND \"expiresAt\"::timestamptz>now() FOR SHARE";
pub const SQL_PLATFORM_ASSIGNMENT_SHARE: &str =
    "SELECT id FROM platform_assignments WHERE id=? AND user_id=? AND role=? AND revoked_at IS NULL AND valid_from<=? AND valid_until>? FOR SHARE";
pub const SQL_WORKFLOW_ACTIVE_CONTEXT_LOCK: &str =
    "SELECT session_id FROM active_work_contexts WHERE session_id=? AND company_id=? FOR UPDATE";
pub const SQL_ASSIGNMENT_SHARE: &str =
    "SELECT id FROM assignments WHERE id=? FOR SHARE";
pub const SQL_WORKFLOW_ACTIVE_GRANT: &str =
    "SELECT 1 FROM assignments a JOIN active_work_contexts c ON c.assignment_id=a.id WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND a.id=? AND a.user_id=? AND a.role=? AND a.version=? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND c.expires_at>?";
pub const SQL_DIRECTORY_REFRESH_MEMBER: &str =
    "SELECT c.* FROM iam_members m JOIN iam_connections c ON c.id=m.connection_id JOIN iam_identities i ON i.id=m.identity_id WHERE m.company_id=? AND m.user_id=? AND m.status='active' AND m.login_policy='directory' AND c.status='active' AND i.observed_at<=?";
pub const SQL_PAYROLL_CANCELLATION_LOCK: &str =
    "SELECT id FROM assignments WHERE id=? FOR SHARE";
pub const SQL_PRIVATE_START_SESSION_EMAIL: &str =
    "SELECT email,\"emailVerified\" verified FROM \"user\" WHERE id=?";
pub const SQL_DEVICE_ACTIVE_SESSION: &str =
    "SELECT b.active_session_id FROM account_device_accounts a\n    JOIN account_device_browsers b ON b.id=a.browser_id WHERE a.session_id=?";
pub const SQL_IAM_AUTH_DIRECTORY_IDENTITY: &str =
    "SELECT i.user_id FROM iam_identities i JOIN iam_members m ON m.identity_id=i.id AND m.company_id=i.company_id AND m.user_id=i.user_id WHERE i.connection_id=? AND i.external_id=? AND i.enabled=true AND i.observed_at>? AND m.status='active' AND m.login_policy='directory'";
/// Retained private-session unit control and the remaining fixed IAM probes.
pub const SQL_BEGIN_READ_COMMITTED: &str = "BEGIN ISOLATION LEVEL READ COMMITTED";
pub const SQL_SET_LOCK_TIMEOUT: &str = "SET LOCAL lock_timeout='5s'";
pub const SQL_LOCK_SESSION_EXCLUSIVE: &str = "LOCK TABLE session IN EXCLUSIVE MODE";
pub const SQL_SAVEPOINT_PROVIDER_CONTEXT: &str = "SAVEPOINT provider_context_schema";
pub const SQL_LOCK_PROVIDER_CONTEXTS: &str = "LOCK TABLE admin_provider_contexts IN SHARE MODE";
pub const SQL_RELEASE_SAVEPOINT_PROVIDER_CONTEXT: &str = "RELEASE SAVEPOINT provider_context_schema";
pub const SQL_ROLLBACK_TO_SAVEPOINT_PROVIDER_CONTEXT: &str = "ROLLBACK TO SAVEPOINT provider_context_schema";
pub const SQL_LOCK_PLATFORM_COMMERCIAL_SHARE: &str = r#"LOCK TABLE platform_assignments,iam_roles,iam_role_revisions,iam_members,iam_identities,iam_connections,
      iam_revoked_sessions,iam_emergency_sessions,iam_mfa,iam_mfa_sessions,sso_session_bindings IN SHARE MODE"#;
pub const SQL_LOCK_SSO_BINDINGS_SHARE: &str = "LOCK TABLE sso_session_bindings IN SHARE MODE";
pub const SQL_PLATFORM_CONTEXT_ASSIGNMENTS: &str =
    "SELECT id,role,modules_json FROM platform_assignments\n     WHERE user_id=? AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,'platform',floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND revoked_at IS NULL AND valid_from<=? AND valid_until>?\n     ORDER BY valid_until ASC,id ASC";
pub const SQL_INSPECTOR_MEMBER_PERSON: &str =
    "SELECT person_id FROM iam_members WHERE company_id=? AND user_id=?";
pub const SQL_INSPECTOR_MEMBER_ALIASES: &str =
    "SELECT user_id FROM iam_members WHERE company_id=? AND person_id=?";
pub const SQL_BETA_ACCEPTED_ASSIGNMENT: &str =
    "SELECT 1 FROM assignments WHERE id=? AND user_id=? AND revoked_at IS NULL AND valid_until>?";
pub const SQL_BETA_REVIEWED_INVITATION: &str =
    "SELECT payload FROM iam_reviews WHERE company_id=? AND kind='beta.invitation' AND payload->>'invitationId'=? AND status='approved'";
pub const SQL_BETA_INVITER_GUARD: &str =
    "EXISTS(SELECT 1 FROM assignments WHERE user_id=? AND company_id=? AND iam_role_allows(role,company_id,'company.owner') AND scope_kind='holding' AND revoked_at IS NULL AND valid_from<=? AND valid_until>?)";
pub const SQL_BETA_REVIEWED_PARENT_GUARD: &str =
    "iam_assignment_active(?,?) AND iam_principal_active(?,?,?)";
pub const SQL_SAME_PERSON_PROBE: &str = "SELECT iam_same_person(?,?,?) same";
pub const SQL_ASSIGNMENT_VERSION_BY_COMPANY_USER: &str =
    "SELECT version FROM assignments WHERE id=? AND user_id=? AND company_id=?";
pub const SQL_EXECUTIVE_CONNECTION_SELECTED_GRANT: &str =
    "SELECT id,role,version,scope_kind,scope_node_id,branch_id,modules_json,valid_until FROM assignments WHERE id=? AND company_id=? AND user_id=?";
pub const SQL_USER_EXTENDED_NAME_EMAIL: &str =
    "SELECT id,name,email,\"updatedAt\" FROM \"user\" WHERE id=?";
pub const SQL_ROLE_ALLOWS_QUERY: &str = "SELECT 1 WHERE iam_role_allows(?,?,?)";
pub const SQL_IAM_PUBLISHED_ROLE: &str =
    "SELECT r.*,v.permissions_json,v.grantable_json,v.scopes_json FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.company_id IN ('*',?) AND r.id=? AND r.status='active'";
pub const SQL_DIRECTORY_MAPPING_PREVIEW: &str =
    "SELECT p.snapshot_json FROM iam_connection_previews p JOIN iam_connections c ON c.id=p.connection_id AND c.version=p.version WHERE c.id=$1 AND c.company_id=$2";

pub const SQL_EXEC_ACTIVE_METRIC_DEFAULT_HOLDING: &str = r#"SELECT x.role label,count(*)::text value FROM assignments x WHERE x.company_id=? AND x.revoked_at IS NULL AND x.valid_from<=? AND x.valid_until>? AND iam_assignment_active(x.id,?)  GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_ACTIVE_METRIC_DEFAULT_BRANCH: &str = r#"SELECT x.role label,count(*)::text value FROM assignments x WHERE x.company_id=? AND x.revoked_at IS NULL AND x.valid_from<=? AND x.valid_until>? AND iam_assignment_active(x.id,?) AND (x.scope_kind='holding' OR (x.scope_kind='branch' AND x.scope_node_id=?) OR (x.scope_kind='department' AND x.scope_node_id IN (SELECT id FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE company_id=x.company_id AND branch_id=?))) GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_ACTIVE_METRIC_DEFAULT_DEPARTMENT: &str = r#"SELECT x.role label,count(*)::text value FROM assignments x WHERE x.company_id=? AND x.revoked_at IS NULL AND x.valid_from<=? AND x.valid_until>? AND iam_assignment_active(x.id,?) AND (x.scope_kind='holding' OR (x.scope_kind='branch' AND x.scope_node_id=?) OR (x.scope_kind='department' AND x.scope_node_id=?)) GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_ACTIVE_METRIC_STATUS_HOLDING: &str = r#"SELECT x.scope_kind label,count(*)::text value FROM assignments x WHERE x.company_id=? AND x.revoked_at IS NULL AND x.valid_from<=? AND x.valid_until>? AND iam_assignment_active(x.id,?)  GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_ACTIVE_METRIC_STATUS_BRANCH: &str = r#"SELECT x.scope_kind label,count(*)::text value FROM assignments x WHERE x.company_id=? AND x.revoked_at IS NULL AND x.valid_from<=? AND x.valid_until>? AND iam_assignment_active(x.id,?) AND (x.scope_kind='holding' OR (x.scope_kind='branch' AND x.scope_node_id=?) OR (x.scope_kind='department' AND x.scope_node_id IN (SELECT id FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE company_id=x.company_id AND branch_id=?))) GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_ACTIVE_METRIC_STATUS_DEPARTMENT: &str = r#"SELECT x.scope_kind label,count(*)::text value FROM assignments x WHERE x.company_id=? AND x.revoked_at IS NULL AND x.valid_from<=? AND x.valid_until>? AND iam_assignment_active(x.id,?) AND (x.scope_kind='holding' OR (x.scope_kind='branch' AND x.scope_node_id=?) OR (x.scope_kind='department' AND x.scope_node_id=?)) GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_ACTIVE_METRIC_BRANCH_HOLDING: &str = r#"SELECT CASE WHEN x.scope_kind='holding' THEN 'Holding scope' WHEN x.scope_kind='branch' THEN COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=x.scope_node_id AND n.company_id=x.company_id),'Branch') ELSE COALESCE((SELECT b.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) d JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b ON b.id=d.branch_id AND b.company_id=d.company_id WHERE d.id=x.scope_node_id AND d.company_id=x.company_id),'Unassigned') END label,count(*)::text value FROM assignments x WHERE x.company_id=? AND x.revoked_at IS NULL AND x.valid_from<=? AND x.valid_until>? AND iam_assignment_active(x.id,?)  GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_ACTIVE_METRIC_BRANCH_BRANCH: &str = r#"SELECT CASE WHEN x.scope_kind='holding' THEN 'Holding scope' WHEN x.scope_kind='branch' THEN COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=x.scope_node_id AND n.company_id=x.company_id),'Branch') ELSE COALESCE((SELECT b.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) d JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b ON b.id=d.branch_id AND b.company_id=d.company_id WHERE d.id=x.scope_node_id AND d.company_id=x.company_id),'Unassigned') END label,count(*)::text value FROM assignments x WHERE x.company_id=? AND x.revoked_at IS NULL AND x.valid_from<=? AND x.valid_until>? AND iam_assignment_active(x.id,?) AND (x.scope_kind='holding' OR (x.scope_kind='branch' AND x.scope_node_id=?) OR (x.scope_kind='department' AND x.scope_node_id IN (SELECT id FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE company_id=x.company_id AND branch_id=?))) GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_ACTIVE_METRIC_BRANCH_DEPARTMENT: &str = r#"SELECT CASE WHEN x.scope_kind='holding' THEN 'Holding scope' WHEN x.scope_kind='branch' THEN COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=x.scope_node_id AND n.company_id=x.company_id),'Branch') ELSE COALESCE((SELECT b.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) d JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b ON b.id=d.branch_id AND b.company_id=d.company_id WHERE d.id=x.scope_node_id AND d.company_id=x.company_id),'Unassigned') END label,count(*)::text value FROM assignments x WHERE x.company_id=? AND x.revoked_at IS NULL AND x.valid_from<=? AND x.valid_until>? AND iam_assignment_active(x.id,?) AND (x.scope_kind='holding' OR (x.scope_kind='branch' AND x.scope_node_id=?) OR (x.scope_kind='department' AND x.scope_node_id=?)) GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_ACTIVE_METRIC_DEPARTMENT_HOLDING: &str = r#"SELECT CASE WHEN x.scope_kind='department' THEN COALESCE((SELECT display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=x.scope_node_id AND company_id=x.company_id),'Department') ELSE 'Other scope' END label,count(*)::text value FROM assignments x WHERE x.company_id=? AND x.revoked_at IS NULL AND x.valid_from<=? AND x.valid_until>? AND iam_assignment_active(x.id,?)  GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_ACTIVE_METRIC_DEPARTMENT_BRANCH: &str = r#"SELECT CASE WHEN x.scope_kind='department' THEN COALESCE((SELECT display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=x.scope_node_id AND company_id=x.company_id),'Department') ELSE 'Other scope' END label,count(*)::text value FROM assignments x WHERE x.company_id=? AND x.revoked_at IS NULL AND x.valid_from<=? AND x.valid_until>? AND iam_assignment_active(x.id,?) AND (x.scope_kind='holding' OR (x.scope_kind='branch' AND x.scope_node_id=?) OR (x.scope_kind='department' AND x.scope_node_id IN (SELECT id FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE company_id=x.company_id AND branch_id=?))) GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_ACTIVE_METRIC_DEPARTMENT_DEPARTMENT: &str = r#"SELECT CASE WHEN x.scope_kind='department' THEN COALESCE((SELECT display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=x.scope_node_id AND company_id=x.company_id),'Department') ELSE 'Other scope' END label,count(*)::text value FROM assignments x WHERE x.company_id=? AND x.revoked_at IS NULL AND x.valid_from<=? AND x.valid_until>? AND iam_assignment_active(x.id,?) AND (x.scope_kind='holding' OR (x.scope_kind='branch' AND x.scope_node_id=?) OR (x.scope_kind='department' AND x.scope_node_id=?)) GROUP BY 1 ORDER BY 1"#;

pub const SQL_EXEC_PENDING_METRIC_DEFAULT_HOLDING: &str = r#"SELECT 'Pending reviews' label,count(*)::text value FROM iam_access_review_items i JOIN iam_access_review_campaigns c ON c.id=i.campaign_id AND c.company_id=i.company_id WHERE i.company_id=? AND i.decision='pending' AND c.status='open'  GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_PENDING_METRIC_DEFAULT_BRANCH: &str = r#"SELECT 'Pending reviews' label,count(*)::text value FROM iam_access_review_items i JOIN iam_access_review_campaigns c ON c.id=i.campaign_id AND c.company_id=i.company_id WHERE i.company_id=? AND i.decision='pending' AND c.status='open' AND (i.scope_kind='holding' OR (i.scope_kind='branch' AND i.scope_node_id=?) OR (i.scope_kind='department' AND i.scope_node_id IN (SELECT id FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE company_id=i.company_id AND branch_id=?))) GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_PENDING_METRIC_DEFAULT_DEPARTMENT: &str = r#"SELECT 'Pending reviews' label,count(*)::text value FROM iam_access_review_items i JOIN iam_access_review_campaigns c ON c.id=i.campaign_id AND c.company_id=i.company_id WHERE i.company_id=? AND i.decision='pending' AND c.status='open' AND (i.scope_kind='holding' OR (i.scope_kind='branch' AND i.scope_node_id=?) OR (i.scope_kind='department' AND i.scope_node_id=?)) GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_PENDING_METRIC_STATUS_HOLDING: &str = r#"SELECT i.scope_kind label,count(*)::text value FROM iam_access_review_items i JOIN iam_access_review_campaigns c ON c.id=i.campaign_id AND c.company_id=i.company_id WHERE i.company_id=? AND i.decision='pending' AND c.status='open'  GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_PENDING_METRIC_STATUS_BRANCH: &str = r#"SELECT i.scope_kind label,count(*)::text value FROM iam_access_review_items i JOIN iam_access_review_campaigns c ON c.id=i.campaign_id AND c.company_id=i.company_id WHERE i.company_id=? AND i.decision='pending' AND c.status='open' AND (i.scope_kind='holding' OR (i.scope_kind='branch' AND i.scope_node_id=?) OR (i.scope_kind='department' AND i.scope_node_id IN (SELECT id FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE company_id=i.company_id AND branch_id=?))) GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_PENDING_METRIC_STATUS_DEPARTMENT: &str = r#"SELECT i.scope_kind label,count(*)::text value FROM iam_access_review_items i JOIN iam_access_review_campaigns c ON c.id=i.campaign_id AND c.company_id=i.company_id WHERE i.company_id=? AND i.decision='pending' AND c.status='open' AND (i.scope_kind='holding' OR (i.scope_kind='branch' AND i.scope_node_id=?) OR (i.scope_kind='department' AND i.scope_node_id=?)) GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_PENDING_METRIC_BRANCH_HOLDING: &str = r#"SELECT CASE WHEN i.scope_kind='holding' THEN 'Holding scope' WHEN i.scope_kind='branch' THEN COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=i.scope_node_id AND n.company_id=i.company_id),'Branch') ELSE COALESCE((SELECT b.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) d JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b ON b.id=d.branch_id AND b.company_id=d.company_id WHERE d.id=i.scope_node_id AND d.company_id=i.company_id),'Unassigned') END label,count(*)::text value FROM iam_access_review_items i JOIN iam_access_review_campaigns c ON c.id=i.campaign_id AND c.company_id=i.company_id WHERE i.company_id=? AND i.decision='pending' AND c.status='open'  GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_PENDING_METRIC_BRANCH_BRANCH: &str = r#"SELECT CASE WHEN i.scope_kind='holding' THEN 'Holding scope' WHEN i.scope_kind='branch' THEN COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=i.scope_node_id AND n.company_id=i.company_id),'Branch') ELSE COALESCE((SELECT b.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) d JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b ON b.id=d.branch_id AND b.company_id=d.company_id WHERE d.id=i.scope_node_id AND d.company_id=i.company_id),'Unassigned') END label,count(*)::text value FROM iam_access_review_items i JOIN iam_access_review_campaigns c ON c.id=i.campaign_id AND c.company_id=i.company_id WHERE i.company_id=? AND i.decision='pending' AND c.status='open' AND (i.scope_kind='holding' OR (i.scope_kind='branch' AND i.scope_node_id=?) OR (i.scope_kind='department' AND i.scope_node_id IN (SELECT id FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE company_id=i.company_id AND branch_id=?))) GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_PENDING_METRIC_BRANCH_DEPARTMENT: &str = r#"SELECT CASE WHEN i.scope_kind='holding' THEN 'Holding scope' WHEN i.scope_kind='branch' THEN COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=i.scope_node_id AND n.company_id=i.company_id),'Branch') ELSE COALESCE((SELECT b.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) d JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b ON b.id=d.branch_id AND b.company_id=d.company_id WHERE d.id=i.scope_node_id AND d.company_id=i.company_id),'Unassigned') END label,count(*)::text value FROM iam_access_review_items i JOIN iam_access_review_campaigns c ON c.id=i.campaign_id AND c.company_id=i.company_id WHERE i.company_id=? AND i.decision='pending' AND c.status='open' AND (i.scope_kind='holding' OR (i.scope_kind='branch' AND i.scope_node_id=?) OR (i.scope_kind='department' AND i.scope_node_id=?)) GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_PENDING_METRIC_DEPARTMENT_HOLDING: &str = r#"SELECT CASE WHEN i.scope_kind='department' THEN COALESCE((SELECT display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=i.scope_node_id AND company_id=i.company_id),'Department') ELSE 'Other scope' END label,count(*)::text value FROM iam_access_review_items i JOIN iam_access_review_campaigns c ON c.id=i.campaign_id AND c.company_id=i.company_id WHERE i.company_id=? AND i.decision='pending' AND c.status='open'  GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_PENDING_METRIC_DEPARTMENT_BRANCH: &str = r#"SELECT CASE WHEN i.scope_kind='department' THEN COALESCE((SELECT display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=i.scope_node_id AND company_id=i.company_id),'Department') ELSE 'Other scope' END label,count(*)::text value FROM iam_access_review_items i JOIN iam_access_review_campaigns c ON c.id=i.campaign_id AND c.company_id=i.company_id WHERE i.company_id=? AND i.decision='pending' AND c.status='open' AND (i.scope_kind='holding' OR (i.scope_kind='branch' AND i.scope_node_id=?) OR (i.scope_kind='department' AND i.scope_node_id IN (SELECT id FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE company_id=i.company_id AND branch_id=?))) GROUP BY 1 ORDER BY 1"#;
pub const SQL_EXEC_PENDING_METRIC_DEPARTMENT_DEPARTMENT: &str = r#"SELECT CASE WHEN i.scope_kind='department' THEN COALESCE((SELECT display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=i.scope_node_id AND company_id=i.company_id),'Department') ELSE 'Other scope' END label,count(*)::text value FROM iam_access_review_items i JOIN iam_access_review_campaigns c ON c.id=i.campaign_id AND c.company_id=i.company_id WHERE i.company_id=? AND i.decision='pending' AND c.status='open' AND (i.scope_kind='holding' OR (i.scope_kind='branch' AND i.scope_node_id=?) OR (i.scope_kind='department' AND i.scope_node_id=?)) GROUP BY 1 ORDER BY 1"#;

/// Closed current-workforce actor-scope witnesses shared with the Files product
/// reads. Each is byte-identical to the retained TypeScript
/// `workforceActorScopeSql(currentAssignmentReadScope(...).where)` rendering:
/// base, active authority, HR appointment, or both. Binds are Company, branch,
/// department followed by the exact scope-helper order (19/25/23/29 total).
pub const IA_WORKFORCE_ACTOR_SCOPE_BASE: &str = "identity_access_workforce_actor_scope_base";
pub const SQL_WORKFORCE_ACTOR_SCOPE_BASE: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#;

pub const IA_WORKFORCE_ACTOR_SCOPE_AUTHORITY: &str = "identity_access_workforce_actor_scope_authority";
pub const SQL_WORKFORCE_ACTOR_SCOPE_AUTHORITY: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#;

pub const IA_WORKFORCE_ACTOR_SCOPE_HR: &str = "identity_access_workforce_actor_scope_hr";
pub const SQL_WORKFORCE_ACTOR_SCOPE_HR: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#;

pub const IA_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR: &str = "identity_access_workforce_actor_scope_authority_hr";
pub const SQL_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#;

const BODY_LIMIT: usize = 8 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");

pub fn plan_ref(kind: &str, values: &[Value]) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    let canonical = format!("{kind}\n{}", serde_json::to_string(values).unwrap_or_default());
    let mut out = String::with_capacity(64);
    for byte in Sha256::digest(canonical.as_bytes()) {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn valid_actor(value: &str) -> bool {
    RecordId::new(value).is_ok()
        && !value.is_empty()
        && value.chars().count() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':' | b'@'))
}

/// A planned Control read. `sql` is a byte-pinned owner constant; `values` is
/// the positional payload in the statement's bind order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ControlReadPlan {
    pub sql: &'static str,
    pub values: Vec<Value>,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "IDENTITY_CONTROL_READ_PLAN_INVALID",
        "Use one bounded native Control read plan.",
    )
}

#[derive(Clone, Copy)]
enum Bind {
    Text,
    Int,
    PositiveInt,
    TextOrNull,
    IntOrNull,
    Json,
}

fn valid_text(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|text| !text.is_empty() && text.chars().count() <= 512)
}

fn valid_json(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|text| !text.is_empty() && text.chars().count() <= 4_096)
}

fn with_executed(mut data: Value, executed: Value) -> Result<Value, BusinessError> {
    let Value::Object(values) = executed else {
        return Err(crate::adapters::control_read_plan_execute::unavailable());
    };
    if values
        .keys()
        .any(|key| !matches!(key.as_str(), "rows" | "affected"))
    {
        return Err(crate::adapters::control_read_plan_execute::unavailable());
    }
    if let Some(rows) = values.get("rows") {
        let valid = rows.as_array().is_some_and(|items| {
            items.len() <= crate::adapters::control_read_plan_execute::MAX_ROWS
                && items.iter().all(Value::is_object)
        });
        if !valid {
            return Err(crate::adapters::control_read_plan_execute::unavailable());
        }
    }
    if let Some(affected) = values.get("affected") {
        if !affected.is_number() {
            return Err(crate::adapters::control_read_plan_execute::unavailable());
        }
    }
    if let Value::Object(object) = &mut data {
        if let Some(inner) = object.get_mut("data").and_then(Value::as_object_mut) {
            inner.extend(values);
        }
    }
    Ok(data)
}

fn valid_value(bind: Bind, value: &Value) -> bool {
    match bind {
        Bind::Text => valid_text(value),
        Bind::Int => value
            .as_i64()
            .is_some_and(|value| (0..=9_000_000_000_000_000).contains(&value)),
        Bind::PositiveInt => value
            .as_i64()
            .is_some_and(|value| value > 0 && value <= 9_000_000_000_000_000),
        Bind::TextOrNull => value.is_null() || valid_text(value),
        Bind::IntOrNull => {
            value.is_null()
                || value
                    .as_i64()
                    .is_some_and(|value| (0..=9_000_000_000_000_000).contains(&value))
        }
        Bind::Json => valid_json(value),
    }
}

/// Resolve one registered kind. Callers never supply SQL, a relation, a
/// predicate or an unbound value type.
pub fn plan(kind: &str, values: &[Value]) -> Result<ControlReadPlan, BusinessError> {
    let (sql, binds): (&str, &[Bind]) = match kind {
        PC_REVOKED_SESSION => (SQL_REVOKED_SESSION, &[Bind::Text, Bind::Text, Bind::Text]),
        PC_PLATFORM_ASSIGNMENTS => (SQL_PLATFORM_ASSIGNMENTS, &[Bind::Text]),
        PC_PLATFORM_SELF_ASSIGNMENTS => (SQL_PLATFORM_SELF_ASSIGNMENTS, &[Bind::Int, Bind::Text]),
        PC_FINANCE_SETUP_CANDIDATES => (
            SQL_FINANCE_SETUP_CANDIDATES,
            &[Bind::Text, Bind::Int, Bind::Int, Bind::Int, Bind::Int],
        ),
        PC_FINANCE_SETUP_INDEPENDENT => (
            SQL_FINANCE_SETUP_INDEPENDENT,
            &[Bind::Json, Bind::Json, Bind::Text],
        ),
        PC_PEOPLE_ACCESS_IDENTITIES => (SQL_PEOPLE_ACCESS_IDENTITIES, &[Bind::Text]),
        PC_PEOPLE_ACCESS_HIERARCHIES => (SQL_PEOPLE_ACCESS_HIERARCHIES, &[Bind::Text]),
        PC_APPROVAL_OVERRIDE_AUTHORITY => (SQL_APPROVAL_OVERRIDE_AUTHORITY, &[Bind::Text, Bind::Text, Bind::Text, Bind::TextOrNull, Bind::TextOrNull]),
        PC_APPROVAL_OVERRIDE_CURRENT => (SQL_APPROVAL_OVERRIDE_CURRENT, &[Bind::Text, Bind::Text, Bind::Text, Bind::TextOrNull, Bind::TextOrNull]),
        PC_APPROVAL_SCOPED_ROLE => (SQL_APPROVAL_SCOPED_ROLE, &[Bind::Text, Bind::Text, Bind::Text, Bind::Int, Bind::Int, Bind::Text, Bind::TextOrNull, Bind::TextOrNull]),
        PC_APPROVAL_DECISION_ROLE => (SQL_APPROVAL_DECISION_ROLE, &[Bind::Text, Bind::Text]),
        PC_PEOPLE_ACCESS_EXTERNAL_ORGS => (SQL_PEOPLE_ACCESS_EXTERNAL_ORGS, &[Bind::Text]),
        PC_PEOPLE_ACCESS_EXTERNAL_TEAMS => (SQL_PEOPLE_ACCESS_EXTERNAL_TEAMS, &[Bind::Text]),
        PC_PEOPLE_ACCESS_EXTERNAL_SUBJECTS => (SQL_PEOPLE_ACCESS_EXTERNAL_SUBJECTS, &[Bind::Text]),
        PC_PEOPLE_ACCESS_ROLES => (SQL_PEOPLE_ACCESS_ROLES, &[Bind::Text]),
        PC_PEOPLE_ACCESS_ASSIGNMENTS => (SQL_PEOPLE_ACCESS_ASSIGNMENTS, &[Bind::Int, Bind::Text]),
        PC_PEOPLE_ACCESS_PARENT_ASSIGNMENT => (SQL_PEOPLE_ACCESS_PARENT_ASSIGNMENT, &[Bind::Text, Bind::Text]),
        PC_PEOPLE_ACCESS_MEMBERS => (SQL_PEOPLE_ACCESS_MEMBERS, &[Bind::Text]),
        PC_PEOPLE_ACCESS_INTERNAL_SUBJECTS => (SQL_PEOPLE_ACCESS_INTERNAL_SUBJECTS, &[Bind::Text]),
        PC_LOCK_IAM_PERMISSIONS_SHARE => (SQL_LOCK_IAM_PERMISSIONS_SHARE, &[]),
        PC_ACCESS_DIAGNOSIS_NODE => (
            SQL_ACCESS_DIAGNOSIS_NODE,
            &[Bind::Text, Bind::Text, Bind::TextOrNull, Bind::Text, Bind::Text],
        ),
        PC_ACCESS_DIAGNOSIS_PARENT => (SQL_ACCESS_DIAGNOSIS_PARENT, &[Bind::Text, Bind::Text]),
        PC_PROFILE_ACCOUNT_USER => (SQL_PROFILE_ACCOUNT_USER, &[Bind::Text]),
        PC_DIRECTORY_USER_NAME_EMAIL => (SQL_DIRECTORY_USER_NAME_EMAIL, &[Bind::Text]),
        PC_PROJECT_CURRENT_AUTHORITY => (
            SQL_PROJECT_CURRENT_AUTHORITY,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Int, Bind::Int],
        ),
        PC_PROJECT_CURRENT_WORK_AUTHORITY => (
            SQL_PROJECT_CURRENT_WORK_AUTHORITY,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Int, Bind::Int],
        ),
        PC_LEGAL_EVIDENCE_SAME_PERSON => (
            SQL_LEGAL_EVIDENCE_SAME_PERSON,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_RECORDS_ASSIGNMENT_EXISTS => (
            SQL_RECORDS_ASSIGNMENT_EXISTS,
            &[Bind::Text, Bind::Int, Bind::Int],
        ),
        PC_AGENT_ASSIGNMENT_PROBE => (
            SQL_AGENT_ASSIGNMENT_PROBE,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::IntOrNull, Bind::Int, Bind::Int],
        ),
        PC_PAYROLL_ACTIVE_GRANT => (
            SQL_PAYROLL_ACTIVE_GRANT,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Int, Bind::Int, Bind::Text, Bind::TextOrNull, Bind::TextOrNull],
        ),
        PC_INBOX_AUDIENCE_RECIPIENTS => (
            SQL_INBOX_AUDIENCE_RECIPIENTS,
            &[Bind::Text, Bind::Int, Bind::Int, Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_INBOX_ACTIVE_FANOUT => (
            SQL_INBOX_ACTIVE_FANOUT,
            &[Bind::Text, Bind::Text, Bind::Int, Bind::Int],
        ),
        PC_COLLAB_TEXT_MENTION_ACCOUNTS => (
            SQL_COLLAB_TEXT_MENTION_ACCOUNTS,
            &[Bind::Text, Bind::Int, Bind::Int],
        ),
        PC_MEMBER_DIRECTORY_MEMBER_IDS => (
            SQL_MEMBER_DIRECTORY_MEMBER_IDS,
            &[Bind::Text, Bind::Int, Bind::Int, Bind::Int, Bind::TextOrNull, Bind::TextOrNull],
        ),
        PC_CAPTURE_JOB_ASSIGNMENT_VERSION => (
            SQL_CAPTURE_JOB_ASSIGNMENT_VERSION,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_POS_HOLDING_ASSIGNMENT_ROLE => (
            SQL_POS_HOLDING_ASSIGNMENT_ROLE,
            &[Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::Int, Bind::Int],
        ),
        PC_PRINCIPAL_SEARCH_PEOPLE => (SQL_PRINCIPAL_SEARCH_PEOPLE, &[Bind::Text]),
        PC_RETIREMENT_DIRECTORY_EVIDENCE => (
            SQL_RETIREMENT_DIRECTORY_EVIDENCE,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_RETIREMENT_CLEARANCE_OWNERS => (SQL_RETIREMENT_CLEARANCE_OWNERS, &[Bind::Text, Bind::Int]),
        PC_PMS_SOURCE_RECIPIENTS => (
            SQL_PMS_SOURCE_RECIPIENTS,
            &[Bind::Text, Bind::Text, Bind::Int, Bind::Int, Bind::Int, Bind::Int, Bind::TextOrNull, Bind::TextOrNull],
        ),
        PC_LEGAL_PEOPLE_SOURCE => (
            SQL_LEGAL_PEOPLE_SOURCE,
            &[Bind::Text, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::Text, Bind::Text, Bind::TextOrNull, Bind::Text, Bind::TextOrNull],
        ),
        PC_LOCK_MIGRATION_PERSON => (SQL_LOCK_MIGRATION_PERSON, &[Bind::Text, Bind::Text, Bind::Text]),
        PC_ATTACHMENT_WORKSPACE_LOCK => (SQL_ATTACHMENT_WORKSPACE_LOCK, &[Bind::Text, Bind::Text]),
        PC_ATTACHMENT_ASSIGNMENT_SHARE => (
            SQL_ATTACHMENT_ASSIGNMENT_SHARE,
            &[Bind::Text, Bind::Int, Bind::Text, Bind::Text, Bind::Text, Bind::TextOrNull, Bind::TextOrNull],
        ),
        PC_EXECUTIVE_ACTIVE_GRANT => (
            SQL_EXECUTIVE_ACTIVE_GRANT,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Int, Bind::Text, Bind::TextOrNull, Bind::Int, Bind::Int, Bind::Int, Bind::Int],
        ),
        PC_FINANCE_DUE_ASSIGNMENT => (
            SQL_FINANCE_DUE_ASSIGNMENT,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Int, Bind::Int],
        ),
        PC_PUSH_SESSION_GUARD => (
            SQL_PUSH_SESSION_GUARD,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Int, Bind::Int, Bind::Int],
        ),
        PC_ACCOUNT_DIRECTORY_GATE => (
            SQL_ACCOUNT_DIRECTORY_GATE,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_PUSH_SESSION_EXISTS => (SQL_PUSH_SESSION_EXISTS, &[Bind::Text, Bind::Text, Bind::Text]),
        PC_FINANCE_DELEGATED_ASSIGNMENT => (
            SQL_FINANCE_DELEGATED_ASSIGNMENT,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Int, Bind::Int],
        ),
        PC_FINANCE_ATTACHMENT_REVIEW_VERSION => (SQL_FINANCE_ATTACHMENT_REVIEW_VERSION, &[Bind::Text, Bind::Text]),
        PC_FINANCE_ATTACHMENT_MIGRATION_VERSION => (SQL_FINANCE_ATTACHMENT_MIGRATION_VERSION, &[Bind::Text, Bind::Text]),
        PC_OPERATIONS_WORKSPACE_CANDIDATES => (
            SQL_OPERATIONS_WORKSPACE_CANDIDATES,
            &[Bind::Text, Bind::Int, Bind::Int],
        ),
        PC_PAYROLL_ADVANCE_ALERT_TARGET => (
            SQL_PAYROLL_ADVANCE_ALERT_TARGET,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_PAYROLL_CORRECTION_ALERT_TARGET => (
            SQL_PAYROLL_CORRECTION_ALERT_TARGET,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_EXECUTIVE_CURRENT_AUTHORITY => (
            SQL_EXECUTIVE_CURRENT_AUTHORITY,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::TextOrNull, Bind::TextOrNull, Bind::Int, Bind::Int, Bind::IntOrNull, Bind::IntOrNull, Bind::Int, Bind::Int, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::Int, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::IntOrNull, Bind::Int],
        ),
        PC_SSO_CENTRAL_BINDING => (SQL_SSO_CENTRAL_BINDING, &[Bind::Text]),
        PC_SSO_PARENT_SESSION => (SQL_SSO_PARENT_SESSION, &[Bind::Text]),
        PC_ATTACHMENT_REVIEW_IMAGE => (SQL_ATTACHMENT_REVIEW_IMAGE, &[Bind::Text, Bind::Text]),
        PC_ATTACHMENT_MIGRATION_IMAGE => (SQL_ATTACHMENT_MIGRATION_IMAGE, &[Bind::Text, Bind::Text]),
        PC_LEGACY_COMPANY_EXISTS => (SQL_LEGACY_COMPANY_EXISTS, &[Bind::Text]),
        PC_LEGACY_ASSIGNMENTS_ROWS => (SQL_LEGACY_ASSIGNMENTS_ROWS, &[Bind::Text]),
        PC_LEGACY_DIRECTORY_STALE => (
            SQL_LEGACY_DIRECTORY_STALE,
            &[Bind::Text, Bind::Int, Bind::Int, Bind::Int],
        ),
        PC_LEGACY_WITNESS_VALID => (
            SQL_LEGACY_WITNESS_VALID,
            &[Bind::Int, Bind::Json, Bind::Text],
        ),
        PC_LEGACY_TRANSITION_DEADLINE => (
            SQL_LEGACY_TRANSITION_DEADLINE,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_STAFF_COMPANY_AUTHORITY => (
            SQL_STAFF_COMPANY_AUTHORITY,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Int, Bind::Int],
        ),
        PC_STAFF_PERSON_ASSIGNMENT_GUARD => (
            SQL_STAFF_PERSON_ASSIGNMENT_GUARD,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Int, Bind::Int],
        ),
        PC_STAFF_COMPANY_AUTHORITY_GUARD => (
            SQL_STAFF_COMPANY_AUTHORITY_GUARD,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Int, Bind::Int],
        ),
        PC_IAM_CURRENT_AUTHORITY_GUARD => (
            SQL_IAM_CURRENT_AUTHORITY_GUARD,
            &[Bind::TextOrNull, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::Text, Bind::IntOrNull, Bind::Text, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::IntOrNull],
        ),
        PC_HR_APPOINTMENT_GUARD => (
            SQL_HR_APPOINTMENT_GUARD,
            &[Bind::Text, Bind::Text, Bind::Int, Bind::Text],
        ),
        PC_OPERATIONS_EXCEPTIONS_GUARD => (
            SQL_OPERATIONS_EXCEPTIONS_GUARD,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::TextOrNull, Bind::TextOrNull],
        ),
        PC_OPERATIONS_REVIEW_AUTHORITY_GUARD => (
            SQL_OPERATIONS_REVIEW_AUTHORITY_GUARD,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_ACTIVE_DECISION_ROLE_GUARD => (
            SQL_ACTIVE_DECISION_ROLE_GUARD,
            &[Bind::Text, Bind::Text],
        ),
        PC_LOCK_QUEUED_AUTHORITY_SHARE => (SQL_LOCK_QUEUED_AUTHORITY_SHARE, &[]),
        PC_STAFF_REQUEST_ROUTE => (
            SQL_STAFF_REQUEST_ROUTE,
            &[Bind::Text, Bind::Text, Bind::Int, Bind::Int, Bind::Int, Bind::TextOrNull, Bind::TextOrNull],
        ),
        PC_LEGACY_LOCK_TIMEOUT => (SQL_LEGACY_LOCK_TIMEOUT, &[]),
        PC_LEGACY_TABLE_LOCK => (SQL_LEGACY_TABLE_LOCK, &[]),
        PC_WORKER_STARTUP_JOB_AUTHORITY => (
            SQL_WORKER_STARTUP_JOB_AUTHORITY,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::TextOrNull],
        ),
        PC_EMPLOYEE_REQUEST_ACT_ON => (SQL_EMPLOYEE_REQUEST_ACT_ON, &[Bind::Text]),
        PC_MY_ACCESS_ASSIGNMENTS => (
            SQL_MY_ACCESS_ASSIGNMENTS,
            &[Bind::Int, Bind::Text],
        ),
        PC_DIRECTORY_PERSON_ASSIGNMENTS => (SQL_DIRECTORY_PERSON_ASSIGNMENTS, &[Bind::Text, Bind::Text]),
        PC_EXEC_RECIPIENT_PREVIEW_ASSIGNMENTS => (
            SQL_EXEC_RECIPIENT_PREVIEW_ASSIGNMENTS,
            &[Bind::Text, Bind::Text, Bind::Int, Bind::Int, Bind::Int, Bind::Int],
        ),
        PC_EXEC_RECIPIENT_ACTIVE_CONTEXTS => (
            SQL_EXEC_RECIPIENT_ACTIVE_CONTEXTS,
            &[Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_EXEC_RECIPIENT_CONTEXT => (
            SQL_EXEC_RECIPIENT_CONTEXT,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_MANAGE_ERPX_GRANTS => (
            SQL_MANAGE_ERPX_GRANTS,
            &[Bind::Text, Bind::Int, Bind::Int, Bind::Int, Bind::Int],
        ),
        PC_IAM_SERVICE_NODES => (
            SQL_IAM_SERVICE_NODES,
            &[Bind::Text, Bind::Int, Bind::TextOrNull, Bind::TextOrNull],
        ),
        PC_IAM_MAPPINGS_ALL => (SQL_IAM_MAPPINGS_ALL, &[Bind::Text]),
        PC_IAM_MAPPINGS_SCOPED => (
            SQL_IAM_MAPPINGS_SCOPED,
            &[Bind::Text, Bind::TextOrNull, Bind::TextOrNull, Bind::Text],
        ),
        PC_IAM_REVIEWS_SCOPED => (
            SQL_IAM_REVIEWS_SCOPED,
            &[Bind::Text, Bind::Int, Bind::Text, Bind::Int, Bind::TextOrNull, Bind::Text, Bind::TextOrNull],
        ),
        PC_IAM_REVIEWS_PLATFORM => (
            SQL_IAM_REVIEWS_PLATFORM,
            &[Bind::Text, Bind::Int, Bind::Text, Bind::Int, Bind::TextOrNull, Bind::Text, Bind::TextOrNull],
        ),
        PC_WORKFLOW_ROLE_POOLS => (
            SQL_WORKFLOW_ROLE_POOLS,
            &[Bind::Text, Bind::Int, Bind::Int, Bind::Text, Bind::Int, Bind::Int, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull],
        ),
        PC_WORKFLOW_ROLE_USERS => (
            SQL_WORKFLOW_ROLE_USERS,
            &[Bind::Text, Bind::Int, Bind::Int, Bind::Text, Bind::TextOrNull, Bind::TextOrNull, Bind::Int, Bind::Int, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull],
        ),
        PC_EMPLOYEE_REQUEST_LIST => (
            SQL_EMPLOYEE_REQUEST_LIST,
            &[Bind::Text, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::Int, Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_IAM_AUTHORITY_PLATFORM => (
            SQL_IAM_AUTHORITY_PLATFORM,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::TextOrNull, Bind::Int],
        ),
        PC_IAM_AUTHORITY_COMPANY => (
            SQL_IAM_AUTHORITY_COMPANY,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::TextOrNull, Bind::Int],
        ),
        PC_IAM_ASSIGNMENTS_PLATFORM => (
            SQL_IAM_ASSIGNMENTS_PLATFORM,
            &[Bind::Text, Bind::TextOrNull, Bind::TextOrNull],
        ),
        PC_IAM_ASSIGNMENTS_COMPANY => (
            SQL_IAM_ASSIGNMENTS_COMPANY,
            &[Bind::Text, Bind::Text, Bind::TextOrNull, Bind::TextOrNull],
        ),
        PC_IAM_ASSIGNMENTS_SCOPED => (
            SQL_IAM_ASSIGNMENTS_SCOPED,
            &[Bind::Text, Bind::Text, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::Text],
        ),
        PC_STAFF_ACTIVE_PERSON => (
            SQL_STAFF_ACTIVE_PERSON,
            &[Bind::Text, Bind::Int, Bind::Int, Bind::Text],
        ),
        PC_ACCOUNT_AUTHORITY_SNAPSHOT => (
            SQL_ACCOUNT_AUTHORITY_SNAPSHOT,
            &[Bind::Text, Bind::Text, Bind::Int, Bind::TextOrNull, Bind::Int],
        ),
        PC_EXEC_ACTIVE_EVIDENCE_HOLDING => (SQL_ACTIVE_HOLDING, &[Bind::Text, Bind::Int, Bind::Int, Bind::Int, Bind::Text]),
        PC_EXEC_ACTIVE_EVIDENCE_BRANCH => (SQL_ACTIVE_BRANCH, &[Bind::Text, Bind::Int, Bind::Int, Bind::Int, Bind::TextOrNull, Bind::TextOrNull, Bind::Text]),
        PC_EXEC_ACTIVE_EVIDENCE_DEPARTMENT => (SQL_ACTIVE_DEPARTMENT, &[Bind::Text, Bind::Int, Bind::Int, Bind::Int, Bind::TextOrNull, Bind::TextOrNull, Bind::Text]),
        PC_EXEC_PENDING_EVIDENCE_HOLDING => (SQL_PENDING_HOLDING, &[Bind::Text, Bind::Text]),
        PC_EXEC_PENDING_EVIDENCE_BRANCH => (SQL_PENDING_BRANCH, &[Bind::Text, Bind::TextOrNull, Bind::TextOrNull, Bind::Text]),
        PC_EXEC_PENDING_EVIDENCE_DEPARTMENT => (SQL_PENDING_DEPARTMENT, &[Bind::Text, Bind::TextOrNull, Bind::TextOrNull, Bind::Text]),
        PC_PAYROLL_CANCELLATION_GRANT => (SQL_PAYROLL_CANCELLATION_GRANT, &[Bind::Text, Bind::Text, Bind::Text, Bind::Text]),
        PC_PAYROLL_RECOVERY_GRANT => (SQL_PAYROLL_RECOVERY_GRANT, &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Text]),
        PC_PAYROLL_RECOVERY_GRANT_GUARD => (SQL_PAYROLL_RECOVERY_GRANT_GUARD, &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Text]),
        PC_PAYROLL_CANCELLATION_GRANT_GUARD => (SQL_PAYROLL_CANCELLATION_GRANT_GUARD, &[Bind::Text, Bind::Text, Bind::Text, Bind::Text]),
        PC_EXEC_REPORT_TARGET_GUARD => (
            SQL_EXEC_REPORT_TARGET_GUARD,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Int, Bind::Text, Bind::TextOrNull, Bind::Int, Bind::Int, Bind::Int, Bind::Int, Bind::Int, Bind::Int, Bind::Text],
        ),
        PC_WORKFLOW_CONTEXT_GUARD => (
            SQL_WORKFLOW_CONTEXT_GUARD,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Int, Bind::Int],
        ),
        PC_WORKFLOW_ASSIGNMENT_VERSION_GUARD => (
            SQL_WORKFLOW_ASSIGNMENT_VERSION_GUARD,
            &[Bind::Text, Bind::Int, Bind::Text, Bind::Text, Bind::Text, Bind::TextOrNull, Bind::TextOrNull],
        ),
        PC_WORKFLOW_ASSIGNMENT_GUARD => (
            SQL_WORKFLOW_ASSIGNMENT_GUARD,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::TextOrNull, Bind::TextOrNull],
        ),
        PC_CALENDAR_ACTIVE_RECIPIENTS => (
            SQL_CALENDAR_ACTIVE_RECIPIENTS,
            &[Bind::Text, Bind::Text, Bind::Int, Bind::Int],
        ),
        PC_SYSTEM_EVIDENCE_LOCK_IAM_REVIEW => (SQL_SYSTEM_EVIDENCE_LOCK_IAM_REVIEW, &[Bind::Text, Bind::Text]),
        PC_SYSTEM_EVIDENCE_LOCK_IAM_MIGRATION => (SQL_SYSTEM_EVIDENCE_LOCK_IAM_MIGRATION, &[Bind::Text, Bind::Text]),
        PC_SYSTEM_EVIDENCE_LOCK_PEOPLE_PROVISION_OPERATION => (SQL_SYSTEM_EVIDENCE_LOCK_PEOPLE_PROVISION_OPERATION, &[Bind::Text, Bind::Text]),
        PC_SYSTEM_EVIDENCE_UPDATE_IAM_REVIEW => (SQL_SYSTEM_EVIDENCE_UPDATE_IAM_REVIEW, &[Bind::Text, Bind::Text]),
        PC_SYSTEM_EVIDENCE_UPDATE_IAM_MIGRATION => (SQL_SYSTEM_EVIDENCE_UPDATE_IAM_MIGRATION, &[Bind::Text, Bind::Text]),
        PC_SYSTEM_EVIDENCE_UPDATE_PEOPLE_PROVISION_OPERATION => (SQL_SYSTEM_EVIDENCE_UPDATE_PEOPLE_PROVISION_OPERATION, &[Bind::Text, Bind::Text, Bind::Int]),
        PC_EXEC_ACTIVE_EVIDENCE_SEARCH => (
            SQL_EXEC_ACTIVE_EVIDENCE_SEARCH,
            &[Bind::Text, Bind::Int, Bind::Int, Bind::Int, Bind::Int, Bind::Int, Bind::TextOrNull, Bind::TextOrNull, Bind::Int, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::Int],
        ),
        PC_EXEC_PENDING_EVIDENCE_SEARCH => (
            SQL_EXEC_PENDING_EVIDENCE_SEARCH,
            &[Bind::Text, Bind::Int, Bind::Int, Bind::TextOrNull, Bind::TextOrNull, Bind::Int, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::TextOrNull, Bind::Int],
        ),
        PC_BRANCH_COVERS_REVIEW => (SQL_BRANCH_COVERS_REVIEW, &[Bind::Text, Bind::Text, Bind::Text]),
        PC_UM_ATTACHMENT_COMPANIES => (SQL_UM_ATTACHMENT_COMPANIES, &[]),
        PC_WORKER_STARTUP_SUBJECT_OPTIONS => (SQL_WORKER_STARTUP_SUBJECT_OPTIONS, &[Bind::Text, Bind::Text, Bind::Text]),
        PC_FINANCE_ATTACHMENT_REVIEW_GUARD => (SQL_FINANCE_ATTACHMENT_REVIEW_GUARD, &[Bind::Text, Bind::Text, Bind::Int]),
        PC_FINANCE_ATTACHMENT_MIGRATION_GUARD => (SQL_FINANCE_ATTACHMENT_MIGRATION_GUARD, &[Bind::Text, Bind::Text, Bind::Int]),
        PC_PEOPLE_DIRECTORY_MEMBER_LINK_GUARD => (SQL_PEOPLE_DIRECTORY_MEMBER_LINK_GUARD, &[Bind::Text, Bind::Text, Bind::Int, Bind::Int, Bind::Text, Bind::Text, Bind::Text]),
        PC_GRANT_SCOPE_NODE => (SQL_GRANT_SCOPE_NODE, &[Bind::Text, Bind::Text, Bind::Text]),
        PC_ADMIN_WORKSPACE_ACTOR_SCOPE => (
            SQL_ADMIN_WORKSPACE_ACTOR_SCOPE,
            &[Bind::Text, Bind::TextOrNull, Bind::TextOrNull, Bind::Text, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::TextOrNull, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_ADMIN_WORKSPACE_ACTOR_SCOPE_HR => (
            SQL_ADMIN_WORKSPACE_ACTOR_SCOPE_HR,
            &[Bind::Text, Bind::TextOrNull, Bind::TextOrNull, Bind::Text, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::TextOrNull, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::Text, Bind::Text, Bind::Int, Bind::Text, Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_BETA_TEAM_INVITATION_ACTIVE => (SQL_BETA_TEAM_INVITATION_ACTIVE, &[Bind::Text, Bind::Text, Bind::Int]),
        PC_KNOWN_DIRECTORY_GROUP => (SQL_KNOWN_DIRECTORY_GROUP, &[Bind::Text, Bind::Text, Bind::Text]),
        PC_QUEUED_PERMISSION_AUTHORITY => (SQL_QUEUED_PERMISSION_AUTHORITY, &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::TextOrNull, Bind::IntOrNull, Bind::Text, Bind::IntOrNull, Bind::Text, Bind::TextOrNull, Bind::TextOrNull]),
        PC_QUEUED_ACCOUNT_AUTHORITY => (SQL_QUEUED_ACCOUNT_AUTHORITY, &[Bind::Text, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::TextOrNull, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::Text, Bind::TextOrNull, Bind::IntOrNull, Bind::Text, Bind::IntOrNull, Bind::Text, Bind::TextOrNull, Bind::TextOrNull]),
        PC_QUEUED_ACCOUNT_AUTHORITY_CONTEXT => (SQL_QUEUED_ACCOUNT_AUTHORITY_CONTEXT, &[Bind::Text, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::TextOrNull, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Int, Bind::Int, Bind::Text, Bind::TextOrNull, Bind::IntOrNull, Bind::Text, Bind::IntOrNull, Bind::Text, Bind::TextOrNull, Bind::TextOrNull]),
        PC_QUEUED_ACCOUNT_HR => (SQL_QUEUED_ACCOUNT_HR, &[Bind::Text, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::TextOrNull, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::Text, Bind::Text, Bind::Int, Bind::Text, Bind::Text, Bind::TextOrNull, Bind::IntOrNull, Bind::Text, Bind::IntOrNull, Bind::Text, Bind::TextOrNull, Bind::TextOrNull]),
        PC_QUEUED_ACCOUNT_CONTEXT_HR => (SQL_QUEUED_ACCOUNT_CONTEXT_HR, &[Bind::Text, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::TextOrNull, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::IntOrNull, Bind::IntOrNull, Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Int, Bind::Int, Bind::Text, Bind::Text, Bind::Int, Bind::Text, Bind::Text, Bind::TextOrNull, Bind::IntOrNull, Bind::Text, Bind::IntOrNull, Bind::Text, Bind::TextOrNull, Bind::TextOrNull]),
        PC_ATTACHMENT_REVIEW_VERSION_STEP => (SQL_ATTACHMENT_REVIEW_VERSION_STEP, &[Bind::Text, Bind::Int]),
        PC_ATTACHMENT_MIGRATION_VERSION_STEP => (SQL_ATTACHMENT_MIGRATION_VERSION_STEP, &[Bind::Text, Bind::Int]),
        PC_PMS_ASSIGNEE_SCOPE => (
            SQL_PMS_ASSIGNEE_SCOPE,
            &[Bind::Text, Bind::Text, Bind::Int, Bind::Int, Bind::TextOrNull],
        ),
        PC_MESSAGING_PEOPLE => (SQL_MESSAGING_PEOPLE, &[Bind::Text, Bind::Int, Bind::Int]),
        PC_MESSAGING_PEOPLE_TEAM => (SQL_MESSAGING_PEOPLE_TEAM, &[Bind::Text, Bind::Int, Bind::Int, Bind::Text]),
        PC_DIRECTORY_USER_EMAIL => (SQL_DIRECTORY_USER_EMAIL, &[Bind::Text]),
        PC_DIRECTORY_USER_ID_NAME_EMAIL => (SQL_DIRECTORY_USER_ID_NAME_EMAIL, &[Bind::Text]),
        PC_USER_IDS_NAME_EMAIL_JSON => (SQL_USER_IDS_NAME_EMAIL_JSON, &[Bind::Text]),
        PC_PMS_COMMAND_RECIPIENTS => (
            SQL_PMS_COMMAND_RECIPIENTS,
            &[Bind::Text, Bind::Int, Bind::Int, Bind::TextOrNull],
        ),
        PC_WORKER_STARTUP_SUBJECTS => (SQL_WORKER_STARTUP_SUBJECTS, &[Bind::Text]),
        PC_ATTACHMENT_READ_LOCKS => (SQL_ATTACHMENT_READ_LOCKS, &[]),
        PC_LEGAL_AI_ASSIGNMENT => (
            SQL_LEGAL_AI_ASSIGNMENT,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::IntOrNull, Bind::IntOrNull, Bind::TextOrNull, Bind::TextOrNull, Bind::Int, Bind::Int],
        ),
        PC_LEGAL_AI_CONTEXT => (
            SQL_LEGAL_AI_CONTEXT,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Int, Bind::Int, Bind::Int, Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_LEGAL_AI_LEASE => (SQL_LEGAL_AI_LEASE, &[Bind::Text, Bind::Text, Bind::Int, Bind::Int]),
        PC_LEGAL_AI_AFTER_GENERATION => (
            SQL_LEGAL_AI_AFTER_GENERATION,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Int, Bind::Int],
        ),
        PC_CALENDAR_COMMAND_AUTHORITY => (
            SQL_CALENDAR_COMMAND_AUTHORITY,
            &[Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_CALENDAR_SAME_PERSON => (
            SQL_CALENDAR_SAME_PERSON,
            &[Bind::TextOrNull, Bind::Text, Bind::Text],
        ),
        PC_ELIGIBLE_ROLE_USERS => (
            SQL_ELIGIBLE_ROLE_USERS,
            &[Bind::Text, Bind::Text, Bind::Int, Bind::Int, Bind::Text, Bind::TextOrNull, Bind::TextOrNull],
        ),
        PC_PLATFORM_REVOKED_SESSION => (SQL_PLATFORM_REVOKED_SESSION, &[Bind::Text, Bind::Text]),
        PC_PROVIDER_CONTEXT => (SQL_PROVIDER_CONTEXT, &[Bind::Text]),
        PC_WORKSPACE_PREFERENCE => (SQL_WORKSPACE_PREFERENCE, &[Bind::Text]),
        PC_CONTEXT_RECEIPT => (SQL_CONTEXT_RECEIPT, &[Bind::Text]),
        PC_CONNECTION_ROUTE => (SQL_CONNECTION_ROUTE, &[Bind::Text]),
        PC_MFA_ENABLED => (SQL_MFA_ENABLED, &[Bind::Text]),
        PC_INVITATION_WAITING => (SQL_INVITATION_WAITING, &[Bind::Text]),
        PC_DELIVERABLE_INVITATION => (SQL_DELIVERABLE_INVITATION, &[Bind::Text]),
        PC_FRESH_MFA => (
            SQL_FRESH_MFA,
            &[Bind::Text, Bind::Text, Bind::PositiveInt, Bind::Text],
        ),
        PC_PREF_BINDING_PROBE => (SQL_PREF_BINDING_PROBE, &[Bind::Text]),
        PC_PREF_SESSION_SHARE => (SQL_PREF_SESSION_SHARE, &[Bind::Text]),
        PC_PREF_SESSION_IMAGE => (SQL_PREF_SESSION_IMAGE, &[Bind::Text]),
        PC_PREF_BINDING_SHARE => (SQL_PREF_BINDING_SHARE, &[Bind::Text]),
        PC_PREF_PARENT_BINDING_SHARE => (SQL_PREF_PARENT_BINDING_SHARE, &[Bind::Text]),
        PC_WORKFLOW_ACTIVE_CONTEXT => (SQL_WORKFLOW_ACTIVE_CONTEXT, &[Bind::Text, Bind::Text]),
        PC_QUEUED_ASSIGNMENT_VERSION => (
            SQL_QUEUED_ASSIGNMENT_VERSION,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_DIAGNOSIS_PLATFORM_ASSIGNMENTS => (SQL_DIAGNOSIS_PLATFORM_ASSIGNMENTS, &[Bind::Text]),
        PC_DIAGNOSIS_MEMBER_PROBE => (SQL_DIAGNOSIS_MEMBER_PROBE, &[Bind::Text]),
        PC_DIAGNOSIS_ASSIGNMENTS => (SQL_DIAGNOSIS_ASSIGNMENTS, &[Bind::Text]),
        PC_WORKER_STARTUP_MEMBERS => (SQL_WORKER_STARTUP_MEMBERS, &[Bind::Text, Bind::Text]),
        PC_WORKER_STARTUP_LINKAGE => (SQL_WORKER_STARTUP_LINKAGE, &[Bind::Text, Bind::Text]),
        PC_WORKER_STARTUP_RETAINED => (SQL_WORKER_STARTUP_RETAINED, &[Bind::Text, Bind::Text]),
        PC_WORKER_STARTUP_EVIDENCE => (SQL_WORKER_STARTUP_EVIDENCE, &[Bind::Text, Bind::Text]),
        PC_ASSIGNMENT_WORKFLOW_APPROVER => (
            SQL_ASSIGNMENT_WORKFLOW_APPROVER,
            &[
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Int,
                Bind::Int,
                Bind::TextOrNull,
                Bind::TextOrNull,
            ],
        ),
        PC_ASSIGNMENT_LIFECYCLE_CLEARANCE => (
            SQL_ASSIGNMENT_LIFECYCLE_CLEARANCE,
            &[
                Bind::Text,
                Bind::Text,
                Bind::TextOrNull,
                Bind::TextOrNull,
                Bind::Text,
            ],
        ),
        PC_PAYROLL_MAPPING_REVIEW => (
            SQL_PAYROLL_MAPPING_REVIEW,
            &[Bind::Text, Bind::Text, Bind::Int, Bind::Text],
        ),
        PC_PAYROLL_RUN_REVIEW => (
            SQL_PAYROLL_RUN_REVIEW,
            &[Bind::Text, Bind::Text, Bind::Int, Bind::Text],
        ),
        PC_PAYROLL_BATCH_REVIEW => (
            SQL_PAYROLL_BATCH_REVIEW,
            &[Bind::Text, Bind::Text, Bind::Int, Bind::Text],
        ),
        PC_UM_GROUP_TECHNOLOGY => (
            SQL_UM_GROUP_TECHNOLOGY,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_UM_GROUP_LIFECYCLE => (SQL_UM_GROUP_LIFECYCLE, &[Bind::Text, Bind::Text]),
        PC_PROTECTED_PERSON_OWNER => (
            SQL_PROTECTED_PERSON_OWNER,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_PROTECTED_PERSON_GUARD => (
            SQL_PROTECTED_PERSON_GUARD,
            &[
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Text,
            ],
        ),
        PC_POS_ASSIGNMENT_LOCK => (
            SQL_POS_ASSIGNMENT_LOCK,
            &[
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Int,
                Bind::Int,
                Bind::TextOrNull,
            ],
        ),
        PC_PMS_HOSPITALITY_ROLES => (
            SQL_PMS_HOSPITALITY_ROLES,
            &[Bind::Text, Bind::Int, Bind::Int, Bind::Text],
        ),
        PC_MIGRATION_BATCH_LOCK => (SQL_MIGRATION_BATCH_LOCK, &[Bind::Text, Bind::Text]),
        PC_FRESH_REVIEWED_CONNECTION => (
            SQL_FRESH_REVIEWED_CONNECTION,
            &[Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_RECOVERY_ADMINISTRATORS => (SQL_RECOVERY_ADMINISTRATORS, &[Bind::Text, Bind::Int]),
        PC_PLATFORM_IDENTITY_PROBE => (SQL_PLATFORM_IDENTITY_PROBE, &[Bind::Text]),
        PC_LIFECYCLE_PREVIEW_ASSIGNMENTS => (
            SQL_LIFECYCLE_PREVIEW_ASSIGNMENTS,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_LIFECYCLE_WORK_REVIEWS => (SQL_LIFECYCLE_WORK_REVIEWS, &[Bind::Text]),
        PC_LIFECYCLE_ROLE_REVISION => (
            SQL_LIFECYCLE_ROLE_REVISION,
            &[Bind::Text, Bind::Text],
        ),
        PC_LIFECYCLE_CONNECTION_PROBE => (
            SQL_LIFECYCLE_CONNECTION_PROBE,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_TECHNOLOGY_CONNECTION_INVENTORY => (
            SQL_TECHNOLOGY_CONNECTION_INVENTORY,
            &[Bind::Text, Bind::Text],
        ),
        PC_TECHNOLOGY_DIRECTORY_MEMBERS => (
            SQL_TECHNOLOGY_DIRECTORY_MEMBERS,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_TECHNOLOGY_OPERATOR_AUTHORITY => (
            SQL_TECHNOLOGY_OPERATOR_AUTHORITY,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_COMMERCIAL_SESSION_BINDING => (SQL_COMMERCIAL_SESSION_BINDING, &[Bind::Text]),
        PC_COMMERCIAL_PROVIDER_SELECTION => (SQL_COMMERCIAL_PROVIDER_SELECTION, &[Bind::Text]),
        PC_INDEPENDENT_REVIEW_LOCK => (
            SQL_INDEPENDENT_REVIEW_LOCK,
            &[Bind::Text, Bind::Text],
        ),
        PC_ROLE_POLICY_LOCK => (SQL_ROLE_POLICY_LOCK, &[Bind::Text, Bind::Text]),
        PC_ASSIGNMENT_ACTIVE_PROBE => (SQL_ASSIGNMENT_ACTIVE_PROBE, &[Bind::Text, Bind::Int]),
        PC_DIRECTORY_STATE_LOCK => (SQL_DIRECTORY_STATE_LOCK, &[Bind::Text]),
        PC_DIRECTORY_STATE => (SQL_DIRECTORY_STATE, &[Bind::Text]),
        PC_MIGRATION_UNLINKED_IDENTITY => (
            SQL_MIGRATION_UNLINKED_IDENTITY,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_TECHNOLOGY_PARENT_EXPIRY => (SQL_TECHNOLOGY_PARENT_EXPIRY, &[Bind::Text]),
        PC_TECHNOLOGY_MEMBERSHIP_SOURCES => {
            (SQL_TECHNOLOGY_MEMBERSHIP_SOURCES, &[Bind::Text])
        }
        PC_TECHNOLOGY_DIRECTORY_CHILDREN => {
            (SQL_TECHNOLOGY_DIRECTORY_CHILDREN, &[Bind::Text])
        }
        PC_COMMERCIAL_CURRENT_AUTHORITY => (
            SQL_COMMERCIAL_CURRENT_AUTHORITY,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_TRANSACTION_DIRECTORY_IDENTITY => (
            SQL_TRANSACTION_DIRECTORY_IDENTITY,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_TRANSACTION_RECEIPT => (SQL_TRANSACTION_RECEIPT, &[Bind::Text]),
        PC_TRANSACTION_RECEIPT_RECORD => (
            SQL_TRANSACTION_RECEIPT_RECORD,
            &[
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Int,
            ],
        ),
        PC_IAM_MIGRATIONS_PAGE => (SQL_IAM_MIGRATIONS_PAGE, &[Bind::Text]),
        PC_IAM_RECENT_AUDIT => (SQL_IAM_RECENT_AUDIT, &[Bind::Text]),
        PC_LIFECYCLE_GPO_ACCOUNTS => (SQL_LIFECYCLE_GPO_ACCOUNTS, &[Bind::Text]),
        PC_DIRECTORY_PREVIEW_CONNECTION => (
            SQL_DIRECTORY_PREVIEW_CONNECTION,
            &[Bind::Text, Bind::Text],
        ),
        PC_DIRECTORY_PREVIEW_LIFECYCLE => (
            SQL_DIRECTORY_PREVIEW_LIFECYCLE,
            &[Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_DIRECTORY_PREVIEW_VERIFIED_ACCOUNT => (
            SQL_DIRECTORY_PREVIEW_VERIFIED_ACCOUNT,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_DIRECTORY_PREVIEW_RELATED_CONNECTIONS => {
            (SQL_DIRECTORY_PREVIEW_RELATED_CONNECTIONS, &[Bind::Text])
        }
        PC_DIRECTORY_PREVIEW_PROTECTED_ACCOUNT => (
            SQL_DIRECTORY_PREVIEW_PROTECTED_ACCOUNT,
            &[Bind::Text, Bind::Text, Bind::Int, Bind::Text],
        ),
        PC_DIRECTORY_PREVIEW_COMPANIES => (SQL_DIRECTORY_PREVIEW_COMPANIES, &[]),
        PC_SRC_ASSIGNMENTS => (SQL_SRC_ASSIGNMENTS, &[]),
        PC_SRC_IAM_MEMBERS => (SQL_SRC_IAM_MEMBERS, &[]),
        PC_SRC_GPO_RULES => (SQL_SRC_GPO_RULES, &[]),
        PC_SRC_IAM_IDENTITIES => (SQL_SRC_IAM_IDENTITIES, &[]),
        PC_SRC_PD_OPERATIONS => (SQL_SRC_PD_OPERATIONS, &[]),
        PC_SRC_GPO_CLAIMS => (SQL_SRC_GPO_CLAIMS, &[]),
        PC_SRC_PD_MEMBERSHIPS => (SQL_SRC_PD_MEMBERSHIPS, &[]),
        PC_SRC_POSITION_POLICIES => (SQL_SRC_POSITION_POLICIES, &[]),
        PC_SRC_IAM_ROLES => (SQL_SRC_IAM_ROLES, &[]),
        PC_SRC_IAM_ROLE_REVISIONS => (SQL_SRC_IAM_ROLE_REVISIONS, &[]),
        PC_SRC_POSITION_JOBS => (SQL_SRC_POSITION_JOBS, &[]),
        PC_SRC_IAM_REVIEWS => (SQL_SRC_IAM_REVIEWS, &[]),
        PC_GUARD_ASSIGNMENT_READ_HEAD => (SQL_GUARD_ASSIGNMENT_READ_HEAD, &[]),
        PC_GUARD_ACTOR_SCOPE_BASE => (SQL_GUARD_ACTOR_SCOPE_BASE, &[]),
        PC_GUARD_ACTOR_SCOPE_AUTHORITY => (SQL_GUARD_ACTOR_SCOPE_AUTHORITY, &[]),
        PC_GUARD_MESSAGING_ACTIVE_ACCOUNT_HEAD => (SQL_GUARD_MESSAGING_ACTIVE_ACCOUNT_HEAD, &[]),
        PC_GUARD_SOCIAL_ASSIGNMENT_HEAD => (SQL_GUARD_SOCIAL_ASSIGNMENT_HEAD, &[]),
        PC_GUARD_PMS_SOURCE_READABLE_HEAD => (SQL_GUARD_PMS_SOURCE_READABLE_HEAD, &[]),
        PC_GUARD_ORG_CHANNEL_ASSIGNMENT => (SQL_GUARD_ORG_CHANNEL_ASSIGNMENT, &[]),
        PC_GUARD_REVOKED_SESSION_PROBE => (SQL_GUARD_REVOKED_SESSION_PROBE, &[]),
        PC_GUARD_REVOKED_SESSION_PROBE_HEAD => (SQL_GUARD_REVOKED_SESSION_PROBE_HEAD, &[]),
        PC_TAIL_R34_MEMBER_VERSION_CAST => (SQL_TAIL_R34_MEMBER_VERSION_CAST, &[]),
        PC_TAIL_R34_MEMBER_VERSION_PLAIN => (SQL_TAIL_R34_MEMBER_VERSION_PLAIN, &[]),
        PC_TAIL_R34_MEMBER_VERSION_GRANT => (SQL_TAIL_R34_MEMBER_VERSION_GRANT, &[]),
        PC_TAIL_R34_MEMBER_VERSION_REPORT => (SQL_TAIL_R34_MEMBER_VERSION_REPORT, &[]),
        PC_TAIL_R34_MEMBER_VERSION_INTERP_HEAD => (SQL_TAIL_R34_MEMBER_VERSION_INTERP_HEAD, &[]),
        PC_TAIL_R35_HR_SEAT_HEAD => (SQL_TAIL_R35_HR_SEAT_HEAD, &[]),
        PC_TAIL_R36_REVOKED_SESSION_HEAD => (SQL_TAIL_R36_REVOKED_SESSION_HEAD, &[]),
        PC_QUEUED_SOCIAL_ASSIGNMENT_EXISTS => (SQL_QUEUED_SOCIAL_ASSIGNMENT_EXISTS, &[]),
        PC_QUEUED_SOCIAL_ACTIVE_CONTEXT_EXISTS => (
            SQL_QUEUED_SOCIAL_ACTIVE_CONTEXT_EXISTS,
            &[],
        ),
        PC_SAME_PERSON_QUERY => (
            SQL_SAME_PERSON_QUERY,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_MEMBER_FOR_SHARE => (SQL_MEMBER_FOR_SHARE, &[Bind::Text, Bind::Text]),
        PC_ASSIGNMENT_ACTIVE_QUERY => {
            (SQL_ASSIGNMENT_ACTIVE_QUERY, &[Bind::Text, Bind::Int])
        }
        PC_ROLE_ALLOWS_ALLOWED => (
            SQL_ROLE_ALLOWS_ALLOWED,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_ROLE_ALLOWS_OK => (
            SQL_ROLE_ALLOWS_OK,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_EMERGENCY_MEMBER_PAIR => {
            (SQL_EMERGENCY_MEMBER_PAIR, &[Bind::Text, Bind::Text])
        }
        PC_ROLE_LOCK => (SQL_ROLE_LOCK, &[Bind::Text, Bind::Text]),
        PC_USER_ID_ATTRIBUTE => (SQL_USER_ID_ATTRIBUTE, &[Bind::Text]),
        PC_REVOKED_SESSION_QUERY => (
            SQL_REVOKED_SESSION_QUERY,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_WORK_CONTEXT_LOCK => {
            (SQL_WORK_CONTEXT_LOCK, &[Bind::Text, Bind::Text])
        }
        PC_ACTIVE_IAM_ROLE_REVISION => (
            SQL_ACTIVE_IAM_ROLE_REVISION,
            &[Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_TECHNOLOGY_ADVISORY_LOCK => (SQL_TECHNOLOGY_ADVISORY_LOCK, &[]),
        PC_CONNECTION_LOOKUP => {
            (SQL_CONNECTION_LOOKUP, &[Bind::Text, Bind::Text])
        }
        PC_LIFECYCLE_GROUP_PROBE => {
            (SQL_LIFECYCLE_GROUP_PROBE, &[Bind::Text, Bind::Text])
        }
        PC_LIFECYCLE_REVIEW_CASE_PROBE => (
            SQL_LIFECYCLE_REVIEW_CASE_PROBE,
            &[Bind::Text, Bind::Text],
        ),
        PC_LIFECYCLE_WORKER_AUTHORITY => {
            (SQL_LIFECYCLE_WORKER_AUTHORITY, &[Bind::Text, Bind::Int])
        }
        PC_ACTIVE_HOLDING_PROFILE_MEMBER => (
            SQL_ACTIVE_HOLDING_PROFILE_MEMBER,
            &[Bind::Text, Bind::Int, Bind::Int, Bind::Int, Bind::Int],
        ),
        PC_FLOW_ROUTING_MEMBERS => (SQL_FLOW_ROUTING_MEMBERS, &[Bind::Text, Bind::Int, Bind::Int]),
        PC_BETA_ACCESS_POLICY => (SQL_BETA_ACCESS_POLICY, &[Bind::Text]),
        PC_COMMERCIAL_SEAT_CANDIDATES => (SQL_COMMERCIAL_SEAT_CANDIDATES, &[Bind::Int, Bind::Int]),
        PC_ORGANIZATION_CHANGE_ASSIGNMENT_ACTIVE => (
            SQL_ORGANIZATION_CHANGE_ASSIGNMENT_ACTIVE,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_LOCK_IAM_REVIEWS_SHARE => (SQL_LOCK_IAM_REVIEWS_SHARE, &[]),
        PC_LIFECYCLE_REVOKE_CASE_ASSIGNMENTS => (
            SQL_LIFECYCLE_REVOKE_CASE_ASSIGNMENTS,
            &[Bind::Int, Bind::Text],
        ),
        PC_LIFECYCLE_REVOKE_CASE_ASSIGNMENTS_PG => (
            SQL_LIFECYCLE_REVOKE_CASE_ASSIGNMENTS_PG,
            &[Bind::Text, Bind::Int],
        ),
        PC_IAM_REVIEW_INSERT => (
            SQL_IAM_REVIEW_INSERT,
            &[
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Json,
                Bind::Text,
                Bind::Text,
                Bind::Int,
                Bind::Text,
            ],
        ),
        PC_IAM_CLEAR_PUBLISHED_WORK_SELECTIONS => (
            SQL_IAM_CLEAR_PUBLISHED_WORK_SELECTIONS,
            &[
                Bind::Text,
                Bind::Text,
            ],
        ),
        PC_LIFECYCLE_WORKER_REVOKE_ASSIGNMENTS => (
            SQL_LIFECYCLE_WORKER_REVOKE_ASSIGNMENTS,
            &[
                Bind::Text,
                Bind::Text,
                Bind::Int,
            ],
        ),
        PC_LIFECYCLE_WORKER_CLEAR_ACTIVE_CONTEXTS => (
            SQL_LIFECYCLE_WORKER_CLEAR_ACTIVE_CONTEXTS,
            &[
                Bind::Text,
                Bind::Text,
            ],
        ),
        PC_LIFECYCLE_WORKER_REVOKE_CASE_ASSIGNMENTS => (
            SQL_LIFECYCLE_WORKER_REVOKE_CASE_ASSIGNMENTS,
            &[
                Bind::Text,
                Bind::Text,
                Bind::Int,
                Bind::Text,
            ],
        ),
        PC_LIFECYCLE_WORKER_REVOKE_CUTOFF => (
            SQL_LIFECYCLE_WORKER_REVOKE_CUTOFF,
            &[
                Bind::Text,
                Bind::Text,
                Bind::Int,
                Bind::Text,
            ],
        ),
        PC_LIFECYCLE_APPLIED_AUDIT_INSERT => (
            SQL_LIFECYCLE_APPLIED_AUDIT_INSERT,
            &[
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Json,
                Bind::Int,
            ],
        ),
        PC_LIFECYCLE_FAIL_REVIEW_CASE => (SQL_LIFECYCLE_FAIL_REVIEW_CASE, &[Bind::Text]),
        PC_CURRENT_ASSIGNMENT_POLICY => (
            SQL_CURRENT_ASSIGNMENT_POLICY,
            &[
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Int,
                Bind::Int,
                Bind::TextOrNull,
                Bind::TextOrNull,
            ],
        ),
        PC_STAFF_TASK_CONFIGURE_GUARD => (
            SQL_STAFF_TASK_CONFIGURE_GUARD,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_COLLABORATION_HOME_PERSON_GUARD => (
            SQL_COLLABORATION_HOME_PERSON_GUARD,
            &[
                Bind::Text,
                Bind::Text,
                Bind::Int,
                Bind::Int,
                Bind::TextOrNull,
                Bind::TextOrNull,
                Bind::TextOrNull,
                Bind::TextOrNull,
                Bind::TextOrNull,
            ],
        ),
        PC_DIRECTORY_ASSIGNMENT_FACTS => (
            SQL_DIRECTORY_ASSIGNMENT_FACTS,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Text, Bind::Int, Bind::Int],
        ),
        PC_ACCESS_REVIEW_ALERT_AUTHORITY => (
            SQL_ACCESS_REVIEW_ALERT_AUTHORITY,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_INVITATION_REVIEW_STATUS => (SQL_INVITATION_REVIEW_STATUS, &[Bind::Text]),
        PC_DIRECTORY_FIELD_STATE => (SQL_DIRECTORY_FIELD_STATE, &[Bind::Text, Bind::Text]),
        PC_DIRECTORY_FIELD_IDENTITIES => (
            SQL_DIRECTORY_FIELD_IDENTITIES,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_RETIREMENT_CLEARANCE_OWNER => (
            SQL_RETIREMENT_CLEARANCE_OWNER,
            &[
                Bind::Text,
                Bind::Text,
                Bind::Int,
                Bind::TextOrNull,
                Bind::TextOrNull,
                Bind::Text,
            ],
        ),
        PC_MIGRATION_MFA_PROBE => (SQL_MIGRATION_MFA_PROBE, &[Bind::Text]),
        PC_PROTECTED_MIGRATION_IDENTITY => {
            (SQL_PROTECTED_MIGRATION_IDENTITY, &[Bind::Text, Bind::Text])
        }
        PC_MIGRATION_IDENTITY_LOCK => (
            SQL_MIGRATION_IDENTITY_LOCK,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_MFA_ENABLED_PROBE => (SQL_MFA_ENABLED_PROBE, &[Bind::Text]),
        PC_SESSION_EXISTS => (SQL_SESSION_EXISTS, &[Bind::Text, Bind::Text]),
        PC_POLICY_GRANT_REVIEW_PROBE => {
            (SQL_POLICY_GRANT_REVIEW_PROBE, &[Bind::Text, Bind::Text])
        }
        PC_PENDING_INVITATION_PROBE => (
            SQL_PENDING_INVITATION_PROBE,
            &[Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_SESSION_IDS_BY_USER => (SQL_SESSION_IDS_BY_USER, &[Bind::Text]),
        PC_SUSPENDED_MEMBER_PROBE => (
            SQL_SUSPENDED_MEMBER_PROBE,
            &[Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_MEMBER_LOCK => (SQL_MEMBER_LOCK, &[Bind::Text, Bind::Text]),
        PC_GRANT_PARENT_GRANTABLE => (
            SQL_GRANT_PARENT_GRANTABLE,
            &[Bind::Text, Bind::Text],
        ),
        PC_GRANT_TARGET_MEMBER => {
            (SQL_GRANT_TARGET_MEMBER, &[Bind::Text, Bind::Text])
        }
        PC_PUBLISHED_ROLE_GRANT => {
            (SQL_PUBLISHED_ROLE_GRANT, &[Bind::Text, Bind::Text])
        }
        PC_GRANT_MODULE_PERMISSIONS => {
            (SQL_GRANT_MODULE_PERMISSIONS, &[Bind::Text, Bind::Text])
        }
        PC_LIFECYCLE_DIRECTORY_GUARD => (
            SQL_LIFECYCLE_DIRECTORY_GUARD,
            &[Bind::TextOrNull, Bind::Text, Bind::Text],
        ),
        PC_BEGIN_SERIALIZABLE => (SQL_BEGIN_SERIALIZABLE, &[]),
        PC_BEGIN_REPEATABLE_READ_ONLY => (SQL_BEGIN_REPEATABLE_READ_ONLY, &[]),
        PC_COMMIT => (SQL_COMMIT, &[]),
        PC_ROLLBACK => (SQL_ROLLBACK, &[]),
        PC_ASSIGNMENT_LOCK_COMPANY => {
            (SQL_ASSIGNMENT_LOCK_COMPANY, &[Bind::Text, Bind::Text])
        }
        PC_ASSIGNMENT_LOCK_PLATFORM => (SQL_ASSIGNMENT_LOCK_PLATFORM, &[Bind::Text]),
        PC_RECOVERY_ADMIN_COMPANY => (
            SQL_RECOVERY_ADMIN_COMPANY,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_RECOVERY_ADMIN_PLATFORM => (
            SQL_RECOVERY_ADMIN_PLATFORM,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_ADMIN_LOCK_COMPANY => (
            SQL_ADMIN_LOCK_COMPANY,
            &[Bind::Text, Bind::Text, Bind::Int, Bind::Text],
        ),
        PC_ADMIN_LOCK_PLATFORM => (
            SQL_ADMIN_LOCK_PLATFORM,
            &[Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_REVOKE_ASSIGNMENT_COMPANY => (
            SQL_REVOKE_ASSIGNMENT_COMPANY,
            &[Bind::Int, Bind::Text],
        ),
        PC_REVOKE_ASSIGNMENT_PLATFORM => (
            SQL_REVOKE_ASSIGNMENT_PLATFORM,
            &[Bind::Int, Bind::Text],
        ),
        PC_PROPOSER_AUTHORITY_COMPANY => (
            SQL_PROPOSER_AUTHORITY_COMPANY,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_PROPOSER_AUTHORITY_PLATFORM => (
            SQL_PROPOSER_AUTHORITY_PLATFORM,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_REVIEWER_AFFECTED_COMPANY => (
            SQL_REVIEWER_AFFECTED_COMPANY,
            &[Bind::Text, Bind::Int, Bind::Text, Bind::Text],
        ),
        PC_REVIEWER_AFFECTED_PLATFORM => (
            SQL_REVIEWER_AFFECTED_PLATFORM,
            &[Bind::Text, Bind::Int, Bind::Text, Bind::Text],
        ),
        PC_INVALIDATE_ROLE_COMPANY => (
            SQL_INVALIDATE_ROLE_COMPANY,
            &[Bind::Text, Bind::Text],
        ),
        PC_INVALIDATE_ROLE_PLATFORM => (SQL_INVALIDATE_ROLE_PLATFORM, &[Bind::Text]),
        PC_TRANSACTION_ASSIGNMENT_COMPANY => (
            SQL_TRANSACTION_ASSIGNMENT_COMPANY,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_TRANSACTION_ASSIGNMENT_PLATFORM => (
            SQL_TRANSACTION_ASSIGNMENT_PLATFORM,
            &[Bind::Text, Bind::Text],
        ),
        PC_RECOVERY_AUTHORITY_COMPANY => (
            SQL_RECOVERY_AUTHORITY_COMPANY,
            &[Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_RECOVERY_AUTHORITY_PLATFORM => (
            SQL_RECOVERY_AUTHORITY_PLATFORM,
            &[Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_RECOVERY_OWNER_COMPANY => (
            SQL_RECOVERY_OWNER_COMPANY,
            &[Bind::Text, Bind::Text, Bind::Int, Bind::Text],
        ),
        PC_RECOVERY_OWNER_PLATFORM => (
            SQL_RECOVERY_OWNER_PLATFORM,
            &[Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_GRANT_PARENT_LOCK_COMPANY => {
            (SQL_GRANT_PARENT_LOCK_COMPANY, &[Bind::Text])
        }
        PC_GRANT_PARENT_LOCK_PLATFORM => {
            (SQL_GRANT_PARENT_LOCK_PLATFORM, &[Bind::Text])
        }
        PC_GRANT_REVIEWER_EXPIRY_COMPANY => {
            (SQL_GRANT_REVIEWER_EXPIRY_COMPANY, &[Bind::Text])
        }
        PC_GRANT_REVIEWER_EXPIRY_PLATFORM => {
            (SQL_GRANT_REVIEWER_EXPIRY_PLATFORM, &[Bind::Text])
        }
        PC_API_USER_ASSIGNMENT_COMPANY => (
            SQL_API_USER_ASSIGNMENT_COMPANY,
            &[Bind::Text, Bind::Text],
        ),
        PC_API_USER_ASSIGNMENT_PLATFORM => {
            (SQL_API_USER_ASSIGNMENT_PLATFORM, &[Bind::Text])
        }
        PC_API_USER_GRANT_LOCKS_COMPANY => (
            SQL_API_USER_GRANT_LOCKS_COMPANY,
            &[Bind::Text, Bind::Text],
        ),
        PC_API_USER_GRANT_LOCKS_PLATFORM => {
            (SQL_API_USER_GRANT_LOCKS_PLATFORM, &[Bind::Text])
        }
        PC_DIRECTORY_REVOKE_COMPANY => (
            SQL_DIRECTORY_REVOKE_COMPANY,
            &[Bind::Int, Bind::Text],
        ),
        PC_DIRECTORY_REVOKE_PLATFORM => (
            SQL_DIRECTORY_REVOKE_PLATFORM,
            &[Bind::Int, Bind::Text],
        ),
        PC_IAM_AUDIT_FEED => (
            SQL_IAM_AUDIT_FEED,
            &[
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::TextOrNull,
            ],
        ),
        PC_REVIEW_CAMPAIGN_PAGE => (SQL_REVIEW_CAMPAIGN_PAGE, &[Bind::Text]),
        PC_DIRECTORY_IDENTITY_LINKS => (
            SQL_DIRECTORY_IDENTITY_LINKS,
            &[Bind::Text, Bind::Json],
        ),
        PC_DIRECTORY_AFFECTED_POSITIONS => (
            SQL_DIRECTORY_AFFECTED_POSITIONS,
            &[Bind::Json, Bind::Json],
        ),
        PC_DIRECTORY_COMPANY_NAMES => (SQL_DIRECTORY_COMPANY_NAMES, &[Bind::Json]),
        PC_DIRECTORY_AFFECTED_PEOPLE => (
            SQL_DIRECTORY_AFFECTED_PEOPLE,
            &[Bind::Json, Bind::Json],
        ),
        PC_DIRECTORY_MEMBERSHIP_CLAIMS => (
            SQL_DIRECTORY_MEMBERSHIP_CLAIMS,
            &[Bind::Text, Bind::Text, Bind::Json],
        ),
        PC_USER_ID_NAME_EMAIL_JSON => (SQL_USER_ID_NAME_EMAIL_JSON, &[Bind::Json]),
        PC_USER_ID_NAME_JSON => (SQL_USER_ID_NAME_JSON, &[Bind::Json]),
        PC_PRINCIPAL_DISPLAY_IDS => (SQL_PRINCIPAL_DISPLAY_IDS, &[Bind::Json]),
        PC_USER_ID_NAME_EMAIL_NAMES => (SQL_USER_ID_NAME_EMAIL_NAMES, &[Bind::Json]),
        PC_ACTIVE_RECIPIENTS_JSON => (
            SQL_ACTIVE_RECIPIENTS_JSON,
            &[Bind::Text, Bind::Json, Bind::Int, Bind::Int],
        ),
        PC_EXEC_ACTIVE_CONTEXT_ASSIGNMENTS_JSON => (
            SQL_EXEC_ACTIVE_CONTEXT_ASSIGNMENTS_JSON,
            &[Bind::Text, Bind::Int, Bind::Json],
        ),
        PC_CAMPAIGN_ITEMS_JSON => (
            SQL_CAMPAIGN_ITEMS_JSON,
            &[Bind::Text, Bind::Json],
        ),
        PC_COMMERCIAL_SEAT_ACCOUNTS_JSON => {
            (SQL_COMMERCIAL_SEAT_ACCOUNTS_JSON, &[Bind::Json])
        }
        PC_SESSION_IDS_LOCK_JSON => (SQL_SESSION_IDS_LOCK_JSON, &[Bind::Json]),
        PC_IAM_ROLES_JSON => (
            SQL_IAM_ROLES_JSON,
            &[Bind::Text, Bind::Json],
        ),
        PC_BETA_REVIEWED_ROLE_GUARD => (
            SQL_BETA_REVIEWED_ROLE_GUARD,
            &[Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_SESSION_LOCAL_SHARE => {
            (SQL_SESSION_LOCAL_SHARE, &[Bind::Text, Bind::Text])
        }
        PC_PLATFORM_ASSIGNMENT_SHARE => (
            SQL_PLATFORM_ASSIGNMENT_SHARE,
            &[Bind::Text, Bind::Text, Bind::Text, Bind::Int, Bind::Int],
        ),
        PC_WORKFLOW_ACTIVE_CONTEXT_LOCK => {
            (SQL_WORKFLOW_ACTIVE_CONTEXT_LOCK, &[Bind::Text, Bind::Text])
        }
        PC_ASSIGNMENT_SHARE => (SQL_ASSIGNMENT_SHARE, &[Bind::Text]),
        PC_WORKFLOW_ACTIVE_GRANT => (
            SQL_WORKFLOW_ACTIVE_GRANT,
            &[
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Int,
                Bind::Int,
                Bind::Int,
                Bind::Int,
            ],
        ),
        PC_DIRECTORY_REFRESH_MEMBER => (
            SQL_DIRECTORY_REFRESH_MEMBER,
            &[Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_PAYROLL_CANCELLATION_LOCK => {
            (SQL_PAYROLL_CANCELLATION_LOCK, &[Bind::Text])
        }
        PC_PRIVATE_START_SESSION_EMAIL => {
            (SQL_PRIVATE_START_SESSION_EMAIL, &[Bind::Text])
        }
        PC_PRIVATE_FILE_DENIAL_IMAGE => (
            SQL_PRIVATE_FILE_DENIAL_IMAGE_PLAN.as_str(),
            &[
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::TextOrNull,
            ],
        ),
        PC_DEVICE_ACTIVE_SESSION => (SQL_DEVICE_ACTIVE_SESSION, &[Bind::Text]),
        PC_IAM_AUTH_DIRECTORY_IDENTITY => (
            SQL_IAM_AUTH_DIRECTORY_IDENTITY,
            &[Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_BEGIN_READ_COMMITTED => (SQL_BEGIN_READ_COMMITTED, &[]),
        PC_SET_LOCK_TIMEOUT => (SQL_SET_LOCK_TIMEOUT, &[]),
        PC_LOCK_SESSION_EXCLUSIVE => (SQL_LOCK_SESSION_EXCLUSIVE, &[]),
        PC_SAVEPOINT_PROVIDER_CONTEXT => (SQL_SAVEPOINT_PROVIDER_CONTEXT, &[]),
        PC_LOCK_PROVIDER_CONTEXTS => (SQL_LOCK_PROVIDER_CONTEXTS, &[]),
        PC_RELEASE_SAVEPOINT_PROVIDER_CONTEXT => (SQL_RELEASE_SAVEPOINT_PROVIDER_CONTEXT, &[]),
        PC_ROLLBACK_TO_SAVEPOINT_PROVIDER_CONTEXT => (SQL_ROLLBACK_TO_SAVEPOINT_PROVIDER_CONTEXT, &[]),
        PC_LOCK_PLATFORM_COMMERCIAL_SHARE => (SQL_LOCK_PLATFORM_COMMERCIAL_SHARE, &[]),
        PC_LOCK_SSO_BINDINGS_SHARE => (SQL_LOCK_SSO_BINDINGS_SHARE, &[]),
        PC_PLATFORM_CONTEXT_ASSIGNMENTS => (
            SQL_PLATFORM_CONTEXT_ASSIGNMENTS,
            &[Bind::Text, Bind::Int, Bind::Int],
        ),
        PC_INSPECTOR_MEMBER_PERSON => {
            (SQL_INSPECTOR_MEMBER_PERSON, &[Bind::Text, Bind::Text])
        }
        PC_INSPECTOR_MEMBER_ALIASES => {
            (SQL_INSPECTOR_MEMBER_ALIASES, &[Bind::Text, Bind::Text])
        }
        PC_BETA_ACCEPTED_ASSIGNMENT => (
            SQL_BETA_ACCEPTED_ASSIGNMENT,
            &[Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_BETA_REVIEWED_INVITATION => (
            SQL_BETA_REVIEWED_INVITATION,
            &[Bind::Text, Bind::Text],
        ),
        PC_BETA_INVITER_GUARD => (
            SQL_BETA_INVITER_GUARD,
            &[Bind::Text, Bind::Text, Bind::Int, Bind::Int],
        ),
        PC_BETA_REVIEWED_PARENT_GUARD => (
            SQL_BETA_REVIEWED_PARENT_GUARD,
            &[Bind::Text, Bind::Int, Bind::Text, Bind::Text, Bind::Int],
        ),
        PC_SAME_PERSON_PROBE => (
            SQL_SAME_PERSON_PROBE,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_ASSIGNMENT_VERSION_BY_COMPANY_USER => (
            SQL_ASSIGNMENT_VERSION_BY_COMPANY_USER,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_EXECUTIVE_CONNECTION_SELECTED_GRANT => (
            SQL_EXECUTIVE_CONNECTION_SELECTED_GRANT,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_USER_EXTENDED_NAME_EMAIL => (SQL_USER_EXTENDED_NAME_EMAIL, &[Bind::Text]),
        PC_ROLE_ALLOWS_QUERY => (
            SQL_ROLE_ALLOWS_QUERY,
            &[Bind::Text, Bind::Text, Bind::Text],
        ),
        PC_IAM_PUBLISHED_ROLE => (
            SQL_IAM_PUBLISHED_ROLE,
            &[Bind::Text, Bind::Text],
        ),
        PC_DIRECTORY_MAPPING_PREVIEW => (
            SQL_DIRECTORY_MAPPING_PREVIEW,
            &[Bind::Text, Bind::Text],
        ),
        IA_WORKFORCE_ACTOR_SCOPE_BASE => (
            SQL_WORKFORCE_ACTOR_SCOPE_BASE,
            &[
                Bind::Text,
                Bind::TextOrNull,
                Bind::TextOrNull,
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::TextOrNull,
                Bind::Text,
                Bind::Text,
                Bind::IntOrNull,
                Bind::Text,
                Bind::Text,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::IntOrNull,
            ],
        ),
        IA_WORKFORCE_ACTOR_SCOPE_AUTHORITY => (
            SQL_WORKFORCE_ACTOR_SCOPE_AUTHORITY,
            &[
                Bind::Text,
                Bind::TextOrNull,
                Bind::TextOrNull,
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::TextOrNull,
                Bind::Text,
                Bind::Text,
                Bind::IntOrNull,
                Bind::Text,
                Bind::Text,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Int,
                Bind::Int,
            ],
        ),
        IA_WORKFORCE_ACTOR_SCOPE_HR => (
            SQL_WORKFORCE_ACTOR_SCOPE_HR,
            &[
                Bind::Text,
                Bind::TextOrNull,
                Bind::TextOrNull,
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::TextOrNull,
                Bind::Text,
                Bind::Text,
                Bind::IntOrNull,
                Bind::Text,
                Bind::Text,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::Text,
                Bind::Text,
                Bind::Int,
                Bind::Text,
            ],
        ),
        IA_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR => (
            SQL_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR,
            &[
                Bind::Text,
                Bind::TextOrNull,
                Bind::TextOrNull,
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::TextOrNull,
                Bind::Text,
                Bind::Text,
                Bind::IntOrNull,
                Bind::Text,
                Bind::Text,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::IntOrNull,
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Text,
                Bind::Int,
                Bind::Int,
                Bind::Text,
                Bind::Text,
                Bind::Int,
                Bind::Text,
            ],
        ),
        PC_EXEC_ACTIVE_METRIC_DEFAULT_HOLDING => (SQL_EXEC_ACTIVE_METRIC_DEFAULT_HOLDING, &[Bind::Text, Bind::Int, Bind::Int, Bind::Int]),
        PC_EXEC_ACTIVE_METRIC_DEFAULT_BRANCH => (SQL_EXEC_ACTIVE_METRIC_DEFAULT_BRANCH, &[Bind::Text, Bind::Int, Bind::Int, Bind::Int, Bind::Text, Bind::Text]),
        PC_EXEC_ACTIVE_METRIC_DEFAULT_DEPARTMENT => (SQL_EXEC_ACTIVE_METRIC_DEFAULT_DEPARTMENT, &[Bind::Text, Bind::Int, Bind::Int, Bind::Int, Bind::TextOrNull, Bind::Text]),
        PC_EXEC_ACTIVE_METRIC_STATUS_HOLDING => (SQL_EXEC_ACTIVE_METRIC_STATUS_HOLDING, &[Bind::Text, Bind::Int, Bind::Int, Bind::Int]),
        PC_EXEC_ACTIVE_METRIC_STATUS_BRANCH => (SQL_EXEC_ACTIVE_METRIC_STATUS_BRANCH, &[Bind::Text, Bind::Int, Bind::Int, Bind::Int, Bind::Text, Bind::Text]),
        PC_EXEC_ACTIVE_METRIC_STATUS_DEPARTMENT => (SQL_EXEC_ACTIVE_METRIC_STATUS_DEPARTMENT, &[Bind::Text, Bind::Int, Bind::Int, Bind::Int, Bind::TextOrNull, Bind::Text]),
        PC_EXEC_ACTIVE_METRIC_BRANCH_HOLDING => (SQL_EXEC_ACTIVE_METRIC_BRANCH_HOLDING, &[Bind::Text, Bind::Int, Bind::Int, Bind::Int]),
        PC_EXEC_ACTIVE_METRIC_BRANCH_BRANCH => (SQL_EXEC_ACTIVE_METRIC_BRANCH_BRANCH, &[Bind::Text, Bind::Int, Bind::Int, Bind::Int, Bind::Text, Bind::Text]),
        PC_EXEC_ACTIVE_METRIC_BRANCH_DEPARTMENT => (SQL_EXEC_ACTIVE_METRIC_BRANCH_DEPARTMENT, &[Bind::Text, Bind::Int, Bind::Int, Bind::Int, Bind::TextOrNull, Bind::Text]),
        PC_EXEC_ACTIVE_METRIC_DEPARTMENT_HOLDING => (SQL_EXEC_ACTIVE_METRIC_DEPARTMENT_HOLDING, &[Bind::Text, Bind::Int, Bind::Int, Bind::Int]),
        PC_EXEC_ACTIVE_METRIC_DEPARTMENT_BRANCH => (SQL_EXEC_ACTIVE_METRIC_DEPARTMENT_BRANCH, &[Bind::Text, Bind::Int, Bind::Int, Bind::Int, Bind::Text, Bind::Text]),
        PC_EXEC_ACTIVE_METRIC_DEPARTMENT_DEPARTMENT => (SQL_EXEC_ACTIVE_METRIC_DEPARTMENT_DEPARTMENT, &[Bind::Text, Bind::Int, Bind::Int, Bind::Int, Bind::TextOrNull, Bind::Text]),
        PC_EXEC_PENDING_METRIC_DEFAULT_HOLDING => (SQL_EXEC_PENDING_METRIC_DEFAULT_HOLDING, &[Bind::Text]),
        PC_EXEC_PENDING_METRIC_DEFAULT_BRANCH => (SQL_EXEC_PENDING_METRIC_DEFAULT_BRANCH, &[Bind::Text, Bind::Text, Bind::Text]),
        PC_EXEC_PENDING_METRIC_DEFAULT_DEPARTMENT => (SQL_EXEC_PENDING_METRIC_DEFAULT_DEPARTMENT, &[Bind::Text, Bind::TextOrNull, Bind::Text]),
        PC_EXEC_PENDING_METRIC_STATUS_HOLDING => (SQL_EXEC_PENDING_METRIC_STATUS_HOLDING, &[Bind::Text]),
        PC_EXEC_PENDING_METRIC_STATUS_BRANCH => (SQL_EXEC_PENDING_METRIC_STATUS_BRANCH, &[Bind::Text, Bind::Text, Bind::Text]),
        PC_EXEC_PENDING_METRIC_STATUS_DEPARTMENT => (SQL_EXEC_PENDING_METRIC_STATUS_DEPARTMENT, &[Bind::Text, Bind::TextOrNull, Bind::Text]),
        PC_EXEC_PENDING_METRIC_BRANCH_HOLDING => (SQL_EXEC_PENDING_METRIC_BRANCH_HOLDING, &[Bind::Text]),
        PC_EXEC_PENDING_METRIC_BRANCH_BRANCH => (SQL_EXEC_PENDING_METRIC_BRANCH_BRANCH, &[Bind::Text, Bind::Text, Bind::Text]),
        PC_EXEC_PENDING_METRIC_BRANCH_DEPARTMENT => (SQL_EXEC_PENDING_METRIC_BRANCH_DEPARTMENT, &[Bind::Text, Bind::TextOrNull, Bind::Text]),
        PC_EXEC_PENDING_METRIC_DEPARTMENT_HOLDING => (SQL_EXEC_PENDING_METRIC_DEPARTMENT_HOLDING, &[Bind::Text]),
        PC_EXEC_PENDING_METRIC_DEPARTMENT_BRANCH => (SQL_EXEC_PENDING_METRIC_DEPARTMENT_BRANCH, &[Bind::Text, Bind::Text, Bind::Text]),
        PC_EXEC_PENDING_METRIC_DEPARTMENT_DEPARTMENT => (SQL_EXEC_PENDING_METRIC_DEPARTMENT_DEPARTMENT, &[Bind::Text, Bind::TextOrNull, Bind::Text]),
        _ => return Err(invalid()),
    };
    if values.len() != binds.len()
        || !values
            .iter()
            .zip(binds)
            .all(|(value, bind)| valid_value(*bind, value))
    {
        return Err(invalid());
    }
    Ok(ControlReadPlan {
        sql,
        values: values.to_vec(),
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ControlReadTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

struct StateData {
    targets: BTreeMap<(String, String), ControlReadTarget>,
    executor: Option<Arc<dyn ControlReadExecutePort>>,
}

fn unique(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first.map(|value| value.to_str().map_err(|_| invalid())).transpose()
}

fn valid_origin(value: &str) -> bool {
    value.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_'))
}

fn decode(body: &[u8]) -> Result<(String, Vec<Value>), BusinessError> {
    #[derive(Deserialize)]
    struct Wire {
        kind: String,
        #[serde(default)]
        values: Vec<Value>,
    }
    let wire: Wire = serde_json::from_slice(body).map_err(|_| invalid())?;
    if wire.kind.is_empty() || wire.kind.chars().count() > 160 || wire.values.len() > 64 {
        return Err(invalid());
    }
    Ok((wire.kind, wire.values))
}

async fn read_plan(
    State(state): State<Arc<StateData>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let host = unique(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(invalid)?;
        let target = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(invalid)?
            .clone();
        match unique(&headers, ORIGIN_HEADER)? {
            Some(value) if value == target.origin => {}
            _ => {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "ORIGIN_FORBIDDEN",
                    "Use the application origin.",
                ));
            }
        }
        let actor = unique(&headers, CONTEXT_USER)?
            .filter(|value| valid_actor(value))
            .unwrap_or_default();
        if state.executor.is_some() && actor.is_empty() {
            return Err(BusinessError::new(
                FailureKind::Unauthenticated,
                "SIGN_IN_REQUIRED",
                "Sign in to read this plan.",
            ));
        }
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let (kind, values) = decode(&body)?;
        let planned = plan(&kind, &values)?;
        let mut data = json!({"data":{"kind":kind,"planRef":plan_ref(&kind,&values),"sql":planned.sql,"values":planned.values}});
        if let Some(executor) = &state.executor {
            if let Some(executed) = executor
                .execute_read(ControlReadExecuteRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &headers,
                    actor,
                    kind: &kind,
                    values: &values,
                })
                .await?
            {
                data = with_executed(data, executed)?;
            }
        }
        Ok(data)
    }
    .await;
    match result {
        Ok(value) => {
            let mut response = (StatusCode::OK, Json(value)).into_response();
            response.headers_mut().insert(
                header::CACHE_CONTROL,
                header::HeaderValue::from_static("private, no-store"),
            );
            response
        }
        Err(error) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({"error":{"code":error.code,"message":error.message}})),
        )
            .into_response(),
    }
}

pub fn router_for_holdings(
    targets: Vec<ControlReadTarget>,
) -> Result<Router, BusinessError> {
    router_for_holdings_with_executor(targets, None)
}

pub fn router_for_holdings_with_executor(
    targets: Vec<ControlReadTarget>,
    executor: Option<Arc<dyn ControlReadExecutePort>>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    target,
                )
                .is_some()
        {
            return Err(invalid());
        }
    }
    if configured.is_empty() {
        return Err(invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/identity-access/control-read-plan",
            post(read_plan),
        )
        .with_state(Arc::new(StateData {
            targets: configured,
            executor,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::control_read_plan_execute::{
        ControlReadExecuteFuture, ControlReadExecutePort, ControlReadExecuteRequest,
        MAX_ROWS as EXEC_MAX_ROWS,
    };
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::net::SocketAddr;

    fn target(host: &str) -> ControlReadTarget {
        ControlReadTarget {
            host: host.into(),
            holding_slug: "acme".into(),
            origin: format!("https://{host}"),
        }
    }


    #[test]
    fn people_access_snapshot_plans_pin_fixed_selects() {
        let cases: [(&str, &str, &str, usize, Vec<Value>); 8] = [
            (PC_PEOPLE_ACCESS_EXTERNAL_ORGS, SQL_PEOPLE_ACCESS_EXTERNAL_ORGS, "fd35fd6677c94a4a6b639ba216a33b68de94e68fea06b56fc169a24b89ebc1b0", 95, vec![Value::from("c1")]),
            (PC_PEOPLE_ACCESS_EXTERNAL_TEAMS, SQL_PEOPLE_ACCESS_EXTERNAL_TEAMS, "4ecfca98c8908e0332c4d026cce05e75e4ca960003ae23f52200166fee240ede", 150, vec![Value::from("c1")]),
            (PC_PEOPLE_ACCESS_EXTERNAL_SUBJECTS, SQL_PEOPLE_ACCESS_EXTERNAL_SUBJECTS, "99dd618cecc131c194756842b0b311325f7d8d4f3f3ef820be793dba1f93938c", 315, vec![Value::from("c1")]),
            (PC_PEOPLE_ACCESS_ROLES, SQL_PEOPLE_ACCESS_ROLES, "8e565a0b73ba07a17f7b9ff793c42a0f6df7d029eed05fac5f1c02ca14ec9d39", 363, vec![Value::from("c1")]),
            (PC_PEOPLE_ACCESS_ASSIGNMENTS, SQL_PEOPLE_ACCESS_ASSIGNMENTS, "9577142cdc268655fca4cc0034e4026864bbf6fd2c5b73375d7edb31715336ae", 256, vec![Value::from(1_700_000_000_000_i64), Value::from("c1")]),
            (PC_PEOPLE_ACCESS_PARENT_ASSIGNMENT, SQL_PEOPLE_ACCESS_PARENT_ASSIGNMENT, "247bf0768ba7249df91a7b1abaae53d1e59e93bc659d8d617ccf466bd15541e2", 63, vec![Value::from("c1"), Value::from("c1")]),
            (PC_PEOPLE_ACCESS_MEMBERS, SQL_PEOPLE_ACCESS_MEMBERS, "7771610120fe1164728b497fb2e54a6816ae453ea9f0ef06557ecd7b26c9f1c0", 73, vec![Value::from("c1")]),
            (PC_PEOPLE_ACCESS_INTERNAL_SUBJECTS, SQL_PEOPLE_ACCESS_INTERNAL_SUBJECTS, "231bc6cdb2919ebc306fb90b7013348c8b999dfc047cb824c1b0258f583f9796", 117, vec![Value::from("c1")]),
        ];
        for (kind, sql, sha, bytes, values) in &cases {
            let planned = plan(kind, values).unwrap();
            assert_eq!(planned.sql, *sql, "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
            assert_eq!(planned.sql.len(), *bytes, "{kind}");
            assert_eq!(sha256(planned.sql), *sha, "{kind}");
            assert!(planned.sql.starts_with("SELECT "), "{kind}");
        }
    }


    #[test]
    fn approval_guard_probes_pin_closed_statements() {
        let cases: [(&str, &str, &str, usize, Vec<Value>); 4] = [
            (PC_APPROVAL_OVERRIDE_AUTHORITY, SQL_APPROVAL_OVERRIDE_AUTHORITY, "2c25519aeadbc58af6653df9e28fd682e4759c60278fd6b543b065ab048243eb", 1010, vec![Value::from("c1"), Value::from("c1"), Value::from("c1"), Value::Null, Value::Null]),
            (PC_APPROVAL_OVERRIDE_CURRENT, SQL_APPROVAL_OVERRIDE_CURRENT, "1377166cc37d4bb5166f4d99fbe532d3defe467cf5916849f5b14913a2849d68", 1418, vec![Value::from("c1"), Value::from("c1"), Value::from("c1"), Value::Null, Value::Null]),
            (PC_APPROVAL_SCOPED_ROLE, SQL_APPROVAL_SCOPED_ROLE, "9aef7ac64c0d34e512d61b54622d1e718a89440b8231ef0456f93b31edfd9ba8", 515, vec![Value::from("c1"), Value::from("c1"), Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from("c1"), Value::Null, Value::Null]),
            (PC_APPROVAL_DECISION_ROLE, SQL_APPROVAL_DECISION_ROLE, "006b6dff4b9e3d2ee561dd7492af8da535c5129140386c1967dba19f59e99523", 96, vec![Value::from("c1"), Value::from("c1")]),
        ];
        for (kind, sql, sha, bytes, values) in &cases {
            let planned = plan(kind, values).unwrap();
            assert_eq!(planned.sql, *sql, "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
            assert_eq!(planned.sql.len(), *bytes, "{kind}");
            assert_eq!(sha256(planned.sql), *sha, "{kind}");
            assert!(planned.sql.starts_with("EXISTS(") || planned.sql.starts_with("SELECT ") || planned.sql.starts_with("NOT "), "{kind}");
        }
    }

    #[test]
    fn attachment_version_write_plans_pin_closed_statements() {
        let cases: [(&str, &str, &str, usize); 2] = [
            (PC_ATTACHMENT_REVIEW_VERSION_STEP, SQL_ATTACHMENT_REVIEW_VERSION_STEP, "7b2e2affe939f6318b8068e24c9f1f7f51e4956c6ef82bbb78f78fe1e79f1967", 65),
            (PC_ATTACHMENT_MIGRATION_VERSION_STEP, SQL_ATTACHMENT_MIGRATION_VERSION_STEP, "63663220c634e9616a069bfdf6dc08760a289085161eeca86fad4c2c602c760b", 68),
        ];
        for (kind, sql, sha, bytes) in &cases {
            let planned = plan(kind, &[Value::from("a1"), Value::from(3_i64)]).unwrap();
            assert_eq!(planned.sql, *sql, "{kind}");
            assert_eq!(planned.sql.len(), *bytes, "{kind}");
            assert_eq!(sha256(planned.sql), *sha, "{kind}");
            assert!(planned.sql.starts_with("UPDATE "), "{kind}");
        }
    }

    #[test]
    fn plans_are_byte_identical_to_the_pinned_control_statements() {
        for (kind, sql, count) in [
            (PC_REVOKED_SESSION, SQL_REVOKED_SESSION, 3),
            (PC_PLATFORM_ASSIGNMENTS, SQL_PLATFORM_ASSIGNMENTS, 1),
            (PC_PROVIDER_CONTEXT, SQL_PROVIDER_CONTEXT, 1),
            (PC_WORKSPACE_PREFERENCE, SQL_WORKSPACE_PREFERENCE, 1),
            (PC_CONTEXT_RECEIPT, SQL_CONTEXT_RECEIPT, 1),
            (PC_CONNECTION_ROUTE, SQL_CONNECTION_ROUTE, 1),
            (PC_MFA_ENABLED, SQL_MFA_ENABLED, 1),
            (PC_INVITATION_WAITING, SQL_INVITATION_WAITING, 1),
            (PC_DELIVERABLE_INVITATION, SQL_DELIVERABLE_INVITATION, 1),
            (PC_PREF_BINDING_PROBE, SQL_PREF_BINDING_PROBE, 1),
            (PC_PREF_SESSION_SHARE, SQL_PREF_SESSION_SHARE, 1),
            (PC_PREF_SESSION_IMAGE, SQL_PREF_SESSION_IMAGE, 1),
            (PC_PREF_BINDING_SHARE, SQL_PREF_BINDING_SHARE, 1),
            (PC_PREF_PARENT_BINDING_SHARE, SQL_PREF_PARENT_BINDING_SHARE, 1),
            (PC_WORKFLOW_ACTIVE_CONTEXT, SQL_WORKFLOW_ACTIVE_CONTEXT, 2),
            (PC_QUEUED_ASSIGNMENT_VERSION, SQL_QUEUED_ASSIGNMENT_VERSION, 4),
            (PC_DIAGNOSIS_PLATFORM_ASSIGNMENTS, SQL_DIAGNOSIS_PLATFORM_ASSIGNMENTS, 1),
            (PC_DIAGNOSIS_MEMBER_PROBE, SQL_DIAGNOSIS_MEMBER_PROBE, 1),
            (PC_DIAGNOSIS_ASSIGNMENTS, SQL_DIAGNOSIS_ASSIGNMENTS, 1),
            (PC_WORKER_STARTUP_MEMBERS, SQL_WORKER_STARTUP_MEMBERS, 2),
            (PC_WORKER_STARTUP_LINKAGE, SQL_WORKER_STARTUP_LINKAGE, 2),
            (PC_WORKER_STARTUP_RETAINED, SQL_WORKER_STARTUP_RETAINED, 2),
            (PC_WORKER_STARTUP_EVIDENCE, SQL_WORKER_STARTUP_EVIDENCE, 2),
        ] {
            let values = vec![Value::from("v"); count];
            let planned = plan(kind, &values).unwrap();
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.values.len(), count, "{kind}");
            assert!(planned.sql.starts_with("SELECT "), "{kind}");
            assert!(!planned.sql.contains("INSERT INTO"), "{kind}");
            assert!(!planned.sql.contains("DELETE FROM"), "{kind}");
            assert!(!planned.sql.contains("UPDATE "), "{kind}");
        }
        assert_eq!(plan("unknown", &[]).unwrap_err().code, "IDENTITY_CONTROL_READ_PLAN_INVALID");
    }

    #[test]
    fn pos_holding_assignment_role_plan_pins_the_retired_r28_statement() {
        let planned = plan(
            PC_POS_HOLDING_ASSIGNMENT_ROLE,
            &[
                Value::from("a1"),
                Value::from("u1"),
                Value::from("c1"),
                Value::from(1_700_000_000_000_i64),
                Value::from(1_700_000_000_000_i64),
            ],
        )
        .unwrap();
        assert_eq!(planned.sql, SQL_POS_HOLDING_ASSIGNMENT_ROLE);
        assert_eq!(planned.sql.len(), 154);
        assert_eq!(
            sha256(planned.sql),
            "e7541bf53b7afcd79416a84096c9a3ac43c6824677dfd3bab9a247fc68f066eb"
        );
        assert_eq!(planned.values.len(), 5);
        // Nullable identity binds keep the retired TS `one(db, sql, ...)`
        // semantics: an absent id/company plans a statement that matches no
        // row instead of minting a role.
        let absent = plan(
            PC_POS_HOLDING_ASSIGNMENT_ROLE,
            &[
                Value::Null,
                Value::Null,
                Value::Null,
                Value::from(1_700_000_000_000_i64),
                Value::from(1_700_000_000_000_i64),
            ],
        )
        .unwrap();
        assert_eq!(absent.sql, SQL_POS_HOLDING_ASSIGNMENT_ROLE);
        assert_eq!(
            plan(PC_POS_HOLDING_ASSIGNMENT_ROLE, &[Value::from("a1")]).unwrap_err().code,
            "IDENTITY_CONTROL_READ_PLAN_INVALID"
        );
        assert_eq!(
            plan(
                PC_POS_HOLDING_ASSIGNMENT_ROLE,
                &[
                    Value::from("a1"),
                    Value::from("u1"),
                    Value::from("c1"),
                    Value::from("now"),
                    Value::from(1_700_000_000_000_i64),
                ],
            )
            .unwrap_err()
            .code,
            "IDENTITY_CONTROL_READ_PLAN_INVALID"
        );
    }

    fn sha256(value: &str) -> String {
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(value.as_bytes());
        let mut out = String::with_capacity(64);
        for byte in digest {
            use std::fmt::Write;
            let _ = write!(out, "{byte:02x}");
        }
        out
    }

    #[test]
    fn diagnosis_plans_pin_three_static_single_bind_reads() {
        for (kind, sql, sha, bytes) in [
            (
                PC_DIAGNOSIS_PLATFORM_ASSIGNMENTS,
                SQL_DIAGNOSIS_PLATFORM_ASSIGNMENTS,
                "b7c983288f3c6cf06570336190a5b8a2d51623bcbfcaa1889eabae82aa124306",
                87,
            ),
            (
                PC_DIAGNOSIS_MEMBER_PROBE,
                SQL_DIAGNOSIS_MEMBER_PROBE,
                "de943279962f366dbf7a96ff64802a8adfcf31237d3e629acbb0daca3b22b813",
                49,
            ),
            (
                PC_DIAGNOSIS_ASSIGNMENTS,
                SQL_DIAGNOSIS_ASSIGNMENTS,
                "9725070043e9c2c53adf3b00a903855ecb8ae3285087503d28b3fd9ff5e647b0",
                124,
            ),
        ] {
            let planned = plan(kind, &[Value::from("user-1")]).unwrap();
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), 1, "{kind}");
            assert_eq!(planned.sql.len(), bytes, "{kind}");
            assert_eq!(sha256(planned.sql), sha, "{kind}");
            assert!(planned.sql.starts_with("SELECT "), "{kind}");
            assert!(!planned.sql.contains("FOR "), "{kind}");
        }
        assert!(plan(PC_DIAGNOSIS_MEMBER_PROBE, &[]).is_err());
        assert!(plan(PC_DIAGNOSIS_MEMBER_PROBE, &[Value::from("a"), Value::from("b")]).is_err());
        assert!(plan(PC_DIAGNOSIS_MEMBER_PROBE, &[Value::from(7)]).is_err());
    }

    #[test]
    fn worker_startup_plans_pin_static_membership_reads() {
        for (kind, sql, sha, bytes) in [
            (
                PC_WORKER_STARTUP_MEMBERS,
                SQL_WORKER_STARTUP_MEMBERS,
                "92c4f60bca00bc3bfa07fe04c84eae276bddd36d816c9aa82ae16fc71d62e9be",
                277,
            ),
            (
                PC_WORKER_STARTUP_LINKAGE,
                SQL_WORKER_STARTUP_LINKAGE,
                "8374c1e99c38d57a54078409425d49e0321913ddaac3dbf5749f8fadded59e61",
                75,
            ),
            (
                PC_WORKER_STARTUP_RETAINED,
                SQL_WORKER_STARTUP_RETAINED,
                "8cde328363f32f8325a6540cc7449545a6f10c38aa1f5e0fbf1b4ca4514b2fb2",
                70,
            ),
            (
                PC_WORKER_STARTUP_EVIDENCE,
                SQL_WORKER_STARTUP_EVIDENCE,
                "aba09605d11c4a2f912d280cba795b15dfe703d7dd903eca39374419ca2d3ce9",
                151,
            ),
        ] {
            let planned = plan(kind, &[Value::from("company-1"), Value::from("account-1")]).unwrap();
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), 2, "{kind}");
            assert_eq!(planned.sql.len(), bytes, "{kind}");
            assert_eq!(sha256(planned.sql), sha, "{kind}");
            assert!(planned.sql.starts_with("SELECT "), "{kind}");
            assert!(!planned.sql.contains("FOR "), "{kind}");
            assert!(plan(kind, &[Value::from("company-1")]).is_err(), "{kind}");
        }
    }

    #[test]
    fn retirement_plans_pin_assignment_group_and_person_reads() {
        let cases: [(&str, &str, &str, usize, Vec<Value>); 9] = [
            (
                PC_ASSIGNMENT_WORKFLOW_APPROVER,
                SQL_ASSIGNMENT_WORKFLOW_APPROVER,
                "7b7b0364da7cd7b43005f1ce9274a928c26e8412245c50bfc8ce22e6a6c3675f",
                484,
                vec![
                    Value::from("company-1"),
                    Value::from("assignment-1"),
                    Value::from("workflow.people_manager"),
                    Value::from(1_700_000_000_000_i64),
                    Value::from(1_700_000_001_000_i64),
                    Value::Null,
                    Value::from("department-1"),
                ],
            ),
            (
                PC_ASSIGNMENT_LIFECYCLE_CLEARANCE,
                SQL_ASSIGNMENT_LIFECYCLE_CLEARANCE,
                "a3ef513eb1fa247a06be04efeb0cab2f7a744c04b97d746468e73aafa8dd566a",
                287,
                vec![
                    Value::from("company-1"),
                    Value::from("user-1"),
                    Value::Null,
                    Value::Null,
                    Value::from("equipment"),
                ],
            ),
            (
                PC_PAYROLL_MAPPING_REVIEW,
                SQL_PAYROLL_MAPPING_REVIEW,
                "7d313454da115da1e1d794e39f1561778ad90d54931679a07314b6a8f4d16925",
                343,
                vec![
                    Value::from("mapping-1"),
                    Value::from("company-1"),
                    Value::from(3_i64),
                    Value::from("user-1"),
                ],
            ),
            (
                PC_PAYROLL_RUN_REVIEW,
                SQL_PAYROLL_RUN_REVIEW,
                "80a7f4d51d6d582ea2e22074d0c91f7e57701d498db70d6e5d66782e8f1577f3",
                641,
                vec![
                    Value::from("run-1"),
                    Value::from("company-1"),
                    Value::from(3_i64),
                    Value::from("user-1"),
                ],
            ),
            (
                PC_PAYROLL_BATCH_REVIEW,
                SQL_PAYROLL_BATCH_REVIEW,
                "7df74b1d378254c5695b230ebdbbea0e3c2a588fc124304d919e25006f8b29a4",
                464,
                vec![
                    Value::from("batch-1"),
                    Value::from("company-1"),
                    Value::from(3_i64),
                    Value::from("user-1"),
                ],
            ),
            (
                PC_UM_GROUP_TECHNOLOGY,
                SQL_UM_GROUP_TECHNOLOGY,
                "0488a1b0bdf6f608191463b89ffcd78c9fcc7a7ca8e59ecb4b84c3703e149a6b",
                152,
                vec![
                    Value::from("company-1"),
                    Value::from("group-1"),
                    Value::from("person-1"),
                ],
            ),
            (
                PC_UM_GROUP_LIFECYCLE,
                SQL_UM_GROUP_LIFECYCLE,
                "caf1101d48a7b15908e6fc706acf815585c3477d81b9c74933a906476ebedbdf",
                96,
                vec![Value::from("company-1"), Value::from("group-1")],
            ),
            (
                PC_PROTECTED_PERSON_OWNER,
                SQL_PROTECTED_PERSON_OWNER,
                "50de49d86ab300dc9769862ceff5001cc2e0ce0fd5626ecbd31ba391c1e0e686",
                247,
                vec![
                    Value::from("company-1"),
                    Value::from("company-1"),
                    Value::from("person-1"),
                ],
            ),
            (
                PC_PROTECTED_PERSON_GUARD,
                SQL_PROTECTED_PERSON_GUARD,
                "ff34c1412456bb4aa76755ed3964bf7494ff6e044127c1e304fca9466394bd9b",
                293,
                vec![
                    Value::from("company-1"),
                    Value::from("person-1"),
                    Value::from("user-1"),
                    Value::from("company-1"),
                    Value::from("company-1"),
                    Value::from("person-1"),
                ],
            ),
        ];
        for (kind, sql, sha, bytes, values) in &cases {
            let planned = plan(kind, values).unwrap();
            assert_eq!(planned.sql, *sql, "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
            assert_eq!(planned.sql.len(), *bytes, "{kind}");
            assert_eq!(sha256(planned.sql), *sha, "{kind}");
            assert!(planned.sql.starts_with("SELECT ") || planned.sql.starts_with("EXISTS(") || planned.sql.starts_with("NOT "), "{kind}");
        }
        assert!(plan(
            PC_ASSIGNMENT_WORKFLOW_APPROVER,
            &[
                Value::from("company-1"),
                Value::from("assignment-1"),
                Value::Null,
                Value::from(1_i64),
                Value::from(1_i64),
                Value::Null,
                Value::Null,
            ],
        )
        .is_err());
        let mut wrong = cases[0].4.clone();
        wrong[3] = Value::from(-1_i64);
        assert!(plan(PC_ASSIGNMENT_WORKFLOW_APPROVER, &wrong).is_err());
        let mut fractional = cases[0].4.clone();
        fractional[3] = Value::from(1.5_f64);
        assert!(plan(PC_ASSIGNMENT_WORKFLOW_APPROVER, &fractional).is_err());
        let mut guard = cases[8].4.clone();
        guard[0] = Value::from(7_i64);
        assert!(plan(PC_PROTECTED_PERSON_GUARD, &guard).is_err());
        assert!(plan(PC_UM_GROUP_LIFECYCLE, &[Value::from("company-1")]).is_err());
    }

    #[test]
    fn retirement_plans_pin_pos_and_pms_reads() {
        let cases: [(&str, &str, &str, usize, Vec<Value>); 2] = [
            (
                PC_POS_ASSIGNMENT_LOCK,
                SQL_POS_ASSIGNMENT_LOCK,
                "1701e6f22570c8e6c6b6672339926a6f4468ade54add55e2fdce7d277b4c0186",
                220,
                vec![
                    Value::from("assignment-1"),
                    Value::from("user-1"),
                    Value::from("company-1"),
                    Value::from("manager"),
                    Value::from(1_700_000_000_000_i64),
                    Value::from(1_700_000_001_000_i64),
                    Value::Null,
                ],
            ),
            (
                PC_PMS_HOSPITALITY_ROLES,
                SQL_PMS_HOSPITALITY_ROLES,
                "da8d61de024f0dc9f14151721318d37c268dd86a317d350c07f2e25245e74bde",
                195,
                vec![
                    Value::from("company-1"),
                    Value::from(1_700_000_000_000_i64),
                    Value::from(1_700_000_001_000_i64),
                    Value::from("branch-1"),
                ],
            ),
        ];
        for (kind, sql, sha, bytes, values) in &cases {
            let planned = plan(kind, values).unwrap();
            assert_eq!(planned.sql, *sql, "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
            assert_eq!(planned.sql.len(), *bytes, "{kind}");
            assert_eq!(sha256(planned.sql), *sha, "{kind}");
            assert!(planned.sql.starts_with("SELECT "), "{kind}");
        }
        let mut lock = cases[0].4.clone();
        lock[6] = Value::from(7_i64);
        assert!(plan(PC_POS_ASSIGNMENT_LOCK, &lock).is_err());
        let mut roles = cases[1].4.clone();
        roles[1] = Value::from(1.5_f64);
        assert!(plan(PC_PMS_HOSPITALITY_ROLES, &roles).is_err());
        assert!(plan(PC_PMS_HOSPITALITY_ROLES, &[Value::from("company-1")]).is_err());
    }

    #[test]
    fn read_tail_r36_native_plans_pin_complete_fixed_selects() {
        let cases: [(&str, &str, &str, usize, Vec<Value>); 18] = [
            (
                PC_MIGRATION_BATCH_LOCK,
                SQL_MIGRATION_BATCH_LOCK,
                "a0414accd1b8a42eccee0b9ba3a06b037fdd838e4a105ce0b9998232c38f6bf2",
                69,
                vec![Value::from("migration-1"), Value::from("company-1")],
            ),
            (
                PC_FRESH_REVIEWED_CONNECTION,
                SQL_FRESH_REVIEWED_CONNECTION,
                "93e7bc88907b840fb0dbb075374f607d8e91bcda71cce9f554abebc73aea0127",
                109,
                vec![
                    Value::from("connection-1"),
                    Value::from("company-1"),
                    Value::from(1_700_000_000_000_i64),
                ],
            ),
            (
                PC_RECOVERY_ADMINISTRATORS,
                SQL_RECOVERY_ADMINISTRATORS,
                "76a7a1d2e4a681b8ba2a2acad68be1dcefc8f928279660bcad70f8f541e2d11f",
                244,
                vec![Value::from("company-1"), Value::from(1_700_000_000_000_i64)],
            ),
            (
                PC_PLATFORM_IDENTITY_PROBE,
                SQL_PLATFORM_IDENTITY_PROBE,
                "984b3ce47bf79410da53d6e882db1ab1189aeada5b57e64dff3cecb23a6afc19",
                73,
                vec![Value::from("user-1")],
            ),
            (
                PC_LIFECYCLE_PREVIEW_ASSIGNMENTS,
                SQL_LIFECYCLE_PREVIEW_ASSIGNMENTS,
                "220c8c27d5a86a4a690787ec30eb5460057a4ed8326a63640e734934527db096",
                155,
                vec![
                    Value::from("company-1"),
                    Value::from("company-1"),
                    Value::from("person-1"),
                ],
            ),
            (
                PC_LIFECYCLE_WORK_REVIEWS,
                SQL_LIFECYCLE_WORK_REVIEWS,
                "6ad410202dddecb7d8ef06b4184221f2f4cf7f7a415dee4bc15e24201f5fb6c3",
                85,
                vec![Value::from("company-1")],
            ),
            (
                PC_LIFECYCLE_ROLE_REVISION,
                SQL_LIFECYCLE_ROLE_REVISION,
                "0048fb7bc1378f1356ce9be12b91dc1547e298c14832f0516bee761f298837d6",
                233,
                vec![Value::from("company-1"), Value::from("role-1")],
            ),
            (
                PC_LIFECYCLE_CONNECTION_PROBE,
                SQL_LIFECYCLE_CONNECTION_PROBE,
                "b5f2c2ecf18c4049b95241f22db79b4188e176e0f9b7ce00ea4973ea90f14f25",
                111,
                vec![
                    Value::from("company-1"),
                    Value::from("connection-1"),
                    Value::from("local"),
                ],
            ),
            (
                PC_TECHNOLOGY_CONNECTION_INVENTORY,
                SQL_TECHNOLOGY_CONNECTION_INVENTORY,
                "5f87dc5971f14c23e1045176ac27220cc2c7ff825c5ab2339f085c71eac13b17",
                181,
                vec![Value::from("connection-1"), Value::from("company-1")],
            ),
            (
                PC_TECHNOLOGY_DIRECTORY_MEMBERS,
                SQL_TECHNOLOGY_DIRECTORY_MEMBERS,
                "fce0910fc81edc7eb183bd3bb5564d1077f4cb7a2aad62a4828a4f8dd431295e",
                255,
                vec![
                    Value::from("connection-1"),
                    Value::from("company-1"),
                    Value::from("person-1"),
                ],
            ),
            (
                PC_TECHNOLOGY_OPERATOR_AUTHORITY,
                SQL_TECHNOLOGY_OPERATOR_AUTHORITY,
                "bd9482bde739ade7ea47e0561e67a48dc78b90b61337b9c9eb4dad854f0e899e",
                187,
                vec![
                    Value::from("assignment-1"),
                    Value::from("user-1"),
                    Value::from("company-1"),
                    Value::from(1_700_000_000_000_i64),
                ],
            ),
            (
                PC_COMMERCIAL_SESSION_BINDING,
                SQL_COMMERCIAL_SESSION_BINDING,
                "96f5de947e868414b29a4a002f5669a6cd823df7fe10100ac83e2e2fb53daf5a",
                137,
                vec![Value::from("session-1")],
            ),
            (
                PC_COMMERCIAL_PROVIDER_SELECTION,
                SQL_COMMERCIAL_PROVIDER_SELECTION,
                "48eab09f8f6214bedd24a969c459ef37b51d3fd5935819f1d606fd2427c5cb15",
                77,
                vec![Value::from("session-1")],
            ),
            (
                PC_INDEPENDENT_REVIEW_LOCK,
                SQL_INDEPENDENT_REVIEW_LOCK,
                "1d8bd4fa1c7e322c81d0d927a6c4ae83f4d58d966645f4b8348cb7b974f6a314",
                66,
                vec![Value::from("review-1"), Value::from("company-1")],
            ),
            (
                PC_ROLE_POLICY_LOCK,
                SQL_ROLE_POLICY_LOCK,
                "a2e376c239c2ac91cfd7937229d3fb9d7dd9e12292530f98d11f5ac7f4f2d846",
                251,
                vec![Value::from("role-1"), Value::from("company-1")],
            ),
            (
                PC_ASSIGNMENT_ACTIVE_PROBE,
                SQL_ASSIGNMENT_ACTIVE_PROBE,
                "43c9f0f092c2e8aa2ce77cd327ab6fe42bed08fbf95ef59f85da0156b048c928",
                40,
                vec![Value::from("assignment-1"), Value::from(1_700_000_000_000_i64)],
            ),
            (
                PC_DIRECTORY_STATE_LOCK,
                SQL_DIRECTORY_STATE_LOCK,
                "40deb5c35c1f85426f951640b94355c28c16f5b80345c4558938f99566335be2",
                70,
                vec![Value::from("connection-1")],
            ),
            (
                PC_DIRECTORY_STATE,
                SQL_DIRECTORY_STATE,
                "f87ecb09e25ad9d4115de4b5d817f25fb0de5ba7f5b891103fa62438951187bc",
                59,
                vec![Value::from("connection-1")],
            ),
        ];
        for (kind, sql, sha, bytes, values) in &cases {
            let planned = plan(kind, values).unwrap();
            assert_eq!(planned.sql, *sql, "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
            assert_eq!(planned.sql.len(), *bytes, "{kind}");
            assert_eq!(sha256(planned.sql), *sha, "{kind}");
            assert!(planned.sql.starts_with("SELECT "), "{kind}");
            assert!(!planned.sql.contains("INSERT INTO"), "{kind}");
            assert!(!planned.sql.contains("DELETE FROM"), "{kind}");
            assert!(!planned.sql.contains("UPDATE "), "{kind}");
        }
        assert!(plan(PC_MIGRATION_BATCH_LOCK, &[Value::from("migration-1")]).is_err());
        assert!(plan(PC_FRESH_REVIEWED_CONNECTION, &[
            Value::from("connection-1"),
            Value::from("company-1"),
            Value::from("later"),
        ])
        .is_err());
        assert!(plan(PC_ASSIGNMENT_ACTIVE_PROBE, &[Value::from("assignment-1"), Value::from(-1_i64)]).is_err());
    }

    #[test]
    fn next_read_family_three_pins_fixed_owner_selects() {
        let cases: [(&str, &str, &str, usize, Vec<Value>); 16] = [
            (
                PC_MIGRATION_UNLINKED_IDENTITY,
                SQL_MIGRATION_UNLINKED_IDENTITY,
                "9c20bd39b28b5950a216f120f005d248d20377e12d3f7ceba7437f759741bc3e",
                112,
                vec![
                    Value::from("identity-1"),
                    Value::from("company-1"),
                    Value::from("connection-1"),
                ],
            ),
            (
                PC_TECHNOLOGY_PARENT_EXPIRY,
                SQL_TECHNOLOGY_PARENT_EXPIRY,
                "1c3ddebf7db112d9b1a4e15e3446ca292fd7ecefea1e630e6cfe5c3d5c0d3b50",
                47,
                vec![Value::from("assignment-1")],
            ),
            (
                PC_TECHNOLOGY_MEMBERSHIP_SOURCES,
                SQL_TECHNOLOGY_MEMBERSHIP_SOURCES,
                "fdf3f0600dadc3937054766a81316fb5c144e4cc27650e615cc1b03b61cc1302",
                182,
                vec![Value::from("company-1")],
            ),
            (
                PC_TECHNOLOGY_DIRECTORY_CHILDREN,
                SQL_TECHNOLOGY_DIRECTORY_CHILDREN,
                "7f64f2514d1a480a7dd20b82c7cf3ffaac20d7e25e9632d7567421c4fb6c3cb1",
                94,
                vec![Value::from("provision-1")],
            ),
            (
                PC_COMMERCIAL_CURRENT_AUTHORITY,
                SQL_COMMERCIAL_CURRENT_AUTHORITY,
                "1f9d08d8ebb43e81c29d5a7bc65709337de9eff09653409f6469da3b832ce482",
                1116,
                vec![
                    Value::from("session-1"),
                    Value::from("user-1"),
                    Value::from("assignment-1"),
                    Value::from(1_700_000_000_000_i64),
                ],
            ),
            (
                PC_TRANSACTION_DIRECTORY_IDENTITY,
                SQL_TRANSACTION_DIRECTORY_IDENTITY,
                "50ff3d4b889e639000ea25b9b525a3a5a9ac3fa4c522198ed5e636e038ddb773",
                159,
                vec![
                    Value::from("identity-1"),
                    Value::from("user-1"),
                    Value::from("company-1"),
                ],
            ),
            (
                PC_TRANSACTION_RECEIPT,
                SQL_TRANSACTION_RECEIPT,
                "1baf3e0883ffca6dce3248b96406f3d0d2431690add6c76926881e568ff22503",
                38,
                vec![Value::from("key-1")],
            ),
            (
                PC_IAM_MIGRATIONS_PAGE,
                SQL_IAM_MIGRATIONS_PAGE,
                "5291eb2e9a9673c139b511b406be1aab4f82c27fb12837ebbcd916da0a9700b6",
                82,
                vec![Value::from("company-1")],
            ),
            (
                PC_IAM_RECENT_AUDIT,
                SQL_IAM_RECENT_AUDIT,
                "6f92344ae58bd5b874d1dce6e114ac1b7d00f2730c634ee1ec1a039d13ad85c0",
                85,
                vec![Value::from("company-1")],
            ),
            (
                PC_LIFECYCLE_GPO_ACCOUNTS,
                SQL_LIFECYCLE_GPO_ACCOUNTS,
                "89060f826ab83d55156db18f14d1a0f491b74828ff599ab65c55c0967d708d93",
                272,
                vec![Value::from("company-1")],
            ),
            (
                PC_DIRECTORY_PREVIEW_CONNECTION,
                SQL_DIRECTORY_PREVIEW_CONNECTION,
                "ee6f5caec2bf3e40bf5d091bab04ee428acddcd4791c3f062f78549c7b2f8e99",
                59,
                vec![Value::from("connection-1"), Value::from("company-1")],
            ),
            (
                PC_DIRECTORY_PREVIEW_LIFECYCLE,
                SQL_DIRECTORY_PREVIEW_LIFECYCLE,
                "9e0a5fd759560cb927de8e11401be11d8885ebb6e79ac1fe5257a088e9569caf",
                340,
                vec![
                    Value::from("case-1"),
                    Value::from("company-1"),
                    Value::from(1_700_000_000_000_i64),
                ],
            ),
            (
                PC_DIRECTORY_PREVIEW_VERIFIED_ACCOUNT,
                SQL_DIRECTORY_PREVIEW_VERIFIED_ACCOUNT,
                "3053fd0ab695eafa83c151904f8f1cfc99f2798ccc7f26c795ec2c23506db6b7",
                232,
                vec![
                    Value::from("connection-1"),
                    Value::from("external-1"),
                    Value::from("company-1"),
                    Value::from("person-1"),
                ],
            ),
            (
                PC_DIRECTORY_PREVIEW_RELATED_CONNECTIONS,
                SQL_DIRECTORY_PREVIEW_RELATED_CONNECTIONS,
                "1776fd05bbec1fb37bbc427442cce4fc45177621da68cc36fefe84f9ebdf6108",
                71,
                vec![Value::from("authority-1")],
            ),
            (
                PC_DIRECTORY_PREVIEW_PROTECTED_ACCOUNT,
                SQL_DIRECTORY_PREVIEW_PROTECTED_ACCOUNT,
                "e9a781430e612e9aebf2f68a29abc0ee305cfb1efb8352dfcaa260bdae0c86b0",
                315,
                vec![
                    Value::from("user-1"),
                    Value::from("company-1"),
                    Value::from(1_700_000_000_000_i64),
                    Value::from("actor-1"),
                ],
            ),
            (
                PC_DIRECTORY_PREVIEW_COMPANIES,
                SQL_DIRECTORY_PREVIEW_COMPANIES,
                "fd6cfb7c8157e34ea284862e22ad5bb0baaed9e97c0c89d20f5846e48924f6e8",
                141,
                vec![],
            ),
        ];
        for (kind, sql, sha, bytes, values) in &cases {
            let planned = plan(kind, values).unwrap();
            assert_eq!(planned.sql, *sql, "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
            assert_eq!(planned.sql.len(), *bytes, "{kind}");
            assert_eq!(sha256(planned.sql), *sha, "{kind}");
            assert!(planned.sql.starts_with("SELECT "), "{kind}");
            assert!(!planned.sql.contains("INSERT INTO"), "{kind}");
            assert!(!planned.sql.contains("DELETE FROM"), "{kind}");
            assert!(!planned.sql.contains("UPDATE "), "{kind}");
            assert!(!planned.sql.contains("FOR UPDATE"), "{kind}");
            assert!(!planned.sql.contains("FOR SHARE"), "{kind}");
        }
        assert!(plan(PC_MIGRATION_UNLINKED_IDENTITY, &[Value::from("identity-1")]).is_err());
        assert!(plan(
            PC_COMMERCIAL_CURRENT_AUTHORITY,
            &[
                Value::from("session-1"),
                Value::from("user-1"),
                Value::from("assignment-1"),
                Value::from("later"),
            ],
        )
        .is_err());
        assert!(plan(PC_DIRECTORY_PREVIEW_COMPANIES, &[Value::from("company-1")]).is_err());
    }

    #[test]
    fn transaction_receipt_record_plan_pins_the_iam_receipts_insert() {
        let planned = plan(
            PC_TRANSACTION_RECEIPT_RECORD,
            &[
                Value::from("key-1"),
                Value::from("company-1"),
                Value::from("user-1"),
                Value::from("hash-1"),
                Value::from("{}"),
                Value::from(1),
            ],
        )
        .unwrap();
        assert_eq!(planned.sql, SQL_TRANSACTION_RECEIPT_RECORD);
        assert_eq!(planned.values.len(), 6);
        assert_eq!(planned.sql.len(), 57);
        assert_eq!(
            sha256(planned.sql),
            "8929666f376ee46b8a7952515eb7083a97ab6d3d1eaf63bbdbe8e3c723d8f30e"
        );
        assert!(planned.sql.starts_with("INSERT INTO iam_receipts"));
        assert!(!planned.sql.starts_with("SELECT "));
    }

    #[test]
    fn next_read_family_five_pins_projection_source_statements() {
        let cases: [(&str, &str, &str, usize, Vec<Value>); 12] = [
            (PC_SRC_ASSIGNMENTS, SQL_SRC_ASSIGNMENTS, "b38008347a510eb90ef1787d495a2d9aef598463549b7f3c6da61af6fcf0db22", 197, vec![]),
            (PC_SRC_IAM_MEMBERS, SQL_SRC_IAM_MEMBERS, "5c038e045a8b2523391091f9770ebb3192c62ad2c005d53c00a8b37914ad0b65", 155, vec![]),
            (PC_SRC_GPO_RULES, SQL_SRC_GPO_RULES, "31e0fd9765278691a096723c0ee146b6afac4b6a978c212d4e73d9357f27fb6a", 295, vec![]),
            (PC_SRC_IAM_IDENTITIES, SQL_SRC_IAM_IDENTITIES, "1db2263d7ba002edb4729d9c29e61fc4456bee4713e8a9b1d377fadc60453af7", 160, vec![]),
            (PC_SRC_PD_OPERATIONS, SQL_SRC_PD_OPERATIONS, "45062ebf31bfd7e8da84650b73c8f8af9685e292abbad197a637556672bdd934", 327, vec![]),
            (PC_SRC_GPO_CLAIMS, SQL_SRC_GPO_CLAIMS, "bb99f84e8a7e66cd9887552495dd1ef09752f8df8fdd23c520ef92ea8f1847cc", 227, vec![]),
            (PC_SRC_PD_MEMBERSHIPS, SQL_SRC_PD_MEMBERSHIPS, "c6239936a75a1ecfa1853b0a069a26a68f9a9e84eb5719fb720459d7bd437a3d", 128, vec![]),
            (PC_SRC_POSITION_POLICIES, SQL_SRC_POSITION_POLICIES, "d5d494a3180d293af8d67906cce6a26deda6918f37e171395503f36814ff86ce", 217, vec![]),
            (PC_SRC_IAM_ROLES, SQL_SRC_IAM_ROLES, "4a034ee1aa091dcfef0d80cd3b476a042e58be0eed8337470e7b1cf49ccbe028", 87, vec![]),
            (PC_SRC_IAM_ROLE_REVISIONS, SQL_SRC_IAM_ROLE_REVISIONS, "afa1df158931bdd11188b2e308c69b4ebeb42186a1d9bf42017a1ce0474dc5e3", 140, vec![]),
            (PC_SRC_POSITION_JOBS, SQL_SRC_POSITION_JOBS, "5f4f316c040bc5be6ec0b88a89fada815421e1dbbcc6f8532de6fbb01123dc0f", 356, vec![]),
            (PC_SRC_IAM_REVIEWS, SQL_SRC_IAM_REVIEWS, "93948da5f6749754e33fa1c7ac9d28091d3135aff108864c0a368b774f9889c7", 64, vec![]),
        ];
        for (kind, sql, sha, bytes, values) in &cases {
            let planned = plan(kind, values).unwrap();
            assert_eq!(planned.sql, *sql, "{kind}");
            assert_eq!(planned.sql.len(), *bytes, "{kind}");
            assert_eq!(sha256(planned.sql), *sha, "{kind}");
            assert!(planned.sql.starts_with("SELECT "), "{kind}");
        }
        assert!(plan(PC_SRC_ASSIGNMENTS, &[Value::from("company-1")]).is_err());
    }

    #[test]
    fn next_read_family_six_pins_guard_head_statements() {
        let cases: [(&str, &str, &str, usize, Vec<Value>); 8] = [
            (PC_GUARD_ASSIGNMENT_READ_HEAD, SQL_GUARD_ASSIGNMENT_READ_HEAD, "240450e785a4c47ac5bd1fb51a7bc54c9de9290fac17b80769b7f6db1a60cfb8", 94, vec![]),
            (PC_GUARD_ACTOR_SCOPE_BASE, SQL_GUARD_ACTOR_SCOPE_BASE, "05f6794477d56af58d51b6c81ebf65ec975a01c43b3261558d6a79910e7c1902", 753, vec![]),
            (PC_GUARD_ACTOR_SCOPE_AUTHORITY, SQL_GUARD_ACTOR_SCOPE_AUTHORITY, "7f7c38c484af990c3e047e6c2473d13437739720155b5a1e3a3be6b94693f28a", 241, vec![]),
            (PC_GUARD_MESSAGING_ACTIVE_ACCOUNT_HEAD, SQL_GUARD_MESSAGING_ACTIVE_ACCOUNT_HEAD, "62d32f97b3c3353c344f57a31866affedf5eacbf1652d0ccc1c5c93be2c7df63", 54, vec![]),
            (PC_GUARD_SOCIAL_ASSIGNMENT_HEAD, SQL_GUARD_SOCIAL_ASSIGNMENT_HEAD, "b8b18ae14a3b947bae0ec80c3c39da0b87028bba1fe3de07c486184c804c3c82", 51, vec![]),
            (PC_GUARD_PMS_SOURCE_READABLE_HEAD, SQL_GUARD_PMS_SOURCE_READABLE_HEAD, "febc240950866036438c1f164c1beccc27bc9b11e8d83d6bbb7b6e6cccd80504", 53, vec![]),
            (PC_GUARD_ORG_CHANNEL_ASSIGNMENT, SQL_GUARD_ORG_CHANNEL_ASSIGNMENT, "f1da01fbb8f498b19ba40377749356800d634d4f5e547d5ab56c6a0bb103a1cf", 276, vec![]),
            (PC_GUARD_REVOKED_SESSION_PROBE_HEAD, SQL_GUARD_REVOKED_SESSION_PROBE_HEAD, "28a446806026b84650042118aadc915fbf0989d3fed4fe59060d3ee1b9ec3914", 52, vec![]),
        ];
        for (kind, sql, sha, bytes, values) in &cases {
            let planned = plan(kind, values).unwrap();
            assert_eq!(planned.sql, *sql, "{kind}");
            assert_eq!(planned.sql.len(), *bytes, "{kind}");
            assert_eq!(sha256(planned.sql), *sha, "{kind}");
            assert!(
                planned.sql.starts_with("EXISTS(") || planned.sql.starts_with("SELECT "),
                "{kind}"
            );
        }
        assert!(plan(PC_GUARD_ASSIGNMENT_READ_HEAD, &[Value::from("company-1")]).is_err());
    }

    #[test]
    fn revocation_fragment_preserves_the_session_company_user_order() {
        let fragment = plan(PC_GUARD_REVOKED_SESSION_PROBE, &[]).unwrap();
        assert_eq!(fragment.sql, SQL_REVOKED_SESSION_QUERY.replace("$1", "?").replace("$2", "?").replace("$3", "?"));
        assert_eq!(sha256(fragment.sql), "e4083e0f3d6b104864e6fdfc952ed6843f8dc4b36fa3d549a6830431a1c8ad13");
        assert!(plan(PC_GUARD_REVOKED_SESSION_PROBE, &[Value::from("session")]).is_err());
    }

    #[test]
    fn next_read_family_seven_pins_tail_probe_statements() {
        let cases: [(&str, &str, &str, usize, Vec<Value>); 7] = [
            (PC_TAIL_R34_MEMBER_VERSION_CAST, SQL_TAIL_R34_MEMBER_VERSION_CAST, "5190c1793ffaed8fd14c979781ee7d3cef883fcd05f4e3d10cad5f5acda0c558", 76, vec![]),
            (PC_TAIL_R34_MEMBER_VERSION_PLAIN, SQL_TAIL_R34_MEMBER_VERSION_PLAIN, "f2ad98ba42f861a1fbde3cd0aa1a03414013eaed46561e5e836b5e9d43d5e1b3", 64, vec![]),
            (PC_TAIL_R34_MEMBER_VERSION_GRANT, SQL_TAIL_R34_MEMBER_VERSION_GRANT, "0e0a94e478551bc5f432543beb5fdc2d449d6821f46a05e88619139e276d4c50", 99, vec![]),
            (PC_TAIL_R34_MEMBER_VERSION_REPORT, SQL_TAIL_R34_MEMBER_VERSION_REPORT, "da42b513f9fa635d8bf16f438685922cfef8720868bbb901902be2a4e56586b7", 91, vec![]),
            (PC_TAIL_R34_MEMBER_VERSION_INTERP_HEAD, SQL_TAIL_R34_MEMBER_VERSION_INTERP_HEAD, "03e3833f414bb75b9bc059ed7bd7180a8cad41bfdb8e7f89381d906c4389a55c", 53, vec![]),
            (PC_TAIL_R35_HR_SEAT_HEAD, SQL_TAIL_R35_HR_SEAT_HEAD, "e004ebd5b5532a4b85984a62f8ad48a81aa3460c1ca07701f386135d72cdecf5", 8, vec![]),
            (PC_TAIL_R36_REVOKED_SESSION_HEAD, SQL_TAIL_R36_REVOKED_SESSION_HEAD, "a7becb1c19c5c53b30f210e5b690aee231a1cafbcfc1ab5f67d47c2dd896a3f1", 14, vec![]),
        ];
        for (kind, sql, sha, bytes, values) in &cases {
            let planned = plan(kind, values).unwrap();
            assert_eq!(planned.sql, *sql, "{kind}");
            assert_eq!(planned.sql.len(), *bytes, "{kind}");
            assert_eq!(sha256(planned.sql), *sha, "{kind}");
            assert!(planned.sql.starts_with("SELECT "), "{kind}");
        }
        assert!(plan(PC_TAIL_R34_MEMBER_VERSION_PLAIN, &[Value::from("company-1")]).is_err());
    }

    #[test]
    fn next_read_family_nine_pins_queued_social_exists() {
        let cases: [(&str, &str, &str, usize, Vec<Value>); 2] = [
            (PC_QUEUED_SOCIAL_ASSIGNMENT_EXISTS, SQL_QUEUED_SOCIAL_ASSIGNMENT_EXISTS, "b4714b072198ef83b755f5fb6ab3617ed7e720224842a294244196afe265a080", 2319, vec![]),
            (PC_QUEUED_SOCIAL_ACTIVE_CONTEXT_EXISTS, SQL_QUEUED_SOCIAL_ACTIVE_CONTEXT_EXISTS, "22c1ec4bc70081e0388234258595b9e10a9220539e97f65687d65351485802f8", 1677, vec![]),
        ];
        for (kind, sql, sha, bytes, values) in &cases {
            let planned = plan(kind, values).unwrap();
            assert_eq!(planned.sql, *sql, "{kind}");
            assert_eq!(planned.sql.len(), *bytes, "{kind}");
            assert_eq!(sha256(planned.sql), *sha, "{kind}");
            assert!(planned.sql.starts_with("EXISTS("), "{kind}");
        }
        assert!(plan(PC_QUEUED_SOCIAL_ASSIGNMENT_EXISTS, &[Value::from("company-1")]).is_err());
    }

    #[test]
    fn lock_aware_plans_keep_their_lock_suffixes() {
        for (kind, suffix) in [
            (PC_PREF_SESSION_SHARE, "FOR SHARE"),
            (PC_PREF_BINDING_SHARE, "FOR SHARE"),
            (PC_PREF_PARENT_BINDING_SHARE, "FOR SHARE OF b"),
        ] {
            let planned = plan(kind, &[Value::from("session-1")]).unwrap();
            assert!(planned.sql.ends_with(suffix), "{kind}");
            assert!(planned.sql.starts_with("SELECT "), "{kind}");
            assert_eq!(planned.values.len(), 1, "{kind}");
        }
    }

    #[test]
    fn fresh_mfa_plan_binds_a_bounded_numeric_cutoff() {
        let values = vec![
            Value::from("user-1"),
            Value::from("session-1"),
            Value::from(1_700_000_000_000_i64),
            Value::from("2026-11-26T00:00:00.000Z"),
        ];
        let planned = plan(PC_FRESH_MFA, &values).unwrap();
        assert_eq!(planned.sql, SQL_FRESH_MFA);
        assert_eq!(planned.values.len(), 4);
        assert!(planned.sql.contains("f.verified_at>?"));
        assert!(plan(PC_FRESH_MFA, &[Value::from("u"), Value::from("s"), Value::from("bad"), Value::from("iso")]).is_err());
        assert!(plan(PC_FRESH_MFA, &[Value::from("u"), Value::from("s"), Value::from(-1), Value::from("iso")]).is_err());
        assert!(plan(PC_FRESH_MFA, &values[..3]).is_err());
    }

    #[test]
    fn fixed_holding_reads_pin_values_and_statement_bytes() {
        let cases: &[(&str, &str, Vec<Value>)] = &[
            (
                PC_ACTIVE_HOLDING_PROFILE_MEMBER,
                SQL_ACTIVE_HOLDING_PROFILE_MEMBER,
                vec![
                    Value::from("user-1"),
                    Value::from(1_700_000_000_000_i64),
                    Value::from(1_700_000_000_000_i64),
                    Value::from(1_700_000_000_000_i64),
                    Value::from(1_700_000_000_000_i64),
                ],
            ),
            (
                PC_FLOW_ROUTING_MEMBERS,
                SQL_FLOW_ROUTING_MEMBERS,
                vec![
                    Value::from("company-1"),
                    Value::from(1_700_000_000_000_i64),
                    Value::from(1_700_000_000_000_i64),
                ],
            ),
            (
                PC_BETA_ACCESS_POLICY,
                SQL_BETA_ACCESS_POLICY,
                vec![Value::from("company-1")],
            ),
            (
                PC_COMMERCIAL_SEAT_CANDIDATES,
                SQL_COMMERCIAL_SEAT_CANDIDATES,
                vec![Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)],
            ),
            (
                PC_ORGANIZATION_CHANGE_ASSIGNMENT_ACTIVE,
                SQL_ORGANIZATION_CHANGE_ASSIGNMENT_ACTIVE,
                vec![
                    Value::from("assignment-1"),
                    Value::from("user-1"),
                    Value::from("company-1"),
                    Value::from("role-1"),
                ],
            ),
            (PC_LOCK_IAM_REVIEWS_SHARE, SQL_LOCK_IAM_REVIEWS_SHARE, vec![]),
            (
                PC_CURRENT_ASSIGNMENT_POLICY,
                SQL_CURRENT_ASSIGNMENT_POLICY,
                vec![
                    Value::from("assignment-1"),
                    Value::from("company-1"),
                    Value::from("user-1"),
                    Value::from("role-1"),
                    Value::from(1_700_000_000_000_i64),
                    Value::from(1_700_000_000_000_i64),
                    Value::from("branch-1"),
                    Value::from("department-1"),
                ],
            ),
            (
                PC_STAFF_TASK_CONFIGURE_GUARD,
                SQL_STAFF_TASK_CONFIGURE_GUARD,
                vec![
                    Value::from("task-1"),
                    Value::from("company-1"),
                    Value::from("user-1"),
                    Value::from("user-2"),
                ],
            ),
            (
                PC_COLLABORATION_HOME_PERSON_GUARD,
                SQL_COLLABORATION_HOME_PERSON_GUARD,
                vec![
                    Value::from("user-1"),
                    Value::from("company-1"),
                    Value::from(1_700_000_000_000_i64),
                    Value::from(1_700_000_000_000_i64),
                    Value::from("department-1"),
                    Value::from("department-2"),
                    Value::from("branch-1"),
                    Value::from("branch-2"),
                    Value::from("branch-3"),
                ],
            ),
            (
                PC_DIRECTORY_ASSIGNMENT_FACTS,
                SQL_DIRECTORY_ASSIGNMENT_FACTS,
                vec![
                    Value::from("assignment-1"),
                    Value::from("user-1"),
                    Value::from("role-1"),
                    Value::from("company-1"),
                    Value::from("holding"),
                    Value::from(1_700_000_000_000_i64),
                    Value::from(1_700_000_000_000_i64),
                ],
            ),
            (
                PC_ACCESS_REVIEW_ALERT_AUTHORITY,
                SQL_ACCESS_REVIEW_ALERT_AUTHORITY,
                vec![
                    Value::from("user-1"),
                    Value::from("campaign-1"),
                    Value::from("company-1"),
                    Value::from(1_700_000_000_000_i64),
                ],
            ),
            (
                PC_INVITATION_REVIEW_STATUS,
                SQL_INVITATION_REVIEW_STATUS,
                vec![Value::from("invitation-1")],
            ),
            (
                PC_DIRECTORY_FIELD_STATE,
                SQL_DIRECTORY_FIELD_STATE,
                vec![Value::from("connection-1"), Value::from("company-1")],
            ),
            (
                PC_DIRECTORY_FIELD_IDENTITIES,
                SQL_DIRECTORY_FIELD_IDENTITIES,
                vec![Value::from("connection-1"), Value::from("company-1"), Value::from("person-1")],
            ),
        ];
        for (kind, sql, values) in cases {
            let planned = plan(kind, values).unwrap();
            assert_eq!(planned.sql, *sql, "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
            assert!(planned.sql.starts_with("SELECT ") || planned.sql.starts_with("LOCK TABLE ") || planned.sql.starts_with("EXISTS(SELECT "), "{kind}");
        }
    }

    #[test]
    fn plan_arity_and_value_types_are_closed() {
        assert!(plan(PC_REVOKED_SESSION, &[Value::from("a"), Value::from("b")]).is_err());
        assert!(plan(PC_REVOKED_SESSION, &vec![Value::from("a"); 4]).is_err());
        assert!(plan(PC_CONTEXT_RECEIPT, &[Value::from(7)]).is_err());
        assert!(plan(PC_CONTEXT_RECEIPT, &[Value::from("")]).is_err());
        assert!(plan(PC_CONTEXT_RECEIPT, &[]).is_err());
    }

    #[test]
    fn router_targets_are_exact_and_distinct() {
        assert!(router_for_holdings(vec![target("acme.example.test")]).is_ok());
        assert!(router_for_holdings(vec![
            target("acme.example.test"),
            target("acme.example.test"),
        ])
        .is_err());
        assert!(router_for_holdings(vec![]).is_err());
        assert!(router_for_holdings(vec![ControlReadTarget {
            origin: "http://acme.example.test".into(),
            ..target("acme.example.test")
        }])
        .is_err());
        assert!(router_for_holdings(vec![ControlReadTarget {
            holding_slug: "Acme".into(),
            ..target("acme.example.test")
        }])
        .is_err());
    }

    #[test]
    fn command_probe_plans_pin_fixed_authorization_reads() {
        let cases: [(&str, &str, &str, usize, Vec<Value>); 17] = [
            (
                PC_SAME_PERSON_QUERY,
                SQL_SAME_PERSON_QUERY,
                "7a43586e956bd2c8945dd0d328ee77058c104ad7b905e4e5ba1f2f65ed81e822",
                37,
                vec![Value::from("user-1"), Value::from("user-2"), Value::from("company-1")],
            ),
            (
                PC_MEMBER_FOR_SHARE,
                SQL_MEMBER_FOR_SHARE,
                "61da4aa437e1973be52b4e357c45c340526f9bcd17377960aab1865f79636669",
                70,
                vec![Value::from("company-1"), Value::from("user-1")],
            ),
            (
                PC_ASSIGNMENT_ACTIVE_QUERY,
                SQL_ASSIGNMENT_ACTIVE_QUERY,
                "2c9e3daad02826f504bbe0c5b82e7a410cdf6e751f3bb2b5dde86be3946ccef6",
                38,
                vec![Value::from("assignment-1"), Value::from(1_700_000_000_000_i64)],
            ),
            (
                PC_ROLE_ALLOWS_ALLOWED,
                SQL_ROLE_ALLOWS_ALLOWED,
                "3f90049c4c4dc7ada1a935e208e9640ea358f305da8a877c603f24d308a06522",
                40,
                vec![Value::from("role-1"), Value::from("company-1"), Value::from("iam.manage")],
            ),
            (
                PC_ROLE_ALLOWS_OK,
                SQL_ROLE_ALLOWS_OK,
                "4a8322af0c1c1ce4e86104e043a0ac019be1c06567adb19efa1d5a539431575e",
                35,
                vec![Value::from("role-1"), Value::from("company-1"), Value::from("iam.manage")],
            ),
            (
                PC_EMERGENCY_MEMBER_PAIR,
                SQL_EMERGENCY_MEMBER_PAIR,
                "910a2dff7bdaf20b71f55f6b503007f473bb215e0c16986da6a19f92edfdeefc",
                109,
                vec![Value::from("company-1"), Value::from("user-1")],
            ),
            (
                PC_ROLE_LOCK,
                SQL_ROLE_LOCK,
                "c17ee2b76c65318f659af7a9533bb7a70cf591ec9861ccc4aaf776298668722e",
                64,
                vec![Value::from("company-1"), Value::from("role-1")],
            ),
            (
                PC_USER_ID_ATTRIBUTE,
                SQL_USER_ID_ATTRIBUTE,
                "2dd3c12b7f5ff5f3748eacc9fa1e5bb59bbccd19b34b627d1cdfb8e7ea8ea760",
                32,
                vec![Value::from("user-1")],
            ),
            (
                PC_REVOKED_SESSION_QUERY,
                SQL_REVOKED_SESSION_QUERY,
                "1140c036e1318a239ebf7db703456eb28045256c4d640a6fb25dda931cbff1bc",
                87,
                vec![Value::from("session-1"), Value::from("company-1"), Value::from("user-1")],
            ),
            (
                PC_WORK_CONTEXT_LOCK,
                SQL_WORK_CONTEXT_LOCK,
                "db149b1f6073438d25dbdf746f3fba0f3201d0f6621880f2874e8178488f90db",
                83,
                vec![Value::from("session-1"), Value::from("company-1")],
            ),
            (
                PC_ACTIVE_IAM_ROLE_REVISION,
                SQL_ACTIVE_IAM_ROLE_REVISION,
                "09ba7216fb88f85eafa654ed85a0758206ac04590e90b4635db129ea424166ee",
                108,
                vec![Value::from("role-1"), Value::from("company-1"), Value::from(3_i64)],
            ),
            (
                PC_TECHNOLOGY_ADVISORY_LOCK,
                SQL_TECHNOLOGY_ADVISORY_LOCK,
                "b2b646b99ceca955132f809b489eaf2900175fbe7419f0d0f15543def6138dec",
                56,
                vec![],
            ),
            (
                PC_CONNECTION_LOOKUP,
                SQL_CONNECTION_LOOKUP,
                "210a7bb7e7d18cd1d93d7c7e7a16fe88350e63638cfe0ae1505b7b63ab38e40e",
                57,
                vec![Value::from("company-1"), Value::from("connection-1")],
            ),
            (
                PC_LIFECYCLE_GROUP_PROBE,
                SQL_LIFECYCLE_GROUP_PROBE,
                "b46119670127b7e8832cb58d90ec33e00865484b4229e2489b453efaaff36dea",
                66,
                vec![Value::from("connection-1"), Value::from("external-1")],
            ),
            (
                PC_LIFECYCLE_REVIEW_CASE_PROBE,
                SQL_LIFECYCLE_REVIEW_CASE_PROBE,
                "6878234e709e880015d80c16a55537b11531dcbd2a61c5e21d2b4fc3dd118e2a",
                108,
                vec![Value::from("company-1"), Value::from("case-1")],
            ),
            (
                PC_LIFECYCLE_WORKER_AUTHORITY,
                SQL_LIFECYCLE_WORKER_AUTHORITY,
                "d97405f3c3ba0f6c985017b887c1a4ac1ce7931709eb8665e6faf77d867fb8d8",
                133,
                vec![Value::from("assignment-1"), Value::from(1_700_000_000_000_i64)],
            ),
            (
                PC_RETIREMENT_CLEARANCE_OWNER,
                SQL_RETIREMENT_CLEARANCE_OWNER,
                "9bec920598c59661839f07a6fbf40989edff55a3c05a18ee94fe5f61aa0b19b9",
                245,
                vec![
                    Value::from("company-1"),
                    Value::from("user-1"),
                    Value::from(1_700_000_000_000_i64),
                    Value::Null,
                    Value::Null,
                    Value::from("equipment"),
                ],
            ),
        ];
        for (kind, sql, sha, bytes, values) in &cases {
            let planned = plan(kind, values).unwrap();
            assert_eq!(planned.sql, *sql, "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
            assert_eq!(planned.sql.len(), *bytes, "{kind}");
            assert_eq!(sha256(planned.sql), *sha, "{kind}");
            assert!(planned.sql.starts_with("SELECT "), "{kind}");
        }
        assert!(plan(PC_RETIREMENT_CLEARANCE_OWNER, &[Value::from("company-1")]).is_err());
        assert!(plan(PC_ASSIGNMENT_ACTIVE_QUERY, &[Value::from("assignment-1"), Value::from(-1_i64)]).is_err());
        assert!(plan(PC_TECHNOLOGY_ADVISORY_LOCK, &[Value::from("extra")]).is_err());
    }

    #[test]
    fn lock_and_transaction_plans_pin_caller_unit_statements() {
        let cases: [(&str, &str, &str, usize, Vec<Value>); 19] = [
            (
                PC_MIGRATION_MFA_PROBE,
                SQL_MIGRATION_MFA_PROBE,
                "c66babbb0dc5eb554a0848d516e2347fa1f570193aa827c2e2c67454e93e03a7",
                153,
                vec![Value::from("user-1")],
            ),
            (
                PC_PROTECTED_MIGRATION_IDENTITY,
                SQL_PROTECTED_MIGRATION_IDENTITY,
                "501ad8aadc675fbefce4bdb07c22f69aa08155a3804f7ff3e360d9bfd4d35321",
                128,
                vec![Value::from("company-1"), Value::from("user-1")],
            ),
            (
                PC_MIGRATION_IDENTITY_LOCK,
                SQL_MIGRATION_IDENTITY_LOCK,
                "462ec7fabee2fb35eb4bc93387e58147b1554d98256e51e4d527f669838002c4",
                122,
                vec![Value::from("identity-1"), Value::from("company-1"), Value::from("connection-1")],
            ),
            (
                PC_MFA_ENABLED_PROBE,
                SQL_MFA_ENABLED_PROBE,
                "c65bf0f98d83374e2cac42701839eef3d441895353c7f7954136237f98900fdc",
                49,
                vec![Value::from("user-1")],
            ),
            (
                PC_SESSION_EXISTS,
                SQL_SESSION_EXISTS,
                "2da4a779305de0f3cdf1c478b0b18b5eced4fcd0631c43868c4709a6b899a6da",
                47,
                vec![Value::from("session-1"), Value::from("user-1")],
            ),
            (
                PC_POLICY_GRANT_REVIEW_PROBE,
                SQL_POLICY_GRANT_REVIEW_PROBE,
                "60840570c737065cf476dccc504ff30c634a3c0bfc8ba7b6dfd1b09389057b2a",
                77,
                vec![Value::from("review-1"), Value::from("company-1")],
            ),
            (
                PC_PENDING_INVITATION_PROBE,
                SQL_PENDING_INVITATION_PROBE,
                "b7d4733ee240815b5d67d1ccb886504b2e3012fc84588d457c957aee65d4e48c",
                99,
                vec![Value::from("invitation-1"), Value::from("company-1"), Value::from(1_700_000_000_000_i64)],
            ),
            (
                PC_SESSION_IDS_BY_USER,
                SQL_SESSION_IDS_BY_USER,
                "026b05ce519fec09062aae73227434c171e9cea808117fb4effce6d4b6889bff",
                39,
                vec![Value::from("user-1")],
            ),
            (
                PC_SUSPENDED_MEMBER_PROBE,
                SQL_SUSPENDED_MEMBER_PROBE,
                "ed421f1353cebdc68da9af2d66787775888d5af0882cbb236dbd741054edfda2",
                98,
                vec![Value::from("company-1"), Value::from("user-1"), Value::from(3_i64)],
            ),
            (
                PC_MEMBER_LOCK,
                SQL_MEMBER_LOCK,
                "9640b17f62b46a8ca46a5de9545be7206d06f8e561439e809e029deb5bd8a229",
                71,
                vec![Value::from("company-1"), Value::from("user-1")],
            ),
            (
                PC_GRANT_PARENT_GRANTABLE,
                SQL_GRANT_PARENT_GRANTABLE,
                "0202f1e6fed5ae2454d35d1e191d3bebbe5e2b22ae9e221a4ecea8e8f988b0d4",
                215,
                vec![Value::from("role-1"), Value::from("company-1")],
            ),
            (
                PC_GRANT_TARGET_MEMBER,
                SQL_GRANT_TARGET_MEMBER,
                "bd316a61f217cf38b091cba49ff552d3d48ff9ce125730f5a9d639dd14da0798",
                78,
                vec![Value::from("company-1"), Value::from("user-1")],
            ),
            (
                PC_PUBLISHED_ROLE_GRANT,
                SQL_PUBLISHED_ROLE_GRANT,
                "a06707e21fddf429836e1cfa25337206f5b0e728fbdc031542577f2f3743b105",
                252,
                vec![Value::from("company-1"), Value::from("role-1")],
            ),
            (
                PC_GRANT_MODULE_PERMISSIONS,
                SQL_GRANT_MODULE_PERMISSIONS,
                "0d41646a5e1c999d77ebf9d4fd3bc55440cc5e7a12b5cda0dc2e6dafa49c8a04",
                195,
                vec![Value::from("role-1"), Value::from("company-1")],
            ),
            (
                PC_LIFECYCLE_DIRECTORY_GUARD,
                SQL_LIFECYCLE_DIRECTORY_GUARD,
                "d866f9af3de008ab2852aa1fdf544df6233e603fb4ec1482c1061b5aa146b7f4",
                258,
                vec![Value::Null, Value::from("company-1"), Value::from("user-1")],
            ),
            (
                PC_BEGIN_SERIALIZABLE,
                SQL_BEGIN_SERIALIZABLE,
                "547004d6c33e887b6fe478e1d23004ef14c3fa1c8c4756ec52aea4a3933e7fb0",
                34,
                vec![],
            ),
            (
                PC_BEGIN_REPEATABLE_READ_ONLY,
                SQL_BEGIN_REPEATABLE_READ_ONLY,
                "884b307eaf68c26c0ee2c95bfebc014c633d0d00e03a5e60391e7b2efc4dcd48",
                47,
                vec![],
            ),
            (
                PC_COMMIT,
                SQL_COMMIT,
                "79663c1d3b43ceaf9ee728e501c64b57ae2e4d6cb36ff5c65eddcda1de27342f",
                6,
                vec![],
            ),
            (
                PC_ROLLBACK,
                SQL_ROLLBACK,
                "587fa628a9fe4642ac0e22825a97e81d388af674f7251a9fb699f96901dcb710",
                8,
                vec![],
            ),
        ];
        for (kind, sql, sha, bytes, values) in &cases {
            let planned = plan(kind, values).unwrap();
            assert_eq!(planned.sql, *sql, "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
            assert_eq!(planned.sql.len(), *bytes, "{kind}");
            assert_eq!(sha256(planned.sql), *sha, "{kind}");
        }
        assert!(plan(PC_SESSION_EXISTS, &[Value::from("session-1")]).is_err());
        assert!(plan(PC_SUSPENDED_MEMBER_PROBE, &[Value::from("company-1"), Value::from("user-1"), Value::from(-1_i64)]).is_err());
        assert!(plan(PC_COMMIT, &[Value::from("extra")]).is_err());
    }

    #[test]
    fn table_variants_and_json_array_plans_pin_closed_statements() {
        let cases: [(&str, &str, &str, usize, Vec<Value>); 37] = [
            (PC_ASSIGNMENT_LOCK_COMPANY, SQL_ASSIGNMENT_LOCK_COMPANY, "338a8139e998a1b4485ba0a9187f3d6b639e6e8a63770c1482c80541b5e9880c", 66, vec![Value::from("a1"), Value::from("c1")]),
            (PC_ASSIGNMENT_LOCK_PLATFORM, SQL_ASSIGNMENT_LOCK_PLATFORM, "ff868f1aca4481679480922d226dba1dc292680d50147e83ee1a2b185d451eec", 57, vec![Value::from("a1")]),
            (PC_RECOVERY_ADMIN_COMPANY, SQL_RECOVERY_ADMIN_COMPANY, "4f7daaa880a583b29e76b488c1052593d9e126b9b064c422216397112436a7e7", 241, vec![Value::from("c1"), Value::from("u1"), Value::from("holding_owner"), Value::from(1_700_000_000_000_i64)]),
            (PC_RECOVERY_ADMIN_PLATFORM, SQL_RECOVERY_ADMIN_PLATFORM, "ed82a1e530327ff22cc9aead33b224eb7f8997c0ee54c48cd0004b97d84dc7eb", 220, vec![Value::from("c1"), Value::from("u1"), Value::from("platform_admin"), Value::from(1_700_000_000_000_i64)]),
            (PC_ADMIN_LOCK_COMPANY, SQL_ADMIN_LOCK_COMPANY, "b442d6a476aa4d36f315f2d5ce1bf4aff548d23a221efc752e38dadf0d916655", 118, vec![Value::from("role-1"), Value::from("u1"), Value::from(1_700_000_000_000_i64), Value::from("c1")]),
            (PC_ADMIN_LOCK_PLATFORM, SQL_ADMIN_LOCK_PLATFORM, "2a6bf966863855caedad4aab9b626b300c439379a0db8d2f326c9eaf8d1f85ec", 109, vec![Value::from("role-1"), Value::from("u1"), Value::from(1_700_000_000_000_i64)]),
            (PC_REVOKE_ASSIGNMENT_COMPANY, SQL_REVOKE_ASSIGNMENT_COMPANY, "ce2e5f7862965c45b965408fa9190b6ae5fcadad2cff7522073f3e02eabea100", 66, vec![Value::from(1_700_000_000_000_i64), Value::from("a1")]),
            (PC_REVOKE_ASSIGNMENT_PLATFORM, SQL_REVOKE_ASSIGNMENT_PLATFORM, "7bb63510240374a155edb7f67143897bc535b7e2cb0c5d26bbba992d0e94c69d", 75, vec![Value::from(1_700_000_000_000_i64), Value::from("a1")]),
            (PC_PROPOSER_AUTHORITY_COMPANY, SQL_PROPOSER_AUTHORITY_COMPANY, "c2eaaf9b606bdb446f88781b43abfdc369118ec103a35a4124b90e10487f5b16", 350, vec![Value::from("a1"), Value::from("c1"), Value::from("u1"), Value::from(1_700_000_000_000_i64)]),
            (PC_PROPOSER_AUTHORITY_PLATFORM, SQL_PROPOSER_AUTHORITY_PLATFORM, "a181a40ba36a9565aba485ebd350d220e64baf7b40690dd287a03ffe20a11c02", 359, vec![Value::from("a1"), Value::from("c1"), Value::from("u1"), Value::from(1_700_000_000_000_i64)]),
            (PC_REVIEWER_AFFECTED_COMPANY, SQL_REVIEWER_AFFECTED_COMPANY, "29ae9ff9b266c380bceb91fdb8f18a7b28b18a82cd21d3a3dacc329f2636b531", 125, vec![Value::from("role-1"), Value::from(1_700_000_000_000_i64), Value::from("u1"), Value::from("c1")]),
            (PC_REVIEWER_AFFECTED_PLATFORM, SQL_REVIEWER_AFFECTED_PLATFORM, "6c16bec280d69d8c03f91395f640de04fa6b9c295dc50789887969ff313066c6", 116, vec![Value::from("role-1"), Value::from(1_700_000_000_000_i64), Value::from("u1"), Value::from("c1")]),
            (PC_INVALIDATE_ROLE_COMPANY, SQL_INVALIDATE_ROLE_COMPANY, "ea7a6fa5ec3fd7e5bbfa8a6fb93aae5d42b36742444fc6bc6887dbf713eb37fb", 72, vec![Value::from("role-1"), Value::from("c1")]),
            (PC_INVALIDATE_ROLE_PLATFORM, SQL_INVALIDATE_ROLE_PLATFORM, "f2f913dfbf1698423b510792bd212d8100a2d529dd6c9e9a16bf137e05caac62", 63, vec![Value::from("role-1")]),
            (PC_TRANSACTION_ASSIGNMENT_COMPANY, SQL_TRANSACTION_ASSIGNMENT_COMPANY, "897a6f60220e84f5e307dc8fe3570a2c8516db6cfa40cd5523f8e2ca5e4b2a41", 80, vec![Value::from("a1"), Value::from("u1"), Value::from("c1")]),
            (PC_TRANSACTION_ASSIGNMENT_PLATFORM, SQL_TRANSACTION_ASSIGNMENT_PLATFORM, "2cba491b27a7358a0165660d1d62a23079d8c197763b1e1de534e3d37704fcae", 71, vec![Value::from("a1"), Value::from("u1")]),
            (PC_RECOVERY_AUTHORITY_COMPANY, SQL_RECOVERY_AUTHORITY_COMPANY, "38abe1f9ae596d2b47922d28ec1ae41d08d7c9a088d4fbd3dd79e823a9d53aec", 231, vec![Value::from("c1"), Value::from("holding_owner"), Value::from(1_700_000_000_000_i64)]),
            (PC_RECOVERY_AUTHORITY_PLATFORM, SQL_RECOVERY_AUTHORITY_PLATFORM, "87e5003723daea1b1139ed639f8f308a1acf2daf54ad4bc216a567ac5575f6da", 210, vec![Value::from("c1"), Value::from("platform_admin"), Value::from(1_700_000_000_000_i64)]),
            (PC_RECOVERY_OWNER_COMPANY, SQL_RECOVERY_OWNER_COMPANY, "03f0239c07cc665202b95526d6f682976c8884b92d765f95f41c159c37bb5511", 116, vec![Value::from("u1"), Value::from("holding_owner"), Value::from(1_700_000_000_000_i64), Value::from("c1")]),
            (PC_RECOVERY_OWNER_PLATFORM, SQL_RECOVERY_OWNER_PLATFORM, "f6cfb94f9295b20d10b4956e5002377e719e97bc8a977b35e2dfb45dbc18ba28", 107, vec![Value::from("u1"), Value::from("platform_admin"), Value::from(1_700_000_000_000_i64)]),
            (PC_GRANT_PARENT_LOCK_COMPANY, SQL_GRANT_PARENT_LOCK_COMPANY, "e87d1ac3ca1d72148366829911119dac79f2c35baab99a02a156e16721886501", 47, vec![Value::from("a1")]),
            (PC_GRANT_PARENT_LOCK_PLATFORM, SQL_GRANT_PARENT_LOCK_PLATFORM, "62ad02a1292d0de38259ac1625dd7e20ac753c007b2f075396b9819727880305", 56, vec![Value::from("a1")]),
            (PC_GRANT_REVIEWER_EXPIRY_COMPANY, SQL_GRANT_REVIEWER_EXPIRY_COMPANY, "1c3ddebf7db112d9b1a4e15e3446ca292fd7ecefea1e630e6cfe5c3d5c0d3b50", 47, vec![Value::from("a1")]),
            (PC_GRANT_REVIEWER_EXPIRY_PLATFORM, SQL_GRANT_REVIEWER_EXPIRY_PLATFORM, "672c53168cbac2f5ff86ef9f1907ec3a16ec6874eb67269aa3096f0658f06f6c", 56, vec![Value::from("a1")]),
            (PC_API_USER_ASSIGNMENT_COMPANY, SQL_API_USER_ASSIGNMENT_COMPANY, "83d2cc2ec1aa8336270392fb46075cbc9efb7af812d8cdd2208a4ca4bf19071f", 60, vec![Value::from("u1"), Value::from("c1")]),
            (PC_API_USER_ASSIGNMENT_PLATFORM, SQL_API_USER_ASSIGNMENT_PLATFORM, "c815e04400c4c74002b041fb944cce67b845dda9c32f15bfb376d3d2d23977ef", 51, vec![Value::from("u1")]),
            (PC_API_USER_GRANT_LOCKS_COMPANY, SQL_API_USER_GRANT_LOCKS_COMPANY, "cb8cca6e2f47f43ef37ed11bb0d8f8c08dfef3e5e9eaacbcd1bb3f80c92af644", 71, vec![Value::from("u1"), Value::from("c1")]),
            (PC_API_USER_GRANT_LOCKS_PLATFORM, SQL_API_USER_GRANT_LOCKS_PLATFORM, "b40785563f6a0fdc418b994d4c8bdef50d128decb1698a12f0b6836b85bfd2e9", 62, vec![Value::from("u1")]),
            (PC_DIRECTORY_REVOKE_COMPANY, SQL_DIRECTORY_REVOKE_COMPANY, "68b46ee97f2f7758ebf0a51ff19effe42621c477208e13f8ce904ff457a26f0f", 119, vec![Value::from(1_700_000_000_000_i64), Value::from("m1")]),
            (PC_DIRECTORY_REVOKE_PLATFORM, SQL_DIRECTORY_REVOKE_PLATFORM, "f398ce93bb3f46cd3cd3b3b184eed966bae2b7c260ab4d8489c85aca2b8fc497", 128, vec![Value::from(1_700_000_000_000_i64), Value::from("m1")]),
            (PC_IAM_AUDIT_FEED, SQL_IAM_AUDIT_FEED, "d503a182879a4410bf8ee55ddd7f15f408e3df894b1627b78bc92e20908f1c31", 214, vec![Value::from("c1"), Value::from("n"), Value::from("n"), Value::from("n"), Value::Null, Value::Null, Value::Null, Value::Null]),
            (PC_REVIEW_CAMPAIGN_PAGE, SQL_REVIEW_CAMPAIGN_PAGE, "4c8248ffdfd9c2c6344347da8ab5d78816f4b163c1a3f4987a1da0b0c32e25b9", 94, vec![Value::from("c1")]),
            (PC_DIRECTORY_IDENTITY_LINKS, SQL_DIRECTORY_IDENTITY_LINKS, "3fcf05de647373bdf1b0a7b5fde3314f5ee05a6d33da83eef8a40f670e5f1653", 227, vec![Value::from("authority-1"), Value::from("[\"e1\"]")]),
            (PC_DIRECTORY_AFFECTED_POSITIONS, SQL_DIRECTORY_AFFECTED_POSITIONS, "b6510d7b2c9e96d9f871b1ebe112ee61305079b9693d2a56a22bb60c13054d68", 694, vec![Value::from("[\"conn-1\"]"), Value::from("[\"grp-1\"]")]),
            (PC_DIRECTORY_COMPANY_NAMES, SQL_DIRECTORY_COMPANY_NAMES, "747ece9f4e6ab8667c884e128b40287f962bd489188ed96f8ddf4f6cdcc9071d", 167, vec![Value::from("[\"c1\"]")]),
            (PC_DIRECTORY_AFFECTED_PEOPLE, SQL_DIRECTORY_AFFECTED_PEOPLE, "11ab149ef969d309c7fa51aa29a4f32c4ddb835e7b9bae0d138d611f8a0ae83b", 452, vec![Value::from("[\"u1\"]"), Value::from("[\"p1\"]")]),
            (PC_DIRECTORY_MEMBERSHIP_CLAIMS, SQL_DIRECTORY_MEMBERSHIP_CLAIMS, "61df44280a30f13a640acfe8384f8a9ff53727450fb16046a84e65866a5da44a", 301, vec![Value::from("conn-1"), Value::from("grp-1"), Value::from("[\"m1\"]")]),
        ];
        for (kind, sql, sha, bytes, values) in &cases {
            let planned = plan(kind, values).unwrap();
            assert_eq!(planned.sql, *sql, "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
            assert_eq!(planned.sql.len(), *bytes, "{kind}");
            assert_eq!(sha256(planned.sql), *sha, "{kind}");
            assert!(planned.sql.starts_with("SELECT ") || planned.sql.starts_with("UPDATE "), "{kind}");
        }
        assert!(plan(PC_ASSIGNMENT_LOCK_COMPANY, &[Value::from("a1")]).is_err());
        assert!(plan(PC_IAM_AUDIT_FEED, &[Value::from("c1")]).is_err());
        assert!(plan(PC_DIRECTORY_IDENTITY_LINKS, &[Value::from("a1"), Value::from(7_i64)]).is_err());
        assert!(plan(PC_DIRECTORY_COMPANY_NAMES, &[Value::from("not-json")]).is_ok());
    }

    #[test]
    fn json_list_and_remaining_lock_plans_pin_closed_statements() {
        let cases: [(&str, &str, &str, usize, Vec<Value>); 21] = [
            (PC_USER_ID_NAME_EMAIL_JSON, SQL_USER_ID_NAME_EMAIL_JSON, "a2399ab2ce9f61a2213ccbd57319190eb2efa6fec3e5d3063d7b863467115015", 89, vec![Value::from("[\"u1\"]")]),
            (PC_USER_ID_NAME_JSON, SQL_USER_ID_NAME_JSON, "e6b94dc3757282350ebe558c96ab246bdf04e6e03809aa034d7b1bfc21b146f4", 83, vec![Value::from("[\"u1\"]")]),
            (PC_PRINCIPAL_DISPLAY_IDS, SQL_PRINCIPAL_DISPLAY_IDS, "3f7da67bec016b63e3698c94b2ee2e58f038debbf5de9ca248722bc623c26d7b", 155, vec![Value::from("[\"u1\"]")]),
            (PC_USER_ID_NAME_EMAIL_NAMES, SQL_USER_ID_NAME_EMAIL_NAMES, "f360b07cfb7ce09af411940f537097f203ed148d7fe03e5207cae62b82217c0e", 106, vec![Value::from("[\"u1\"]")]),
            (PC_ACTIVE_RECIPIENTS_JSON, SQL_ACTIVE_RECIPIENTS_JSON, "a91d6322c5b5b7bf7bd53a6d6b0752bfe946583467d6ca0a84e35276b33f93fd", 227, vec![Value::from("c1"), Value::from("[\"u1\"]"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_EXEC_ACTIVE_CONTEXT_ASSIGNMENTS_JSON, SQL_EXEC_ACTIVE_CONTEXT_ASSIGNMENTS_JSON, "b5449858f29f15315946597e004f2da6a09f31dde773a0cca3bd253f97bde534", 148, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from("[\"a1\"]")]),
            (PC_CAMPAIGN_ITEMS_JSON, SQL_CAMPAIGN_ITEMS_JSON, "aaa3f36a1ff3bbe10fa2e17ac0cbdafe5d462a68860967c1a8ddfbee61d14ef0", 250, vec![Value::from("c1"), Value::from("[\"camp1\"]")]),
            (PC_COMMERCIAL_SEAT_ACCOUNTS_JSON, SQL_COMMERCIAL_SEAT_ACCOUNTS_JSON, "8b57e6d8e50dc5edc4307e3282f698a934ae11ae66652efb19b686f80094e845", 245, vec![Value::from("[\"u1\"]")]),
            (PC_SESSION_IDS_LOCK_JSON, SQL_SESSION_IDS_LOCK_JSON, "1e3cc5d0d18afd9578ffade5e9079f541dd86cdd6f864489c6b0fa621ac8f87e", 102, vec![Value::from("[\"s1\"]")]),
            (PC_IAM_ROLES_JSON, SQL_IAM_ROLES_JSON, "7a96a33b66c2320551829863dcb91770199842995dadf04a366925b985163f48", 371, vec![Value::from("c1"), Value::from("[\"r1\"]")]),
            (PC_BETA_REVIEWED_ROLE_GUARD, SQL_BETA_REVIEWED_ROLE_GUARD, "9d4d40b57218ef3a73b7def5c72683ab67e782de1e51cec48e9f37b6ddbf36a7", 93, vec![Value::from("r1"), Value::from("c1"), Value::from(3_i64)]),
            (PC_SESSION_LOCAL_SHARE, SQL_SESSION_LOCAL_SHARE, "aec825e4ae8111b436adf70f652c762b1a677c6c7f509d0039013af55b05ed5f", 93, vec![Value::from("s1"), Value::from("u1")]),
            (PC_PLATFORM_ASSIGNMENT_SHARE, SQL_PLATFORM_ASSIGNMENT_SHARE, "441abd571a11cdf78cb6f44a4d01af79b3afb873da4d35616318a700ba626928", 140, vec![Value::from("a1"), Value::from("u1"), Value::from("r1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_WORKFLOW_ACTIVE_CONTEXT_LOCK, SQL_WORKFLOW_ACTIVE_CONTEXT_LOCK, "110682d96fa584f98966f96470615146387eb414cddfa136e7579ccf17caed08", 90, vec![Value::from("s1"), Value::from("c1")]),
            (PC_ASSIGNMENT_SHARE, SQL_ASSIGNMENT_SHARE, "4080f2070f9053b79931b0d5aa52e504ab07af4f4eaf5d3052d60e7e3f6e0140", 47, vec![Value::from("a1")]),
            (PC_WORKFLOW_ACTIVE_GRANT, SQL_WORKFLOW_ACTIVE_GRANT, "1375b17fb64a6bcdd1974a4bd894764c33b6ccbf94a95706a41a639c310ef7ca", 275, vec![Value::from("s1"), Value::from("c1"), Value::from("u1"), Value::from("a1"), Value::from("u1"), Value::from("r1"), Value::from(3_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_DIRECTORY_REFRESH_MEMBER, SQL_DIRECTORY_REFRESH_MEMBER, "dd2aeb8ecfe6edf36c5c692b239f6f0176e498019752fa5de424440234c37280", 253, vec![Value::from("c1"), Value::from("u1"), Value::from(1_700_000_000_000_i64)]),
            (PC_PAYROLL_CANCELLATION_LOCK, SQL_PAYROLL_CANCELLATION_LOCK, "4080f2070f9053b79931b0d5aa52e504ab07af4f4eaf5d3052d60e7e3f6e0140", 47, vec![Value::from("a1")]),
            (PC_PRIVATE_START_SESSION_EMAIL, SQL_PRIVATE_START_SESSION_EMAIL, "585a6bf9592f8020c28b97116a22af768a206ca917b61994a5a41b99400a17a7", 60, vec![Value::from("u1")]),
            (PC_DEVICE_ACTIVE_SESSION, SQL_DEVICE_ACTIVE_SESSION, "46240ed5f75f0a2c3c49b1ec7904e85b7a43ba44452218ce8704434da3c113a2", 134, vec![Value::from("s1")]),
            (PC_IAM_AUTH_DIRECTORY_IDENTITY, SQL_IAM_AUTH_DIRECTORY_IDENTITY, "17db07d096727167133c17d25ef0576a8619a41fa0d2f1f2fddfc68d13f5c62d", 269, vec![Value::from("conn1"), Value::from("ext1"), Value::from(1_700_000_000_000_i64)]),
        ];
        for (kind, sql, sha, bytes, values) in &cases {
            let planned = plan(kind, values).unwrap();
            assert_eq!(planned.sql, *sql, "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
            assert_eq!(planned.sql.len(), *bytes, "{kind}");
            assert_eq!(sha256(planned.sql), *sha, "{kind}");
        }
        assert!(plan(PC_USER_ID_NAME_EMAIL_JSON, &[Value::from("not-json")]).is_ok());
        assert!(plan(PC_ACTIVE_RECIPIENTS_JSON, &[Value::from("c1"), Value::from("[\"u1\"]")]).is_err());
    }

    #[test]
    fn private_session_and_fixed_probe_plans_pin_closed_statements() {
        let cases: [(&str, &str, &str, usize, Vec<Value>); 188] = [
            (PC_BEGIN_READ_COMMITTED, SQL_BEGIN_READ_COMMITTED, "7fb4b5a7dca2722fffe493de75ebb4273e8edfc3aeb099770827ce15a1eec517", 36, vec![]),
            (PC_SET_LOCK_TIMEOUT, SQL_SET_LOCK_TIMEOUT, "7596f02d47ffbe91c986fc1c3b0e2032254efa50443bebcf654842bc902a1957", 27, vec![]),
            (PC_LOCK_SESSION_EXCLUSIVE, SQL_LOCK_SESSION_EXCLUSIVE, "a4b8a2c4af1ec1ad9fd415cb427a205921a67ac9035acae1a8cfd6345d478230", 36, vec![]),
            (PC_SAVEPOINT_PROVIDER_CONTEXT, SQL_SAVEPOINT_PROVIDER_CONTEXT, "3a65e77eb876bd92e2ae124a7a239c6475aae152181ad54b6af5868d9f3851d7", 33, vec![]),
            (PC_LOCK_PROVIDER_CONTEXTS, SQL_LOCK_PROVIDER_CONTEXTS, "2ed5712a0a57f5a0d770fd91fabac40ff973a545418ca54bde856bb9fe489f19", 48, vec![]),
            (PC_RELEASE_SAVEPOINT_PROVIDER_CONTEXT, SQL_RELEASE_SAVEPOINT_PROVIDER_CONTEXT, "6db5edb9b96185e2e2bccb0a4f0d44886fd7828d20184adfaed22cbb81063140", 41, vec![]),
            (PC_ROLLBACK_TO_SAVEPOINT_PROVIDER_CONTEXT, SQL_ROLLBACK_TO_SAVEPOINT_PROVIDER_CONTEXT, "f3dea36b6a9b6a74837af7ec894cbb3c035218d8c69c71557e4ff1d2763761d5", 45, vec![]),
            (PC_LOCK_PLATFORM_COMMERCIAL_SHARE, SQL_LOCK_PLATFORM_COMMERCIAL_SHARE, "f21e005dbea7eed808f5747b55fb656992a6fae65b073af120a394ffe3442b9c", 214, vec![]),
            (PC_LOCK_SSO_BINDINGS_SHARE, SQL_LOCK_SSO_BINDINGS_SHARE, "1721fb2cf82b2bd06d651e5d63c4714893fef0ba3dc8b3322b727bc046d097f7", 45, vec![]),
            (PC_PLATFORM_CONTEXT_ASSIGNMENTS, SQL_PLATFORM_CONTEXT_ASSIGNMENTS, "62f68336df820856249f60c30ed816cb814c8870162291fc93a039f2550f484d", 361, vec![Value::from("u1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_INSPECTOR_MEMBER_PERSON, SQL_INSPECTOR_MEMBER_PERSON, "db743b927786c639963b388444195f72dca8924e9f14303d50051e34dd29e999", 66, vec![Value::from("c1"), Value::from("u1")]),
            (PC_INSPECTOR_MEMBER_ALIASES, SQL_INSPECTOR_MEMBER_ALIASES, "567828eb4c50dcf468f1312042cc9801f59b912f65caf72ef845b5927d4eb298", 66, vec![Value::from("c1"), Value::from("p1")]),
            (PC_BETA_ACCEPTED_ASSIGNMENT, SQL_BETA_ACCEPTED_ASSIGNMENT, "ae5dc14bb1dd32167e26b70b57a5b9b29e6960a3d47b8c0f1c1b4b3a70868fef", 91, vec![Value::from("a1"), Value::from("u1"), Value::from(1_700_000_000_000_i64)]),
            (PC_BETA_REVIEWED_INVITATION, SQL_BETA_REVIEWED_INVITATION, "c4e5bf2576ef2a6a897286f43fbc852d359992d856b62fcdf3017b74762e3caa", 130, vec![Value::from("c1"), Value::from("i1")]),
            (PC_BETA_INVITER_GUARD, SQL_BETA_INVITER_GUARD, "8af0075cb62a9daeb605d15bc6a360702ed24aeac1c20c700d70d17daae1660d", 203, vec![Value::from("u1"), Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_BETA_REVIEWED_PARENT_GUARD, SQL_BETA_REVIEWED_PARENT_GUARD, "fed6b50435d46dea1650eb384dcb5c4ad85e960ecdeda9458e948ba867b9a240", 58, vec![Value::from("a1"), Value::from(1_700_000_000_000_i64), Value::from("u1"), Value::from("c1"), Value::from(1_700_000_000_000_i64)]),
            (PC_SAME_PERSON_PROBE, SQL_SAME_PERSON_PROBE, "89d25802d187f38145e4d5f333b8c38a937a9f8db32e3236028dcb52bfb2361e", 34, vec![Value::from("u1"), Value::from("u2"), Value::from("c1")]),
            (PC_ASSIGNMENT_VERSION_BY_COMPANY_USER, SQL_ASSIGNMENT_VERSION_BY_COMPANY_USER, "79779c97d2fc6af808b3a726b504e12d476c6f05bab79ee40fe64d54f9df2ea0", 73, vec![Value::from("a1"), Value::from("u1"), Value::from("c1")]),
            (PC_EXECUTIVE_CONNECTION_SELECTED_GRANT, SQL_EXECUTIVE_CONNECTION_SELECTED_GRANT, "678ee0c4c5c7249e70894b2e09d82d3f393ef1029a9acb778f844f85a6ed8153", 141, vec![Value::from("a1"), Value::from("c1"), Value::from("u1")]),
            (PC_PLATFORM_SELF_ASSIGNMENTS, SQL_PLATFORM_SELF_ASSIGNMENTS, "006f5098db772945684b3f17d6c1ab169c87abd6d73e11afda6be1a107b65d0c", 85, vec![Value::from(1_700_000_000_000_i64), Value::from("u1")]),
            (PC_FINANCE_SETUP_CANDIDATES, SQL_FINANCE_SETUP_CANDIDATES, "5b2a17e74ce1f5f1faf2247465c3515336d5b0b536cee7dd3ddf168e05355f67", 249, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_FINANCE_SETUP_INDEPENDENT, SQL_FINANCE_SETUP_INDEPENDENT, "309c6329eb4c3d34e22b8005a3d50a127867a184b6a77be5ade339b0d1b98002", 166, vec![Value::from(r#"["u1"]"#), Value::from(r#"["u2"]"#), Value::from("c1")]),
            (PC_PEOPLE_ACCESS_IDENTITIES, SQL_PEOPLE_ACCESS_IDENTITIES, "51c7579aeea80460a039b6bf0471cf64ac0fcfa021e0c4e30f70c9fc89a96eba", 192, vec![Value::from("c1")]),
            (PC_PEOPLE_ACCESS_HIERARCHIES, SQL_PEOPLE_ACCESS_HIERARCHIES, "88c5d6195c190914dc14513d3e3a299a4e49cff672aaa6ba02f37fcc08236cb5", 111, vec![Value::from("c1")]),
            (PC_LOCK_IAM_PERMISSIONS_SHARE, SQL_LOCK_IAM_PERMISSIONS_SHARE, "90eb76dace61b1ff11e6def0b1a4551985c3dbc852db4f90eaed20de6cc72383", 40, vec![]),
            (PC_ACCESS_DIAGNOSIS_NODE, SQL_ACCESS_DIAGNOSIS_NODE, "9188105b65e163495da3f20ab01ca80360a837cb774de4093e8683f93fa8d354", 714, vec![Value::from("branch"), Value::from("s1"), Value::from("b1"), Value::from("b1"), Value::from("u1")]),
            (PC_ACCESS_DIAGNOSIS_PARENT, SQL_ACCESS_DIAGNOSIS_PARENT, "47e287868a56d41c7eab99c251c8e1b25332ca86920c02f98d77580fa3eef25e", 231, vec![Value::from("n1"), Value::from("c1")]),
            (PC_PROFILE_ACCOUNT_USER, SQL_PROFILE_ACCOUNT_USER, "be99eebc235f7b1a8e13725db2389aa011eb99decbac70d8127c47c00a51b16f", 37, vec![Value::from("u1")]),
            (PC_DIRECTORY_USER_NAME_EMAIL, SQL_DIRECTORY_USER_NAME_EMAIL, "f58850391f6b95f7136bdb8efa880c36593d2ba0b7d916ef61cb27b962f25524", 40, vec![Value::from("u1")]),
            (PC_PROJECT_CURRENT_AUTHORITY, SQL_PROJECT_CURRENT_AUTHORITY, "a30f71535b39252916f7f91d1625d2e8043dc7b183bac0f82c7b35ada8367094", 209, vec![Value::from("a1"), Value::from("c1"), Value::from("u1"), Value::from("r1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_PROJECT_CURRENT_WORK_AUTHORITY, SQL_PROJECT_CURRENT_WORK_AUTHORITY, "7ff186351f08dadff93119e861a7ef5d56cacb64f7ababcc75c62a3be36f3599", 157, vec![Value::from("a1"), Value::from("c1"), Value::from("u1"), Value::from("r1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_LEGAL_EVIDENCE_SAME_PERSON, SQL_LEGAL_EVIDENCE_SAME_PERSON, "90460b5ee1e2bb08047feeaf525a5bee3fa5f6c20629143ba6da6a3201602d77", 37, vec![Value::from("a1"), Value::from("a2"), Value::from("c1")]),
            (PC_RECORDS_ASSIGNMENT_EXISTS, SQL_RECORDS_ASSIGNMENT_EXISTS, "1d79c9a95205458d56351cefccfdbe43674a81771864b66d79f65fdf5d609869", 114, vec![Value::from("u1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_AGENT_ASSIGNMENT_PROBE, SQL_AGENT_ASSIGNMENT_PROBE, "f16ec583a906653769a58f02e643701c5126056318ca56c818272c310a63f352", 373, vec![Value::from("a1"), Value::from("u1"), Value::from("c1"), Value::from("r1"), Value::from(1_i64), Value::from(1_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_PAYROLL_ACTIVE_GRANT, SQL_PAYROLL_ACTIVE_GRANT, "167d30d9f5dce4e989b547b80e66ecde097551a7d7e568ff3cd420331200c0fe", 343, vec![Value::from("a1"), Value::from("c1"), Value::from("u1"), Value::from("r1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from("payroll.read"), Value::from("b1"), Value::from("d1")]),
            (PC_INBOX_AUDIENCE_RECIPIENTS, SQL_INBOX_AUDIENCE_RECIPIENTS, "8e24a221df86428f098a1922226241fc3e29bcb1fd8bf090203e4500b03e15e0", 603, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from("company"), Value::from("company"), Value::from("n1"), Value::from("b1"), Value::from("company"), Value::from("n1"), Value::from("d1")]),
            (PC_INBOX_ACTIVE_FANOUT, SQL_INBOX_ACTIVE_FANOUT, "c902c006ed6f594e4d36e9932f43990582335b13be200f4f752d02e5f0cab24f", 174, vec![Value::from("c1"), Value::from("u1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_COLLAB_TEXT_MENTION_ACCOUNTS, SQL_COLLAB_TEXT_MENTION_ACCOUNTS, "a26d70c72e39ab35221112b801da9f15703d100322a475a37162704776726a54", 118, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_MEMBER_DIRECTORY_MEMBER_IDS, SQL_MEMBER_DIRECTORY_MEMBER_IDS, "069e181e9d8189de4a363a4041d65caec994cce8b1709a8acdc01ae9e9c368ec", 449, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_i64), Value::from("b1"), Value::from("b1")]),
            (PC_CAPTURE_JOB_ASSIGNMENT_VERSION, SQL_CAPTURE_JOB_ASSIGNMENT_VERSION, "f465737f38974be91f9d0884e3fea0a5df190aa076c5e11d651a7afd87c11460", 105, vec![Value::from("a1"), Value::from("u1"), Value::from("c1"), Value::from(1_700_000_000_000_i64)]),
            (PC_PRINCIPAL_SEARCH_PEOPLE, SQL_PRINCIPAL_SEARCH_PEOPLE, "ddf43117a5ca530bb975e7c7815a6373151f7de246842996e97014d8689e056e", 126, vec![Value::from("%ann%")]),
            (PC_RETIREMENT_DIRECTORY_EVIDENCE, SQL_RETIREMENT_DIRECTORY_EVIDENCE, "f1ecd65f7d6cf3f6826b09425b0868d8b0c9ae3ac9987185ca515fdff40d0d2f", 922, vec![Value::from("case-1"), Value::from("c1"), Value::from("co1")]),
            (PC_RETIREMENT_CLEARANCE_OWNERS, SQL_RETIREMENT_CLEARANCE_OWNERS, "30e2fe8e046e683671be14cec3a6f82522731d141774e206d7d2fe3c1228bebb", 838, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64)]),
            (PC_PMS_SOURCE_RECIPIENTS, SQL_PMS_SOURCE_RECIPIENTS, "0d047841514e7e177590f958985f0e1ecb12c6b24bbc5624521a13ca0b571a60", 834, vec![Value::from("c1"), Value::from("u1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from("b1"), Value::from("b1")]),
            (PC_LEGAL_PEOPLE_SOURCE, SQL_LEGAL_PEOPLE_SOURCE, "64dc9a93389a9deacad72ea3bf361f79eb47944592031b5ff784f8b39d5fb43a", 1117, vec![Value::from("c1"), Value::from("b1"), Value::from("d1"), Value::from("records.read"), Value::from("b1"), Value::from("d1"), Value::from("records.read"), Value::from("records.read"), Value::from("reviewer"), Value::from("reviewer"), Value::from("%ann%"), Value::from("%ann%"), Value::from("i1"), Value::from("reviewer"), Value::from("i1")]),
            (PC_LOCK_MIGRATION_PERSON, SQL_LOCK_MIGRATION_PERSON, "74bae88d96d19b8b34fd309540eac1634db1bb1456ab89d6a1a2143c480ad59b", 305, vec![Value::from("p1"), Value::from("c1"), Value::from("u1")]),
            (PC_ATTACHMENT_WORKSPACE_LOCK, SQL_ATTACHMENT_WORKSPACE_LOCK, "b56f0dc573bbf9bfece932f41d93a35ae6500e9caa778ce62e99c4ec500baa5a", 140, vec![Value::from("s1"), Value::from("c1")]),
            (PC_ATTACHMENT_ASSIGNMENT_SHARE, SQL_ATTACHMENT_ASSIGNMENT_SHARE, "7d5f97de1e349dc86d07354f667332ffb2f5a0e3fd064822e3c85bd631fed233", 1280, vec![Value::from("a1"), Value::from(7_i64), Value::from("u1"), Value::from("staff"), Value::from("c1"), Value::from("b1"), Value::from("d1")]),
            (PC_EXECUTIVE_ACTIVE_GRANT, SQL_EXECUTIVE_ACTIVE_GRANT, "a21ef98126617257ff278fc4cba73b295461121dcc5cfa50e9e8c0e9f27f9ef3", 939, vec![Value::from("a1"), Value::from("c1"), Value::from("u1"), Value::from("staff"), Value::from(7_i64), Value::from("branch"), Value::from("b1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_FINANCE_DUE_ASSIGNMENT, SQL_FINANCE_DUE_ASSIGNMENT, "3d083226df23f1dfff54e79684fbf6c5be8d1b8d69fb546dc65a1fd957bcef23", 380, vec![Value::from("a1"), Value::from("u1"), Value::from("c1"), Value::from("staff"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_PUSH_SESSION_GUARD, SQL_PUSH_SESSION_GUARD, "413c7bedc8b874c6e79c2aa36fabfbacab6dea628273b3c7f33a6322bc803b8c", 526, vec![Value::from("s1"), Value::from("c1"), Value::from("u1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_ACCOUNT_DIRECTORY_GATE, SQL_ACCOUNT_DIRECTORY_GATE, "4d7414ed15c1ba34632ea60a611e59f697737c9361cd4502723ca30223e715ac", 494, vec![Value::from("c1"), Value::from("u1"), Value::from("s1"), Value::from("c1"), Value::from("u1"), Value::from(1_700_000_000_000_i64)]),
            (PC_PUSH_SESSION_EXISTS, SQL_PUSH_SESSION_EXISTS, "5606aeeb75f5e13b46a4a9d79dfb143d63bee0fd1a5547b4bede0814b4d27637", 65, vec![Value::from("s1"), Value::from("u1"), Value::from("2026-12-08T00:00:00.000Z")]),
            (PC_FINANCE_DELEGATED_ASSIGNMENT, SQL_FINANCE_DELEGATED_ASSIGNMENT, "1c913e1af805a949b846532f6f0f6cbec3c930d221f25839b392ff17d877b47b", 168, vec![Value::from("a1"), Value::from("u1"), Value::from("c1"), Value::from("staff"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_FINANCE_ATTACHMENT_REVIEW_VERSION, SQL_FINANCE_ATTACHMENT_REVIEW_VERSION, "cac170c0d675702236498073d8347f0cb186539ec64f8e03a42d966977b30ed1", 116, vec![Value::from("r1"), Value::from("c1")]),
            (PC_FINANCE_ATTACHMENT_MIGRATION_VERSION, SQL_FINANCE_ATTACHMENT_MIGRATION_VERSION, "33b64d49823da237d7c07b7ad181d7a7443640e62dfa1dcf80b1cfe74d6a72b8", 119, vec![Value::from("m1"), Value::from("c1")]),
            (PC_OPERATIONS_WORKSPACE_CANDIDATES, SQL_OPERATIONS_WORKSPACE_CANDIDATES, "300daa443f83d70cc30323f1a3deefff407bb29592699ce1e15ab09cced73999", 545, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_PAYROLL_ADVANCE_ALERT_TARGET, SQL_PAYROLL_ADVANCE_ALERT_TARGET, "977f8864e43b387ca54bd0b4628b25465c9a64b4016c7c76ded889978b049342", 878, vec![Value::from("ad1"), Value::from("c1"), Value::from("u1"), Value::from("u1"), Value::from(1_700_000_000_000_i64)]),
            (PC_PAYROLL_CORRECTION_ALERT_TARGET, SQL_PAYROLL_CORRECTION_ALERT_TARGET, "afe55161db05e127479a4a50236642c55e5b35df8373fc5d0be8ba9957398e20", 522, vec![Value::from("u1"), Value::from("co1"), Value::from("c1"), Value::from(1_700_000_000_000_i64)]),
            (PC_EXECUTIVE_CURRENT_AUTHORITY, SQL_EXECUTIVE_CURRENT_AUTHORITY, "ece6c2e38f63a907b2e0a1835fed3e4306568d054a4f6053afd0118f6f1c18a8", 2148, vec![Value::from("a1"), Value::from("c1"), Value::from("u1"), Value::from("staff"), Value::from("b1"), Value::from("d1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(7_i64), Value::from(7_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(3_i64), Value::from(3_i64), Value::from(2_i64), Value::from(2_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from("s1"), Value::from("s1"), Value::from("s1"), Value::from(5_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_SSO_CENTRAL_BINDING, SQL_SSO_CENTRAL_BINDING, "ca4c78a4d06668a312f17e86c0b2c909734ab601c9f3c04f6d7c4f03a1da8c97", 165, vec![Value::from("s1")]),
            (PC_SSO_PARENT_SESSION, SQL_SSO_PARENT_SESSION, "b79301992b013b7521edcebf6f0387f58225cf55b1901a350b4f307e1a1290c7", 664, vec![Value::from("t1")]),
            (PC_ATTACHMENT_REVIEW_IMAGE, SQL_ATTACHMENT_REVIEW_IMAGE, "fb1ccd5e1203edd431aeef5ad9054dd655f1ea08a965bd519e5452da01269f64", 301, vec![Value::from("r1"), Value::from("c1")]),
            (PC_ATTACHMENT_MIGRATION_IMAGE, SQL_ATTACHMENT_MIGRATION_IMAGE, "34a76a9f4d46c9eb7979afbc21f16168141efa16d81b40445d316bc90be76ca3", 851, vec![Value::from("m1"), Value::from("c1")]),
            (PC_LEGACY_COMPANY_EXISTS, SQL_LEGACY_COMPANY_EXISTS, "0ee25cf802e54d2432828c3f67cff16e89d92656b424ca395fb75c764077053a", 224, vec![Value::from("c1")]),
            (PC_LEGACY_ASSIGNMENTS_ROWS, SQL_LEGACY_ASSIGNMENTS_ROWS, "e24faa572e68daa8651c162610e2682ea43cbfa9b19e8f76da0ebdb2f87a5446", 977, vec![Value::from("c1")]),
            (PC_LEGACY_DIRECTORY_STALE, SQL_LEGACY_DIRECTORY_STALE, "76de0a81e757f94d047229567e8ceeab5520d4466492818f008e6959c786319b", 484, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_LEGACY_WITNESS_VALID, SQL_LEGACY_WITNESS_VALID, "47c95ec99441f70580cdda26b59c9aac0d624f6d723f1f5f62535f0d845b3f36", 416, vec![Value::from(1_700_000_000_000_i64), Value::from("[]"), Value::from("c1")]),
            (PC_LEGACY_TRANSITION_DEADLINE, SQL_LEGACY_TRANSITION_DEADLINE, "93f5bb85c5df1083685f1f2d78d73ffce7489be8f362bb669b57844112d8477a", 820, vec![Value::from("c1"), Value::from("c1"), Value::from("c1"), Value::from("c1"), Value::from("c1"), Value::from(1_700_000_000_000_i64)]),
            (PC_STAFF_COMPANY_AUTHORITY, SQL_STAFF_COMPANY_AUTHORITY, "e4185f3f5f1e87a3c31a13578351b3d9336493022df39ab27d3f94ab8569d522", 467, vec![Value::from("a1"), Value::from("c1"), Value::from("workflow.manage"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_STAFF_PERSON_ASSIGNMENT_GUARD, SQL_STAFF_PERSON_ASSIGNMENT_GUARD, "d5414674831275d080e180c5eaf298a56b8adfe61fbf0d0ee3bb1a4dcbac6848", 1318, vec![Value::from("u1"), Value::from("c1"), Value::from("u2"), Value::from("c2"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_STAFF_COMPANY_AUTHORITY_GUARD, SQL_STAFF_COMPANY_AUTHORITY_GUARD, "19c3653539adc5d52b6ce0ab7d87882032c3d7ec48570b4bd91fa15c78445ccd", 463, vec![Value::from("a1"), Value::from("c1"), Value::from("workflow.manage"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_IAM_CURRENT_AUTHORITY_GUARD, SQL_IAM_CURRENT_AUTHORITY_GUARD, "f89c859622dcafe1bfea89a642da2c828f36743e02c387c9b927e0be0d596a75", 1166, vec![Value::from("s1"), Value::from("c1"), Value::from("u1"), Value::from(1_i64), Value::from("a1"), Value::from(1_i64), Value::from("a1"), Value::from("c1"), Value::from("u1"), Value::from(7_i64), Value::from(7_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(7_i64), Value::from("c1"), Value::from("u1"), Value::from(7_i64), Value::from("role"), Value::from("c1"), Value::from(2_i64), Value::from(2_i64)]),
            (PC_HR_APPOINTMENT_GUARD, SQL_HR_APPOINTMENT_GUARD, "2f451c09af61404c8bb9e67629be7f41c9d863dcaeff57d8e449e897ea3cc1ff", 1100, vec![Value::from("c1"), Value::from("c1"), Value::from(3_i64), Value::from("u1")]),
            (PC_OPERATIONS_EXCEPTIONS_GUARD, SQL_OPERATIONS_EXCEPTIONS_GUARD, "5d6b262a29e7ca05e33356ebc9ea0218cf3481bb460f4a847bc9a9e1ade2f1a3", 1372, vec![Value::from("c1"), Value::from("u1"), Value::from("records.read"), Value::from("b1"), Value::from("d1")]),
            (PC_OPERATIONS_REVIEW_AUTHORITY_GUARD, SQL_OPERATIONS_REVIEW_AUTHORITY_GUARD, "76581775378567aaf7fde94fcfc5922df466e462d3ce097611b7f04a2aea22a2", 154, vec![Value::from("a1"), Value::from("c1"), Value::from("u1")]),
            (PC_ACTIVE_DECISION_ROLE_GUARD, SQL_ACTIVE_DECISION_ROLE_GUARD, "006b6dff4b9e3d2ee561dd7492af8da535c5129140386c1967dba19f59e99523", 96, vec![Value::from("a1"), Value::from("manager")]),
            (PC_LOCK_QUEUED_AUTHORITY_SHARE, SQL_LOCK_QUEUED_AUTHORITY_SHARE, "98e7ab5751eadfed07fd5c9ea532a34634c06cfd95d1c2d78f9a25af66951a3c", 283, vec![]),
            (PC_STAFF_REQUEST_ROUTE, SQL_STAFF_REQUEST_ROUTE, "5ee74052a4a01e8f49bb6263174e6dc203f96e20077fdd070118931bdb112360", 329, vec![Value::from("u1"), Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from("b1"), Value::from("d1")]),
            (PC_LEGACY_LOCK_TIMEOUT, SQL_LEGACY_LOCK_TIMEOUT, "7596f02d47ffbe91c986fc1c3b0e2032254efa50443bebcf654842bc902a1957", 27, vec![]),
            (PC_LEGACY_TABLE_LOCK, SQL_LEGACY_TABLE_LOCK, "cc6ce2a3ee46366abd40a652fc51cb1bfed3f1a5f5d2db144b00df81a03e7cb4", 223, vec![]),
            (PC_WORKER_STARTUP_JOB_AUTHORITY, SQL_WORKER_STARTUP_JOB_AUTHORITY, "ada97a983da4e866439be1dd6ce7d542612f8c7b7918cfd96303f042a0de4465", 578, vec![Value::from("a1"), Value::from("u1"), Value::from("c1"), Value::from("staff"), Value::from(7_i64), Value::from("s1")]),
            (PC_EMPLOYEE_REQUEST_ACT_ON, SQL_EMPLOYEE_REQUEST_ACT_ON, "59e96a023670988376277c39e2e3ca0b53973fcd51db11f2053662a98143b7ce", 312, vec![Value::from("c1")]),
            (PC_MY_ACCESS_ASSIGNMENTS, SQL_MY_ACCESS_ASSIGNMENTS, "2290daf61e96b54b2d4ef998fd7ac43c577048fc8ec0cabda1d020fef2fdf17b", 634, vec![Value::from(1_700_000_000_000_i64), Value::from("u1")]),
            (PC_DIRECTORY_PERSON_ASSIGNMENTS, SQL_DIRECTORY_PERSON_ASSIGNMENTS, "863c672f71513566c36ed626b4c6ab6d26d861d1b1a746f4fedae0fd25fc98aa", 137, vec![Value::from("u1"), Value::from("c1")]),
            (PC_EXEC_RECIPIENT_PREVIEW_ASSIGNMENTS, SQL_EXEC_RECIPIENT_PREVIEW_ASSIGNMENTS, "75d8308af0b9a64161d82e0c17b159442b4f3da71a19091d6457ee93953823d5", 1502, vec![Value::from("c1"), Value::from("u1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_EXEC_RECIPIENT_ACTIVE_CONTEXTS, SQL_EXEC_RECIPIENT_ACTIVE_CONTEXTS, "6e5f486de4f6e6dcfd51d090c09f38cf54d44f593d98646401e75da303dbb88f", 151, vec![Value::from("c1"), Value::from("u1"), Value::from(1_700_000_000_000_i64)]),
            (PC_EXEC_RECIPIENT_CONTEXT, SQL_EXEC_RECIPIENT_CONTEXT, "ca5b1a5fc7163585e5663ab159be0ee77c8ac3fb3b642a7262cca1579f7aab0f", 174, vec![Value::from("c1"), Value::from("u1"), Value::from("a1"), Value::from(1_700_000_000_000_i64)]),
            (PC_MANAGE_ERPX_GRANTS, SQL_MANAGE_ERPX_GRANTS, "2edd269c19e4f978da6711336fa5a6b86820b2a5bacb62597b12526c90463762", 473, vec![Value::from("u1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_IAM_SERVICE_NODES, SQL_IAM_SERVICE_NODES, "81cd00858ac5f636a7052c6e623e18d0de74cefff77fe51776bee3f03c76957c", 302, vec![Value::from("c1"), Value::from(1_i64), Value::from("n1"), Value::from("n1")]),
            (PC_IAM_MAPPINGS_ALL, SQL_IAM_MAPPINGS_ALL, "c50e8ab4b6ea31f1ab33ee78175db2e907781d3933e7de457f76ba553aeeae40", 57, vec![Value::from("c1")]),
            (PC_IAM_MAPPINGS_SCOPED, SQL_IAM_MAPPINGS_SCOPED, "ab8da42bf1c8a6376bcd6d7b41db75dbe26007c179864c0a4348c3c3349d646a", 312, vec![Value::from("c1"), Value::from("n1"), Value::from("n1"), Value::from("c1")]),
            (PC_IAM_REVIEWS_SCOPED, SQL_IAM_REVIEWS_SCOPED, "01473921d9c024e1ddd615b3d087ccee07ee5b7a3bbda0387c4af7dacc0aeb32", 479, vec![Value::from("c1"), Value::from(1_i64), Value::from("u1"), Value::from(1_i64), Value::from("n1"), Value::from("c1"), Value::from("n1")]),
            (PC_IAM_REVIEWS_PLATFORM, SQL_IAM_REVIEWS_PLATFORM, "0b0fad78a66a0558cea11719aa7031391858eb1a713564f1737850c852b7903f", 285, vec![Value::from("c1"), Value::from(1_i64), Value::from("u1"), Value::from(1_i64), Value::from("n1"), Value::from("c1"), Value::from("n1")]),
            (PC_WORKFLOW_ROLE_POOLS, SQL_WORKFLOW_ROLE_POOLS, "2cf73d8ce8ab85db4379d142792edb2fa9bf86899655770a0b82a2f13b04786f", 3827, vec![Value::from("c1"), Value::from(1_i64), Value::from(1_i64), Value::from("c1"), Value::from(1_i64), Value::from(1_i64), Value::from("b1"), Value::from("d1"), Value::from("b1"), Value::from("b1"), Value::from("d1"), Value::from("d1")]),
            (PC_WORKFLOW_ROLE_USERS, SQL_WORKFLOW_ROLE_USERS, "ecb7bfda63ad589b6fbf08e3b676b3da757bcedc2f90b75593adf4f7b071c256", 3535, vec![Value::from("c1"), Value::from(1_i64), Value::from(1_i64), Value::from("c1"), Value::from("hr_admin"), Value::from("hr_admin"), Value::from(1_i64), Value::from(1_i64), Value::from("b1"), Value::from("d1"), Value::from("b1"), Value::from("b1"), Value::from("d1"), Value::from("d1")]),
            (PC_EMPLOYEE_REQUEST_LIST, SQL_EMPLOYEE_REQUEST_LIST, "e959271c43777d99b3e2202f2a8e3f7ad06893885d4cada6b0c488d281f8ef18", 1159, vec![Value::from("c1"), Value::from("b1"), Value::from("b1"), Value::from("d1"), Value::from("d1"), Value::from(1_i64), Value::from("u1"), Value::from("u1"), Value::from("u1"), Value::from("u1"), Value::from("u1"), Value::from("u1")]),
            (PC_IAM_AUTHORITY_PLATFORM, SQL_IAM_AUTHORITY_PLATFORM, "91008dd02408cb3cfb573e8f7f4518f699c97a6f461b55828b1abac7a81fdad5", 1686, vec![Value::from("c1"), Value::from("u1"), Value::from("staff"), Value::from("s1"), Value::from(1_700_000_000_000_i64)]),
            (PC_IAM_AUTHORITY_COMPANY, SQL_IAM_AUTHORITY_COMPANY, "d0543f98be1ad5b837efdbecbc5a8a46b8762000b18d88a1544fed09598a328e", 3314, vec![Value::from("c1"), Value::from("u1"), Value::from("staff"), Value::from("s1"), Value::from(1_700_000_000_000_i64)]),
            (PC_IAM_ASSIGNMENTS_PLATFORM, SQL_IAM_ASSIGNMENTS_PLATFORM, "03c61faf5f6bc6880c2e21b707d3a09fe15233808e74a38d913ea328f8a2566c", 857, vec![Value::from("c1"), Value::from("u1"), Value::from("u1")]),
            (PC_IAM_ASSIGNMENTS_COMPANY, SQL_IAM_ASSIGNMENTS_COMPANY, "ac59efdcf877602675f27bd97ec7b39a8f0f0762dd83efb90203b098d52918e5", 770, vec![Value::from("c1"), Value::from("c1"), Value::from("u1"), Value::from("u1")]),
            (PC_IAM_ASSIGNMENTS_SCOPED, SQL_IAM_ASSIGNMENTS_SCOPED, "b37c888be6c5141c7dc32d0fd2f68894a533b338e97303f3d25df8ca2d4ef086", 1029, vec![Value::from("c1"), Value::from("c1"), Value::from("u1"), Value::from("u1"), Value::from("n1"), Value::from("n1"), Value::from("c1")]),
            (PC_STAFF_ACTIVE_PERSON, SQL_STAFF_ACTIVE_PERSON, "39757d519e9c49abb828a82f105344abc7261d7eefe69fa38225dc0465c2c3f7", 2318, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from("u1")]),
            (PC_ACCOUNT_AUTHORITY_SNAPSHOT, SQL_ACCOUNT_AUTHORITY_SNAPSHOT, "3f58eb5ce03f24bc7bcebb8fdee3add13d156b453e162506d9e8ff6e24bb332e", 3544, vec![Value::from("c1"), Value::from("u1"), Value::from(1_700_000_000_000_i64), Value::from("s1"), Value::from(1_700_000_000_000_i64)]),
            (PC_EXEC_ACTIVE_EVIDENCE_HOLDING, SQL_ACTIVE_HOLDING, "c8a3b9d1226af706f9056b6149acebcd77781e9c4beea3677d7412a35c13d70d", 1416, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from("a1")]),
            (PC_EXEC_ACTIVE_EVIDENCE_BRANCH, SQL_ACTIVE_BRANCH, "77dd1752fd71f7b2d663b81671dc782889271bbebd3015863a5428e6582c36c2", 1772, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from("b1"), Value::from("b1"), Value::from("a1")]),
            (PC_EXEC_ACTIVE_EVIDENCE_DEPARTMENT, SQL_ACTIVE_DEPARTMENT, "31b858d4b4509f223853c51946902494a653561f134768a9e40d982ed9ebb193", 1547, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from("b1"), Value::from("d1"), Value::from("a1")]),
            (PC_EXEC_PENDING_EVIDENCE_HOLDING, SQL_PENDING_HOLDING, "5fb48ad8d6efc77ae6b3f5db162d17cfa04ed726a8ae431e5592f51909ea5056", 1390, vec![Value::from("c1"), Value::from("i1")]),
            (PC_EXEC_PENDING_EVIDENCE_BRANCH, SQL_PENDING_BRANCH, "376ff131e1f9b46afabc2fba122ca6713ad0d5cfcf3f3673453f286a29c5f011", 1746, vec![Value::from("c1"), Value::from("b1"), Value::from("b1"), Value::from("i1")]),
            (PC_EXEC_PENDING_EVIDENCE_DEPARTMENT, SQL_PENDING_DEPARTMENT, "d348ac118a0599bd9cdd291e31c4b0fc37538e08211e7f8d01aac88eb4f9d3d4", 1521, vec![Value::from("c1"), Value::from("b1"), Value::from("d1"), Value::from("i1")]),
            (PC_PAYROLL_CANCELLATION_GRANT, SQL_PAYROLL_CANCELLATION_GRANT, "bdc2c5a6172091809a704874c5097282a63994e5d76743aa7c29fb5a4eaebbc1", 620, vec![Value::from("a1"), Value::from("c1"), Value::from("u1"), Value::from("staff")]),
            (PC_PAYROLL_RECOVERY_GRANT, SQL_PAYROLL_RECOVERY_GRANT, "8d8c3c2695deb1794f7a92e1f99f2d90e06c958c327e680ccd8ba35e067fccfe", 351, vec![Value::from("a1"), Value::from("c1"), Value::from("u1"), Value::from("staff"), Value::from("payroll.prepare")]),
            (PC_PAYROLL_RECOVERY_GRANT_GUARD, SQL_PAYROLL_RECOVERY_GRANT_GUARD, "e13522a9a29714f3426ea3972a2f1644ed78b328ac257675fbc5625c5d3e1fe4", 336, vec![Value::from("a1"), Value::from("c1"), Value::from("u1"), Value::from("role"), Value::from("permission")]),
            (PC_PAYROLL_CANCELLATION_GRANT_GUARD, SQL_PAYROLL_CANCELLATION_GRANT_GUARD, "40d9a97e5ac6bc8875dc6910a2dd1f56e7f2b9ec67e552d188484686551dc802", 605, vec![Value::from("a1"), Value::from("c1"), Value::from("u1"), Value::from("role")]),
            (PC_EXEC_REPORT_TARGET_GUARD, SQL_EXEC_REPORT_TARGET_GUARD, "54d48ff72ad7ca4397f63b196f5e16a0f43429b3ca05f46c0874849a3fe3033e", 2816, vec![Value::from("a1"), Value::from("c1"), Value::from("u1"), Value::from("role"), Value::from(3_i64), Value::from("branch"), Value::from("b1"), Value::from(1_i64), Value::from(2_i64), Value::from(3_i64), Value::from(4_i64), Value::from(5_i64), Value::from(6_i64), Value::from("department")]),
            (PC_WORKFLOW_CONTEXT_GUARD, SQL_WORKFLOW_CONTEXT_GUARD, "a16491f19581c09f922861a5fca304fc9a5445ad9bb4c87ba4e2e606eae4adb9", 225, vec![Value::from("s1"), Value::from("c1"), Value::from("u1"), Value::from("a1"), Value::from(1_i64), Value::from(2_i64)]),
            (PC_WORKFLOW_ASSIGNMENT_VERSION_GUARD, SQL_WORKFLOW_ASSIGNMENT_VERSION_GUARD, "42cd0da86c36cddf59f2244094b5217c3df429282abb1f5bff29686863c48f8c", 1230, vec![Value::from("a1"), Value::from(3_i64), Value::from("u1"), Value::from("role"), Value::from("c1"), Value::from("b1"), Value::from("d1")]),
            (PC_WORKFLOW_ASSIGNMENT_GUARD, SQL_WORKFLOW_ASSIGNMENT_GUARD, "f0d11866b4361d03b84df61b3f41354658eae4c276fbbaac0772ef005b426f03", 394, vec![Value::from("a1"), Value::from("u1"), Value::from("role"), Value::from("c1"), Value::from("b1"), Value::from("d1")]),
            (PC_CALENDAR_ACTIVE_RECIPIENTS, SQL_CALENDAR_ACTIVE_RECIPIENTS, "4676d5c456e539988b915a5deaa7790e62e14d67fe52006e27ea69717b251efa", 209, vec![Value::from("c1"), Value::from("u1,u2"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_SYSTEM_EVIDENCE_LOCK_IAM_REVIEW, SQL_SYSTEM_EVIDENCE_LOCK_IAM_REVIEW, "dab61da6b6e31797ad766f450133a09c4a6cdd7c95ffe48b03abee5791c2426c", 79, vec![Value::from("id1"), Value::from("c1")]),
            (PC_SYSTEM_EVIDENCE_LOCK_IAM_MIGRATION, SQL_SYSTEM_EVIDENCE_LOCK_IAM_MIGRATION, "02d21f732470f5ede5bc05107b1e30f24f66fa79f9a57398b693540cba1974a6", 82, vec![Value::from("id1"), Value::from("c1")]),
            (PC_SYSTEM_EVIDENCE_LOCK_PEOPLE_PROVISION_OPERATION, SQL_SYSTEM_EVIDENCE_LOCK_PEOPLE_PROVISION_OPERATION, "50feceac93140c09dc7ff15664318d87982eef29865865f0045480a422233bda", 95, vec![Value::from("id1"), Value::from("c1")]),
            (PC_SYSTEM_EVIDENCE_UPDATE_IAM_REVIEW, SQL_SYSTEM_EVIDENCE_UPDATE_IAM_REVIEW, "79338b7e02df618cde2c96d64ad463ac7fb6262eaf57c763dfed6ed1cca19d33", 70, vec![Value::from("id1"), Value::from("c1")]),
            (PC_SYSTEM_EVIDENCE_UPDATE_IAM_MIGRATION, SQL_SYSTEM_EVIDENCE_UPDATE_IAM_MIGRATION, "de0598a902a0a6af3923580f02d5ad259baca5d3300bec2961638daa410f3c24", 73, vec![Value::from("id1"), Value::from("c1")]),
            (PC_SYSTEM_EVIDENCE_UPDATE_PEOPLE_PROVISION_OPERATION, SQL_SYSTEM_EVIDENCE_UPDATE_PEOPLE_PROVISION_OPERATION, "3f8fe1ecedf70a82f6dab0287bd2d49c8267fc47cf2454243aa8204575c9cd85", 100, vec![Value::from("id1"), Value::from("c1"), Value::from(1_700_000_000_000_i64)]),
            (PC_EXEC_ACTIVE_EVIDENCE_SEARCH, SQL_EXEC_ACTIVE_EVIDENCE_SEARCH, "67941da5d9ca73b0f8a3a559494d79d3ba1af912fa27083f8112395be009c2c7", 2258, vec![Value::from("c1"), Value::from(1_i64), Value::from(2_i64), Value::from(3_i64), Value::from(1_i64), Value::from(1_i64), Value::from("b1"), Value::from("b1"), Value::from(1_i64), Value::from("b1"), Value::from(Value::Null), Value::from(Value::Null), Value::from(Value::Null), Value::from(Value::Null), Value::from(Value::Null), Value::from(Value::Null), Value::from(Value::Null), Value::from(Value::Null), Value::from(Value::Null), Value::from(10_i64)]),
            (PC_EXEC_PENDING_EVIDENCE_SEARCH, SQL_EXEC_PENDING_EVIDENCE_SEARCH, "b9857eb26f1bd7a50370ef78670e33474403918eafc63f521f09af943809d8fe", 2203, vec![Value::from("c1"), Value::from(1_i64), Value::from(1_i64), Value::from("b1"), Value::from("b1"), Value::from(1_i64), Value::from("b1"), Value::from(Value::Null), Value::from(Value::Null), Value::from(Value::Null), Value::from(Value::Null), Value::from(Value::Null), Value::from(Value::Null), Value::from(Value::Null), Value::from(10_i64)]),
            (PC_BRANCH_COVERS_REVIEW, SQL_BRANCH_COVERS_REVIEW, "4500602e9462b8d511d5dc7544d8dc493b2d3d08d6d0a9c0492cf0cb51514d18", 221, vec![Value::from("n1"), Value::from("c1"), Value::from("b1")]),
            (PC_UM_ATTACHMENT_COMPANIES, SQL_UM_ATTACHMENT_COMPANIES, "65983cb6ee5c2734ee29a4090a91d6d33d6e8a67c7d7528df08f93307b00355d", 66, vec![]),
            (PC_WORKER_STARTUP_SUBJECT_OPTIONS, SQL_WORKER_STARTUP_SUBJECT_OPTIONS, "e314b85003b5f25fabd880272ddb070535650b0cff1ad53d364eec308aa62063", 186, vec![Value::from("u1,u2"), Value::from("a"), Value::from("a")]),
            (PC_FINANCE_ATTACHMENT_REVIEW_GUARD, SQL_FINANCE_ATTACHMENT_REVIEW_GUARD, "fbd108733a6c537f23a6e5d834a4596c71d4b2267a79ac12ae32aa707622bd32", 75, vec![Value::from("a1"), Value::from("c1"), Value::from(1_i64)]),
            (PC_FINANCE_ATTACHMENT_MIGRATION_GUARD, SQL_FINANCE_ATTACHMENT_MIGRATION_GUARD, "ad252408d6f2e54ffc290b8e798594586718554b9b7f9b4f1c47baea8c4350fd", 78, vec![Value::from("a1"), Value::from("c1"), Value::from(1_i64)]),
            (PC_PEOPLE_DIRECTORY_MEMBER_LINK_GUARD, SQL_PEOPLE_DIRECTORY_MEMBER_LINK_GUARD, "381e3265c06f92ae3120b995f4319cd786b82faf43d044c6809d0b75f1a5c62f", 655, vec![Value::from("u1"), Value::from("c1"), Value::from(1_i64), Value::from(2_i64), Value::from("u2"), Value::from("c2"), Value::from("u3")]),
            (PC_GRANT_SCOPE_NODE, SQL_GRANT_SCOPE_NODE, "b28f88b4e3072633caadb83422d4c63404e9100f7cf88dde515749ce94451ee6", 236, vec![Value::from("n1"), Value::from("c1"), Value::from("branch")]),
            (PC_ADMIN_WORKSPACE_ACTOR_SCOPE, SQL_ADMIN_WORKSPACE_ACTOR_SCOPE, "976e47ef0410ad447e3a4926e51a25a1746f0cc2b86e2cf69f322475e137cedc", 1250, vec![Value::from("c1"), Value::from("b1"), Value::Null, Value::from("a1"), Value::from("u1"), Value::from("admin"), Value::Null, Value::Null, Value::from(5_i64), Value::from(5_i64), Value::Null, Value::from("c1"), Value::from("u1"), Value::from(3_i64), Value::from("c1"), Value::from("u1"), Value::from(3_i64), Value::Null, Value::Null, Value::from("a1"), Value::from("c1"), Value::from(4_i64)]),
            (PC_ADMIN_WORKSPACE_ACTOR_SCOPE_HR, SQL_ADMIN_WORKSPACE_ACTOR_SCOPE_HR, "11b1bf62f4257e823e14f19ed1b7e76d7e2808c8dd3bec9188c26f4d3b29d676", 2329, vec![Value::from("c1"), Value::from("b1"), Value::Null, Value::from("a1"), Value::from("u1"), Value::from("admin"), Value::Null, Value::Null, Value::from(5_i64), Value::from(5_i64), Value::Null, Value::from("c1"), Value::from("u1"), Value::from(3_i64), Value::from("c1"), Value::from("u1"), Value::from(3_i64), Value::Null, Value::Null, Value::from("c1"), Value::from("c1"), Value::from(7_i64), Value::from("u1"), Value::from("a1"), Value::from("c1"), Value::from(4_i64)]),
            (PC_BETA_TEAM_INVITATION_ACTIVE, SQL_BETA_TEAM_INVITATION_ACTIVE, "57c266c631a97fd28a8d3b0ddb9ef8b0be4178c7fd7da9faa565c68a5ab49d3e", 465, vec![Value::from("i1"), Value::from("c1"), Value::from(1_700_000_000_000_i64)]),
            (PC_KNOWN_DIRECTORY_GROUP, SQL_KNOWN_DIRECTORY_GROUP, "b97b69d490be997d2199a586967330d4965c628dec210d224d7d13967a19f00c", 128, vec![Value::from("c1"), Value::from("conn1"), Value::from("g1")]),
            (PC_QUEUED_PERMISSION_AUTHORITY, SQL_QUEUED_PERMISSION_AUTHORITY, "0f792c329086f5d1e4c233dcc672b2a95df45d0ff776b731d66c64d74d4a6659", 879, vec![Value::from("a1"), Value::from("u1"), Value::from("admin"), Value::from("commerce.read"), Value::from("u1"), Value::from("s1"), Value::from(3_i64), Value::from("a1"), Value::from(3_i64), Value::from("c1"), Value::from("b1"), Value::from("d1")]),
            (PC_QUEUED_ACCOUNT_AUTHORITY, SQL_QUEUED_ACCOUNT_AUTHORITY, "eb5be50a60325fb0723defa76a56ae210be5383672bdbad38b366f4e4c95a351", 1412, vec![Value::from("a1"), Value::from("u1"), Value::from("admin"), Value::Null, Value::Null, Value::from(5_i64), Value::from(5_i64), Value::Null, Value::from("c1"), Value::from("u1"), Value::from(3_i64), Value::from("c1"), Value::from("u1"), Value::from(3_i64), Value::Null, Value::Null, Value::from("u1"), Value::Null, Value::Null, Value::from("a1"), Value::Null, Value::from("c1"), Value::from("b1"), Value::from("d1")]),
            (PC_QUEUED_ACCOUNT_AUTHORITY_CONTEXT, SQL_QUEUED_ACCOUNT_AUTHORITY_CONTEXT, "cfd00d9577a016ba579a81a0bfe91a012df0cf7c0580cf0cb00b9f3b7465c664", 1658, vec![Value::from("a1"), Value::from("u1"), Value::from("admin"), Value::from(4_i64), Value::from(4_i64), Value::from(5_i64), Value::from(5_i64), Value::from("s1"), Value::from("c1"), Value::from("u1"), Value::from(3_i64), Value::from("c1"), Value::from("u1"), Value::from(3_i64), Value::Null, Value::Null, Value::from("s1"), Value::from("c1"), Value::from("u1"), Value::from("a1"), Value::from(2_i64), Value::from(4_i64), Value::from("u1"), Value::from("s1"), Value::Null, Value::from("a1"), Value::Null, Value::from("c1"), Value::from("b1"), Value::from("d1")]),
            (PC_QUEUED_ACCOUNT_HR, SQL_QUEUED_ACCOUNT_HR, "1057bf7ba8bf66c737d6255fd66d91f7e06ed6711b27cdefb149ef3b876b115f", 2491, vec![Value::from("a1"), Value::from("u1"), Value::from("admin"), Value::Null, Value::Null, Value::from(5_i64), Value::from(5_i64), Value::Null, Value::from("c1"), Value::from("u1"), Value::from(3_i64), Value::from("c1"), Value::from("u1"), Value::from(3_i64), Value::Null, Value::Null, Value::from("c1"), Value::from("c1"), Value::from(7_i64), Value::from("u1"), Value::from("u1"), Value::Null, Value::Null, Value::from("a1"), Value::Null, Value::from("c1"), Value::from("b1"), Value::from("d1")]),
            (PC_QUEUED_ACCOUNT_CONTEXT_HR, SQL_QUEUED_ACCOUNT_CONTEXT_HR, "241dc4db9aa0278501ff145da5422aa7a2d85f9982182120aa5b25c95286223b", 2737, vec![Value::from("a1"), Value::from("u1"), Value::from("admin"), Value::from(4_i64), Value::from(4_i64), Value::from(5_i64), Value::from(5_i64), Value::from("s1"), Value::from("c1"), Value::from("u1"), Value::from(3_i64), Value::from("c1"), Value::from("u1"), Value::from(3_i64), Value::Null, Value::Null, Value::from("s1"), Value::from("c1"), Value::from("u1"), Value::from("a1"), Value::from(2_i64), Value::from(4_i64), Value::from("c1"), Value::from("c1"), Value::from(7_i64), Value::from("u1"), Value::from("u1"), Value::from("s1"), Value::Null, Value::from("a1"), Value::Null, Value::from("c1"), Value::from("b1"), Value::from("d1")]),
            (PC_PMS_ASSIGNEE_SCOPE, SQL_PMS_ASSIGNEE_SCOPE, "e58479f2bf8d662fca7f25f0f45b1a9b3517cb413361b21e97a5cc94fa663806", 189, vec![Value::from("u1"), Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from("b1")]),
            (PC_MESSAGING_PEOPLE, SQL_MESSAGING_PEOPLE, "4ccf9f1afc552d78f20722a82b511b2f478a75bab5fef1caad274a4cede43562", 131, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_MESSAGING_PEOPLE_TEAM, SQL_MESSAGING_PEOPLE_TEAM, "4bcb91f2f612a281a69fd9b51040adf493e974159045645dce7eb5f5520fd0bb", 226, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from("t1")]),
            (PC_DIRECTORY_USER_EMAIL, SQL_DIRECTORY_USER_EMAIL, "0186a46536d5aea13ef2ccfed0c8e5b1d1bf40043c9f81b28f261b71cb192dc2", 38, vec![Value::from("u1")]),
            (PC_DIRECTORY_USER_ID_NAME_EMAIL, SQL_DIRECTORY_USER_ID_NAME_EMAIL, "b57a8f5b814d9c140b84fa0b94945357db5f2d53c0a4a92698f33e0a4a9d05e7", 43, vec![Value::from("u1")]),
            (PC_USER_IDS_NAME_EMAIL_JSON, SQL_USER_IDS_NAME_EMAIL_JSON, "f360b07cfb7ce09af411940f537097f203ed148d7fe03e5207cae62b82217c0e", 106, vec![Value::from("[]")]),
            (PC_PMS_COMMAND_RECIPIENTS, SQL_PMS_COMMAND_RECIPIENTS, "8298570d0d599a20f63dbf6ca2cfd5f257ec16ce58291e636f24c39af5ec0aac", 586, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from("b1")]),
            (PC_WORKER_STARTUP_SUBJECTS, SQL_WORKER_STARTUP_SUBJECTS, "584edeb24c9bfd9808d6948221277c418dc7dde92879329cabbfd6563717b152", 281, vec![Value::from("c1")]),
            (PC_ATTACHMENT_READ_LOCKS, SQL_ATTACHMENT_READ_LOCKS, "55ab577e24162ca37c0a21865a008c1a04a822cc29f8f56cb6ee88d01103f4ee", 128, vec![]),
            (PC_LEGAL_AI_ASSIGNMENT, SQL_LEGAL_AI_ASSIGNMENT, "b3c16915d690c870058985300a2abcda831681d997e0eff84f12b231ecd19a1e", 375, vec![Value::from("a1"), Value::from("u1"), Value::from("c1"), Value::from("staff"), Value::from(7_i64), Value::from(7_i64), Value::from("b1"), Value::from("d1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_LEGAL_AI_CONTEXT, SQL_LEGAL_AI_CONTEXT, "93d84313c0d66406fb95786c9d37ffe4c2f31399cd2c7fedf70837d05437b423", 270, vec![Value::from("s1"), Value::from("c1"), Value::from("u1"), Value::from("a1"), Value::from(5_i64), Value::from(7_i64), Value::from(1_700_000_000_000_i64), Value::from("s1"), Value::from("c1"), Value::from("u1")]),
            (PC_LEGAL_AI_LEASE, SQL_LEGAL_AI_LEASE, "950baff101022d2ca4286a29f84aa14a9ae360d0c1ec8dcb6029db61d78244f5", 109, vec![Value::from("a1"), Value::from("u1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_LEGAL_AI_AFTER_GENERATION, SQL_LEGAL_AI_AFTER_GENERATION, "d0f83adc6ff04b366f4686baa70df60d8ef04cb60654ce1963a61ed936eb2827", 137, vec![Value::from("a1"), Value::from("u1"), Value::from("c1"), Value::from("staff"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_CALENDAR_COMMAND_AUTHORITY, SQL_CALENDAR_COMMAND_AUTHORITY, "4a029421155e5b1c8624cb215879555e29dd6d7c4a7fac1bfc4b98b9448562e0", 183, vec![Value::from("c1"), Value::from("u1"), Value::from(1_700_000_000_000_i64)]),
            (PC_CALENDAR_SAME_PERSON, SQL_CALENDAR_SAME_PERSON, "90460b5ee1e2bb08047feeaf525a5bee3fa5f6c20629143ba6da6a3201602d77", 37, vec![Value::from("u1"), Value::from("u1"), Value::from("c1")]),
            (PC_ELIGIBLE_ROLE_USERS, SQL_ELIGIBLE_ROLE_USERS, "fcfbf5904b6cc93cd64c89fc8d38dd3341ceddebfb6c712899d3a5931d36070d", 616, vec![Value::from("c1"), Value::from("hr_admin"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from("hr_admin"), Value::from("b1"), Value::from("d1")]),
            (PC_PLATFORM_REVOKED_SESSION, SQL_PLATFORM_REVOKED_SESSION, "bdc7017f774b8e9825460a254dfa6127a335cfef97046cf9325419573df4d83d", 93, vec![Value::from("s1"), Value::from("u1")]),
            (PC_USER_EXTENDED_NAME_EMAIL, SQL_USER_EXTENDED_NAME_EMAIL, "241f9abf2f77e4f1def61de1873f28c116a671c4bb4a7f68768d53c9b46d4d7e", 55, vec![Value::from("u1")]),
            (PC_ROLE_ALLOWS_QUERY, SQL_ROLE_ALLOWS_QUERY, "f4de70c4a3d50b089a5b0cda86402a521c0af0986c1cefbebf97577e1a7e3b55", 37, vec![Value::from("r1"), Value::from("c1"), Value::from("iam.manage")]),
            (PC_IAM_PUBLISHED_ROLE, SQL_IAM_PUBLISHED_ROLE, "aee8e70c4f14551dfe728a88768ec3ca7bbfdde9d8fe5ddb2d958955b48d5115", 250, vec![Value::from("c1"), Value::from("r1")]),
            (PC_DIRECTORY_MAPPING_PREVIEW, SQL_DIRECTORY_MAPPING_PREVIEW, "a89f04cef3a8becc61558f86fd0ee937ef4d872290c3ff7298c3acf059ed5f48", 158, vec![Value::from("conn1"), Value::from("c1")]),
            (PC_EXEC_ACTIVE_METRIC_DEFAULT_HOLDING, SQL_EXEC_ACTIVE_METRIC_DEFAULT_HOLDING, "ba382a2d1e18413d7dc215349eb69969b005a782a2110226f2cc63f4c998488b", 202, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_EXEC_ACTIVE_METRIC_DEFAULT_BRANCH, SQL_EXEC_ACTIVE_METRIC_DEFAULT_BRANCH, "402156d1b94c9bb32f35ce36e9d89c56a0006e4b7b45299de1e867d0dddcce51", 557, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from("b1"), Value::from("b1")]),
            (PC_EXEC_ACTIVE_METRIC_DEFAULT_DEPARTMENT, SQL_EXEC_ACTIVE_METRIC_DEFAULT_DEPARTMENT, "822de1ac2ec4d57a41f5a2caf8a88975f75de44a0e0f57531f8a20a7297452f7", 332, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::Null, Value::from("d1")]),
            (PC_EXEC_ACTIVE_METRIC_STATUS_HOLDING, SQL_EXEC_ACTIVE_METRIC_STATUS_HOLDING, "3a12f576a72cef2ffbeb3c2f3c584f5a5f32991ba6519ba15c3e8a09a526db17", 208, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_EXEC_ACTIVE_METRIC_STATUS_BRANCH, SQL_EXEC_ACTIVE_METRIC_STATUS_BRANCH, "b48abbd49c614cfffc0b59cff62265f57e5466c9c071843f5619801ea54c78c4", 563, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from("b1"), Value::from("b1")]),
            (PC_EXEC_ACTIVE_METRIC_STATUS_DEPARTMENT, SQL_EXEC_ACTIVE_METRIC_STATUS_DEPARTMENT, "cef30e3be0a250381a8672bc4a750942e0b1d355f9ec05ef6ac2ab691c105e06", 338, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::Null, Value::from("d1")]),
            (PC_EXEC_ACTIVE_METRIC_BRANCH_HOLDING, SQL_EXEC_ACTIVE_METRIC_BRANCH_HOLDING, "e6bdda737f78e0d444055a145c4a36c65d0be8c25350585f893ade0ff373aaaa", 991, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_EXEC_ACTIVE_METRIC_BRANCH_BRANCH, SQL_EXEC_ACTIVE_METRIC_BRANCH_BRANCH, "953771424709dcf3aad70e651114ceb35c8df17a45a833cc9687cae20119cd30", 1346, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from("b1"), Value::from("b1")]),
            (PC_EXEC_ACTIVE_METRIC_BRANCH_DEPARTMENT, SQL_EXEC_ACTIVE_METRIC_BRANCH_DEPARTMENT, "072136c46a47e07f779a7e545723e674cd3ce201ed2752f8673d4b34c5e1ea91", 1121, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::Null, Value::from("d1")]),
            (PC_EXEC_ACTIVE_METRIC_DEPARTMENT_HOLDING, SQL_EXEC_ACTIVE_METRIC_DEPARTMENT_HOLDING, "fe407773c47beae392e829c8bb76052cc9825fa54db704508c22151b9b7d0a91", 523, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64)]),
            (PC_EXEC_ACTIVE_METRIC_DEPARTMENT_BRANCH, SQL_EXEC_ACTIVE_METRIC_DEPARTMENT_BRANCH, "4aae3c4509a8165e6fb2866b2309f1033613b51e17eb57d518105720cb48bcfb", 878, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from("b1"), Value::from("b1")]),
            (PC_EXEC_ACTIVE_METRIC_DEPARTMENT_DEPARTMENT, SQL_EXEC_ACTIVE_METRIC_DEPARTMENT_DEPARTMENT, "120a87b4b2a0ad0a436f5861336ec5ba759b3e63c139c05da2ff949d1b92ed05", 653, vec![Value::from("c1"), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::from(1_700_000_000_000_i64), Value::Null, Value::from("d1")]),
            (PC_EXEC_PENDING_METRIC_DEFAULT_HOLDING, SQL_EXEC_PENDING_METRIC_DEFAULT_HOLDING, "4c5440893a544977e9df49a70ee9907a7b976336ba4a775e6bd4841b1121b102", 258, vec![Value::from("c1")]),
            (PC_EXEC_PENDING_METRIC_DEFAULT_BRANCH, SQL_EXEC_PENDING_METRIC_DEFAULT_BRANCH, "112c35db25728ada4bc52d6ce63a99fd53d471925751a55940ef0f8fa77791db", 613, vec![Value::from("c1"), Value::from("b1"), Value::from("b1")]),
            (PC_EXEC_PENDING_METRIC_DEFAULT_DEPARTMENT, SQL_EXEC_PENDING_METRIC_DEFAULT_DEPARTMENT, "8441532f057e7e6dad56bb7ed054cda84db6755240b94a384e7f27044c80a027", 388, vec![Value::from("c1"), Value::Null, Value::from("d1")]),
            (PC_EXEC_PENDING_METRIC_STATUS_HOLDING, SQL_EXEC_PENDING_METRIC_STATUS_HOLDING, "965b53eab974fb0c7c475a71b38e6a82e0cb151030ccfe940bec8950925a510c", 253, vec![Value::from("c1")]),
            (PC_EXEC_PENDING_METRIC_STATUS_BRANCH, SQL_EXEC_PENDING_METRIC_STATUS_BRANCH, "5b2cb21c9e1be21eac7b1e835cb9782e67022de2710c4c2059e595269f0f3839", 608, vec![Value::from("c1"), Value::from("b1"), Value::from("b1")]),
            (PC_EXEC_PENDING_METRIC_STATUS_DEPARTMENT, SQL_EXEC_PENDING_METRIC_STATUS_DEPARTMENT, "906d118e8b0b62f1924fc65034fac4bc9458eb189ef19a8378276201787578b3", 383, vec![Value::from("c1"), Value::Null, Value::from("d1")]),
            (PC_EXEC_PENDING_METRIC_BRANCH_HOLDING, SQL_EXEC_PENDING_METRIC_BRANCH_HOLDING, "933036de65ffb87812a93435e4d3fbd4485c23ea0573cb2dbc2cc19f2d25ea8c", 1036, vec![Value::from("c1")]),
            (PC_EXEC_PENDING_METRIC_BRANCH_BRANCH, SQL_EXEC_PENDING_METRIC_BRANCH_BRANCH, "b63e0b6e54eae93077cbd493aea5552b459be8b5d234a00f9b7c3c46409d149b", 1391, vec![Value::from("c1"), Value::from("b1"), Value::from("b1")]),
            (PC_EXEC_PENDING_METRIC_BRANCH_DEPARTMENT, SQL_EXEC_PENDING_METRIC_BRANCH_DEPARTMENT, "02f14370ce1d5d4dfad6a75e1eee2e53a59a5d15cedda92a1861d69505032718", 1166, vec![Value::from("c1"), Value::Null, Value::from("d1")]),
            (PC_EXEC_PENDING_METRIC_DEPARTMENT_HOLDING, SQL_EXEC_PENDING_METRIC_DEPARTMENT_HOLDING, "852a9674d53d75f1bc3fc1476371498d67b302b3a1b4b9bf0c03968dd381345c", 568, vec![Value::from("c1")]),
            (PC_EXEC_PENDING_METRIC_DEPARTMENT_BRANCH, SQL_EXEC_PENDING_METRIC_DEPARTMENT_BRANCH, "7784a56de5e346393866b5c9e93dd0670a70ea703b91337a4401ab40866cb8bd", 923, vec![Value::from("c1"), Value::from("b1"), Value::from("b1")]),
            (PC_EXEC_PENDING_METRIC_DEPARTMENT_DEPARTMENT, SQL_EXEC_PENDING_METRIC_DEPARTMENT_DEPARTMENT, "8bf5ddbdafbd1f4dbe48bdb22bc8b61937c29c30ebde0a4187c2df7fdb84a348", 698, vec![Value::from("c1"), Value::Null, Value::from("d1")]),
        ];
        for (kind, sql, sha, bytes, values) in &cases {
            let planned = plan(kind, values).unwrap();
            assert_eq!(planned.sql, *sql, "{kind}");
            assert_eq!(planned.values.len(), values.len(), "{kind}");
            assert_eq!(planned.sql.len(), *bytes, "{kind}");
            assert_eq!(sha256(planned.sql), *sha, "{kind}");
        }
        assert!(plan(PC_LOCK_SESSION_EXCLUSIVE, &[Value::from("extra")]).is_err());
        assert!(plan(PC_BETA_REVIEWED_INVITATION, &[Value::from("c1")]).is_err());
    }

    fn post(path: &str, host: &str, origin: Option<&str>, body: &str) -> String {
        let origin_value = origin.unwrap_or("https://acme.example.test");
        let origin = format!("Origin: {origin_value}\r\n");
        format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\n{origin}x-erpx-context-user: user-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    async fn http(addr: SocketAddr, raw: String) -> (u16, Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (status, serde_json::from_str(body).unwrap_or(Value::Null))
    }

    #[tokio::test]
    async fn http_router_returns_only_a_bounded_statement_reply() {
        let router = router_for_holdings(vec![target("acme.example.test")]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let body = json!({"kind": PC_CONTEXT_RECEIPT, "values": ["key-1"]}).to_string();
        let path = "/api/v1/holdings/acme/identity-access/control-read-plan";
        let (status, reply) = http(
            addr,
            post(path, "acme.example.test", Some("https://acme.example.test"), &body),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            reply["data"]["sql"].as_str(),
            Some(plan(PC_CONTEXT_RECEIPT, &[Value::from("key-1")]).unwrap().sql),
            "{reply}"
        );
        assert_eq!(reply["data"]["values"], json!(["key-1"]));
        assert_eq!(
            reply["data"]["planRef"],
            plan_ref(PC_CONTEXT_RECEIPT, &[Value::from("key-1")])
        );
        assert_eq!(reply["data"]["kind"], PC_CONTEXT_RECEIPT);

        let (status, reply) = http(
            addr,
            post(
                path,
                "acme.example.test",
                Some("https://other.example.test"),
                &body,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(reply["error"]["code"], "ORIGIN_FORBIDDEN");

        let (status, reply) = http(
            addr,
            post(path, "other.example.test", None, &body),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(reply["error"]["code"], "IDENTITY_CONTROL_READ_PLAN_INVALID");

        let bad = json!({"kind": "arbitrary_sql", "values": ["DROP TABLE x"]}).to_string();
        let (status, reply) = http(
            addr,
            post(path, "acme.example.test", None, &bad),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(reply["error"]["code"], "IDENTITY_CONTROL_READ_PLAN_INVALID");

        let no_origin = format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-user: user-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let (status, reply) = http(addr, no_origin).await;
        assert_eq!(status, 422);
        assert_eq!(reply["error"]["code"], "ORIGIN_FORBIDDEN");

        let no_actor = format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let (status, reply) = http(addr, no_actor).await;
        assert_eq!(status, 200, "{reply}");
        assert_eq!(
            reply["data"]["sql"].as_str(),
            Some(plan(PC_CONTEXT_RECEIPT, &[Value::from("key-1")]).unwrap().sql),
            "{reply}"
        );
        assert_eq!(reply["data"]["values"], json!(["key-1"]));
    }

    #[test]
    fn plan_ref_is_stable_and_value_bound() {
        let first = plan_ref(PC_CONTEXT_RECEIPT, &[Value::from("key-1")]);
        assert_eq!(first, plan_ref(PC_CONTEXT_RECEIPT, &[Value::from("key-1")]));
        assert_ne!(first, plan_ref(PC_CONTEXT_RECEIPT, &[Value::from("key-2")]));
        assert_ne!(first, plan_ref(PC_MFA_ENABLED, &[Value::from("key-1")]));
        assert_eq!(first.len(), 64);
    }

    struct ProbeExecutor {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
        outcome: Value,
        deny: bool,
        skip: bool,
    }

    impl ControlReadExecutePort for ProbeExecutor {
        fn execute_read<'a>(
            &'a self,
            request: ControlReadExecuteRequest<'a>,
        ) -> ControlReadExecuteFuture<'a> {
            let seen = self.seen.clone();
            let outcome = self.outcome.clone();
            let deny = self.deny;
            let skip = self.skip;
            Box::pin(async move {
                let proof = request
                    .headers
                    .get("x-test-proof")
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or_default()
                    .to_owned();
                seen.lock().unwrap().push(format!(
                    "{}|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.kind,
                    serde_json::to_string(request.values).unwrap(),
                    proof,
                    request.actor
                ));
                if deny {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PLAN_DENIED",
                        "Denied.",
                    ));
                }
                if skip {
                    return Ok(None);
                }
                Ok(Some(outcome))
            })
        }
    }

    fn post_proof(path: &str, host: &str, body: &str, proof: &str) -> String {
        let proof_header = if proof.is_empty() {
            String::new()
        } else {
            format!("x-test-proof: {proof}\r\n")
        };
        format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: https://acme.example.test\r\nx-erpx-context-user: user-1\r\n{proof_header}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    async fn executed_addr(executor: Arc<dyn ControlReadExecutePort>) -> SocketAddr {
        let router =
            router_for_holdings_with_executor(vec![target("acme.example.test")], Some(executor))
                .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    fn probe(outcome: Value, deny: bool, skip: bool) -> (Arc<ProbeExecutor>, Arc<std::sync::Mutex<Vec<String>>>) {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        (
            Arc::new(ProbeExecutor {
                seen: seen.clone(),
                outcome,
                deny,
                skip,
            }),
            seen,
        )
    }

    #[tokio::test]
    async fn executed_read_returns_rows_with_full_payload() {
        let (executor, seen) = probe(json!({"rows": [{"company_id": "c1"}]}), false, false);
        let addr = executed_addr(executor).await;
        let body = json!({"kind": PC_CONTEXT_RECEIPT, "values": ["key-1"]}).to_string();
        let path = "/api/v1/holdings/acme/identity-access/control-read-plan";
        let (status, reply) = http(
            addr,
            post_proof(path, "acme.example.test", &body, "proof-1"),
        )
        .await;
        assert_eq!(status, 200, "{reply}");
        assert_eq!(
            reply["data"]["sql"].as_str(),
            Some(plan(PC_CONTEXT_RECEIPT, &[Value::from("key-1")]).unwrap().sql),
            "{reply}"
        );
        assert_eq!(reply["data"]["values"], json!(["key-1"]));
        assert_eq!(reply["data"]["rows"][0]["company_id"], "c1");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["acme.example.test|acme|pc_context_receipt|[\"key-1\"]|proof-1|user-1"]
        );
    }

    #[tokio::test]
    async fn executed_guard_and_write_return_outcomes() {
        let (executor, seen) = probe(json!({"rows": [{"allowed": true}]}), false, false);
        let addr = executed_addr(executor).await;
        let path = "/api/v1/holdings/acme/identity-access/control-read-plan";
        let body = json!({"kind": PC_APPROVAL_DECISION_ROLE, "values": ["a1", "c1"]}).to_string();
        let (status, reply) = http(addr, post(path, "acme.example.test", None, &body)).await;
        assert_eq!(status, 200, "{reply}");
        assert_eq!(reply["data"]["rows"][0]["allowed"], true);
        assert_eq!(
            reply["data"]["sql"].as_str(),
            Some(
                plan(PC_APPROVAL_DECISION_ROLE, &[Value::from("a1"), Value::from("c1")])
                    .unwrap()
                    .sql
            ),
            "{reply}"
        );
        assert_eq!(reply["data"]["values"], json!(["a1", "c1"]));
        assert_eq!(seen.lock().unwrap().len(), 1);
        let (executor, seen) = probe(json!({"affected": 1}), false, false);
        let addr = executed_addr(executor).await;
        let body =
            json!({"kind": PC_ATTACHMENT_REVIEW_VERSION_STEP, "values": ["a1", 3]}).to_string();
        let (status, reply) = http(addr, post(path, "acme.example.test", None, &body)).await;
        assert_eq!(status, 200, "{reply}");
        assert_eq!(reply["data"]["affected"], 1);
        assert_eq!(
            reply["data"]["sql"].as_str(),
            Some(
                plan(
                    PC_ATTACHMENT_REVIEW_VERSION_STEP,
                    &[Value::from("a1"), Value::from(3)]
                )
                .unwrap()
                .sql
            ),
            "{reply}"
        );
        assert_eq!(reply["data"]["values"], json!(["a1", 3]));
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn caller_unit_outcome_keeps_plan_only_payload() {
        let (executor, seen) = probe(json!({"rows": [{"id": "x"}]}), false, true);
        let addr = executed_addr(executor).await;
        let path = "/api/v1/holdings/acme/identity-access/control-read-plan";
        let body = json!({"kind": PC_LOCK_IAM_PERMISSIONS_SHARE, "values": []}).to_string();
        let (status, reply) = http(addr, post(path, "acme.example.test", None, &body)).await;
        assert_eq!(status, 200, "{reply}");
        assert_eq!(
            reply["data"]["sql"].as_str(),
            Some(plan(PC_LOCK_IAM_PERMISSIONS_SHARE, &[]).unwrap().sql),
            "{reply}"
        );
        assert_eq!(reply["data"]["values"], json!([]));
        assert_eq!(
            reply["data"]["planRef"],
            plan_ref(PC_LOCK_IAM_PERMISSIONS_SHARE, &[])
        );
        assert!(reply["data"]["rows"].is_null());
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn executor_requires_actor() {
        let (executor, seen) = probe(json!({"rows": [{"id": "x"}]}), false, false);
        let addr = executed_addr(executor).await;
        let path = "/api/v1/holdings/acme/identity-access/control-read-plan";
        let body = json!({"kind": PC_CONTEXT_RECEIPT, "values": ["key-1"]}).to_string();
        let no_actor = format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let (status, reply) = http(addr, no_actor).await;
        assert_eq!(status, 422, "{reply}");
        assert_eq!(reply["error"]["code"], "SIGN_IN_REQUIRED");
        assert!(reply["data"].is_null());
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn authorization_and_invalid_kinds_never_execute() {
        let (executor, seen) = probe(json!({"rows": [{"id": "x"}]}), false, false);
        let addr = executed_addr(executor).await;
        let path = "/api/v1/holdings/acme/identity-access/control-read-plan";
        let body = json!({"kind": PC_CONTEXT_RECEIPT, "values": ["key-1"]}).to_string();
        let (status, _) = http(addr, post(path, "other.example.test", None, &body)).await;
        assert_eq!(status, 422);
        let (status, reply) = http(
            addr,
            post(
                path,
                "acme.example.test",
                Some("https://other.example.test"),
                &body,
            ),
        )
        .await;
        assert_eq!(status, 422, "{reply}");
        assert_eq!(reply["error"]["code"], "ORIGIN_FORBIDDEN");
        let bad = json!({"kind": "arbitrary_sql", "values": ["x"]}).to_string();
        let (status, _) = http(addr, post(path, "acme.example.test", None, &bad)).await;
        assert_eq!(status, 422);
        let wrong = json!({"kind": PC_CONTEXT_RECEIPT, "values": ["a", "b"]}).to_string();
        let (status, _) = http(addr, post(path, "acme.example.test", None, &wrong)).await;
        assert_eq!(status, 422);
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn executor_denial_and_invalid_rows_fail_closed() {
        let path = "/api/v1/holdings/acme/identity-access/control-read-plan";
        let body = json!({"kind": PC_CONTEXT_RECEIPT, "values": ["key-1"]}).to_string();
        let (executor, seen) = probe(json!({"rows": []}), true, false);
        let addr = executed_addr(executor).await;
        let (status, reply) = http(addr, post(path, "acme.example.test", None, &body)).await;
        assert_eq!(status, 422, "{reply}");
        assert_eq!(reply["error"]["code"], "PLAN_DENIED");
        assert!(reply["data"].is_null());
        assert_eq!(seen.lock().unwrap().len(), 1);
        let (executor, _) = probe(json!({"rows": [1, 2]}), false, false);
        let addr = executed_addr(executor).await;
        let (status, reply) = http(addr, post(path, "acme.example.test", None, &body)).await;
        assert_eq!(status, 422, "{reply}");
        assert_eq!(reply["error"]["code"], "IDENTITY_CONTROL_READ_EXECUTE_UNAVAILABLE");
        let oversized = Value::Array(vec![json!({"id": 1}); EXEC_MAX_ROWS + 1]);
        let (executor, _) = probe(json!({"rows": oversized}), false, false);
        let addr = executed_addr(executor).await;
        let (status, _) = http(addr, post(path, "acme.example.test", None, &body)).await;
        assert_eq!(status, 422);
        let (executor, _) = probe(json!({"affected": "x"}), false, false);
        let addr = executed_addr(executor).await;
        let (status, reply) = http(addr, post(path, "acme.example.test", None, &body)).await;
        assert_eq!(status, 422, "{reply}");
        assert_eq!(reply["error"]["code"], "IDENTITY_CONTROL_READ_EXECUTE_UNAVAILABLE");
    }

    #[tokio::test]
    async fn executor_cannot_overwrite_plan_payload() {
        let path = "/api/v1/holdings/acme/identity-access/control-read-plan";
        let body = json!({"kind": PC_CONTEXT_RECEIPT, "values": ["key-1"]}).to_string();
        for outcome in [
            json!({"sql": "SELECT 1"}),
            json!({"values": ["other"]}),
            json!({"rows": [{"id": 1}], "extra": true}),
        ] {
            let (executor, _) = probe(outcome.clone(), false, false);
            let addr = executed_addr(executor).await;
            let (status, reply) = http(addr, post(path, "acme.example.test", None, &body)).await;
            assert_eq!(status, 422, "{outcome} -> {reply}");
            assert_eq!(reply["error"]["code"], "IDENTITY_CONTROL_READ_EXECUTE_UNAVAILABLE");
            assert!(reply["data"].is_null());
        }
    }

    #[test]
    fn text_bounds_count_unicode_scalars() {
        assert!(plan(PC_CONTEXT_RECEIPT, &[json!("\u{00e9}".repeat(512))]).is_ok());
        assert!(plan(PC_CONTEXT_RECEIPT, &[json!("\u{1f600}".repeat(512))]).is_ok());
        assert!(plan(PC_CONTEXT_RECEIPT, &[json!("\u{00e9}".repeat(513))]).is_err());
        assert!(
            plan(
                PC_FINANCE_SETUP_INDEPENDENT,
                &[
                    json!("\u{00e9}".repeat(4_096)),
                    json!("{}"),
                    json!("company-1"),
                ],
            )
            .is_ok()
        );
        assert!(
            plan(
                PC_FINANCE_SETUP_INDEPENDENT,
                &[
                    json!("\u{00e9}".repeat(4_097)),
                    json!("{}"),
                    json!("company-1"),
                ],
            )
            .is_err()
        );
        let kind_ok = json!({"kind": "\u{00e9}".repeat(160), "values": []}).to_string();
        assert!(decode(kind_ok.as_bytes()).is_ok());
        let kind_bad = json!({"kind": "\u{00e9}".repeat(161), "values": []}).to_string();
        assert!(decode(kind_bad.as_bytes()).is_err());
        assert!(valid_slug(&"a".repeat(128)));
        assert!(!valid_slug(&"a".repeat(129)));
        assert!(!valid_slug(&"\u{00e9}".repeat(128)));
        assert!(valid_origin("https://acme.example.test:8443"));
        assert!(!valid_origin("https://acme.example.test:\u{00e9}1234"));
        assert!(!valid_origin("https://acme.example.test:123456"));
    }

    fn workforce_scope_values(authority: bool, hr: bool) -> Vec<Value> {
        let mut values = vec![
            Value::from("company-1"),
            Value::from("branch-1"),
            Value::from("department-1"),
            Value::from("assignment-1"),
            Value::from("user-1"),
            Value::from("staff"),
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
            Value::from("company-1"),
            Value::from("user-1"),
            Value::Null,
            Value::from("company-1"),
            Value::from("user-1"),
            Value::Null,
            Value::Null,
            Value::Null,
        ];
        if authority {
            values.extend([
                Value::from("session-1"),
                Value::from("company-1"),
                Value::from("user-1"),
                Value::from("assignment-1"),
                Value::from(3),
                Value::from(7),
            ]);
        }
        if hr {
            values.extend([
                Value::from("company-1"),
                Value::from("company-1"),
                Value::from(17),
                Value::from("user-1"),
            ]);
        }
        values
    }

    #[test]
    fn workforce_actor_scope_kinds_pin_the_shared_ts_builder_bytes() {
        for (kind, sql, sha, binds, bytes, authority, hr) in [
            (
                IA_WORKFORCE_ACTOR_SCOPE_BASE,
                SQL_WORKFORCE_ACTOR_SCOPE_BASE,
                "c04f56d9ccdfd65708f99f1e1de246208c7972b691e9767e956442b560c525d6",
                19,
                1170,
                false,
                false,
            ),
            (
                IA_WORKFORCE_ACTOR_SCOPE_AUTHORITY,
                SQL_WORKFORCE_ACTOR_SCOPE_AUTHORITY,
                "9cb46f1888330452c5faf4f3a33f423c172c84658ac40f67ac3e900294fa9c25",
                25,
                1416,
                true,
                false,
            ),
            (
                IA_WORKFORCE_ACTOR_SCOPE_HR,
                SQL_WORKFORCE_ACTOR_SCOPE_HR,
                "9154112477ccadd77d8b7fd5931258f810f36ebbcefdceef849a2c8c3ad2bc7b",
                23,
                2249,
                false,
                true,
            ),
            (
                IA_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR,
                SQL_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR,
                "e9a17b05d89153f6b6b76b0bd27e0cc27467cb56e04681d572a2e6ab877a5147",
                29,
                2495,
                true,
                true,
            ),
        ] {
            let values = workforce_scope_values(authority, hr);
            assert_eq!(values.len(), binds, "{kind}");
            let planned = plan(kind, &values).unwrap();
            assert_eq!(planned.sql, sql, "{kind}");
            assert_eq!(planned.sql.matches('?').count(), binds, "{kind}");
            assert_eq!(planned.sql.len(), bytes, "{kind}");
            assert_eq!(sha256(planned.sql), sha, "{kind}");
            assert!(planned.sql.starts_with("SELECT 1 FROM(SELECT ?::text company_id"), "{kind}");
            assert!(!planned.sql.contains("INSERT INTO"), "{kind}");
            assert!(!planned.sql.contains("FOR "), "{kind}");
        }
        assert!(plan(IA_WORKFORCE_ACTOR_SCOPE_BASE, &workforce_scope_values(false, false)[..18]).is_err());
        assert!(plan(IA_WORKFORCE_ACTOR_SCOPE_AUTHORITY, &workforce_scope_values(false, false)).is_err());
    }

    #[test]
    fn workforce_actor_scope_kinds_are_published_on_the_owner_surface() {
        use crate::public::control_read_plan as published;
        assert_eq!(
            published::IA_WORKFORCE_ACTOR_SCOPE_BASE,
            IA_WORKFORCE_ACTOR_SCOPE_BASE
        );
        assert_eq!(
            published::IA_WORKFORCE_ACTOR_SCOPE_AUTHORITY,
            IA_WORKFORCE_ACTOR_SCOPE_AUTHORITY
        );
        assert_eq!(published::IA_WORKFORCE_ACTOR_SCOPE_HR, IA_WORKFORCE_ACTOR_SCOPE_HR);
        assert_eq!(
            published::IA_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR,
            IA_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR
        );
        assert_eq!(
            published::SQL_WORKFORCE_ACTOR_SCOPE_BASE,
            SQL_WORKFORCE_ACTOR_SCOPE_BASE
        );
        assert_eq!(
            published::PC_ADMIN_WORKSPACE_ACTOR_SCOPE,
            PC_ADMIN_WORKSPACE_ACTOR_SCOPE
        );
        assert_eq!(
            published::PC_QUEUED_ACCOUNT_AUTHORITY,
            PC_QUEUED_ACCOUNT_AUTHORITY
        );
        let planned =
            published::plan(published::IA_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR, &workforce_scope_values(true, true))
                .unwrap();
        assert_eq!(planned.sql, published::SQL_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR);
        assert_eq!(planned.sql, SQL_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR);
    }

    #[test]
    fn actor_scope_wire_payloads_accept_the_full_bind_count() {
        let values = vec![Value::from("value"); 29];
        let body = json!({
            "kind": IA_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR,
            "values": values,
        })
        .to_string();
        let (kind, decoded) = decode(body.as_bytes()).unwrap();
        assert_eq!(kind, IA_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR);
        assert_eq!(decoded.len(), 29);
    }
}

#[cfg(test)]
mod employee_request_candidate_tests {
    use super::{list_employee_request_candidate_ids, validate_candidate_scope};
    use crate::people_fixture as fixture;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
    };
    use erpx_platform_shared_server::public::FailureKind;

    #[test]
    fn candidate_scope_bounds_fail_closed_before_any_read() {
        assert!(validate_candidate_scope("company", None, None, "user-1").is_ok());
        assert!(validate_candidate_scope(
            "company",
            Some("branch-1"),
            Some("dept-1"),
            "user-1"
        )
        .is_ok());
        for error in [
            validate_candidate_scope("", None, None, "user-1").unwrap_err(),
            validate_candidate_scope("company", Some(""), None, "user-1").unwrap_err(),
            validate_candidate_scope("company", None, Some("bad\0id"), "user-1").unwrap_err(),
            validate_candidate_scope("company", None, None, &"x".repeat(201)).unwrap_err(),
        ] {
            assert_eq!(error.kind, FailureKind::InvalidInput);
            assert_eq!(error.code, "INVALID_IDENTIFIER");
        }
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO service_teams(id,company_id,name,active,version,configuration_json,created_by,created_at,updated_at) VALUES \
             ('team-1','company','Team One',1,1,'{}','fixture',0,0);\
             INSERT INTO employee_requests(id,company_id,branch_id,department_id,kind,category,title,state,version,evidence_version,items_json,approval_json,needed_date,blocked_reason,requester_user_id,created_by,team_id,assignee_user_id,created_at,updated_at) VALUES \
             ('req-pool','company','branch-1','dept-1','service','it','Pool','draft',1,1,'[]','{\"pool\":[\"pool-user\"]}',NULL,NULL,'other-requester','creator-x',NULL,NULL,10,500),\
             ('req-requester','company','branch-1','dept-1','service','it','Mine','draft',1,1,'[]','{\"decision\":\"pending\"}',NULL,NULL,'requester-1','creator-x',NULL,NULL,20,400),\
             ('req-team','company','branch-1','dept-2','purchase','purchasing','Team','draft',1,1,'[]','{\"decision\":\"pending\"}',NULL,NULL,'other-requester','creator-x','team-1',NULL,30,300),\
             ('req-decided','company','branch-2','dept-1','purchase','purchasing','Decided','draft',1,1,'[]','{\"decidedBy\":\"decider-1\"}',NULL,NULL,'other-requester','creator-x',NULL,NULL,40,200),\
             ('req-stranger','company','branch-1','dept-1','service','it','Stranger','draft',1,1,'[]','{\"decision\":\"pending\"}',NULL,NULL,'other-requester','creator-x',NULL,NULL,50,100),\
             ('req-foreign','other-co','branch-1','dept-1','service','it','Foreign','draft',1,1,'[]','{\"decision\":\"pending\"}',NULL,NULL,'requester-1','creator-x',NULL,NULL,60,600);\
             INSERT INTO service_team_members(company_id,team_id,user_id,responsibility) VALUES \
             ('company','team-1','member-user','member')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    fn refs(ids: &[String]) -> Vec<&str> {
        ids.iter().map(String::as_str).collect()
    }

    #[tokio::test]
    async fn employee_request_candidates_scope_owner_and_user_predicates_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();

            // Per-user relationship predicates at holding scope.
            for (user, expected) in [
                ("requester-1", vec!["req-requester"]),
                ("pool-user", vec!["req-pool"]),
                ("member-user", vec!["req-team"]),
                ("decider-1", vec!["req-decided"]),
                ("nobody-1", vec![]),
            ] {
                let ids = list_employee_request_candidate_ids(
                    &mut connection,
                    "company",
                    None,
                    None,
                    false,
                    user,
                )
                .await
                .unwrap();
                assert_eq!(refs(&ids), expected, "{user}");
            }

            // The owner flag bypasses every per-user predicate; the
            // foreign-company row stays excluded and plan order holds.
            let ids = list_employee_request_candidate_ids(
                &mut connection,
                "company",
                None,
                None,
                true,
                "nobody-1",
            )
            .await
            .unwrap();
            assert_eq!(
                refs(&ids),
                ["req-pool", "req-requester", "req-team", "req-decided", "req-stranger"]
            );

            // Branch and department scope predicates narrow the owner read.
            let ids = list_employee_request_candidate_ids(
                &mut connection,
                "company",
                Some("branch-2"),
                None,
                true,
                "nobody-1",
            )
            .await
            .unwrap();
            assert_eq!(refs(&ids), ["req-decided"]);
            let ids = list_employee_request_candidate_ids(
                &mut connection,
                "company",
                None,
                Some("dept-2"),
                true,
                "nobody-1",
            )
            .await
            .unwrap();
            assert_eq!(refs(&ids), ["req-team"]);
            let ids = list_employee_request_candidate_ids(
                &mut connection,
                "company",
                Some("branch-9"),
                None,
                true,
                "nobody-1",
            )
            .await
            .unwrap();
            assert!(ids.is_empty());

            // Malformed scope ids surface the bounded-read validation.
            match list_employee_request_candidate_ids(
                &mut connection,
                "",
                None,
                None,
                false,
                "user-1",
            )
            .await
            .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::InvalidInput);
                    assert_eq!(error.code, "INVALID_IDENTIFIER");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
        })
        .await;
    }
}

#[cfg(test)]
mod queued_permission_authority_tests {
    use super::{
        queued_assignment_version, require_queued_permission_authority,
        require_queued_permission_authority_pre_version, validate_queued_permission_scope,
        QueuedPermissionAuthority, QueuedWorkAuthority,
    };
    use crate::adapters::queued_iam_authority::{QueuedIamAuthority, require_queued_iam_authority};
    use crate::domain::queued_iam_authority::CapturedIamAuthority;
    use crate::people_fixture as fixture;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
    };
    use erpx_platform_shared_server::public::FailureKind;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn now_ms() -> i64 {
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64
    }

    fn input<'a>(assignment_id: &'a str, user_id: &'a str, role: &'a str) -> QueuedPermissionAuthority<'a> {
        QueuedPermissionAuthority {
            assignment_id,
            user_id,
            role,
            permission: "inventory.read",
            queued_assignment_version: None,
            company_id: "company",
            branch_id: None,
            department_id: None,
            authority: None,
        }
    }

    #[test]
    fn queued_scope_bounds_fail_closed_before_any_read() {
        assert!(validate_queued_permission_scope(&input("a-1", "user-1", "queued-counter")).is_ok());
        let mut bad = input("", "user-1", "queued-counter");
        assert_eq!(validate_queued_permission_scope(&bad).unwrap_err().code, "INVALID_IDENTIFIER");
        bad = input("a-1", "user-1", "queued-counter");
        bad.company_id = "";
        assert_eq!(validate_queued_permission_scope(&bad).unwrap_err().code, "INVALID_IDENTIFIER");
        bad = input("a-1", "user-1", "queued-counter");
        let long_branch = "x".repeat(201);
        bad.branch_id = Some(&long_branch);
        assert_eq!(validate_queued_permission_scope(&bad).unwrap_err().code, "INVALID_IDENTIFIER");
        bad = input("a-1", "user-1", "queued-counter");
        bad.authority = Some(QueuedWorkAuthority { session_id: "", revision: 7, assignment_version: 3 });
        let error = validate_queued_permission_scope(&bad).unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "INVALID_IDENTIFIER");
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        let now = now_ms();
        sqlx::raw_sql(
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','queued-counter','Queued counter',false,1,'active'),\
             ('*','queued-reader','Queued reader',false,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','queued-counter',1,'[\"inventory.read\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0),\
             ('*','queued-reader',1,'[\"records.read\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-1','user-1','queued-counter','[]','company',NULL,0,9999999999999,NULL,3,'holding',NULL,NULL,'manual',NULL),\
             ('a-2','user-2','queued-counter','[]','company',NULL,0,9999999999999,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-3','user-1','queued-reader','[]','company',NULL,0,9999999999999,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-branch','user-1','queued-counter','[]','company','branch-1',0,9999999999999,NULL,1,'branch','branch-1',NULL,'manual',NULL)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        for (session_id, revision) in [("sess-ok", 7i64), ("sess-stale", 9i64)] {
            sqlx::query("INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES ($1,'user-1','company','a-1',3,$2,$3,$4)")
                .bind(session_id)
                .bind(revision)
                .bind(now + 3_600_000)
                .bind(now)
                .execute(pool.raw())
                .await
                .unwrap();
        }
        sqlx::query("INSERT INTO iam_revoked_sessions(session_id,company_id,user_id,revoked_at) VALUES ('sess-revoked','company','user-1',$1)")
            .bind(now)
            .execute(pool.raw())
            .await
            .unwrap();
    }

    fn changed(error: PgTransactionError<erpx_platform_shared_server::public::BusinessError>) -> (FailureKind, &'static str, &'static str) {
        match error {
            PgTransactionError::Business(error) => (error.kind, error.code, error.message),
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
        }
    }

    #[tokio::test]
    async fn queued_permission_authority_authorized_and_denials_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let now = now_ms();

            // Authorized: open queued version, then stamped-current.
            assert_eq!(
                require_queued_permission_authority(&mut connection, &input("a-1", "user-1", "queued-counter"), now)
                    .await
                    .unwrap(),
                3
            );
            let mut stamped = input("a-1", "user-1", "queued-counter");
            stamped.queued_assignment_version = Some(3);
            assert_eq!(
                require_queued_permission_authority(&mut connection, &stamped, now).await.unwrap(),
                3
            );

            // Stale queued assignment version refuses at the plan step.
            let mut stale = input("a-1", "user-1", "queued-counter");
            stale.queued_assignment_version = Some(2);
            assert_eq!(
                changed(require_queued_permission_authority(&mut connection, &stale, now).await.unwrap_err()),
                (FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED", "The original queued assignment or principal is no longer current.")
            );

            // Foreign assignment (another user's) and missing permission refuse identically.
            assert_eq!(
                changed(require_queued_permission_authority(&mut connection, &input("a-2", "user-1", "queued-counter"), now).await.unwrap_err()),
                (FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED", "The original queued assignment or principal is no longer current.")
            );
            assert_eq!(
                changed(require_queued_permission_authority(&mut connection, &input("a-3", "user-1", "queued-reader"), now).await.unwrap_err()),
                (FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED", "The original queued assignment or principal is no longer current.")
            );

            // Branch scope must match the assignment scope node.
            let mut foreign_branch = input("a-branch", "user-1", "queued-counter");
            foreign_branch.branch_id = Some("branch-2");
            assert_eq!(
                changed(require_queued_permission_authority(&mut connection, &foreign_branch, now).await.unwrap_err()),
                (FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED", "The original queued assignment or principal is no longer current.")
            );
            let mut own_branch = input("a-branch", "user-1", "queued-counter");
            own_branch.branch_id = Some("branch-1");
            assert_eq!(
                require_queued_permission_authority(&mut connection, &own_branch, now).await.unwrap(),
                1
            );

            // Revoked queued session refuses at the plan step.
            let mut revoked = input("a-1", "user-1", "queued-counter");
            revoked.authority = Some(QueuedWorkAuthority { session_id: "sess-revoked", revision: 7, assignment_version: 3 });
            assert_eq!(
                changed(require_queued_permission_authority(&mut connection, &revoked, now).await.unwrap_err()),
                (FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED", "The original queued assignment or principal is no longer current.")
            );

            // Matching captured Work context passes; a stale revision refuses
            // with the retained context message.
            let mut current = input("a-1", "user-1", "queued-counter");
            current.authority = Some(QueuedWorkAuthority { session_id: "sess-ok", revision: 7, assignment_version: 3 });
            assert_eq!(
                require_queued_permission_authority(&mut connection, &current, now).await.unwrap(),
                3
            );
            let mut stale_context = input("a-1", "user-1", "queued-counter");
            stale_context.authority = Some(QueuedWorkAuthority { session_id: "sess-stale", revision: 7, assignment_version: 3 });
            assert_eq!(
                changed(require_queued_permission_authority(&mut connection, &stale_context, now).await.unwrap_err()),
                (FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED", "The original queued Work context changed.")
            );
        })
        .await;
    }

    #[tokio::test]
    async fn queued_phases_precedence_context_then_iam_then_version_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let now = now_ms();

            // Triple fault (stale context + IAM mismatch + version
            // unreachable for the wrong role): the pre-version phase
            // refuses first, with the retained context message.
            let mut stale_context = input("a-1", "user-1", "queued-counter");
            stale_context.authority = Some(QueuedWorkAuthority { session_id: "sess-stale", revision: 7, assignment_version: 3 });
            assert_eq!(
                changed(require_queued_permission_authority_pre_version(&mut connection, &stale_context, now).await.unwrap_err()),
                (FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED", "The original queued Work context changed.")
            );

            // Context current: phase 1 passes, then steps 6–7 refuse
            // on the captured IAM mismatch — before any version read.
            let mut current = input("a-1", "user-1", "queued-counter");
            current.authority = Some(QueuedWorkAuthority { session_id: "sess-ok", revision: 7, assignment_version: 3 });
            require_queued_permission_authority_pre_version(&mut connection, &current, now).await.unwrap();
            let iam = QueuedIamAuthority {
                company_id: "company",
                user_id: "user-1",
                role: "queued-counter",
                session_id: Some("sess-ok"),
                captured: CapturedIamAuthority { identity_version: Some(99), ..Default::default() },
                permission: Some("inventory.read"),
                scope: Some("holding"),
            };
            assert_eq!(
                changed(require_queued_iam_authority(&mut connection, &iam, now).await.unwrap_err()),
                (FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED", "The original queued IAM authority changed.")
            );

            // Matching captured snapshot (no iam_members row ->
            // identity 0; role revision 1): steps 6–7 pass, then the
            // version stamp is last — wrong role refuses there, the
            // correct role returns the current version.
            let iam = QueuedIamAuthority {
                captured: CapturedIamAuthority {
                    identity_version: Some(0),
                    role_revision: Some(1),
                    hr_appointment_version: None,
                    emergency_until: Some(None),
                },
                ..iam
            };
            require_queued_iam_authority(&mut connection, &iam, now).await.unwrap();
            assert_eq!(
                changed(queued_assignment_version(&mut connection, "a-1", "company", "user-1", "queued-reader").await.unwrap_err()),
                (FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED", "The original queued assignment is unavailable.")
            );
            assert_eq!(
                queued_assignment_version(&mut connection, "a-1", "company", "user-1", "queued-counter").await.unwrap(),
                3
            );

            // Combined fn behavior is unchanged: stale context still
            // refuses with the context message (no phases interleaved).
            assert_eq!(
                changed(require_queued_permission_authority(&mut connection, &stale_context, now).await.unwrap_err()),
                (FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED", "The original queued Work context changed.")
            );
        })
        .await;
    }
}

#[cfg(test)]
mod queued_account_authority_tests {
    use super::{
        queued_assignment_version, require_queued_account_authority,
        require_queued_account_authority_pre_version, validate_queued_account_scope,
        QueuedAccountAuthority, QueuedWorkAuthority,
    };
    use crate::people_fixture as fixture;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
    };
    use erpx_platform_shared_server::public::FailureKind;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn now_ms() -> i64 {
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64
    }

    fn input<'a>() -> QueuedAccountAuthority<'a> {
        QueuedAccountAuthority {
            assignment_id: "a-1",
            user_id: "user-1",
            role: "queued-counter",
            company_id: "company",
            branch_id: None,
            department_id: None,
            authority: None,
            identity_version: None,
            role_revision: None,
            emergency_until: None,
            hr_appointment_version: None,
            queued_assignment_version: None,
        }
    }

    #[test]
    fn queued_account_scope_bounds_fail_closed_before_any_read() {
        assert!(validate_queued_account_scope(&input()).is_ok());
        let mut bad = input();
        bad.assignment_id = "";
        assert_eq!(validate_queued_account_scope(&bad).unwrap_err().code, "INVALID_IDENTIFIER");
        bad = input();
        bad.authority = Some(QueuedWorkAuthority { session_id: "", revision: 7, assignment_version: 3 });
        let error = validate_queued_account_scope(&bad).unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "INVALID_IDENTIFIER");
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        let now = now_ms();
        sqlx::raw_sql(
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','queued-counter','Queued counter',false,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','queued-counter',1,'[\"inventory.read\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-1','user-1','queued-counter','[]','company',NULL,0,9999999999999,NULL,3,'holding',NULL,NULL,'manual',NULL),\
             ('a-foreign','user-1','queued-counter','[]','other-co',NULL,0,9999999999999,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,preferred_name,email,phone,country_code,status,version,created_by,created_at,updated_at,merged_into_id,work_email,work_phone) VALUES \
             ('person-1','user-1','company','Worker One',NULL,NULL,NULL,'TH','active',1,'fixture',0,0,NULL,NULL,NULL);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,job_title,currency,version,created_by,created_at,updated_at,pay_group_id,level_id,position_id,self_service_top_level) VALUES \
             ('eng-1','person-1','company',NULL,NULL,'employee','salaried','active','2000-01-01',NULL,NULL,'Worker','THB',1,'fixture',0,0,NULL,NULL,NULL,false);\
             INSERT INTO authority_seats(company_id,kind,scope_id,version,position_id,person_id,effective_at) VALUES \
             ('company','hr','company',7,NULL,'person-1',0)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        for (session_id, revision) in [("sess-ok", 7i64), ("sess-stale", 9i64)] {
            sqlx::query("INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES ($1,'user-1','company','a-1',3,$2,$3,$4)")
                .bind(session_id)
                .bind(revision)
                .bind(now + 3_600_000)
                .bind(now)
                .execute(pool.raw())
                .await
                .unwrap();
        }
    }

    fn changed(error: PgTransactionError<erpx_platform_shared_server::public::BusinessError>) -> (FailureKind, &'static str, &'static str) {
        match error {
            PgTransactionError::Business(error) => (error.kind, error.code, error.message),
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
        }
    }

    const PRINCIPAL_DENIED: (FailureKind, &str, &str) = (
        FailureKind::Forbidden,
        "QUEUED_AUTHORITY_CHANGED",
        "The original queued assignment or principal is no longer current.",
    );

    #[tokio::test]
    async fn queued_account_authority_kinds_authorized_and_denials_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let now = now_ms();

            // ACCOUNT_AUTHORITY (no authority, no HR seat): authorized.
            assert_eq!(
                require_queued_account_authority(&mut connection, &input(), now).await.unwrap(),
                3
            );

            // Stale captured role revision refuses at the plan step.
            let mut stale_role = input();
            stale_role.role_revision = Some(99);
            assert_eq!(
                changed(require_queued_account_authority(&mut connection, &stale_role, now).await.unwrap_err()),
                PRINCIPAL_DENIED
            );

            // Foreign-company assignment refuses identically.
            let mut foreign = input();
            foreign.assignment_id = "a-foreign";
            assert_eq!(
                changed(require_queued_account_authority(&mut connection, &foreign, now).await.unwrap_err()),
                PRINCIPAL_DENIED
            );

            // Missing/changed principal: captured identity version with no
            // iam_members row refuses; once the member carries that version
            // the same capture passes.
            let mut principal = input();
            principal.identity_version = Some(5);
            assert_eq!(
                changed(require_queued_account_authority(&mut connection, &principal, now).await.unwrap_err()),
                PRINCIPAL_DENIED
            );
            sqlx::query("INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES ('company','user-1','local:user-1','person-1','active','local',5)")
                .execute(&mut *connection)
                .await
                .unwrap();
            assert_eq!(
                require_queued_account_authority(&mut connection, &principal, now).await.unwrap(),
                3
            );

            // Expired emergency elevation refuses.
            let mut emergency = input();
            emergency.emergency_until = Some(now - 1_000);
            assert_eq!(
                changed(require_queued_account_authority(&mut connection, &emergency, now).await.unwrap_err()),
                PRINCIPAL_DENIED
            );

            // ACCOUNT_HR: seeded HR seat authorizes its version only.
            let mut hr = input();
            hr.hr_appointment_version = Some(7);
            assert_eq!(
                require_queued_account_authority(&mut connection, &hr, now).await.unwrap(),
                3
            );
            let mut hr_stale = input();
            hr_stale.hr_appointment_version = Some(8);
            assert_eq!(
                changed(require_queued_account_authority(&mut connection, &hr_stale, now).await.unwrap_err()),
                PRINCIPAL_DENIED
            );

            // ACCOUNT_AUTHORITY_CONTEXT: matching captured context passes
            // (plan + shared context/grant steps); a stale revision refuses
            // inside the plan's own active-context EXISTS, i.e. at step 1
            // with the principal message (unlike the permission branch,
            // whose plan carries no context clause).
            let mut context = input();
            context.authority = Some(QueuedWorkAuthority { session_id: "sess-ok", revision: 7, assignment_version: 3 });
            assert_eq!(
                require_queued_account_authority(&mut connection, &context, now).await.unwrap(),
                3
            );
            let mut stale_context = input();
            stale_context.authority = Some(QueuedWorkAuthority { session_id: "sess-stale", revision: 7, assignment_version: 3 });
            assert_eq!(
                changed(require_queued_account_authority(&mut connection, &stale_context, now).await.unwrap_err()),
                PRINCIPAL_DENIED
            );

            // ACCOUNT_CONTEXT_HR: both entry facts together pass.
            let mut context_hr = input();
            context_hr.authority = Some(QueuedWorkAuthority { session_id: "sess-ok", revision: 7, assignment_version: 3 });
            context_hr.hr_appointment_version = Some(7);
            assert_eq!(
                require_queued_account_authority(&mut connection, &context_hr, now).await.unwrap(),
                3
            );
        })
        .await;
    }

    #[tokio::test]
    async fn queued_account_phases_pre_version_then_version_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let now = now_ms();

            // Phase 1 passes without any version read; the public
            // version fn is the last step and refuses for a foreign
            // company while returning the current version otherwise.
            require_queued_account_authority_pre_version(&mut connection, &input(), now).await.unwrap();
            assert_eq!(
                changed(queued_assignment_version(&mut connection, "a-1", "other-co", "user-1", "queued-counter").await.unwrap_err()),
                (FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED", "The original queued assignment is unavailable.")
            );
            assert_eq!(
                queued_assignment_version(&mut connection, "a-1", "company", "user-1", "queued-counter").await.unwrap(),
                3
            );

            // Stale captured context refuses inside phase 1 (plan
            // step, principal message) before the version stamp.
            let mut stale_context = input();
            stale_context.authority = Some(QueuedWorkAuthority { session_id: "sess-stale", revision: 7, assignment_version: 3 });
            assert_eq!(
                changed(require_queued_account_authority_pre_version(&mut connection, &stale_context, now).await.unwrap_err()),
                PRINCIPAL_DENIED
            );
        })
        .await;
    }
}
