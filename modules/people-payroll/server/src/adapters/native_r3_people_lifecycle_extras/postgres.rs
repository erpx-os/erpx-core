//! sqlx execution for the lifecycle extras: owner reads
//! (holding-template / settings lock rows, package impact reads,
//! case lock row + review probe, engagement person, revision
//! definitions, linked accounts, final-pay task) and
//! one-transaction staged commits (template publish update/insert,
//! adopt settings+adoption writes, package upsert/revision/
//! position-revision with publish-token recompute and package
//! validation probes, position bind with token check, request-
//! access grant inserts, final-pay guards + run/preparation/event
//! writes), each closing with the workflow ledger like the landed
//! lifecycle slices. Cross-owner probe SELECTs are renumbered
//! owner-side as in the landed cases slice.

use super::application::{BindOutcome, ExtrasFuture, ExtrasReads, ExtrasUnit, RequestAccessPlan};
use super::domain::{
    AdoptResult, BindInput, BindPerson, BindPreviewResult, BindResult, CaseRow, EngagementRow,
    ExtrasActor, FinalPayInput, FinalPayResult, FinalPayTaskRow, ImpactPerson, ImpactPosition,
    OP_FINAL_PAY, OP_PACKAGE_DRAFT, OP_PACKAGE_PUBLISH, OP_POSITION_BIND, OP_POSITION_PREVIEW,
    OP_REQUEST_ACCESS, OP_TEMPLATE_ADOPT, OP_TEMPLATE_PUBLISH, PackageCurrent, PackageDefinition,
    PackageInput, PublishInput, PublishResult, PublishedPackageRow, RequestAccessResult,
    SavePackageResult, SettingsRow, TemplateRow, ThaiPackRow, bind_token, err, package_computers,
    package_definition_json, package_preview_token, people_changed, publish_input_json,
    template_definition_json, unavailable,
};
use crate::adapters::native_r3_people_lifecycle_extras::domain::PositionRow;
use crate::adapters::native_r3_people_lifecycle_writes::valid_commit_key;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row;

/// `people_payroll_rd_holding_template` (binds `[id, holdingId]`).
pub const SQL_TEMPLATE: &str = "SELECT id,holding_id,version,name,definition::text definition_text,created_by,updated_at FROM people_holding_templates WHERE id=$1 AND holding_id=$2";
/// `pp_lock_holding_template_row` (binds `[id, holdingId]`).
pub const SQL_TEMPLATE_LOCK: &str = "SELECT id,holding_id,version,name,definition::text definition_text,created_by,updated_at FROM people_holding_templates WHERE id=$1 AND holding_id=$2 FOR UPDATE";
/// `people_payroll_rd_lifecycle_settings` (binds `[companyId]`).
pub const SQL_SETTINGS: &str = "SELECT company_id,version,definition::text definition_text FROM people_lifecycle_settings WHERE company_id=$1";
/// `pp_lock_lifecycle_settings_row` (binds `[companyId]`).
pub const SQL_SETTINGS_LOCK: &str = "SELECT company_id,version,definition::text definition_text FROM people_lifecycle_settings WHERE company_id=$1 FOR UPDATE";
/// `people_payroll_rd_org_position_packages_by_package`.
pub const SQL_IMPACT_POSITIONS: &str = "SELECT p.id,p.title,p.version FROM (SELECT \"company_id\",\"position_id\",\"package_id\",\"revision\" FROM people_position_packages) b JOIN organization_positions p ON p.id=b.position_id AND p.company_id=b.company_id WHERE b.company_id=$1 AND b.package_id=$2 ORDER BY p.id";
/// `people_payroll_rd_lifecycle_package_engagements`.
pub const SQL_IMPACT_PEOPLE: &str = "SELECT e.id,e.version,p.legal_name FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id JOIN people_position_packages b ON b.company_id=e.company_id AND b.position_id=e.position_id WHERE b.company_id=$1 AND b.package_id=$2 AND e.status!='ended' ORDER BY e.id";
/// `people_payroll_rd_lifecycle_package_revisions`.
pub const SQL_IMPACT_SNAPSHOTS: &str = "SELECT definition::text definition_text FROM people_package_revisions WHERE company_id=$1 AND package_id=$2 ORDER BY revision";
/// `people_payroll_rd_lifecycle_package_row` (preview read).
pub const SQL_PACKAGE_CURRENT: &str = "SELECT version,definition::text definition_text FROM people_access_packages WHERE company_id=$1 AND id=$2";
/// `pp_lock_lifecycle_package_row` (binds `[companyId, id]`).
pub const SQL_PACKAGE_LOCK: &str = "SELECT version,published_revision,definition::text definition_text FROM people_access_packages WHERE company_id=$1 AND id=$2 FOR UPDATE";
/// `people_payroll_rd_lifecycle_case_row` (binds `[companyId, id]`).
pub const SQL_CASE: &str = "SELECT id,version,status,person_id,engagement_id,effective_at,package_id,package_revision,definition::text definition_text FROM people_lifecycle_cases WHERE company_id=$1 AND id=$2";
/// `pp_lock_lifecycle_case_row` (binds `[companyId, id]`).
pub const SQL_CASE_LOCK: &str = "SELECT id,version,status,person_id,engagement_id,effective_at,package_id,package_revision,definition::text definition_text FROM people_lifecycle_cases WHERE company_id=$1 AND id=$2 FOR UPDATE";
/// Identity `pc_lifecycle_review_case_probe`.
pub const SQL_REVIEWS_PROBE: &str = "SELECT 1 FROM iam_reviews WHERE company_id=$1 AND payload->>'caseId'=$2 AND status IN ('pending','approved')";
/// `people_payroll_rd_lifecycle_engagement_person`.
pub const SQL_ENGAGEMENT: &str = "SELECT e.id,e.person_id,e.version,e.branch_id,e.department_id,e.position_id,e.level_id,e.manager_person_id,e.job_title,e.status,p.legal_name,p.user_id,p.status person_status,e.start_date,e.end_date FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id WHERE e.id=$1 AND e.person_id=$2 AND e.company_id=$3 AND p.merged_into_id IS NULL";
/// `people_payroll_rd_lifecycle_revision_by_key`.
pub const SQL_REVISION_DEF: &str = "SELECT definition::text definition_text FROM people_package_revisions WHERE company_id=$1 AND package_id=$2 AND revision=$3";
/// Identity linked-accounts read (landed cases-slice shape).
pub const SQL_LINKED_ACCOUNTS: &str = "SELECT DISTINCT u.user_id FROM (SELECT user_id FROM (SELECT \"id\", \"user_id\", \"company_id\", \"legal_name\", \"preferred_name\", \"email\", \"phone\", \"country_code\", \"status\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"merged_into_id\", \"work_email\", \"work_phone\" FROM hr_people) hr_people WHERE company_id=$1 AND id=$2 UNION SELECT user_id FROM iam_members WHERE company_id=$3 AND person_id=$4) u LEFT JOIN iam_members m ON m.company_id=$5 AND m.user_id=u.user_id WHERE u.user_id IS NOT NULL AND (NOT $6::boolean OR COALESCE(m.status,'active')='active') AND ($7::text IS NULL OR CASE WHEN $8='local' THEN COALESCE(m.login_policy,'local')!='directory' ELSE m.login_policy='directory' AND m.connection_id=$9 END) ORDER BY u.user_id";
/// `people_payroll_rd_payroll_final_pay_task`.
pub const SQL_FINAL_TASK: &str = "SELECT t.id,t.version,t.status,t.assignee_id,t.clearance_type,t.case_id,c.person_id,c.definition::text definition_text,e.id engagement_id,e.pay_group_id,e.currency,e.end_date FROM people_preparation_tasks t JOIN people_lifecycle_cases c ON c.id=t.case_id AND c.company_id=t.company_id JOIN hr_engagements e ON e.id=c.engagement_id AND e.company_id=c.company_id WHERE t.id=$1 AND t.company_id=$2";
/// Workflow replay read (binds `[key]`).
pub const SQL_REPLAY: &str =
    "SELECT request_hash,result_json,operation,actor_id,record_id,authority_json FROM command_receipts WHERE command_id=$1";
