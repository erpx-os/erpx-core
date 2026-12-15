//! sqlx execution of the deferred payroll reads. Statements are the
//! Rust-owned `people_payroll_rd_*` contracts from `native_read_sql.rs`
//! (Thai pack/group facts from the native-lane-8 owner statements), with
//! `?` rewritten to `$n`, executed verbatim on the holding pool. Wide rows
//! use the sibling `to_jsonb(x)` + `OFFSET 0` fence. The local-date read
//! (`localDate`) runs in PostgreSQL `AT TIME ZONE` because this crate has
//! no timezone database dependency.

use super::application::{
    DeferredFuture, PayrollAdjustmentPort, PayrollDeferredRead, ThaiEvidencePort,
};
use super::domain::{
    DeferredActor, OtherSource, ReadinessRun, ThaiEvidence, business, equal, field_i64, field_str,
    field_string, js_number_of, recognized_thai_pack, sha256_hex, timezone_invalid, unavailable,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::Row;
use std::sync::Arc;

/// `people_payroll_rd_payroll_readiness_run`.
pub const SQL_READINESS_RUN: &str = "SELECT id,company_id,pay_group_id,country_pack_id,scope_engagement_id,period_start,period_end,pay_date,currency,mode,status,version,revision,input_digest,submitted_by,submitted_digest,adjustment_of_run_id FROM hr_payroll_runs WHERE id=$1 AND company_id=$2";
/// `people_payroll_rd_payroll_readiness_today`.
pub const SQL_READINESS_TIMEZONE: &str =
    "SELECT timezone FROM hr_pay_groups WHERE id=$1 AND company_id=$2";
/// `localDate(now, timezone)` evaluated by PostgreSQL.
pub const SQL_LOCAL_DATE: &str =
    "SELECT to_char(to_timestamp($1/1000.0) AT TIME ZONE $2::text,'YYYY-MM-DD') AS today";
/// `people_payroll_rd_payroll_readiness_employees`.
pub const SQL_READINESS_EMPLOYEES: &str = "SELECT COUNT(*) AS count FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.company_id=$1 AND e.pay_group_id=$2 AND e.currency=$3 AND e.worker_type='employee' AND e.status IN ('active','ended') AND p.status='active' AND p.merged_into_id IS NULL AND e.start_date<=$4 AND (e.end_date IS NULL OR e.end_date>=$5) AND ($6::text IS NULL OR e.id=$7)";
/// `people_payroll_rd_payroll_readiness_contractors`.
pub const SQL_READINESS_CONTRACTORS: &str = "SELECT COUNT(*) AS count FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.company_id=$1 AND e.pay_group_id=$2 AND e.worker_type='contractor' AND e.status IN ('active','ended') AND p.status='active' AND e.start_date<=$3 AND (e.end_date IS NULL OR e.end_date>=$4)";
/// `people_payroll_rd_payroll_readiness_pending_time`.
pub const SQL_READINESS_PENDING_TIME: &str = "SELECT COUNT(*) AS count FROM hr_time_entries t JOIN hr_engagements e ON e.id=t.engagement_id WHERE e.company_id=$1 AND e.pay_group_id=$2 AND t.work_date BETWEEN $3 AND $4 AND t.status IN ('draft','submitted')";
/// `people_payroll_rd_payroll_readiness_missing`.
pub const SQL_READINESS_MISSING: &str = "SELECT e.id,p.legal_name,p.id person_id FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.company_id=$1 AND e.pay_group_id=$2 AND e.currency=$3 AND e.worker_type='employee' AND e.status IN ('active','ended') AND p.status='active' AND e.start_date<=$4 AND (e.end_date IS NULL OR e.end_date>=$5) AND ($6::text IS NULL OR e.id=$7) AND NOT EXISTS(SELECT 1 FROM hr_compensation_revisions c WHERE c.engagement_id=e.id AND c.status IN ('active','approved') AND c.currency=$8 AND c.effective_from<=$9 AND (c.effective_to IS NULL OR c.effective_to>=$10)) ORDER BY e.id LIMIT 20";
/// `people_payroll_rd_payroll_readiness_missing_overtime`.
pub const SQL_READINESS_MISSING_OVERTIME: &str = "SELECT p.id person_id,p.legal_name FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id JOIN LATERAL (SELECT c.hourly_rate_minor FROM hr_compensation_revisions c WHERE c.engagement_id=e.id AND c.status IN ('active','approved') AND c.currency=$1 AND c.effective_from<=$2 AND (c.effective_to IS NULL OR c.effective_to>=$3) ORDER BY c.effective_from DESC LIMIT 1) c ON TRUE WHERE e.company_id=$4 AND e.pay_group_id=$5 AND e.employment_type='salaried' AND e.worker_type='employee' AND e.status IN ('active','ended') AND p.status='active' AND e.start_date<=$6 AND (e.end_date IS NULL OR e.end_date>=$7) AND ($8::text IS NULL OR e.id=$9) AND COALESCE(c.hourly_rate_minor,0)<=0 AND (EXISTS(SELECT 1 FROM hr_time_entries t WHERE t.engagement_id=e.id AND t.work_date BETWEEN $10 AND $11 AND t.status='approved' AND t.overtime_hours>0) OR EXISTS(SELECT 1 FROM overtime_payroll_handoffs h WHERE h.engagement_id=e.id AND h.work_date BETWEEN $12 AND $13 AND h.minutes>0)) ORDER BY e.id LIMIT 20";
/// `people_payroll_rd_payroll_cost_evidence_engagements`.
pub const SQL_COST_ENGAGEMENTS: &str = "SELECT e.id,e.start_date,e.end_date,p.id person_id,p.legal_name FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.company_id=$1 AND e.pay_group_id=$2 AND e.currency=$3 AND e.worker_type='employee' AND e.status IN ('active','ended') AND p.status='active' AND p.merged_into_id IS NULL AND e.start_date<=$4 AND (e.end_date IS NULL OR e.end_date>=$5) AND ($6::text IS NULL OR e.id=$7) ORDER BY e.id";
/// `people_payroll_rd_payroll_cost_evidence_assignments`.
pub const SQL_COST_ASSIGNMENTS: &str = "SELECT id,effective_from,effective_to,branch_id,department_id,evidence_status FROM hr_payroll_cost_assignments WHERE engagement_id=$1 AND company_id=$2 AND status='active' AND effective_from<=$3 AND (effective_to IS NULL OR effective_to>=$4) ORDER BY effective_from,id";
/// `people_payroll_rd_payroll_cost_evidence_time`.
pub const SQL_COST_TIME: &str = "SELECT work_date,cost_assignment_id,cost_branch_id,cost_department_id FROM hr_time_entries WHERE engagement_id=$1 AND work_date BETWEEN $2 AND $3 AND status='approved' ORDER BY id";
/// `people_payroll_rd_payroll_item_source_rows`.
pub const SQL_SOURCE_ROWS: &str = "SELECT engagement_id,input_snapshot_json FROM hr_payroll_items WHERE run_id=$1 ORDER BY engagement_id";
/// `people_payroll_rd_payroll_source_current`.
pub const SQL_SOURCE_CURRENT: &str = "SELECT e.id FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.company_id=$1 AND e.pay_group_id=$2 AND e.currency=$3 AND e.worker_type='employee' AND e.status IN ('active','ended') AND p.status='active' AND p.merged_into_id IS NULL AND e.start_date<=$4 AND (e.end_date IS NULL OR e.end_date>=$5) AND ($6::text IS NULL OR e.id=$7) ORDER BY e.id";
/// `people_payroll_rd_payroll_source_group`.
pub const SQL_SOURCE_GROUP: &str = "SELECT overtime_multiplier_bps,proration_method FROM hr_pay_groups WHERE id=$1 AND company_id=$2 AND status='active'";
/// `people_payroll_rd_payroll_source_engagement`.
pub const SQL_SOURCE_ENGAGEMENT: &str = "SELECT e.id,e.version,e.person_id,e.worker_type,e.employment_type,e.start_date,e.end_date,e.job_title,e.branch_id,e.department_id FROM hr_engagements e WHERE e.id=$1 AND e.company_id=$2";
/// `people_payroll_rd_active_payee`.
pub const SQL_SOURCE_PAYEE: &str = "SELECT id,version,legal_name,preferred_name FROM hr_people WHERE id=$1 AND company_id=$2 AND status='active' AND merged_into_id IS NULL";
/// `people_payroll_rd_payroll_source_compensation`.
pub const SQL_SOURCE_COMPENSATION: &str = "SELECT * FROM hr_compensation_revisions WHERE engagement_id=$1 AND status IN ('active','approved') AND effective_from<=$2 AND (effective_to IS NULL OR effective_to>=$3) ORDER BY effective_from DESC LIMIT 1";
/// `people_payroll_rd_payroll_source_entries`.
pub const SQL_SOURCE_ENTRIES: &str = "SELECT id,version,work_date,regular_hours,overtime_hours,cost_assignment_id,cost_branch_id,cost_department_id FROM hr_time_entries WHERE engagement_id=$1 AND work_date BETWEEN $2 AND $3 AND status='approved' ORDER BY id";
/// `people_payroll_rd_payroll_source_cost_assignments`.
pub const SQL_SOURCE_COST_ASSIGNMENTS: &str = "SELECT id,effective_from,effective_to,branch_id,department_id,evidence_status,version FROM hr_payroll_cost_assignments WHERE engagement_id=$1 AND company_id=$2 AND status='active' AND effective_from<=$3 AND (effective_to IS NULL OR effective_to>=$4) ORDER BY effective_from,id";
/// `people_payroll_rd_payroll_source_handoffs`.
pub const SQL_SOURCE_HANDOFFS: &str = "SELECT id,request_id,request_version,minutes,work_date FROM overtime_payroll_handoffs WHERE engagement_id=$1 AND work_date BETWEEN $2 AND $3 ORDER BY id";
/// `people_payroll_rd_payroll_source_advances`.
pub const SQL_SOURCE_ADVANCES: &str = "SELECT r.id,r.version,r.amount_minor,r.due_period_start,r.due_period_end,a.reason FROM hr_payroll_advance_repayments r JOIN hr_payroll_advances a ON a.id=r.advance_id WHERE r.company_id=$1 AND a.engagement_id=$2 AND a.status='approved' AND r.status IN ('open','reserved') AND r.due_period_start<=$3 AND r.due_period_end>=$4 AND (r.payroll_run_id IS NULL OR r.payroll_run_id=$5) ORDER BY r.sequence";
/// `people_payroll_rd_payroll_other_source`.
pub const SQL_OTHER_SOURCE: &str = r#"SELECT to_jsonb(r)::text run,p.journal_id,to_jsonb(p)::text posting,to_jsonb(c)::text receipt FROM hr_payroll_runs r JOIN hr_payroll_postings p ON p.run_id=r.id JOIN command_receipts c ON c.operation='people.payroll.post' AND c.record_id=r.id AND c.actor_id=r.posted_by AND c.authority_json::jsonb->>'companyId'=r.company_id AND c.result_json::jsonb->>'id'=r.id AND c.result_json::jsonb->>'status'='posted' AND c.result_json::jsonb->>'journalId'=p.journal_id WHERE r.id=$1 AND r.company_id=$2 AND r.status='posted'"#;
/// `people_payroll_rd_payroll_other_items`.
pub const SQL_OTHER_ITEMS: &str =
    r#"SELECT to_jsonb(i)::text image FROM hr_payroll_items i WHERE i.run_id=$1 ORDER BY i.id"#;
/// `people_payroll_rd_payroll_other_schema_available`.
pub const SQL_OTHER_SCHEMA_AVAILABLE: &str = "SELECT 1 FROM erpx_migration_receipts() WHERE name='1066_payroll_other_liability_remittances.sql'";
/// `people_payroll_rd_org_directory_person` (same 10 binds as the
/// organization directory statement: engagement x2, person, company,
/// engagement x2, branch x2, department x2).
pub const SQL_DIRECTORY_PERSON: &str = "SELECT p.*,e.id AS engagement_id,e.version AS engagement_version,e.branch_id,e.department_id,e.job_title,e.worker_type,e.employment_type,e.start_date,e.end_date,e.currency,e.status AS engagement_status,e.manager_person_id,e.pay_group_id,e.position_id,e.level_id,(SELECT name FROM staff_levels WHERE id=e.level_id) level_name,(SELECT level_number FROM staff_levels WHERE id=e.level_id) level_number FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p LEFT JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.id=(SELECT x.id FROM (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) x WHERE x.person_id=p.id AND x.company_id=p.company_id AND x.worker_type='employee' AND ($1::text IS NULL OR x.id=$2) ORDER BY CASE WHEN x.status IN ('active','onboarding','suspended') THEN 0 ELSE 1 END,x.start_date DESC,x.id LIMIT 1) WHERE p.id=$3 AND p.company_id=$4 AND p.merged_into_id IS NULL AND e.worker_type='employee' AND ($5::text IS NULL OR e.id=$6) AND ($7::text IS NULL OR e.branch_id=$8) AND ($9::text IS NULL OR e.department_id=$10)";
/// `people_payroll_rd_payroll_person_compensation`.
pub const SQL_PERSON_COMPENSATION: &str = "SELECT base_amount_minor,hourly_rate_minor,pay_frequency,effective_from AS compensation_effective_from FROM hr_compensation_revisions WHERE engagement_id=$1 AND status='approved' AND effective_from<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (effective_to IS NULL OR effective_to>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) ORDER BY effective_from DESC LIMIT 1";
/// `people_payroll_rd_person_leave_open`.
pub const SQL_PERSON_LEAVE_OPEN: &str = "SELECT l.id,l.number,l.start_date,l.days,l.state,l.decision_note FROM leave_requests l JOIN employees e ON e.id=l.employee_id WHERE e.person_id=$1 AND l.company_id=$2 AND ($3::text IS NULL OR l.branch_id=$4) AND TRUE ORDER BY l.start_date DESC LIMIT 24";
/// `people_payroll_rd_person_leave_enforced` (commercial predicate verbatim).
pub const SQL_PERSON_LEAVE_ENFORCED: &str = r#"SELECT l.id,l.number,l.start_date,l.days,l.state,l.decision_note FROM leave_requests l JOIN employees e ON e.id=l.employee_id WHERE e.person_id=$1 AND l.company_id=$2 AND ($3::text IS NULL OR l.branch_id=$4) AND (SELECT ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=l.company_id AND starts_at<=workforce_history_clock.now_ms AND state<>'inactive' UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=l.company_id AND retained_at<=workforce_history_clock.now_ms AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='people-workforce' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=l.company_id AND starts_at<=workforce_history_clock.now_ms AND state<>'inactive' UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=l.company_id AND retained_at<=workforce_history_clock.now_ms AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='people' AND parent.package_version IN (1)))) FROM (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) workforce_history_clock) ORDER BY l.start_date DESC LIMIT 24"#;
/// `people_payroll_rd_person_time_open`.
pub const SQL_PERSON_TIME_OPEN: &str = "SELECT t.id,t.version,t.submitted_by,t.approved_by,t.work_date,t.regular_hours,t.overtime_hours,t.status,t.note,t.rejection_reason FROM hr_time_entries t JOIN hr_engagements e ON e.id=t.engagement_id AND e.company_id=t.company_id WHERE t.engagement_id=$1 AND TRUE ORDER BY t.work_date DESC LIMIT 24";
/// `people_payroll_rd_person_time_enforced` (commercial predicate verbatim).
pub const SQL_PERSON_TIME_ENFORCED: &str = r#"SELECT t.id,t.version,t.submitted_by,t.approved_by,t.work_date,t.regular_hours,t.overtime_hours,t.status,t.note,t.rejection_reason FROM hr_time_entries t JOIN hr_engagements e ON e.id=t.engagement_id AND e.company_id=t.company_id WHERE t.engagement_id=$1 AND (SELECT ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=t.company_id AND starts_at<=workforce_history_clock.now_ms AND state<>'inactive' UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=t.company_id AND retained_at<=workforce_history_clock.now_ms AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='people-workforce' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=t.company_id AND starts_at<=workforce_history_clock.now_ms AND state<>'inactive' UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=t.company_id AND retained_at<=workforce_history_clock.now_ms AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='people' AND parent.package_version IN (1)))) FROM (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) workforce_history_clock) ORDER BY t.work_date DESC LIMIT 24"#;
/// `people_payroll_rd_payroll_person_revisions`.
pub const SQL_PERSON_REVISIONS: &str = "SELECT * FROM hr_compensation_revisions WHERE engagement_id=$1 ORDER BY effective_from DESC,created_at DESC";
/// `people_payroll_rd_payroll_recommended_pay`.
pub const SQL_PERSON_RECOMMENDED_PAY: &str = "SELECT currency,monthly_amount_minor,version FROM (SELECT \"id\",\"company_id\",\"position_id\",\"version\",\"pay_group_id\",\"currency\",\"monthly_amount_minor\",\"created_by\",\"created_at\" FROM position_pay_defaults) position_pay_defaults WHERE company_id=$1 AND position_id=$2 ORDER BY version DESC LIMIT 1";
/// `people_payroll_rd_payroll_recommended_leave`.
pub const SQL_PERSON_RECOMMENDED_LEAVE: &str = "SELECT p.name,d.version, max(CASE WHEN t.code='annual' THEN r.grant_units END) annual_days, max(CASE WHEN t.code='sick' THEN r.grant_units END) sick_days FROM (SELECT \"id\",\"company_id\",\"level_id\",\"version\",\"policy_version_id\",\"created_by\",\"created_at\" FROM level_leave_defaults) d JOIN leave_policy_versions p ON p.id=d.policy_version_id JOIN leave_policy_rules r ON r.policy_version_id=p.id JOIN leave_types t ON t.id=r.leave_type_id WHERE d.company_id=$1 AND d.level_id=$2 AND d.version=(SELECT max(x.version) FROM (SELECT \"id\",\"company_id\",\"level_id\",\"version\",\"policy_version_id\",\"created_by\",\"created_at\" FROM level_leave_defaults) x WHERE x.company_id=d.company_id AND x.level_id=d.level_id) GROUP BY p.name,d.version";
/// `people_payroll_rd_payroll_leave_assignment`.
pub const SQL_PERSON_LEAVE_ASSIGNMENT: &str = "SELECT p.name,p.version,a.effective_from,a.effective_to FROM leave_policy_assignments a JOIN leave_policy_versions p ON p.id=a.policy_version_id WHERE a.company_id=$1 AND a.engagement_id=$2 AND a.effective_from<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (a.effective_to IS NULL OR a.effective_to>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) ORDER BY a.effective_from DESC LIMIT 1";
/// Native-lane-8 `statutory_country_pack`.
pub const SQL_THAI_COUNTRY_PACK: &str = "SELECT id,country_code,version,status,rules_json,adapter_id,source_digest,record_version FROM hr_country_packs WHERE id=$1";
/// Native-lane-8 `statutory_pay_group`.
pub const SQL_THAI_PAY_GROUP: &str = "SELECT country_code,currency,frequency FROM hr_pay_groups WHERE id=$1 AND company_id=$2 AND status='active'";
/// `people_payroll_rd_thai_profiles_effective`.
pub const SQL_THAI_PROFILES_EFFECTIVE: &str = "SELECT * FROM hr_thai_payroll_profiles WHERE company_id=$1 AND engagement_id=$2 AND tax_year=$3 AND status='approved' AND effective_from<=$4 AND effective_to>=$5";
/// `people_payroll_rd_thai_payroll_prior_items`.
pub const SQL_THAI_PRIOR_ITEMS: &str = "SELECT i.id,i.run_id,r.version run_version,r.input_digest,i.result_json,r.pay_date FROM hr_payroll_items i JOIN hr_payroll_runs r ON r.id=i.run_id WHERE r.company_id=$1 AND i.engagement_id=$2 AND r.status='posted' AND r.currency='THB' AND r.pay_date>$3 AND r.pay_date<=$4 AND r.id<>$5 AND r.pay_date>=$6 ORDER BY r.pay_date,i.id";
/// `people_payroll_rd_adj_inputs_row`.
pub const SQL_ADJ_INPUTS_ROW: &str = "SELECT a.*,v.id revision_id,v.taxable_arrears_minor,v.non_taxable_arrears_minor,v.social_security_wage_minor,v.time_entries_json,v.reason,v.evidence_ref FROM hr_payroll_adjustments a JOIN hr_payroll_adjustment_revisions v ON v.run_id=a.run_id AND v.revision=a.source_revision WHERE a.run_id=$1 AND a.company_id=$2 AND a.active";
/// `people_payroll_rd_adj_original_run`.
pub const SQL_ADJ_ORIGINAL_RUN: &str = "SELECT to_jsonb(r)::text source FROM hr_payroll_runs r WHERE id=$1 AND company_id=$2 AND status='posted' AND mode='production' AND adjustment_of_run_id IS NULL";
/// `people_payroll_rd_adj_original_item`.
pub const SQL_ADJ_ORIGINAL_ITEM: &str = "SELECT to_jsonb(i)::text source FROM hr_payroll_items i WHERE id=$1 AND run_id=$2 AND status='posted'";
/// `people_payroll_rd_adj_original_slips`.
pub const SQL_ADJ_ORIGINAL_SLIPS: &str = "SELECT id,source_digest,export_sha256 FROM hr_issued_payslips WHERE run_id=$1 AND item_id=$2 ORDER BY id";
/// `people_payroll_rd_adj_time_sources`.
pub const SQL_ADJ_TIME_SOURCES: &str = "SELECT id,version,work_date,regular_hours,overtime_hours,cost_assignment_id,cost_branch_id,cost_department_id FROM hr_time_entries WHERE engagement_id=$1 AND company_id=$2 AND status='approved' AND id=ANY($3::text[]) ORDER BY id";
/// `people_payroll_rd_adj_inputs_engagement`.
pub const SQL_ADJ_INPUTS_ENGAGEMENT: &str = "SELECT id,version,person_id,worker_type,employment_type,start_date,end_date,job_title,branch_id,department_id FROM hr_engagements WHERE id=$1 AND company_id=$2 AND status IN ('active','ended')";
/// `people_payroll_rd_adj_prior_adjustments`.
pub const SQL_ADJ_PRIOR_ADJUSTMENTS: &str = "SELECT a.run_id,i.result_json,r.input_digest FROM hr_payroll_adjustments a JOIN hr_payroll_runs r ON r.id=a.run_id JOIN hr_payroll_items i ON i.run_id=r.id WHERE a.original_item_id=$1 AND r.status='posted' AND r.id<>$2 ORDER BY r.pay_date,r.id";
/// `people_payroll_rd_adj_source_fresh_row`.
pub const SQL_ADJ_SOURCE_FRESH_ROW: &str =
    "SELECT input_snapshot_json FROM hr_payroll_items WHERE run_id=$1";

fn wrap_json_row(statement: &str) -> String {
    format!("SELECT to_jsonb(x)::text AS image FROM ({statement} OFFSET 0) x")
}

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    if let Ok(Some(value)) = row.try_get::<Option<String>, _>(column) {
        return Ok(value);
    }
    if let Ok(Some(value)) = row.try_get::<Option<i64>, _>(column) {
        return Ok(value.to_string());
    }
    row.try_get::<Option<i32>, _>(column)
        .ok()
        .flatten()
        .map(|value| value.to_string())
        .ok_or_else(unavailable)
}

