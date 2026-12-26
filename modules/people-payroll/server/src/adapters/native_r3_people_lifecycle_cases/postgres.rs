//! sqlx execution for the lifecycle case family: owner reads
//! (people-payroll lifecycle registration plans plus
//! Organization/Identity-Access fact statements renumbered to
//! `$n`, `?` binds in retained order) and one-transaction staged
//! commits (org-snapshot guard, legacy-supersede effects,
//! case-version guard, case upsert + snapshot, outgoing cutoff,
//! prepared-package guard, departure reason, clearance/generic
//! tasks, planned retirement notifications), each closing with
//! the workflow ledger like the landed writes slice. The batch
//! commit applies every child plan plus its own ledger in one
//! transaction, mirroring the retained caller-unit transaction.

use super::application::{BatchChildPlan, CaseFuture, CaseReads, CaseUnit};
use super::domain::{
    BatchResult, Binding, CurrentCase, CurrentEmployee, EngagementRow, LegacyCaseRow,
    OP_BATCH_SUBMIT, OP_DRAFT, OP_SUBMIT, OldGrant, PlannedStatement, PreviewPositionRow,
    RecommendedLeave,
    RecommendedPay, SavePlan, SavePosition, SaveResult, SettingsDef, changed, clearance_permission,
    err, parse_settings_def,
};
use crate::adapters::native_r3_people_lifecycle_writes::{
    LifecycleActor, unavailable, valid_commit_key,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Arguments as _, Row};

/// `people_payroll_rd_lifecycle_engagement_person` (binds
/// `[engagementId, personId, companyId]`), consumed columns only.
pub const SQL_ENGAGEMENT: &str = "SELECT e.id,e.person_id,e.company_id,e.branch_id,e.department_id,e.worker_type,e.employment_type,e.status,e.start_date,e.end_date,e.manager_person_id,e.job_title,e.currency,e.version,e.created_by,e.created_at,e.updated_at,e.pay_group_id,e.level_id,e.position_id,p.legal_name,p.user_id,p.status person_status FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id WHERE e.id=$1 AND e.person_id=$2 AND e.company_id=$3 AND p.merged_into_id IS NULL";
/// `people_payroll_rd_org_position_package_by_position` (binds
/// `[companyId, positionId]`), consumed columns only.
pub const SQL_PREVIEW_POSITION: &str = "SELECT p.id,p.branch_id,p.department_id,p.level_id,b.package_id,b.revision FROM organization_positions p LEFT JOIN (SELECT \"company_id\",\"position_id\",\"package_id\",\"revision\" FROM people_position_packages) b ON b.position_id=p.id AND b.company_id=p.company_id WHERE p.company_id=$1 AND p.id=$2 AND p.active=1";
/// Organization `lifecycle_read_recommended_pay` (6 binds).
pub const SQL_RECOMMENDED_PAY: &str = "SELECT d.currency,d.monthly_amount_minor FROM position_pay_defaults d JOIN organization_positions p ON p.id=d.position_id WHERE d.company_id=$1 AND d.position_id=$2 AND ($3::text IS NULL OR p.branch_id=$4) AND ($5::text IS NULL OR p.department_id=$6) ORDER BY d.version DESC LIMIT 1";
/// `people_payroll_rd_org_level_policy` (binds `[companyId, levelId]`);
/// grant units cast to text to match the retained pg NUMERIC shape.
pub const SQL_RECOMMENDED_LEAVE: &str = "SELECT l.name level_name,max(CASE WHEN t.code='annual' THEN r.grant_units END)::text annual_days,max(CASE WHEN t.code='sick' THEN r.grant_units END)::text sick_days FROM level_leave_defaults d JOIN staff_levels l ON l.id=d.level_id JOIN (SELECT \"policy_version_id\",\"leave_type_id\",\"grant_kind\",\"grant_units\",\"accrual_units\",\"accrual_period\",\"carryover_limit\",\"employee_eligible\",\"contractor_eligible\",\"evidence_min_units\",\"evidence_purpose\",\"evidence_min_count\",\"evidence_due_stage\",\"evidence_grace_days\",\"evidence_note\",\"evidence_privacy\" FROM leave_policy_rules) r ON r.policy_version_id=d.policy_version_id JOIN (SELECT \"id\",\"company_id\",\"code\",\"name\",\"description\",\"tracked\",\"evidence_after_units\",\"evidence_note\",\"private_evidence\",\"active\",\"effective_from\",\"effective_to\",\"created_by\",\"created_at\",\"updated_at\" FROM leave_types) t ON t.id=r.leave_type_id WHERE d.company_id=$1 AND d.level_id=$2 AND d.version=(SELECT max(x.version) FROM level_leave_defaults x WHERE x.company_id=d.company_id AND x.level_id=d.level_id) GROUP BY l.name";
/// `people_payroll_rd_lifecycle_revision_definition` (3 binds).
pub const SQL_REVISION: &str = "SELECT definition::text definition FROM people_package_revisions WHERE company_id=$1 AND package_id=$2 AND revision=$3";
/// `people_payroll_rd_lifecycle_position_task` (2 binds).
pub const SQL_POSITION_TASK: &str = "SELECT 1 FROM people_preparation_tasks WHERE company_id=$1 AND position_id=$2 AND kind='position' AND status='completed'";
/// `people_payroll_rd_iam_lifecycle_linked_accounts` (9 binds).
pub const SQL_LINKED_ACCOUNTS: &str = "SELECT DISTINCT u.user_id FROM (SELECT user_id FROM (SELECT \"id\", \"user_id\", \"company_id\", \"legal_name\", \"preferred_name\", \"email\", \"phone\", \"country_code\", \"status\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"merged_into_id\", \"work_email\", \"work_phone\" FROM hr_people) hr_people WHERE company_id=$1 AND id=$2 UNION SELECT user_id FROM iam_members WHERE company_id=$3 AND person_id=$4) u LEFT JOIN iam_members m ON m.company_id=$5 AND m.user_id=u.user_id WHERE u.user_id IS NOT NULL AND (NOT $6::boolean OR COALESCE(m.status,'active')='active') AND ($7::text IS NULL OR CASE WHEN $8='local' THEN COALESCE(m.login_policy,'local')!='directory' ELSE m.login_policy='directory' AND m.connection_id=$9 END) ORDER BY u.user_id";
/// Identity `pc_lifecycle_preview_assignments` (binds
/// `[companyId, companyId, personId]`).
pub const SQL_OLD_ASSIGNMENTS: &str = "SELECT a.id,a.role,a.source,a.version FROM assignments a WHERE a.company_id=$1 AND people_person_user($2,$3,a.user_id) AND a.revoked_at IS NULL ORDER BY a.id";
/// `people_payroll_rd_lifecycle_legacy_case_row` (2 binds).
pub const SQL_LEGACY_CASE: &str = "SELECT c.id,c.version,c.status,c.kind,c.effective_at,e.branch_id,e.department_id FROM people_lifecycle_cases c JOIN hr_engagements e ON e.id=c.engagement_id AND e.company_id=c.company_id WHERE c.company_id=$1 AND c.person_id=$2 AND c.workflow='legacy' AND c.status IN ('waiting_it','pending_review','scheduled')";
/// `people_payroll_rd_lifecycle_case_row` projection (2 binds).
pub const SQL_CURRENT_CASE: &str = "SELECT workflow,status,person_id,kind,engagement_id FROM people_lifecycle_cases WHERE company_id=$1 AND id=$2";
/// `people_payroll_rd_lifecycle_active_case` (3 binds).
pub const SQL_ACTIVE_CASE: &str = "SELECT 1 FROM people_lifecycle_cases WHERE company_id=$1 AND engagement_id=$2 AND kind IN ('onboarding','transfer') AND status IN ('scheduled','completed') AND id<>$3";
/// Identity `pc_protected_person_owner` (binds
/// `[companyId, companyId, personId]`).
pub const SQL_PROTECTED_OWNER: &str = "SELECT 1 FROM assignments a LEFT JOIN iam_members m ON m.company_id=a.company_id AND m.user_id=a.user_id WHERE a.company_id=$1 AND people_person_user($2,$3,a.user_id) AND a.revoked_at IS NULL AND (a.role='holding_owner' OR m.login_policy='emergency')";
/// `people_payroll_rd_lifecycle_position_package` (2 binds).
pub const SQL_BINDING: &str = "SELECT package_id,revision FROM people_position_packages WHERE company_id=$1 AND position_id=$2";
/// Organization `lifecycle_read_save_position` (2 binds).
pub const SQL_SAVE_POSITION: &str = "SELECT level_id,branch_id,department_id FROM organization_positions WHERE company_id=$1 AND id=$2";
/// `people_payroll_rd_lifecycle_settings_definition` (1 bind).
pub const SQL_SETTINGS_DEF: &str =
    "SELECT definition::text definition FROM people_lifecycle_settings WHERE company_id=$1";
