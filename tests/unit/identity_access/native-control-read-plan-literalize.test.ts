import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');

// Lane 587 (literalize-first): the three largest prod consumers of the
// native-control-read-plan bridge now pass kind string literals directly,
// so every kind const whose only prod consumer was one of them (or which
// already had no prod consumer) is deleted from the bridge. The bridge
// BINDS/PLAN_SHAS tables keep the same entries under literal keys.
//
// Lane 594 (literalize-first, round 2): the next-largest sole-consumer
// prod files with no test importer/mention were literalized the same way
// (59 consts across 19 files), including PC_USER_ID_NAME_EMAIL_JSON via
// its only prod consumer (member-directory) and PC_USER_ID_NAME_JSON via
// both of its consumers. PC_SAME_PERSON_QUERY stayed exported then; lane 608
// below takes it across all four prod consumers. Values are pinned explicitly
// because several literals differ from the lowercased const name (the
// pc_exec_*_evidence_* consts map to pc_exec_*_<holdings> literals).
const DELETED = [
  'PC_EXEC_ACTIVE_METRIC_BRANCH_BRANCH', 'PC_EXEC_ACTIVE_METRIC_BRANCH_DEPARTMENT', 'PC_EXEC_ACTIVE_METRIC_BRANCH_HOLDING',
  'PC_EXEC_ACTIVE_METRIC_DEFAULT_BRANCH', 'PC_EXEC_ACTIVE_METRIC_DEFAULT_DEPARTMENT', 'PC_EXEC_ACTIVE_METRIC_DEFAULT_HOLDING',
  'PC_EXEC_ACTIVE_METRIC_DEPARTMENT_BRANCH', 'PC_EXEC_ACTIVE_METRIC_DEPARTMENT_DEPARTMENT', 'PC_EXEC_ACTIVE_METRIC_DEPARTMENT_HOLDING',
  'PC_EXEC_ACTIVE_METRIC_STATUS_BRANCH', 'PC_EXEC_ACTIVE_METRIC_STATUS_DEPARTMENT', 'PC_EXEC_ACTIVE_METRIC_STATUS_HOLDING',
  'PC_EXEC_PENDING_METRIC_BRANCH_BRANCH', 'PC_EXEC_PENDING_METRIC_BRANCH_DEPARTMENT', 'PC_EXEC_PENDING_METRIC_BRANCH_HOLDING',
  'PC_EXEC_PENDING_METRIC_DEFAULT_BRANCH', 'PC_EXEC_PENDING_METRIC_DEFAULT_DEPARTMENT', 'PC_EXEC_PENDING_METRIC_DEFAULT_HOLDING',
  'PC_EXEC_PENDING_METRIC_DEPARTMENT_BRANCH', 'PC_EXEC_PENDING_METRIC_DEPARTMENT_DEPARTMENT', 'PC_EXEC_PENDING_METRIC_DEPARTMENT_HOLDING',
  'PC_EXEC_PENDING_METRIC_STATUS_BRANCH', 'PC_EXEC_PENDING_METRIC_STATUS_DEPARTMENT', 'PC_EXEC_PENDING_METRIC_STATUS_HOLDING',
  'PC_ADMIN_LOCK_COMPANY', 'PC_ADMIN_LOCK_PLATFORM', 'PC_ASSIGNMENT_LOCK_COMPANY', 'PC_ASSIGNMENT_LOCK_PLATFORM',
  'PC_BRANCH_COVERS_REVIEW', 'PC_EMERGENCY_MEMBER_PAIR', 'PC_INDEPENDENT_REVIEW_LOCK',
  'PC_INVALIDATE_ROLE_COMPANY', 'PC_INVALIDATE_ROLE_PLATFORM', 'PC_PROPOSER_AUTHORITY_COMPANY', 'PC_PROPOSER_AUTHORITY_PLATFORM',
  'PC_RECOVERY_ADMIN_COMPANY', 'PC_RECOVERY_ADMIN_PLATFORM', 'PC_REVIEWER_AFFECTED_COMPANY', 'PC_REVIEWER_AFFECTED_PLATFORM',
  'PC_REVOKE_ASSIGNMENT_COMPANY', 'PC_REVOKE_ASSIGNMENT_PLATFORM', 'PC_ROLE_ALLOWS_ALLOWED', 'PC_ROLE_LOCK', 'PC_USER_ID_ATTRIBUTE',
  'PC_ASSIGNMENT_ACTIVE_PROBE', 'PC_CAMPAIGN_ITEMS_JSON', 'PC_IAM_ASSIGNMENTS_COMPANY', 'PC_IAM_ASSIGNMENTS_PLATFORM',
  'PC_IAM_ASSIGNMENTS_SCOPED', 'PC_IAM_AUDIT_FEED', 'PC_IAM_MAPPINGS_ALL', 'PC_IAM_MAPPINGS_SCOPED',
  'PC_IAM_MIGRATIONS_PAGE', 'PC_IAM_RECENT_AUDIT', 'PC_IAM_REVIEWS_PLATFORM', 'PC_IAM_REVIEWS_SCOPED',
  'PC_IAM_SERVICE_NODES', 'PC_MFA_ENABLED', 'PC_REVIEW_CAMPAIGN_PAGE',
  'PC_PAYROLL_CANCELLATION_GRANT_GUARD', 'PC_UM_ATTACHMENT_COMPANIES', 'PC_COMMERCIAL_SESSION_BINDING',
  'PC_COMMERCIAL_PROVIDER_SELECTION', 'PC_COMMERCIAL_CURRENT_AUTHORITY', 'PC_PAYROLL_CANCELLATION_LOCK',
  'PC_SAVEPOINT_PROVIDER_CONTEXT', 'PC_RELEASE_SAVEPOINT_PROVIDER_CONTEXT', 'PC_ROLLBACK_TO_SAVEPOINT_PROVIDER_CONTEXT',
] as const;