fn integer(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    row.try_get::<i64, _>(column)
        .or_else(|_| row.try_get::<i32, _>(column).map(i64::from))
        .or_else(|_| {
            row.try_get::<String, _>(column)
                .and_then(|value| value.parse::<i64>().map_err(|_| sqlx::Error::RowNotFound))
        })
        .map_err(|_| unavailable())
}

fn image_rows(rows: &[sqlx::postgres::PgRow]) -> Result<Vec<Value>, BusinessError> {
    rows.iter()
        .map(|row| {
            let image = text(row, "image")?;
            serde_json::from_str(&image).map_err(|_| unavailable())
        })
        .collect()
}

async fn wide(
    pool: &DatabasePool,
    statement: &str,
    binds: &[&str],
) -> Result<Vec<Value>, BusinessError> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(statement)));
    for bind in binds {
        query = query.bind(*bind);
    }
    let rows = query
        .fetch_all(pool.raw())
        .await
        .map_err(|_| unavailable())?;
    image_rows(&rows)
}

async fn wide_opt(
    pool: &DatabasePool,
    statement: &str,
    binds: &[Option<&str>],
) -> Result<Vec<Value>, BusinessError> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(statement)));
    for bind in binds {
        query = query.bind(*bind);
    }
    let rows = query
        .fetch_all(pool.raw())
        .await
        .map_err(|_| unavailable())?;
    image_rows(&rows)
}