/// `people_payroll_rd_lifecycle_manager_user` (2 binds).
pub const SQL_MANAGER_USER: &str = "SELECT p.user_id FROM hr_engagements e JOIN hr_people p ON p.id=e.manager_person_id AND p.company_id=e.company_id WHERE e.id=$1 AND e.company_id=$2 AND p.status='active' AND p.merged_into_id IS NULL";
/// Identity `pc_retirement_clearance_owner` (6 binds).
pub const SQL_CLEARANCE_OWNER: &str = "SELECT 1 FROM assignments a WHERE a.company_id=$1 AND a.user_id=$2 AND iam_assignment_active(a.id,$3) AND ($4::text IS NULL OR iam_role_allows(a.role,a.company_id,$5)) AND ($6 NOT IN ('payroll','finance','directory') OR a.scope_kind='holding') LIMIT 1";
/// `people_payroll_rd_placement_current_employees` (1 bind).
pub const SQL_BATCH_PEOPLE: &str = "SELECT e.id engagement_id,e.person_id,e.status,e.position_id FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id WHERE e.company_id=$1 AND e.status!='ended' AND p.status!='archived' AND p.merged_into_id IS NULL";
/// Organization `people_placement_active_positions` (1 bind).
pub const SQL_BATCH_POSITIONS: &str =
    "SELECT id FROM organization_positions WHERE company_id=$1 AND active=1";