describe('native-control-read-plan literalize-first cutover (lane 587)', () => {
  test('deleted kind consts are absent from the bridge and their tables carry literal keys', () => {
    const bridge = read('adapters/native-control-read-plan.ts');
    for (const name of DELETED) {
      expect(bridge, name).not.toMatch(new RegExp(`const ${name} =`));
      expect(bridge.split(`['${name.toLowerCase()}']:`).length - 1, name).toBe(2);
    }
  });

  test('the three largest consumers pass literals and import no kind consts', () => {
    const exec = read('adapters/executive-metric-projections.ts');
    expect(exec).toContain('"pc_exec_active_metric_default_holding"');
    expect(exec).toContain('"pc_exec_pending_metric_status_department"');
    expect(exec).not.toMatch(/\bPC_EXEC_(ACTIVE|PENDING)_METRIC_[A-Z_]+\b/);
    const service = read('adapters/iam-service.ts');
    expect(service).toContain('"pc_assignment_lock_company"');
    expect(service).toContain('"pc_role_allows_allowed"');
    expect(service).toContain('"pc_same_person_query"');
    const reads = read('adapters/iam-service-reads.ts');
    expect(reads).toContain("'pc_iam_migrations_page'");
    expect(reads).toContain("'pc_mfa_enabled'");
    expect(reads).toContain("'pc_user_id_name_email_json'");
    for (const src of [exec, service, reads])
      expect(src).not.toMatch(/planIdentityControlRead\(\[/);
  });

});

// Lane 594 pins: const name -> literal kind value (explicit, not lowercased).
const DELETED_594: Readonly<Record<string, string>> = {
  PC_ATTACHMENT_ASSIGNMENT_SHARE: 'pc_attachment_assignment_share',
  PC_ATTACHMENT_MIGRATION_VERSION_STEP: 'pc_attachment_migration_version_step',
  PC_ATTACHMENT_REVIEW_VERSION_STEP: 'pc_attachment_review_version_step',
  PC_ATTACHMENT_WORKSPACE_LOCK: 'pc_attachment_workspace_lock',
  PC_EXECUTIVE_ACTIVE_GRANT: 'pc_executive_active_grant',
  PC_EXECUTIVE_CONNECTION_SELECTED_GRANT: 'pc_executive_connection_selected_grant',
  PC_EXEC_ACTIVE_CONTEXT_ASSIGNMENTS_JSON: 'pc_exec_active_context_assignments_json',
  PC_EXEC_ACTIVE_EVIDENCE_BRANCH: 'pc_exec_active_branch',
  PC_EXEC_ACTIVE_EVIDENCE_DEPARTMENT: 'pc_exec_active_department',
  PC_EXEC_ACTIVE_EVIDENCE_HOLDING: 'pc_exec_active_holding',
  PC_EXEC_ACTIVE_EVIDENCE_SEARCH: 'pc_exec_active_evidence_search',
  PC_EXEC_PENDING_EVIDENCE_BRANCH: 'pc_exec_pending_branch',
  PC_EXEC_PENDING_EVIDENCE_DEPARTMENT: 'pc_exec_pending_department',
  PC_EXEC_PENDING_EVIDENCE_HOLDING: 'pc_exec_pending_holding',
  PC_EXEC_PENDING_EVIDENCE_SEARCH: 'pc_exec_pending_evidence_search',
  PC_EXEC_RECIPIENT_ACTIVE_CONTEXTS: 'pc_exec_recipient_active_contexts',
  PC_EXEC_RECIPIENT_CONTEXT: 'pc_exec_recipient_context',
  PC_EXEC_RECIPIENT_PREVIEW_ASSIGNMENTS: 'pc_exec_recipient_preview_assignments',
  PC_EXEC_REPORT_TARGET_GUARD: 'pc_exec_report_target_guard',
  PC_FINANCE_ATTACHMENT_MIGRATION_GUARD: 'pc_finance_attachment_migration_guard',
  PC_FINANCE_ATTACHMENT_MIGRATION_VERSION: 'pc_finance_attachment_migration_version',
  PC_FINANCE_ATTACHMENT_REVIEW_GUARD: 'pc_finance_attachment_review_guard',
  PC_FINANCE_ATTACHMENT_REVIEW_VERSION: 'pc_finance_attachment_review_version',
  PC_FINANCE_DELEGATED_ASSIGNMENT: 'pc_finance_delegated_assignment',
  PC_FINANCE_DUE_ASSIGNMENT: 'pc_finance_due_assignment',
  PC_FINANCE_SETUP_CANDIDATES: 'pc_finance_setup_candidates',
  PC_FINANCE_SETUP_INDEPENDENT: 'pc_finance_setup_independent',
  PC_HR_APPOINTMENT_GUARD: 'pc_hr_appointment_guard',
  PC_IAM_AUTHORITY_COMPANY: 'pc_iam_authority_company',
  PC_IAM_AUTHORITY_PLATFORM: 'pc_iam_authority_platform',
  PC_IAM_CURRENT_AUTHORITY_GUARD: 'pc_iam_current_authority_guard',
  PC_IAM_PUBLISHED_ROLE: 'pc_iam_published_role',
  PC_IAM_ROLES_JSON: 'pc_iam_roles_json',
  PC_LOCK_IAM_PERMISSIONS_SHARE: 'pc_lock_iam_permissions_share',
  PC_MEMBER_DIRECTORY_MEMBER_IDS: 'pc_member_directory_member_ids',
  PC_MESSAGING_PEOPLE: 'pc_messaging_people',
  PC_MESSAGING_PEOPLE_TEAM: 'pc_messaging_people_team',
  PC_MY_ACCESS_ASSIGNMENTS: 'pc_my_access_assignments',
  PC_OPERATIONS_EXCEPTIONS_GUARD: 'pc_operations_exceptions_guard',
  PC_OPERATIONS_REVIEW_AUTHORITY_GUARD: 'pc_operations_review_authority_guard',
  PC_OPERATIONS_WORKSPACE_CANDIDATES: 'pc_operations_workspace_candidates',
  PC_PEOPLE_ACCESS_HIERARCHIES: 'pc_people_access_hierarchies',
  PC_PEOPLE_ACCESS_IDENTITIES: 'pc_people_access_identities',
  PC_PLATFORM_SELF_ASSIGNMENTS: 'pc_platform_self_assignments',
  PC_PRIVATE_FILE_DENIAL_IMAGE: 'pc_private_file_denial_image',
  PC_PUSH_SESSION_EXISTS: 'pc_push_session_exists',
  PC_PUSH_SESSION_GUARD: 'pc_push_session_guard',
  PC_SSO_CENTRAL_BINDING: 'pc_sso_central_binding',
  PC_SSO_PARENT_SESSION: 'pc_sso_parent_session',
  PC_SYSTEM_EVIDENCE_LOCK_IAM_MIGRATION: 'pc_system_evidence_lock_iam_migration',
  PC_SYSTEM_EVIDENCE_LOCK_IAM_REVIEW: 'pc_system_evidence_lock_iam_review',
  PC_SYSTEM_EVIDENCE_LOCK_PEOPLE_PROVISION_OPERATION: 'pc_system_evidence_lock_people_provision_operation',
  PC_SYSTEM_EVIDENCE_UPDATE_IAM_MIGRATION: 'pc_system_evidence_update_iam_migration',
  PC_SYSTEM_EVIDENCE_UPDATE_IAM_REVIEW: 'pc_system_evidence_update_iam_review',
  PC_SYSTEM_EVIDENCE_UPDATE_PEOPLE_PROVISION_OPERATION: 'pc_system_evidence_update_people_provision_operation',
  PC_USER_ID_NAME_EMAIL_JSON: 'pc_user_id_name_email_json',
  PC_USER_ID_NAME_JSON: 'pc_user_id_name_json',
  PC_WORKFLOW_ROLE_POOLS: 'pc_workflow_role_pools',
  PC_WORKFLOW_ROLE_USERS: 'pc_workflow_role_users',
};

// One representative literal pin per literalized consumer file (lane 594).
const CONSUMER_LITERALS_594 = [
  ['adapters/executive-main-evidence-sources.ts', "'pc_exec_active_holding'"],
  ['adapters/calendar-appointments-facts.ts', "'pc_user_id_name_json'"],
  ['adapters/system-evidence-targets.ts', "'pc_system_evidence_lock_iam_review'"],
  ['adapters/iam-store.ts', "'pc_iam_roles_json'"],
  ['adapters/attachments-finance-facts.ts', "'pc_finance_attachment_review_version'"],
  ['adapters/executive-report-sources.ts', "'pc_exec_recipient_context'"],
  ['adapters/operations-operations-exceptions-facts.ts', "'pc_operations_workspace_candidates'"],
  ['adapters/member-directory.ts', "'pc_user_id_name_email_json'"],
  ['adapters/workflow-role-facts.ts', "'pc_workflow_role_pools'"],
  ['adapters/product-sso-store.ts', "'pc_sso_central_binding'"],
  ['adapters/people-access-facts.ts', "'pc_people_access_identities'"],
  ['adapters/native-private-file-denial-authority.ts', "'pc_private_file_denial_image'"],
  ['adapters/native-private-file-denial-authority.ts', "'pc_lock_iam_permissions_share'"],
  ['adapters/iam-my-access.ts', "'pc_platform_self_assignments'"],
  ['adapters/finance-setup-sources.ts', "'pc_finance_setup_candidates'"],
  ['adapters/finance-delegation.ts', "'pc_finance_delegated_assignment'"],
  ['adapters/executive-connection-facts.ts', "'pc_executive_active_grant'"],
  ['adapters/collaboration-push-session.ts', "'pc_push_session_guard'"],
  ['adapters/collaboration-messaging-authorization.ts', "'pc_messaging_people_team'"],
  ['adapters/attachments-service-facts.ts', "'pc_attachment_workspace_lock'"],
] as const;

describe('native-control-read-plan literalize-first cutover (lane 594)', () => {
  test('deleted kind consts are absent from the bridge and their tables carry literal keys', () => {
    const bridge = read('adapters/native-control-read-plan.ts');
    for (const [name, literal] of Object.entries(DELETED_594)) {
      expect(bridge, name).not.toMatch(new RegExp(`const ${name} =`));
      expect(bridge.split(`['${literal}']:`).length - 1, name).toBe(2);
    }
  });

  test('the lane-594 consumers pass literals and reference no deleted const', () => {
    for (const [rel, literal] of CONSUMER_LITERALS_594) {
      expect(read(rel), rel).toContain(literal);
    }
    const files = [...new Set(CONSUMER_LITERALS_594.map(([rel]) => rel))];
    for (const rel of files) {
      const src = read(rel);
      for (const name of Object.keys(DELETED_594)) {
        expect(src, `${rel}:${name}`).not.toMatch(new RegExp(`\\b${name}\\b`));
      }
    }
  });

});

// Lane 608 pins: const name -> literal kind value. Full-file literalize of
// directory-operation-preview, workflow-command-authority,
// project-worker-startup-subject and queued-command-authority (skipped by
// lane 594 for test importers/read-tail source pins; those test pins are
// literalized too), the next sole-consumer files (people-access,
// operations-staff-policy-facts, workflow-approvals-facts,
// payroll-owner-facts, beta-invitation-sources, access-diagnosis), and
// PC_SAME_PERSON_QUERY across its four prod consumers (iam-api,
// people-lifecycle-facts, iam-migrations, iam-grant-transaction).
const DELETED_608: Readonly<Record<string, string>> = {
  PC_DIRECTORY_AFFECTED_PEOPLE: 'pc_directory_affected_people',
  PC_DIRECTORY_AFFECTED_POSITIONS: 'pc_directory_affected_positions',
  PC_DIRECTORY_COMPANY_NAMES: 'pc_directory_company_names',
  PC_DIRECTORY_IDENTITY_LINKS: 'pc_directory_identity_links',
  PC_DIRECTORY_MEMBERSHIP_CLAIMS: 'pc_directory_membership_claims',
  PC_DIRECTORY_PREVIEW_COMPANIES: 'pc_directory_preview_companies',
  PC_DIRECTORY_PREVIEW_CONNECTION: 'pc_directory_preview_connection',
  PC_DIRECTORY_PREVIEW_LIFECYCLE: 'pc_directory_preview_lifecycle',
  PC_DIRECTORY_PREVIEW_PROTECTED_ACCOUNT: 'pc_directory_preview_protected_account',
  PC_DIRECTORY_PREVIEW_RELATED_CONNECTIONS: 'pc_directory_preview_related_connections',
  PC_DIRECTORY_PREVIEW_VERIFIED_ACCOUNT: 'pc_directory_preview_verified_account',
  PC_DIRECTORY_STATE: 'pc_directory_state',
  PC_DIRECTORY_STATE_LOCK: 'pc_directory_state_lock',
  PC_ASSIGNMENT_SHARE: 'pc_assignment_share',
  PC_WORKFLOW_ACTIVE_CONTEXT: 'pc_workflow_active_context',
  PC_WORKFLOW_ACTIVE_CONTEXT_LOCK: 'pc_workflow_active_context_lock',
  PC_WORKFLOW_ACTIVE_GRANT: 'pc_workflow_active_grant',
  PC_WORKFLOW_ASSIGNMENT_GUARD: 'pc_workflow_assignment_guard',
  PC_WORKFLOW_ASSIGNMENT_VERSION_GUARD: 'pc_workflow_assignment_version_guard',
  PC_WORKFLOW_CONTEXT_GUARD: 'pc_workflow_context_guard',
  PC_USER_EXTENDED_NAME_EMAIL: 'pc_user_extended_name_email',
  PC_WORKER_STARTUP_EVIDENCE: 'pc_worker_startup_evidence',
  PC_WORKER_STARTUP_JOB_AUTHORITY: 'pc_worker_startup_job_authority',
  PC_WORKER_STARTUP_LINKAGE: 'pc_worker_startup_linkage',
  PC_WORKER_STARTUP_MEMBERS: 'pc_worker_startup_members',
  PC_WORKER_STARTUP_RETAINED: 'pc_worker_startup_retained',
  PC_WORKER_STARTUP_SUBJECTS: 'pc_worker_startup_subjects',
  PC_WORKER_STARTUP_SUBJECT_OPTIONS: 'pc_worker_startup_subject_options',
  PC_LOCK_QUEUED_AUTHORITY_SHARE: 'pc_lock_queued_authority_share',
  PC_QUEUED_ACCOUNT_AUTHORITY: 'pc_queued_account_authority',
  PC_QUEUED_ACCOUNT_AUTHORITY_CONTEXT: 'pc_queued_account_authority_context',
  PC_QUEUED_ACCOUNT_CONTEXT_HR: 'pc_queued_account_context_hr',
  PC_QUEUED_ACCOUNT_HR: 'pc_queued_account_hr',
  PC_QUEUED_ASSIGNMENT_VERSION: 'pc_queued_assignment_version',
  PC_QUEUED_PERMISSION_AUTHORITY: 'pc_queued_permission_authority',
  PC_PEOPLE_ACCESS_ASSIGNMENTS: 'pc_people_access_assignments',
  PC_PEOPLE_ACCESS_EXTERNAL_ORGS: 'pc_people_access_external_orgs',
  PC_PEOPLE_ACCESS_EXTERNAL_SUBJECTS: 'pc_people_access_external_subjects',
  PC_PEOPLE_ACCESS_EXTERNAL_TEAMS: 'pc_people_access_external_teams',
  PC_PEOPLE_ACCESS_INTERNAL_SUBJECTS: 'pc_people_access_internal_subjects',
  PC_PEOPLE_ACCESS_MEMBERS: 'pc_people_access_members',
  PC_PEOPLE_ACCESS_PARENT_ASSIGNMENT: 'pc_people_access_parent_assignment',
  PC_PEOPLE_ACCESS_ROLES: 'pc_people_access_roles',
  PC_USER_IDS_NAME_EMAIL_JSON: 'pc_user_ids_name_email_json',
  PC_ELIGIBLE_ROLE_USERS: 'pc_eligible_role_users',
  PC_STAFF_ACTIVE_PERSON: 'pc_staff_active_person',
  PC_STAFF_COMPANY_AUTHORITY: 'pc_staff_company_authority',
  PC_STAFF_COMPANY_AUTHORITY_GUARD: 'pc_staff_company_authority_guard',
  PC_STAFF_PERSON_ASSIGNMENT_GUARD: 'pc_staff_person_assignment_guard',
  PC_STAFF_REQUEST_ROUTE: 'pc_staff_request_route',
  PC_ACTIVE_DECISION_ROLE_GUARD: 'pc_active_decision_role_guard',
  PC_APPROVAL_OVERRIDE_AUTHORITY: 'pc_approval_override_authority',
  PC_APPROVAL_OVERRIDE_CURRENT: 'pc_approval_override_current',
  PC_APPROVAL_SCOPED_ROLE: 'pc_approval_scoped_role',
  PC_ASSIGNMENT_WORKFLOW_APPROVER: 'pc_assignment_workflow_approver',
  PC_PAYROLL_ADVANCE_ALERT_TARGET: 'pc_payroll_advance_alert_target',
  PC_PAYROLL_BATCH_REVIEW: 'pc_payroll_batch_review',
  PC_PAYROLL_CORRECTION_ALERT_TARGET: 'pc_payroll_correction_alert_target',
  PC_PAYROLL_MAPPING_REVIEW: 'pc_payroll_mapping_review',
  PC_PAYROLL_RUN_REVIEW: 'pc_payroll_run_review',
  PC_BETA_ACCEPTED_ASSIGNMENT: 'pc_beta_accepted_assignment',
  PC_BETA_INVITER_GUARD: 'pc_beta_inviter_guard',
  PC_BETA_REVIEWED_INVITATION: 'pc_beta_reviewed_invitation',
  PC_BETA_REVIEWED_PARENT_GUARD: 'pc_beta_reviewed_parent_guard',
  PC_BETA_REVIEWED_ROLE_GUARD: 'pc_beta_reviewed_role_guard',
  PC_ACCESS_DIAGNOSIS_NODE: 'pc_access_diagnosis_node',
  PC_ACCESS_DIAGNOSIS_PARENT: 'pc_access_diagnosis_parent',
  PC_DIAGNOSIS_ASSIGNMENTS: 'pc_diagnosis_assignments',
  PC_DIAGNOSIS_MEMBER_PROBE: 'pc_diagnosis_member_probe',
  PC_DIAGNOSIS_PLATFORM_ASSIGNMENTS: 'pc_diagnosis_platform_assignments',
  PC_SAME_PERSON_QUERY: 'pc_same_person_query',
};

const CONSUMER_LITERALS_608 = [
  ['adapters/directory-operation-preview.ts', "'pc_directory_identity_links'"],
  ['adapters/workflow-command-authority.ts', "'pc_assignment_share'"],
  ['adapters/project-worker-startup-subject.ts', "'pc_worker_startup_members'"],
  ['adapters/queued-command-authority.ts', "'pc_queued_assignment_version'"],
  ['adapters/people-access.ts', "'pc_people_access_assignments'"],
  ['adapters/operations-staff-policy-facts.ts', "'pc_staff_company_authority'"],
  ['adapters/workflow-approvals-facts.ts', "'pc_assignment_workflow_approver'"],
  ['adapters/payroll-owner-facts.ts', "'pc_payroll_batch_review'"],
  ['adapters/beta-invitation-sources.ts', "'pc_beta_accepted_assignment'"],
  ['adapters/access-diagnosis.ts', "'pc_diagnosis_assignments'"],
  ['adapters/iam-api.ts', "'pc_same_person_query'"],
  ['adapters/people-lifecycle-facts.ts', "'pc_same_person_query'"],
  ['adapters/iam-grant-transaction.ts', "'pc_same_person_query'"],
] as const;

const FULL_FILES_608 = [
  'adapters/directory-operation-preview.ts',
  'adapters/workflow-command-authority.ts',
  'adapters/project-worker-startup-subject.ts',
  'adapters/queued-command-authority.ts',
  'adapters/people-access.ts',
  'adapters/operations-staff-policy-facts.ts',
  'adapters/workflow-approvals-facts.ts',
  'adapters/payroll-owner-facts.ts',
  'adapters/beta-invitation-sources.ts',
  'adapters/access-diagnosis.ts',
] as const;

describe('native-control-read-plan literalize-first cutover (lane 608)', () => {
  test('deleted kind consts are absent from the bridge and their tables carry literal keys', () => {
    const bridge = read('adapters/native-control-read-plan.ts');
    for (const [name, literal] of Object.entries(DELETED_608)) {
      expect(bridge, name).not.toMatch(new RegExp(`const ${name} =`));
      expect(bridge.split(`['${literal}']:`).length - 1, name).toBe(2);
    }
  });

  test('the lane-608 consumers pass literals and reference no deleted const', () => {
    for (const [rel, literal] of CONSUMER_LITERALS_608) {
      expect(read(rel), rel).toContain(literal);
    }
    for (const rel of FULL_FILES_608) {
      const src = read(rel);
      for (const name of Object.keys(DELETED_608)) {
        expect(src, `${rel}:${name}`).not.toMatch(new RegExp(`\\b${name}\\b`));
      }
    }
    for (const rel of ['adapters/iam-api.ts', 'adapters/people-lifecycle-facts.ts', 'adapters/iam-grant-transaction.ts']) {
      expect(read(rel), rel).not.toMatch(/\bPC_SAME_PERSON_QUERY\b/);
    }
  });

});

// Lane 621 pins: const name -> literal kind value. Path-resolved census of
// the 166 bridge consts found 158 sole-prod-consumer, 8 multi-consumer and
// 0 zero-prod consts. This round literalizes every sole const with no
// test mention or importer (tests/**/*.ts) in a file not taken by lanes
// 587/594/608 (including lane 608 PC_SAME_PERSON_QUERY partials):
// 52 consts across 42 files. The 8 multi-consumer consts are not taken
// here (each has a prod consumer and a test mention); lane 631 below
// literalizes all of them and deletes them.
const DELETED_621: Readonly<Record<string, string>> = {
  PC_ACCESS_REVIEW_ALERT_AUTHORITY: 'pc_access_review_alert_authority',
  PC_ACCOUNT_AUTHORITY_SNAPSHOT: 'pc_account_authority_snapshot',
  PC_ACTIVE_HOLDING_PROFILE_MEMBER: 'pc_active_holding_profile_member',
  PC_ACTIVE_RECIPIENTS_JSON: 'pc_active_recipients_json',
  PC_AGENT_ASSIGNMENT_PROBE: 'pc_agent_assignment_probe',
  PC_ASSIGNMENT_VERSION_BY_COMPANY_USER: 'pc_assignment_version_by_company_user',
  PC_ATTACHMENT_READ_LOCKS: 'pc_attachment_read_locks',
  PC_BETA_ACCESS_POLICY: 'pc_beta_access_policy',
  PC_CALENDAR_COMMAND_AUTHORITY: 'pc_calendar_command_authority',
  PC_CALENDAR_SAME_PERSON: 'pc_calendar_same_person',
  PC_CAPTURE_JOB_ASSIGNMENT_VERSION: 'pc_capture_job_assignment_version',
  PC_COLLABORATION_HOME_PERSON_GUARD: 'pc_collaboration_home_person_guard',
  PC_COLLAB_TEXT_MENTION_ACCOUNTS: 'pc_collab_text_mention_accounts',
  PC_COMMERCIAL_SEAT_CANDIDATES: 'pc_commercial_seat_candidates',
  PC_CURRENT_ASSIGNMENT_POLICY: 'pc_current_assignment_policy',
  PC_DEVICE_ACTIVE_SESSION: 'pc_device_active_session',
  PC_DIRECTORY_ASSIGNMENT_FACTS: 'pc_directory_assignment_facts',
  PC_DIRECTORY_FIELD_IDENTITIES: 'pc_directory_field_identities',
  PC_DIRECTORY_FIELD_STATE: 'pc_directory_field_state',
  PC_DIRECTORY_MAPPING_PREVIEW: 'pc_directory_mapping_preview',
  PC_DIRECTORY_PERSON_ASSIGNMENTS: 'pc_directory_person_assignments',
  PC_EMPLOYEE_REQUEST_ACT_ON: 'pc_employee_request_act_on',
  PC_EXECUTIVE_CURRENT_AUTHORITY: 'pc_executive_current_authority',
  PC_FLOW_ROUTING_MEMBERS: 'pc_flow_routing_members',
  PC_IAM_AUTH_DIRECTORY_IDENTITY: 'pc_iam_auth_directory_identity',
  PC_INBOX_ACTIVE_FANOUT: 'pc_inbox_active_fanout',
  PC_INBOX_AUDIENCE_RECIPIENTS: 'pc_inbox_audience_recipients',
  PC_INVITATION_REVIEW_STATUS: 'pc_invitation_review_status',
  PC_LEGAL_AI_AFTER_GENERATION: 'pc_legal_ai_after_generation',
  PC_LEGAL_AI_ASSIGNMENT: 'pc_legal_ai_assignment',
  PC_LEGAL_AI_LEASE: 'pc_legal_ai_lease',
  PC_LEGAL_EVIDENCE_SAME_PERSON: 'pc_legal_evidence_same_person',
  PC_LEGAL_PEOPLE_SOURCE: 'pc_legal_people_source',
  PC_LOCK_IAM_REVIEWS_SHARE: 'pc_lock_iam_reviews_share',
  PC_LOCK_SSO_BINDINGS_SHARE: 'pc_lock_sso_bindings_share',
  PC_MANAGE_ERPX_GRANTS: 'pc_manage_erpx_grants',
  PC_ORGANIZATION_CHANGE_ASSIGNMENT_ACTIVE: 'pc_organization_change_assignment_active',
  PC_PAYROLL_ACTIVE_GRANT: 'pc_payroll_active_grant',
  PC_PAYROLL_RECOVERY_GRANT_GUARD: 'pc_payroll_recovery_grant_guard',
  PC_PEOPLE_DIRECTORY_MEMBER_LINK_GUARD: 'pc_people_directory_member_link_guard',
  PC_PLATFORM_ASSIGNMENT_SHARE: 'pc_platform_assignment_share',
  PC_PLATFORM_CONTEXT_ASSIGNMENTS: 'pc_platform_context_assignments',
  PC_PMS_ASSIGNEE_SCOPE: 'pc_pms_assignee_scope',
  PC_PRINCIPAL_DISPLAY_IDS: 'pc_principal_display_ids',
  PC_PRINCIPAL_SEARCH_PEOPLE: 'pc_principal_search_people',
  PC_PRIVATE_START_SESSION_EMAIL: 'pc_private_start_session_email',
  PC_RECORDS_ASSIGNMENT_EXISTS: 'pc_records_assignment_exists',
  PC_RETIREMENT_CLEARANCE_OWNERS: 'pc_retirement_clearance_owners',
  PC_RETIREMENT_DIRECTORY_EVIDENCE: 'pc_retirement_directory_evidence',
  PC_SAME_PERSON_PROBE: 'pc_same_person_probe',
  PC_STAFF_TASK_CONFIGURE_GUARD: 'pc_staff_task_configure_guard',
  PC_USER_ID_NAME_EMAIL_NAMES: 'pc_user_id_name_email_names',
};

const CONSUMER_LITERALS_621 = [
  ['adapters/account-access.ts', "'pc_assignment_version_by_company_user'"],
  ['adapters/account-authority-snapshot.ts', "'pc_account_authority_snapshot'"],
  ['adapters/attachment-read-sources.ts', "'pc_attachment_read_locks'"],
  ['adapters/attachments-policy-facts.ts', "'pc_current_assignment_policy'"],
  ['adapters/authorization.ts', "'pc_manage_erpx_grants'"],
  ['adapters/beta-access.ts', "'pc_beta_access_policy'"],
  ['adapters/calendar-commands-facts.ts', "'pc_calendar_command_authority'"],
  ['adapters/collaboration-agent-authority.ts', "'pc_agent_assignment_probe'"],
  ['adapters/collaboration-home-sources.ts', "'pc_collaboration_home_person_guard'"],
  ['adapters/collaboration-inbox-sources.ts', "'pc_inbox_audience_recipients'"],
  ['adapters/collaboration-mention-principals.ts', "'pc_principal_display_ids'"],
  ['adapters/collaboration-messaging-accounts.ts', "'pc_user_id_name_email_names'"],
  ['adapters/collaboration-text-sources.ts', "'pc_collab_text_mention_accounts'"],
  ['adapters/commercial-seat-facts.ts', "'pc_commercial_seat_candidates'"],
  ['adapters/device-account-store.ts', "'pc_device_active_session'"],
  ['adapters/directory-field-mapping.ts', "'pc_directory_field_state'"],
  ['adapters/directory-mapping.ts', "'pc_directory_mapping_preview'"],
  ['adapters/directory-projection-facts.ts', "'pc_directory_assignment_facts'"],
  ['adapters/executive-authority-source.ts', "'pc_executive_current_authority'"],
  ['adapters/iam-access-review-alerts.ts', "'pc_access_review_alert_authority'"],
  ['adapters/iam-auth.ts', "'pc_iam_auth_directory_identity'"],
  ['adapters/iam-jobs.ts', "'pc_capture_job_assignment_version'"],
  ['adapters/invitation-delivery.ts', "'pc_invitation_review_status'"],
  ['adapters/legal-ai-actor-facts.ts', "'pc_legal_ai_assignment'"],
  ['adapters/legal-evidence-identity.ts', "'pc_legal_evidence_same_person'"],
  ['adapters/legal-people-source.ts', "'pc_legal_people_source'"],
  ['adapters/operations-staff-tasks-facts.ts', "'pc_staff_task_configure_guard'"],
  ['adapters/organization-change-assignment.ts', "'pc_organization_change_assignment_active'"],
  ['adapters/payroll-payslip-grant.ts', "'pc_payroll_active_grant'"],
  ['adapters/payroll-recovery-grant.ts', "'pc_payroll_recovery_grant_guard'"],
  ['adapters/people-directory-facts.ts', "'pc_directory_person_assignments'"],
  ['adapters/people-evaluation-facts.ts', "'pc_same_person_probe'"],
  ['adapters/people-package-obligation-sources.ts', "'pc_lock_iam_reviews_share'"],
  ['adapters/pms-command-facts.ts', "'pc_pms_assignee_scope'"],
  ['adapters/private-session-read.ts', "'pc_private_start_session_email'"],
  ['adapters/profile-membership.ts', "'pc_active_holding_profile_member'"],
  ['adapters/records-employee-requests-facts.ts', "'pc_employee_request_act_on'"],
  ['adapters/records-records-facts.ts', "'pc_records_assignment_exists'"],
  ['adapters/records-records-owned-facts.ts', "'pc_principal_search_people'"],
  ['adapters/retirement-clearance-facts.ts', "'pc_retirement_directory_evidence'"],
  ['adapters/work-ui-layout-authority.ts', "'pc_platform_assignment_share'"],
  ['adapters/workflow-flow-routing-facts.ts', "'pc_flow_routing_members'"],
] as const;

describe('native-control-read-plan literalize-first cutover (lane 621)', () => {
  test('deleted kind consts are absent from the bridge and their tables carry literal keys', () => {
    const bridge = read('adapters/native-control-read-plan.ts');
    for (const [name, literal] of Object.entries(DELETED_621)) {
      expect(bridge, name).not.toMatch(new RegExp(`const ${name} =`));
      expect(bridge.split(`['${literal}']:`).length - 1, name).toBe(2);
    }
  });

  test('the lane-621 consumers pass literals and reference no deleted const', () => {
    for (const [rel, literal] of CONSUMER_LITERALS_621) {
      expect(read(rel), rel).toContain(literal);
    }
    const files = [...new Set(CONSUMER_LITERALS_621.map(([rel]) => rel))];
    for (const rel of files) {
      const src = read(rel);
      for (const name of Object.keys(DELETED_621)) {
        expect(src, `${rel}:${name}`).not.toMatch(new RegExp(`\\b${name}\\b`));
      }
    }
  });

});

// Lane 631 pins: const name -> literal kind value. Path-resolved census of
// the 114 bridge consts found 105 sole-prod-consumer, 8 multi-consumer
// and 0 zero-prod consts (PC_ROLE_ALLOWS_OK is sole: its only other
// mention is comment-only in read-tail-family-r35.ts, with no import).
// This round literalizes all 8 multi-consumer consts across every prod
// consumer (including prior-lane partial files) and their test pins, plus
// the 41 sole-consumer consts in files not taken by lanes 587/594/608/621
// (test pins literalized too; Rust port pins untouched): 49 consts across
// 23 prod files, all zero-prod after and deleted below. The 65 remaining
// consts are prior-lane-file soles and stay exported.
const DELETED_631: Readonly<Record<string, string>> = {
  IA_WORKFORCE_ACTOR_SCOPE_AUTHORITY: 'identity_access_workforce_actor_scope_authority',
  IA_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR: 'identity_access_workforce_actor_scope_authority_hr',
  IA_WORKFORCE_ACTOR_SCOPE_BASE: 'identity_access_workforce_actor_scope_base',
  IA_WORKFORCE_ACTOR_SCOPE_HR: 'identity_access_workforce_actor_scope_hr',
  PC_ACTIVE_IAM_ROLE_REVISION: 'pc_active_iam_role_revision',
  PC_ADMIN_WORKSPACE_ACTOR_SCOPE: 'pc_admin_workspace_actor_scope',
  PC_ADMIN_WORKSPACE_ACTOR_SCOPE_HR: 'pc_admin_workspace_actor_scope_hr',
  PC_ASSIGNMENT_ACTIVE_QUERY: 'pc_assignment_active_query',
  PC_BEGIN_REPEATABLE_READ_ONLY: 'pc_begin_repeatable_read_only',
  PC_BEGIN_SERIALIZABLE: 'pc_begin_serializable',
  PC_CALENDAR_ACTIVE_RECIPIENTS: 'pc_calendar_active_recipients',
  PC_COMMIT: 'pc_commit',
  PC_CONNECTION_LOOKUP: 'pc_connection_lookup',
  PC_CONNECTION_ROUTE: 'pc_connection_route',
  PC_FRESH_MFA: 'pc_fresh_mfa',
  PC_INSPECTOR_MEMBER_ALIASES: 'pc_inspector_member_aliases',
  PC_INSPECTOR_MEMBER_PERSON: 'pc_inspector_member_person',
  PC_LIFECYCLE_WORKER_AUTHORITY: 'pc_lifecycle_worker_authority',
  PC_MEMBER_FOR_SHARE: 'pc_member_for_share',
  PC_PAYROLL_CANCELLATION_GRANT: 'pc_payroll_cancellation_grant',
  PC_PMS_SOURCE_RECIPIENTS: 'pc_pms_source_recipients',
  PC_PREF_BINDING_PROBE: 'pc_pref_binding_probe',
  PC_PREF_BINDING_SHARE: 'pc_pref_binding_share',
  PC_PREF_PARENT_BINDING_SHARE: 'pc_pref_parent_binding_share',
  PC_PREF_SESSION_IMAGE: 'pc_pref_session_image',
  PC_PREF_SESSION_SHARE: 'pc_pref_session_share',
  PC_PROFILE_ACCOUNT_USER: 'pc_profile_account_user',
  PC_PROJECT_CURRENT_AUTHORITY: 'pc_project_current_authority',
  PC_PROJECT_CURRENT_WORK_AUTHORITY: 'pc_project_current_work_authority',
  PC_RECOVERY_AUTHORITY_COMPANY: 'pc_recovery_authority_company',
  PC_RECOVERY_AUTHORITY_PLATFORM: 'pc_recovery_authority_platform',
  PC_REVOKED_SESSION_QUERY: 'pc_revoked_session_query',
  PC_ROLE_ALLOWS_OK: 'pc_role_allows_ok',
  PC_ROLE_ALLOWS_QUERY: 'pc_role_allows_query',
  PC_ROLE_POLICY_LOCK: 'pc_role_policy_lock',
  PC_ROLLBACK: 'pc_rollback',
  PC_TECHNOLOGY_ADVISORY_LOCK: 'pc_technology_advisory_lock',
  PC_TECHNOLOGY_CONNECTION_INVENTORY: 'pc_technology_connection_inventory',
  PC_TECHNOLOGY_DIRECTORY_CHILDREN: 'pc_technology_directory_children',
  PC_TECHNOLOGY_DIRECTORY_MEMBERS: 'pc_technology_directory_members',
  PC_TECHNOLOGY_MEMBERSHIP_SOURCES: 'pc_technology_membership_sources',
  PC_TECHNOLOGY_OPERATOR_AUTHORITY: 'pc_technology_operator_authority',
  PC_TECHNOLOGY_PARENT_EXPIRY: 'pc_technology_parent_expiry',
  PC_TRANSACTION_ASSIGNMENT_COMPANY: 'pc_transaction_assignment_company',
  PC_TRANSACTION_ASSIGNMENT_PLATFORM: 'pc_transaction_assignment_platform',
  PC_TRANSACTION_DIRECTORY_IDENTITY: 'pc_transaction_directory_identity',
  PC_TRANSACTION_RECEIPT: 'pc_transaction_receipt',
  PC_UM_GROUP_TECHNOLOGY: 'pc_um_group_technology',
  PC_WORK_CONTEXT_LOCK: 'pc_work_context_lock',
};

const CONSUMER_LITERALS_631 = [
  ['adapters/account-preference-session.ts', "'pc_pref_binding_probe'"],
  ['adapters/admin-workspace.ts', "'pc_admin_workspace_actor_scope'"],
  ['adapters/calendar-access-facts.ts', '"pc_role_allows_query"'],
  ['adapters/calendar-availability-facts.ts', '"pc_calendar_active_recipients"'],
  ['adapters/calendar-commands-facts.ts', '"pc_calendar_active_recipients"'],
  ['adapters/collaboration-inbox-sources.ts', "'pc_role_allows_query'"],
  ['adapters/directory-field-mapping.ts', "'pc_begin_repeatable_read_only'"],
  ['adapters/directory-lookup.ts', "'pc_connection_route'"],
  ['adapters/iam-grant-transaction.ts', "'pc_assignment_active_query'"],
  ['adapters/iam-mfa.ts', '"pc_fresh_mfa"'],
  ['adapters/iam-transactions.ts', '"pc_commit"'],
  ['adapters/payroll-cancellation-grant.ts', '"pc_payroll_cancellation_grant"'],
  ['adapters/people-access.ts', '"pc_commit"'],
  ['adapters/people-lifecycle-worker-effects.ts', "'pc_lifecycle_worker_authority'"],
  ['adapters/people-roster-facts.ts', '"pc_role_allows_query"'],
  ['adapters/pms-source-recipients.ts', "'pc_pms_source_recipients'"],
  ['adapters/private-session-read.ts', '"pc_commit"'],
  ['adapters/profile-account.ts', "'pc_profile_account_user'"],
  ['adapters/project-structure-sources.ts', "'pc_project_current_authority'"],
  ['adapters/technology.ts', "'pc_begin_serializable'"],
  ['public/record-source-authority.ts', "'identity_access_workforce_actor_scope_base'"],
] as const;

const FILE_TARGETS_631 = [
  ['adapters/account-preference-session.ts', ['PC_PREF_BINDING_PROBE', 'PC_PREF_BINDING_SHARE', 'PC_PREF_PARENT_BINDING_SHARE', 'PC_PREF_SESSION_IMAGE', 'PC_PREF_SESSION_SHARE']],
  ['adapters/admin-workspace.ts', ['PC_ADMIN_WORKSPACE_ACTOR_SCOPE', 'PC_ADMIN_WORKSPACE_ACTOR_SCOPE_HR']],
  ['adapters/calendar-access-facts.ts', ['PC_ROLE_ALLOWS_QUERY']],
  ['adapters/calendar-availability-facts.ts', ['PC_CALENDAR_ACTIVE_RECIPIENTS']],
  ['adapters/calendar-commands-facts.ts', ['PC_CALENDAR_ACTIVE_RECIPIENTS']],
  ['adapters/collaboration-inbox-sources.ts', ['PC_ROLE_ALLOWS_QUERY']],
  ['adapters/directory-field-mapping.ts', ['PC_BEGIN_REPEATABLE_READ_ONLY', 'PC_ROLLBACK']],
  ['adapters/directory-lookup.ts', ['PC_CONNECTION_LOOKUP', 'PC_CONNECTION_ROUTE']],
  ['adapters/iam-grant-transaction.ts', ['PC_ASSIGNMENT_ACTIVE_QUERY']],
  ['adapters/iam-mfa.ts', ['PC_FRESH_MFA']],
  ['adapters/iam-transactions.ts', ['PC_ASSIGNMENT_ACTIVE_QUERY', 'PC_BEGIN_SERIALIZABLE', 'PC_COMMIT', 'PC_MEMBER_FOR_SHARE', 'PC_RECOVERY_AUTHORITY_COMPANY', 'PC_RECOVERY_AUTHORITY_PLATFORM', 'PC_REVOKED_SESSION_QUERY', 'PC_ROLE_ALLOWS_OK', 'PC_ROLE_POLICY_LOCK', 'PC_ROLLBACK', 'PC_TRANSACTION_ASSIGNMENT_COMPANY', 'PC_TRANSACTION_ASSIGNMENT_PLATFORM', 'PC_TRANSACTION_DIRECTORY_IDENTITY', 'PC_TRANSACTION_RECEIPT', 'PC_WORK_CONTEXT_LOCK']],
  ['adapters/payroll-cancellation-grant.ts', ['PC_PAYROLL_CANCELLATION_GRANT']],
  ['adapters/people-access.ts', ['PC_BEGIN_REPEATABLE_READ_ONLY', 'PC_COMMIT', 'PC_ROLLBACK']],
  ['adapters/people-lifecycle-worker-effects.ts', ['PC_LIFECYCLE_WORKER_AUTHORITY']],
  ['adapters/people-roster-facts.ts', ['PC_ROLE_ALLOWS_QUERY']],
  ['adapters/pms-source-recipients.ts', ['PC_PMS_SOURCE_RECIPIENTS']],
  ['adapters/private-session-read.ts', ['PC_COMMIT', 'PC_ROLLBACK']],
  ['adapters/profile-account.ts', ['PC_PROFILE_ACCOUNT_USER']],
  ['adapters/project-structure-sources.ts', ['PC_PROJECT_CURRENT_AUTHORITY', 'PC_PROJECT_CURRENT_WORK_AUTHORITY']],
  ['adapters/technology.ts', ['PC_ACTIVE_IAM_ROLE_REVISION', 'PC_BEGIN_REPEATABLE_READ_ONLY', 'PC_BEGIN_SERIALIZABLE', 'PC_COMMIT', 'PC_ROLLBACK', 'PC_TECHNOLOGY_ADVISORY_LOCK', 'PC_TECHNOLOGY_CONNECTION_INVENTORY', 'PC_TECHNOLOGY_DIRECTORY_CHILDREN', 'PC_TECHNOLOGY_DIRECTORY_MEMBERS', 'PC_TECHNOLOGY_MEMBERSHIP_SOURCES', 'PC_TECHNOLOGY_OPERATOR_AUTHORITY', 'PC_TECHNOLOGY_PARENT_EXPIRY', 'PC_UM_GROUP_TECHNOLOGY']],
  ['public/record-source-authority.ts', ['IA_WORKFORCE_ACTOR_SCOPE_AUTHORITY', 'IA_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR', 'IA_WORKFORCE_ACTOR_SCOPE_BASE', 'IA_WORKFORCE_ACTOR_SCOPE_HR']],
] as const;

describe('native-control-read-plan literalize-first cutover (lane 631)', () => {
  test('deleted kind consts are absent from the bridge and their tables carry literal keys', () => {
    const bridge = read('adapters/native-control-read-plan.ts');
    for (const [name, literal] of Object.entries(DELETED_631)) {
      expect(bridge, name).not.toMatch(new RegExp(`const ${name} =`));
      expect(bridge.split(`['${literal}']:`).length - 1, name).toBe(2);
    }
  });

  test('the lane-631 consumers pass literals and reference no deleted const', () => {
    for (const [rel, literal] of CONSUMER_LITERALS_631) {
      expect(read(rel), rel).toContain(literal);
    }
    for (const [rel, names] of FILE_TARGETS_631) {
      const src = read(rel);
      for (const name of names) {
        expect(src, `${rel}:${name}`).not.toMatch(new RegExp(`\\b${name}\\b`));
      }
    }
  });

  test('prior-lane-file sole consts stay exported (0 remain after lane 668)', () => {
    const bridge = read('adapters/native-control-read-plan.ts');
    expect(bridge.match(/export const (?:PC_|IA_)[A-Z0-9_]+ =/g)?.length ?? 0).toBe(0);
    expect(bridge).toContain("['pc_begin_read_committed']:");
    expect(bridge).toContain("['pc_lock_session_exclusive']:");
    expect(bridge).toContain("['pc_commercial_seat_accounts_json']:");
  });
});

// Lane 661 pins: const name -> literal kind value. Path-resolved census of
// the 65 bridge consts left by lane 631 found 65 sole-prod-consumer,
// 0 multi-consumer and 0 zero-prod consts. This round literalizes the
// four largest prior-lane prod consumers (iam-api 14, people-lifecycle-
// facts 12, iam-migrations 11, iam-grant-transaction 9): 46 consts, all
// zero-prod after and deleted below. Test pins in read-tail r20/r27/r28/
// r32/r36/r45/r46 are literalized too; Rust port/symbol pins (control_
// read_plan.rs, oracle symbol strings) are untouched. The 19 remaining
// consts stay exported: private-session-read (3, test importer outside
// tests/unit/identity_access), attachment-read-sources (2),
// people-directory-facts (2), invitation-delivery (2) and 10 singletons.
const DELETED_661: Readonly<Record<string, string>> = {
  PC_API_USER_ASSIGNMENT_COMPANY: 'pc_api_user_assignment_company',
  PC_API_USER_ASSIGNMENT_PLATFORM: 'pc_api_user_assignment_platform',
  PC_API_USER_GRANT_LOCKS_COMPANY: 'pc_api_user_grant_locks_company',
  PC_API_USER_GRANT_LOCKS_PLATFORM: 'pc_api_user_grant_locks_platform',
  PC_ASSIGNMENT_LIFECYCLE_CLEARANCE: 'pc_assignment_lifecycle_clearance',
  PC_BETA_TEAM_INVITATION_ACTIVE: 'pc_beta_team_invitation_active',
  PC_DIRECTORY_REVOKE_COMPANY: 'pc_directory_revoke_company',
  PC_DIRECTORY_REVOKE_PLATFORM: 'pc_directory_revoke_platform',
  PC_FRESH_REVIEWED_CONNECTION: 'pc_fresh_reviewed_connection',
  PC_GRANT_MODULE_PERMISSIONS: 'pc_grant_module_permissions',
  PC_GRANT_PARENT_GRANTABLE: 'pc_grant_parent_grantable',
  PC_GRANT_PARENT_LOCK_COMPANY: 'pc_grant_parent_lock_company',
  PC_GRANT_PARENT_LOCK_PLATFORM: 'pc_grant_parent_lock_platform',
  PC_GRANT_REVIEWER_EXPIRY_COMPANY: 'pc_grant_reviewer_expiry_company',
  PC_GRANT_REVIEWER_EXPIRY_PLATFORM: 'pc_grant_reviewer_expiry_platform',
  PC_GRANT_SCOPE_NODE: 'pc_grant_scope_node',
  PC_GRANT_TARGET_MEMBER: 'pc_grant_target_member',
  PC_LIFECYCLE_CONNECTION_PROBE: 'pc_lifecycle_connection_probe',
  PC_LIFECYCLE_DIRECTORY_GUARD: 'pc_lifecycle_directory_guard',
  PC_LIFECYCLE_GPO_ACCOUNTS: 'pc_lifecycle_gpo_accounts',
  PC_LIFECYCLE_GROUP_PROBE: 'pc_lifecycle_group_probe',
  PC_LIFECYCLE_PREVIEW_ASSIGNMENTS: 'pc_lifecycle_preview_assignments',
  PC_LIFECYCLE_REVIEW_CASE_PROBE: 'pc_lifecycle_review_case_probe',
  PC_LIFECYCLE_ROLE_REVISION: 'pc_lifecycle_role_revision',
  PC_LIFECYCLE_WORK_REVIEWS: 'pc_lifecycle_work_reviews',
  PC_LOCK_MIGRATION_PERSON: 'pc_lock_migration_person',
  PC_MEMBER_LOCK: 'pc_member_lock',
  PC_MFA_ENABLED_PROBE: 'pc_mfa_enabled_probe',
  PC_MIGRATION_BATCH_LOCK: 'pc_migration_batch_lock',
  PC_MIGRATION_IDENTITY_LOCK: 'pc_migration_identity_lock',
  PC_MIGRATION_MFA_PROBE: 'pc_migration_mfa_probe',
  PC_MIGRATION_UNLINKED_IDENTITY: 'pc_migration_unlinked_identity',
  PC_PENDING_INVITATION_PROBE: 'pc_pending_invitation_probe',
  PC_PLATFORM_IDENTITY_PROBE: 'pc_platform_identity_probe',
  PC_POLICY_GRANT_REVIEW_PROBE: 'pc_policy_grant_review_probe',
  PC_PROTECTED_MIGRATION_IDENTITY: 'pc_protected_migration_identity',
  PC_PROTECTED_PERSON_GUARD: 'pc_protected_person_guard',
  PC_PROTECTED_PERSON_OWNER: 'pc_protected_person_owner',
  PC_PUBLISHED_ROLE_GRANT: 'pc_published_role_grant',
  PC_RECOVERY_ADMINISTRATORS: 'pc_recovery_administrators',
  PC_RECOVERY_OWNER_COMPANY: 'pc_recovery_owner_company',
  PC_RECOVERY_OWNER_PLATFORM: 'pc_recovery_owner_platform',
  PC_SESSION_EXISTS: 'pc_session_exists',
  PC_SESSION_IDS_BY_USER: 'pc_session_ids_by_user',
  PC_SUSPENDED_MEMBER_PROBE: 'pc_suspended_member_probe',
  PC_UM_GROUP_LIFECYCLE: 'pc_um_group_lifecycle',
};

const FILE_TARGETS_661 = [
  ['adapters/iam-api.ts', ['PC_BETA_TEAM_INVITATION_ACTIVE', 'PC_MFA_ENABLED_PROBE', 'PC_SESSION_EXISTS', 'PC_POLICY_GRANT_REVIEW_PROBE', 'PC_PENDING_INVITATION_PROBE', 'PC_SESSION_IDS_BY_USER', 'PC_SUSPENDED_MEMBER_PROBE', 'PC_MEMBER_LOCK', 'PC_API_USER_ASSIGNMENT_COMPANY', 'PC_API_USER_ASSIGNMENT_PLATFORM', 'PC_API_USER_GRANT_LOCKS_COMPANY', 'PC_API_USER_GRANT_LOCKS_PLATFORM', 'PC_DIRECTORY_REVOKE_COMPANY', 'PC_DIRECTORY_REVOKE_PLATFORM']],
  ['adapters/people-lifecycle-facts.ts', ['PC_ASSIGNMENT_LIFECYCLE_CLEARANCE', 'PC_UM_GROUP_LIFECYCLE', 'PC_PROTECTED_PERSON_OWNER', 'PC_PROTECTED_PERSON_GUARD', 'PC_LIFECYCLE_PREVIEW_ASSIGNMENTS', 'PC_LIFECYCLE_WORK_REVIEWS', 'PC_LIFECYCLE_ROLE_REVISION', 'PC_LIFECYCLE_CONNECTION_PROBE', 'PC_LIFECYCLE_GPO_ACCOUNTS', 'PC_LIFECYCLE_GROUP_PROBE', 'PC_LIFECYCLE_REVIEW_CASE_PROBE', 'PC_LIFECYCLE_DIRECTORY_GUARD']],
  ['adapters/iam-grant-transaction.ts', ['PC_GRANT_SCOPE_NODE', 'PC_GRANT_PARENT_GRANTABLE', 'PC_GRANT_TARGET_MEMBER', 'PC_PUBLISHED_ROLE_GRANT', 'PC_GRANT_MODULE_PERMISSIONS', 'PC_GRANT_PARENT_LOCK_COMPANY', 'PC_GRANT_PARENT_LOCK_PLATFORM', 'PC_GRANT_REVIEWER_EXPIRY_COMPANY', 'PC_GRANT_REVIEWER_EXPIRY_PLATFORM']],
] as const;

describe('native-control-read-plan literalize-first cutover (lane 661)', () => {
  test('deleted kind consts are absent from the bridge and their tables carry literal keys', () => {
    const bridge = read('adapters/native-control-read-plan.ts');
    for (const [name, literal] of Object.entries(DELETED_661)) {
      expect(bridge, name).not.toMatch(new RegExp(`const ${name} =`));
      expect(bridge.split(`['${literal}']:`).length - 1, name).toBe(2);
    }
  });

  test('the lane-661 consumers pass literals and reference no deleted const', () => {
    for (const [rel, literal] of [
      ['adapters/iam-api.ts', "'pc_mfa_enabled_probe'"],
      ['adapters/people-lifecycle-facts.ts', "'pc_lifecycle_gpo_accounts'"],
      ['adapters/iam-grant-transaction.ts', "'pc_grant_scope_node'"],
    ] as const) {
      expect(read(rel), rel).toContain(literal);
    }
    for (const [rel, names] of FILE_TARGETS_661) {
      const src = read(rel);
      for (const name of names) {
        expect(src, `${rel}:${name}`).not.toMatch(new RegExp(`\\b${name}\\b`));
      }
    }
  });

  test('remaining sole consts stay exported (0 remain after lane 668)', () => {
    const bridge = read('adapters/native-control-read-plan.ts');
    expect(bridge.match(/export const (?:PC_|IA_)[A-Z0-9_]+ =/g)?.length ?? 0).toBe(0);
    expect(bridge).toContain("['pc_begin_read_committed']:");
    expect(bridge).toContain("['pc_set_lock_timeout']:");
    expect(bridge).toContain("['pc_directory_user_name_email']:");
  });
});

// Lane 668 pins: const name -> literal kind value. Path-resolved census of
// the 19 bridge consts left by lane 661 found 19 sole-prod-consumer,
// 0 multi-consumer and 0 zero-prod consts. This round literalizes every
// remaining prod consumer (private-session-read 3, attachment-read-sources
// 2, people-directory-facts 2, invitation-delivery 2, and singletons in
// retirement-clearance-facts, commercial-seat-facts, work-ui-layout-
// authority, iam-auth, records-employee-requests-facts,
// payroll-recovery-grant, directory-mapping, pms-command-facts,
// legal-ai-actor-facts, authorization), the tests/support/commercial
// oracle importer, and the read-tail unit pins (r14/r17/r18/r19/r20/r21/
// r26/r28/r31/r33/r36/r38/r42/r46). Rust port pins untouched. All 19 are
// zero-prod/test-support after and deleted below; 0 kind consts remain.
const DELETED_668: Readonly<Record<string, string>> = {
  PC_ATTACHMENT_MIGRATION_IMAGE: 'pc_attachment_migration_image',
  PC_ATTACHMENT_REVIEW_IMAGE: 'pc_attachment_review_image',
  PC_BEGIN_READ_COMMITTED: 'pc_begin_read_committed',
  PC_COMMERCIAL_SEAT_ACCOUNTS_JSON: 'pc_commercial_seat_accounts_json',
  PC_DELIVERABLE_INVITATION: 'pc_deliverable_invitation',
  PC_DIRECTORY_USER_EMAIL: 'pc_directory_user_email',
  PC_DIRECTORY_USER_ID_NAME_EMAIL: 'pc_directory_user_id_name_email',
  PC_DIRECTORY_USER_NAME_EMAIL: 'pc_directory_user_name_email',
  PC_EMPLOYEE_REQUEST_LIST: 'pc_employee_request_list',
  PC_INVITATION_WAITING: 'pc_invitation_waiting',
  PC_KNOWN_DIRECTORY_GROUP: 'pc_known_directory_group',
  PC_LEGAL_AI_CONTEXT: 'pc_legal_ai_context',
  PC_LOCK_SESSION_EXCLUSIVE: 'pc_lock_session_exclusive',
  PC_PAYROLL_RECOVERY_GRANT: 'pc_payroll_recovery_grant',
  PC_PLATFORM_REVOKED_SESSION: 'pc_platform_revoked_session',
  PC_PMS_COMMAND_RECIPIENTS: 'pc_pms_command_recipients',
  PC_RETIREMENT_CLEARANCE_OWNER: 'pc_retirement_clearance_owner',
  PC_SESSION_LOCAL_SHARE: 'pc_session_local_share',
  PC_SET_LOCK_TIMEOUT: 'pc_set_lock_timeout',
};

const FILE_TARGETS_668 = [
  ['adapters/private-session-read.ts', ['PC_BEGIN_READ_COMMITTED', 'PC_SET_LOCK_TIMEOUT', 'PC_LOCK_SESSION_EXCLUSIVE']],
  ['adapters/attachment-read-sources.ts', ['PC_ATTACHMENT_MIGRATION_IMAGE', 'PC_ATTACHMENT_REVIEW_IMAGE']],
  ['adapters/people-directory-facts.ts', ['PC_DIRECTORY_USER_EMAIL', 'PC_DIRECTORY_USER_ID_NAME_EMAIL']],
  ['adapters/invitation-delivery.ts', ['PC_INVITATION_WAITING', 'PC_DELIVERABLE_INVITATION']],
  ['adapters/retirement-clearance-facts.ts', ['PC_RETIREMENT_CLEARANCE_OWNER']],
  ['adapters/commercial-seat-facts.ts', ['PC_COMMERCIAL_SEAT_ACCOUNTS_JSON']],
  ['adapters/work-ui-layout-authority.ts', ['PC_SESSION_LOCAL_SHARE']],
  ['adapters/iam-auth.ts', ['PC_DIRECTORY_USER_NAME_EMAIL']],
  ['adapters/records-employee-requests-facts.ts', ['PC_EMPLOYEE_REQUEST_LIST']],
  ['adapters/payroll-recovery-grant.ts', ['PC_PAYROLL_RECOVERY_GRANT']],
  ['adapters/directory-mapping.ts', ['PC_KNOWN_DIRECTORY_GROUP']],
  ['adapters/pms-command-facts.ts', ['PC_PMS_COMMAND_RECIPIENTS']],
  ['adapters/legal-ai-actor-facts.ts', ['PC_LEGAL_AI_CONTEXT']],
  ['adapters/authorization.ts', ['PC_PLATFORM_REVOKED_SESSION']],
] as const;

describe('native-control-read-plan literalize-first cutover (lane 668)', () => {
  test('deleted kind consts are absent from the bridge and their tables carry literal keys', () => {
    const bridge = read('adapters/native-control-read-plan.ts');
    for (const [name, literal] of Object.entries(DELETED_668)) {
      expect(bridge, name).not.toMatch(new RegExp(`const ${name} =`));
      expect(bridge.split(`['${literal}']:`).length - 1, name).toBe(2);
    }
    expect(bridge.match(/export const (?:PC_|IA_)[A-Z0-9_]+ =/g)?.length ?? 0).toBe(0);
  });

  test('the lane-668 consumers pass literals and reference no deleted const', () => {
    for (const [rel, literal] of [
      ['adapters/private-session-read.ts', "'pc_begin_read_committed'"],
      ['adapters/attachment-read-sources.ts', "'pc_attachment_migration_image'"],
      ['adapters/people-directory-facts.ts', "'pc_directory_user_email'"],
      ['adapters/invitation-delivery.ts', "'pc_invitation_waiting'"],
      ['adapters/retirement-clearance-facts.ts', "'pc_retirement_clearance_owner'"],
      ['adapters/commercial-seat-facts.ts', "'pc_commercial_seat_accounts_json'"],
      ['adapters/work-ui-layout-authority.ts', "'pc_session_local_share'"],
      ['adapters/iam-auth.ts', "'pc_directory_user_name_email'"],
      ['adapters/records-employee-requests-facts.ts', "'pc_employee_request_list'"],
      ['adapters/payroll-recovery-grant.ts', "'pc_payroll_recovery_grant'"],
      ['adapters/directory-mapping.ts', "'pc_known_directory_group'"],
      ['adapters/pms-command-facts.ts', "'pc_pms_command_recipients'"],
      ['adapters/legal-ai-actor-facts.ts', "'pc_legal_ai_context'"],
      ['adapters/authorization.ts', "'pc_platform_revoked_session'"],
    ] as const) {
      expect(read(rel), rel).toContain(literal);
    }
    for (const [rel, names] of FILE_TARGETS_668) {
      const src = read(rel);
      for (const name of names) {
        expect(src, `${rel}:${name}`).not.toMatch(new RegExp(`\\b${name}\\b`));
      }
    }
    const oracle = readFileSync(resolve(__dirname, '../../support/commercial/platform-commercial-authority-oracle.ts'), 'utf8');
    expect(oracle).toContain("'pc_begin_read_committed'");
    expect(oracle).toContain("'pc_commercial_current_authority'");
    for (const name of Object.keys(DELETED_668)) {
      expect(oracle, name).not.toMatch(new RegExp(`\\b${name}\\b`));
    }
  });
});

describe('native-control-read-plan verified() sha pin (fam8)', () => {
  test('the first-token regex test is gone and the sha256 pin check remains', () => {
    const bridge = read('adapters/native-control-read-plan.ts');
    expect(bridge).not.toContain('.test(plan.sql)');
    expect(bridge).toContain('sha256(plan.sql) !== PLAN_SHAS[kind]');
  });
});

describe('native-control-read-plan queued-social kinds (fam9)', () => {
  test('both queued-social kinds carry literal keys in both tables and the consumer passes literals', () => {
    const bridge = read('adapters/native-control-read-plan.ts');
    for (const literal of ['pc_queued_social_assignment_exists', 'pc_queued_social_active_context_exists']) {
      expect(bridge.split(`['${literal}']:`).length - 1, literal).toBe(2);
    }
    const consumer = read('adapters/queued-social-source-authority.ts');
    expect(consumer).toContain("identitySourceSql('pc_queued_social_assignment_exists')");
    expect(consumer).toContain("identitySourceSql('pc_queued_social_active_context_exists')");
  });
});
