//! Owner-owned caller-unit access-guard reads for CRM. Each kind is a fixed
//! boolean SELECT over the current assignment/scope authority; the caller runs
//! it on its already-open unit with the positional values below. No SQL is
//! accepted from the wire and no TypeScript SQL remains for these kinds.

use super::native_read_sql::NativeReadStatement;

/// Native successor of the metric current-scope guard read.
pub const CRM_RD_METRIC_SCOPE_ALLOWED: &str = "crm_rd_metric_scope_allowed";
const SQL_METRIC_SCOPE_ALLOWED: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_metric_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_metric_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_metric_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments WHERE id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array('crm'::text))) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) crm_metric_scope"#;
const READ_METRIC_SCOPE_ALLOWED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_METRIC_SCOPE_ALLOWED,
    sql: SQL_METRIC_SCOPE_ALLOWED,
    bind_count: 7,
};

/// Native successor of the analytics current-scope commerce read guard.
pub const CRM_RD_ANALYTICS_CURRENT_COMMERCE_READ: &str = "crm_rd_analytics_current_commerce_read";
const SQL_ANALYTICS_CURRENT_COMMERCE_READ: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=report_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=report_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=report_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) report_scope"#;
const READ_ANALYTICS_CURRENT_COMMERCE_READ: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ANALYTICS_CURRENT_COMMERCE_READ,
    sql: SQL_ANALYTICS_CURRENT_COMMERCE_READ,
    bind_count: 6,
};

/// Native successor of the analytics current-scope marketing records guard.
pub const CRM_RD_ANALYTICS_CURRENT_RECORDS_MARKETING: &str =
    "crm_rd_analytics_current_records_marketing";
const SQL_ANALYTICS_CURRENT_RECORDS_MARKETING: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=report_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=report_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=report_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array(?::text))) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) report_scope"#;
const READ_ANALYTICS_CURRENT_RECORDS_MARKETING: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ANALYTICS_CURRENT_RECORDS_MARKETING,
    sql: SQL_ANALYTICS_CURRENT_RECORDS_MARKETING,
    bind_count: 8,
};

/// Native successor of the analytics current-scope Hotel read guard.
pub const CRM_RD_ANALYTICS_CURRENT_PMS_READ: &str = "crm_rd_analytics_current_pms_read";
const SQL_ANALYTICS_CURRENT_PMS_READ: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=report_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'pms.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=report_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=report_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) report_scope"#;
const READ_ANALYTICS_CURRENT_PMS_READ: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ANALYTICS_CURRENT_PMS_READ,
    sql: SQL_ANALYTICS_CURRENT_PMS_READ,
    bind_count: 6,
};

/// Native successor of the analytics current-scope Finance read guard.
pub const CRM_RD_ANALYTICS_CURRENT_FINANCE_READ: &str = "crm_rd_analytics_current_finance_read";
const SQL_ANALYTICS_CURRENT_FINANCE_READ: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=report_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=report_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=report_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) report_scope"#;
const READ_ANALYTICS_CURRENT_FINANCE_READ: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ANALYTICS_CURRENT_FINANCE_READ,
    sql: SQL_ANALYTICS_CURRENT_FINANCE_READ,
    bind_count: 6,
};

/// Native successors of the CRM command current-assignment guard reads.
pub const CRM_RD_ASSIGNMENT_ALLOWED_COMMERCE_READ: &str = "crm_rd_assignment_allowed_commerce_read";
pub const CRM_RD_ASSIGNMENT_ALLOWED_COMMERCE_SALES: &str =
    "crm_rd_assignment_allowed_commerce_sales";
pub const CRM_RD_ASSIGNMENT_ALLOWED_RECORDS_READ: &str = "crm_rd_assignment_allowed_records_read";
pub const CRM_RD_ASSIGNMENT_ALLOWED_RECORDS_WRITE: &str = "crm_rd_assignment_allowed_records_write";
pub const CRM_RD_ASSIGNMENT_ALLOWED_COMMERCE_APPROVE: &str =
    "crm_rd_assignment_allowed_commerce_approve";
pub const CRM_RD_ASSIGNMENT_ALLOWED_PMS_READ: &str = "crm_rd_assignment_allowed_pms_read";

const SQL_ASSIGNMENT_ALLOWED_COMMERCE_READ: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) crm_scope"#;
const SQL_ASSIGNMENT_ALLOWED_COMMERCE_SALES: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.sales')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) crm_scope"#;
const SQL_ASSIGNMENT_ALLOWED_RECORDS_READ: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) crm_scope"#;
const SQL_ASSIGNMENT_ALLOWED_RECORDS_WRITE: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) crm_scope"#;
const SQL_ASSIGNMENT_ALLOWED_COMMERCE_APPROVE: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) crm_scope"#;
const SQL_ASSIGNMENT_ALLOWED_PMS_READ: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'pms.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) crm_scope"#;

