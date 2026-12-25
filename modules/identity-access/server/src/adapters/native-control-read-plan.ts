import 'server-only';
import { createHash } from 'node:crypto';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import { nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { assertionPlan, planNativeWorkflowWrite } from '@erpx/workflow-server/public/command-assertions';

/**
 * Strict private transport for the identity_access Control read-plan port.
 *
 * The axum owner plans one registered statement; this bridge
 * never emits SQL, accepts no SQL from a caller and has no fallback. The
 * caller executes the returned statement on its own already-open Control unit,
 * so its lease and snapshot semantics are preserved. Missing configuration,
 * transport failure, wrong arity or an unexpected statement hash fails closed.
 */

type ControlReadPlan = Readonly<{
  sql: string;
  values: readonly (string | number | null)[];
}>;
type PlanReader = (
  kind: string,
  values: readonly (string | number | null)[],
) => Promise<ControlReadPlan>;
type Holding = Readonly<{ origin: string; host: string; holdingSlug: string }>;
type Config = Readonly<{ base: string; timeoutMs: number; holding: Holding }>;

const ENV = 'ERPX_NATIVE_IDENTITY_CONTROL_READ_CONFIG';
const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
type Bind = 'text' | 'int' | 'positive-int' | 'text-or-null' | 'int-or-null' | 'json';
const BINDS: Readonly<Record<string, readonly Bind[]>> = {
  ['pc_connection_route']: ['text'],
  ['pc_mfa_enabled']: ['text'],
  ['pc_invitation_waiting']: ['text'],
  ['pc_deliverable_invitation']: ['text'],
  ['pc_fresh_mfa']: ['text', 'text', 'positive-int', 'text'],
  ['pc_pref_binding_probe']: ['text'],
  ['pc_pref_session_share']: ['text'],
  ['pc_pref_session_image']: ['text'],
  ['pc_pref_binding_share']: ['text'],
  ['pc_pref_parent_binding_share']: ['text'],
  ['pc_workflow_active_context']: ['text', 'text'],
  ['pc_queued_assignment_version']: ['text', 'text', 'text', 'text'],
  ['pc_diagnosis_platform_assignments']: ['text'],
  ['pc_diagnosis_member_probe']: ['text'],
  ['pc_diagnosis_assignments']: ['text'],
  ['pc_worker_startup_members']: ['text', 'text'],
  ['pc_worker_startup_linkage']: ['text', 'text'],
  ['pc_worker_startup_retained']: ['text', 'text'],
  ['pc_worker_startup_evidence']: ['text', 'text'],
  ['pc_assignment_workflow_approver']: [
    'text', 'text', 'text', 'int', 'int', 'text-or-null', 'text-or-null',
  ],
  ['pc_assignment_lifecycle_clearance']: [
    'text', 'text', 'text-or-null', 'text-or-null', 'text',
  ],
  ['pc_payroll_mapping_review']: ['text', 'text', 'int', 'text'],
  ['pc_payroll_run_review']: ['text', 'text', 'int', 'text'],
  ['pc_payroll_batch_review']: ['text', 'text', 'int', 'text'],
  ['pc_um_group_technology']: ['text', 'text', 'text'],
  ['pc_um_group_lifecycle']: ['text', 'text'],
  ['pc_protected_person_owner']: ['text', 'text', 'text'],
  ['pc_protected_person_guard']: ['text', 'text', 'text', 'text', 'text', 'text'],
  ['pc_pos_assignment_lock']: ['text', 'text', 'text', 'text', 'int', 'int', 'text-or-null'],
  ['pc_pms_hospitality_roles']: ['text', 'int', 'int', 'text'],
  ['pc_migration_batch_lock']: ['text', 'text'],
  ['pc_fresh_reviewed_connection']: ['text', 'text', 'int'],
  ['pc_recovery_administrators']: ['text', 'int'],
  ['pc_platform_identity_probe']: ['text'],
  ['pc_lifecycle_preview_assignments']: ['text', 'text', 'text'],
  ['pc_lifecycle_work_reviews']: ['text'],
  ['pc_lifecycle_role_revision']: ['text', 'text'],
  ['pc_lifecycle_connection_probe']: ['text', 'text', 'text'],
  ['pc_technology_connection_inventory']: ['text', 'text'],
  ['pc_technology_directory_members']: ['text', 'text', 'text'],
  ['pc_technology_operator_authority']: ['text', 'text', 'text', 'int'],
  ['pc_commercial_session_binding']: ['text'],
  ['pc_commercial_provider_selection']: ['text'],
  ['pc_independent_review_lock']: ['text', 'text'],
  ['pc_role_policy_lock']: ['text', 'text'],
  ['pc_assignment_active_probe']: ['text', 'int'],
  ['pc_directory_state_lock']: ['text'],
  ['pc_directory_state']: ['text'],
  ['pc_migration_unlinked_identity']: ['text', 'text', 'text'],
  ['pc_technology_parent_expiry']: ['text'],
  ['pc_technology_membership_sources']: ['text'],
  ['pc_technology_directory_children']: ['text'],
  ['pc_commercial_current_authority']: ['text', 'text', 'text', 'int'],
  ['pc_transaction_directory_identity']: ['text', 'text', 'text'],
  ['pc_transaction_receipt']: ['text'],
  ['pc_transaction_receipt_record']: ['text', 'text', 'text', 'text', 'text', 'int'],
  ['pc_iam_migrations_page']: ['text'],
  ['pc_iam_recent_audit']: ['text'],
  ['pc_lifecycle_gpo_accounts']: ['text'],
  ['pc_directory_preview_connection']: ['text', 'text'],
  ['pc_directory_preview_lifecycle']: ['text', 'text', 'int'],
  ['pc_directory_preview_verified_account']: ['text', 'text', 'text', 'text'],
  ['pc_directory_preview_related_connections']: ['text'],
  ['pc_directory_preview_protected_account']: ['text', 'text', 'int', 'text'],
  ['pc_directory_preview_companies']: [],
  ['pc_same_person_query']: ['text', 'text', 'text'],
  ['pc_member_for_share']: ['text', 'text'],
  ['pc_assignment_active_query']: ['text', 'int'],
  ['pc_role_allows_allowed']: ['text', 'text', 'text'],
  ['pc_role_allows_ok']: ['text', 'text', 'text'],
  ['pc_emergency_member_pair']: ['text', 'text'],
  ['pc_role_lock']: ['text', 'text'],
  ['pc_user_id_attribute']: ['text'],
  ['pc_revoked_session_query']: ['text', 'text', 'text'],
  ['pc_work_context_lock']: ['text', 'text'],
  ['pc_active_iam_role_revision']: ['text', 'text', 'int'],
  ['pc_technology_advisory_lock']: [],
  ['pc_connection_lookup']: ['text', 'text'],
  ['pc_lifecycle_group_probe']: ['text', 'text'],
  ['pc_lifecycle_review_case_probe']: ['text', 'text'],
  ['pc_lifecycle_worker_authority']: ['text', 'int'],
  ['pc_retirement_clearance_owner']: ['text', 'text', 'int', 'text-or-null', 'text-or-null', 'text'],
  ['pc_migration_mfa_probe']: ['text'],
  ['pc_protected_migration_identity']: ['text', 'text'],
  ['pc_migration_identity_lock']: ['text', 'text', 'text'],
  ['pc_mfa_enabled_probe']: ['text'],
  ['pc_session_exists']: ['text', 'text'],
  ['pc_policy_grant_review_probe']: ['text', 'text'],
  ['pc_pending_invitation_probe']: ['text', 'text', 'int'],
  ['pc_session_ids_by_user']: ['text'],
  ['pc_suspended_member_probe']: ['text', 'text', 'int'],
  ['pc_member_lock']: ['text', 'text'],
  ['pc_grant_parent_grantable']: ['text', 'text'],
  ['pc_grant_target_member']: ['text', 'text'],
  ['pc_published_role_grant']: ['text', 'text'],
  ['pc_grant_module_permissions']: ['text', 'text'],
  ['pc_lifecycle_directory_guard']: ['text-or-null', 'text', 'text'],
  ['pc_begin_serializable']: [],
  ['pc_begin_repeatable_read_only']: [],
  ['pc_commit']: [],
  ['pc_rollback']: [],
  ['pc_assignment_lock_company']: ['text', 'text'],
  ['pc_assignment_lock_platform']: ['text'],
  ['pc_recovery_admin_company']: ['text', 'text', 'text', 'int'],
  ['pc_recovery_admin_platform']: ['text', 'text', 'text', 'int'],
  ['pc_admin_lock_company']: ['text', 'text', 'int', 'text'],
  ['pc_admin_lock_platform']: ['text', 'text', 'int'],
  ['pc_revoke_assignment_company']: ['int', 'text'],
  ['pc_revoke_assignment_platform']: ['int', 'text'],
  ['pc_proposer_authority_company']: ['text', 'text', 'text', 'int'],
  ['pc_proposer_authority_platform']: ['text', 'text', 'text', 'int'],
  ['pc_reviewer_affected_company']: ['text', 'int', 'text', 'text'],
  ['pc_reviewer_affected_platform']: ['text', 'int', 'text', 'text'],
  ['pc_invalidate_role_company']: ['text', 'text'],
  ['pc_invalidate_role_platform']: ['text'],
  ['pc_transaction_assignment_company']: ['text', 'text', 'text'],
  ['pc_transaction_assignment_platform']: ['text', 'text'],
  ['pc_recovery_authority_company']: ['text', 'text', 'int'],
  ['pc_recovery_authority_platform']: ['text', 'text', 'int'],
  ['pc_recovery_owner_company']: ['text', 'text', 'int', 'text'],
  ['pc_recovery_owner_platform']: ['text', 'text', 'int'],
  ['pc_grant_parent_lock_company']: ['text'],
  ['pc_grant_parent_lock_platform']: ['text'],
  ['pc_grant_reviewer_expiry_company']: ['text'],
  ['pc_grant_reviewer_expiry_platform']: ['text'],
  ['pc_api_user_assignment_company']: ['text', 'text'],
  ['pc_api_user_assignment_platform']: ['text'],
  ['pc_api_user_grant_locks_company']: ['text', 'text'],
  ['pc_api_user_grant_locks_platform']: ['text'],
  ['pc_directory_revoke_company']: ['int', 'text'],
  ['pc_directory_revoke_platform']: ['int', 'text'],
  ['pc_iam_audit_feed']: ['text', 'text', 'text', 'text', 'int-or-null', 'int-or-null', 'int-or-null', 'text-or-null'],
  ['pc_review_campaign_page']: ['text'],
  ['pc_directory_identity_links']: ['text', 'json'],
  ['pc_directory_affected_positions']: ['json', 'json'],
  ['pc_directory_company_names']: ['json'],
  ['pc_directory_affected_people']: ['json', 'json'],
  ['pc_directory_membership_claims']: ['text', 'text', 'json'],
  ['pc_user_id_name_email_json']: ['json'],
  ['pc_user_id_name_json']: ['json'],
  ['pc_principal_display_ids']: ['json'],
  ['pc_user_id_name_email_names']: ['json'],
  ['pc_active_recipients_json']: ['text', 'json', 'int', 'int'],
  ['pc_exec_active_context_assignments_json']: ['text', 'int', 'json'],
  ['pc_campaign_items_json']: ['text', 'json'],
  ['pc_commercial_seat_accounts_json']: ['json'],
  ['pc_iam_roles_json']: ['text', 'json'],
  ['pc_beta_reviewed_role_guard']: ['text', 'text', 'int'],
  ['pc_session_local_share']: ['text', 'text'],
  ['pc_platform_assignment_share']: ['text', 'text', 'text', 'int', 'int'],
  ['pc_workflow_active_context_lock']: ['text', 'text'],
  ['pc_assignment_share']: ['text'],
  ['pc_workflow_active_grant']: ['text', 'text', 'text', 'text', 'text', 'text', 'int', 'int', 'int', 'int'],
  ['pc_payroll_cancellation_lock']: ['text'],
  ['pc_private_start_session_email']: ['text'],
  ['pc_private_file_denial_image']: ['text', 'text', 'text', 'text', 'text-or-null'],
  ['pc_device_active_session']: ['text'],
  ['pc_iam_auth_directory_identity']: ['text', 'text', 'int'],
  ['pc_begin_read_committed']: [],
  ['pc_set_lock_timeout']: [],
  ['pc_lock_session_exclusive']: [],
  ['pc_savepoint_provider_context']: [],
  ['pc_release_savepoint_provider_context']: [],
  ['pc_rollback_to_savepoint_provider_context']: [],
  ['pc_lock_sso_bindings_share']: [],
  ['pc_platform_context_assignments']: ['text', 'int', 'int'],
  ['pc_inspector_member_person']: ['text', 'text'],
  ['pc_inspector_member_aliases']: ['text', 'text'],
  ['pc_beta_accepted_assignment']: ['text', 'text', 'int'],
  ['pc_beta_reviewed_invitation']: ['text', 'text'],
  ['pc_beta_inviter_guard']: ['text', 'text', 'int', 'int'],
  ['pc_beta_reviewed_parent_guard']: ['text', 'int', 'text', 'text', 'int'],
  ['pc_same_person_probe']: ['text', 'text', 'text'],
  ['pc_assignment_version_by_company_user']: ['text', 'text', 'text'],
  ['pc_user_extended_name_email']: ['text'],
  ['pc_role_allows_query']: ['text', 'text', 'text'],
  ['pc_iam_published_role']: ['text', 'text'],
  ['pc_directory_mapping_preview']: ['text', 'text'],
  ['identity_access_workforce_actor_scope_base']: [
    'text', 'text-or-null', 'text-or-null', 'text', 'text', 'text',
    'int-or-null', 'int-or-null', 'int-or-null', 'int-or-null', 'text-or-null',
    'text', 'text', 'int-or-null', 'text', 'text', 'int-or-null', 'int-or-null', 'int-or-null',
  ],
  ['identity_access_workforce_actor_scope_authority']: [
    'text', 'text-or-null', 'text-or-null', 'text', 'text', 'text',
    'int-or-null', 'int-or-null', 'int-or-null', 'int-or-null', 'text-or-null',
    'text', 'text', 'int-or-null', 'text', 'text', 'int-or-null', 'int-or-null', 'int-or-null',
    'text', 'text', 'text', 'text', 'int', 'int',
  ],
  ['identity_access_workforce_actor_scope_hr']: [
    'text', 'text-or-null', 'text-or-null', 'text', 'text', 'text',
    'int-or-null', 'int-or-null', 'int-or-null', 'int-or-null', 'text-or-null',
    'text', 'text', 'int-or-null', 'text', 'text', 'int-or-null', 'int-or-null', 'int-or-null',
    'text', 'text', 'int', 'text',
  ],
  ['identity_access_workforce_actor_scope_authority_hr']: [
    'text', 'text-or-null', 'text-or-null', 'text', 'text', 'text',
    'int-or-null', 'int-or-null', 'int-or-null', 'int-or-null', 'text-or-null',
    'text', 'text', 'int-or-null', 'text', 'text', 'int-or-null', 'int-or-null', 'int-or-null',
    'text', 'text', 'text', 'text', 'int', 'int',
    'text', 'text', 'int', 'text',
  ],
  ['pc_executive_connection_selected_grant']: ['text', 'text', 'text'],
  ['pc_platform_self_assignments']: ['int', 'text'],
  ['pc_finance_setup_candidates']: ['text', 'int', 'int', 'int', 'int'],
  ['pc_finance_setup_independent']: ['json', 'json', 'text'],
  ['pc_people_access_identities']: ['text'],
  ['pc_people_access_hierarchies']: ['text'],
  ['pc_lock_iam_permissions_share']: [],
  ['pc_access_diagnosis_node']: ['text', 'text', 'text-or-null', 'text', 'text'],
  ['pc_access_diagnosis_parent']: ['text', 'text'],
  ['pc_profile_account_user']: ['text'],
  ['pc_directory_user_name_email']: ['text'],
  ['pc_project_current_authority']: ['text', 'text', 'text', 'text', 'int', 'int'],
  ['pc_project_current_work_authority']: ['text', 'text', 'text', 'text', 'int', 'int'],
  ['pc_legal_evidence_same_person']: ['text', 'text', 'text'],
  ['pc_records_assignment_exists']: ['text', 'int', 'int'],
  ['pc_agent_assignment_probe']: ['text', 'text', 'text', 'text', 'int-or-null', 'int-or-null', 'int', 'int'],
  ['pc_payroll_active_grant']: ['text', 'text', 'text', 'text', 'int', 'int', 'text', 'text-or-null', 'text-or-null'],
  ['pc_inbox_audience_recipients']: ['text', 'int', 'int', 'text', 'text', 'text', 'text', 'text', 'text', 'text'],
  ['pc_inbox_active_fanout']: ['text', 'text', 'int', 'int'],
  ['pc_collab_text_mention_accounts']: ['text', 'int', 'int'],
  ['pc_member_directory_member_ids']: ['text', 'int', 'int', 'int', 'text-or-null', 'text-or-null'],
  ['pc_capture_job_assignment_version']: ['text', 'text', 'text', 'int'],
  ['pc_pos_holding_assignment_role']: ['text-or-null', 'text-or-null', 'text-or-null', 'int', 'int'],
  ['pc_principal_search_people']: ['text'],
  ['pc_retirement_directory_evidence']: ['text', 'text', 'text'],
  ['pc_retirement_clearance_owners']: ['text', 'int'],
  ['pc_pms_source_recipients']: ['text', 'text', 'int', 'int', 'int', 'int', 'text-or-null', 'text-or-null'],
  ['pc_legal_people_source']: ['text', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'text', 'text', 'text-or-null', 'text', 'text-or-null'],
  ['pc_lock_migration_person']: ['text', 'text', 'text'],
  ['pc_attachment_workspace_lock']: ['text', 'text'],
  ['pc_attachment_assignment_share']: ['text', 'int', 'text', 'text', 'text', 'text-or-null', 'text-or-null'],
  ['pc_executive_active_grant']: ['text', 'text', 'text', 'text', 'int', 'text', 'text-or-null', 'int', 'int', 'int', 'int'],
  ['pc_finance_due_assignment']: ['text', 'text', 'text', 'text', 'int', 'int'],
  ['pc_push_session_guard']: ['text', 'text', 'text', 'int', 'int', 'int'],
  ['pc_push_session_exists']: ['text', 'text', 'text'],
  ['pc_finance_delegated_assignment']: ['text', 'text', 'text', 'text', 'int', 'int'],
  ['pc_finance_attachment_review_version']: ['text', 'text'],
  ['pc_finance_attachment_migration_version']: ['text', 'text'],
  ['pc_operations_workspace_candidates']: ['text', 'int', 'int'],
  ['pc_payroll_advance_alert_target']: ['text', 'text', 'text', 'text', 'int'],
  ['pc_payroll_correction_alert_target']: ['text', 'text', 'text', 'int'],
  ['pc_executive_current_authority']: ['text', 'text', 'text', 'text', 'text-or-null', 'text-or-null', 'int', 'int', 'int-or-null', 'int-or-null', 'int', 'int', 'int-or-null', 'int-or-null', 'int-or-null', 'int-or-null', 'int-or-null', 'int-or-null', 'int', 'text-or-null', 'text-or-null', 'text-or-null', 'int-or-null', 'int'],
  ['pc_sso_central_binding']: ['text'],
  ['pc_sso_parent_session']: ['text'],
  ['pc_attachment_review_image']: ['text', 'text'],
  ['pc_attachment_migration_image']: ['text', 'text'],
  ['pc_staff_company_authority']: ['text', 'text', 'text', 'int', 'int'],
  ['pc_staff_person_assignment_guard']: ['text', 'text', 'text', 'text', 'int', 'int'],
  ['pc_staff_company_authority_guard']: ['text', 'text', 'text', 'int', 'int'],
  ['pc_iam_current_authority_guard']: ['text-or-null', 'text', 'text', 'int-or-null', 'text', 'int-or-null', 'text', 'text', 'text', 'int-or-null', 'int-or-null', 'int-or-null', 'int-or-null', 'int-or-null', 'text', 'text', 'int-or-null', 'text', 'text', 'int-or-null', 'int-or-null'],
  ['pc_hr_appointment_guard']: ['text', 'text', 'int', 'text'],
  ['pc_operations_exceptions_guard']: ['text', 'text', 'text', 'text-or-null', 'text-or-null'],
  ['pc_operations_review_authority_guard']: ['text', 'text', 'text'],
  ['pc_active_decision_role_guard']: ['text', 'text'],
  ['pc_lock_queued_authority_share']: [],
  ['pc_staff_request_route']: ['text', 'text', 'int', 'int', 'int', 'text-or-null', 'text-or-null'],
  ['pc_worker_startup_job_authority']: ['text', 'text', 'text', 'text', 'int-or-null', 'text-or-null'],
  ['pc_employee_request_act_on']: ['text'],
  ['pc_my_access_assignments']: ['int', 'text'],
  ['pc_directory_person_assignments']: ['text', 'text'],
  ['pc_exec_recipient_preview_assignments']: ['text', 'text', 'int', 'int', 'int', 'int'],
  ['pc_exec_recipient_active_contexts']: ['text', 'text', 'int'],
  ['pc_exec_recipient_context']: ['text', 'text', 'text', 'int'],
  ['pc_manage_erpx_grants']: ['text', 'int', 'int', 'int', 'int'],
  ['pc_iam_service_nodes']: ['text', 'int', 'text-or-null', 'text-or-null'],
  ['pc_iam_mappings_all']: ['text'],
  ['pc_iam_mappings_scoped']: ['text', 'text-or-null', 'text-or-null', 'text'],
  ['pc_iam_reviews_scoped']: ['text', 'int', 'text', 'int', 'text-or-null', 'text', 'text-or-null'],
  ['pc_iam_reviews_platform']: ['text', 'int', 'text', 'int', 'text-or-null', 'text', 'text-or-null'],
  ['pc_workflow_role_pools']: ['text', 'int', 'int', 'text', 'int', 'int', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null'],
  ['pc_workflow_role_users']: ['text', 'int', 'int', 'text', 'text-or-null', 'text-or-null', 'int', 'int', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null'],
  ['pc_employee_request_list']: ['text', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'int', 'text', 'text', 'text', 'text', 'text', 'text'],
  ['pc_iam_authority_platform']: ['text', 'text', 'text', 'text-or-null', 'int'],
  ['pc_iam_authority_company']: ['text', 'text', 'text', 'text-or-null', 'int'],
  ['pc_iam_assignments_platform']: ['text', 'text-or-null', 'text-or-null'],
  ['pc_iam_assignments_company']: ['text', 'text', 'text-or-null', 'text-or-null'],
  ['pc_iam_assignments_scoped']: ['text', 'text', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'text'],
  ['pc_staff_active_person']: ['text', 'int', 'int', 'text'],
  ['pc_account_authority_snapshot']: ['text', 'text', 'int', 'text-or-null', 'int'],
  ['pc_exec_active_holding']: ['text', 'int', 'int', 'int', 'text'],
  ['pc_exec_active_branch']: ['text', 'int', 'int', 'int', 'text-or-null', 'text-or-null', 'text'],
  ['pc_exec_active_department']: ['text', 'int', 'int', 'int', 'text-or-null', 'text-or-null', 'text'],
  ['pc_exec_pending_holding']: ['text', 'text'],
  ['pc_exec_pending_branch']: ['text', 'text-or-null', 'text-or-null', 'text'],
  ['pc_exec_pending_department']: ['text', 'text-or-null', 'text-or-null', 'text'],
  ['pc_payroll_cancellation_grant']: ['text', 'text', 'text', 'text'],
  ['pc_payroll_recovery_grant']: ['text', 'text', 'text', 'text', 'text'],
  ['pc_payroll_recovery_grant_guard']: ['text', 'text', 'text', 'text', 'text'],
  ['pc_payroll_cancellation_grant_guard']: ['text', 'text', 'text', 'text'],
  ['pc_exec_report_target_guard']: ['text', 'text', 'text', 'text', 'int', 'text', 'text-or-null', 'int', 'int', 'int', 'int', 'int', 'int', 'text'],
  ['pc_workflow_context_guard']: ['text', 'text', 'text', 'text', 'int', 'int'],
  ['pc_workflow_assignment_version_guard']: ['text', 'int', 'text', 'text', 'text', 'text-or-null', 'text-or-null'],
  ['pc_workflow_assignment_guard']: ['text', 'text', 'text', 'text', 'text-or-null', 'text-or-null'],
  ['pc_calendar_active_recipients']: ['text', 'text', 'int', 'int'],
  ['pc_system_evidence_lock_iam_review']: ['text', 'text'],
  ['pc_system_evidence_lock_iam_migration']: ['text', 'text'],
  ['pc_system_evidence_lock_people_provision_operation']: ['text', 'text'],
  ['pc_system_evidence_update_iam_review']: ['text', 'text'],
  ['pc_system_evidence_update_iam_migration']: ['text', 'text'],
  ['pc_system_evidence_update_people_provision_operation']: ['text', 'text', 'int'],
  ['pc_exec_active_evidence_search']: ['text', 'int', 'int', 'int', 'int', 'int', 'text-or-null', 'text-or-null', 'int', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'int'],
  ['pc_exec_pending_evidence_search']: ['text', 'int', 'int', 'text-or-null', 'text-or-null', 'int', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'int-or-null', 'int-or-null', 'int-or-null', 'text-or-null', 'int'],
  ['pc_branch_covers_review']: ['text', 'text', 'text'],
  ['pc_um_attachment_companies']: [],
  ['pc_worker_startup_subject_options']: ['text', 'text', 'text'],
  ['pc_finance_attachment_review_guard']: ['text', 'text', 'int'],
  ['pc_finance_attachment_migration_guard']: ['text', 'text', 'int'],
  ['pc_people_directory_member_link_guard']: ['text', 'text', 'int', 'int', 'text', 'text', 'text'],
  ['pc_grant_scope_node']: ['text', 'text', 'text'],
  ['pc_admin_workspace_actor_scope']: ['text','text-or-null','text-or-null','text','text','text','int-or-null','int-or-null','int-or-null','int-or-null','text-or-null','text','text','int-or-null','text','text','int-or-null','int-or-null','int-or-null','text','text','int'],
  ['pc_admin_workspace_actor_scope_hr']: ['text','text-or-null','text-or-null','text','text','text','int-or-null','int-or-null','int-or-null','int-or-null','text-or-null','text','text','int-or-null','text','text','int-or-null','int-or-null','int-or-null','text','text','int','text','text','text','int'],
  ['pc_beta_access_policy']: ['text'],
  ['pc_beta_team_invitation_active']: ['text', 'text', 'int'],
  ['pc_known_directory_group']: ['text', 'text', 'text'],
  ['pc_queued_permission_authority']: ['text', 'text', 'text', 'text', 'text', 'text-or-null', 'int-or-null', 'text', 'int-or-null', 'text', 'text-or-null', 'text-or-null'],
  ['pc_queued_account_authority']: ['text', 'text', 'text', 'int-or-null', 'int-or-null', 'int-or-null', 'int-or-null', 'text-or-null', 'text', 'text', 'int-or-null', 'text', 'text', 'int-or-null', 'int-or-null', 'int-or-null', 'text', 'text-or-null', 'int-or-null', 'text', 'int-or-null', 'text', 'text-or-null', 'text-or-null'],
  ['pc_queued_account_authority_context']: ['text', 'text', 'text', 'int-or-null', 'int-or-null', 'int-or-null', 'int-or-null', 'text-or-null', 'text', 'text', 'int-or-null', 'text', 'text', 'int-or-null', 'int-or-null', 'int-or-null', 'text', 'text', 'text', 'text', 'int', 'int', 'text', 'text-or-null', 'int-or-null', 'text', 'int-or-null', 'text', 'text-or-null', 'text-or-null'],
  ['pc_queued_account_hr']: ['text', 'text', 'text', 'int-or-null', 'int-or-null', 'int-or-null', 'int-or-null', 'text-or-null', 'text', 'text', 'int-or-null', 'text', 'text', 'int-or-null', 'int-or-null', 'int-or-null', 'text', 'text', 'int', 'text', 'text', 'text-or-null', 'int-or-null', 'text', 'int-or-null', 'text', 'text-or-null', 'text-or-null'],
  ['pc_queued_account_context_hr']: ['text', 'text', 'text', 'int-or-null', 'int-or-null', 'int-or-null', 'int-or-null', 'text-or-null', 'text', 'text', 'int-or-null', 'text', 'text', 'int-or-null', 'int-or-null', 'int-or-null', 'text', 'text', 'text', 'text', 'int', 'int', 'text', 'text', 'int', 'text', 'text', 'text-or-null', 'int-or-null', 'text', 'int-or-null', 'text', 'text-or-null', 'text-or-null'],
  ['pc_attachment_review_version_step']: ['text', 'int'],
  ['pc_attachment_migration_version_step']: ['text', 'int'],
  ['pc_pms_assignee_scope']: ['text', 'text', 'int', 'int', 'text-or-null'],
  ['pc_messaging_people']: ['text', 'int', 'int'],
  ['pc_messaging_people_team']: ['text', 'int', 'int', 'text'],
  ['pc_directory_user_email']: ['text'],
  ['pc_directory_user_id_name_email']: ['text'],
  ['pc_user_ids_name_email_json']: ['text'],
  ['pc_pms_command_recipients']: ['text', 'int', 'int', 'text-or-null'],
  ['pc_worker_startup_subjects']: ['text'],
  ['pc_attachment_read_locks']: [],
  ['pc_legal_ai_assignment']: ['text', 'text', 'text', 'text', 'int-or-null', 'int-or-null', 'text-or-null', 'text-or-null', 'int', 'int'],
  ['pc_legal_ai_context']: ['text', 'text', 'text', 'text', 'int', 'int', 'int', 'text', 'text', 'text'],
  ['pc_legal_ai_lease']: ['text', 'text', 'int', 'int'],
  ['pc_legal_ai_after_generation']: ['text', 'text', 'text', 'text', 'int', 'int'],
  ['pc_calendar_command_authority']: ['text', 'text', 'int'],
  ['pc_calendar_same_person']: ['text-or-null', 'text', 'text'],
  ['pc_eligible_role_users']: ['text', 'text', 'int', 'int', 'text', 'text-or-null', 'text-or-null'],
  ['pc_platform_revoked_session']: ['text', 'text'],
  ['pc_exec_active_metric_default_holding']: ['text', 'int', 'int', 'int'],
  ['pc_exec_active_metric_default_branch']: ['text', 'int', 'int', 'int', 'text', 'text'],
  ['pc_exec_active_metric_default_department']: ['text', 'int', 'int', 'int', 'text-or-null', 'text'],
  ['pc_exec_active_metric_status_holding']: ['text', 'int', 'int', 'int'],
  ['pc_exec_active_metric_status_branch']: ['text', 'int', 'int', 'int', 'text', 'text'],
  ['pc_exec_active_metric_status_department']: ['text', 'int', 'int', 'int', 'text-or-null', 'text'],
  ['pc_exec_active_metric_branch_holding']: ['text', 'int', 'int', 'int'],
  ['pc_exec_active_metric_branch_branch']: ['text', 'int', 'int', 'int', 'text', 'text'],
  ['pc_exec_active_metric_branch_department']: ['text', 'int', 'int', 'int', 'text-or-null', 'text'],
  ['pc_exec_active_metric_department_holding']: ['text', 'int', 'int', 'int'],
  ['pc_exec_active_metric_department_branch']: ['text', 'int', 'int', 'int', 'text', 'text'],
  ['pc_exec_active_metric_department_department']: ['text', 'int', 'int', 'int', 'text-or-null', 'text'],
  ['pc_exec_pending_metric_default_holding']: ['text'],
  ['pc_exec_pending_metric_default_branch']: ['text', 'text', 'text'],
  ['pc_exec_pending_metric_default_department']: ['text', 'text-or-null', 'text'],
  ['pc_exec_pending_metric_status_holding']: ['text'],
  ['pc_exec_pending_metric_status_branch']: ['text', 'text', 'text'],
  ['pc_exec_pending_metric_status_department']: ['text', 'text-or-null', 'text'],
  ['pc_exec_pending_metric_branch_holding']: ['text'],
  ['pc_exec_pending_metric_branch_branch']: ['text', 'text', 'text'],
  ['pc_exec_pending_metric_branch_department']: ['text', 'text-or-null', 'text'],
  ['pc_exec_pending_metric_department_holding']: ['text'],
  ['pc_exec_pending_metric_department_branch']: ['text', 'text', 'text'],
  ['pc_exec_pending_metric_department_department']: ['text', 'text-or-null', 'text'],
  ['pc_access_review_alert_authority']: ['text', 'text', 'text', 'int'],
  ['pc_active_holding_profile_member']: ['text', 'int', 'int', 'int', 'int'],
  ['pc_approval_override_authority']: ['text', 'text', 'text', 'text-or-null', 'text-or-null'],
  ['pc_approval_override_current']: ['text', 'text', 'text', 'text-or-null', 'text-or-null'],
  ['pc_approval_scoped_role']: ['text', 'text', 'text', 'int', 'int', 'text', 'text-or-null', 'text-or-null'],
  ['pc_collaboration_home_person_guard']: ['text', 'text', 'int', 'int', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null', 'text-or-null'],
  ['pc_commercial_seat_candidates']: ['int', 'int'],
  ['pc_current_assignment_policy']: ['text', 'text', 'text', 'text', 'int', 'int', 'text-or-null', 'text-or-null'],
  ['pc_directory_assignment_facts']: ['text', 'text', 'text', 'text', 'text', 'int', 'int'],
  ['pc_directory_field_identities']: ['text', 'text', 'text'],
  ['pc_directory_field_state']: ['text', 'text'],
  ['pc_flow_routing_members']: ['text', 'int', 'int'],
  ['pc_invitation_review_status']: ['text'],
  ['pc_lock_iam_reviews_share']: [],
  ['pc_lifecycle_revoke_case_assignments']: ['int', 'text'],
  ['pc_lifecycle_revoke_case_assignments_pg']: ['text', 'int'],
  ['pc_iam_review_insert']: ['text', 'text', 'text', 'json', 'text', 'text', 'int', 'text'],
  ['pc_iam_clear_published_work_selections']: ['text', 'text'],
  ['pc_lifecycle_worker_revoke_assignments']: ['text', 'text', 'int'],
  ['pc_lifecycle_worker_clear_active_contexts']: ['text', 'text'],
  ['pc_lifecycle_worker_revoke_case_assignments']: ['text', 'text', 'int', 'text'],
  ['pc_lifecycle_worker_revoke_cutoff']: ['text', 'text', 'int', 'text'],
  ['pc_lifecycle_applied_audit_insert']: ['text', 'text', 'text', 'json', 'int'],
  ['pc_lifecycle_fail_review_case']: ['text'],
  ['pc_organization_change_assignment_active']: ['text', 'text', 'text', 'text'],
  ['pc_people_access_assignments']: ['int', 'text'],
  ['pc_people_access_external_orgs']: ['text'],
  ['pc_people_access_external_subjects']: ['text'],
  ['pc_people_access_external_teams']: ['text'],
  ['pc_people_access_internal_subjects']: ['text'],
  ['pc_people_access_members']: ['text'],
  ['pc_people_access_parent_assignment']: ['text', 'text'],
  ['pc_people_access_roles']: ['text'],
  ['pc_staff_task_configure_guard']: ['text', 'text', 'text', 'text'],
  ['pc_account_directory_gate']: ['text', 'text', 'text', 'text', 'text', 'int'],
  ['pc_directory_refresh_member']: ['text', 'text', 'int'],
  ['pc_src_assignments']: [],
  ['pc_src_iam_members']: [],
  ['pc_src_gpo_rules']: [],
  ['pc_src_iam_identities']: [],
  ['pc_src_pd_operations']: [],
  ['pc_src_gpo_claims']: [],
  ['pc_src_pd_memberships']: [],
  ['pc_src_position_policies']: [],
  ['pc_src_iam_roles']: [],
  ['pc_src_iam_role_revisions']: [],
  ['pc_src_position_jobs']: [],
  ['pc_src_iam_reviews']: [],
  ['pc_guard_assignment_read_head']: [],
  ['pc_guard_actor_scope_base']: [],
  ['pc_guard_actor_scope_authority']: [],
  ['pc_guard_messaging_active_account_head']: [],
  ['pc_guard_social_assignment_head']: [],
  ['pc_guard_pms_source_readable_head']: [],
  ['pc_guard_org_channel_assignment']: [],
  ['pc_guard_revoked_session_probe']: [],
  ['pc_guard_revoked_session_probe_head']: [],
  ['pc_tail_r34_member_version_cast']: [],
  ['pc_tail_r34_member_version_plain']: [],
  ['pc_tail_r34_member_version_grant']: [],
  ['pc_tail_r34_member_version_report']: [],
  ['pc_tail_r34_member_version_interp_head']: [],
  ['pc_tail_r35_hr_seat_head']: [],
  ['pc_tail_r36_revoked_session_head']: [],
  ['pc_queued_social_assignment_exists']: [],
  ['pc_queued_social_active_context_exists']: [],
};
/** Byte-oracle SHA-256 of each owner statement: a plan with unexpected bytes is rejected. */
const PLAN_SHAS: Readonly<Record<string, string>> = {
  ['pc_connection_route']: 'e5b27b09f6631e02ba985c0f48972ac6e38a345bc71f6796d3dc19a93be61001',
  ['pc_mfa_enabled']: 'ed5645df6420b56f0f1338173e9ae53e3fcc203a3d7fbe165619f396255c5dea',
  ['pc_invitation_waiting']: 'c5c89be91182d5cf9ee647729eb1cd2a03c9f4f72bceb7e6ce2a9b5ffadfd0e0',
  ['pc_deliverable_invitation']: '5ee384b180a89fa15fe0f47f624cac2d15d84bdc76802e8b48d0df897ece6686',
  ['pc_fresh_mfa']: '65e69ea7d903ef4a7f3d8e622254c9b874cfb825cfd8ca1c29e0ba7577125132',
  ['pc_pref_binding_probe']: '5893b16f5a1267558051991fecbbd67645fbbee1b6c3e779fcb2ba4141130504',
  ['pc_pref_session_share']: 'be9e3354fe8e8adb7357c1d18e264b4c8d8983ca45951716731a6c42be770be0',
  ['pc_pref_session_image']: '8ee55872698acd8f8db05e131432e221353aa71e8665b94c8205e012a52bf8af',
  ['pc_pref_binding_share']: 'd9ee53a4666438071f1e233fbcb7754912d6f08251b3f69652b2792d9e8a3789',
  ['pc_pref_parent_binding_share']: '242a5de65756ffa03457eca0a59a03466d074e34c95877f57022dce9b717cce9',
  ['pc_workflow_active_context']: '98fb96e432fdd1d620164254660524abf2a902e5327498963620cea9d88b94b7',
  ['pc_queued_assignment_version']: '3a336e6778cfae07ea33cc8d5d45430ab26fceb78271cd87a68e5fb885f78fc9',
  ['pc_diagnosis_platform_assignments']: 'b7c983288f3c6cf06570336190a5b8a2d51623bcbfcaa1889eabae82aa124306',
  ['pc_diagnosis_member_probe']: 'de943279962f366dbf7a96ff64802a8adfcf31237d3e629acbb0daca3b22b813',
  ['pc_diagnosis_assignments']: '9725070043e9c2c53adf3b00a903855ecb8ae3285087503d28b3fd9ff5e647b0',
  ['pc_worker_startup_members']: '92c4f60bca00bc3bfa07fe04c84eae276bddd36d816c9aa82ae16fc71d62e9be',
  ['pc_worker_startup_linkage']: '8374c1e99c38d57a54078409425d49e0321913ddaac3dbf5749f8fadded59e61',
  ['pc_worker_startup_retained']: '8cde328363f32f8325a6540cc7449545a6f10c38aa1f5e0fbf1b4ca4514b2fb2',
  ['pc_worker_startup_evidence']: 'aba09605d11c4a2f912d280cba795b15dfe703d7dd903eca39374419ca2d3ce9',
  ['pc_assignment_workflow_approver']: '7b7b0364da7cd7b43005f1ce9274a928c26e8412245c50bfc8ce22e6a6c3675f',
  ['pc_assignment_lifecycle_clearance']: 'a3ef513eb1fa247a06be04efeb0cab2f7a744c04b97d746468e73aafa8dd566a',
  ['pc_payroll_mapping_review']: '7d313454da115da1e1d794e39f1561778ad90d54931679a07314b6a8f4d16925',
  ['pc_payroll_run_review']: '80a7f4d51d6d582ea2e22074d0c91f7e57701d498db70d6e5d66782e8f1577f3',
  ['pc_payroll_batch_review']: '7df74b1d378254c5695b230ebdbbea0e3c2a588fc124304d919e25006f8b29a4',
  ['pc_um_group_technology']: '0488a1b0bdf6f608191463b89ffcd78c9fcc7a7ca8e59ecb4b84c3703e149a6b',
  ['pc_um_group_lifecycle']: 'caf1101d48a7b15908e6fc706acf815585c3477d81b9c74933a906476ebedbdf',
  ['pc_protected_person_owner']: '50de49d86ab300dc9769862ceff5001cc2e0ce0fd5626ecbd31ba391c1e0e686',
  ['pc_protected_person_guard']: 'ff34c1412456bb4aa76755ed3964bf7494ff6e044127c1e304fca9466394bd9b',
  ['pc_pos_assignment_lock']: '1701e6f22570c8e6c6b6672339926a6f4468ade54add55e2fdce7d277b4c0186',
  ['pc_pms_hospitality_roles']: 'da8d61de024f0dc9f14151721318d37c268dd86a317d350c07f2e25245e74bde',
  ['pc_migration_batch_lock']: 'a0414accd1b8a42eccee0b9ba3a06b037fdd838e4a105ce0b9998232c38f6bf2',
  ['pc_fresh_reviewed_connection']: '93e7bc88907b840fb0dbb075374f607d8e91bcda71cce9f554abebc73aea0127',
  ['pc_recovery_administrators']: '76a7a1d2e4a681b8ba2a2acad68be1dcefc8f928279660bcad70f8f541e2d11f',
  ['pc_platform_identity_probe']: '984b3ce47bf79410da53d6e882db1ab1189aeada5b57e64dff3cecb23a6afc19',
  ['pc_lifecycle_preview_assignments']: '220c8c27d5a86a4a690787ec30eb5460057a4ed8326a63640e734934527db096',
  ['pc_lifecycle_work_reviews']: '6ad410202dddecb7d8ef06b4184221f2f4cf7f7a415dee4bc15e24201f5fb6c3',
  ['pc_lifecycle_role_revision']: '0048fb7bc1378f1356ce9be12b91dc1547e298c14832f0516bee761f298837d6',
  ['pc_lifecycle_connection_probe']: 'b5f2c2ecf18c4049b95241f22db79b4188e176e0f9b7ce00ea4973ea90f14f25',
  ['pc_technology_connection_inventory']: '5f87dc5971f14c23e1045176ac27220cc2c7ff825c5ab2339f085c71eac13b17',
  ['pc_technology_directory_members']: 'fce0910fc81edc7eb183bd3bb5564d1077f4cb7a2aad62a4828a4f8dd431295e',
  ['pc_technology_operator_authority']: 'bd9482bde739ade7ea47e0561e67a48dc78b90b61337b9c9eb4dad854f0e899e',
  ['pc_commercial_session_binding']: '96f5de947e868414b29a4a002f5669a6cd823df7fe10100ac83e2e2fb53daf5a',
  ['pc_commercial_provider_selection']: '48eab09f8f6214bedd24a969c459ef37b51d3fd5935819f1d606fd2427c5cb15',
  ['pc_independent_review_lock']: '1d8bd4fa1c7e322c81d0d927a6c4ae83f4d58d966645f4b8348cb7b974f6a314',
  ['pc_role_policy_lock']: 'a2e376c239c2ac91cfd7937229d3fb9d7dd9e12292530f98d11f5ac7f4f2d846',
  ['pc_assignment_active_probe']: '43c9f0f092c2e8aa2ce77cd327ab6fe42bed08fbf95ef59f85da0156b048c928',
  ['pc_directory_state_lock']: '40deb5c35c1f85426f951640b94355c28c16f5b80345c4558938f99566335be2',
  ['pc_directory_state']: 'f87ecb09e25ad9d4115de4b5d817f25fb0de5ba7f5b891103fa62438951187bc',
  ['pc_migration_unlinked_identity']: '9c20bd39b28b5950a216f120f005d248d20377e12d3f7ceba7437f759741bc3e',
  ['pc_technology_parent_expiry']: '1c3ddebf7db112d9b1a4e15e3446ca292fd7ecefea1e630e6cfe5c3d5c0d3b50',
  ['pc_technology_membership_sources']: 'fdf3f0600dadc3937054766a81316fb5c144e4cc27650e615cc1b03b61cc1302',
  ['pc_technology_directory_children']: '7f64f2514d1a480a7dd20b82c7cf3ffaac20d7e25e9632d7567421c4fb6c3cb1',
  ['pc_commercial_current_authority']: '1f9d08d8ebb43e81c29d5a7bc65709337de9eff09653409f6469da3b832ce482',
  ['pc_transaction_directory_identity']: '50ff3d4b889e639000ea25b9b525a3a5a9ac3fa4c522198ed5e636e038ddb773',
  ['pc_transaction_receipt']: '1baf3e0883ffca6dce3248b96406f3d0d2431690add6c76926881e568ff22503',
  ['pc_transaction_receipt_record']: '8929666f376ee46b8a7952515eb7083a97ab6d3d1eaf63bbdbe8e3c723d8f30e',
  ['pc_iam_migrations_page']: '5291eb2e9a9673c139b511b406be1aab4f82c27fb12837ebbcd916da0a9700b6',
  ['pc_iam_recent_audit']: '6f92344ae58bd5b874d1dce6e114ac1b7d00f2730c634ee1ec1a039d13ad85c0',
  ['pc_lifecycle_gpo_accounts']: '89060f826ab83d55156db18f14d1a0f491b74828ff599ab65c55c0967d708d93',
  ['pc_directory_preview_connection']: 'ee6f5caec2bf3e40bf5d091bab04ee428acddcd4791c3f062f78549c7b2f8e99',
  ['pc_directory_preview_lifecycle']: '9e0a5fd759560cb927de8e11401be11d8885ebb6e79ac1fe5257a088e9569caf',
  ['pc_directory_preview_verified_account']: '3053fd0ab695eafa83c151904f8f1cfc99f2798ccc7f26c795ec2c23506db6b7',
  ['pc_directory_preview_related_connections']: '1776fd05bbec1fb37bbc427442cce4fc45177621da68cc36fefe84f9ebdf6108',
  ['pc_directory_preview_protected_account']: 'e9a781430e612e9aebf2f68a29abc0ee305cfb1efb8352dfcaa260bdae0c86b0',
  ['pc_directory_preview_companies']: 'fd6cfb7c8157e34ea284862e22ad5bb0baaed9e97c0c89d20f5846e48924f6e8',
  ['pc_same_person_query']: '7a43586e956bd2c8945dd0d328ee77058c104ad7b905e4e5ba1f2f65ed81e822',
  ['pc_member_for_share']: '61da4aa437e1973be52b4e357c45c340526f9bcd17377960aab1865f79636669',
  ['pc_assignment_active_query']: '2c9e3daad02826f504bbe0c5b82e7a410cdf6e751f3bb2b5dde86be3946ccef6',
  ['pc_role_allows_allowed']: '3f90049c4c4dc7ada1a935e208e9640ea358f305da8a877c603f24d308a06522',
  ['pc_role_allows_ok']: '4a8322af0c1c1ce4e86104e043a0ac019be1c06567adb19efa1d5a539431575e',
  ['pc_emergency_member_pair']: '910a2dff7bdaf20b71f55f6b503007f473bb215e0c16986da6a19f92edfdeefc',
  ['pc_role_lock']: 'c17ee2b76c65318f659af7a9533bb7a70cf591ec9861ccc4aaf776298668722e',
  ['pc_user_id_attribute']: '2dd3c12b7f5ff5f3748eacc9fa1e5bb59bbccd19b34b627d1cdfb8e7ea8ea760',
  ['pc_revoked_session_query']: '1140c036e1318a239ebf7db703456eb28045256c4d640a6fb25dda931cbff1bc',
  ['pc_work_context_lock']: 'db149b1f6073438d25dbdf746f3fba0f3201d0f6621880f2874e8178488f90db',
  ['pc_active_iam_role_revision']: '09ba7216fb88f85eafa654ed85a0758206ac04590e90b4635db129ea424166ee',
  ['pc_technology_advisory_lock']: 'b2b646b99ceca955132f809b489eaf2900175fbe7419f0d0f15543def6138dec',
  ['pc_connection_lookup']: '210a7bb7e7d18cd1d93d7c7e7a16fe88350e63638cfe0ae1505b7b63ab38e40e',
  ['pc_lifecycle_group_probe']: 'b46119670127b7e8832cb58d90ec33e00865484b4229e2489b453efaaff36dea',
  ['pc_lifecycle_review_case_probe']: '6878234e709e880015d80c16a55537b11531dcbd2a61c5e21d2b4fc3dd118e2a',
  ['pc_lifecycle_worker_authority']: 'd97405f3c3ba0f6c985017b887c1a4ac1ce7931709eb8665e6faf77d867fb8d8',
  ['pc_retirement_clearance_owner']: '9bec920598c59661839f07a6fbf40989edff55a3c05a18ee94fe5f61aa0b19b9',
  ['pc_migration_mfa_probe']: 'c66babbb0dc5eb554a0848d516e2347fa1f570193aa827c2e2c67454e93e03a7',
  ['pc_protected_migration_identity']: '501ad8aadc675fbefce4bdb07c22f69aa08155a3804f7ff3e360d9bfd4d35321',
  ['pc_migration_identity_lock']: '462ec7fabee2fb35eb4bc93387e58147b1554d98256e51e4d527f669838002c4',
  ['pc_mfa_enabled_probe']: 'c65bf0f98d83374e2cac42701839eef3d441895353c7f7954136237f98900fdc',
  ['pc_session_exists']: '2da4a779305de0f3cdf1c478b0b18b5eced4fcd0631c43868c4709a6b899a6da',
  ['pc_policy_grant_review_probe']: '60840570c737065cf476dccc504ff30c634a3c0bfc8ba7b6dfd1b09389057b2a',
  ['pc_pending_invitation_probe']: 'b7d4733ee240815b5d67d1ccb886504b2e3012fc84588d457c957aee65d4e48c',
  ['pc_session_ids_by_user']: '026b05ce519fec09062aae73227434c171e9cea808117fb4effce6d4b6889bff',
  ['pc_suspended_member_probe']: 'ed421f1353cebdc68da9af2d66787775888d5af0882cbb236dbd741054edfda2',
  ['pc_member_lock']: '9640b17f62b46a8ca46a5de9545be7206d06f8e561439e809e029deb5bd8a229',
  ['pc_grant_parent_grantable']: '0202f1e6fed5ae2454d35d1e191d3bebbe5e2b22ae9e221a4ecea8e8f988b0d4',
  ['pc_grant_target_member']: 'bd316a61f217cf38b091cba49ff552d3d48ff9ce125730f5a9d639dd14da0798',
  ['pc_published_role_grant']: 'a06707e21fddf429836e1cfa25337206f5b0e728fbdc031542577f2f3743b105',
  ['pc_grant_module_permissions']: '0d41646a5e1c999d77ebf9d4fd3bc55440cc5e7a12b5cda0dc2e6dafa49c8a04',
  ['pc_lifecycle_directory_guard']: 'd866f9af3de008ab2852aa1fdf544df6233e603fb4ec1482c1061b5aa146b7f4',
  ['pc_begin_serializable']: '547004d6c33e887b6fe478e1d23004ef14c3fa1c8c4756ec52aea4a3933e7fb0',
  ['pc_begin_repeatable_read_only']: '884b307eaf68c26c0ee2c95bfebc014c633d0d00e03a5e60391e7b2efc4dcd48',
  ['pc_commit']: '79663c1d3b43ceaf9ee728e501c64b57ae2e4d6cb36ff5c65eddcda1de27342f',
  ['pc_rollback']: '587fa628a9fe4642ac0e22825a97e81d388af674f7251a9fb699f96901dcb710',
  ['pc_assignment_lock_company']: '338a8139e998a1b4485ba0a9187f3d6b639e6e8a63770c1482c80541b5e9880c',
  ['pc_assignment_lock_platform']: 'ff868f1aca4481679480922d226dba1dc292680d50147e83ee1a2b185d451eec',
  ['pc_recovery_admin_company']: '4f7daaa880a583b29e76b488c1052593d9e126b9b064c422216397112436a7e7',
  ['pc_recovery_admin_platform']: 'ed82a1e530327ff22cc9aead33b224eb7f8997c0ee54c48cd0004b97d84dc7eb',
  ['pc_admin_lock_company']: 'b442d6a476aa4d36f315f2d5ce1bf4aff548d23a221efc752e38dadf0d916655',
  ['pc_admin_lock_platform']: '2a6bf966863855caedad4aab9b626b300c439379a0db8d2f326c9eaf8d1f85ec',
  ['pc_revoke_assignment_company']: 'ce2e5f7862965c45b965408fa9190b6ae5fcadad2cff7522073f3e02eabea100',
  ['pc_revoke_assignment_platform']: '7bb63510240374a155edb7f67143897bc535b7e2cb0c5d26bbba992d0e94c69d',
  ['pc_proposer_authority_company']: 'c2eaaf9b606bdb446f88781b43abfdc369118ec103a35a4124b90e10487f5b16',
  ['pc_proposer_authority_platform']: 'a181a40ba36a9565aba485ebd350d220e64baf7b40690dd287a03ffe20a11c02',
  ['pc_reviewer_affected_company']: '29ae9ff9b266c380bceb91fdb8f18a7b28b18a82cd21d3a3dacc329f2636b531',
  ['pc_reviewer_affected_platform']: '6c16bec280d69d8c03f91395f640de04fa6b9c295dc50789887969ff313066c6',
  ['pc_invalidate_role_company']: 'ea7a6fa5ec3fd7e5bbfa8a6fb93aae5d42b36742444fc6bc6887dbf713eb37fb',
  ['pc_invalidate_role_platform']: 'f2f913dfbf1698423b510792bd212d8100a2d529dd6c9e9a16bf137e05caac62',
  ['pc_transaction_assignment_company']: '897a6f60220e84f5e307dc8fe3570a2c8516db6cfa40cd5523f8e2ca5e4b2a41',
  ['pc_transaction_assignment_platform']: '2cba491b27a7358a0165660d1d62a23079d8c197763b1e1de534e3d37704fcae',
  ['pc_recovery_authority_company']: '38abe1f9ae596d2b47922d28ec1ae41d08d7c9a088d4fbd3dd79e823a9d53aec',
  ['pc_recovery_authority_platform']: '87e5003723daea1b1139ed639f8f308a1acf2daf54ad4bc216a567ac5575f6da',
  ['pc_recovery_owner_company']: '03f0239c07cc665202b95526d6f682976c8884b92d765f95f41c159c37bb5511',
  ['pc_recovery_owner_platform']: 'f6cfb94f9295b20d10b4956e5002377e719e97bc8a977b35e2dfb45dbc18ba28',
  ['pc_grant_parent_lock_company']: 'e87d1ac3ca1d72148366829911119dac79f2c35baab99a02a156e16721886501',
  ['pc_grant_parent_lock_platform']: '62ad02a1292d0de38259ac1625dd7e20ac753c007b2f075396b9819727880305',
  ['pc_grant_reviewer_expiry_company']: '1c3ddebf7db112d9b1a4e15e3446ca292fd7ecefea1e630e6cfe5c3d5c0d3b50',
  ['pc_grant_reviewer_expiry_platform']: '672c53168cbac2f5ff86ef9f1907ec3a16ec6874eb67269aa3096f0658f06f6c',
  ['pc_api_user_assignment_company']: '83d2cc2ec1aa8336270392fb46075cbc9efb7af812d8cdd2208a4ca4bf19071f',
  ['pc_api_user_assignment_platform']: 'c815e04400c4c74002b041fb944cce67b845dda9c32f15bfb376d3d2d23977ef',
  ['pc_api_user_grant_locks_company']: 'cb8cca6e2f47f43ef37ed11bb0d8f8c08dfef3e5e9eaacbcd1bb3f80c92af644',
  ['pc_api_user_grant_locks_platform']: 'b40785563f6a0fdc418b994d4c8bdef50d128decb1698a12f0b6836b85bfd2e9',
  ['pc_directory_revoke_company']: '68b46ee97f2f7758ebf0a51ff19effe42621c477208e13f8ce904ff457a26f0f',
  ['pc_directory_revoke_platform']: 'f398ce93bb3f46cd3cd3b3b184eed966bae2b7c260ab4d8489c85aca2b8fc497',
  ['pc_iam_audit_feed']: 'd503a182879a4410bf8ee55ddd7f15f408e3df894b1627b78bc92e20908f1c31',
  ['pc_review_campaign_page']: '4c8248ffdfd9c2c6344347da8ab5d78816f4b163c1a3f4987a1da0b0c32e25b9',
  ['pc_directory_identity_links']: '3fcf05de647373bdf1b0a7b5fde3314f5ee05a6d33da83eef8a40f670e5f1653',
  ['pc_directory_affected_positions']: 'b6510d7b2c9e96d9f871b1ebe112ee61305079b9693d2a56a22bb60c13054d68',
  ['pc_directory_company_names']: '747ece9f4e6ab8667c884e128b40287f962bd489188ed96f8ddf4f6cdcc9071d',
  ['pc_directory_affected_people']: '11ab149ef969d309c7fa51aa29a4f32c4ddb835e7b9bae0d138d611f8a0ae83b',
  ['pc_directory_membership_claims']: '61df44280a30f13a640acfe8384f8a9ff53727450fb16046a84e65866a5da44a',
  ['pc_user_id_name_email_json']: 'a2399ab2ce9f61a2213ccbd57319190eb2efa6fec3e5d3063d7b863467115015',
  ['pc_user_id_name_json']: 'e6b94dc3757282350ebe558c96ab246bdf04e6e03809aa034d7b1bfc21b146f4',
  ['pc_principal_display_ids']: '3f7da67bec016b63e3698c94b2ee2e58f038debbf5de9ca248722bc623c26d7b',
  ['pc_user_id_name_email_names']: 'f360b07cfb7ce09af411940f537097f203ed148d7fe03e5207cae62b82217c0e',
  ['pc_active_recipients_json']: 'a91d6322c5b5b7bf7bd53a6d6b0752bfe946583467d6ca0a84e35276b33f93fd',
  ['pc_exec_active_context_assignments_json']: 'b5449858f29f15315946597e004f2da6a09f31dde773a0cca3bd253f97bde534',
  ['pc_campaign_items_json']: '02c7dc68f8eef52563cd9d66edc6e6000d607c71780094ed51328ae9566293ba',
  ['pc_commercial_seat_accounts_json']: '8b57e6d8e50dc5edc4307e3282f698a934ae11ae66652efb19b686f80094e845',
  ['pc_iam_roles_json']: '7a96a33b66c2320551829863dcb91770199842995dadf04a366925b985163f48',
  ['pc_beta_reviewed_role_guard']: '9d4d40b57218ef3a73b7def5c72683ab67e782de1e51cec48e9f37b6ddbf36a7',
  ['pc_session_local_share']: 'aec825e4ae8111b436adf70f652c762b1a677c6c7f509d0039013af55b05ed5f',
  ['pc_platform_assignment_share']: '441abd571a11cdf78cb6f44a4d01af79b3afb873da4d35616318a700ba626928',
  ['pc_workflow_active_context_lock']: '110682d96fa584f98966f96470615146387eb414cddfa136e7579ccf17caed08',
  ['pc_assignment_share']: '4080f2070f9053b79931b0d5aa52e504ab07af4f4eaf5d3052d60e7e3f6e0140',
  ['pc_workflow_active_grant']: '1375b17fb64a6bcdd1974a4bd894764c33b6ccbf94a95706a41a639c310ef7ca',
  ['pc_payroll_cancellation_lock']: '4080f2070f9053b79931b0d5aa52e504ab07af4f4eaf5d3052d60e7e3f6e0140',
  ['pc_private_start_session_email']: '585a6bf9592f8020c28b97116a22af768a206ca917b61994a5a41b99400a17a7',
  ['pc_private_file_denial_image']: 'f0bb05a8f4cd91e0c2e1ff6a5fcaff5001044e25a5651e484ea26066b26cac7a',
  ['pc_device_active_session']: '46240ed5f75f0a2c3c49b1ec7904e85b7a43ba44452218ce8704434da3c113a2',
  ['pc_iam_auth_directory_identity']: '17db07d096727167133c17d25ef0576a8619a41fa0d2f1f2fddfc68d13f5c62d',
  ['pc_begin_read_committed']: '7fb4b5a7dca2722fffe493de75ebb4273e8edfc3aeb099770827ce15a1eec517',
  ['pc_set_lock_timeout']: '7596f02d47ffbe91c986fc1c3b0e2032254efa50443bebcf654842bc902a1957',
  ['pc_lock_session_exclusive']: 'a4b8a2c4af1ec1ad9fd415cb427a205921a67ac9035acae1a8cfd6345d478230',
  ['pc_savepoint_provider_context']: '3a65e77eb876bd92e2ae124a7a239c6475aae152181ad54b6af5868d9f3851d7',
  ['pc_release_savepoint_provider_context']: '6db5edb9b96185e2e2bccb0a4f0d44886fd7828d20184adfaed22cbb81063140',
  ['pc_rollback_to_savepoint_provider_context']: 'f3dea36b6a9b6a74837af7ec894cbb3c035218d8c69c71557e4ff1d2763761d5',
  ['pc_lock_sso_bindings_share']: '1721fb2cf82b2bd06d651e5d63c4714893fef0ba3dc8b3322b727bc046d097f7',
  ['pc_platform_context_assignments']: '62f68336df820856249f60c30ed816cb814c8870162291fc93a039f2550f484d',
  ['pc_inspector_member_person']: 'db743b927786c639963b388444195f72dca8924e9f14303d50051e34dd29e999',
  ['pc_inspector_member_aliases']: '567828eb4c50dcf468f1312042cc9801f59b912f65caf72ef845b5927d4eb298',
  ['pc_beta_accepted_assignment']: 'ae5dc14bb1dd32167e26b70b57a5b9b29e6960a3d47b8c0f1c1b4b3a70868fef',
  ['pc_beta_reviewed_invitation']: 'c4e5bf2576ef2a6a897286f43fbc852d359992d856b62fcdf3017b74762e3caa',
  ['pc_beta_inviter_guard']: '8af0075cb62a9daeb605d15bc6a360702ed24aeac1c20c700d70d17daae1660d',
  ['pc_beta_reviewed_parent_guard']: 'fed6b50435d46dea1650eb384dcb5c4ad85e960ecdeda9458e948ba867b9a240',
  ['pc_same_person_probe']: '89d25802d187f38145e4d5f333b8c38a937a9f8db32e3236028dcb52bfb2361e',
  ['pc_assignment_version_by_company_user']: '79779c97d2fc6af808b3a726b504e12d476c6f05bab79ee40fe64d54f9df2ea0',
  ['pc_user_extended_name_email']: '241f9abf2f77e4f1def61de1873f28c116a671c4bb4a7f68768d53c9b46d4d7e',
  ['pc_role_allows_query']: 'f4de70c4a3d50b089a5b0cda86402a521c0af0986c1cefbebf97577e1a7e3b55',
  ['pc_iam_published_role']: 'aee8e70c4f14551dfe728a88768ec3ca7bbfdde9d8fe5ddb2d958955b48d5115',
  ['pc_directory_mapping_preview']: 'a89f04cef3a8becc61558f86fd0ee937ef4d872290c3ff7298c3acf059ed5f48',
  ['identity_access_workforce_actor_scope_base']: 'c04f56d9ccdfd65708f99f1e1de246208c7972b691e9767e956442b560c525d6',
  ['identity_access_workforce_actor_scope_authority']: '9cb46f1888330452c5faf4f3a33f423c172c84658ac40f67ac3e900294fa9c25',
  ['identity_access_workforce_actor_scope_hr']: '9154112477ccadd77d8b7fd5931258f810f36ebbcefdceef849a2c8c3ad2bc7b',
  ['identity_access_workforce_actor_scope_authority_hr']: 'e9a17b05d89153f6b6b76b0bd27e0cc27467cb56e04681d572a2e6ab877a5147',
  ['pc_executive_connection_selected_grant']: '678ee0c4c5c7249e70894b2e09d82d3f393ef1029a9acb778f844f85a6ed8153',
  ['pc_platform_self_assignments']: '006f5098db772945684b3f17d6c1ab169c87abd6d73e11afda6be1a107b65d0c',
  ['pc_finance_setup_candidates']: '5b2a17e74ce1f5f1faf2247465c3515336d5b0b536cee7dd3ddf168e05355f67',
  ['pc_finance_setup_independent']: '309c6329eb4c3d34e22b8005a3d50a127867a184b6a77be5ade339b0d1b98002',
  ['pc_people_access_identities']: '51c7579aeea80460a039b6bf0471cf64ac0fcfa021e0c4e30f70c9fc89a96eba',
  ['pc_people_access_hierarchies']: '88c5d6195c190914dc14513d3e3a299a4e49cff672aaa6ba02f37fcc08236cb5',
  ['pc_lock_iam_permissions_share']: '90eb76dace61b1ff11e6def0b1a4551985c3dbc852db4f90eaed20de6cc72383',  ['pc_access_diagnosis_node']: '9188105b65e163495da3f20ab01ca80360a837cb774de4093e8683f93fa8d354',
  ['pc_access_diagnosis_parent']: '47e287868a56d41c7eab99c251c8e1b25332ca86920c02f98d77580fa3eef25e',
  ['pc_profile_account_user']: 'be99eebc235f7b1a8e13725db2389aa011eb99decbac70d8127c47c00a51b16f',
  ['pc_directory_user_name_email']: 'f58850391f6b95f7136bdb8efa880c36593d2ba0b7d916ef61cb27b962f25524',
  ['pc_project_current_authority']: 'a30f71535b39252916f7f91d1625d2e8043dc7b183bac0f82c7b35ada8367094',
  ['pc_project_current_work_authority']: '7ff186351f08dadff93119e861a7ef5d56cacb64f7ababcc75c62a3be36f3599',
  ['pc_legal_evidence_same_person']: '90460b5ee1e2bb08047feeaf525a5bee3fa5f6c20629143ba6da6a3201602d77',
  ['pc_records_assignment_exists']: '1d79c9a95205458d56351cefccfdbe43674a81771864b66d79f65fdf5d609869',
  ['pc_agent_assignment_probe']: 'f16ec583a906653769a58f02e643701c5126056318ca56c818272c310a63f352',
  ['pc_payroll_active_grant']: '167d30d9f5dce4e989b547b80e66ecde097551a7d7e568ff3cd420331200c0fe',
  ['pc_inbox_audience_recipients']: '8e24a221df86428f098a1922226241fc3e29bcb1fd8bf090203e4500b03e15e0',
  ['pc_inbox_active_fanout']: 'c902c006ed6f594e4d36e9932f43990582335b13be200f4f752d02e5f0cab24f',
  ['pc_collab_text_mention_accounts']: 'a26d70c72e39ab35221112b801da9f15703d100322a475a37162704776726a54',
  ['pc_member_directory_member_ids']: '069e181e9d8189de4a363a4041d65caec994cce8b1709a8acdc01ae9e9c368ec',
  ['pc_capture_job_assignment_version']: 'f465737f38974be91f9d0884e3fea0a5df190aa076c5e11d651a7afd87c11460',
  ['pc_pos_holding_assignment_role']: 'e7541bf53b7afcd79416a84096c9a3ac43c6824677dfd3bab9a247fc68f066eb',
  ['pc_principal_search_people']: 'ddf43117a5ca530bb975e7c7815a6373151f7de246842996e97014d8689e056e',
  ['pc_retirement_directory_evidence']: 'f1ecd65f7d6cf3f6826b09425b0868d8b0c9ae3ac9987185ca515fdff40d0d2f',
  ['pc_retirement_clearance_owners']: '30e2fe8e046e683671be14cec3a6f82522731d141774e206d7d2fe3c1228bebb',
  ['pc_pms_source_recipients']: '0d047841514e7e177590f958985f0e1ecb12c6b24bbc5624521a13ca0b571a60',
  ['pc_legal_people_source']: '64dc9a93389a9deacad72ea3bf361f79eb47944592031b5ff784f8b39d5fb43a',
  ['pc_lock_migration_person']: '74bae88d96d19b8b34fd309540eac1634db1bb1456ab89d6a1a2143c480ad59b',
  ['pc_attachment_workspace_lock']: 'b56f0dc573bbf9bfece932f41d93a35ae6500e9caa778ce62e99c4ec500baa5a',
  ['pc_attachment_assignment_share']: '7d5f97de1e349dc86d07354f667332ffb2f5a0e3fd064822e3c85bd631fed233',
  ['pc_executive_active_grant']: 'a21ef98126617257ff278fc4cba73b295461121dcc5cfa50e9e8c0e9f27f9ef3',
  ['pc_finance_due_assignment']: '3d083226df23f1dfff54e79684fbf6c5be8d1b8d69fb546dc65a1fd957bcef23',
  ['pc_push_session_guard']: '413c7bedc8b874c6e79c2aa36fabfbacab6dea628273b3c7f33a6322bc803b8c',
  ['pc_push_session_exists']: '5606aeeb75f5e13b46a4a9d79dfb143d63bee0fd1a5547b4bede0814b4d27637',
  ['pc_finance_delegated_assignment']: '1c913e1af805a949b846532f6f0f6cbec3c930d221f25839b392ff17d877b47b',
  ['pc_finance_attachment_review_version']: 'cac170c0d675702236498073d8347f0cb186539ec64f8e03a42d966977b30ed1',
  ['pc_finance_attachment_migration_version']: '33b64d49823da237d7c07b7ad181d7a7443640e62dfa1dcf80b1cfe74d6a72b8',
  ['pc_operations_workspace_candidates']: '300daa443f83d70cc30323f1a3deefff407bb29592699ce1e15ab09cced73999',
  ['pc_payroll_advance_alert_target']: '977f8864e43b387ca54bd0b4628b25465c9a64b4016c7c76ded889978b049342',
  ['pc_payroll_correction_alert_target']: 'afe55161db05e127479a4a50236642c55e5b35df8373fc5d0be8ba9957398e20',
  ['pc_executive_current_authority']: 'ece6c2e38f63a907b2e0a1835fed3e4306568d054a4f6053afd0118f6f1c18a8',
  ['pc_sso_central_binding']: 'ca4c78a4d06668a312f17e86c0b2c909734ab601c9f3c04f6d7c4f03a1da8c97',
  ['pc_sso_parent_session']: 'b79301992b013b7521edcebf6f0387f58225cf55b1901a350b4f307e1a1290c7',
  ['pc_attachment_review_image']: 'fb1ccd5e1203edd431aeef5ad9054dd655f1ea08a965bd519e5452da01269f64',
  ['pc_attachment_migration_image']: '34a76a9f4d46c9eb7979afbc21f16168141efa16d81b40445d316bc90be76ca3',
  ['pc_staff_company_authority']: 'e4185f3f5f1e87a3c31a13578351b3d9336493022df39ab27d3f94ab8569d522',
  ['pc_staff_person_assignment_guard']: 'd5414674831275d080e180c5eaf298a56b8adfe61fbf0d0ee3bb1a4dcbac6848',
  ['pc_staff_company_authority_guard']: '19c3653539adc5d52b6ce0ab7d87882032c3d7ec48570b4bd91fa15c78445ccd',
  ['pc_iam_current_authority_guard']: 'f89c859622dcafe1bfea89a642da2c828f36743e02c387c9b927e0be0d596a75',
  ['pc_hr_appointment_guard']: '2f451c09af61404c8bb9e67629be7f41c9d863dcaeff57d8e449e897ea3cc1ff',
  ['pc_operations_exceptions_guard']: '5d6b262a29e7ca05e33356ebc9ea0218cf3481bb460f4a847bc9a9e1ade2f1a3',
  ['pc_operations_review_authority_guard']: '76581775378567aaf7fde94fcfc5922df466e462d3ce097611b7f04a2aea22a2',
  ['pc_active_decision_role_guard']: '006b6dff4b9e3d2ee561dd7492af8da535c5129140386c1967dba19f59e99523',
  ['pc_lock_queued_authority_share']: '98e7ab5751eadfed07fd5c9ea532a34634c06cfd95d1c2d78f9a25af66951a3c',
  ['pc_staff_request_route']: '5ee74052a4a01e8f49bb6263174e6dc203f96e20077fdd070118931bdb112360',
  ['pc_worker_startup_job_authority']: 'ada97a983da4e866439be1dd6ce7d542612f8c7b7918cfd96303f042a0de4465',
  ['pc_employee_request_act_on']: '59e96a023670988376277c39e2e3ca0b53973fcd51db11f2053662a98143b7ce',
  ['pc_my_access_assignments']: '2290daf61e96b54b2d4ef998fd7ac43c577048fc8ec0cabda1d020fef2fdf17b',
  ['pc_directory_person_assignments']: '863c672f71513566c36ed626b4c6ab6d26d861d1b1a746f4fedae0fd25fc98aa',
  ['pc_exec_recipient_preview_assignments']: '75d8308af0b9a64161d82e0c17b159442b4f3da71a19091d6457ee93953823d5',
  ['pc_exec_recipient_active_contexts']: '6e5f486de4f6e6dcfd51d090c09f38cf54d44f593d98646401e75da303dbb88f',
  ['pc_exec_recipient_context']: 'ca5b1a5fc7163585e5663ab159be0ee77c8ac3fb3b642a7262cca1579f7aab0f',
  ['pc_manage_erpx_grants']: '2edd269c19e4f978da6711336fa5a6b86820b2a5bacb62597b12526c90463762',
  ['pc_iam_service_nodes']: '81cd00858ac5f636a7052c6e623e18d0de74cefff77fe51776bee3f03c76957c',
  ['pc_iam_mappings_all']: 'c50e8ab4b6ea31f1ab33ee78175db2e907781d3933e7de457f76ba553aeeae40',
  ['pc_iam_mappings_scoped']: 'ab8da42bf1c8a6376bcd6d7b41db75dbe26007c179864c0a4348c3c3349d646a',
  ['pc_iam_reviews_scoped']: '01473921d9c024e1ddd615b3d087ccee07ee5b7a3bbda0387c4af7dacc0aeb32',
  ['pc_iam_reviews_platform']: '0b0fad78a66a0558cea11719aa7031391858eb1a713564f1737850c852b7903f',
  ['pc_workflow_role_pools']: '2cf73d8ce8ab85db4379d142792edb2fa9bf86899655770a0b82a2f13b04786f',
  ['pc_workflow_role_users']: 'ecb7bfda63ad589b6fbf08e3b676b3da757bcedc2f90b75593adf4f7b071c256',
  ['pc_employee_request_list']: 'e959271c43777d99b3e2202f2a8e3f7ad06893885d4cada6b0c488d281f8ef18',
  ['pc_iam_authority_platform']: '91008dd02408cb3cfb573e8f7f4518f699c97a6f461b55828b1abac7a81fdad5',
  ['pc_iam_authority_company']: 'd0543f98be1ad5b837efdbecbc5a8a46b8762000b18d88a1544fed09598a328e',
  ['pc_iam_assignments_platform']: '03c61faf5f6bc6880c2e21b707d3a09fe15233808e74a38d913ea328f8a2566c',
  ['pc_iam_assignments_company']: 'ac59efdcf877602675f27bd97ec7b39a8f0f0762dd83efb90203b098d52918e5',
  ['pc_iam_assignments_scoped']: 'b37c888be6c5141c7dc32d0fd2f68894a533b338e97303f3d25df8ca2d4ef086',
  ['pc_staff_active_person']: '39757d519e9c49abb828a82f105344abc7261d7eefe69fa38225dc0465c2c3f7',
  ['pc_account_authority_snapshot']: '3f58eb5ce03f24bc7bcebb8fdee3add13d156b453e162506d9e8ff6e24bb332e',
  ['pc_exec_active_holding']: 'c8a3b9d1226af706f9056b6149acebcd77781e9c4beea3677d7412a35c13d70d',
  ['pc_exec_active_branch']: '77dd1752fd71f7b2d663b81671dc782889271bbebd3015863a5428e6582c36c2',
  ['pc_exec_active_department']: '31b858d4b4509f223853c51946902494a653561f134768a9e40d982ed9ebb193',
  ['pc_exec_pending_holding']: '5fb48ad8d6efc77ae6b3f5db162d17cfa04ed726a8ae431e5592f51909ea5056',
  ['pc_exec_pending_branch']: '376ff131e1f9b46afabc2fba122ca6713ad0d5cfcf3f3673453f286a29c5f011',
  ['pc_exec_pending_department']: 'd348ac118a0599bd9cdd291e31c4b0fc37538e08211e7f8d01aac88eb4f9d3d4',
  ['pc_payroll_cancellation_grant']: 'bdc2c5a6172091809a704874c5097282a63994e5d76743aa7c29fb5a4eaebbc1',
  ['pc_payroll_recovery_grant']: '8d8c3c2695deb1794f7a92e1f99f2d90e06c958c327e680ccd8ba35e067fccfe',
  ['pc_payroll_recovery_grant_guard']: 'e13522a9a29714f3426ea3972a2f1644ed78b328ac257675fbc5625c5d3e1fe4',
  ['pc_payroll_cancellation_grant_guard']: '40d9a97e5ac6bc8875dc6910a2dd1f56e7f2b9ec67e552d188484686551dc802',
  ['pc_exec_report_target_guard']: '54d48ff72ad7ca4397f63b196f5e16a0f43429b3ca05f46c0874849a3fe3033e',
  ['pc_workflow_context_guard']: 'a16491f19581c09f922861a5fca304fc9a5445ad9bb4c87ba4e2e606eae4adb9',
  ['pc_workflow_assignment_version_guard']: '42cd0da86c36cddf59f2244094b5217c3df429282abb1f5bff29686863c48f8c',
  ['pc_workflow_assignment_guard']: 'f0d11866b4361d03b84df61b3f41354658eae4c276fbbaac0772ef005b426f03',
  ['pc_calendar_active_recipients']: '4676d5c456e539988b915a5deaa7790e62e14d67fe52006e27ea69717b251efa',
  ['pc_system_evidence_lock_iam_review']: 'dab61da6b6e31797ad766f450133a09c4a6cdd7c95ffe48b03abee5791c2426c',
  ['pc_system_evidence_lock_iam_migration']: '02d21f732470f5ede5bc05107b1e30f24f66fa79f9a57398b693540cba1974a6',
  ['pc_system_evidence_lock_people_provision_operation']: '50feceac93140c09dc7ff15664318d87982eef29865865f0045480a422233bda',
  ['pc_system_evidence_update_iam_review']: '79338b7e02df618cde2c96d64ad463ac7fb6262eaf57c763dfed6ed1cca19d33',
  ['pc_system_evidence_update_iam_migration']: 'de0598a902a0a6af3923580f02d5ad259baca5d3300bec2961638daa410f3c24',
  ['pc_system_evidence_update_people_provision_operation']: '3f8fe1ecedf70a82f6dab0287bd2d49c8267fc47cf2454243aa8204575c9cd85',
  ['pc_exec_active_evidence_search']: '67941da5d9ca73b0f8a3a559494d79d3ba1af912fa27083f8112395be009c2c7',
  ['pc_exec_pending_evidence_search']: 'b9857eb26f1bd7a50370ef78670e33474403918eafc63f521f09af943809d8fe',
  ['pc_branch_covers_review']: '4500602e9462b8d511d5dc7544d8dc493b2d3d08d6d0a9c0492cf0cb51514d18',
  ['pc_um_attachment_companies']: '65983cb6ee5c2734ee29a4090a91d6d33d6e8a67c7d7528df08f93307b00355d',
  ['pc_worker_startup_subject_options']: 'e314b85003b5f25fabd880272ddb070535650b0cff1ad53d364eec308aa62063',
  ['pc_finance_attachment_review_guard']: 'fbd108733a6c537f23a6e5d834a4596c71d4b2267a79ac12ae32aa707622bd32',
  ['pc_finance_attachment_migration_guard']: 'ad252408d6f2e54ffc290b8e798594586718554b9b7f9b4f1c47baea8c4350fd',
  ['pc_people_directory_member_link_guard']: '381e3265c06f92ae3120b995f4319cd786b82faf43d044c6809d0b75f1a5c62f',
  ['pc_grant_scope_node']: 'b28f88b4e3072633caadb83422d4c63404e9100f7cf88dde515749ce94451ee6',
  ['pc_admin_workspace_actor_scope']: '976e47ef0410ad447e3a4926e51a25a1746f0cc2b86e2cf69f322475e137cedc',
  ['pc_admin_workspace_actor_scope_hr']: '11b1bf62f4257e823e14f19ed1b7e76d7e2808c8dd3bec9188c26f4d3b29d676',
  ['pc_beta_access_policy']: '89bce931976c67ba8e75b177b5bcbd390559e01ef31400fc9f7ef9a9e4d57404',
  ['pc_beta_team_invitation_active']: '57c266c631a97fd28a8d3b0ddb9ef8b0be4178c7fd7da9faa565c68a5ab49d3e',
  ['pc_known_directory_group']: 'b97b69d490be997d2199a586967330d4965c628dec210d224d7d13967a19f00c',
  ['pc_queued_permission_authority']: '0f792c329086f5d1e4c233dcc672b2a95df45d0ff776b731d66c64d74d4a6659',
  ['pc_queued_account_authority']: 'eb5be50a60325fb0723defa76a56ae210be5383672bdbad38b366f4e4c95a351',
  ['pc_queued_account_authority_context']: 'cfd00d9577a016ba579a81a0bfe91a012df0cf7c0580cf0cb00b9f3b7465c664',
  ['pc_queued_account_hr']: '1057bf7ba8bf66c737d6255fd66d91f7e06ed6711b27cdefb149ef3b876b115f',
  ['pc_queued_account_context_hr']: '241dc4db9aa0278501ff145da5422aa7a2d85f9982182120aa5b25c95286223b',
  ['pc_attachment_review_version_step']: '7b2e2affe939f6318b8068e24c9f1f7f51e4956c6ef82bbb78f78fe1e79f1967',
  ['pc_attachment_migration_version_step']: '63663220c634e9616a069bfdf6dc08760a289085161eeca86fad4c2c602c760b',
  ['pc_pms_assignee_scope']: 'e58479f2bf8d662fca7f25f0f45b1a9b3517cb413361b21e97a5cc94fa663806',
  ['pc_messaging_people']: '4ccf9f1afc552d78f20722a82b511b2f478a75bab5fef1caad274a4cede43562',
  ['pc_messaging_people_team']: '4bcb91f2f612a281a69fd9b51040adf493e974159045645dce7eb5f5520fd0bb',
  ['pc_directory_user_email']: '0186a46536d5aea13ef2ccfed0c8e5b1d1bf40043c9f81b28f261b71cb192dc2',
  ['pc_directory_user_id_name_email']: 'b57a8f5b814d9c140b84fa0b94945357db5f2d53c0a4a92698f33e0a4a9d05e7',
  ['pc_user_ids_name_email_json']: 'f360b07cfb7ce09af411940f537097f203ed148d7fe03e5207cae62b82217c0e',
  ['pc_pms_command_recipients']: '8298570d0d599a20f63dbf6ca2cfd5f257ec16ce58291e636f24c39af5ec0aac',
  ['pc_worker_startup_subjects']: '584edeb24c9bfd9808d6948221277c418dc7dde92879329cabbfd6563717b152',
  ['pc_attachment_read_locks']: '55ab577e24162ca37c0a21865a008c1a04a822cc29f8f56cb6ee88d01103f4ee',
  ['pc_legal_ai_assignment']: 'b3c16915d690c870058985300a2abcda831681d997e0eff84f12b231ecd19a1e',
  ['pc_legal_ai_context']: '93d84313c0d66406fb95786c9d37ffe4c2f31399cd2c7fedf70837d05437b423',
  ['pc_legal_ai_lease']: '950baff101022d2ca4286a29f84aa14a9ae360d0c1ec8dcb6029db61d78244f5',
  ['pc_legal_ai_after_generation']: 'd0f83adc6ff04b366f4686baa70df60d8ef04cb60654ce1963a61ed936eb2827',
  ['pc_calendar_command_authority']: '4a029421155e5b1c8624cb215879555e29dd6d7c4a7fac1bfc4b98b9448562e0',
  ['pc_calendar_same_person']: '90460b5ee1e2bb08047feeaf525a5bee3fa5f6c20629143ba6da6a3201602d77',
  ['pc_eligible_role_users']: 'fcfbf5904b6cc93cd64c89fc8d38dd3341ceddebfb6c712899d3a5931d36070d',
  ['pc_platform_revoked_session']: 'bdc7017f774b8e9825460a254dfa6127a335cfef97046cf9325419573df4d83d',
  ['pc_exec_active_metric_default_holding']: 'ba382a2d1e18413d7dc215349eb69969b005a782a2110226f2cc63f4c998488b',
  ['pc_exec_active_metric_default_branch']: '402156d1b94c9bb32f35ce36e9d89c56a0006e4b7b45299de1e867d0dddcce51',
  ['pc_exec_active_metric_default_department']: '822de1ac2ec4d57a41f5a2caf8a88975f75de44a0e0f57531f8a20a7297452f7',
  ['pc_exec_active_metric_status_holding']: '3a12f576a72cef2ffbeb3c2f3c584f5a5f32991ba6519ba15c3e8a09a526db17',
  ['pc_exec_active_metric_status_branch']: 'b48abbd49c614cfffc0b59cff62265f57e5466c9c071843f5619801ea54c78c4',
  ['pc_exec_active_metric_status_department']: 'cef30e3be0a250381a8672bc4a750942e0b1d355f9ec05ef6ac2ab691c105e06',
  ['pc_exec_active_metric_branch_holding']: 'e6bdda737f78e0d444055a145c4a36c65d0be8c25350585f893ade0ff373aaaa',
  ['pc_exec_active_metric_branch_branch']: '953771424709dcf3aad70e651114ceb35c8df17a45a833cc9687cae20119cd30',
  ['pc_exec_active_metric_branch_department']: '072136c46a47e07f779a7e545723e674cd3ce201ed2752f8673d4b34c5e1ea91',
  ['pc_exec_active_metric_department_holding']: 'fe407773c47beae392e829c8bb76052cc9825fa54db704508c22151b9b7d0a91',
  ['pc_exec_active_metric_department_branch']: '4aae3c4509a8165e6fb2866b2309f1033613b51e17eb57d518105720cb48bcfb',
  ['pc_exec_active_metric_department_department']: '120a87b4b2a0ad0a436f5861336ec5ba759b3e63c139c05da2ff949d1b92ed05',
  ['pc_exec_pending_metric_default_holding']: '4c5440893a544977e9df49a70ee9907a7b976336ba4a775e6bd4841b1121b102',
  ['pc_exec_pending_metric_default_branch']: '112c35db25728ada4bc52d6ce63a99fd53d471925751a55940ef0f8fa77791db',
  ['pc_exec_pending_metric_default_department']: '8441532f057e7e6dad56bb7ed054cda84db6755240b94a384e7f27044c80a027',
  ['pc_exec_pending_metric_status_holding']: '965b53eab974fb0c7c475a71b38e6a82e0cb151030ccfe940bec8950925a510c',
  ['pc_exec_pending_metric_status_branch']: '5b2cb21c9e1be21eac7b1e835cb9782e67022de2710c4c2059e595269f0f3839',
  ['pc_exec_pending_metric_status_department']: '906d118e8b0b62f1924fc65034fac4bc9458eb189ef19a8378276201787578b3',
  ['pc_exec_pending_metric_branch_holding']: '933036de65ffb87812a93435e4d3fbd4485c23ea0573cb2dbc2cc19f2d25ea8c',
  ['pc_exec_pending_metric_branch_branch']: 'b63e0b6e54eae93077cbd493aea5552b459be8b5d234a00f9b7c3c46409d149b',
  ['pc_exec_pending_metric_branch_department']: '02f14370ce1d5d4dfad6a75e1eee2e53a59a5d15cedda92a1861d69505032718',
  ['pc_exec_pending_metric_department_holding']: '852a9674d53d75f1bc3fc1476371498d67b302b3a1b4b9bf0c03968dd381345c',
  ['pc_exec_pending_metric_department_branch']: '7784a56de5e346393866b5c9e93dd0670a70ea703b91337a4401ab40866cb8bd',
  ['pc_exec_pending_metric_department_department']: '8bf5ddbdafbd1f4dbe48bdb22bc8b61937c29c30ebde0a4187c2df7fdb84a348',
  ['pc_access_review_alert_authority']: 'af09bd8a207b4d8ec821e76eaf947c71d1986f1793930d0fa9d971fcf9d32b85',
  ['pc_active_holding_profile_member']: '35746b16acd18504b015f5c77d7bed4729f0c30296721c3b56ce46bf2b412e1a',
  ['pc_approval_override_authority']: '2c25519aeadbc58af6653df9e28fd682e4759c60278fd6b543b065ab048243eb',
  ['pc_approval_override_current']: '1377166cc37d4bb5166f4d99fbe532d3defe467cf5916849f5b14913a2849d68',
  ['pc_approval_scoped_role']: '9aef7ac64c0d34e512d61b54622d1e718a89440b8231ef0456f93b31edfd9ba8',
  ['pc_collaboration_home_person_guard']: '257680a25cc907a2a0943d003636db93b9963fd74de3961c79df0b7782022a75',
  ['pc_commercial_seat_candidates']: '5dfcfc3708aa67ab3e9607829dd8fcb1c48ec1a86036dc80668a00d80fc9f068',
  ['pc_current_assignment_policy']: '5c7cf6dd3f1966e497788dc8659685b21f49b48aa7ee091abd3e2d49e9d16641',
  ['pc_directory_assignment_facts']: '5c68d181ad4db1db85b9fa46acada58d635487c18e33f1b0e95115f412ccc387',
  ['pc_directory_field_identities']: '72ef9fdfe99898098c6526f46e3a971ca6df2310b0dd1b0600b9adca4e7ecba2',
  ['pc_directory_field_state']: '1651d33caa571f3e7f5bd5c5cf7f7599b35059fb345db1638e5772ec67509cf1',
  ['pc_flow_routing_members']: 'bd18992560edf8d6b9405a7ad95550418826f2deb221bc84ad0f6ba7cf9afed5',
  ['pc_invitation_review_status']: '919ebcbebc4726fbb27747043e5662ba6e6908f493c040eac01a294091dffd8e',
  ['pc_lock_iam_reviews_share']: '7f785e337b9a6fe07f9356e02d25174b894ecab83ef360324d3486f4f7b6565e',
  ['pc_lifecycle_revoke_case_assignments']: '8e7218dad183873eced3edf773c8833c27de6ad0a8edebfd312ea8b3d391ea4d',
  ['pc_lifecycle_revoke_case_assignments_pg']: '0c66e99ff864c546e0bf488a0072e8a48fa0ec5a902338bddacb0baebbbd68ee',
  ['pc_iam_review_insert']: '45c5f4b065b2079ebccff0e54b3c3a599a748a23ccce774e16294faa7fafaa3e',
  ['pc_iam_clear_published_work_selections']: 'd7c78504e00bb4e2ca2936be107baa19516291321c3ec19e5a03e95a0046e39e',
  ['pc_lifecycle_worker_revoke_assignments']: '2ac15a4565867ffe2bc9f847c75a8f310954a9b1b772b919ddd2939fe86b678a',
  ['pc_lifecycle_worker_clear_active_contexts']: 'ec4a458bfbeb07b68039e77482466eb8a01c08c1b29151f85f6f82a240f244af',
  ['pc_lifecycle_worker_revoke_case_assignments']: '791c5bf39f79dd1d059e714260414c754cad28ebb5852be33566cd89c718dbc9',
  ['pc_lifecycle_worker_revoke_cutoff']: '0c21b7c3d06e99d84039cf94c81b498231dbdc0c513fb68880ed89a97704e65e',
  ['pc_lifecycle_applied_audit_insert']: 'fe8b8bf2f78a612e53fecc119d8be14af93878cae03851dbb881e6a4c613baf0',
  ['pc_lifecycle_fail_review_case']: 'ffbb7bc219cf69f77991d52f8cb9c7fa0dec3c7d27efd560e709d73c5d7846d3',
  ['pc_organization_change_assignment_active']: '9ebae0d69a1c8f34ab7fe197e68024f9371c9f2179b871716d60426232490ad4',
  ['pc_people_access_assignments']: '9577142cdc268655fca4cc0034e4026864bbf6fd2c5b73375d7edb31715336ae',
  ['pc_people_access_external_orgs']: 'fd35fd6677c94a4a6b639ba216a33b68de94e68fea06b56fc169a24b89ebc1b0',
  ['pc_people_access_external_subjects']: '99dd618cecc131c194756842b0b311325f7d8d4f3f3ef820be793dba1f93938c',
  ['pc_people_access_external_teams']: '4ecfca98c8908e0332c4d026cce05e75e4ca960003ae23f52200166fee240ede',
  ['pc_people_access_internal_subjects']: '231bc6cdb2919ebc306fb90b7013348c8b999dfc047cb824c1b0258f583f9796',
  ['pc_people_access_members']: '7771610120fe1164728b497fb2e54a6816ae453ea9f0ef06557ecd7b26c9f1c0',
  ['pc_people_access_parent_assignment']: '247bf0768ba7249df91a7b1abaae53d1e59e93bc659d8d617ccf466bd15541e2',
  ['pc_people_access_roles']: '8e565a0b73ba07a17f7b9ff793c42a0f6df7d029eed05fac5f1c02ca14ec9d39',
  ['pc_staff_task_configure_guard']: '447d43c6ba8e5558744217c297bfcf8585e43a5dec38e1d6ff9e0646c779f0e1',
  ['pc_account_directory_gate']: '4d7414ed15c1ba34632ea60a611e59f697737c9361cd4502723ca30223e715ac',
  ['pc_directory_refresh_member']: 'dd2aeb8ecfe6edf36c5c692b239f6f0176e498019752fa5de424440234c37280',
  ['pc_src_assignments']: 'b38008347a510eb90ef1787d495a2d9aef598463549b7f3c6da61af6fcf0db22',
  ['pc_src_iam_members']: '5c038e045a8b2523391091f9770ebb3192c62ad2c005d53c00a8b37914ad0b65',
  ['pc_src_gpo_rules']: '31e0fd9765278691a096723c0ee146b6afac4b6a978c212d4e73d9357f27fb6a',
  ['pc_src_iam_identities']: '1db2263d7ba002edb4729d9c29e61fc4456bee4713e8a9b1d377fadc60453af7',
  ['pc_src_pd_operations']: '45062ebf31bfd7e8da84650b73c8f8af9685e292abbad197a637556672bdd934',
  ['pc_src_gpo_claims']: 'bb99f84e8a7e66cd9887552495dd1ef09752f8df8fdd23c520ef92ea8f1847cc',
  ['pc_src_pd_memberships']: 'c6239936a75a1ecfa1853b0a069a26a68f9a9e84eb5719fb720459d7bd437a3d',
  ['pc_src_position_policies']: 'd5d494a3180d293af8d67906cce6a26deda6918f37e171395503f36814ff86ce',
  ['pc_src_iam_roles']: '4a034ee1aa091dcfef0d80cd3b476a042e58be0eed8337470e7b1cf49ccbe028',
  ['pc_src_iam_role_revisions']: 'afa1df158931bdd11188b2e308c69b4ebeb42186a1d9bf42017a1ce0474dc5e3',
  ['pc_src_position_jobs']: '5f4f316c040bc5be6ec0b88a89fada815421e1dbbcc6f8532de6fbb01123dc0f',
  ['pc_src_iam_reviews']: '93948da5f6749754e33fa1c7ac9d28091d3135aff108864c0a368b774f9889c7',
  ['pc_guard_assignment_read_head']: '240450e785a4c47ac5bd1fb51a7bc54c9de9290fac17b80769b7f6db1a60cfb8',
  ['pc_guard_actor_scope_base']: '05f6794477d56af58d51b6c81ebf65ec975a01c43b3261558d6a79910e7c1902',
  ['pc_guard_actor_scope_authority']: '7f7c38c484af990c3e047e6c2473d13437739720155b5a1e3a3be6b94693f28a',
  ['pc_guard_messaging_active_account_head']: '62d32f97b3c3353c344f57a31866affedf5eacbf1652d0ccc1c5c93be2c7df63',
  ['pc_guard_social_assignment_head']: 'b8b18ae14a3b947bae0ec80c3c39da0b87028bba1fe3de07c486184c804c3c82',
  ['pc_guard_pms_source_readable_head']: 'febc240950866036438c1f164c1beccc27bc9b11e8d83d6bbb7b6e6cccd80504',
  ['pc_guard_org_channel_assignment']: 'f1da01fbb8f498b19ba40377749356800d634d4f5e547d5ab56c6a0bb103a1cf',
  ['pc_guard_revoked_session_probe']: 'e4083e0f3d6b104864e6fdfc952ed6843f8dc4b36fa3d549a6830431a1c8ad13',
  ['pc_guard_revoked_session_probe_head']: '28a446806026b84650042118aadc915fbf0989d3fed4fe59060d3ee1b9ec3914',
  ['pc_tail_r34_member_version_cast']: '5190c1793ffaed8fd14c979781ee7d3cef883fcd05f4e3d10cad5f5acda0c558',
  ['pc_tail_r34_member_version_plain']: 'f2ad98ba42f861a1fbde3cd0aa1a03414013eaed46561e5e836b5e9d43d5e1b3',
  ['pc_tail_r34_member_version_grant']: '0e0a94e478551bc5f432543beb5fdc2d449d6821f46a05e88619139e276d4c50',
  ['pc_tail_r34_member_version_report']: 'da42b513f9fa635d8bf16f438685922cfef8720868bbb901902be2a4e56586b7',
  ['pc_tail_r34_member_version_interp_head']: '03e3833f414bb75b9bc059ed7bd7180a8cad41bfdb8e7f89381d906c4389a55c',
  ['pc_tail_r35_hr_seat_head']: 'e004ebd5b5532a4b85984a62f8ad48a81aa3460c1ca07701f386135d72cdecf5',
  ['pc_tail_r36_revoked_session_head']: 'a7becb1c19c5c53b30f210e5b690aee231a1cafbcfc1ab5f67d47c2dd896a3f1',
  ['pc_queued_social_assignment_exists']: 'b4714b072198ef83b755f5fb6ab3617ed7e720224842a294244196afe265a080',
  ['pc_queued_social_active_context_exists']: '22c1ec4bc70081e0388234258595b9e10a9220539e97f65687d65351485802f8',
};

const unavailable = (code = 'IDENTITY_CONTROL_READ_UNAVAILABLE', status = 503): never => {
  throw new ApiError(status, code, 'The native identity Control read service is unavailable.');
};
const object = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const text = (value: unknown, max = 512): value is string =>
  typeof value === 'string' && new TextEncoder().encode(value).length <= max;
const slug = (value: unknown): value is string =>
  text(value, 128) && /^[a-z0-9_-]{1,128}$/.test(value);
const sha256 = (value: string) => createHash('sha256').update(value).digest('hex');

export function parseIdentityControlReadConfig(raw: string | undefined): Config {
  if (raw === undefined || raw === '')
    return unavailable('IDENTITY_CONTROL_READ_CONFIG_REQUIRED');
  let value: Record<string, unknown>;
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!object(parsed)) return unavailable('IDENTITY_CONTROL_READ_CONFIG_INVALID');
    value = parsed;
  } catch {
    return unavailable('IDENTITY_CONTROL_READ_CONFIG_INVALID');
  }
  let base: URL, origin: URL;
  try {
    base = new URL(String(value.privateBaseUrl));
    origin = new URL(String(value.origin));
  } catch {
    return unavailable('IDENTITY_CONTROL_READ_CONFIG_INVALID');
  }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !base.port ||
    RESERVED_PORTS.has(port) ||
    (port >= 3200 && port <= 3299) ||
    base.username ||
    base.password ||
    base.origin !== String(value.privateBaseUrl) ||
    origin.protocol !== 'https:' ||
    origin.origin !== String(value.origin) ||
    origin.username ||
    origin.password ||
    !Number.isSafeInteger(value.timeoutMs) ||
    (value.timeoutMs as number) < 250 ||
    (value.timeoutMs as number) > 30_000 ||
    !Array.isArray(value.holdings) ||
    value.holdings.length < 1 ||
    value.holdings.length > 64
  )
    return unavailable('IDENTITY_CONTROL_READ_CONFIG_INVALID');
  const item = value.holdings[0];
  if (!object(item) || !slug(item.holdingSlug)) return unavailable('IDENTITY_CONTROL_READ_CONFIG_INVALID');
  return {
    base: base.origin,
    timeoutMs: value.timeoutMs as number,
    holding: { origin: origin.origin, host: origin.host, holdingSlug: item.holdingSlug },
  };
}

/** Test seam for the native plan oracle. Production always calls the router. */
let testReader: PlanReader | undefined;
export function setIdentityControlReadForTest(reader?: PlanReader) {
  testReader = reader;
}

const validText = (value: unknown): value is string => text(value) && value.length > 0;
const validInt = (value: unknown, positive = false): value is number =>
  Number.isSafeInteger(value) &&
  (value as number) >= (positive ? 1 : 0) &&
  (value as number) <= 9_000_000_000_000_000;
const validBind = (bind: Bind, value: unknown): boolean => {
  if (bind === 'text') return validText(value);
  if (bind === 'int') return validInt(value);
  if (bind === 'positive-int') return validInt(value, true);
  if (bind === 'json') return typeof value === 'string' && value.length > 0 && new TextEncoder().encode(value).length <= 4096;
  if (bind === 'int-or-null') return value === null || validInt(value);
  return value === null || validText(value);
};
const validBinds = (binds: readonly Bind[], values: readonly unknown[]) =>
  values.length === binds.length && values.every((value, index) => validBind(binds[index]!, value));

function check(kind: string, values: readonly unknown[]): readonly (string | number | null)[] {
  const binds = BINDS[kind];
  if (!binds || !validBinds(binds, values))
    return unavailable('IDENTITY_CONTROL_READ_INVALID', 422);
  return values as readonly (string | number | null)[];
}

function verified(plan: unknown, kind: string): ControlReadPlan {
  if (!object(plan) || typeof plan.sql !== 'string' || !Array.isArray(plan.values))
    return unavailable('IDENTITY_CONTROL_READ_RESPONSE_INVALID');
  if (new TextEncoder().encode(plan.sql).length > 1_048_576)
    return unavailable('IDENTITY_CONTROL_READ_RESPONSE_INVALID');
  // The PLAN_SHAS sha256 pin is the integrity boundary: the replied
  // text must match the pinned registry bytes for this kind exactly.
  // No separate head classification is applied.
  if (sha256(plan.sql) !== PLAN_SHAS[kind])
    return unavailable('IDENTITY_CONTROL_READ_RESPONSE_INVALID');
  const binds = BINDS[kind];
  if (!binds || !validBinds(binds, plan.values))
    return unavailable('IDENTITY_CONTROL_READ_RESPONSE_INVALID');
  return {
    sql: plan.sql,
    values: plan.values as readonly (string | number | null)[],
  };
}

/** Plan one registered Control read; execute the reply on the caller's unit. */
export async function planIdentityControlRead(
  kind: string,
  values: readonly unknown[] = [],
  environment: Readonly<Record<string, string | undefined>> = process.env,
): Promise<ControlReadPlan> {
  const bound = check(kind, values);
  if (testReader) return verified(await testReader(kind, bound), kind);
  const config = parseIdentityControlReadConfig(environment[ENV]);
  const body = JSON.stringify({ kind, values: bound });
  if (new TextEncoder().encode(body).length > 8 * 1024)
    return unavailable('IDENTITY_CONTROL_READ_INVALID', 422);
  let response: Response;
  try {
    response = await nativeRequest(
      new URL(
        `/api/v1/holdings/${encodeURIComponent(config.holding.holdingSlug)}/identity-access/control-read-plan`,
        config.base,
      ),
      {
        method: 'POST',
        headers: {
          host: config.holding.host,
          origin: config.holding.origin,
          accept: 'application/json',
          'content-type': 'application/json',
          'cache-control': 'no-cache',
        },
        body,
      },
      config.timeoutMs,
    );
  } catch {
    return unavailable();
  }
  if (response.status !== 200) {
    void response.body?.cancel().catch(() => undefined);
    return unavailable('IDENTITY_CONTROL_READ_FAILED');
  }
  const payload: unknown = await response.json().catch(() => null);
  return verified(object(payload) ? payload.data : undefined, kind);
}

const srcCache = new Map<string, Promise<string>>();
/** Plan one zero-bind owner projection source once; callers splice the
 *  returned bytes into their own supplied statement unchanged. */
export function identitySourceSql(kind: string): Promise<string> {
  let sql = srcCache.get(kind);
  if (!sql) {
    sql = planIdentityControlRead(kind, []).then(plan => plan.sql);
    sql.catch(() => srcCache.delete(kind));
    srcCache.set(kind, sql);
  }
  return sql;
}

/**
 * Plan one registered owner guard and hand it to the unchanged Workflow
 * assertion writer. The descriptor stays a `SqlStatement`, so existing command
 * effect contracts are unchanged; planning and the assertion both run when the
 * caller's unit reaches this effect.
 */
export function planIdentityGuard(
  database: SqlDatabase,
  companyId: string,
  key: string,
  step: string,
  kind: string,
  values: readonly unknown[],
  actor?: Readonly<{ userId?: string; assignmentId?: string }>,
): SqlStatement {
  let context: { holdingId?: string; companyId?: string; userId?: string; assignmentId?: string; db?: SqlDatabase; key?: string; now?: number } | undefined;
  const bound = [...values];
  const planStatement = async (): Promise<SqlStatement> => {
    const plan = await planIdentityControlRead(kind, bound);
    const db = context?.db ?? database;
    const guard = assertionPlan(db, context?.key ?? key, step, plan)
      .withContext({
        ...context,
        db,
        companyId: context?.companyId ?? companyId,
        userId: context?.userId ?? actor?.userId,
        assignmentId: context?.assignmentId ?? actor?.assignmentId,
        key: context?.key ?? key,
        now: context?.now ?? Date.now(),
      });
    return nativeStatement(db, await planNativeWorkflowWrite(guard));
  };
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => planStatement().then(statement => statement.run());
  const descriptor = {
    __nativeWrite: true as const,
    __nativeGuard: true as const,
    kind,
    values: bound,
    bind(...extra: unknown[]) {
      bound.push(...extra);
      return descriptor;
    },
    withContext(next: { holdingId?: string; companyId?: string; userId?: string; assignmentId?: string; db?: SqlDatabase; key?: string; now?: number }) { context = { ...context, ...next }; return descriptor; },
    planStatement,
    async run<T = Record<string, unknown>>() {
      return (await execute()) as SqlResult<T>;
    },
    async first<T = Record<string, unknown>>() {
      await execute();
      return null as T | null;
    },
    async all<T = Record<string, unknown>>() {
      return (await execute()) as unknown as SqlResult<T>;
    },
    async raw<T = unknown[]>() {
      return [] as T[];
    },
  };
  return descriptor as unknown as SqlStatement;
}

/** Plan one registered lock/read lazily and hand the caller a normal statement
 * descriptor. The plan and the statement both run on the caller's open unit.
 * Caller-unit flushes supply `{companyId, db, key, now}` through withContext;
 * forward it to the Workflow assertion so it executes on that unit instead of
 * the separate holding wave3-execute transaction. Without a caller context
 * the inner descriptor is left untouched and keeps that fallback, including
 * its error mapping. */
export function planIdentityAssertion(
  database: SqlDatabase,
  key: string,
  step: string,
  kind: string,
  values: readonly unknown[],
  actor?: Readonly<{ userId?: string; assignmentId?: string }>,
): SqlStatement {
  let context: { holdingId?: string; companyId?: string; userId?: string; assignmentId?: string; db?: SqlDatabase; key?: string; now?: number } | undefined;
  const bound = [...values];
  const planStatement = async (): Promise<SqlStatement> => {
    const plan = await planIdentityControlRead(kind, bound);
    const db = context?.db ?? database;
    const guard = assertionPlan(db, context?.key ?? key, step, plan).withContext({
      ...context,
      db,
      companyId: context?.companyId ?? '',
      userId: context?.userId ?? actor?.userId,
      assignmentId: context?.assignmentId ?? actor?.assignmentId,
      key: context?.key ?? key,
      now: context?.now ?? Date.now(),
    });
    return nativeStatement(db, await planNativeWorkflowWrite(guard));
  };
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const plan = await planIdentityControlRead(kind, bound);
    const guard = assertionPlan(context?.db ?? database, context?.key ?? key, step, plan);
    if (!context && !actor) return guard.run();
    return guard.withContext({
      ...context,
      db: context?.db ?? database,
      userId: context?.userId ?? actor?.userId,
      assignmentId: context?.assignmentId ?? actor?.assignmentId,
      key: context?.key ?? key,
      now: context?.now ?? Date.now(),
    }).run();
  };
  const descriptor = {
    __nativeWrite: true as const,
    __nativeGuard: true as const,
    kind,
    values: bound,
    bind(...extra: unknown[]) { bound.push(...extra); return descriptor; },
    withContext(next: { holdingId?: string; companyId?: string; userId?: string; assignmentId?: string; db?: SqlDatabase; key?: string; now?: number }) { context = { ...context, ...next }; return descriptor; },
    planStatement,
    run() { return execute(); },
    async first() { await execute(); return null; },
    async all() { return execute() as unknown as SqlResult; },
    async raw() { return [] as unknown[]; },
  };
  return descriptor as unknown as SqlStatement;
}
export function planIdentityStatement(
  database: SqlDatabase,
  kind: string,
  values: readonly unknown[],
): SqlStatement {
  const bound = [...values];
  const statement = async () =>
    nativeStatement(database, await planIdentityControlRead(kind, bound));
  const sql: SqlStatement & { planStatement: typeof statement } = {
    bind(...extra: unknown[]) {
      bound.push(...extra);
      return sql;
    },
    planStatement: statement,
    async run<T = Record<string, unknown>>() {
      return (await statement()).run<T>();
    },
    async first<T = Record<string, unknown>>(column?: string) {
      return (await statement()).first<T>(column);
    },
    async all<T = Record<string, unknown>>() {
      return (await statement()).all<T>();
    },
    async raw<T = unknown[]>() {
      return (await statement()).raw<T>();
    },
  };
  return sql;
}