async fn wide_one(
    pool: &DatabasePool,
    statement: &str,
    binds: &[&str],
) -> Result<Option<Value>, BusinessError> {
    Ok(wide(pool, statement, binds).await?.into_iter().next())
}

async fn count_of(
    pool: &DatabasePool,
    statement: &'static str,
    binds: &[&str],
) -> Result<i64, BusinessError> {
    let mut query = sqlx::query(statement);
    for bind in binds {
        query = query.bind(*bind);
    }
    let row = query
        .fetch_one(pool.raw())
        .await
        .map_err(|_| unavailable())?;
    integer(&row, "count")
}

pub struct PgPayrollDeferredRead {
    pool: DatabasePool,
}

impl PgPayrollDeferredRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    fn scope_pair(scope: Option<&str>) -> (Option<String>, Option<String>) {
        (scope.map(str::to_owned), scope.map(str::to_owned))
    }
}

impl PayrollDeferredRead for PgPayrollDeferredRead {
    fn readiness_run<'a>(
        &'a self,
        company: &'a str,
        run: &'a str,
    ) -> DeferredFuture<'a, Option<ReadinessRun>> {
        let pool = self.pool.clone();
        let (company, run) = (company.to_owned(), run.to_owned());
        Box::pin(async move {
            let row = wide_one(&pool, SQL_READINESS_RUN, &[&run, &company]).await?;
            row.map(|row| ReadinessRun::from_row(&row)).transpose()
        })
    }

    fn readiness_today<'a>(
        &'a self,
        company: &'a str,
        group: &'a str,
        now_ms: i64,
    ) -> DeferredFuture<'a, String> {
        let pool = self.pool.clone();
        let (company, group) = (company.to_owned(), group.to_owned());
        Box::pin(async move {
            let row = sqlx::query(SQL_READINESS_TIMEZONE)
                .bind(group.as_str())
                .bind(company.as_str())
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let timezone = match &row {
                Some(row) => text(row, "timezone").unwrap_or_else(|_| "UTC".into()),
                None => "UTC".into(),
            };
            // An unknown zone is the only expected failure here; keep the
            // retained 422 for it and 503 for genuine pool failures by
            // checking the zone through a probe only on error.
            match sqlx::query(SQL_LOCAL_DATE)
                .bind(now_ms)
                .bind(timezone.as_str())
                .fetch_one(pool.raw())
                .await
            {
                Ok(row) => text(&row, "today"),
                Err(error) => {
                    if error.to_string().to_ascii_lowercase().contains("time zone") {
                        Err(timezone_invalid())
                    } else {
                        Err(unavailable())
                    }
                }
            }
        })
    }

    fn readiness_employees<'a>(
        &'a self,
        company: &'a str,
        group: &'a str,
        currency: &'a str,
        period_end: &'a str,
        period_start: &'a str,
        scope: Option<&'a str>,
    ) -> DeferredFuture<'a, i64> {
        let pool = self.pool.clone();
        let (company, group, currency, period_end, period_start) = (
            company.to_owned(),
            group.to_owned(),
            currency.to_owned(),
            period_end.to_owned(),
            period_start.to_owned(),
        );
        let (scope1, scope2) = Self::scope_pair(scope);
        Box::pin(async move {
            let row = sqlx::query(SQL_READINESS_EMPLOYEES)
                .bind(company.as_str())
                .bind(group.as_str())
                .bind(currency.as_str())
                .bind(period_end.as_str())
                .bind(period_start.as_str())
                .bind(scope1.as_deref())
                .bind(scope2.as_deref())
                .fetch_one(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            integer(&row, "count")
        })
    }

    fn readiness_contractors<'a>(
        &'a self,
        company: &'a str,
        group: &'a str,
        period_end: &'a str,
        period_start: &'a str,
    ) -> DeferredFuture<'a, i64> {
        let pool = self.pool.clone();
        let (company, group, period_end, period_start) = (
            company.to_owned(),
            group.to_owned(),
            period_end.to_owned(),
            period_start.to_owned(),
        );
        Box::pin(async move {
            count_of(
                &pool,
                SQL_READINESS_CONTRACTORS,
                &[&company, &group, &period_end, &period_start],
            )
            .await
        })
    }

    fn readiness_missing<'a>(
        &'a self,
        company: &'a str,
        group: &'a str,
        currency: &'a str,
        period_end: &'a str,
        period_start: &'a str,
        scope: Option<&'a str>,
    ) -> DeferredFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let (company, group, currency, period_end, period_start) = (
            company.to_owned(),
            group.to_owned(),
            currency.to_owned(),
            period_end.to_owned(),
            period_start.to_owned(),
        );
        let (scope1, scope2) = Self::scope_pair(scope);
        Box::pin(async move {
            // Scope binds twice and must stay NULL when unscoped.
            let binds: [Option<&str>; 10] = [
                Some(company.as_str()),
                Some(group.as_str()),
                Some(currency.as_str()),
                Some(period_end.as_str()),
                Some(period_start.as_str()),
                scope1.as_deref(),
                scope2.as_deref(),
                Some(currency.as_str()),
                Some(period_start.as_str()),
                Some(period_end.as_str()),
            ];
            wide_opt(&pool, SQL_READINESS_MISSING, &binds).await
        })
    }

    fn readiness_missing_overtime<'a>(
        &'a self,
        company: &'a str,
        group: &'a str,
        currency: &'a str,
        period_start: &'a str,
        period_end: &'a str,
        scope: Option<&'a str>,
    ) -> DeferredFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let owned: Vec<String> = vec![
            currency.to_owned(),
            period_start.to_owned(),
            period_end.to_owned(),
            company.to_owned(),
            group.to_owned(),
            period_end.to_owned(),
            period_start.to_owned(),
            period_start.to_owned(),
            period_end.to_owned(),
            period_start.to_owned(),
            period_end.to_owned(),
        ];
        let scope = scope.map(str::to_owned);
        Box::pin(async move {
            let binds: [Option<&str>; 13] = [
                Some(owned[0].as_str()),
                Some(owned[1].as_str()),
                Some(owned[2].as_str()),
                Some(owned[3].as_str()),
                Some(owned[4].as_str()),
                Some(owned[5].as_str()),
                Some(owned[6].as_str()),
                scope.as_deref(),
                scope.as_deref(),
                Some(owned[7].as_str()),
                Some(owned[8].as_str()),
                Some(owned[9].as_str()),
                Some(owned[10].as_str()),
            ];
            wide_opt(&pool, SQL_READINESS_MISSING_OVERTIME, &binds).await
        })
    }

    fn readiness_pending_time<'a>(
        &'a self,
        company: &'a str,
        group: &'a str,
        period_start: &'a str,
        period_end: &'a str,
    ) -> DeferredFuture<'a, i64> {
        let pool = self.pool.clone();
        let (company, group, period_start, period_end) = (
            company.to_owned(),
            group.to_owned(),
            period_start.to_owned(),
            period_end.to_owned(),
        );
        Box::pin(async move {
            count_of(
                &pool,
                SQL_READINESS_PENDING_TIME,
                &[&company, &group, &period_start, &period_end],
            )
            .await
        })
    }

    fn cost_engagements<'a>(&'a self, run: &'a ReadinessRun) -> DeferredFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let owned: Vec<String> = vec![
            run.company_id.clone(),
            run.pay_group_id.clone(),
            run.currency.clone(),
            run.period_end.clone(),
            run.period_start.clone(),
        ];
        let scope = run.scope_engagement_id.clone();
        Box::pin(async move {
            let binds: [Option<&str>; 7] = [
                Some(owned[0].as_str()),
                Some(owned[1].as_str()),
                Some(owned[2].as_str()),
                Some(owned[3].as_str()),
                Some(owned[4].as_str()),
                scope.as_deref(),
                scope.as_deref(),
            ];
            wide_opt(&pool, SQL_COST_ENGAGEMENTS, &binds).await
        })
    }

    fn cost_assignments<'a>(
        &'a self,
        engagement: &'a str,
        company: &'a str,
        period_end: &'a str,
        period_start: &'a str,
    ) -> DeferredFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let owned: Vec<String> = vec![
            engagement.to_owned(),
            company.to_owned(),
            period_end.to_owned(),
            period_start.to_owned(),
        ];
        Box::pin(async move {
            let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
            wide(&pool, SQL_COST_ASSIGNMENTS, &refs).await
        })
    }

    fn cost_time<'a>(
        &'a self,
        engagement: &'a str,
        period_start: &'a str,
        period_end: &'a str,
    ) -> DeferredFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let owned: Vec<String> = vec![
            engagement.to_owned(),
            period_start.to_owned(),
            period_end.to_owned(),
        ];
        Box::pin(async move {
            let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
            wide(&pool, SQL_COST_TIME, &refs).await
        })
    }

    fn source_rows<'a>(&'a self, run: &'a str) -> DeferredFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let run = run.to_owned();
        Box::pin(async move { wide(&pool, SQL_SOURCE_ROWS, &[&run]).await })
    }

    fn source_current<'a>(&'a self, run: &'a ReadinessRun) -> DeferredFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let owned: Vec<String> = vec![
            run.company_id.clone(),
            run.pay_group_id.clone(),
            run.currency.clone(),
            run.period_end.clone(),
            run.period_start.clone(),
        ];
        let scope = run.scope_engagement_id.clone();
        Box::pin(async move {
            let binds: [Option<&str>; 7] = [
                Some(owned[0].as_str()),
                Some(owned[1].as_str()),
                Some(owned[2].as_str()),
                Some(owned[3].as_str()),
                Some(owned[4].as_str()),
                scope.as_deref(),
                scope.as_deref(),
            ];
            wide_opt(&pool, SQL_SOURCE_CURRENT, &binds).await
        })
    }

    fn source_group<'a>(
        &'a self,
        group: &'a str,
        company: &'a str,
    ) -> DeferredFuture<'a, Option<Value>> {
        let pool = self.pool.clone();
        let (group, company) = (group.to_owned(), company.to_owned());
        Box::pin(async move { wide_one(&pool, SQL_SOURCE_GROUP, &[&group, &company]).await })
    }

    fn source_engagement<'a>(
        &'a self,
        engagement: &'a str,
        company: &'a str,
    ) -> DeferredFuture<'a, Option<Value>> {
        let pool = self.pool.clone();
        let (engagement, company) = (engagement.to_owned(), company.to_owned());
        Box::pin(
            async move { wide_one(&pool, SQL_SOURCE_ENGAGEMENT, &[&engagement, &company]).await },
        )
    }

    fn source_payee<'a>(
        &'a self,
        person: &'a str,
        company: &'a str,
    ) -> DeferredFuture<'a, Option<Value>> {
        let pool = self.pool.clone();
        let (person, company) = (person.to_owned(), company.to_owned());
        Box::pin(async move { wide_one(&pool, SQL_SOURCE_PAYEE, &[&person, &company]).await })
    }

    fn source_compensation<'a>(
        &'a self,
        engagement: &'a str,
        period_end: &'a str,
        period_start: &'a str,
    ) -> DeferredFuture<'a, Option<Value>> {
        let pool = self.pool.clone();
        let owned: Vec<String> = vec![
            engagement.to_owned(),
            period_end.to_owned(),
            period_start.to_owned(),
        ];
        Box::pin(async move {
            let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
            wide_one(&pool, SQL_SOURCE_COMPENSATION, &refs).await
        })
    }

    fn source_entries<'a>(
        &'a self,
        engagement: &'a str,
        period_start: &'a str,
        period_end: &'a str,
    ) -> DeferredFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let owned: Vec<String> = vec![
            engagement.to_owned(),
            period_start.to_owned(),
            period_end.to_owned(),
        ];
        Box::pin(async move {
            let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
            wide(&pool, SQL_SOURCE_ENTRIES, &refs).await
        })
    }

    fn source_cost_assignments<'a>(
        &'a self,
        engagement: &'a str,
        company: &'a str,
        active_end: &'a str,
        active_start: &'a str,
    ) -> DeferredFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let owned: Vec<String> = vec![
            engagement.to_owned(),
            company.to_owned(),
            active_end.to_owned(),
            active_start.to_owned(),
        ];
        Box::pin(async move {
            let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
            wide(&pool, SQL_SOURCE_COST_ASSIGNMENTS, &refs).await
        })
    }

    fn source_handoffs<'a>(
        &'a self,
        engagement: &'a str,
        period_start: &'a str,
        period_end: &'a str,
    ) -> DeferredFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let owned: Vec<String> = vec![
            engagement.to_owned(),
            period_start.to_owned(),
            period_end.to_owned(),
        ];
        Box::pin(async move {
            let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
            wide(&pool, SQL_SOURCE_HANDOFFS, &refs).await
        })
    }

    fn source_advances<'a>(
        &'a self,
        company: &'a str,
        engagement: &'a str,
        period_end: &'a str,
        period_start: &'a str,
        run: &'a str,
    ) -> DeferredFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let owned: Vec<String> = vec![
            company.to_owned(),
            engagement.to_owned(),
            period_end.to_owned(),
            period_start.to_owned(),
            run.to_owned(),
        ];
        Box::pin(async move {
            let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
            wide(&pool, SQL_SOURCE_ADVANCES, &refs).await
        })
    }

    fn other_source<'a>(
        &'a self,
        company: &'a str,
        run: &'a str,
    ) -> DeferredFuture<'a, Option<OtherSource>> {
        let pool = self.pool.clone();
        let (company, run) = (company.to_owned(), run.to_owned());
        Box::pin(async move {
            let rows = sqlx::query(SQL_OTHER_SOURCE)
                .bind(run.as_str())
                .bind(company.as_str())
                .fetch_all(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            if rows.len() != 1 {
                return Ok(None);
            }
            let row = &rows[0];
            let run_text = text(row, "run")?;
            let journal_id = text(row, "journal_id")?;
            let posting = text(row, "posting")?;
            let receipt = text(row, "receipt")?;
            let run_value: Value = serde_json::from_str(&run_text).map_err(|_| unavailable())?;
            let receipt_value: Value = serde_json::from_str(&receipt).map_err(|_| unavailable())?;
            let posting_command_id = field_str(&receipt_value, "command_id")
                .map(str::to_owned)
                .unwrap_or_else(|| super::domain::js_stringify(&receipt_value["command_id"]));
            let items = wide(&pool, SQL_OTHER_ITEMS, &[&run]).await?;
            // Retained image: JSON.stringify([row, items]) with the driver
            // column order (run, journal_id, posting, receipt).
            let mut image = String::from("[{\"run\":");
            image.push_str(&super::domain::js_stringify(&Value::String(
                run_text.clone(),
            )));
            image.push_str(",\"journal_id\":");
            image.push_str(&super::domain::js_stringify(&Value::String(
                journal_id.clone(),
            )));
            image.push_str(",\"posting\":");
            image.push_str(&super::domain::js_stringify(&Value::String(
                posting.clone(),
            )));
            image.push_str(",\"receipt\":");
            image.push_str(&super::domain::js_stringify(&Value::String(
                receipt.clone(),
            )));
            image.push_str("},[");
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    image.push(',');
                }
                image.push_str("{\"image\":");
                image.push_str(&super::domain::js_stringify(
                    &item.get("image").cloned().unwrap_or(Value::Null),
                ));
                image.push('}');
            }
            image.push_str("]]");
            let identity_payload = serde_json::json!([company, run, journal_id, posting, receipt]);
            Ok(Some(OtherSource {
                run: run_value,
                journal_id,
                posting_command_id,
                image,
                identity: sha256_hex(&super::domain::js_stringify(&identity_payload)),
            }))
        })
    }

    fn other_schema_available<'a>(&'a self) -> DeferredFuture<'a, bool> {
        let pool = self.pool.clone();
        Box::pin(async move {
            let row = sqlx::query(SQL_OTHER_SCHEMA_AVAILABLE)
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn directory_person<'a>(
        &'a self,
        actor: &'a DeferredActor,
        person: &'a str,
        engagement: Option<&'a str>,
    ) -> DeferredFuture<'a, Option<Value>> {
        let pool = self.pool.clone();
        let owned = (
            actor.company_id.clone(),
            actor.branch_id.clone(),
            actor.department_id.clone(),
            person.to_owned(),
            engagement.map(str::to_owned),
        );
        Box::pin(async move {
            let (company, branch, department, person, engagement) = owned;
            let binds: [Option<&str>; 10] = [
                engagement.as_deref(),
                engagement.as_deref(),
                Some(person.as_str()),
                Some(company.as_str()),
                engagement.as_deref(),
                engagement.as_deref(),
                branch.as_deref(),
                branch.as_deref(),
                department.as_deref(),
                department.as_deref(),
            ];
            wide_opt(&pool, SQL_DIRECTORY_PERSON, &binds)
                .await
                .map(|rows| rows.into_iter().next())
        })
    }

    fn person_compensation<'a>(&'a self, engagement: &'a str) -> DeferredFuture<'a, Option<Value>> {
        let pool = self.pool.clone();
        let engagement = engagement.to_owned();
        Box::pin(async move { wide_one(&pool, SQL_PERSON_COMPENSATION, &[&engagement]).await })
    }

    fn person_leave<'a>(
        &'a self,
        person: &'a str,
        company: &'a str,
        branch: Option<&'a str>,
        enforced: bool,
    ) -> DeferredFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let (person, company) = (person.to_owned(), company.to_owned());
        let branch = branch.map(str::to_owned);
        Box::pin(async move {
            let statement = if enforced {
                SQL_PERSON_LEAVE_ENFORCED
            } else {
                SQL_PERSON_LEAVE_OPEN
            };
            let binds: [Option<&str>; 4] = [
                Some(person.as_str()),
                Some(company.as_str()),
                branch.as_deref(),
                branch.as_deref(),
            ];
            wide_opt(&pool, statement, &binds).await
        })
    }

    fn person_time<'a>(
        &'a self,
        engagement: &'a str,
        enforced: bool,
    ) -> DeferredFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let engagement = engagement.to_owned();
        Box::pin(async move {
            let statement = if enforced {
                SQL_PERSON_TIME_ENFORCED
            } else {
                SQL_PERSON_TIME_OPEN
            };
            wide(&pool, statement, &[&engagement]).await
        })
    }

    fn person_revisions<'a>(&'a self, engagement: &'a str) -> DeferredFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let engagement = engagement.to_owned();
        Box::pin(async move { wide(&pool, SQL_PERSON_REVISIONS, &[&engagement]).await })
    }

    fn person_recommended_pay<'a>(
        &'a self,
        company: &'a str,
        position: &'a str,
    ) -> DeferredFuture<'a, Option<Value>> {
        let pool = self.pool.clone();
        let (company, position) = (company.to_owned(), position.to_owned());
        Box::pin(async move {
            wide_one(&pool, SQL_PERSON_RECOMMENDED_PAY, &[&company, &position]).await
        })
    }

    fn person_recommended_leave<'a>(
        &'a self,
        company: &'a str,
        level: &'a str,
    ) -> DeferredFuture<'a, Option<Value>> {
        let pool = self.pool.clone();
        let (company, level) = (company.to_owned(), level.to_owned());
        Box::pin(
            async move { wide_one(&pool, SQL_PERSON_RECOMMENDED_LEAVE, &[&company, &level]).await },
        )
    }

    fn person_leave_assignment<'a>(
        &'a self,
        company: &'a str,
        engagement: &'a str,
    ) -> DeferredFuture<'a, Option<Value>> {
        let pool = self.pool.clone();
        let (company, engagement) = (company.to_owned(), engagement.to_owned());
        Box::pin(async move {
            wide_one(&pool, SQL_PERSON_LEAVE_ASSIGNMENT, &[&company, &engagement]).await
        })
    }
}