/// Workflow replay read (binds `[key]`).
pub const SQL_REPLAY: &str = "SELECT request_hash,result_json,operation,actor_id,record_id,authority_json FROM command_receipts WHERE command_id=$1";
/// Guard `org_guard_organization_graph` (Organization owned,
/// renumbered; snapshot binds last) — same literal as the writes slice.
pub const GUARD_ORG_GRAPH: &str = r#"((SELECT jsonb_build_object(
 'people',(SELECT jsonb_agg(p.snapshot ORDER BY p.id) FROM (SELECT person.id,person.company_id,to_jsonb(person) snapshot FROM hr_people person) p WHERE p.company_id=$1),
 'engagements',(SELECT jsonb_agg(e.snapshot ORDER BY e.id) FROM (SELECT engagement.id,engagement.company_id,to_jsonb(engagement) snapshot FROM hr_engagements engagement) e WHERE e.company_id=$2),
 'positions',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM organization_positions p WHERE p.company_id=$3),
 'levels',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM staff_levels l WHERE l.company_id=$4),
 'nodes',(SELECT jsonb_agg(to_jsonb(n) ORDER BY n.id) FROM organization_nodes n WHERE n.company_id=$5)
)::text snapshot)::jsonb = $6::jsonb)"#;
/// Guard `pp_guard_lifecycle_legacy_case` (4 binds).
pub const GUARD_LEGACY_CASE: &str = "EXISTS(SELECT 1 FROM people_lifecycle_cases WHERE id=$1 AND company_id=$2 AND person_id=$3 AND workflow='legacy' AND kind IN ('onboarding','transfer') AND version=$4 AND status IN ('waiting_it','pending_review','scheduled') AND (status!='scheduled' OR effective_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))";
/// Guard `pp_guard_lifecycle_case_version_current` (2 binds).
pub const GUARD_CASE_CURRENT: &str = "EXISTS(SELECT 1 FROM people_lifecycle_cases WHERE id=$1 AND version=$2 AND status IN ('draft','waiting_it'))";
/// Guard `pp_guard_lifecycle_case_noop` (1 bind).
pub const GUARD_CASE_NOOP: &str = "$1=0";
/// Guard `pp_guard_lifecycle_position_package` (4 binds).
pub const GUARD_PREPARED_PACKAGE: &str = "EXISTS(SELECT 1 FROM people_position_packages WHERE company_id=$1 AND position_id=$2 AND package_id=$3 AND revision=$4)";
/// Identity `pc_protected_person_guard` (6 binds).
pub const GUARD_PROTECTED_PERSON: &str = "NOT people_person_user($1,$2,$3) AND NOT EXISTS(SELECT 1 FROM assignments a LEFT JOIN iam_members m ON m.company_id=a.company_id AND m.user_id=a.user_id WHERE a.company_id=$4 AND people_person_user($5,$6,a.user_id) AND a.revoked_at IS NULL AND (a.role='holding_owner' OR m.login_policy='emergency'))";
/// Identity `pc_assignment_lifecycle_clearance` (5 binds).
pub const GUARD_CLEARANCE_OWNER: &str = "EXISTS(SELECT 1 FROM assignments WHERE company_id=$1 AND user_id=$2 AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND ($3::text IS NULL OR iam_role_allows(role,company_id,$4)) AND ($5 NOT IN ('payroll','finance','directory') OR scope_kind='holding'))";
/// `people_lifecycle_stmt_1` legacy case cancel (3 binds).
pub const STMT1_LEGACY_CANCEL: &str = "UPDATE people_lifecycle_cases SET status='cancelled',version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3";
/// Identity `pc_lifecycle_revoke_case_assignments` (2 binds).
pub const STMT_REVOKE: &str = "UPDATE assignments SET revoked_at=$1,version=version+1 WHERE id IN (SELECT assignment_id FROM (SELECT \"id\", \"company_id\", \"case_id\", \"user_id\", \"grant_index\", \"definition\", \"review_id\", \"assignment_id\" FROM people_lifecycle_grants) people_lifecycle_grants WHERE case_id=$2) AND revoked_at IS NULL";
/// Identity owner-write `w_9a1fec78b9d4` review fail by payload
/// case id (2 binds).
pub const STMT_FAIL_REVIEW: &str = "UPDATE iam_reviews SET status='failed',version=version+1 WHERE company_id=$1 AND payload->>'caseId'=$2 AND kind IN ('people.lifecycle.grant','people.lifecycle.activate') AND status='pending'";
/// `people_lifecycle_stmt_2` legacy task cancel (3 binds).
pub const STMT2_LEGACY_TASKS: &str = "UPDATE people_preparation_tasks SET status='cancelled',version=version+1,updated_at=$1 WHERE company_id=$2 AND case_id=$3 AND status='pending'";
/// Workflow `wf_native_people_lifecycle_audit_effects_19` (10 binds).
pub const STMT_AUDIT_SUPERSEDE: &str = "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,'people_lifecycle',$6,$7,$8,$9,(SELECT authority_json FROM command_receipts WHERE command_id=$10))";
/// `people_lifecycle_stmt_3` case upsert (13 binds).
pub const STMT3_CASE_UPSERT: &str = "INSERT INTO people_lifecycle_cases(id,company_id,person_id,engagement_id,kind,status,version,effective_at,package_id,package_revision,definition,created_by,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13) ON CONFLICT(id) DO UPDATE SET status=excluded.status,version=excluded.version,effective_at=excluded.effective_at,package_id=excluded.package_id,package_revision=excluded.package_revision,definition=excluded.definition,updated_at=excluded.updated_at";
/// `people_lifecycle_stmt_4` case snapshot (4 binds).
pub const STMT4_SNAPSHOT: &str = "UPDATE people_lifecycle_cases SET review_snapshot=$1,authorizing_assignment_id=$2,workflow=$3 WHERE id=$4";
/// `people_lifecycle_stmt_5` access cutoff (4 binds).
pub const STMT5_CUTOFF: &str = "INSERT INTO people_access_cutoffs(company_id,person_id,case_id,effective_at) VALUES($1,$2,$3,$4)";
/// `people_lifecycle_stmt_6` departure reason (3 binds).
pub const STMT6_DEPARTURE: &str =
    "UPDATE people_lifecycle_cases SET departure_reason=$1 WHERE id=$2 AND company_id=$3";
/// `people_lifecycle_stmt_7` clearance task (10 binds).
pub const STMT7_CLEARANCE_TASK: &str = "INSERT INTO people_preparation_tasks(id,company_id,case_id,kind,title,assignee_id,updated_at,privileged,due_date,responsibility,clearance_type) VALUES($1,$2,$3,'lifecycle',$4,$5,$6,$7,$8,$9,$10)";
/// `people_lifecycle_stmt_8` generic task (7 binds).
pub const STMT8_GENERIC_TASK: &str = "INSERT INTO people_preparation_tasks(id,company_id,case_id,kind,title,assignee_id,updated_at,privileged) VALUES($1,$2,$3,'lifecycle',$4,$5,$6,$7) ON CONFLICT(id) DO NOTHING";

pub const ALL_STATEMENTS: [&str; 41] = [
    SQL_ENGAGEMENT,
    SQL_PREVIEW_POSITION,
    SQL_RECOMMENDED_PAY,
    SQL_RECOMMENDED_LEAVE,
    SQL_REVISION,
    SQL_POSITION_TASK,
    SQL_LINKED_ACCOUNTS,
    SQL_OLD_ASSIGNMENTS,
    SQL_LEGACY_CASE,
    SQL_CURRENT_CASE,
    SQL_ACTIVE_CASE,
    SQL_PROTECTED_OWNER,
    SQL_BINDING,
    SQL_SAVE_POSITION,
    SQL_SETTINGS_DEF,
    SQL_MANAGER_USER,
    SQL_CLEARANCE_OWNER,
    SQL_BATCH_PEOPLE,
    SQL_BATCH_POSITIONS,
    SQL_REPLAY,
    GUARD_ORG_GRAPH,
    GUARD_LEGACY_CASE,
    GUARD_CASE_CURRENT,
    GUARD_CASE_NOOP,
    GUARD_PREPARED_PACKAGE,
    GUARD_PROTECTED_PERSON,
    GUARD_CLEARANCE_OWNER,
    STMT1_LEGACY_CANCEL,
    STMT_REVOKE,
    STMT_FAIL_REVIEW,
    STMT2_LEGACY_TASKS,
    STMT_AUDIT_SUPERSEDE,
    STMT3_CASE_UPSERT,
    STMT4_SNAPSHOT,
    STMT5_CUTOFF,
    STMT6_DEPARTURE,
    STMT7_CLEARANCE_TASK,
    STMT8_GENERIC_TASK,
    // Ledger + receipt statements (inserted by helpers below).
    "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
    "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$7,$9,$10) ON CONFLICT(id) DO NOTHING",
    "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
];

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get::<String, _>(column).map_err(|_| unavailable())
}

fn optional_text(
    row: &sqlx::postgres::PgRow,
    column: &str,
) -> Result<Option<String>, BusinessError> {
    row.try_get::<Option<String>, _>(column)
        .map_err(|_| unavailable())
}

fn integer(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    row.try_get::<i64, _>(column).map_err(|_| unavailable())
}

fn optional_integer(
    row: &sqlx::postgres::PgRow,
    column: &str,
) -> Result<Option<i64>, BusinessError> {
    row.try_get::<Option<i64>, _>(column)
        .map_err(|_| unavailable())
}

/// One Pg store implementing the case reads and write units.
pub struct PgCaseWrites {
    pool: DatabasePool,
}

impl PgCaseWrites {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    fn unit(&self) -> PgUnitOfWork {
        PgUnitOfWork::new(self.pool.clone())
    }
}