const READ_ASSIGNMENT_ALLOWED_COMMERCE_READ: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ASSIGNMENT_ALLOWED_COMMERCE_READ,
    sql: SQL_ASSIGNMENT_ALLOWED_COMMERCE_READ,
    bind_count: 6,
};
const READ_ASSIGNMENT_ALLOWED_COMMERCE_SALES: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ASSIGNMENT_ALLOWED_COMMERCE_SALES,
    sql: SQL_ASSIGNMENT_ALLOWED_COMMERCE_SALES,
    bind_count: 6,
};
const READ_ASSIGNMENT_ALLOWED_RECORDS_READ: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ASSIGNMENT_ALLOWED_RECORDS_READ,
    sql: SQL_ASSIGNMENT_ALLOWED_RECORDS_READ,
    bind_count: 6,
};
const READ_ASSIGNMENT_ALLOWED_RECORDS_WRITE: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ASSIGNMENT_ALLOWED_RECORDS_WRITE,
    sql: SQL_ASSIGNMENT_ALLOWED_RECORDS_WRITE,
    bind_count: 6,
};
const READ_ASSIGNMENT_ALLOWED_COMMERCE_APPROVE: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ASSIGNMENT_ALLOWED_COMMERCE_APPROVE,
    sql: SQL_ASSIGNMENT_ALLOWED_COMMERCE_APPROVE,
    bind_count: 6,
};
const READ_ASSIGNMENT_ALLOWED_PMS_READ: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ASSIGNMENT_ALLOWED_PMS_READ,
    sql: SQL_ASSIGNMENT_ALLOWED_PMS_READ,
    bind_count: 6,
};

/// Native successors of the CRM cross-owner reference guard reads.
pub const CRM_RD_REFERENCE_ALLOWED_COMMERCE_READ: &str = "crm_rd_reference_allowed_commerce_read";
pub const CRM_RD_REFERENCE_ALLOWED_RECORDS_READ: &str = "crm_rd_reference_allowed_records_read";
pub const CRM_RD_REFERENCE_ALLOWED_PMS_READ: &str = "crm_rd_reference_allowed_pms_read";

const SQL_REFERENCE_ALLOWED_COMMERCE_READ: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_reference.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_reference.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_reference.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) crm_reference"#;
const SQL_REFERENCE_ALLOWED_RECORDS_READ: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_reference.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_reference.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_reference.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) crm_reference"#;
const SQL_REFERENCE_ALLOWED_PMS_READ: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_reference.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'pms.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_reference.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_reference.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) crm_reference"#;

const READ_REFERENCE_ALLOWED_COMMERCE_READ: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_REFERENCE_ALLOWED_COMMERCE_READ,
    sql: SQL_REFERENCE_ALLOWED_COMMERCE_READ,
    bind_count: 6,
};
const READ_REFERENCE_ALLOWED_RECORDS_READ: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_REFERENCE_ALLOWED_RECORDS_READ,
    sql: SQL_REFERENCE_ALLOWED_RECORDS_READ,
    bind_count: 6,
};
const READ_REFERENCE_ALLOWED_PMS_READ: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_REFERENCE_ALLOWED_PMS_READ,
    sql: SQL_REFERENCE_ALLOWED_PMS_READ,
    bind_count: 6,
};

/// Native successor of the retained Marketing form-candidate source probe.
pub const CRM_RD_MARKETING_CANDIDATE_EXISTS: &str = "crm_rd_marketing_candidate_exists";
const SQL_MARKETING_CANDIDATE_EXISTS: &str = r#"SELECT 1 FROM (SELECT candidate.* FROM marketing_lead_candidates candidate
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE length(trim(candidate.consent_evidence))>=3) candidate WHERE id=? AND company_id=? AND branch_id=? AND (?::text IS NULL OR department_id=?)"#;
const READ_MARKETING_CANDIDATE_EXISTS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_MARKETING_CANDIDATE_EXISTS,
    sql: SQL_MARKETING_CANDIDATE_EXISTS,
    bind_count: 5,
};

/// Native successor of the CRM attachment-read current-assignment probe (plain).
pub const CRM_RD_ATTACHMENT_CURRENT_PLAIN: &str = "crm_rd_attachment_current_plain";
const SQL_ATTACHMENT_CURRENT_PLAIN: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#;
const READ_ATTACHMENT_CURRENT_PLAIN: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ATTACHMENT_CURRENT_PLAIN,
    sql: SQL_ATTACHMENT_CURRENT_PLAIN,
    bind_count: 19,
};