/// Owner-local Thai evidence (`thaiEvidenceForEmployee`,
/// `application/payroll-statutory.ts:139-153` + `thaiPackForRun:76-89`).
pub struct PgThaiEvidencePort {
    pool: DatabasePool,
}

impl PgThaiEvidencePort {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl ThaiEvidencePort for PgThaiEvidencePort {
    fn thai_evidence<'a>(
        &'a self,
        run: &'a ReadinessRun,
        engagement: &'a str,
    ) -> DeferredFuture<'a, ThaiEvidence> {
        let pool = self.pool.clone();
        let run = run.clone();
        let engagement = engagement.to_owned();
        Box::pin(async move {
            let conflict = |code: &'static str, message: &'static str| {
                business(FailureKind::Conflict, code, message)
            };
            let pack_id = run.country_pack_id.as_deref().unwrap_or("");
            if pack_id.is_empty() || run.pay_date.is_empty() || run.currency != "THB" {
                return Err(conflict(
                    "PAYROLL_COUNTRY_PACK_REQUIRED",
                    "Select an active Thai rule pack and THB payroll currency.",
                ));
            }
            let row = wide_one(&pool, SQL_THAI_COUNTRY_PACK, &[pack_id]).await?;
            let Some(row) = row else {
                return Err(conflict(
                    "PAYROLL_COUNTRY_PACK_INACTIVE",
                    "The selected payroll rule pack is not active.",
                ));
            };
            if field_str(&row, "status") != Some("active") {
                return Err(conflict(
                    "PAYROLL_COUNTRY_PACK_INACTIVE",
                    "The selected payroll rule pack is not active.",
                ));
            }
            let rules_text = field_str(&row, "rules_json").ok_or_else(unavailable)?;
            let rules: Value = serde_json::from_str(rules_text).map_err(|_| unavailable())?;
            let digest = recognized_thai_pack(
                &rules,
                field_str(&row, "country_code").unwrap_or(""),
                field_str(&row, "version").unwrap_or(""),
            )?;
            let effective_from = rules
                .get("rules")
                .and_then(|r| r.get("effectiveFrom"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let effective_to = rules
                .get("rules")
                .and_then(|r| r.get("effectiveTo"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if field_str(&row, "adapter_id") != Some(super::domain::THAI_ADAPTER_ID)
                || field_str(&row, "source_digest") != Some(digest.as_str())
                || run.pay_date.as_str() < effective_from
                || run.pay_date.as_str() > effective_to
            {
                return Err(conflict(
                    "PAYROLL_COUNTRY_PACK_NOT_EFFECTIVE",
                    "The adapter and immutable rule evidence must be effective on the pay date.",
                ));
            }
            let group = wide_one(
                &pool,
                SQL_THAI_PAY_GROUP,
                &[&run.pay_group_id, &run.company_id],
            )
            .await?;
            let group_ok = group.as_ref().is_some_and(|group| {
                field_str(group, "country_code") == Some("TH")
                    && field_str(group, "currency") == Some("THB")
                    && field_str(group, "frequency") == Some("monthly")
            });
            if !group_ok {
                return Err(conflict(
                    "PAYROLL_FREQUENCY_ADAPTER_UNSUPPORTED",
                    "This Thai adapter aggregates salaried, daily and hourly wages in a monthly Section 33 pay group.",
                ));
            }
            let year: i64 = run.pay_date.get(..4).unwrap_or("").parse().unwrap_or(0);
            // tax_year binds as an integer in the retained statement.
            let profile_rows = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(
                SQL_THAI_PROFILES_EFFECTIVE,
            )))
            .bind(run.company_id.as_str())
            .bind(engagement.as_str())
            .bind(year as i32)
            .bind(run.pay_date.as_str())
            .bind(run.pay_date.as_str())
            .fetch_all(pool.raw())
            .await
            .map_err(|_| unavailable())?;
            let profiles = image_rows(&profile_rows)?;
            if profiles.len() != 1
                || profiles[0].get("prior_income_complete") != Some(&Value::Bool(true))
            {
                return Err(business(
                    FailureKind::InvalidInput,
                    "PAYROLL_STATUTORY_EVIDENCE_INCOMPLETE",
                    "Verify annual deductions, eligibility, payment count and opening YTD before statutory calculation.",
                ));
            }
            let profile = profiles.into_iter().next().unwrap();
            let opening = field_string(&profile, "opening_through_date");
            let jan1 = format!("{year}-01-01");
            let prior_items = wide(
                &pool,
                SQL_THAI_PRIOR_ITEMS,
                &[
                    run.company_id.as_str(),
                    engagement.as_str(),
                    opening.as_str(),
                    run.pay_date.as_str(),
                    run.id.as_str(),
                    jan1.as_str(),
                ],
            )
            .await?;
            for item in &prior_items {
                let result_text = field_str(item, "result_json").unwrap_or("");
                let parsed: Value = serde_json::from_str(result_text).map_err(|_| unavailable())?;
                let adapter = parsed
                    .get("statutory")
                    .and_then(|s| s.get("adapterId"))
                    .filter(|v| !v.is_null());
                if adapter.is_none() {
                    return Err(business(
                        FailureKind::InvalidInput,
                        "PAYROLL_YTD_UNVERIFIED",
                        "Import reviewed opening YTD through the last gross-pay preview before calculating statutory payroll.",
                    ));
                }
            }
            Ok(ThaiEvidence {
                pack_id: field_string(&row, "id"),
                pack_record_version: field_i64(&row, "record_version").ok_or_else(unavailable)?,
                source_digest: digest,
                rules_json: rules_text.to_owned(),
                profile,
                prior_items,
            })
        })
    }
}

/// Owner-local adjustment inputs/freshness
/// (`application/payroll-adjustments.ts:200-214,260-266` + `originalSource`
/// and `timeSources`).
pub struct PgPayrollAdjustmentPort {
    pool: DatabasePool,
    thai: Arc<PgThaiEvidencePort>,
}

impl PgPayrollAdjustmentPort {
    pub fn new(pool: DatabasePool, thai: Arc<PgThaiEvidencePort>) -> Self {
        Self { pool, thai }
    }