/// `pp_people_templates_stmt_1` (4 binds).
pub const SQL_TEMPLATE_UPDATE: &str = "UPDATE people_holding_templates SET version=version+1,name=$1,definition=$2,updated_at=$3 WHERE id=$4";
/// `pp_people_templates_stmt_2` (6 binds).
pub const SQL_TEMPLATE_INSERT: &str = "INSERT INTO people_holding_templates(id,holding_id,name,definition,created_by,updated_at) VALUES($1,$2,$3,$4,$5,$6)";
/// `pp_people_templates_stmt_3` (2 binds).
pub const SQL_SETTINGS_UPSERT: &str = "INSERT INTO people_lifecycle_settings(company_id,version,definition) VALUES($1,1,$2) ON CONFLICT(company_id) DO UPDATE SET version=people_lifecycle_settings.version+1,definition=excluded.definition";
/// `pp_people_templates_stmt_4` (4 binds).
pub const SQL_ADOPTION_RECORD: &str = "INSERT INTO people_template_adoptions(company_id,template_id,template_version,definition) VALUES($1,$2,$3,$4) ON CONFLICT(company_id,template_id) DO UPDATE SET template_version=excluded.template_version,version=people_template_adoptions.version+1,definition=excluded.definition";
/// `people_lifecycle_stmt_16` (5 binds).
pub const SQL_PACKAGE_UPSERT: &str = "INSERT INTO people_access_packages(company_id,id,version,published_revision,definition) VALUES($1,$2,$3,$4,$5::jsonb) ON CONFLICT(company_id,id) DO UPDATE SET version=excluded.version,published_revision=excluded.published_revision,definition=excluded.definition";
/// `people_lifecycle_stmt_17` (6 binds).
pub const SQL_PACKAGE_REVISION: &str =
    "INSERT INTO people_package_revisions VALUES($1,$2,$3,$4::jsonb,$5,$6)";
/// `people_lifecycle_stmt_18` (3 binds).
pub const SQL_PACKAGE_POSITION_REVISION: &str =
    "UPDATE people_position_packages SET revision=$3 WHERE company_id=$1 AND package_id=$2";
/// Identity `pc_um_group_lifecycle`.
pub const SQL_GROUP_LIFECYCLE: &str = "SELECT 1 FROM um_groups WHERE company_id=$1 AND id=$2 AND NOT (definition->>'archived')::boolean";
/// Identity `pc_lifecycle_role_revision`.
pub const SQL_ROLE_REVISION: &str = "SELECT r.published_revision,v.scopes_json FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.company_id IN ('*',$1) AND r.id=$2 AND r.status='active'";
/// Organization `lifecycle_guard_node_active`.
pub const SQL_NODE_ACTIVE: &str = "SELECT 1 FROM organization_nodes WHERE company_id=$1 AND id=$2 AND kind=$3 AND status='active'";
/// Identity `pc_lifecycle_connection_probe`.
pub const SQL_CONNECTION_PROBE: &str = "SELECT 1 FROM iam_connections WHERE company_id=$1 AND id=$2 AND status='active' AND ($3='local' OR provider=$3)";
/// Identity `pc_lifecycle_group_probe`.
pub const SQL_GROUP_PROBE: &str =
    "SELECT 1 FROM iam_groups WHERE connection_id=$1 AND external_id=$2";
/// Organization `org_lock_lifecycle_position_row` (projected in DDL order).
pub const SQL_POSITION_LOCK: &str = "SELECT id,company_id,branch_id,department_id,title,level_id,reports_to_position_id,is_ceo,active,version,created_by,created_at,updated_at,requirements FROM organization_positions WHERE company_id=$1 AND id=$2 AND active=1 FOR UPDATE";
/// `people_payroll_rd_lifecycle_published_package`.
pub const SQL_PUBLISHED_PACKAGE: &str = "SELECT r.company_id,r.package_id,r.revision,r.definition::text definition_text,r.created_by,r.created_at FROM people_package_revisions r JOIN people_access_packages p ON p.company_id=r.company_id AND p.id=r.package_id AND p.published_revision=r.revision WHERE r.company_id=$1 AND r.package_id=$2 AND r.revision=$3";
/// `people_payroll_rd_lifecycle_position_engagements`.
pub const SQL_BIND_PEOPLE: &str = "SELECT p.legal_name,e.id,e.version FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.company_id=$1 AND e.position_id=$2 AND e.status!='ended' ORDER BY e.id";
/// `people_lifecycle_stmt_19` (4 binds).
pub const SQL_BIND_PACKAGE: &str = "INSERT INTO people_position_packages VALUES($1,$2,$3,$4) ON CONFLICT(company_id,position_id) DO UPDATE SET package_id=excluded.package_id,revision=excluded.revision";
/// Organization `lifecycle_position_version_step` (2 binds).
pub const SQL_POSITION_VERSION_STEP: &str =
    "UPDATE organization_positions SET version=version+1 WHERE company_id=$1 AND id=$2";
/// `people_lifecycle_stmt_20` (3 binds).
pub const SQL_BIND_TASKS: &str = "UPDATE people_preparation_tasks SET status='completed',version=version+1,updated_at=$3 WHERE company_id=$1 AND position_id=$2 AND kind='position'";
/// `people_lifecycle_stmt_21` (7 binds).
pub const SQL_GRANT_INSERT: &str = "INSERT INTO people_lifecycle_grants(id,company_id,case_id,user_id,grant_index,definition,review_id) VALUES($1,$2,$3,$4,$5,$6::jsonb,$7)";
/// `people_lifecycle_stmt_22` (2 binds).
pub const SQL_CASE_VERSION: &str =
    "UPDATE people_lifecycle_cases SET version=version+1,updated_at=$2 WHERE id=$1";
/// Workflow `wf_native_lifecycle_outbox` (7 binds).
pub const SQL_LIFECYCLE_OUTBOX: &str = "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,'people_lifecycle',$4,$5,$6,$7)";
/// Guard `pp_guard_prep_task_version`.
pub const GUARD_TASK_VERSION: &str = "EXISTS(SELECT 1 FROM people_preparation_tasks WHERE id=$1 AND company_id=$2 AND version=$3 AND status='pending' AND clearance_type='payroll' AND assignee_id=$4)";
/// Guard `pp_guard_engagement_pay_group`.
pub const GUARD_ENGAGEMENT_PAY_GROUP: &str = "EXISTS(SELECT 1 FROM hr_engagements WHERE id=$1 AND company_id=$2 AND pay_group_id=$3 AND currency=$4)";
/// Guard `pp_guard_final_pay_unique`.
pub const GUARD_ONE_FINAL_PAY: &str = "NOT EXISTS(SELECT 1 FROM hr_payroll_final_pay_preparations WHERE task_id=$1 AND status!='cancelled')";
/// Guard `pp_guard_country_pack_active`.
pub const GUARD_COUNTRY_PACK: &str = "EXISTS(SELECT 1 FROM hr_country_packs WHERE id=$1 AND status='active' AND record_version=$2 AND source_digest=$3)";
/// `people_payroll_stmt_19` (12 binds).
pub const SQL_FINAL_RUN: &str = "INSERT INTO hr_payroll_runs(id,company_id,pay_group_id,country_pack_id,scope_engagement_id,period_start,period_end,pay_date,currency,mode,status,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,'final_pay','calculating',$10,$11,$12)";
/// `people_payroll_stmt_20` (10 binds).
pub const SQL_FINAL_PREP: &str = "INSERT INTO hr_payroll_final_pay_preparations(id,company_id,task_id,case_id,engagement_id,run_id,reason,prepared_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)";
/// `people_payroll_stmt_21` (9 binds).
pub const SQL_FINAL_EVENT: &str = "INSERT INTO hr_payroll_final_pay_events(id,preparation_id,task_id,run_id,company_id,action,actor_id,task_version,evidence_json,created_at) VALUES($1,$2,$3,$4,$5,'prepared',$6,$7,$8,$9)";