impl CaseReads for PgCaseWrites {
    fn engagement_row<'a>(
        &'a self,
        company_id: &'a str,
        person_id: &'a str,
        engagement_id: &'a str,
    ) -> CaseFuture<'a, Option<EngagementRow>> {
        let company_id = company_id.to_owned();
        let person_id = person_id.to_owned();
        let engagement_id = engagement_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_ENGAGEMENT))
                .bind(&engagement_id)
                .bind(&person_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(EngagementRow {
                    id: text(row, "id")?,
                    person_id: text(row, "person_id")?,
                    company_id: text(row, "company_id")?,
                    branch_id: optional_text(row, "branch_id")?,
                    department_id: optional_text(row, "department_id")?,
                    worker_type: text(row, "worker_type")?,
                    employment_type: text(row, "employment_type")?,
                    status: text(row, "status")?,
                    start_date: text(row, "start_date")?,
                    end_date: optional_text(row, "end_date")?,
                    manager_person_id: optional_text(row, "manager_person_id")?,
                    job_title: text(row, "job_title")?,
                    currency: text(row, "currency")?,
                    version: integer(row, "version")?,
                    created_by: text(row, "created_by")?,
                    created_at: integer(row, "created_at")?,
                    updated_at: integer(row, "updated_at")?,
                    pay_group_id: optional_text(row, "pay_group_id")?,
                    level_id: optional_text(row, "level_id")?,
                    position_id: optional_text(row, "position_id")?,
                    legal_name: text(row, "legal_name")?,
                    user_id: optional_text(row, "user_id")?,
                    person_status: text(row, "person_status")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn preview_position<'a>(
        &'a self,
        company_id: &'a str,
        position_id: &'a str,
    ) -> CaseFuture<'a, Option<PreviewPositionRow>> {
        let company_id = company_id.to_owned();
        let position_id = position_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_PREVIEW_POSITION))
                .bind(&company_id)
                .bind(&position_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(PreviewPositionRow {
                    id: text(row, "id")?,
                    branch_id: optional_text(row, "branch_id")?,
                    department_id: optional_text(row, "department_id")?,
                    level_id: text(row, "level_id")?,
                    package_id: optional_text(row, "package_id")?,
                    revision: optional_integer(row, "revision")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn recommended_pay<'a>(
        &'a self,
        company_id: &'a str,
        position_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CaseFuture<'a, Option<RecommendedPay>> {
        let company_id = company_id.to_owned();
        let position_id = position_id.to_owned();
        let branch_id = branch_id.map(ToOwned::to_owned);
        let department_id = department_id.map(ToOwned::to_owned);
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_RECOMMENDED_PAY))
                .bind(&company_id)
                .bind(&position_id)
                .bind(&branch_id)
                .bind(&branch_id)
                .bind(&department_id)
                .bind(&department_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(RecommendedPay {
                    currency: text(row, "currency")?,
                    monthly_amount_minor: integer(row, "monthly_amount_minor")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn recommended_leave<'a>(
        &'a self,
        company_id: &'a str,
        level_id: &'a str,
    ) -> CaseFuture<'a, Option<RecommendedLeave>> {
        let company_id = company_id.to_owned();
        let level_id = level_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_RECOMMENDED_LEAVE))
                .bind(&company_id)
                .bind(&level_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(RecommendedLeave {
                    level_name: text(row, "level_name")?,
                    annual_days: optional_text(row, "annual_days")?,
                    sick_days: optional_text(row, "sick_days")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn revision_definition<'a>(
        &'a self,
        company_id: &'a str,
        package_id: &'a str,
        revision: Option<i64>,
    ) -> CaseFuture<'a, Option<String>> {
        let company_id = company_id.to_owned();
        let package_id = package_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_REVISION))
                .bind(&company_id)
                .bind(&package_id)
                .bind(revision)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(text(row, "definition")?)),
                None => Ok(None),
            }
        })
    }

    fn position_task_done<'a>(
        &'a self,
        company_id: &'a str,
        position_id: &'a str,
    ) -> CaseFuture<'a, bool> {
        let company_id = company_id.to_owned();
        let position_id = position_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_POSITION_TASK))
                .bind(&company_id)
                .bind(&position_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn linked_accounts<'a>(
        &'a self,
        company_id: &'a str,
        person_id: &'a str,
        active_only: bool,
        account: Option<&'a str>,
        connection_id: Option<&'a str>,
    ) -> CaseFuture<'a, Vec<String>> {
        let company_id = company_id.to_owned();
        let person_id = person_id.to_owned();
        let account = account.map(ToOwned::to_owned);
        let connection_id = connection_id.map(ToOwned::to_owned);
        Box::pin(async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_LINKED_ACCOUNTS))
                .bind(&company_id)
                .bind(&person_id)
                .bind(&company_id)
                .bind(&person_id)
                .bind(&company_id)
                .bind(active_only)
                .bind(&account)
                .bind(&account)
                .bind(&connection_id)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                out.push(text(row, "user_id")?);
            }
            Ok(out)
        })
    }

    fn old_assignments<'a>(
        &'a self,
        company_id: &'a str,
        person_id: &'a str,
    ) -> CaseFuture<'a, Vec<OldGrant>> {
        let company_id = company_id.to_owned();
        let person_id = person_id.to_owned();
        Box::pin(async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_OLD_ASSIGNMENTS))
                .bind(&company_id)
                .bind(&company_id)
                .bind(&person_id)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                out.push(OldGrant {
                    id: text(row, "id")?,
                    role: text(row, "role")?,
                    source: text(row, "source")?,
                    version: integer(row, "version")?,
                });
            }
            Ok(out)
        })
    }

    fn legacy_case<'a>(
        &'a self,
        company_id: &'a str,
        person_id: &'a str,
    ) -> CaseFuture<'a, Option<LegacyCaseRow>> {
        let company_id = company_id.to_owned();
        let person_id = person_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_LEGACY_CASE))
                .bind(&company_id)
                .bind(&person_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(LegacyCaseRow {
                    id: text(row, "id")?,
                    version: integer(row, "version")?,
                    status: text(row, "status")?,
                    kind: text(row, "kind")?,
                    effective_at: integer(row, "effective_at")?,
                    branch_id: optional_text(row, "branch_id")?,
                    department_id: optional_text(row, "department_id")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn current_case<'a>(
        &'a self,
        company_id: &'a str,
        case_id: &'a str,
    ) -> CaseFuture<'a, Option<CurrentCase>> {
        let company_id = company_id.to_owned();
        let case_id = case_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_CURRENT_CASE))
                .bind(&company_id)
                .bind(&case_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(CurrentCase {
                    workflow: optional_text(row, "workflow")?,
                    status: text(row, "status")?,
                    person_id: text(row, "person_id")?,
                    kind: text(row, "kind")?,
                    engagement_id: text(row, "engagement_id")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn active_case<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
        exclude_id: &'a str,
    ) -> CaseFuture<'a, bool> {
        let company_id = company_id.to_owned();
        let engagement_id = engagement_id.to_owned();
        let exclude_id = exclude_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_ACTIVE_CASE))
                .bind(&company_id)
                .bind(&engagement_id)
                .bind(&exclude_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn protected_owner<'a>(
        &'a self,
        company_id: &'a str,
        person_id: &'a str,
    ) -> CaseFuture<'a, bool> {
        let company_id = company_id.to_owned();
        let person_id = person_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_PROTECTED_OWNER))
                .bind(&company_id)
                .bind(&company_id)
                .bind(&person_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn binding<'a>(
        &'a self,
        company_id: &'a str,
        position_id: &'a str,
    ) -> CaseFuture<'a, Option<Binding>> {
        let company_id = company_id.to_owned();
        let position_id = position_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_BINDING))
                .bind(&company_id)
                .bind(&position_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(Binding {
                    package_id: text(row, "package_id")?,
                    revision: integer(row, "revision")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn save_position<'a>(
        &'a self,
        company_id: &'a str,
        position_id: &'a str,
    ) -> CaseFuture<'a, Option<SavePosition>> {
        let company_id = company_id.to_owned();
        let position_id = position_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_SAVE_POSITION))
                .bind(&company_id)
                .bind(&position_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(SavePosition {
                    level_id: text(row, "level_id")?,
                    branch_id: optional_text(row, "branch_id")?,
                    department_id: optional_text(row, "department_id")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn settings_def<'a>(&'a self, company_id: &'a str) -> CaseFuture<'a, Option<SettingsDef>> {
        let company_id = company_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_SETTINGS_DEF))
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(parse_settings_def(&text(row, "definition")?)?)),
                None => Ok(None),
            }
        })
    }

    fn manager_user<'a>(
        &'a self,
        engagement_id: &'a str,
        company_id: &'a str,
    ) -> CaseFuture<'a, Option<String>> {
        let engagement_id = engagement_id.to_owned();
        let company_id = company_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_MANAGER_USER))
                .bind(&engagement_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => optional_text(row, "user_id"),
                None => Ok(None),
            }
        })
    }

    fn clearance_eligible<'a>(
        &'a self,
        company_id: &'a str,
        user_id: &'a str,
        kind: &'a str,
        permission: Option<&'a str>,
        now_ms: i64,
    ) -> CaseFuture<'a, bool> {
        let company_id = company_id.to_owned();
        let user_id = user_id.to_owned();
        let kind = kind.to_owned();
        let permission = permission.map(ToOwned::to_owned);
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_CLEARANCE_OWNER))
                .bind(&company_id)
                .bind(&user_id)
                .bind(now_ms)
                .bind(&permission)
                .bind(&permission)
                .bind(&kind)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn batch_people<'a>(&'a self, company_id: &'a str) -> CaseFuture<'a, Vec<CurrentEmployee>> {
        let company_id = company_id.to_owned();
        Box::pin(async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_BATCH_PEOPLE))
                .bind(&company_id)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                out.push(CurrentEmployee {
                    engagement_id: text(row, "engagement_id")?,
                    person_id: text(row, "person_id")?,
                    status: text(row, "status")?,
                    position_id: optional_text(row, "position_id")?,
                });
            }
            Ok(out)
        })
    }

    fn batch_positions<'a>(&'a self, company_id: &'a str) -> CaseFuture<'a, Vec<String>> {
        let company_id = company_id.to_owned();
        Box::pin(async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_BATCH_POSITIONS))
                .bind(&company_id)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                out.push(text(row, "id")?);
            }
            Ok(out)
        })
    }
}