/// Native successor of the CRM attachment-read current-assignment probe (hr).
pub const CRM_RD_ATTACHMENT_CURRENT_HR: &str = "crm_rd_attachment_current_hr";
const SQL_ATTACHMENT_CURRENT_HR: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#;
const READ_ATTACHMENT_CURRENT_HR: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ATTACHMENT_CURRENT_HR,
    sql: SQL_ATTACHMENT_CURRENT_HR,
    bind_count: 23,
};

/// Native successor of the CRM attachment-read current-assignment probe (authority).
pub const CRM_RD_ATTACHMENT_CURRENT_AUTHORITY: &str = "crm_rd_attachment_current_authority";
const SQL_ATTACHMENT_CURRENT_AUTHORITY: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#;
const READ_ATTACHMENT_CURRENT_AUTHORITY: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ATTACHMENT_CURRENT_AUTHORITY,
    sql: SQL_ATTACHMENT_CURRENT_AUTHORITY,
    bind_count: 25,
};

/// Native successor of the CRM attachment-read current-assignment probe (auth_hr).
pub const CRM_RD_ATTACHMENT_CURRENT_AUTHORITY_HR: &str = "crm_rd_attachment_current_authority_hr";
const SQL_ATTACHMENT_CURRENT_AUTHORITY_HR: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#;
const READ_ATTACHMENT_CURRENT_AUTHORITY_HR: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_ATTACHMENT_CURRENT_AUTHORITY_HR,
    sql: SQL_ATTACHMENT_CURRENT_AUTHORITY_HR,
    bind_count: 29,
};

/// Allow-listed fixed access-guard reads owned by the CRM purchase, metric and
/// analytics adapters. Callers supply only the positional values.
pub const READS: &[NativeReadStatement] = &[
    READ_METRIC_SCOPE_ALLOWED,
    READ_ANALYTICS_CURRENT_COMMERCE_READ,
    READ_ANALYTICS_CURRENT_RECORDS_MARKETING,
    READ_ANALYTICS_CURRENT_PMS_READ,
    READ_ANALYTICS_CURRENT_FINANCE_READ,
    READ_ASSIGNMENT_ALLOWED_COMMERCE_READ,
    READ_ASSIGNMENT_ALLOWED_COMMERCE_SALES,
    READ_ASSIGNMENT_ALLOWED_RECORDS_READ,
    READ_ASSIGNMENT_ALLOWED_RECORDS_WRITE,
    READ_ASSIGNMENT_ALLOWED_COMMERCE_APPROVE,
    READ_ASSIGNMENT_ALLOWED_PMS_READ,
    READ_REFERENCE_ALLOWED_COMMERCE_READ,
    READ_REFERENCE_ALLOWED_RECORDS_READ,
    READ_REFERENCE_ALLOWED_PMS_READ,
    READ_MARKETING_CANDIDATE_EXISTS,
    READ_ATTACHMENT_CURRENT_PLAIN,
    READ_ATTACHMENT_CURRENT_HR,
    READ_ATTACHMENT_CURRENT_AUTHORITY,
    READ_ATTACHMENT_CURRENT_AUTHORITY_HR,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_declare_matching_placeholder_counts_and_stay_ledger_free() {
        for read in READS {
            assert_eq!(
                read.sql.matches('?').count(),
                read.bind_count,
                "{}",
                read.kind
            );
            assert!(
                read.sql.to_ascii_uppercase().starts_with("SELECT"),
                "{}",
                read.kind
            );
            let upper = read.sql.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{}", read.kind);
            assert!(!upper.contains("UPDATE "), "{}", read.kind);
            assert!(!upper.contains("DELETE "), "{}", read.kind);
            assert!(!upper.contains("FOR UPDATE"), "{}", read.kind);
            assert!(!upper.contains("LOCK TABLE"), "{}", read.kind);
        }
    }

    #[test]
    fn duplicate_or_write_kinds_are_not_admitted() {
        let mut kinds = std::collections::BTreeSet::new();
        for read in READS {
            assert!(kinds.insert(read.kind), "{}", read.kind);
            assert!(
                crate::adapters::native_read_sql::read_statement(read.kind).is_some(),
                "{}",
                read.kind
            );
        }
        assert!(
            crate::adapters::native_read_sql::read_statement("crm_rd_not_registered").is_none()
        );
    }
}