    async fn original_source(
        &self,
        company: &str,
        run_id: &str,
        item_id: &str,
    ) -> Result<Value, BusinessError> {
        let parse_source = |row: &Value| -> Result<Value, BusinessError> {
            let text = field_str(row, "source").ok_or_else(unavailable)?;
            serde_json::from_str(text).map_err(|_| unavailable())
        };
        let run_row = wide_one(&self.pool, SQL_ADJ_ORIGINAL_RUN, &[run_id, company]).await?;
        let item_row = wide_one(&self.pool, SQL_ADJ_ORIGINAL_ITEM, &[item_id, run_id]).await?;
        let (Some(run_row), Some(item_row)) = (run_row, item_row) else {
            return Err(business(
                FailureKind::NotFound,
                "PAYROLL_ADJUSTMENT_SOURCE_NOT_FOUND",
                "Select a posted statutory employee item in this Company.",
            ));
        };
        let slips = wide(&self.pool, SQL_ADJ_ORIGINAL_SLIPS, &[run_id, item_id]).await?;
        if slips.len() != 1 {
            return Err(business(
                FailureKind::Conflict,
                "PAYROLL_ADJUSTMENT_SLIP_REQUIRED",
                "The original posted employee payslip must be retained before correction.",
            ));
        }
        Ok(serde_json::json!({
            "run": parse_source(&run_row)?,
            "item": parse_source(&item_row)?,
            "slips": slips,
        }))
    }