pub const ALL_STATEMENTS: [&str; 45] = [
    SQL_TEMPLATE,
    SQL_TEMPLATE_LOCK,
    SQL_SETTINGS,
    SQL_SETTINGS_LOCK,
    SQL_IMPACT_POSITIONS,
    SQL_IMPACT_PEOPLE,
    SQL_IMPACT_SNAPSHOTS,
    SQL_PACKAGE_CURRENT,
    SQL_PACKAGE_LOCK,
    SQL_CASE,
    SQL_CASE_LOCK,
    SQL_REVIEWS_PROBE,
    SQL_ENGAGEMENT,
    SQL_REVISION_DEF,
    SQL_LINKED_ACCOUNTS,
    SQL_FINAL_TASK,
    SQL_REPLAY,
    SQL_TEMPLATE_UPDATE,
    SQL_TEMPLATE_INSERT,
    SQL_SETTINGS_UPSERT,
    SQL_ADOPTION_RECORD,
    SQL_PACKAGE_UPSERT,
    SQL_PACKAGE_REVISION,
    SQL_PACKAGE_POSITION_REVISION,
    SQL_GROUP_LIFECYCLE,
    SQL_ROLE_REVISION,
    SQL_NODE_ACTIVE,
    SQL_CONNECTION_PROBE,
    SQL_GROUP_PROBE,
    SQL_POSITION_LOCK,
    SQL_PUBLISHED_PACKAGE,
    SQL_BIND_PEOPLE,
    SQL_BIND_PACKAGE,
    SQL_POSITION_VERSION_STEP,
    SQL_BIND_TASKS,
    SQL_GRANT_INSERT,
    SQL_CASE_VERSION,
    SQL_LIFECYCLE_OUTBOX,
    GUARD_TASK_VERSION,
    GUARD_ENGAGEMENT_PAY_GROUP,
    GUARD_ONE_FINAL_PAY,
    GUARD_COUNTRY_PACK,
    SQL_FINAL_RUN,
    SQL_FINAL_PREP,
    SQL_FINAL_EVENT,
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

fn template_row(row: &sqlx::postgres::PgRow) -> Result<TemplateRow, BusinessError> {
    Ok(TemplateRow {
        id: text(row, "id")?,
        holding_id: text(row, "holding_id")?,
        version: integer(row, "version")?,
        name: text(row, "name")?,
        definition_text: text(row, "definition_text")?,
        created_by: text(row, "created_by")?,
        updated_at: integer(row, "updated_at")?,
    })
}

fn settings_row(row: &sqlx::postgres::PgRow) -> Result<SettingsRow, BusinessError> {
    Ok(SettingsRow {
        company_id: text(row, "company_id")?,
        version: integer(row, "version")?,
        definition_text: text(row, "definition_text")?,
    })
}

fn package_current(
    row: &sqlx::postgres::PgRow,
    published: bool,
) -> Result<PackageCurrent, BusinessError> {
    Ok(PackageCurrent {
        version: integer(row, "version")?,
        published_revision: if published {
            integer(row, "published_revision")?
        } else {
            0
        },
        definition_text: text(row, "definition_text")?,
    })
}

fn case_row(row: &sqlx::postgres::PgRow) -> Result<CaseRow, BusinessError> {
    Ok(CaseRow {
        id: text(row, "id")?,
        version: integer(row, "version")?,
        status: text(row, "status")?,
        person_id: text(row, "person_id")?,
        engagement_id: text(row, "engagement_id")?,
        effective_at: integer(row, "effective_at")?,
        package_id: optional_text(row, "package_id")?,
        package_revision: optional_integer(row, "package_revision")?,
        definition_text: text(row, "definition_text")?,
    })
}

fn engagement_row(row: &sqlx::postgres::PgRow) -> Result<EngagementRow, BusinessError> {
    Ok(EngagementRow {
        id: text(row, "id")?,
        person_id: text(row, "person_id")?,
        version: integer(row, "version")?,
        branch_id: optional_text(row, "branch_id")?,
        department_id: optional_text(row, "department_id")?,
        position_id: optional_text(row, "position_id")?,
        level_id: optional_text(row, "level_id")?,
        manager_person_id: optional_text(row, "manager_person_id")?,
        job_title: text(row, "job_title")?,
        status: text(row, "status")?,
        legal_name: text(row, "legal_name")?,
        user_id: optional_text(row, "user_id")?,
        person_status: text(row, "person_status")?,
        start_date: text(row, "start_date")?,
        end_date: optional_text(row, "end_date")?,
    })
}

fn position_row(row: &sqlx::postgres::PgRow) -> Result<PositionRow, BusinessError> {
    Ok(PositionRow {
        id: text(row, "id")?,
        company_id: text(row, "company_id")?,
        branch_id: optional_text(row, "branch_id")?,
        department_id: optional_text(row, "department_id")?,
        title: text(row, "title")?,
        level_id: text(row, "level_id")?,
        reports_to_position_id: optional_text(row, "reports_to_position_id")?,
        is_ceo: integer(row, "is_ceo")?,
        active: integer(row, "active")?,
        version: integer(row, "version")?,
        created_by: text(row, "created_by")?,
        created_at: integer(row, "created_at")?,
        updated_at: integer(row, "updated_at")?,
        requirements: text(row, "requirements")?,
    })
}

fn published_row(row: &sqlx::postgres::PgRow) -> Result<PublishedPackageRow, BusinessError> {
    Ok(PublishedPackageRow {
        company_id: text(row, "company_id")?,
        package_id: text(row, "package_id")?,
        revision: integer(row, "revision")?,
        definition_text: text(row, "definition_text")?,
        created_by: text(row, "created_by")?,
        created_at: integer(row, "created_at")?,
    })
}

fn final_task_row(row: &sqlx::postgres::PgRow) -> Result<FinalPayTaskRow, BusinessError> {
    Ok(FinalPayTaskRow {
        id: text(row, "id")?,
        version: integer(row, "version")?,
        status: text(row, "status")?,
        assignee_id: optional_text(row, "assignee_id")?,
        clearance_type: optional_text(row, "clearance_type")?,
        case_id: text(row, "case_id")?,
        person_id: text(row, "person_id")?,
        definition_text: text(row, "definition_text")?,
        engagement_id: text(row, "engagement_id")?,
        pay_group_id: optional_text(row, "pay_group_id")?,
        currency: text(row, "currency")?,
        end_date: optional_text(row, "end_date")?,
    })
}

fn parse_stored_definition(text_value: &str) -> Result<PackageDefinition, BusinessError> {
    let value: serde_json::Value = serde_json::from_str(text_value).map_err(|_| unavailable())?;
    super::domain::parse_package_definition(&value).ok_or_else(unavailable)
}

fn err_kind(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    err(kind, code, message)
}

fn conflict() -> BusinessError {
    err_kind(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn prior_result<T: serde::de::DeserializeOwned>(
    stored_hash: &str,
    raw: Option<String>,
    expected: &str,
) -> Result<T, BusinessError> {
    if stored_hash != expected {
        return Err(conflict());
    }
    let text_value = raw.ok_or_else(unavailable)?;
    serde_json::from_str(&text_value).map_err(|_| unavailable())
}

#[allow(clippy::too_many_arguments)]
fn bound_prior<T: serde::de::DeserializeOwned>(
    stored_hash: &str,
    raw: Option<String>,
    expected: &str,
    stored_op: &str,
    stored_actor: &str,
    stored_record: &str,
    authority_json: Option<&str>,
    op: &str,
    actor: &ExtrasActor,
    record: &str,
) -> Result<T, BusinessError> {
    if stored_op != op || stored_actor != actor.user_id || stored_record != record {
        return Err(conflict());
    }
    let authority = authority_json
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok());
    let company = authority
        .as_ref()
        .and_then(|value| value.get("companyId"))
        .and_then(serde_json::Value::as_str)
        .map(ToOwned::to_owned);
    if company.as_deref() != Some(actor.company_id.as_str()) {
        return Err(conflict());
    }
    prior_result(stored_hash, raw, expected)
}

#[allow(clippy::too_many_arguments)]
fn pool_prior<T: serde::de::DeserializeOwned>(
    stored_hash: &str,
    raw: Option<String>,
    expected: &str,
    stored_op: &str,
    stored_actor: &str,
    stored_record: &str,
    authority_json: Option<&str>,
    ops: &[&str],
    record: Option<&str>,
) -> Result<T, BusinessError> {
    if !ops.contains(&stored_op) {
        return Err(conflict());
    }
    if record.is_some_and(|value| value != stored_record) {
        return Err(conflict());
    }
    let authority = authority_json
        .and_then(|value| serde_json::from_str::<serde_json::Value>(value).ok())
        .ok_or_else(conflict)?;
    if authority.get("userId").and_then(serde_json::Value::as_str) != Some(stored_actor)
        || authority
            .get("companyId")
            .and_then(serde_json::Value::as_str)
            .is_none()
        || authority
            .get("assignmentId")
            .and_then(serde_json::Value::as_str)
            .is_none()
    {
        return Err(conflict());
    }
    prior_result(stored_hash, raw, expected)
}

/// One Pg store implementing the extras reads and write units.
pub struct PgLifecycleExtras {
    pool: DatabasePool,
}

impl PgLifecycleExtras {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    fn unit(&self) -> PgUnitOfWork {
        PgUnitOfWork::new(self.pool.clone())
    }
}

impl ExtrasReads for PgLifecycleExtras {
    fn adoption_template<'a>(
        &'a self,
        template_id: &'a str,
        holding_id: &'a str,
    ) -> ExtrasFuture<'a, Option<TemplateRow>> {
        let template_id = template_id.to_owned();
        let holding_id = holding_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_TEMPLATE))
                .bind(&template_id)
                .bind(&holding_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.as_ref().map(template_row).transpose()
        })
    }

    fn settings_row<'a>(&'a self, company_id: &'a str) -> ExtrasFuture<'a, Option<SettingsRow>> {
        let company_id = company_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_SETTINGS))
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.as_ref().map(settings_row).transpose()
        })
    }

    fn impact_positions<'a>(
        &'a self,
        company_id: &'a str,
        package_id: &'a str,
    ) -> ExtrasFuture<'a, Vec<ImpactPosition>> {
        let company_id = company_id.to_owned();
        let package_id = package_id.to_owned();
        Box::pin(async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_IMPACT_POSITIONS))
                .bind(&company_id)
                .bind(&package_id)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter()
                .map(|row| {
                    Ok(ImpactPosition {
                        id: text(row, "id")?,
                        title: text(row, "title")?,
                        version: integer(row, "version")?,
                    })
                })
                .collect()
        })
    }

    fn impact_people<'a>(
        &'a self,
        company_id: &'a str,
        package_id: &'a str,
    ) -> ExtrasFuture<'a, Vec<ImpactPerson>> {
        let company_id = company_id.to_owned();
        let package_id = package_id.to_owned();
        Box::pin(async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_IMPACT_PEOPLE))
                .bind(&company_id)
                .bind(&package_id)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter()
                .map(|row| {
                    Ok(ImpactPerson {
                        id: text(row, "id")?,
                        version: integer(row, "version")?,
                        legal_name: text(row, "legal_name")?,
                    })
                })
                .collect()
        })
    }

    fn impact_snapshot_definitions<'a>(
        &'a self,
        company_id: &'a str,
        package_id: &'a str,
    ) -> ExtrasFuture<'a, Vec<PackageDefinition>> {
        let company_id = company_id.to_owned();
        let package_id = package_id.to_owned();
        Box::pin(async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_IMPACT_SNAPSHOTS))
                .bind(&company_id)
                .bind(&package_id)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                out.push(parse_stored_definition(&text(row, "definition_text")?)?);
            }
            Ok(out)
        })
    }

    fn preview_package_current<'a>(
        &'a self,
        company_id: &'a str,
        package_id: &'a str,
    ) -> ExtrasFuture<'a, Option<PackageCurrent>> {
        let company_id = company_id.to_owned();
        let package_id = package_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_PACKAGE_CURRENT))
                .bind(&company_id)
                .bind(&package_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.as_ref()
                .map(|row| package_current(row, false))
                .transpose()
        })
    }

    fn case_row<'a>(
        &'a self,
        company_id: &'a str,
        case_id: &'a str,
    ) -> ExtrasFuture<'a, Option<CaseRow>> {
        let company_id = company_id.to_owned();
        let case_id = case_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_CASE))
                .bind(&company_id)
                .bind(&case_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.as_ref().map(case_row).transpose()
        })
    }

    fn reviews_requested<'a>(
        &'a self,
        company_id: &'a str,
        case_id: &'a str,
    ) -> ExtrasFuture<'a, bool> {
        let company_id = company_id.to_owned();
        let case_id = case_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_REVIEWS_PROBE))
                .bind(&company_id)
                .bind(&case_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn engagement_row<'a>(
        &'a self,
        engagement_id: &'a str,
        person_id: &'a str,
        company_id: &'a str,
    ) -> ExtrasFuture<'a, Option<EngagementRow>> {
        let engagement_id = engagement_id.to_owned();
        let person_id = person_id.to_owned();
        let company_id = company_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_ENGAGEMENT))
                .bind(&engagement_id)
                .bind(&person_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.as_ref().map(engagement_row).transpose()
        })
    }

    fn revision_definition<'a>(
        &'a self,
        company_id: &'a str,
        package_id: Option<&'a str>,
        revision: Option<i64>,
    ) -> ExtrasFuture<'a, Option<PackageDefinition>> {
        let company_id = company_id.to_owned();
        let package_id = package_id.map(ToOwned::to_owned);
        Box::pin(async move {
            let (Some(package_id), Some(revision)) = (&package_id, revision) else {
                return Ok(None);
            };
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_REVISION_DEF))
                .bind(&company_id)
                .bind(package_id)
                .bind(revision)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(parse_stored_definition(&text(
                    row,
                    "definition_text",
                )?)?)),
                None => Ok(None),
            }
        })
    }

    fn linked_accounts<'a>(
        &'a self,
        company_id: &'a str,
        person_id: &'a str,
        definition: &'a PackageDefinition,
    ) -> ExtrasFuture<'a, Vec<String>> {
        let company_id = company_id.to_owned();
        let person_id = person_id.to_owned();
        let account = definition.account.clone();
        let connection = definition.connection_id.clone();
        Box::pin(async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_LINKED_ACCOUNTS))
                .bind(&company_id)
                .bind(&person_id)
                .bind(&company_id)
                .bind(&person_id)
                .bind(&company_id)
                .bind(true)
                .bind(&account)
                .bind(&account)
                .bind(&connection)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter().map(|row| text(row, "user_id")).collect()
        })
    }

    fn final_pay_task<'a>(
        &'a self,
        task_id: &'a str,
        company_id: &'a str,
    ) -> ExtrasFuture<'a, Option<FinalPayTaskRow>> {
        let task_id = task_id.to_owned();
        let company_id = company_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_FINAL_TASK))
                .bind(&task_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.as_ref().map(final_task_row).transpose()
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

fn key_gate(key: &str) -> Result<(), BusinessError> {
    if !valid_commit_key(key) {
        return Err(err_kind(
            FailureKind::InvalidInput,
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn replay_in_tx<T: serde::de::DeserializeOwned>(
    connection: &mut sqlx::PgConnection,
    key: &str,
    hash: &str,
    actor: &ExtrasActor,
    op: &str,
    record: &str,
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
            let raw: Option<String> = row.try_get("result_json").map_err(|_| biz(unavailable()))?;
            let stored_op: String = row.try_get("operation").map_err(|_| biz(unavailable()))?;
            let stored_actor: String =
                row.try_get("actor_id").map_err(|_| biz(unavailable()))?;
            let stored_record: String =
                row.try_get("record_id").map_err(|_| biz(unavailable()))?;
            let authority: Option<String> = row
                .try_get("authority_json")
                .map_err(|_| biz(unavailable()))?;
            Ok(Some(
                bound_prior(
                    &stored,
                    raw,
                    hash,
                    &stored_op,
                    &stored_actor,
                    &stored_record,
                    authority.as_deref(),
                    op,
                    actor,
                    record,
                )
                .map_err(biz)?,
            ))
        }
        None => Ok(None),
    }
}

async fn replay_pool<T: serde::de::DeserializeOwned>(
    pool: &DatabasePool,
    key: &str,
    hash: &str,
    ops: &[&str],
    record: Option<&str>,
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
            let stored_op: String = row.try_get("operation").map_err(|_| unavailable())?;
            let stored_actor: String = row.try_get("actor_id").map_err(|_| unavailable())?;
            let stored_record: String = row.try_get("record_id").map_err(|_| unavailable())?;
            let authority: Option<String> = row
                .try_get("authority_json")
                .map_err(|_| unavailable())?;
            Ok(Some(pool_prior(
                &stored,
                raw,
                hash,
                &stored_op,
                &stored_actor,
                &stored_record,
                authority.as_deref(),
                ops,
                record,
            )?))
        }
        None => Ok(None),
    }
}

#[allow(clippy::too_many_arguments)]
async fn insert_ledger<T: serde::Serialize>(
    connection: &mut sqlx::PgConnection,
    actor: &ExtrasActor,
    key: &str,
    operation: &str,
    record_type: &str,
    audit_stem: &str,
    record_id: &str,
    version: i64,
    result: &T,
    state: &str,
    hash: &str,
    now_ms: i64,
) -> Result<(), TxError> {
    let authority = serde_json::json!({
        "role": "",
        "assignmentId": actor.assignment_id,
        "companyId": actor.company_id,
        "branchId": serde_json::Value::Null,
        "departmentId": serde_json::Value::Null,
        "userId": actor.user_id,
    })
    .to_string();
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
    .bind(&authority)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?
    .rows_affected();
    if changed != 1 {
        return Err(biz(conflict()));
    }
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
        "authority": serde_json::from_str::<serde_json::Value>(&authority).unwrap_or(serde_json::Value::Null),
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

/// Retained lifecycle outbox effect (separate row from the ledger
/// outbox, as the mutation's `lifecycleOutbox` stage writes).
async fn lifecycle_outbox(
    connection: &mut sqlx::PgConnection,
    key: &str,
    event: &str,
    id: &str,
    version: i64,
    company_id: &str,
    now_ms: i64,
) -> Result<(), TxError> {
    let payload = serde_json::json!({
        "id": id,
        "companyId": company_id,
        "version": version,
    })
    .to_string();
    sqlx::query(sqlx::AssertSqlSafe(SQL_LIFECYCLE_OUTBOX))
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(key)
        .bind(event)
        .bind(id)
        .bind(version)
        .bind(payload)
        .bind(now_ms)
        .execute(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    Ok(())
}

fn publish_hash(actor: &ExtrasActor, input: &PublishInput, template_id: &str) -> String {
    super::domain::request_hash(
        actor,
        OP_TEMPLATE_PUBLISH,
        template_id,
        &publish_input_json(input),
    )
}

async fn tx_impact(
    connection: &mut sqlx::PgConnection,
    company_id: &str,
    package_id: &str,
) -> Result<
    (
        Vec<ImpactPosition>,
        Vec<ImpactPerson>,
        Vec<PackageDefinition>,
    ),
    TxError,
> {
    let position_rows = sqlx::query(sqlx::AssertSqlSafe(SQL_IMPACT_POSITIONS))
        .bind(company_id)
        .bind(package_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    let mut positions = Vec::with_capacity(position_rows.len());
    for row in &position_rows {
        positions.push(ImpactPosition {
            id: text(row, "id").map_err(biz)?,
            title: text(row, "title").map_err(biz)?,
            version: integer(row, "version").map_err(biz)?,
        });
    }
    let people_rows = sqlx::query(sqlx::AssertSqlSafe(SQL_IMPACT_PEOPLE))
        .bind(company_id)
        .bind(package_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    let mut people = Vec::with_capacity(people_rows.len());
    for row in &people_rows {
        people.push(ImpactPerson {
            id: text(row, "id").map_err(biz)?,
            version: integer(row, "version").map_err(biz)?,
            legal_name: text(row, "legal_name").map_err(biz)?,
        });
    }
    let snapshot_rows = sqlx::query(sqlx::AssertSqlSafe(SQL_IMPACT_SNAPSHOTS))
        .bind(company_id)
        .bind(package_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    let mut snapshots = Vec::with_capacity(snapshot_rows.len());
    for row in &snapshot_rows {
        snapshots.push(
            parse_stored_definition(&text(row, "definition_text").map_err(biz)?).map_err(biz)?,
        );
    }
    Ok((positions, people, snapshots))
}

fn role_scopes(row: &sqlx::postgres::PgRow) -> Result<Vec<String>, BusinessError> {
    if let Ok(value) = row.try_get::<serde_json::Value, _>("scopes_json") {
        if let Some(items) = value.as_array() {
            return Ok(items
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(ToOwned::to_owned)
                .collect());
        }
        return Err(unavailable());
    }
    row.try_get::<Vec<String>, _>("scopes_json")
        .map_err(|_| unavailable())
}

/// Retained `validatePackage` probes on the caller's transaction.
async fn validate_package_tx(
    connection: &mut sqlx::PgConnection,
    company_id: &str,
    definition: &PackageDefinition,
    now_ms: i64,
) -> Result<(), TxError> {
    for group_id in &definition.group_ids {
        let found = sqlx::query(sqlx::AssertSqlSafe(SQL_GROUP_LIFECYCLE))
            .bind(company_id)
            .bind(group_id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| biz(unavailable()))?;
        if found.is_none() {
            return Err(biz(people_changed("A selected group is unavailable.")));
        }
    }
    for grant in &definition.grants {
        let role = sqlx::query(sqlx::AssertSqlSafe(SQL_ROLE_REVISION))
            .bind(company_id)
            .bind(&grant.role_id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| biz(unavailable()))?;
        let valid = match &role {
            Some(row) => {
                let published: i64 = row
                    .try_get("published_revision")
                    .map_err(|_| biz(unavailable()))?;
                let scopes = role_scopes(row).map_err(biz)?;
                published == grant.expected_role_revision
                    && scopes.contains(&grant.scope_kind)
                    && grant.valid_until > now_ms
            }
            None => false,
        };
        if !valid {
            return Err(biz(people_changed(
                "Refresh the role revision, scope, and expiry before publishing.",
            )));
        }
        let scope_valid = if grant.scope_kind == "holding" {
            grant.scope_node_id.is_none()
        } else {
            match &grant.scope_node_id {
                Some(node) => sqlx::query(sqlx::AssertSqlSafe(SQL_NODE_ACTIVE))
                    .bind(company_id)
                    .bind(node)
                    .bind(&grant.scope_kind)
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?
                    .is_some(),
                None => false,
            }
        };
        if !scope_valid {
            return Err(biz(people_changed(
                "Choose an access scope in this Company.",
            )));
        }
    }
    if let Some(connection_id) = &definition.connection_id {
        let found = sqlx::query(sqlx::AssertSqlSafe(SQL_CONNECTION_PROBE))
            .bind(company_id)
            .bind(connection_id)
            .bind(&definition.account)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| biz(unavailable()))?;
        if found.is_none() {
            return Err(biz(people_changed(
                "Choose an active connection matching the account provider.",
            )));
        }
        for group_id in &definition.directory_group_ids {
            let found = sqlx::query(sqlx::AssertSqlSafe(SQL_GROUP_PROBE))
                .bind(connection_id)
                .bind(group_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| biz(unavailable()))?;
            if found.is_none() {
                return Err(biz(people_changed(
                    "A directory group is missing from the latest snapshot.",
                )));
            }
        }
    }
    Ok(())
}

impl ExtrasUnit for PgLifecycleExtras {
    fn replay_publish<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> ExtrasFuture<'a, Option<PublishResult>> {
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move {
            replay_pool(&self.pool, &key, &hash, &[OP_TEMPLATE_PUBLISH], None).await
        })
    }

    fn commit_publish<'a>(
        &'a self,
        actor: &'a ExtrasActor,
        input: &'a PublishInput,
        template_id: &'a str,
        key: &'a str,
        now_ms: i64,
    ) -> ExtrasFuture<'a, PublishResult> {
        let actor = actor.clone();
        let input = input.clone();
        let template_id = template_id.to_owned();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = publish_hash(&actor, &input, &template_id);
            let holding_id = actor.holding_id.clone().ok_or_else(unavailable)?;
            let result = PublishResult {
                id: template_id.clone(),
                version: input.expected_version + 1,
            };
            let definition_json = template_definition_json(&input.definition);
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let template_id = template_id.clone();
                let key = key.clone();
                let hash = hash.clone();
                let holding_id = holding_id.clone();
                let result = result.clone();
                let definition_json = definition_json.clone();
                Box::pin(async move {
                    if let Some(prior) = replay_in_tx::<PublishResult>(
                        &mut *connection,
                        &key,
                        &hash,
                        &actor,
                        OP_TEMPLATE_PUBLISH,
                        &template_id,
                    )
                    .await?
                    {
                        return Ok(prior);
                    }
                    let old = sqlx::query(sqlx::AssertSqlSafe(SQL_TEMPLATE_LOCK))
                        .bind(&template_id)
                        .bind(&holding_id)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let old_version = match &old {
                        Some(row) => integer(row, "version").map_err(biz)?,
                        None => 0,
                    };
                    if old_version != input.expected_version {
                        return Err(biz(err_kind(
                            FailureKind::Conflict,
                            "TEMPLATE_CHANGED",
                            "Review the latest template before publishing.",
                        )));
                    }
                    if old.is_some() {
                        sqlx::query(sqlx::AssertSqlSafe(SQL_TEMPLATE_UPDATE))
                            .bind(&input.name)
                            .bind(&definition_json)
                            .bind(now_ms)
                            .bind(&template_id)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| biz(unavailable()))?;
                    } else {
                        sqlx::query(sqlx::AssertSqlSafe(SQL_TEMPLATE_INSERT))
                            .bind(&template_id)
                            .bind(&holding_id)
                            .bind(&input.name)
                            .bind(&definition_json)
                            .bind(&actor.user_id)
                            .bind(now_ms)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| biz(unavailable()))?;
                    }
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &key,
                        OP_TEMPLATE_PUBLISH,
                        "people_holding_template",
                        "people-template-publish",
                        &template_id,
                        result.version,
                        &result,
                        "published",
                        &hash,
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

    fn replay_adopt<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> ExtrasFuture<'a, Option<AdoptResult>> {
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move {
            replay_pool(&self.pool, &key, &hash, &[OP_TEMPLATE_ADOPT], None).await
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn commit_adopt<'a>(
        &'a self,
        actor: &'a ExtrasActor,
        company_id: &'a str,
        template: &'a TemplateRow,
        definition_json: &'a str,
        next_settings_json: &'a str,
        result: &'a AdoptResult,
        hash: &str,
        key: &'a str,
        now_ms: i64,
    ) -> ExtrasFuture<'a, AdoptResult> {
        let actor = actor.clone();
        let company_id = company_id.to_owned();
        let template = template.clone();
        let definition_json = definition_json.to_owned();
        let next_settings_json = next_settings_json.to_owned();
        let result = result.clone();
        let hash = hash.to_owned();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let company_id = company_id.clone();
                let template = template.clone();
                let definition_json = definition_json.clone();
                let next_settings_json = next_settings_json.clone();
                let result = result.clone();
                let hash = hash.clone();
                let key = key.clone();
                Box::pin(async move {
                    if let Some(prior) = replay_in_tx::<AdoptResult>(
                        &mut *connection,
                        &key,
                        &hash,
                        &actor,
                        OP_TEMPLATE_ADOPT,
                        &template.id,
                    )
                    .await?
                    {
                        return Ok(prior);
                    }
                    // Lock the settings row the retained preview reads.
                    let _locked = sqlx::query(sqlx::AssertSqlSafe(SQL_SETTINGS_LOCK))
                        .bind(&company_id)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_SETTINGS_UPSERT))
                        .bind(&company_id)
                        .bind(&next_settings_json)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_ADOPTION_RECORD))
                        .bind(&company_id)
                        .bind(&template.id)
                        .bind(template.version)
                        .bind(&definition_json)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &key,
                        OP_TEMPLATE_ADOPT,
                        "people_template_adoption",
                        "people-template-adopt",
                        &template.id,
                        template.version,
                        &result,
                        "adopted",
                        &hash,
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

    fn replay_package<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> ExtrasFuture<'a, Option<SavePackageResult>> {
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move {
            replay_pool(
                &self.pool,
                &key,
                &hash,
                &[OP_PACKAGE_DRAFT, OP_PACKAGE_PUBLISH],
                None,
            )
            .await
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn commit_package<'a>(
        &'a self,
        actor: &'a ExtrasActor,
        input: &'a PackageInput,
        package_id: &'a str,
        publish: bool,
        token: Option<&'a str>,
        hash: &str,
        key: &'a str,
        now_ms: i64,
    ) -> ExtrasFuture<'a, SavePackageResult> {
        let actor = actor.clone();
        let input = input.clone();
        let package_id = package_id.to_owned();
        let token = token.map(ToOwned::to_owned);
        let hash = hash.to_owned();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let package_id = package_id.clone();
                let token = token.clone();
                let hash = hash.clone();
                let key = key.clone();
                Box::pin(async move {
                    let operation = if publish {
                        OP_PACKAGE_PUBLISH
                    } else {
                        OP_PACKAGE_DRAFT
                    };
                    if let Some(prior) = replay_in_tx::<SavePackageResult>(
                        &mut *connection,
                        &key,
                        &hash,
                        &actor,
                        operation,
                        &package_id,
                    )
                    .await?
                    {
                        return Ok(prior);
                    }
                    let company = actor.company_id.clone();
                    let current_row = sqlx::query(sqlx::AssertSqlSafe(SQL_PACKAGE_LOCK))
                        .bind(&company)
                        .bind(&package_id)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let current = match &current_row {
                        Some(row) => Some(package_current(row, true).map_err(biz)?),
                        None => None,
                    };
                    let current_version = current.as_ref().map_or(0, |row| row.version);
                    if current_version != input.expected_version
                        || (input.id.is_some() && current.is_none())
                    {
                        return Err(biz(people_changed(
                            "The access package changed. Refresh before saving.",
                        )));
                    }
                    if publish {
                        let (positions, people, snapshots) =
                            tx_impact(&mut *connection, &company, &package_id).await?;
                        let computers = package_computers(&snapshots, &input.definition);
                        let computed = package_preview_token(
                            &company,
                            &input,
                            current.as_ref(),
                            &positions,
                            &people,
                            &computers,
                        );
                        if token.as_deref() != Some(computed.as_str()) {
                            return Err(biz(err_kind(
                                FailureKind::Conflict,
                                "PREVIEW_CHANGED",
                                "Review the current positions, people, and computer targets before publishing.",
                            )));
                        }
                        validate_package_tx(
                            &mut *connection,
                            &company,
                            &input.definition,
                            now_ms,
                        )
                        .await?;
                    }
                    let published = current.as_ref().map_or(0, |row| row.published_revision);
                    let version = input.expected_version + 1;
                    let revision = if publish { published + 1 } else { published };
                    let definition_json = package_definition_json(&input.definition);
                    sqlx::query(sqlx::AssertSqlSafe(SQL_PACKAGE_UPSERT))
                        .bind(&company)
                        .bind(&package_id)
                        .bind(version)
                        .bind(revision)
                        .bind(&definition_json)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    if publish {
                        sqlx::query(sqlx::AssertSqlSafe(SQL_PACKAGE_REVISION))
                            .bind(&company)
                            .bind(&package_id)
                            .bind(revision)
                            .bind(&definition_json)
                            .bind(&actor.user_id)
                            .bind(now_ms)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| biz(unavailable()))?;
                        sqlx::query(sqlx::AssertSqlSafe(SQL_PACKAGE_POSITION_REVISION))
                            .bind(&company)
                            .bind(&package_id)
                            .bind(revision)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| biz(unavailable()))?;
                    }
                    let result = SavePackageResult {
                        id: package_id.clone(),
                        version,
                        revision,
                    };
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &key,
                        operation,
                        "people_access_package",
                        if publish {
                            "people-package-publish"
                        } else {
                            "people-package-draft"
                        },
                        &package_id,
                        version,
                        &result,
                        if publish { "published" } else { "draft" },
                        &hash,
                        now_ms,
                    )
                    .await?;
                    lifecycle_outbox(
                        &mut *connection,
                        &key,
                        "people.package.changed",
                        &package_id,
                        version,
                        &company,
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

    fn replay_bind<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
        preview_only: bool,
    ) -> ExtrasFuture<'a, Option<BindOutcome>> {
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move {
            if preview_only {
                Ok(replay_pool::<BindPreviewResult>(
                    &self.pool,
                    &key,
                    &hash,
                    &[OP_POSITION_PREVIEW],
                    None,
                )
                .await?
                .map(BindOutcome::Preview))
            } else {
                Ok(replay_pool::<BindResult>(
                    &self.pool,
                    &key,
                    &hash,
                    &[OP_POSITION_BIND],
                    None,
                )
                .await?
                .map(BindOutcome::Bound))
            }
        })
    }

    fn commit_bind<'a>(
        &'a self,
        actor: &'a ExtrasActor,
        input: &'a BindInput,
        preview_only: bool,
        key: &'a str,
        now_ms: i64,
    ) -> ExtrasFuture<'a, BindOutcome> {
        let actor = actor.clone();
        let input = input.clone();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = super::domain::request_hash(
                &actor,
                if preview_only {
                    OP_POSITION_PREVIEW
                } else {
                    OP_POSITION_BIND
                },
                &input.position_id,
                &super::domain::bind_input_json(&input),
            );
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let key = key.clone();
                let hash = hash.clone();
                Box::pin(async move {
                    let operation = if preview_only {
                        OP_POSITION_PREVIEW
                    } else {
                        OP_POSITION_BIND
                    };
                    if preview_only {
                        if let Some(prior) = replay_in_tx::<BindPreviewResult>(
                            &mut *connection,
                            &key,
                            &hash,
                            &actor,
                            operation,
                            &input.position_id,
                        )
                        .await?
                        {
                            return Ok(BindOutcome::Preview(prior));
                        }
                    } else if let Some(prior) = replay_in_tx::<BindResult>(
                        &mut *connection,
                        &key,
                        &hash,
                        &actor,
                        operation,
                        &input.position_id,
                    )
                    .await?
                    {
                        return Ok(BindOutcome::Bound(prior));
                    }
                    let company = actor.company_id.clone();
                    let position_pg = sqlx::query(sqlx::AssertSqlSafe(SQL_POSITION_LOCK))
                        .bind(&company)
                        .bind(&input.position_id)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let pkg_pg = sqlx::query(sqlx::AssertSqlSafe(SQL_PUBLISHED_PACKAGE))
                        .bind(&company)
                        .bind(&input.package_id)
                        .bind(input.revision)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let (position, pkg) = match (&position_pg, &pkg_pg) {
                        (Some(position), Some(pkg)) => {
                            let position = position_row(position).map_err(biz)?;
                            let pkg = published_row(pkg).map_err(biz)?;
                            if position.version != input.expected_version {
                                return Err(biz(people_changed(
                                    "Refresh the position and choose a published access package.",
                                )));
                            }
                            (position, pkg)
                        }
                        _ => {
                            return Err(biz(people_changed(
                                "Refresh the position and choose a published access package.",
                            )));
                        }
                    };
                    let people_rows = sqlx::query(sqlx::AssertSqlSafe(SQL_BIND_PEOPLE))
                        .bind(&company)
                        .bind(&position.id)
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let mut people = Vec::with_capacity(people_rows.len());
                    for row in &people_rows {
                        people.push(BindPerson {
                            legal_name: text(row, "legal_name").map_err(biz)?,
                            id: text(row, "id").map_err(biz)?,
                            version: integer(row, "version").map_err(biz)?,
                        });
                    }
                    let token = bind_token(&position, &pkg, &people);
                    if preview_only {
                        let definition: serde_json::Value =
                            serde_json::from_str(&pkg.definition_text)
                                .map_err(|_| biz(unavailable()))?;
                        let result = BindPreviewResult {
                            token,
                            people: people.iter().map(|row| row.legal_name.clone()).collect(),
                            definition,
                        };
                        insert_ledger(
                            &mut *connection,
                            &actor,
                            &key,
                            operation,
                            "organization_position",
                            "people-position-preview",
                            &position.id,
                            position.version,
                            &result,
                            "previewed",
                            &hash,
                            now_ms,
                        )
                        .await?;
                        return Ok(BindOutcome::Preview(result));
                    }
                    if input.preview_token.as_deref() != Some(token.as_str()) {
                        return Err(biz(err_kind(
                            FailureKind::Conflict,
                            "PREVIEW_CHANGED",
                            "Review who uses this position before applying the package.",
                        )));
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_BIND_PACKAGE))
                        .bind(&company)
                        .bind(&position.id)
                        .bind(&input.package_id)
                        .bind(input.revision)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_POSITION_VERSION_STEP))
                        .bind(&company)
                        .bind(&position.id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_BIND_TASKS))
                        .bind(&company)
                        .bind(&position.id)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let result = BindResult {
                        id: position.id.clone(),
                        version: position.version + 1,
                    };
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &key,
                        operation,
                        "organization_position",
                        "people-position-bind",
                        &position.id,
                        result.version,
                        &result,
                        "bound",
                        &hash,
                        now_ms,
                    )
                    .await?;
                    lifecycle_outbox(
                        &mut *connection,
                        &key,
                        "people.position.prepared",
                        &position.id,
                        result.version,
                        &company,
                        now_ms,
                    )
                    .await?;
                    Ok(BindOutcome::Bound(result))
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn replay_request<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> ExtrasFuture<'a, Option<RequestAccessResult>> {
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move {
            replay_pool(&self.pool, &key, &hash, &[OP_REQUEST_ACCESS], None).await
        })
    }

    fn commit_request<'a>(
        &'a self,
        actor: &'a ExtrasActor,
        plan: &'a RequestAccessPlan,
        key: &'a str,
        now_ms: i64,
    ) -> ExtrasFuture<'a, RequestAccessResult> {
        let actor = actor.clone();
        let plan = plan.clone();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = super::domain::request_hash(
                &actor,
                OP_REQUEST_ACCESS,
                &plan.case.id,
                &format!(
                    "{{\"id\":{},\"version\":{}}}",
                    super::domain::quoted(&plan.case.id),
                    plan.case.version
                ),
            );
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let plan = plan.clone();
                let key = key.clone();
                let hash = hash.clone();
                Box::pin(async move {
                    if let Some(prior) = replay_in_tx::<RequestAccessResult>(
                        &mut *connection,
                        &key,
                        &hash,
                        &actor,
                        OP_REQUEST_ACCESS,
                        &plan.case.id,
                    )
                    .await?
                    {
                        return Ok(prior);
                    }
                    let company = actor.company_id.clone();
                    let locked = sqlx::query(sqlx::AssertSqlSafe(SQL_CASE_LOCK))
                        .bind(&company)
                        .bind(&plan.case.id)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let still_valid = match &locked {
                        Some(row) => {
                            let version = integer(row, "version").map_err(biz)?;
                            let status = text(row, "status").map_err(biz)?;
                            version == plan.case.version && status == "pending_review"
                        }
                        None => false,
                    };
                    if !still_valid {
                        return Err(biz(people_changed(
                            "Refresh the lifecycle case before requesting personal access.",
                        )));
                    }
                    for grant in &plan.grants {
                        sqlx::query(sqlx::AssertSqlSafe(SQL_GRANT_INSERT))
                            .bind(&grant.grant_id)
                            .bind(&company)
                            .bind(&plan.case.id)
                            .bind(&grant.user_id)
                            .bind(grant.index)
                            .bind(&grant.grant_json)
                            .bind(&grant.review_id)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| biz(unavailable()))?;
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_CASE_VERSION))
                        .bind(&plan.case.id)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let version = plan.case.version + 1;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &key,
                        OP_REQUEST_ACCESS,
                        "people_lifecycle_case",
                        "people-lifecycle-request",
                        &plan.case.id,
                        version,
                        &plan.result,
                        "review_requested",
                        &hash,
                        now_ms,
                    )
                    .await?;
                    lifecycle_outbox(
                        &mut *connection,
                        &key,
                        "people.lifecycle.review-requested",
                        &plan.case.id,
                        version,
                        &company,
                        now_ms,
                    )
                    .await?;
                    Ok(plan.result.clone())
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn replay_final_pay<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> ExtrasFuture<'a, Option<FinalPayResult>> {
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move {
            let prep = format!("final-pay-{key}");
            replay_pool(&self.pool, &key, &hash, &[OP_FINAL_PAY], Some(&prep)).await
        })
    }

    fn commit_final_pay<'a>(
        &'a self,
        actor: &'a ExtrasActor,
        input: &'a FinalPayInput,
        task: &'a FinalPayTaskRow,
        pack: Option<&'a ThaiPackRow>,
        key: &'a str,
        now_ms: i64,
    ) -> ExtrasFuture<'a, FinalPayResult> {
        let actor = actor.clone();
        let input = input.clone();
        let task = task.clone();
        let pack = pack.cloned();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let prep_id = format!("final-pay-{key}");
            let run_id = format!("payrun-final-{key}");
            let hash = super::domain::request_hash(
                &actor,
                OP_FINAL_PAY,
                &prep_id,
                &super::domain::final_pay_input_json(&input),
            );
            let result = FinalPayResult {
                id: prep_id.clone(),
                task_id: input.task_id.clone(),
                run_id: run_id.clone(),
                status: "prepared".to_owned(),
                version: 1,
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let task = task.clone();
                let pack = pack.clone();
                let key = key.clone();
                let hash = hash.clone();
                let prep_id = prep_id.clone();
                let run_id = run_id.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) = replay_in_tx::<FinalPayResult>(
                        &mut *connection,
                        &key,
                        &hash,
                        &actor,
                        OP_FINAL_PAY,
                        &prep_id,
                    )
                    .await?
                    {
                        return Ok(prior);
                    }
                    let company = actor.company_id.clone();
                    let task_ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_TASK_VERSION})"
                    )))
                    .bind(&input.task_id)
                    .bind(&company)
                    .bind(input.expected_task_version)
                    .bind(&actor.user_id)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !task_ok {
                        return Err(biz(err_kind(
                            FailureKind::Conflict,
                            "CLEARANCE_TASK_CHANGED",
                            "Refresh the clearance task before preparing final pay.",
                        )));
                    }
                    let group_ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_ENGAGEMENT_PAY_GROUP})"
                    )))
                    .bind(&task.engagement_id)
                    .bind(&company)
                    .bind(&input.pay_group_id)
                    .bind(&input.currency)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !group_ok {
                        return Err(biz(err_kind(
                            FailureKind::InvalidInput,
                            "FINAL_PAY_POLICY_MISMATCH",
                            "Final pay must use the engagement pay group and currency.",
                        )));
                    }
                    let unique_ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_ONE_FINAL_PAY})"
                    )))
                    .bind(&input.task_id)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !unique_ok {
                        return Err(biz(people_changed(
                            "Final pay was already prepared for this task.",
                        )));
                    }
                    if let Some(pack) = &pack {
                        let pack_ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                            "SELECT ({GUARD_COUNTRY_PACK})"
                        )))
                        .bind(&pack.id)
                        .bind(pack.record_version)
                        .bind(&pack.source_digest)
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                        if !pack_ok {
                            return Err(biz(err_kind(
                                FailureKind::Conflict,
                                "PAYROLL_COUNTRY_PACK_INACTIVE",
                                "The selected payroll rule pack is not active.",
                            )));
                        }
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_FINAL_RUN))
                        .bind(&run_id)
                        .bind(&company)
                        .bind(&input.pay_group_id)
                        .bind(&input.country_pack_id)
                        .bind(&task.engagement_id)
                        .bind(&input.period_start)
                        .bind(&input.period_end)
                        .bind(&input.pay_date)
                        .bind(&input.currency)
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_FINAL_PREP))
                        .bind(&prep_id)
                        .bind(&company)
                        .bind(&input.task_id)
                        .bind(&task.case_id)
                        .bind(&task.engagement_id)
                        .bind(&run_id)
                        .bind(&input.reason)
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let evidence = serde_json::json!({
                        "periodStart": input.period_start,
                        "periodEnd": input.period_end,
                        "payDate": input.pay_date,
                        "currency": input.currency,
                        "reason": input.reason,
                    })
                    .to_string();
                    sqlx::query(sqlx::AssertSqlSafe(SQL_FINAL_EVENT))
                        .bind(format!("final-pay-event-{key}"))
                        .bind(&prep_id)
                        .bind(&input.task_id)
                        .bind(&run_id)
                        .bind(&company)
                        .bind(&actor.user_id)
                        .bind(input.expected_task_version)
                        .bind(evidence)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &key,
                        OP_FINAL_PAY,
                        "hr_payroll_final_pay_preparation",
                        "people-payroll-final-pay",
                        &prep_id,
                        1,
                        &result,
                        "prepared",
                        &hash,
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
        assert_eq!(ALL_STATEMENTS.len(), 45);
        assert!(ALL_STATEMENTS.iter().all(|sql| !sql.contains('?')));
        assert!(SQL_TEMPLATE_UPDATE.contains("version=version+1"));
        assert!(SQL_PACKAGE_UPSERT.contains("ON CONFLICT(company_id,id)"));
        assert!(SQL_BIND_PACKAGE.contains("ON CONFLICT(company_id,position_id)"));
        assert!(GUARD_ONE_FINAL_PAY.contains("status!='cancelled'"));
        assert!(SQL_FINAL_RUN.contains("'final_pay','calculating'"));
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
            digest(SQL_TEMPLATE_UPDATE),
            digest(
                "UPDATE people_holding_templates SET version=version+1,name=$1,definition=$2,updated_at=$3 WHERE id=$4"
            )
        );
        assert_eq!(
            digest(SQL_SETTINGS_UPSERT),
            digest(
                "INSERT INTO people_lifecycle_settings(company_id,version,definition) VALUES($1,1,$2) ON CONFLICT(company_id) DO UPDATE SET version=people_lifecycle_settings.version+1,definition=excluded.definition"
            )
        );
    }

    #[test]
    fn replay_binds_persisted_context_before_decode() {
        assert!(SQL_REPLAY.contains("operation,actor_id,record_id,authority_json"));
        let actor = ExtrasActor {
            company_id: "co-1".to_owned(),
            holding_id: Some("hold-1".to_owned()),
            user_id: "user-1".to_owned(),
            assignment_id: "asg-1".to_owned(),
            permissions: Vec::new(),
            branch_id: None,
            department_id: None,
        };
        let authority = r#"{"assignmentId":"asg-1","companyId":"co-1","userId":"user-1"}"#;
        let raw = r#"{"id":"final-pay-key-1","version":2}"#;
        let prior = bound_prior::<PublishResult>(
            "h",
            Some(raw.to_owned()),
            "h",
            OP_FINAL_PAY,
            "user-1",
            "final-pay-key-1",
            Some(authority),
            OP_FINAL_PAY,
            &actor,
            "final-pay-key-1",
        )
        .unwrap();
        assert_eq!(prior.id, "final-pay-key-1");
        assert_eq!(prior.version, 2);
        let mismatches = [
            (OP_PACKAGE_DRAFT, "user-1", "final-pay-key-1", Some(authority)),
            (OP_FINAL_PAY, "user-2", "final-pay-key-1", Some(authority)),
            (OP_FINAL_PAY, "user-1", "case-9", Some(authority)),
            (
                OP_FINAL_PAY,
                "user-1",
                "final-pay-key-1",
                Some(r#"{"companyId":"co-2"}"#),
            ),
            (OP_FINAL_PAY, "user-1", "final-pay-key-1", None),
            (OP_FINAL_PAY, "user-1", "final-pay-key-1", Some("not json")),
        ];
        for (stored_op, stored_actor, stored_record, stored_authority) in mismatches {
            let err = bound_prior::<PublishResult>(
                "h",
                Some("not json".to_owned()),
                "h",
                stored_op,
                stored_actor,
                stored_record,
                stored_authority,
                OP_FINAL_PAY,
                &actor,
                "final-pay-key-1",
            )
            .unwrap_err();
            assert_eq!(err.kind, FailureKind::Conflict);
            assert_eq!(err.code, "IDEMPOTENCY_CONFLICT");
        }
    }

    #[test]
    fn pool_replay_requires_operation_and_authority_binding() {
        let authority = r#"{"assignmentId":"asg-1","companyId":"co-1","userId":"user-1"}"#;
        let raw = r#"{"id":"tpl-1","version":2}"#;
        let prior = pool_prior::<PublishResult>(
            "h",
            Some(raw.to_owned()),
            "h",
            OP_TEMPLATE_PUBLISH,
            "user-1",
            "tpl-1",
            Some(authority),
            &[OP_TEMPLATE_PUBLISH],
            None,
        )
        .unwrap();
        assert_eq!(prior.id, "tpl-1");
        assert_eq!(prior.version, 2);
        let mismatches = [
            (OP_TEMPLATE_ADOPT, "user-1", "tpl-1", Some(authority), None),
            (OP_TEMPLATE_PUBLISH, "user-2", "tpl-1", Some(authority), None),
            (OP_TEMPLATE_PUBLISH, "user-1", "tpl-1", None, None),
            (
                OP_TEMPLATE_PUBLISH,
                "user-1",
                "tpl-1",
                Some("not json"),
                None,
            ),
            (
                OP_TEMPLATE_PUBLISH,
                "user-1",
                "tpl-1",
                Some(r#"{"assignmentId":"asg-1","userId":"user-1"}"#),
                None,
            ),
            (
                OP_FINAL_PAY,
                "user-1",
                "tpl-9",
                Some(authority),
                Some("final-pay-key-1"),
            ),
        ];
        for (stored_op, stored_actor, stored_record, stored_authority, record) in mismatches {
            let ops: &[&str] = if record.is_some() {
                &[OP_FINAL_PAY]
            } else {
                &[OP_TEMPLATE_PUBLISH]
            };
            let err = pool_prior::<PublishResult>(
                "h",
                Some("not json".to_owned()),
                "h",
                stored_op,
                stored_actor,
                stored_record,
                stored_authority,
                ops,
                record,
            )
            .unwrap_err();
            assert_eq!(err.kind, FailureKind::Conflict);
            assert_eq!(err.code, "IDEMPOTENCY_CONFLICT");
        }
    }
}