type TxError = PgTransactionError<BusinessError>;

fn biz(error: BusinessError) -> TxError {
    PgTransactionError::Business(error)
}

fn map_tx(error: TxError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn conflict() -> BusinessError {
    err(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn key_gate(key: &str) -> Result<(), BusinessError> {
    if !valid_commit_key(key) {
        return Err(err(
            FailureKind::InvalidInput,
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        ));
    }
    Ok(())
}

fn prior_result<T: serde::de::DeserializeOwned>(
    stored_hash: &str,
    raw: Option<String>,
    expected: &str,
) -> Result<T, BusinessError> {
    if stored_hash != expected {
        return Err(conflict());
    }
    let text = raw.ok_or_else(unavailable)?;
    serde_json::from_str(&text).map_err(|_| unavailable())
}

fn receipt_owner_matches(
    saved_operation: &str,
    saved_actor: &str,
    saved_record: &str,
    saved_authority: Option<&str>,
    actor: &LifecycleActor,
    operation: &str,
    record_id: &str,
) -> bool {
    if saved_operation != operation || saved_actor != actor.user_id || saved_record != record_id {
        return false;
    }
    let Some(saved_authority) = saved_authority else {
        return false;
    };
    let Ok(authority) = serde_json::from_str::<Value>(saved_authority) else {
        return false;
    };
    authority.get("companyId").and_then(Value::as_str) == Some(actor.company_id.as_str())
}

async fn replay_in_tx<T: serde::de::DeserializeOwned>(
    connection: &mut sqlx::PgConnection,
    actor: &LifecycleActor,
    operation: &str,
    record_id: &str,
    key: &str,
    hash: &str,
) -> Result<Option<T>, TxError> {
    let prior = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY))
        .bind(key)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    match &prior {
        Some(row) => {
            let stored: String = row
                .try_get("request_hash")
                .map_err(|_| biz(unavailable()))?;
            let saved_operation: String =
                row.try_get("operation").map_err(|_| biz(unavailable()))?;
            let saved_actor: String =
                row.try_get("actor_id").map_err(|_| biz(unavailable()))?;
            let saved_record: String =
                row.try_get("record_id").map_err(|_| biz(unavailable()))?;
            let saved_authority: Option<String> = row
                .try_get("authority_json")
                .map_err(|_| biz(unavailable()))?;
            if !receipt_owner_matches(
                &saved_operation,
                &saved_actor,
                &saved_record,
                saved_authority.as_deref(),
                actor,
                operation,
                record_id,
            ) {
                return Err(biz(conflict()));
            }
            let raw: Option<String> = row.try_get("result_json").map_err(|_| biz(unavailable()))?;
            Ok(Some(prior_result(&stored, raw, hash).map_err(biz)?))
        }
        None => Ok(None),
    }
}

fn authority_json(actor: &LifecycleActor) -> String {
    serde_json::json!({
        "role": "",
        "assignmentId": actor.assignment_id,
        "companyId": actor.company_id,
        "branchId": serde_json::Value::Null,
        "departmentId": serde_json::Value::Null,
        "userId": actor.user_id,
    })
    .to_string()
}

/// Receipt insert first (landed hire pattern): the supersede
/// audit step reads `authority_json` back from this row inside
/// the same transaction, exactly as the retained commit does.
#[allow(clippy::too_many_arguments)]
async fn insert_receipt<T: serde::Serialize>(
    connection: &mut sqlx::PgConnection,
    actor: &LifecycleActor,
    key: &str,
    operation: &str,
    record_id: &str,
    result: &T,
    hash: &str,
    now_ms: i64,
) -> Result<(), TxError> {
    let changed = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind(operation)
    .bind(&actor.user_id)
    .bind(hash)
    .bind(record_id)
    .bind(serde_json::to_string(result).map_err(|_| biz(unavailable()))?)
    .bind(now_ms)
    .bind(authority_json(actor))
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?
    .rows_affected();
    if changed != 1 {
        return Err(biz(conflict()));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn insert_audit_outbox(
    connection: &mut sqlx::PgConnection,
    actor: &LifecycleActor,
    key: &str,
    operation: &str,
    record_type: &str,
    audit_stem: &str,
    record_id: &str,
    version: i64,
    state: &str,
    now_ms: i64,
) -> Result<(), TxError> {
    let authority = authority_json(actor);
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$7,$9,$10) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("{audit_stem}-audit-{key}"))
    .bind(key)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(operation)
    .bind(record_type)
    .bind(record_id)
    .bind(version)
    .bind(now_ms)
    .bind(&authority)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?;
    let payload = serde_json::json!({
        "authority": serde_json::from_str::<Value>(&authority).unwrap_or(Value::Null),
        "id": record_id,
        "state": state,
        "companyId": actor.company_id,
        "version": version,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("{audit_stem}-outbox-{key}"))
    .bind(key)
    .bind(operation)
    .bind(record_type)
    .bind(record_id)
    .bind(version)
    .bind(payload)
    .bind(now_ms)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?;
    Ok(())
}

fn planned_args(values: &[Value]) -> Result<sqlx::postgres::PgArguments, BusinessError> {
    let mut args = sqlx::postgres::PgArguments::default();
    for value in values {
        match value {
            Value::Null => args.add(None::<String>),
            Value::Bool(flag) => args.add(*flag),
            Value::String(text) => args.add(text.as_str()),
            Value::Number(number) => {
                if let Some(int) = number.as_i64() {
                    args.add(int)
                } else if let Some(uint) = number.as_u64() {
                    match i64::try_from(uint) {
                        Ok(int) => args.add(int),
                        Err(_) => args.add(uint as f64),
                    }
                } else if let Some(float) = number.as_f64() {
                    args.add(float)
                } else {
                    return Err(unavailable());
                }
            }
            _ => return Err(unavailable()),
        }
        .map_err(|_| unavailable())?;
    }
    Ok(args)
}

async fn execute_planned(
    connection: &mut sqlx::PgConnection,
    planned: &PlannedStatement,
) -> Result<(), TxError> {
    let args = planned_args(&planned.values).map_err(biz)?;
    sqlx::query_with(sqlx::AssertSqlSafe(planned.sql.clone()), args)
        .execute(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    Ok(())
}

async fn guard_scalar(
    connection: &mut sqlx::PgConnection,
    condition: &str,
    args: sqlx::postgres::PgArguments,
) -> Result<bool, TxError> {
    let row = sqlx::query_with(sqlx::AssertSqlSafe(format!("SELECT ({condition})")), args)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    row.try_get::<bool, _>(0).map_err(|_| biz(unavailable()))
}

fn mixed_args(strings: &[&str], ints: &[i64]) -> Result<sqlx::postgres::PgArguments, TxError> {
    let mut args = sqlx::postgres::PgArguments::default();
    for value in strings {
        args.add(*value).map_err(|_| biz(unavailable()))?;
    }
    for value in ints {
        args.add(*value).map_err(|_| biz(unavailable()))?;
    }
    Ok(args)
}

/// One evaluated save inside an open transaction, retained step
/// order: replay, receipt, org guard, legacy-supersede effects,
/// case-version guard, case upsert, snapshot, outgoing cutoff,
/// prepared-package guard, departure reason, tasks, ledger tail.
async fn apply_plan(
    connection: &mut sqlx::PgConnection,
    actor: &LifecycleActor,
    plan: &SavePlan,
    org_snapshot: &str,
    key: &str,
    hash: &str,
    now_ms: i64,
) -> Result<SaveResult, TxError> {
    if let Some(prior) =
        replay_in_tx::<SaveResult>(&mut *connection, actor, plan.operation, &plan.record_id, key, hash)
            .await?
    {
        return Ok(prior);
    }
    insert_receipt(
        connection,
        actor,
        key,
        plan.operation,
        &plan.record_id,
        &plan.result,
        hash,
        now_ms,
    )
    .await?;
    let company = &actor.company_id;
    let expected_version = plan.version - 1;
    let graph_args = {
        let mut args = sqlx::postgres::PgArguments::default();
        for _ in 0..5 {
            args.add(company.as_str()).map_err(|_| biz(unavailable()))?;
        }
        args.add(org_snapshot).map_err(|_| biz(unavailable()))?;
        args
    };
    if !guard_scalar(connection, GUARD_ORG_GRAPH, graph_args).await? {
        return Err(biz(changed(
            "The Company organization changed. Refresh before saving.",
        )));
    }
    if let Some(legacy) = &plan.legacy {
        let legacy_args = {
            let mut args = sqlx::postgres::PgArguments::default();
            args.add(legacy.id.as_str())
                .map_err(|_| biz(unavailable()))?;
            args.add(company.as_str()).map_err(|_| biz(unavailable()))?;
            args.add(plan.person_id.as_str())
                .map_err(|_| biz(unavailable()))?;
            args.add(legacy.version).map_err(|_| biz(unavailable()))?;
            args
        };
        if !guard_scalar(connection, GUARD_LEGACY_CASE, legacy_args).await? {
            return Err(biz(changed(
                "The existing access case changed. Preview the HR placement again.",
            )));
        }
        sqlx::query(sqlx::AssertSqlSafe(STMT1_LEGACY_CANCEL))
            .bind(now_ms)
            .bind(&legacy.id)
            .bind(company)
            .execute(&mut *connection)
            .await
            .map_err(|_| biz(unavailable()))?;
        sqlx::query(sqlx::AssertSqlSafe(STMT_REVOKE))
            .bind(now_ms)
            .bind(&legacy.id)
            .execute(&mut *connection)
            .await
            .map_err(|_| biz(unavailable()))?;
        sqlx::query(sqlx::AssertSqlSafe(STMT_FAIL_REVIEW))
            .bind(company)
            .bind(&legacy.id)
            .execute(&mut *connection)
            .await
            .map_err(|_| biz(unavailable()))?;
        sqlx::query(sqlx::AssertSqlSafe(STMT2_LEGACY_TASKS))
            .bind(now_ms)
            .bind(company)
            .bind(&legacy.id)
            .execute(&mut *connection)
            .await
            .map_err(|_| biz(unavailable()))?;
        sqlx::query(sqlx::AssertSqlSafe(STMT_AUDIT_SUPERSEDE))
            .bind(format!("audit-supersede-{key}"))
            .bind(key)
            .bind(&actor.user_id)
            .bind(&actor.assignment_id)
            .bind("people.lifecycle.supersede")
            .bind(&legacy.id)
            .bind(legacy.version + 1)
            .bind(format!("Superseded by HR placement {}", plan.record_id))
            .bind(now_ms)
            .bind(key)
            .execute(&mut *connection)
            .await
            .map_err(|_| biz(unavailable()))?;
    }
    let case_ok = if plan.case_current_guard {
        let args = mixed_args(&[&plan.record_id], &[expected_version])?;
        guard_scalar(connection, GUARD_CASE_CURRENT, args).await?
    } else {
        let mut args = sqlx::postgres::PgArguments::default();
        args.add(expected_version).map_err(|_| biz(unavailable()))?;
        guard_scalar(connection, GUARD_CASE_NOOP, args).await?
    };
    if !case_ok {
        return Err(biz(changed(
            "Only this person's draft or waiting case can be edited.",
        )));
    }
    sqlx::query(sqlx::AssertSqlSafe(STMT3_CASE_UPSERT))
        .bind(&plan.record_id)
        .bind(company)
        .bind(&plan.person_id)
        .bind(&plan.engagement_id)
        .bind(&plan.kind)
        .bind(&plan.state)
        .bind(plan.version)
        .bind(plan.effective_at)
        .bind(plan.binding.as_ref().map(|b| b.package_id.as_str()))
        .bind(plan.binding.as_ref().map(|b| b.revision))
        .bind(&plan.input_json)
        .bind(&actor.user_id)
        .bind(now_ms)
        .execute(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    sqlx::query(sqlx::AssertSqlSafe(STMT4_SNAPSHOT))
        .bind(&plan.snapshot_json)
        .bind(&actor.assignment_id)
        .bind(if plan.placement_only {
            "placement"
        } else {
            "legacy"
        })
        .bind(&plan.record_id)
        .execute(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    if plan.outgoing_cutoff {
        let args = {
            let mut a = sqlx::postgres::PgArguments::default();
            a.add(company.as_str()).map_err(|_| biz(unavailable()))?;
            a.add(plan.person_id.as_str())
                .map_err(|_| biz(unavailable()))?;
            a.add(actor.user_id.as_str())
                .map_err(|_| biz(unavailable()))?;
            a.add(company.as_str()).map_err(|_| biz(unavailable()))?;
            a.add(company.as_str()).map_err(|_| biz(unavailable()))?;
            a.add(plan.person_id.as_str())
                .map_err(|_| biz(unavailable()))?;
            a
        };
        if !guard_scalar(connection, GUARD_PROTECTED_PERSON, args).await? {
            return Err(biz(err(
                FailureKind::Conflict,
                "PROTECTED_ADMINISTRATOR",
                "Use the protected administrator workflow before ending this person's access.",
            )));
        }
        sqlx::query(sqlx::AssertSqlSafe(STMT5_CUTOFF))
            .bind(company)
            .bind(&plan.person_id)
            .bind(&plan.record_id)
            .bind(plan.effective_at)
            .execute(&mut *connection)
            .await
            .map_err(|_| biz(unavailable()))?;
    }
    if plan.operation == OP_SUBMIT
        && let (Some(binding), Some(position_id)) = (&plan.binding, &plan.position_id)
    {
        let args = {
            let mut a = sqlx::postgres::PgArguments::default();
            a.add(company.as_str()).map_err(|_| biz(unavailable()))?;
            a.add(position_id.as_str())
                .map_err(|_| biz(unavailable()))?;
            a.add(binding.package_id.as_str())
                .map_err(|_| biz(unavailable()))?;
            a.add(binding.revision).map_err(|_| biz(unavailable()))?;
            a
        };
        if !guard_scalar(connection, GUARD_PREPARED_PACKAGE, args).await? {
            return Err(biz(changed(
                "IT has not prepared this position's access package.",
            )));
        }
    }
    sqlx::query(sqlx::AssertSqlSafe(STMT6_DEPARTURE))
        .bind(&plan.departure_reason)
        .bind(&plan.record_id)
        .bind(company)
        .execute(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    for task in &plan.clearance_tasks {
        if let Some(owner) = &task.owner {
            let permission = clearance_permission(&task.kind).map(ToOwned::to_owned);
            let args = {
                let mut a = sqlx::postgres::PgArguments::default();
                a.add(company.as_str()).map_err(|_| biz(unavailable()))?;
                a.add(owner.as_str()).map_err(|_| biz(unavailable()))?;
                a.add(permission.as_deref())
                    .map_err(|_| biz(unavailable()))?;
                a.add(permission.as_deref())
                    .map_err(|_| biz(unavailable()))?;
                a.add(task.kind.as_str()).map_err(|_| biz(unavailable()))?;
                a
            };
            if !guard_scalar(connection, GUARD_CLEARANCE_OWNER, args).await? {
                return Err(biz(err(
                    FailureKind::InvalidInput,
                    "CLEARANCE_ASSIGNEE",
                    "Choose a currently eligible clearance owner.",
                )));
            }
        }
        sqlx::query(sqlx::AssertSqlSafe(STMT7_CLEARANCE_TASK))
            .bind(&task.task_id)
            .bind(company)
            .bind(&plan.record_id)
            .bind(&task.label)
            .bind(&task.owner)
            .bind(now_ms)
            .bind(task.privileged)
            .bind(&task.due_date)
            .bind(&task.kind)
            .bind(&task.kind)
            .execute(&mut *connection)
            .await
            .map_err(|_| biz(unavailable()))?;
        if let Some(planned) = &task.notify {
            execute_planned(&mut *connection, planned).await?;
        }
    }
    for task in &plan.generic_tasks {
        sqlx::query(sqlx::AssertSqlSafe(STMT8_GENERIC_TASK))
            .bind(&task.task_id)
            .bind(company)
            .bind(&plan.record_id)
            .bind(&task.title)
            .bind(&plan.it_assignee_id)
            .bind(now_ms)
            .bind(task.privileged)
            .execute(&mut *connection)
            .await
            .map_err(|_| biz(unavailable()))?;
    }
    insert_audit_outbox(
        connection,
        actor,
        key,
        plan.operation,
        "people_lifecycle_case",
        "people-lifecycle-case",
        &plan.record_id,
        plan.version,
        &plan.state,
        now_ms,
    )
    .await?;
    Ok(plan.result.clone())
}

async fn replay_on_pool<T: serde::de::DeserializeOwned>(
    pool: &DatabasePool,
    key: &str,
    hash: &str,
) -> Result<Option<T>, BusinessError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY))
        .bind(key)
        .fetch_optional(pool.raw())
        .await
        .map_err(|_| unavailable())?;
    match &row {
        Some(row) => {
            let stored: String = row.try_get("request_hash").map_err(|_| unavailable())?;
            let raw: Option<String> = row.try_get("result_json").map_err(|_| unavailable())?;
            Ok(Some(prior_result(&stored, raw, hash)?))
        }
        None => Ok(None),
    }
}

impl CaseUnit for PgCaseWrites {
    fn replay_case<'a>(&'a self, key: &'a str, hash: &str) -> CaseFuture<'a, Option<SaveResult>> {
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move { replay_on_pool(&self.pool, &key, &hash).await })
    }

    fn commit_case<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        plan: &'a SavePlan,
        org_snapshot: &'a str,
        key: &'a str,
        hash: &str,
        now_ms: i64,
    ) -> CaseFuture<'a, SaveResult> {
        let actor = actor.clone();
        let plan = plan.clone();
        let snapshot = org_snapshot.to_owned();
        let key = key.to_owned();
        let hash = hash.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let plan = plan.clone();
                let snapshot = snapshot.clone();
                let key = key.clone();
                let hash = hash.clone();
                Box::pin(async move {
                    apply_plan(
                        &mut *connection,
                        &actor,
                        &plan,
                        &snapshot,
                        &key,
                        &hash,
                        now_ms,
                    )
                    .await
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn replay_batch<'a>(&'a self, key: &'a str, hash: &str) -> CaseFuture<'a, Option<BatchResult>> {
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move { replay_on_pool(&self.pool, &key, &hash).await })
    }

    fn commit_batch<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        children: Vec<BatchChildPlan>,
        key: &'a str,
        record_id: &'a str,
        hash: &str,
        now_ms: i64,
    ) -> CaseFuture<'a, BatchResult> {
        let actor = actor.clone();
        let key = key.to_owned();
        let record_id = record_id.to_owned();
        let hash = hash.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let key = key.clone();
                let record_id = record_id.clone();
                let hash = hash.clone();
                let children = children.clone();
                Box::pin(async move {
                    if let Some(prior) = replay_in_tx::<BatchResult>(
                        &mut *connection,
                        &actor,
                        OP_BATCH_SUBMIT,
                        &record_id,
                        &key,
                        &hash,
                    )
                    .await?
                    {
                        return Ok(prior);
                    }
                    let mut ids = Vec::with_capacity(children.len());
                    for child in &children {
                        let result = apply_plan(
                            &mut *connection,
                            &actor,
                            &child.plan,
                            &child.org_snapshot,
                            &child.key,
                            &child.hash,
                            now_ms,
                        )
                        .await?;
                        ids.push(result.id);
                    }
                    let result = BatchResult {
                        count: ids.len() as i64,
                        ids,
                    };
                    insert_receipt(
                        &mut *connection,
                        &actor,
                        &key,
                        OP_BATCH_SUBMIT,
                        &record_id,
                        &result,
                        &hash,
                        now_ms,
                    )
                    .await?;
                    insert_audit_outbox(
                        &mut *connection,
                        &actor,
                        &key,
                        OP_BATCH_SUBMIT,
                        "people_lifecycle_batch",
                        "people-lifecycle-batch",
                        &record_id,
                        1,
                        "submitted",
                        now_ms,
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn statements_keep_retained_shape() {
        assert!(STMT3_CASE_UPSERT.contains("ON CONFLICT(id) DO UPDATE"));
        assert!(STMT8_GENERIC_TASK.ends_with("ON CONFLICT(id) DO NOTHING"));
        assert!(GUARD_CASE_CURRENT.contains("status IN ('draft','waiting_it')"));
        assert!(GUARD_LEGACY_CASE.contains("workflow='legacy'"));
        assert!(SQL_ENGAGEMENT.contains("p.merged_into_id IS NULL"));
        assert_eq!(ALL_STATEMENTS.len(), 41);
        assert!(ALL_STATEMENTS.iter().all(|sql| !sql.contains('?')));
    }

    #[test]
    fn receipt_owner_requires_same_user_company_operation_and_record() {
        let actor = LifecycleActor {
            company_id: "company-1".to_owned(),
            user_id: "user-1".to_owned(),
            assignment_id: "assign-1".to_owned(),
            permissions: Vec::new(),
            branch_id: None,
            department_id: None,
        };
        let operation = OP_SUBMIT;
        let record = "lifecycle-cmd-1";
        let authority = |company: &str| {
            serde_json::json!({"companyId": company, "userId": "user-1"}).to_string()
        };
        assert!(receipt_owner_matches(
            operation,
            "user-1",
            record,
            Some(&authority("company-1")),
            &actor,
            operation,
            record,
        ));
        assert!(!receipt_owner_matches(
            operation,
            "user-2",
            record,
            Some(&authority("company-1")),
            &actor,
            operation,
            record,
        ));
        assert!(!receipt_owner_matches(
            operation,
            "user-1",
            record,
            Some(&authority("company-2")),
            &actor,
            operation,
            record,
        ));
        assert!(!receipt_owner_matches(
            OP_DRAFT,
            "user-1",
            record,
            Some(&authority("company-1")),
            &actor,
            operation,
            record,
        ));
        assert!(!receipt_owner_matches(
            operation,
            "user-1",
            "lifecycle-cmd-2",
            Some(&authority("company-1")),
            &actor,
            operation,
            record,
        ));
        assert!(!receipt_owner_matches(
            operation, "user-1", record, None, &actor, operation, record,
        ));
        assert!(!receipt_owner_matches(
            operation, "user-1", record, Some("not-json"), &actor, operation, record,
        ));
    }

    #[test]
    fn statement_digests_are_pinned() {
        let digest = |sql: &str| {
            Sha256::digest(sql.as_bytes())
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        };
        assert_eq!(
            digest(STMT3_CASE_UPSERT),
            "d861118a383bcc4650334bef242b96102f724ea4ba7de573b46d1e2803b941ed"
        );
    }
}