    async fn time_sources(
        &self,
        origin: &Value,
        values: &Value,
    ) -> Result<Vec<Value>, BusinessError> {
        let ids: Vec<String> = values
            .get("timeEntryIds")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => super::domain::js_stringify(other),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut sorted = ids.clone();
        sorted.sort();
        sorted.dedup();
        if sorted.len() != ids.len() {
            return Err(business(
                FailureKind::InvalidInput,
                "PAYROLL_ADJUSTMENT_TIME_DUPLICATE",
                "Select each late time source once.",
            ));
        }
        let item = &origin["item"];
        let run = &origin["run"];
        let entries = {
            let rows = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(SQL_ADJ_TIME_SOURCES)))
                .bind(field_string(item, "engagement_id"))
                .bind(field_string(run, "company_id"))
                .bind(sorted.clone())
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            image_rows(&rows)?
        };
        let original_entries = item
            .get("input_snapshot_json")
            .and_then(|v| {
                v.as_str()
                    .and_then(|text| serde_json::from_str::<Value>(text).ok())
                    .or_else(|| Some(v.clone()))
            })
            .and_then(|snap| {
                snap.get("hours")
                    .and_then(|h| h.get("entries"))
                    .and_then(Value::as_array)
                    .cloned()
            })
            .unwrap_or_default();
        let invalid = entries.len() != sorted.len()
            || entries.iter().any(|entry| {
                let work_date = field_string(entry, "work_date");
                work_date < field_string(run, "period_start")
                    || work_date > field_string(run, "period_end")
                    || js_number_of(entry.get("regular_hours")) != 0.0
                    || js_number_of(entry.get("overtime_hours")) <= 0.0
                    || original_entries
                        .iter()
                        .any(|old| old.get("id") == entry.get("id"))
            });
        if invalid {
            return Err(business(
                FailureKind::InvalidInput,
                "PAYROLL_ADJUSTMENT_TIME_INVALID",
                "Use independently approved late overtime, within the original work period, with zero regular hours and absent from its posted inputs.",
            ));
        }
        let original_costs = item
            .get("input_snapshot_json")
            .and_then(|v| {
                v.as_str()
                    .and_then(|text| serde_json::from_str::<Value>(text).ok())
                    .or_else(|| Some(v.clone()))
            })
            .and_then(|snap| {
                snap.get("costAssignments")
                    .and_then(Value::as_array)
                    .cloned()
            })
            .unwrap_or_default();
        for entry in &entries {
            let work_date = field_string(entry, "work_date");
            let costs: Vec<&Value> = original_costs
                .iter()
                .filter(|cost| {
                    field_str(cost, "effective_from").is_some_and(|from| from <= work_date.as_str())
                        && match cost.get("effective_to") {
                            None | Some(Value::Null) => true,
                            Some(Value::String(to)) => to.as_str() >= work_date.as_str(),
                            Some(_) => false,
                        }
                })
                .collect();
            if costs.len() != 1
                || field_str(costs[0], "evidence_status") != Some("verified")
                || entry.get("cost_assignment_id") != costs[0].get("id")
                || entry.get("cost_branch_id") != costs[0].get("branch_id")
                || entry.get("cost_department_id") != costs[0].get("department_id")
            {
                return Err(business(
                    FailureKind::InvalidInput,
                    "PAYROLL_TIME_COST_EVIDENCE_MISSING",
                    "Late time must retain the verified original work placement.",
                ));
            }
        }
        if js_number_of(values.get("taxableArrearsMinor"))
            + js_number_of(values.get("nonTaxableArrearsMinor"))
            == 0.0
            && entries.is_empty()
        {
            return Err(business(
                FailureKind::InvalidInput,
                "PAYROLL_ADJUSTMENT_EMPTY",
                "Record an evidenced arrear or an approved late overtime source.",
            ));
        }
        Ok(entries)
    }
}

impl PayrollAdjustmentPort for PgPayrollAdjustmentPort {
    fn adjustment_inputs<'a>(&'a self, run: &'a ReadinessRun) -> DeferredFuture<'a, Value> {
        let pool = self.pool.clone();
        let me = self.clone_pool();
        let run = run.clone();
        Box::pin(async move {
            let changed = |message: &'static str| {
                business(
                    FailureKind::Conflict,
                    "PAYROLL_ADJUSTMENT_SOURCE_CHANGED",
                    message,
                )
            };
            let row = wide_one(
                &pool,
                SQL_ADJ_INPUTS_ROW,
                &[run.id.as_str(), run.company_id.as_str()],
            )
            .await?;
            let Some(row) = row else {
                return Err(changed("The active correction source is missing."));
            };
            let origin = me
                .original_source(
                    &run.company_id,
                    &field_string(&row, "original_run_id"),
                    &field_string(&row, "original_item_id"),
                )
                .await?;
            let stored_text = field_str(&row, "source_snapshot_json").ok_or_else(unavailable)?;
            let stored: Value = serde_json::from_str(stored_text).map_err(|_| unavailable())?;
            if !equal(Some(&origin), Some(&stored)) {
                return Err(changed(
                    "The original posted source does not match its retained correction evidence.",
                ));
            }
            let time_ids: Value =
                serde_json::from_str(field_str(&row, "time_entries_json").unwrap_or("[]"))
                    .map_err(|_| unavailable())?;
            let values = serde_json::json!({
                "taxableArrearsMinor": js_number_of(row.get("taxable_arrears_minor")) as i64,
                "nonTaxableArrearsMinor": js_number_of(row.get("non_taxable_arrears_minor")) as i64,
                "socialSecurityWageMinor": js_number_of(row.get("social_security_wage_minor")) as i64,
                "timeEntryIds": time_ids,
                "reason": field_string(&row, "reason"),
                "evidenceRef": field_string(&row, "evidence_ref"),
            });
            let entries = me.time_sources(&origin, &values).await?;
            let original_snapshot: Value = origin
                .get("item")
                .and_then(|item| item.get("input_snapshot_json"))
                .map(|v| match v {
                    Value::String(text) => serde_json::from_str(text).unwrap_or(Value::Null),
                    other => other.clone(),
                })
                .unwrap_or(Value::Null);
            let engagement_id = field_string(&row, "engagement_id");
            let engagement = wide_one(
                &pool,
                SQL_ADJ_INPUTS_ENGAGEMENT,
                &[engagement_id.as_str(), run.company_id.as_str()],
            )
            .await?;
            let person_id = engagement
                .as_ref()
                .map(|e| field_string(e, "person_id"))
                .unwrap_or_default();
            let payee = wide_one(
                &pool,
                SQL_SOURCE_PAYEE,
                &[person_id.as_str(), run.company_id.as_str()],
            )
            .await?;
            let (Some(engagement), Some(payee)) = (engagement, payee) else {
                return Err(business(
                    FailureKind::InvalidInput,
                    "PAYROLL_PAYEE_INVALID",
                    "Verify the original employee identity before correcting payroll.",
                ));
            };
            let prior_adjustments = wide(
                &pool,
                SQL_ADJ_PRIOR_ADJUSTMENTS,
                &[
                    field_string(&row, "original_item_id").as_str(),
                    run.id.as_str(),
                ],
            )
            .await?;
            let overtime: f64 = entries
                .iter()
                .map(|e| js_number_of(e.get("overtime_hours")))
                .sum();
            let evidence = me.thai.thai_evidence(&run, &engagement_id).await?;
            let original_statutory = origin
                .get("item")
                .and_then(|item| item.get("result_json"))
                .and_then(|v| match v {
                    Value::String(text) => serde_json::from_str::<Value>(text).ok(),
                    other => Some(other.clone()),
                })
                .and_then(|result| result.get("statutory").cloned())
                .unwrap_or(Value::Null);
            let mut out = original_snapshot.as_object().cloned().unwrap_or_default();
            let put = |out: &mut serde_json::Map<String, Value>, key: &str, value: Value| {
                out.insert(key.to_owned(), value);
            };
            put(
                &mut out,
                "compensation",
                original_snapshot
                    .get("compensation")
                    .cloned()
                    .unwrap_or(Value::Null),
            );
            put(
                &mut out,
                "policy",
                original_snapshot
                    .get("policy")
                    .cloned()
                    .unwrap_or(Value::Null),
            );
            put(
                &mut out,
                "costAssignments",
                original_snapshot
                    .get("costAssignments")
                    .cloned()
                    .unwrap_or(Value::Null),
            );
            put(&mut out, "engagement", engagement);
            put(&mut out, "payee", payee);
            put(
                &mut out,
                "hours",
                serde_json::json!({
                    "regular": 0,
                    "overtime": overtime,
                    "entries": entries,
                    "handoffs": [],
                }),
            );
            put(&mut out, "benefitInputs", Value::Array(vec![]));
            put(&mut out, "advanceRepayments", Value::Array(vec![]));
            put(
                &mut out,
                "period",
                serde_json::json!({"start": run.period_start, "end": run.period_end}),
            );
            put(&mut out, "thaiStatutory", evidence.to_value());
            put(
                &mut out,
                "adjustment",
                serde_json::json!({
                    "runId": run.id,
                    "originalRunId": row.get("original_run_id").cloned().unwrap_or(Value::Null),
                    "originalItemId": row.get("original_item_id").cloned().unwrap_or(Value::Null),
                    "sourceRef": row.get("source_ref").cloned().unwrap_or(Value::Null),
                    "sourceDigest": row.get("source_digest").cloned().unwrap_or(Value::Null),
                    "sourceRevision": js_number_of(row.get("source_revision")) as i64,
                    "revisionId": row.get("revision_id").cloned().unwrap_or(Value::Null),
                    "values": values,
                    "originalStatutory": original_statutory,
                    "priorAdjustments": prior_adjustments,
                }),
            );
            Ok(Value::Object(out))
        })
    }

    fn adjustment_fresh<'a>(&'a self, run: &'a ReadinessRun) -> DeferredFuture<'a, ()> {
        let pool = self.pool.clone();
        let me = self.clone_pool();
        let run = run.clone();
        Box::pin(async move {
            let row = wide_one(&pool, SQL_ADJ_SOURCE_FRESH_ROW, &[run.id.as_str()]).await?;
            let Some(row) = row else {
                return Err(business(
                    FailureKind::Conflict,
                    "PREVIEW_REQUIRED",
                    "Calculate the correction before reviewing it.",
                ));
            };
            let stored_text = field_str(&row, "input_snapshot_json").ok_or_else(unavailable)?;
            let stored: Value = serde_json::from_str(stored_text).map_err(|_| unavailable())?;
            let current = me.adjustment_inputs(&run).await?;
            if !equal(Some(&stored), Some(&current)) {
                return Err(business(
                    FailureKind::Conflict,
                    "PAYROLL_ADJUSTMENT_SOURCE_CHANGED",
                    "Correction inputs or actual prior payroll changed; recalculate before review.",
                ));
            }
            Ok(())
        })
    }
}

impl PgPayrollAdjustmentPort {
    fn clone_pool(&self) -> PgPayrollAdjustmentPort {
        PgPayrollAdjustmentPort {
            pool: self.pool.clone(),
            thai: self.thai.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_payroll_deferred::domain::valid_id;

    #[test]
    fn deferred_statements_keep_retained_kinds_and_binds() {
        assert!(SQL_READINESS_RUN.ends_with("company_id=$2"));
        assert!(SQL_LOCAL_DATE.contains("AT TIME ZONE $2::text"));
        assert!(SQL_READINESS_EMPLOYEES.contains("($6::text IS NULL OR e.id=$7)"));
        assert!(SQL_READINESS_MISSING.contains("LIMIT 20"));
        assert!(SQL_READINESS_MISSING_OVERTIME.contains("COALESCE(c.hourly_rate_minor,0)<=0"));
        assert!(SQL_COST_ENGAGEMENTS.contains("e.worker_type='employee'"));
        assert!(SQL_SOURCE_ROWS.contains("ORDER BY engagement_id"));
        assert!(SQL_SOURCE_PAYEE.contains("status='active'"));
        assert!(
            SQL_OTHER_SCHEMA_AVAILABLE.contains("1066_payroll_other_liability_remittances.sql")
        );
        assert!(SQL_DIRECTORY_PERSON.contains("p.merged_into_id IS NULL"));
        assert!(SQL_DIRECTORY_PERSON.contains("($9::text IS NULL OR e.department_id=$10)"));
        assert!(SQL_PERSON_LEAVE_ENFORCED.contains("people-workforce"));
        assert!(SQL_PERSON_LEAVE_OPEN.contains("AND TRUE"));
        assert!(SQL_PERSON_TIME_ENFORCED.contains("parent.package_version IN (1)"));
        assert!(SQL_THAI_PROFILES_EFFECTIVE.contains("tax_year=$3"));
        assert!(SQL_THAI_PRIOR_ITEMS.contains("r.currency='THB'"));
        assert!(SQL_ADJ_INPUTS_ROW.contains("a.active"));
        assert!(SQL_ADJ_TIME_SOURCES.contains("id=ANY($3::text[])"));
        assert!(SQL_ADJ_SOURCE_FRESH_ROW.contains("input_snapshot_json"));
        assert!(valid_id("acme-co"));
        assert!(!valid_id("bad id"));
        let _ = utc_unused();
    }

    fn utc_unused() -> bool {
        true
    }
}
