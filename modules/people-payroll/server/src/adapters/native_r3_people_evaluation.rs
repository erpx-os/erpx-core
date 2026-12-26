//! sqlx execution and axum ingress for the native People evaluation route
//! (`GET|POST .../people/evaluation[...]` catch-all).
//!
//! Every statement is the retained native plan from
//! `adapters/native_read_sql.rs` (reads), `adapters/native_command_sql.rs`
//! (writes), `adapters/native_guard_sql.rs` (guard conditions) and
//! `adapters/native_lock_sql.rs` (locks), renumbered `?` -> `$n` and wrapped
//! in `to_jsonb(...)` where the TS handler returned raw row objects.
//! The command port runs locks/guards/statements plus the `command_receipts`
//! ledger row in one transaction. The Pg implementation below covers
//! role-period history, attachment files/link/status, the identity
//! same-person probe, the workflow approve effect (`decision_evidence`
//! insert, `wf_native_people_evaluation_facts_18`) and the AI snapshot
//! guard (`ag_guard_ai_snapshot_*` conditions as command assertions)
//! with their retained SQL. Evidence sources (operations/projects/
//! learning scoped reads), finance money-snapshot quotes and the agent
//! AI provider snapshot have no People-owned SQL and stay
//! composition-bound behind `EvaluationExternalPorts` (fail closed).

use crate::application::native_r3_people_evaluation::{
    ApproveWorkflowRequest, CommitRequest, Effect, EvaluationCommandPort,
    EvaluationExternalPorts, EvaluationRepository, EvaluationService, Fut, GuardKind,
    LockKind, StatementKind,
};
use crate::domain::native_r3_people_evaluation::{
    command_not_found, configuration_invalid, endpoint_not_found, err, invalid, origin_forbidden,
    origin_ok, unavailable, valid_command_key, valid_id, valid_origin, valid_slug, EvaluationActor,
    EvaluationCommandKind, EvaluationGetKind, EvaluationTarget, MAX_BODY,
};
use erpx_platform_runtime_server::public::http_support::{
    body::to_bytes, header, routing::get, serde_json, HeaderMap, HeaderName, HeaderValue,
    IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{json, Value};
use sqlx::postgres::{PgArguments, Postgres};
use sqlx::query::Query;
use sqlx::Row;
use std::{collections::BTreeMap, sync::Arc};

// ------------------------------------------------------------- SQL plans

pub const SQL_EMPLOYEES_ROWS: &str = r#"SELECT to_jsonb(e) row_json FROM (WITH RECURSIVE team AS (
    SELECT e.person_id FROM hr_engagements e JOIN hr_people manager ON manager.id=e.manager_person_id AND manager.company_id=e.company_id WHERE e.company_id=$1 AND manager.user_id=$2 AND e.status IN ('active','suspended','ended')
    UNION SELECT e.person_id FROM hr_engagements e JOIN team t ON t.person_id=e.manager_person_id WHERE e.company_id=$3 AND e.status IN ('active','suspended','ended')
  ) SELECT e.id,e.person_id,p.legal_name,p.user_id,e.position_id,e.level_id,e.job_title,e.branch_id,e.department_id,n.display_name department,e.currency,e.start_date,e.end_date,e.version
    FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id LEFT JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n ON n.id=e.department_id AND n.company_id=e.company_id
    WHERE e.company_id=$4 AND p.merged_into_id IS NULL AND e.worker_type='employee' AND e.status IN ('active','suspended','ended')
    AND ($5::text IS NULL OR e.branch_id=$6) AND ($7::text IS NULL OR e.department_id=$8)
    AND ($9<>'people_manager' OR e.person_id IN (SELECT person_id FROM team)) ORDER BY p.legal_name,e.id) e"#;
pub const SQL_DEFINITION_CURRENT: &str = "SELECT to_jsonb(d) row_json FROM (SELECT id,kind,version,payload_json,updated_at FROM hr_evaluation_definitions WHERE id=$1 AND kind=$2 AND company_id=$3) d";
pub const SQL_DEFINITION_HISTORY: &str = "SELECT to_jsonb(d) row_json FROM (SELECT id,kind,version,payload_json,created_at updated_at FROM hr_evaluation_definition_history WHERE id=$1 AND kind=$2 AND company_id=$3 AND version=$4) d";
pub const SQL_ASSESSMENT_ROW: &str = "SELECT to_jsonb(a) row_json FROM (SELECT * FROM hr_evaluation_assessments WHERE id=$1 AND company_id=$2) a";
pub const SQL_DEFINITIONS: &str = "SELECT to_jsonb(d) row_json FROM (SELECT id,kind,version,payload_json,updated_at FROM hr_evaluation_definitions WHERE company_id=$1 ORDER BY kind,id) d";
pub const SQL_ASSESSMENTS: &str = "SELECT to_jsonb(a) row_json FROM (SELECT * FROM hr_evaluation_assessments WHERE company_id=$1 AND cycle_id=$2 AND period_start<=$3 ORDER BY period_start,id) a";
pub const SQL_WORKSPACE_WAGES: &str = "SELECT to_jsonb(c) row_json FROM (SELECT * FROM hr_compensation_revisions WHERE engagement_id=$1 AND status='approved' AND effective_from<=$2 AND (effective_to IS NULL OR effective_to>=$3) ORDER BY effective_from DESC) c";
pub const SQL_PAY_BASIS_ROW: &str = "SELECT to_jsonb(b) row_json FROM (SELECT version,payload_json FROM hr_evaluation_pay_basis WHERE engagement_id=$1 AND company_id=$2 AND effective_from<=$3 ORDER BY effective_from DESC LIMIT 1) b";
pub const SQL_POSITIONS: &str = "SELECT to_jsonb(p) row_json FROM (SELECT id,title,level_id FROM organization_positions WHERE company_id=$1 AND active=1 ORDER BY title) p";
pub const SQL_LEVELS: &str = "SELECT to_jsonb(s) row_json FROM (SELECT id,name FROM staff_levels WHERE company_id=$1 AND active=1 ORDER BY rank) s";
pub const SQL_MARKET_LEVELS: &str = "SELECT to_jsonb(s) row_json FROM (SELECT id FROM staff_levels WHERE company_id=$1 AND active=1) s";
pub const SQL_POSITION_BY_LEVEL: &str = "SELECT id FROM organization_positions WHERE id=$1 AND company_id=$2 AND level_id=$3 AND active=1";
pub const SQL_LEVEL_ACTIVE: &str =
    "SELECT 1 AS one FROM staff_levels WHERE id=$1 AND company_id=$2 AND active=1";
pub const SQL_EVIDENCE_PROJECTION: &str = "SELECT to_jsonb(e) row_json FROM (SELECT id,observed_on FROM hr_evaluation_evidence WHERE assessment_id=$1 AND company_id=$2) e";
pub const SQL_DETAIL_EVIDENCE: &str = "SELECT to_jsonb(e) row_json FROM (SELECT id,source_type,source_id,description,observed_on,created_by,created_at FROM hr_evaluation_evidence WHERE assessment_id=$1 AND company_id=$2 ORDER BY created_at,id) e";
pub const SQL_DETAIL_HISTORY: &str = "SELECT to_jsonb(h) row_json FROM (SELECT version,status,content_json,actor_id,reason,created_at,period_start,period_end,role_id,role_version FROM hr_evaluation_assessment_history WHERE id=$1 AND company_id=$2 ORDER BY version DESC) h";
pub const SQL_DETAIL_WAGES: &str = "SELECT to_jsonb(c) row_json FROM (SELECT * FROM hr_compensation_revisions WHERE engagement_id=$1 AND status IN ('approved','superseded') ORDER BY effective_from DESC) c";
pub const SQL_DETAIL_DRAFTS: &str = "SELECT to_jsonb(d) row_json FROM (SELECT d.id,d.compensation_id,d.version,d.status,d.reason,d.review_reason,d.created_by,d.approved_by,d.previous_json,d.proposed_json,c.effective_from,c.base_amount_minor,c.hourly_rate_minor,c.daily_rate_minor FROM hr_evaluation_compensation_drafts d JOIN hr_compensation_revisions c ON c.id=d.compensation_id WHERE d.assessment_id=$1 AND d.company_id=$2 ORDER BY d.created_at DESC) d";
pub const SQL_EVIDENCE_BY_ID: &str = "SELECT to_jsonb(e) row_json FROM (SELECT * FROM hr_evaluation_evidence WHERE id=$1 AND company_id=$2) e";
pub const SQL_ENGAGEMENT_PAY: &str = "SELECT to_jsonb(e) row_json FROM (SELECT pay_group_id,status FROM hr_engagements WHERE id=$1 AND company_id=$2) e";
pub const SQL_LAST_RUN: &str = "SELECT to_jsonb(r) row_json FROM (SELECT period_end FROM hr_payroll_runs WHERE company_id=$1 AND pay_group_id=$2 AND status IN ('approved','posted') ORDER BY period_end DESC LIMIT 1) r";
pub const SQL_DRAFT_WAGES: &str = "SELECT to_jsonb(c) row_json FROM (SELECT * FROM hr_compensation_revisions WHERE engagement_id=$1 AND status='approved' AND effective_from<=$2 AND (effective_to IS NULL OR effective_to>=$3)) c";
pub const SQL_COMP_DRAFT_JOIN: &str = "SELECT to_jsonb(d) row_json FROM (SELECT d.*,c.engagement_id,c.effective_from,c.version compensation_version FROM hr_evaluation_compensation_drafts d JOIN hr_compensation_revisions c ON c.id=d.compensation_id WHERE d.id=$1 AND d.company_id=$2) d";
pub const SQL_COMP_DRAFT_BY_ID: &str = "SELECT to_jsonb(d) row_json FROM (SELECT * FROM hr_evaluation_compensation_drafts WHERE id=$1 AND company_id=$2) d";
pub const SQL_AI_JOB: &str = "SELECT to_jsonb(j) row_json FROM (SELECT * FROM hr_evaluation_ai_jobs WHERE id=$1 AND company_id=$2 AND created_by=$3) j";
pub const SQL_ENGAGEMENT_TIMEZONE: &str = "SELECT g.timezone AS tz FROM hr_engagements e JOIN hr_pay_groups g ON g.id=e.pay_group_id AND g.company_id=e.company_id WHERE e.id=$1";
pub const SQL_TODAY: &str = "SELECT ((now() AT TIME ZONE COALESCE((SELECT g.timezone FROM hr_engagements e JOIN hr_pay_groups g ON g.id=e.pay_group_id AND g.company_id=e.company_id WHERE e.id=$1),'Asia/Bangkok'))::date)::text AS today_text";
pub const SQL_ROLE_PERIOD_HISTORY: &str = r#"SELECT to_jsonb(h) row_json FROM (SELECT h.before_json,h.after_json,h.created_at,
  to_char((to_timestamp(COALESCE((h.after_json::jsonb->>'effectiveAt')::double precision,h.created_at::double precision)/1000.0) AT TIME ZONE COALESCE((SELECT g.timezone FROM hr_engagements e JOIN hr_pay_groups g ON g.id=e.pay_group_id AND g.company_id=e.company_id WHERE e.id=$2),'Asia/Bangkok'))::date,'YYYY-MM-DD') AS effective_date
  FROM staff_organization_history h WHERE h.company_id=$1 AND h.engagement_id=$2 ORDER BY h.created_at,h.id) h"#;
pub const SQL_EVALUATION_FILES: &str = "SELECT to_jsonb(f) row_json FROM (SELECT l.id,a.original_name filename FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id JOIN attachments a ON a.id=l.attachment_id WHERE s.company_id=$1 AND s.target_type='hr_evaluation_assessment' AND s.target_id=$2 AND l.state='bound' AND a.source_state='available') f";
pub const SQL_EVALUATION_LINK: &str = "SELECT to_jsonb(f) row_json FROM (SELECT l.id FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id JOIN attachments f ON f.id=l.attachment_id WHERE l.id=$1 AND s.target_type='hr_evaluation_assessment' AND s.target_id=$2 AND s.company_id=$3 AND l.state='bound' AND f.source_state='available') f";
pub const SQL_SAME_PERSON: &str = "SELECT COALESCE(iam_same_person($1,$2,$3),false) AS same";
/// Workflow approve effect: retained `wf_native_people_evaluation_facts_18`
/// (`workflow_wave3.rs`), renumbered `?` -> `$n`. Binds in TS order:
/// evidence id (fresh `ids.newId()`), command key, draft id, operation,
/// actor user, assignment, reviewed version, input digest, now.
pub const SQL_WORKFLOW_APPROVE_EFFECT: &str = "INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)";
/// Files `attachmentLinkStatus` link projection (`RD_FILES_LINK_PROJECTION`
/// in `files_wave1b.rs`), wrapped in `to_jsonb` like the other reads.
pub const SQL_ATTACHMENT_LINK_STATUS: &str = "SELECT to_jsonb(f) row_json FROM (SELECT l.state,l.created_by,s.target_type,s.target_id,a.source_state,a.id attachment_id FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id WHERE l.id=$1 AND s.company_id=$2 AND (l.attachment_id IS NULL OR a.id IS NOT NULL)) f";
/// Files status access event (`SR_013` in `files_wave1b.rs`): binds are
/// event id (`attachment-access-{uuid}`), company, attachment, link,
/// actor, now, attachment again (row written only when non-null).
pub const SQL_ATTACHMENT_ACCESS_EVENT: &str = "INSERT INTO attachment_access_events(id,company_id,attachment_id,link_id,actor_id,variant,outcome,created_at) SELECT $1,$2,$3,$4,$5,'status','allowed',$6 WHERE $7::text IS NOT NULL";
/// Agent `aiSnapshotGuard` kinds (`ag_guard_ai_snapshot_*` in
/// `native_read_sql.rs`), renumbered and embedded in the workflow
/// command-assertion shape (`wf_native_command_assertions_3`): $1 is
/// the command key, $2 the step label `ai-provider-revision`.
pub const SQL_AI_GUARD_SETTINGS: &str = "INSERT INTO command_assertions(command_id,step,ok) VALUES($1,$2,CASE WHEN (COALESCE((SELECT version FROM ai_company_settings WHERE company_id=$3),0)=$4) THEN 1 ELSE 0 END)";
pub const SQL_AI_GUARD_DEPLOYMENT: &str = "INSERT INTO command_assertions(command_id,step,ok) VALUES($1,$2,CASE WHEN (COALESCE((SELECT version FROM ai_company_settings WHERE company_id=$3),0)=$4 AND COALESCE((SELECT mode FROM ai_company_settings WHERE company_id=$5),'deployment')='deployment') THEN 1 ELSE 0 END)";
pub const SQL_AI_GUARD_BYOK: &str = "INSERT INTO command_assertions(command_id,step,ok) VALUES($1,$2,CASE WHEN (COALESCE((SELECT version FROM ai_company_settings WHERE company_id=$3),0)=$4 AND EXISTS(SELECT 1 FROM ai_connections c JOIN ai_connection_revisions r ON r.connection_id=c.id AND r.revision=c.active_revision WHERE c.id=$5 AND c.company_id=$6 AND c.active_revision=$7 AND c.disabled=0 AND c.deleted_at IS NULL AND r.text_verified=1 AND ($8='text' OR r.image_verified=1))) THEN 1 ELSE 0 END)";

// ------------------------------------------------------------ execution

fn bind_one<'q>(
    query: Query<'q, Postgres, PgArguments>,
    value: &Value,
) -> Query<'q, Postgres, PgArguments> {
    match value {
        Value::Null => query.bind(Option::<String>::None),
        Value::Bool(flag) => query.bind(*flag),
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                query.bind(integer)
            } else if let Some(float) = number.as_f64() {
                query.bind(float)
            } else {
                query.bind(0.0)
            }
        }
        Value::String(text) => query.bind(text.clone()),
        other => query.bind(other.to_string()),
    }
}

fn dyn_query(sql: &'static str, binds: &[Value]) -> Query<'static, Postgres, PgArguments> {
    let mut query = sqlx::query(sql);
    for bind in binds {
        query = bind_one(query, bind);
    }
    query
}

fn rows_json(rows: Vec<sqlx::postgres::PgRow>) -> Result<Vec<Value>, BusinessError> {
    rows.iter()
        .map(|row| {
            row.try_get::<Option<Value>, _>("row_json")
                .map_err(|_| unavailable())
                .map(|value| value.unwrap_or(Value::Null))
        })
        .collect()
}

fn first_json(row: Option<sqlx::postgres::PgRow>) -> Result<Option<Value>, BusinessError> {
    match row {
        Some(row) => row
            .try_get::<Option<Value>, _>("row_json")
            .map_err(|_| unavailable()),
        None => Ok(None),
    }
}

fn map_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn retry_err(error: PersistenceError) -> PgTransactionError<BusinessError> {
    if error.retryable() {
        PgTransactionError::Persistence(error)
    } else {
        PgTransactionError::Business(unavailable())
    }
}

fn fetch_rows(
    pool: DatabasePool,
    sql: &'static str,
    binds: Vec<Value>,
) -> Fut<'static, Vec<Value>> {
    let unit = PgUnitOfWork::new(pool);
    Box::pin(async move {
        unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let binds = binds.clone();
            Box::pin(async move {
                let rows = dyn_query(sql, &binds)
                    .fetch_all(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?;
                rows_json(rows).map_err(PgTransactionError::Business)
            })
        })
        .await
        .map_err(map_err)
    })
}

fn fetch_one(
    pool: DatabasePool,
    sql: &'static str,
    binds: Vec<Value>,
) -> Fut<'static, Option<Value>> {
    let unit = PgUnitOfWork::new(pool);
    Box::pin(async move {
        unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let binds = binds.clone();
            Box::pin(async move {
                let row = dyn_query(sql, &binds)
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?;
                first_json(row).map_err(PgTransactionError::Business)
            })
        })
        .await
        .map_err(map_err)
    })
}

fn fetch_flag(pool: DatabasePool, sql: &'static str, binds: Vec<Value>) -> Fut<'static, bool> {
    let unit = PgUnitOfWork::new(pool);
    Box::pin(async move {
        unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let binds = binds.clone();
            Box::pin(async move {
                let row = dyn_query(sql, &binds)
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?;
                Ok::<bool, PgTransactionError<BusinessError>>(row.is_some())
            })
        })
        .await
        .map_err(map_err)
    })
}

// ------------------------------------------------------------- repository

pub struct PgEvaluationRepository {
    pool: DatabasePool,
}

impl PgEvaluationRepository {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl EvaluationRepository for PgEvaluationRepository {
    fn employees<'a>(
        &'a self,
        company_id: &'a str,
        user_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        role: &'a str,
    ) -> Fut<'a, Vec<Value>> {
        let binds = vec![
            json!(company_id),
            json!(user_id),
            json!(company_id),
            json!(company_id),
            branch_id.map(|v| json!(v)).unwrap_or(Value::Null),
            branch_id.map(|v| json!(v)).unwrap_or(Value::Null),
            department_id.map(|v| json!(v)).unwrap_or(Value::Null),
            department_id.map(|v| json!(v)).unwrap_or(Value::Null),
            json!(role),
        ];
        fetch_rows(self.pool.clone(), SQL_EMPLOYEES_ROWS, binds)
    }

    fn definition<'a>(
        &'a self,
        id: &'a str,
        kind: &'a str,
        company_id: &'a str,
        version: Option<i64>,
    ) -> Fut<'a, Option<Value>> {
        match version {
            Some(version) => fetch_one(
                self.pool.clone(),
                SQL_DEFINITION_HISTORY,
                vec![json!(id), json!(kind), json!(company_id), json!(version)],
            ),
            None => fetch_one(
                self.pool.clone(),
                SQL_DEFINITION_CURRENT,
                vec![json!(id), json!(kind), json!(company_id)],
            ),
        }
    }

    fn assessment<'a>(
        &'a self,
        assessment_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, Option<Value>> {
        fetch_one(
            self.pool.clone(),
            SQL_ASSESSMENT_ROW,
            vec![json!(assessment_id), json!(company_id)],
        )
    }

    fn timezone<'a>(&'a self, engagement_id: &'a str) -> Fut<'a, Option<String>> {
        let pool = self.pool.clone();
        let engagement = engagement_id.to_owned();
        Box::pin(async move {
            let unit = PgUnitOfWork::new(pool);
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let engagement = engagement.clone();
                Box::pin(async move {
                    let row = sqlx::query(SQL_ENGAGEMENT_TIMEZONE)
                        .bind(engagement.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    match row {
                        Some(row) => row
                            .try_get::<Option<String>, _>("tz")
                            .map_err(|_| unavailable())
                            .map_err(PgTransactionError::Business),
                        None => Ok(None),
                    }
                })
            })
            .await
            .map_err(map_err)
        })
    }

    fn today<'a>(&'a self, engagement_id: &'a str) -> Fut<'a, String> {
        let pool = self.pool.clone();
        let engagement = engagement_id.to_owned();
        Box::pin(async move {
            let unit = PgUnitOfWork::new(pool);
            let day = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let engagement = engagement.clone();
                    Box::pin(async move {
                        let row = sqlx::query(SQL_TODAY)
                            .bind(engagement.as_str())
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        match row {
                            Some(row) => row
                                .try_get::<String, _>("today_text")
                                .map_err(|_| unavailable())
                                .map_err(PgTransactionError::Business),
                            None => Err(PgTransactionError::Business(unavailable())),
                        }
                    })
                })
                .await
                .map_err(map_err)?;
            Ok(day)
        })
    }

    fn definitions<'a>(&'a self, company_id: &'a str) -> Fut<'a, Vec<Value>> {
        fetch_rows(self.pool.clone(), SQL_DEFINITIONS, vec![json!(company_id)])
    }

    fn assessments<'a>(
        &'a self,
        company_id: &'a str,
        cycle_id: &'a str,
        date: &'a str,
    ) -> Fut<'a, Vec<Value>> {
        fetch_rows(
            self.pool.clone(),
            SQL_ASSESSMENTS,
            vec![json!(company_id), json!(cycle_id), json!(date)],
        )
    }

    fn workspace_wages<'a>(
        &'a self,
        engagement_id: &'a str,
        date: &'a str,
        date2: &'a str,
    ) -> Fut<'a, Vec<Value>> {
        fetch_rows(
            self.pool.clone(),
            SQL_WORKSPACE_WAGES,
            vec![json!(engagement_id), json!(date), json!(date2)],
        )
    }

    fn pay_basis<'a>(
        &'a self,
        engagement_id: &'a str,
        company_id: &'a str,
        date: &'a str,
    ) -> Fut<'a, Option<Value>> {
        fetch_one(
            self.pool.clone(),
            SQL_PAY_BASIS_ROW,
            vec![json!(engagement_id), json!(company_id), json!(date)],
        )
    }

    fn positions<'a>(&'a self, company_id: &'a str) -> Fut<'a, Vec<Value>> {
        fetch_rows(self.pool.clone(), SQL_POSITIONS, vec![json!(company_id)])
    }

    fn levels<'a>(&'a self, company_id: &'a str) -> Fut<'a, Vec<Value>> {
        fetch_rows(self.pool.clone(), SQL_LEVELS, vec![json!(company_id)])
    }

    fn market_levels<'a>(&'a self, company_id: &'a str) -> Fut<'a, Vec<Value>> {
        fetch_rows(
            self.pool.clone(),
            SQL_MARKET_LEVELS,
            vec![json!(company_id)],
        )
    }

    fn position_by_level<'a>(
        &'a self,
        position_id: &'a str,
        company_id: &'a str,
        level_id: &'a str,
    ) -> Fut<'a, bool> {
        fetch_flag(
            self.pool.clone(),
            SQL_POSITION_BY_LEVEL,
            vec![json!(position_id), json!(company_id), json!(level_id)],
        )
    }

    fn level_active<'a>(&'a self, level_id: &'a str, company_id: &'a str) -> Fut<'a, bool> {
        fetch_flag(
            self.pool.clone(),
            SQL_LEVEL_ACTIVE,
            vec![json!(level_id), json!(company_id)],
        )
    }

    fn evidence_projection<'a>(
        &'a self,
        assessment_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, Vec<Value>> {
        fetch_rows(
            self.pool.clone(),
            SQL_EVIDENCE_PROJECTION,
            vec![json!(assessment_id), json!(company_id)],
        )
    }

    fn detail_evidence<'a>(
        &'a self,
        assessment_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, Vec<Value>> {
        fetch_rows(
            self.pool.clone(),
            SQL_DETAIL_EVIDENCE,
            vec![json!(assessment_id), json!(company_id)],
        )
    }

    fn detail_history<'a>(
        &'a self,
        assessment_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, Vec<Value>> {
        fetch_rows(
            self.pool.clone(),
            SQL_DETAIL_HISTORY,
            vec![json!(assessment_id), json!(company_id)],
        )
    }

    fn detail_wages<'a>(&'a self, engagement_id: &'a str) -> Fut<'a, Vec<Value>> {
        fetch_rows(
            self.pool.clone(),
            SQL_DETAIL_WAGES,
            vec![json!(engagement_id)],
        )
    }

    fn detail_drafts<'a>(
        &'a self,
        assessment_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, Vec<Value>> {
        fetch_rows(
            self.pool.clone(),
            SQL_DETAIL_DRAFTS,
            vec![json!(assessment_id), json!(company_id)],
        )
    }

    fn evidence_by_id<'a>(
        &'a self,
        evidence_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, Option<Value>> {
        fetch_one(
            self.pool.clone(),
            SQL_EVIDENCE_BY_ID,
            vec![json!(evidence_id), json!(company_id)],
        )
    }

    fn engagement_pay<'a>(
        &'a self,
        engagement_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, Option<Value>> {
        fetch_one(
            self.pool.clone(),
            SQL_ENGAGEMENT_PAY,
            vec![json!(engagement_id), json!(company_id)],
        )
    }

    fn last_run<'a>(
        &'a self,
        company_id: &'a str,
        pay_group_id: &'a str,
    ) -> Fut<'a, Option<Value>> {
        fetch_one(
            self.pool.clone(),
            SQL_LAST_RUN,
            vec![json!(company_id), json!(pay_group_id)],
        )
    }

    fn draft_wages<'a>(
        &'a self,
        engagement_id: &'a str,
        effective_from: &'a str,
        effective_from2: &'a str,
    ) -> Fut<'a, Vec<Value>> {
        fetch_rows(
            self.pool.clone(),
            SQL_DRAFT_WAGES,
            vec![
                json!(engagement_id),
                json!(effective_from),
                json!(effective_from2),
            ],
        )
    }

    fn comp_draft_join<'a>(
        &'a self,
        draft_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, Option<Value>> {
        fetch_one(
            self.pool.clone(),
            SQL_COMP_DRAFT_JOIN,
            vec![json!(draft_id), json!(company_id)],
        )
    }

    fn comp_draft_by_id<'a>(
        &'a self,
        draft_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, Option<Value>> {
        fetch_one(
            self.pool.clone(),
            SQL_COMP_DRAFT_BY_ID,
            vec![json!(draft_id), json!(company_id)],
        )
    }

    fn ai_job<'a>(
        &'a self,
        id: &'a str,
        company_id: &'a str,
        user_id: &'a str,
    ) -> Fut<'a, Option<Value>> {
        fetch_one(
            self.pool.clone(),
            SQL_AI_JOB,
            vec![json!(id), json!(company_id), json!(user_id)],
        )
    }
}

// ------------------------------------------------- writes, guards, locks

fn lock_sql(kind: LockKind) -> &'static str {
    match kind {
        LockKind::Advisory => "SELECT pg_advisory_xact_lock(hashtextextended($1,0))",
        LockKind::Engagement => "SELECT id FROM hr_engagements WHERE id=$1 FOR UPDATE",
        LockKind::Definition => "SELECT id FROM hr_evaluation_definitions WHERE id=$1 FOR SHARE",
        LockKind::Assessment => "SELECT id FROM hr_evaluation_assessments WHERE id=$1 FOR UPDATE",
        LockKind::CompensationEngagement => {
            "SELECT id FROM hr_compensation_revisions WHERE engagement_id=$1 FOR UPDATE"
        }
        LockKind::CompensationDraft => {
            "SELECT id FROM hr_evaluation_compensation_drafts WHERE id=$1 FOR UPDATE"
        }
    }
}

fn guard_sql(kind: GuardKind) -> &'static str {
    match kind {
        GuardKind::UniqueCycle => "SELECT (NOT EXISTS(SELECT 1 FROM hr_evaluation_definitions WHERE company_id=$1 AND kind='cycle' AND id<>$2 AND (payload_json::jsonb->>'year')::integer=$3)) AS ok",
        GuardKind::PeriodOverlap => "SELECT (NOT EXISTS(SELECT 1 FROM hr_evaluation_assessments WHERE engagement_id=$1 AND cycle_id=$2 AND period_start<=$3 AND period_end>=$4)) AS ok",
        GuardKind::PeriodOverlapUpdate => "SELECT (NOT EXISTS(SELECT 1 FROM hr_evaluation_assessments WHERE engagement_id=$1 AND cycle_id=$2 AND id<>$3 AND period_start<=$4 AND period_end>=$5)) AS ok",
        GuardKind::BasisVersion => "SELECT (COALESCE((SELECT max(version) FROM hr_evaluation_pay_basis WHERE engagement_id=$1),0)=$2) AS ok",
        GuardKind::BasisEffective => "SELECT ((SELECT version FROM hr_evaluation_pay_basis WHERE engagement_id=$1 AND effective_from<=$2 ORDER BY effective_from DESC LIMIT 1)=$3) AS ok",
        GuardKind::PolicyConfirmed => "SELECT (EXISTS(SELECT 1 FROM hr_evaluation_definitions WHERE id=$1 AND company_id=$2 AND version=$3 AND payload_json::jsonb->>'confirmed'='true')) AS ok",
        GuardKind::PreviousWage => "SELECT (EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE id=$1 AND version=$2 AND status='approved' AND effective_from<$3 AND (effective_to IS NULL OR effective_to>=$4))) AS ok",
        GuardKind::ProposedSnapshot => "SELECT (EXISTS(SELECT 1 FROM hr_compensation_revisions c JOIN hr_evaluation_compensation_drafts d ON d.compensation_id=c.id WHERE d.id=$1 AND c.base_amount_minor=(d.proposed_json::jsonb->>'base_amount_minor')::bigint AND c.hourly_rate_minor=(d.proposed_json::jsonb->>'hourly_rate_minor')::bigint AND c.daily_rate_minor=(d.proposed_json::jsonb->>'daily_rate_minor')::bigint AND c.standard_daily_hours=(d.proposed_json::jsonb->>'standard_daily_hours')::numeric AND c.expected_hours=(d.proposed_json::jsonb->>'expected_hours')::numeric AND c.effective_to IS NOT DISTINCT FROM (d.proposed_json::jsonb->>'effective_to') AND c.components_json=d.proposed_json::jsonb->>'components_json' AND c.currency=d.proposed_json::jsonb->>'currency' AND c.pay_frequency=d.proposed_json::jsonb->>'pay_frequency' AND c.effective_from=d.proposed_json::jsonb->>'effective_from')) AS ok",
        GuardKind::NoPublishedPayroll => "SELECT (NOT EXISTS(SELECT 1 FROM hr_payroll_items i JOIN hr_payroll_runs r ON r.id=i.run_id WHERE i.engagement_id=$1 AND r.period_end>=$2 AND r.status IN ('approved','posted'))) AS ok",
        GuardKind::NoOtherWage => "SELECT (NOT EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE engagement_id=$1 AND id NOT IN ($2,$3) AND status='approved' AND (effective_to IS NULL OR effective_to>=$4))) AS ok",
        GuardKind::EngagementVersion => "SELECT (EXISTS(SELECT 1 FROM hr_engagements WHERE id=$1 AND version=$2)) AS ok",
        GuardKind::EngagementCompanyVersion => "SELECT (EXISTS(SELECT 1 FROM hr_engagements WHERE id=$1 AND company_id=$2 AND version=$3)) AS ok",
        GuardKind::ActiveEngagement => "SELECT (EXISTS(SELECT 1 FROM hr_engagements WHERE id=$1 AND version=$2 AND status='active')) AS ok",
        GuardKind::DefOpen => "SELECT (EXISTS(SELECT 1 FROM hr_evaluation_definitions WHERE id=$1 AND version=$2 AND payload_json::jsonb->>'status'='open')) AS ok",
        GuardKind::AssessmentVersionStatus => "SELECT (EXISTS(SELECT 1 FROM hr_evaluation_assessments WHERE id=$1 AND version=$2 AND status=$3)) AS ok",
        GuardKind::DefKindVersion => "SELECT (EXISTS(SELECT 1 FROM hr_evaluation_definitions WHERE id=$1 AND company_id=$2 AND kind=$3 AND version=$4)) AS ok",
        GuardKind::DraftNotDraft => "SELECT (NOT EXISTS(SELECT 1 FROM hr_evaluation_compensation_drafts WHERE assessment_id=$1 AND status='draft')) AS ok",
        GuardKind::AssessmentConfirmed => "SELECT (EXISTS(SELECT 1 FROM hr_evaluation_assessments WHERE id=$1 AND version=$2 AND status='confirmed')) AS ok",
        GuardKind::CompensationApproved => "SELECT (EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE id=$1 AND version=$2 AND status='approved')) AS ok",
        GuardKind::DraftVersion => "SELECT (EXISTS(SELECT 1 FROM hr_evaluation_compensation_drafts WHERE id=$1 AND version=$2 AND status='draft')) AS ok",
        GuardKind::CompensationDraft => "SELECT (EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE id=$1 AND version=$2 AND status='draft')) AS ok",
        GuardKind::CompensationUnapproved => "SELECT (EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE id=$1 AND status='draft')) AS ok",
    }
}

fn statement_sql(kind: StatementKind) -> &'static str {
    match kind {
        StatementKind::UpdateDefinition => "UPDATE hr_evaluation_definitions SET payload_json=$1,version=version+1,updated_by=$2,reason=$3,updated_at=$4 WHERE id=$5",
        StatementKind::InsertDefinition => "INSERT INTO hr_evaluation_definitions(id,company_id,kind,payload_json,created_by,updated_by,reason,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        StatementKind::InsertMarketBenchmark => "INSERT INTO hr_evaluation_definitions(id,company_id,kind,payload_json,created_by,updated_by,reason,created_at,updated_at) VALUES($1,$2,'benchmark',$3,$4,$5,$6,$7,$8)",
        StatementKind::InsertAssessment => "INSERT INTO hr_evaluation_assessments(id,company_id,engagement_id,cycle_id,role_id,role_version,period_start,period_end,content_json,created_by,reason,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
        StatementKind::UpdateAssessmentContent => "UPDATE hr_evaluation_assessments SET period_start=$1,period_end=$2,content_json=$3,reviewed_by=$4,updated_by=$5,reason=$6,version=version+1,updated_at=$7 WHERE id=$8",
        StatementKind::UpdateAssessmentTransition => "UPDATE hr_evaluation_assessments SET status=$1,updated_by=$2,confirmed_by=$3,reviewed_by=CASE WHEN $4='draft' THEN NULL ELSE reviewed_by END,reason=$5,version=version+1,updated_at=$6 WHERE id=$7",
        StatementKind::InsertEvidence => "INSERT INTO hr_evaluation_evidence(id,company_id,assessment_id,source_type,source_id,description,observed_on,source_json,created_by,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
        StatementKind::TouchAssessmentEvidence => "UPDATE hr_evaluation_assessments SET version=version+1,reviewed_by=$1,updated_by=$2,reason='Evidence added',updated_at=$3 WHERE id=$4",
        StatementKind::InsertPayBasis => "INSERT INTO hr_evaluation_pay_basis(engagement_id,company_id,version,effective_from,payload_json,confirmed_by,created_at) VALUES($1,$2,$3,$4,$5,$6,$7)",
        StatementKind::InsertCompensationRevision => "INSERT INTO hr_compensation_revisions(id,engagement_id,effective_from,effective_to,pay_frequency,base_amount_minor,hourly_rate_minor,daily_rate_minor,standard_daily_hours,expected_hours,currency,components_json,status,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,'draft',$13,$14,$15)",
        StatementKind::InsertCompensationDraft => "INSERT INTO hr_evaluation_compensation_drafts(id,company_id,assessment_id,assessment_version,compensation_id,previous_id,previous_version,engagement_version,policy_id,policy_version,basis_version,reason,created_by,created_at,updated_at,previous_json,proposed_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17)",
        StatementKind::ClosePreviousWage => "UPDATE hr_compensation_revisions SET effective_to=$1,version=version+1,updated_at=$2 WHERE id=$3",
        StatementKind::ApproveWage => "UPDATE hr_compensation_revisions SET status='approved',approved_by=$1,version=version+1,updated_at=$2 WHERE id=$3",
        StatementKind::ApproveDraft => "UPDATE hr_evaluation_compensation_drafts SET status='approved',approved_by=$1,review_reason=$2,version=version+1,updated_at=$3 WHERE id=$4",
        StatementKind::SupersedeWage => "UPDATE hr_compensation_revisions SET status='superseded',version=version+1,updated_at=$1 WHERE id=$2",
        StatementKind::CancelDraft => "UPDATE hr_evaluation_compensation_drafts SET status='cancelled',review_reason=$1,version=version+1,updated_at=$2 WHERE id=$3",
        StatementKind::InsertAiJob => "INSERT INTO hr_evaluation_ai_jobs(id,company_id,actor_json,query_json,source_hash,provider_json,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    }
}

fn guard_error(code: &'static str) -> BusinessError {
    let message = match code {
        "CYCLE_NOT_OPEN" => "Confirm the Company's policy and open the annual cycle first.",
        "ASSESSMENT_LOCKED" => {
            "Reopen the assessment before changing scores; closed cycles retain their results."
        }
        "INVALID_EVALUATION_TRANSITION" => {
            "The assessment cannot take this step in the current annual cycle."
        }
        "CONFIRMED_ASSESSMENT_REQUIRED" => "Use the current independently confirmed assessment.",
        _ => "The record changed. Reload before saving.",
    };
    err(FailureKind::Conflict, code, message)
}

const SQL_RECEIPT_SELECT: &str =
    "SELECT operation,record_id,actor_id,request_hash,authority_json,result_json FROM command_receipts WHERE command_id=$1";
const SQL_RECEIPT_SELECT_FOR_UPDATE: &str =
    "SELECT operation,record_id,actor_id,request_hash,authority_json,result_json FROM command_receipts WHERE command_id=$1 FOR UPDATE";

#[derive(Clone, Copy)]
struct StoredReceipt<'a> {
    operation: Option<&'a str>,
    record_id: Option<&'a str>,
    actor_id: Option<&'a str>,
    authority: Option<&'a str>,
    hash: Option<&'a str>,
    result: Option<&'a str>,
}

fn receipt_prior(
    stored: StoredReceipt<'_>,
    operation: &str,
    record_id: &str,
    hash: &str,
    actor: Option<(&str, &str)>,
) -> Result<Value, BusinessError> {
    let conflict = || {
        err(
            FailureKind::Conflict,
            "IDEMPOTENCY_KEY_REUSED",
            "Use a new Idempotency-Key for a different request.",
        )
    };
    let authority: Value = stored
        .authority
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or(Value::Null);
    let persisted_actor = authority["userId"].as_str();
    let persisted_company = authority["companyId"].as_str();
    let bound = stored.operation == Some(operation)
        && stored.record_id == Some(record_id)
        && stored.hash == Some(hash)
        && stored.actor_id.is_some()
        && stored.actor_id == persisted_actor
        && persisted_company.is_some_and(|company| !company.is_empty());
    let actor_bound = actor
        .is_none_or(|(user_id, company_id)| {
            stored.actor_id == Some(user_id) && persisted_company == Some(company_id)
        });
    if !bound || !actor_bound {
        return Err(conflict());
    }
    serde_json::from_str(stored.result.unwrap_or("null")).map_err(|_| unavailable())
}

const SQL_RECEIPT_INSERT: &str = "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING";

pub struct PgEvaluationCommandPort {
    pool: DatabasePool,
}

impl PgEvaluationCommandPort {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl EvaluationCommandPort for PgEvaluationCommandPort {
    fn replay<'a>(
        &'a self,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        request_hash: &'a str,
    ) -> Fut<'a, Option<Value>> {
        let pool = self.pool.clone();
        let (key, operation, record_id, hash) = (
            key.to_owned(),
            operation.to_owned(),
            record_id.to_owned(),
            request_hash.to_owned(),
        );
        Box::pin(async move {
            let unit = PgUnitOfWork::new(pool);
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (key, operation, record_id, hash) = (
                    key.clone(),
                    operation.clone(),
                    record_id.clone(),
                    hash.clone(),
                );
                Box::pin(async move {
                    let row = dyn_query(SQL_RECEIPT_SELECT, &[json!(key)])
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    match row {
                        None => Ok(None),
                        Some(row) => {
                            let operation_text: Option<String> = row
                                .try_get::<Option<String>, _>("operation")
                                .map_err(|_| unavailable())?;
                            let record_text: Option<String> = row
                                .try_get::<Option<String>, _>("record_id")
                                .map_err(|_| unavailable())?;
                            let actor_text: Option<String> = row
                                .try_get::<Option<String>, _>("actor_id")
                                .map_err(|_| unavailable())?;
                            let authority_text: Option<String> = row
                                .try_get::<Option<String>, _>("authority_json")
                                .map_err(|_| unavailable())?;
                            let hash_text: Option<String> = row
                                .try_get::<Option<String>, _>("request_hash")
                                .map_err(|_| unavailable())?;
                            let result_text: Option<String> = row
                                .try_get::<Option<String>, _>("result_json")
                                .map_err(|_| unavailable())?;
                            receipt_prior(
                                StoredReceipt {
                                    operation: operation_text.as_deref(),
                                    record_id: record_text.as_deref(),
                                    actor_id: actor_text.as_deref(),
                                    authority: authority_text.as_deref(),
                                    hash: hash_text.as_deref(),
                                    result: result_text.as_deref(),
                                },
                                &operation,
                                &record_id,
                                &hash,
                                None,
                            )
                            .map(Some)
                            .map_err(PgTransactionError::Business)
                        }
                    }
                })
            })
            .await
            .map_err(map_err)
        })
    }

    fn commit<'a>(&'a self, request: CommitRequest<'a>) -> Fut<'a, Value> {
        let CommitRequest {
            actor,
            key,
            operation,
            record_id,
            version: _,
            result,
            request_hash,
            effects,
        } = request;
        let pool = self.pool.clone();
        let (key, operation, record_id, hash) = (
            key.to_owned(),
            operation.to_owned(),
            record_id.to_owned(),
            request_hash.to_owned(),
        );
        let authority = json!({
            "userId": actor.user_id,
            "assignmentId": actor.assignment_id,
            "role": actor.role,
            "companyId": actor.company_id,
            "branchId": actor.branch_id,
            "departmentId": actor.department_id,
            "permissions": actor.permissions,
        })
        .to_string();
        let actor_id = actor.user_id.clone();
        let actor_company = actor.company_id.clone();
        Box::pin(async move {
            if !valid_command_key(&key) {
                return Err(invalid(
                    "COMMAND_KEY_REQUIRED",
                    "Use a valid Idempotency-Key for this action.",
                ));
            }
            let unit = PgUnitOfWork::new(pool);
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (key, operation, record_id, hash, authority, actor_id, actor_company) = (
                    key.clone(),
                    operation.clone(),
                    record_id.clone(),
                    hash.clone(),
                    authority.clone(),
                    actor_id.clone(),
                    actor_company.clone(),
                );
                let result = result.clone();
                let effects = effects.clone();
                Box::pin(async move {
                    let prior = dyn_query(SQL_RECEIPT_SELECT_FOR_UPDATE, &[json!(key)])
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|error| retry_err(error.into()))?;
                    if let Some(row) = prior {
                        let operation_text: Option<String> = row
                            .try_get::<Option<String>, _>("operation")
                            .map_err(|_| unavailable())?;
                        let record_text: Option<String> = row
                            .try_get::<Option<String>, _>("record_id")
                            .map_err(|_| unavailable())?;
                        let actor_text: Option<String> = row
                            .try_get::<Option<String>, _>("actor_id")
                            .map_err(|_| unavailable())?;
                        let authority_text: Option<String> = row
                            .try_get::<Option<String>, _>("authority_json")
                            .map_err(|_| unavailable())?;
                        let hash_text: Option<String> = row
                            .try_get::<Option<String>, _>("request_hash")
                            .map_err(|_| unavailable())?;
                        let result_text: Option<String> = row
                            .try_get::<Option<String>, _>("result_json")
                            .map_err(|_| unavailable())?;
                        return receipt_prior(
                            StoredReceipt {
                                operation: operation_text.as_deref(),
                                record_id: record_text.as_deref(),
                                actor_id: actor_text.as_deref(),
                                authority: authority_text.as_deref(),
                                hash: hash_text.as_deref(),
                                result: result_text.as_deref(),
                            },
                            &operation,
                            &record_id,
                            &hash,
                            Some((&actor_id, &actor_company)),
                        )
                        .map_err(PgTransactionError::Business);
                    }
                    for effect in &effects {
                        match effect {
                            Effect::Lock { kind, binds } => {
                                dyn_query(lock_sql(*kind), binds)
                                    .fetch_all(&mut *connection)
                                    .await
                                    .map_err(|error| retry_err(error.into()))?;
                            }
                            Effect::Guard { kind, binds, code } => {
                                let row = dyn_query(guard_sql(*kind), binds)
                                    .fetch_optional(&mut *connection)
                                    .await
                                    .map_err(|error| retry_err(error.into()))?;
                                let ok = row
                                    .and_then(|row| {
                                        row.try_get::<Option<bool>, _>("ok").ok().flatten()
                                    })
                                    .unwrap_or(false);
                                if !ok {
                                    return Err(PgTransactionError::Business(guard_error(code)));
                                }
                            }
                            Effect::Statement { kind, binds } => {
                                dyn_query(statement_sql(*kind), binds)
                                    .execute(&mut *connection)
                                    .await
                                    .map_err(|error| retry_err(error.into()))?;
                            }
                            Effect::Raw { sql, binds } => {
                                dyn_query(sql, binds)
                                    .execute(&mut *connection)
                                    .await
                                    .map_err(|error| retry_err(error.into()))?;
                            }
                        }
                    }
                    let now = crate::application::native_r3_people_evaluation::now_ms();
                    let inserted = dyn_query(
                        SQL_RECEIPT_INSERT,
                        &[
                            json!(key),
                            json!(operation),
                            json!(actor_id),
                            json!(hash),
                            json!(record_id),
                            json!(result.to_string()),
                            json!(now),
                            json!(authority),
                        ],
                    )
                    .execute(&mut *connection)
                    .await
                    .map_err(|error| retry_err(error.into()))?;
                    if inserted.rows_affected() == 0 {
                        let row = dyn_query(SQL_RECEIPT_SELECT, &[json!(key)])
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|error| retry_err(error.into()))?;
                        if let Some(row) = row {
                            let operation_text: Option<String> = row
                                .try_get::<Option<String>, _>("operation")
                                .map_err(|_| unavailable())?;
                            let record_text: Option<String> = row
                                .try_get::<Option<String>, _>("record_id")
                                .map_err(|_| unavailable())?;
                            let actor_text: Option<String> = row
                                .try_get::<Option<String>, _>("actor_id")
                                .map_err(|_| unavailable())?;
                            let authority_text: Option<String> = row
                                .try_get::<Option<String>, _>("authority_json")
                                .map_err(|_| unavailable())?;
                            let hash_text: Option<String> = row
                                .try_get::<Option<String>, _>("request_hash")
                                .map_err(|_| unavailable())?;
                            let result_text: Option<String> = row
                                .try_get::<Option<String>, _>("result_json")
                                .map_err(|_| unavailable())?;
                            return receipt_prior(
                                StoredReceipt {
                                    operation: operation_text.as_deref(),
                                    record_id: record_text.as_deref(),
                                    actor_id: actor_text.as_deref(),
                                    authority: authority_text.as_deref(),
                                    hash: hash_text.as_deref(),
                                    result: result_text.as_deref(),
                                },
                                &operation,
                                &record_id,
                                &hash,
                                Some((&actor_id, &actor_company)),
                            )
                            .map_err(PgTransactionError::Business);
                        }
                        return Err(PgTransactionError::Persistence(
                            PersistenceError::serialization_failure("EVALUATION_RECEIPT_SER"),
                        ));
                    }
                    Ok(result)
                })
            })
            .await
            .map_err(map_err)
        })
    }
}

// -------------------------------------------------------- external ports

/// The workflow approve effect as a staged raw statement, mirroring the
/// TS `stageApproveEvaluationCompensationEffect6` bind order exactly.
struct Approve<'a> {
    evidence_id: &'a str,
    key: &'a str,
    draft_id: &'a str,
    operation: &'a str,
    user_id: &'a str,
    assignment_id: &'a str,
    expected_version: i64,
    input_json: &'a str,
    now: i64,
}

fn workflow_approve_effect(effect: Approve<'_>) -> Effect {
    let Approve {
        evidence_id,
        key,
        draft_id,
        operation,
        user_id,
        assignment_id,
        expected_version,
        input_json,
        now,
    } = effect;
    Effect::Raw {
        sql: SQL_WORKFLOW_APPROVE_EFFECT,
        binds: vec![
            json!(evidence_id),
            json!(key),
            json!(draft_id),
            json!(operation),
            json!(user_id),
            json!(assignment_id),
            json!(expected_version),
            json!(input_json),
            json!(now),
        ],
    }
}

/// Files `attachmentLinkStatus` rejection rules observable to the
/// evidence-add caller: project targets are native-owned elsewhere, and
/// another person's draft link reads as not found. The bound/available
/// check stays in `evidence_link`, as in TS.
fn attachment_link_error(row: &Value, user_id: &str) -> Option<BusinessError> {
    let target_type = row["target_type"].as_str().unwrap_or_default();
    if target_type == "project" {
        return Some(err(
            FailureKind::Unavailable,
            "NATIVE_PROJECT_FILES_REQUIRED",
            "Project files are served by the native project file service.",
        ));
    }
    if row["state"].as_str() == Some("draft")
        && row["created_by"].as_str() != Some(user_id)
        && target_type != "leave_request"
    {
        return Some(err(
            FailureKind::NotFound,
            "ATTACHMENT_LINK_NOT_FOUND",
            "File link not found.",
        ));
    }
    None
}

/// Agent `aiSnapshotGuard` kind selection from a provider snapshot:
/// BYOK connection when present, simulation settings snapshot next,
/// deployment settings otherwise (TS order). Missing snapshot fields
/// fail closed.
fn ai_snapshot_guard_effect(key: &str, snapshot: &Value) -> Result<Effect, BusinessError> {
    let company_id = snapshot["companyId"].as_str().ok_or_else(unavailable)?;
    let settings_version = snapshot["settingsVersion"]
        .as_i64()
        .ok_or_else(unavailable)?;
    let label = "ai-provider-revision";
    if let Some(connection_id) = snapshot["connectionId"].as_str() {
        let revision = snapshot["revision"].as_i64().ok_or_else(unavailable)?;
        let kind = snapshot["kind"].as_str().ok_or_else(unavailable)?;
        return Ok(Effect::Raw {
            sql: SQL_AI_GUARD_BYOK,
            binds: vec![
                json!(key),
                json!(label),
                json!(company_id),
                json!(settings_version),
                json!(connection_id),
                json!(company_id),
                json!(revision),
                json!(kind),
            ],
        });
    }
    if snapshot["deploymentDigest"]
        .as_str()
        .is_some_and(|digest| digest.starts_with("simulation:"))
    {
        return Ok(Effect::Raw {
            sql: SQL_AI_GUARD_SETTINGS,
            binds: vec![
                json!(key),
                json!(label),
                json!(company_id),
                json!(settings_version),
            ],
        });
    }
    Ok(Effect::Raw {
        sql: SQL_AI_GUARD_DEPLOYMENT,
        binds: vec![
            json!(key),
            json!(label),
            json!(company_id),
            json!(settings_version),
            json!(company_id),
        ],
    })
}

/// Cross-owner ports. Owner-local Pg implementations cover every port
/// with retained SQL in this crate's reach; evidence sources, finance
/// money quotes and the AI provider snapshot fail closed until
/// composition binds the owning services (REPORT names each binding).
pub struct PgEvaluationExternalPorts {
    pool: DatabasePool,
}

impl PgEvaluationExternalPorts {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl EvaluationExternalPorts for PgEvaluationExternalPorts {
    fn role_period_history<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
    ) -> Fut<'a, Vec<Value>> {
        fetch_rows(
            self.pool.clone(),
            SQL_ROLE_PERIOD_HISTORY,
            vec![json!(company_id), json!(engagement_id)],
        )
    }

    fn evidence_sources<'a>(
        &'a self,
        _actor: &'a EvaluationActor,
        _employee_user_id: Option<&'a str>,
        _source_id: Option<&'a str>,
    ) -> Fut<'a, Vec<Value>> {
        Box::pin(async move { Err(unavailable()) })
    }

    fn detail_files<'a>(
        &'a self,
        company_id: &'a str,
        assessment_id: &'a str,
    ) -> Fut<'a, Vec<Value>> {
        fetch_rows(
            self.pool.clone(),
            SQL_EVALUATION_FILES,
            vec![json!(company_id), json!(assessment_id)],
        )
    }

    fn evidence_link<'a>(
        &'a self,
        source_id: Option<&'a str>,
        assessment_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, Option<Value>> {
        match source_id {
            None => Box::pin(async move { Ok(None) }),
            Some(source_id) => fetch_one(
                self.pool.clone(),
                SQL_EVALUATION_LINK,
                vec![json!(source_id), json!(assessment_id), json!(company_id)],
            ),
        }
    }

    fn attachment_link_ok<'a>(
        &'a self,
        actor: &'a EvaluationActor,
        source_id: &'a str,
    ) -> Fut<'a, ()> {
        let pool = self.pool.clone();
        let (company_id, user_id, source_id) = (
            actor.company_id.clone(),
            actor.user_id.clone(),
            source_id.to_owned(),
        );
        Box::pin(async move {
            let unit = PgUnitOfWork::new(pool);
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (company_id, user_id, source_id) =
                    (company_id.clone(), user_id.clone(), source_id.clone());
                Box::pin(async move {
                    let row = dyn_query(
                        SQL_ATTACHMENT_LINK_STATUS,
                        &[json!(source_id.clone()), json!(company_id.clone())],
                    )
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?;
                    let row = first_json(row).map_err(PgTransactionError::Business)?;
                    let row = match row {
                        Some(row) => row,
                        None => {
                            return Err(PgTransactionError::Business(err(
                                FailureKind::NotFound,
                                "ATTACHMENT_LINK_NOT_FOUND",
                                "File link not found.",
                            )))
                        }
                    };
                    if let Some(error) = attachment_link_error(&row, &user_id) {
                        return Err(PgTransactionError::Business(error));
                    }
                    let attachment_id = row["attachment_id"].clone();
                    let event_id = format!("attachment-access-{}", uuid::Uuid::new_v4());
                    let now =
                        crate::application::native_r3_people_evaluation::now_ms();
                    dyn_query(
                        SQL_ATTACHMENT_ACCESS_EVENT,
                        &[
                            json!(event_id),
                            json!(company_id),
                            attachment_id.clone(),
                            json!(source_id),
                            json!(user_id),
                            json!(now),
                            attachment_id,
                        ],
                    )
                    .execute(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?;
                    Ok::<(), PgTransactionError<BusinessError>>(())
                })
            })
            .await
            .map_err(map_err)
        })
    }

    fn same_person<'a>(
        &'a self,
        user_id: &'a str,
        other_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, bool> {
        let pool = self.pool.clone();
        let (user, other, company) = (
            user_id.to_owned(),
            other_id.to_owned(),
            company_id.to_owned(),
        );
        Box::pin(async move {
            let unit = PgUnitOfWork::new(pool);
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (user, other, company) = (user.clone(), other.clone(), company.clone());
                Box::pin(async move {
                    let row = dyn_query(
                        SQL_SAME_PERSON,
                        &[json!(user), json!(other), json!(company)],
                    )
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?;
                    let same = row
                        .and_then(|row| row.try_get::<Option<bool>, _>("same").ok().flatten())
                        .unwrap_or(false);
                    Ok::<bool, PgTransactionError<BusinessError>>(same)
                })
            })
            .await
            .map_err(map_err)
        })
    }

    fn money_snapshot<'a>(
        &'a self,
        _company_id: &'a str,
        _source_id: &'a str,
        _amount_kind: &'a str,
        _transaction_date: &'a str,
        _currency: &'a str,
        _amount_units: &'a str,
    ) -> Fut<'a, Effect> {
        Box::pin(async move { Err(unavailable()) })
    }

    fn approve_workflow_effect<'a>(
        &'a self,
        request: ApproveWorkflowRequest<'a>,
    ) -> Fut<'a, Effect> {
        let ApproveWorkflowRequest {
            evidence_id,
            key,
            draft_id,
            operation,
            user_id,
            assignment_id,
            expected_version,
            input_json,
            now,
        } = request;
        let effect = workflow_approve_effect(Approve {
            evidence_id,
            key,
            draft_id,
            operation,
            user_id,
            assignment_id,
            expected_version,
            input_json,
            now,
        });
        Box::pin(async move { Ok(effect) })
    }

    fn ai_provider_snapshot<'a>(
        &'a self,
        _company_id: &'a str,
        _holding_slug: &'a str,
    ) -> Fut<'a, Value> {
        Box::pin(async move { Err(unavailable()) })
    }

    fn ai_snapshot_guard<'a>(&'a self, key: &'a str, snapshot: &'a Value) -> Fut<'a, Effect> {
        let effect = ai_snapshot_guard_effect(key, snapshot);
        Box::pin(async move { effect })
    }
}

// ------------------------------------------------------------------ HTTP

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-context-branch");
const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-context-department");
const CONTEXT_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

/// Everything the owner needs to serve evaluation. Composition injects the
/// service (Pg repository + command ledger + external ports) or builds it
/// from a pool plus external ports via `with_pg`.
pub struct EvaluationPorts {
    pub service: Arc<EvaluationService>,
}

impl EvaluationPorts {
    pub fn with_pg(pool: DatabasePool, external: Arc<dyn EvaluationExternalPorts>) -> Arc<Self> {
        Arc::new(Self {
            service: Arc::new(EvaluationService::new(
                Arc::new(PgEvaluationRepository::new(pool.clone())),
                Arc::new(PgEvaluationCommandPort::new(pool.clone())),
                external,
            )),
        })
    }

    pub fn with_service(service: Arc<EvaluationService>) -> Arc<Self> {
        Arc::new(Self { service })
    }
}

struct AppState {
    targets: BTreeMap<(String, String), (EvaluationTarget, Arc<EvaluationPorts>)>,
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn unique(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid("VALIDATION_FAILED", "Duplicate header."));
    }
    first
        .map(|value| {
            value
                .to_str()
                .map_err(|_| invalid("VALIDATION_FAILED", "Invalid header."))
        })
        .transpose()
}

fn required(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let value = unique(headers, name)?
        .filter(|v| valid_id(v))
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Missing context header."))?;
    Ok(value.to_owned())
}

fn optional_id(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    match unique(headers, name)? {
        None => Ok(None),
        Some(value) if valid_id(value) => Ok(Some(value.to_owned())),
        Some(_) => Err(invalid("VALIDATION_FAILED", "Invalid context header.")),
    }
}

fn actor(headers: &HeaderMap) -> Result<EvaluationActor, BusinessError> {
    let permissions = unique(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(EvaluationActor {
        company_id: required(headers, CONTEXT_COMPANY)?,
        user_id: required(headers, CONTEXT_USER)?,
        assignment_id: required(headers, CONTEXT_ASSIGNMENT)?,
        branch_id: optional_id(headers, CONTEXT_BRANCH)?,
        department_id: optional_id(headers, CONTEXT_DEPARTMENT)?,
        role: unique(headers, CONTEXT_ROLE)?
            .unwrap_or_default()
            .to_owned(),
        permissions,
    })
}

type Configured = BTreeMap<(String, String), (EvaluationTarget, Arc<EvaluationPorts>)>;

fn configure(
    entries: impl IntoIterator<Item = (EvaluationTarget, Arc<EvaluationPorts>)>,
) -> Result<Configured, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, ports) in entries {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    (target, ports),
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(configured)
}

fn finish(targets: BTreeMap<(String, String), (EvaluationTarget, Arc<EvaluationPorts>)>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/evaluation",
            get(workspace).post(command_root),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/evaluation/compare",
            get(workspace),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/evaluation/assessments/{id}",
            get(detail),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/evaluation/evidence/{id}",
            get(evidence),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/evaluation/ai/{id}",
            get(ai_status),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/evaluation/{*rest}",
            get(unknown_get).post(command),
        )
        .with_state(Arc::new(AppState { targets }))
}

/// Router for the lead to mount on the private native People Payroll axum
/// service. Each target carries its evaluation ports.
pub fn router(
    targets: Vec<(EvaluationTarget, Arc<EvaluationPorts>)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

/// Ports-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(EvaluationTarget, Arc<EvaluationPorts>)>,
) -> Result<Router, BusinessError> {
    router(targets)
}

fn ports_for<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a (EvaluationTarget, Arc<EvaluationPorts>), BusinessError> {
    let host = unique(headers, header::HOST)?
        .filter(|host| !host.is_empty() && host.len() <= 253)
        .ok_or_else(crate::domain::native_r3_people_evaluation::endpoint_not_found)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(crate::domain::native_r3_people_evaluation::endpoint_not_found)
}

fn ok(data: Value) -> Response {
    let mut response = (StatusCode::OK, Json(json!({"data": data}))).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn query_value(query: Option<&str>) -> Value {
    let mut map = serde_json::Map::new();
    if let Some(query) = query {
        for pair in query.split('&') {
            if let Some((key, value)) = pair.split_once('=') {
                map.insert(
                    key.to_owned(),
                    json!(value.replace('+', " ").replace("%20", " ")),
                );
            }
        }
    }
    Value::Object(map)
}

async fn workspace(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = query_value(request.uri().query());
    let result = async {
        let (_, ports) = ports_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        ports.service.workspace(&who, &query).await
    }
    .await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

async fn detail(
    State(state): State<Arc<AppState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let (_, ports) = ports_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        ports.service.detail(&who, &id).await
    }
    .await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

async fn evidence(
    State(state): State<Arc<AppState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let (_, ports) = ports_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        ports.service.read_evidence(&who, &id).await
    }
    .await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

async fn ai_status(
    State(state): State<Arc<AppState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let (_, ports) = ports_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        ports.service.ai_status(&who, &id).await
    }
    .await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

async fn unknown_get(
    State(state): State<Arc<AppState>>,
    Path((slug, _rest)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let _ = ports_for(&state, &headers, &slug)?;
        let _ = actor(&headers)?;
        Err::<Value, BusinessError>(endpoint_not_found())
    }
    .await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

async fn run_command(
    state: &AppState,
    slug: &str,
    rest: &str,
    headers: &HeaderMap,
    request: Request,
) -> Result<Value, BusinessError> {
    let (target, ports) = ports_for(state, headers, slug)?;
    if !origin_ok(unique(headers, ORIGIN_HEADER)?, &target.origin) {
        return Err(origin_forbidden());
    }
    let key = unique(headers, KEY_HEADER)?
        .filter(|key| {
            !key.is_empty() && key.len() <= crate::domain::native_r3_people_evaluation::MAX_KEY
        })
        .ok_or_else(crate::domain::native_r3_people_evaluation::command_key_required)?
        .to_owned();
    if !valid_command_key(&key) {
        return Err(invalid(
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        ));
    }
    let who = actor(headers)?;
    let segments: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
    let Some((kind, has_id)) = EvaluationCommandKind::from_path(&segments) else {
        return Err(command_not_found());
    };
    let _ = EvaluationGetKind::from_path(&segments);
    let id = if has_id {
        let candidate = segments[1];
        if !valid_id(candidate) {
            return Err(command_not_found());
        }
        Some(candidate.to_owned())
    } else {
        None
    };
    let bytes = to_bytes(request.into_body(), MAX_BODY)
        .await
        .map_err(|_| invalid("VALIDATION_FAILED", "Invalid evaluation request body."))?;
    let body: Value = serde_json::from_slice(&bytes)
        .map_err(|_| invalid("VALIDATION_FAILED", "Invalid evaluation request body."))?;
    let service = &ports.service;
    match kind {
        EvaluationCommandKind::SaveDefinition => service.save_definition(&who, &body, &key).await,
        EvaluationCommandKind::ImportMarket => service.import_market(&who, &body, &key).await,
        EvaluationCommandKind::CreateAssessment => {
            service.create_assessment(&who, &body, &key).await
        }
        EvaluationCommandKind::SaveAssessment => {
            service
                .save_assessment(&who, id.as_deref().unwrap_or_default(), &body, &key)
                .await
        }
        EvaluationCommandKind::TransitionAssessment => {
            service
                .transition_assessment(&who, id.as_deref().unwrap_or_default(), &body, &key)
                .await
        }
        EvaluationCommandKind::AddEvidence => {
            service
                .add_evidence(&who, id.as_deref().unwrap_or_default(), &body, &key)
                .await
        }
        EvaluationCommandKind::CreateCompensationDraft => {
            service
                .create_compensation_draft(&who, id.as_deref().unwrap_or_default(), &body, &key)
                .await
        }
        EvaluationCommandKind::ConfirmPayBasis => {
            service
                .confirm_basis(&who, id.as_deref().unwrap_or_default(), &body, &key)
                .await
        }
        EvaluationCommandKind::ApproveCompensation => {
            service
                .approve_compensation(&who, id.as_deref().unwrap_or_default(), &body, &key)
                .await
        }
        EvaluationCommandKind::CancelCompensation => {
            service
                .cancel_compensation(&who, id.as_deref().unwrap_or_default(), &body, &key)
                .await
        }
        EvaluationCommandKind::QueueAi => service.queue_ai(&who, slug, &body, &key).await,
    }
}

async fn command(
    State(state): State<Arc<AppState>>,
    Path((slug, rest)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    match run_command(&state, &slug, &rest, &headers, request).await {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

async fn command_root(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    match run_command(&state, &slug, "", &headers, request).await {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeRepository;
    impl EvaluationRepository for FakeRepository {
        fn employees<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: Option<&'a str>,
            _: Option<&'a str>,
            _: &'a str,
        ) -> Fut<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn definition<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a str,
            _: Option<i64>,
        ) -> Fut<'a, Option<Value>> {
            Box::pin(async move { Ok(None) })
        }
        fn assessment<'a>(&'a self, _: &'a str, _: &'a str) -> Fut<'a, Option<Value>> {
            Box::pin(async move { Ok(None) })
        }
        fn timezone<'a>(&'a self, _: &'a str) -> Fut<'a, Option<String>> {
            Box::pin(async move { Ok(None) })
        }
        fn today<'a>(&'a self, _: &'a str) -> Fut<'a, String> {
            Box::pin(async move { Ok("2026-01-01".to_owned()) })
        }
        fn definitions<'a>(&'a self, _: &'a str) -> Fut<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn assessments<'a>(&'a self, _: &'a str, _: &'a str, _: &'a str) -> Fut<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn workspace_wages<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> Fut<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn pay_basis<'a>(&'a self, _: &'a str, _: &'a str, _: &'a str) -> Fut<'a, Option<Value>> {
            Box::pin(async move { Ok(None) })
        }
        fn positions<'a>(&'a self, _: &'a str) -> Fut<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn levels<'a>(&'a self, _: &'a str) -> Fut<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn market_levels<'a>(&'a self, _: &'a str) -> Fut<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn position_by_level<'a>(&'a self, _: &'a str, _: &'a str, _: &'a str) -> Fut<'a, bool> {
            Box::pin(async move { Ok(false) })
        }
        fn level_active<'a>(&'a self, _: &'a str, _: &'a str) -> Fut<'a, bool> {
            Box::pin(async move { Ok(false) })
        }
        fn evidence_projection<'a>(&'a self, _: &'a str, _: &'a str) -> Fut<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn detail_evidence<'a>(&'a self, _: &'a str, _: &'a str) -> Fut<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn detail_history<'a>(&'a self, _: &'a str, _: &'a str) -> Fut<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn detail_wages<'a>(&'a self, _: &'a str) -> Fut<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn detail_drafts<'a>(&'a self, _: &'a str, _: &'a str) -> Fut<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn evidence_by_id<'a>(&'a self, _: &'a str, _: &'a str) -> Fut<'a, Option<Value>> {
            Box::pin(async move { Ok(None) })
        }
        fn engagement_pay<'a>(&'a self, _: &'a str, _: &'a str) -> Fut<'a, Option<Value>> {
            Box::pin(async move { Ok(None) })
        }
        fn last_run<'a>(&'a self, _: &'a str, _: &'a str) -> Fut<'a, Option<Value>> {
            Box::pin(async move { Ok(None) })
        }
        fn draft_wages<'a>(&'a self, _: &'a str, _: &'a str, _: &'a str) -> Fut<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn comp_draft_join<'a>(&'a self, _: &'a str, _: &'a str) -> Fut<'a, Option<Value>> {
            Box::pin(async move { Ok(None) })
        }
        fn comp_draft_by_id<'a>(&'a self, _: &'a str, _: &'a str) -> Fut<'a, Option<Value>> {
            Box::pin(async move { Ok(None) })
        }
        fn ai_job<'a>(&'a self, _: &'a str, _: &'a str, _: &'a str) -> Fut<'a, Option<Value>> {
            Box::pin(async move { Ok(None) })
        }
    }

    struct FakeCommands;
    impl EvaluationCommandPort for FakeCommands {
        fn replay<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> Fut<'a, Option<Value>> {
            Box::pin(async move { Ok(None) })
        }
        fn commit<'a>(&'a self, request: CommitRequest<'a>) -> Fut<'a, Value> {
            let result = request.result;
            Box::pin(async move { Ok(result) })
        }
    }

    struct FakeExternal;
    impl EvaluationExternalPorts for FakeExternal {
        fn role_period_history<'a>(&'a self, _: &'a str, _: &'a str) -> Fut<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn evidence_sources<'a>(
            &'a self,
            _: &'a EvaluationActor,
            _: Option<&'a str>,
            _: Option<&'a str>,
        ) -> Fut<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn detail_files<'a>(&'a self, _: &'a str, _: &'a str) -> Fut<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn evidence_link<'a>(
            &'a self,
            _: Option<&'a str>,
            _: &'a str,
            _: &'a str,
        ) -> Fut<'a, Option<Value>> {
            Box::pin(async move { Ok(None) })
        }
        fn attachment_link_ok<'a>(&'a self, _: &'a EvaluationActor, _: &'a str) -> Fut<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn same_person<'a>(&'a self, _: &'a str, _: &'a str, _: &'a str) -> Fut<'a, bool> {
            Box::pin(async move { Ok(false) })
        }
        fn money_snapshot<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a str,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> Fut<'a, Effect> {
            Box::pin(async move {
                Ok(Effect::Raw {
                    sql: "SELECT 1",
                    binds: Vec::new(),
                })
            })
        }
        fn approve_workflow_effect<'a>(
            &'a self,
            _: ApproveWorkflowRequest<'a>,
        ) -> Fut<'a, Effect> {
            Box::pin(async move {
                Ok(Effect::Raw {
                    sql: "SELECT 1",
                    binds: Vec::new(),
                })
            })
        }
        fn ai_provider_snapshot<'a>(&'a self, _: &'a str, _: &'a str) -> Fut<'a, Value> {
            Box::pin(async move { Ok(json!({"provider": "fake"})) })
        }
        fn ai_snapshot_guard<'a>(&'a self, _: &'a str, _: &'a Value) -> Fut<'a, Effect> {
            Box::pin(async move {
                Ok(Effect::Raw {
                    sql: "SELECT 1",
                    binds: Vec::new(),
                })
            })
        }
    }

    fn ports() -> Arc<EvaluationPorts> {
        EvaluationPorts::with_service(Arc::new(EvaluationService::new(
            Arc::new(FakeRepository),
            Arc::new(FakeCommands),
            Arc::new(FakeExternal),
        )))
    }

    fn target() -> EvaluationTarget {
        EvaluationTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.test".into(),
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let code = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (code, serde_json::from_str(&body).unwrap_or(Value::Null))
    }

    async fn serve(raw: String) -> (u16, Value) {
        let router = router_with_ports(vec![(target(), ports())]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let result = http(addr, raw).await;
        server.abort();
        result
    }

    fn headers() -> &'static str {
        "Host: acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\nx-erpx-context-permissions: people.read,people.manage,organization.manage\r\n"
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(router_with_ports(vec![(target(), ports())]).is_ok());
        assert!(router_with_ports(vec![(target(), ports()), (target(), ports())]).is_err());
    }

    #[tokio::test]
    async fn get_workspace_and_unknown_paths() {
        let base = "/api/v1/holdings/acme/people/evaluation";
        let (code, body) = serve(format!(
            "GET {base} HTTP/1.1\r\n{}Connection: close\r\n\r\n",
            headers()
        ))
        .await;
        assert_eq!(code, 200, "{body}");
        assert_eq!(body["data"]["rows"], json!([]));
        assert_eq!(body["data"]["canCompensation"], json!(false));

        let (code, body) = serve(format!(
            "GET {base}/bogus HTTP/1.1\r\n{}Connection: close\r\n\r\n",
            headers()
        ))
        .await;
        assert_eq!(code, 404);
        assert_eq!(
            body["error"]["message"],
            json!("Evaluation endpoint not found.")
        );

        let (code, body) = serve(format!(
            "GET {base}/ai/job-1 HTTP/1.1\r\n{}Connection: close\r\n\r\n",
            headers()
        ))
        .await;
        assert_eq!(code, 404);
        assert_eq!(body["error"]["code"], json!("EVALUATION_AI_NOT_FOUND"));
    }

    #[tokio::test]
    async fn post_requires_key_origin_and_known_command() {
        let base = "/api/v1/holdings/acme/people/evaluation";
        let (code, body) = serve(format!(
            "POST {base}/criteria HTTP/1.1\r\n{}Content-Length: 2\r\nConnection: close\r\n\r\n{{}}",
            headers()
        ))
        .await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("COMMAND_KEY_REQUIRED"));

        let (code, body) = serve(format!(
            "POST {base}/criteria HTTP/1.1\r\n{}Origin: https://evil.test\r\nIdempotency-Key: test-key-1234\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}",
            headers()
        ))
        .await;
        assert_eq!(code, 403);
        assert_eq!(body["error"]["code"], json!("ORIGIN_FORBIDDEN"));

        let (code, body) = serve(format!(
            "POST {base}/bogus HTTP/1.1\r\n{}Idempotency-Key: test-key-1234\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}",
            headers()
        ))
        .await;
        assert_eq!(code, 404);
        assert_eq!(
            body["error"]["message"],
            json!("Evaluation command not found.")
        );
    }

    #[tokio::test]
    async fn post_criteria_skill_dispatches() {
        let base = "/api/v1/holdings/acme/people/evaluation";
        let payload = json!({
            "kind": "skill",
            "expectedVersion": 0,
            "data": {
                "name": "Problem solving",
                "category": "professional",
                "behaviors": ["Needs close support", "Solves routine tasks", "Works independently", "Solves complex work", "Guides the organization"],
                "confirmed": true
            },
            "reason": "Company reviewed fixture criteria"
        })
        .to_string();
        let raw = format!(
            "POST {base}/criteria HTTP/1.1\r\n{}Idempotency-Key: test-key-1234\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            headers(),
            payload.len(),
            payload
        );
        let (code, body) = serve(raw).await;
        assert_eq!(code, 200, "{body}");
        assert_eq!(body["data"]["id"], json!("evaluation-skill-test-key-1234"));
        assert_eq!(body["data"]["version"], json!(1));
    }

    #[test]
    fn workflow_approve_effect_matches_ts_binds() {
        let Effect::Raw { sql, binds } = workflow_approve_effect(Approve {
            evidence_id: "evidence-1",
            key: "key-1",
            draft_id: "draft-1",
            operation: "people.evaluation.compensation.approve",
            user_id: "user-1",
            assignment_id: "assign-1",
            expected_version: 3,
            input_json: "{\"expectedVersion\":3}",
            now: 42,
        }) else {
            panic!("expected raw effect");
        };
        assert_eq!(sql, SQL_WORKFLOW_APPROVE_EFFECT);
        assert!(sql.contains("INSERT INTO decision_evidence"));
        assert_eq!(
            binds,
            vec![
                json!("evidence-1"),
                json!("key-1"),
                json!("draft-1"),
                json!("people.evaluation.compensation.approve"),
                json!("user-1"),
                json!("assign-1"),
                json!(3),
                json!("{\"expectedVersion\":3}"),
                json!(42),
            ]
        );
    }

    #[test]
    fn ai_snapshot_guard_kinds_follow_snapshot() {
        let byok = ai_snapshot_guard_effect(
            "key-1",
            &json!({"companyId":"co-1","settingsVersion":7,"connectionId":"conn-1","revision":2,"kind":"text"}),
        )
        .unwrap();
        let Effect::Raw { sql, binds } = byok else {
            panic!("expected raw effect");
        };
        assert_eq!(sql, SQL_AI_GUARD_BYOK);
        assert_eq!(
            binds,
            vec![
                json!("key-1"),
                json!("ai-provider-revision"),
                json!("co-1"),
                json!(7),
                json!("conn-1"),
                json!("co-1"),
                json!(2),
                json!("text"),
            ]
        );

        let simulation = ai_snapshot_guard_effect(
            "key-1",
            &json!({"companyId":"co-1","settingsVersion":0,"connectionId":null,"deploymentDigest":"simulation:mock-1"}),
        )
        .unwrap();
        let Effect::Raw { sql, binds } = simulation else {
            panic!("expected raw effect");
        };
        assert_eq!(sql, SQL_AI_GUARD_SETTINGS);
        assert_eq!(binds.len(), 4);

        let deployment = ai_snapshot_guard_effect(
            "key-1",
            &json!({"companyId":"co-1","settingsVersion":9,"connectionId":null}),
        )
        .unwrap();
        let Effect::Raw { sql, binds } = deployment else {
            panic!("expected raw effect");
        };
        assert_eq!(sql, SQL_AI_GUARD_DEPLOYMENT);
        assert_eq!(binds.len(), 5);

        assert!(ai_snapshot_guard_effect("key-1", &json!({"settingsVersion":1})).is_err());
        assert!(ai_snapshot_guard_effect(
            "key-1",
            &json!({"companyId":"co-1","settingsVersion":1,"connectionId":"conn-1"})
        )
        .is_err());
    }

    #[test]
    fn attachment_link_error_rules_match_files_service() {
        let project = json!({"state":"bound","created_by":"u-1","target_type":"project"});
        let error = attachment_link_error(&project, "u-1").unwrap();
        assert_eq!(error.code, "NATIVE_PROJECT_FILES_REQUIRED");
        assert_eq!(error.kind, FailureKind::Unavailable);

        let foreign_draft =
            json!({"state":"draft","created_by":"u-2","target_type":"hr_evaluation_assessment"});
        let error = attachment_link_error(&foreign_draft, "u-1").unwrap();
        assert_eq!(error.code, "ATTACHMENT_LINK_NOT_FOUND");

        let own_draft =
            json!({"state":"draft","created_by":"u-1","target_type":"hr_evaluation_assessment"});
        assert!(attachment_link_error(&own_draft, "u-1").is_none());

        let bound = json!({"state":"bound","created_by":"u-2","target_type":"hr_evaluation_assessment"});
        assert!(attachment_link_error(&bound, "u-1").is_none());
    }

    #[tokio::test]
    async fn every_retired_subpath_is_routed() {
        let base = "/api/v1/holdings/acme/people/evaluation";
        // GET compare shares the workspace read with the root.
        let (code, body) = serve(format!(
            "GET {base}/compare HTTP/1.1\r\n{}Connection: close\r\n\r\n",
            headers()
        ))
        .await;
        assert_eq!(code, 200, "{body}");
        assert_eq!(body["data"]["rows"], json!([]));

        // GET detail/evidence reach the service (domain 404s, not the
        // catch-all endpoint 404).
        let (code, body) = serve(format!(
            "GET {base}/assessments/a-1 HTTP/1.1\r\n{}Connection: close\r\n\r\n",
            headers()
        ))
        .await;
        assert_eq!(code, 404);
        assert_eq!(body["error"]["code"], json!("ASSESSMENT_NOT_FOUND"));

        let (code, body) = serve(format!(
            "GET {base}/evidence/e-1 HTTP/1.1\r\n{}Connection: close\r\n\r\n",
            headers()
        ))
        .await;
        assert_eq!(code, 404);
        assert_eq!(body["error"]["code"], json!("EVIDENCE_NOT_FOUND"));

        // Every remaining POST subpath dispatches into the service; with an
        // empty body each fails on domain validation or lookups, never on
        // the catch-all command 404. (`criteria` dispatch is covered by
        // `post_criteria_skill_dispatches`.)
        for subpath in [
            "market-import",
            "assessments",
            "assessments/a-1/save",
            "assessments/a-1/transition",
            "assessments/a-1/evidence",
            "assessments/a-1/compensation",
            "basis/e-1",
            "compensation/d-1/approve",
            "compensation/d-1/cancel",
            "ai",
        ] {
            let (code, body) = serve(format!(
                "POST {base}/{subpath} HTTP/1.1\r\n{}Origin: https://acme.test\r\nIdempotency-Key: test-key-1234\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}",
                headers()
            ))
            .await;
            assert_ne!(
                body["error"]["message"],
                json!("Evaluation command not found."),
                "{subpath} must dispatch into the service (got {code} {body})"
            );
        }
    }

    #[test]
    fn receipt_prior_binds_persisted_actor_company_operation_and_hash() {
        let stored = StoredReceipt {
            operation: Some("people.evaluation.criteria.save"),
            record_id: Some("evaluation-skill-test-key-1234"),
            actor_id: Some("u-1"),
            authority: Some(r#"{"userId":"u-1","companyId":"co-1"}"#),
            hash: Some("hash-1"),
            result: Some(r#"{"id":"evaluation-skill-test-key-1234","version":1}"#),
        };
        let valid = receipt_prior(
            stored,
            "people.evaluation.criteria.save",
            "evaluation-skill-test-key-1234",
            "hash-1",
            Some(("u-1", "co-1")),
        )
        .unwrap();
        assert_eq!(valid["id"], json!("evaluation-skill-test-key-1234"));
        assert!(
            receipt_prior(
                stored,
                "people.evaluation.criteria.save",
                "evaluation-skill-test-key-1234",
                "hash-1",
                None,
            )
            .is_ok()
        );
        for (operation, record_id, hash, actor) in [
            (
                "people.evaluation.criteria.save",
                "evaluation-skill-test-key-1234",
                "hash-1",
                Some(("u-2", "co-1")),
            ),
            (
                "people.evaluation.criteria.save",
                "evaluation-skill-test-key-1234",
                "hash-1",
                Some(("u-1", "co-2")),
            ),
            (
                "people.evaluation.assessment.save",
                "evaluation-skill-test-key-1234",
                "hash-1",
                Some(("u-1", "co-1")),
            ),
            (
                "people.evaluation.criteria.save",
                "evaluation-role-test-key-1234",
                "hash-1",
                Some(("u-1", "co-1")),
            ),
            (
                "people.evaluation.criteria.save",
                "evaluation-skill-test-key-1234",
                "hash-2",
                Some(("u-1", "co-1")),
            ),
        ] {
            let error = receipt_prior(stored, operation, record_id, hash, actor).unwrap_err();
            assert_eq!(error.code, "IDEMPOTENCY_KEY_REUSED", "{operation} {hash}");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        let forged = StoredReceipt {
            actor_id: Some("u-2"),
            ..stored
        };
        assert_eq!(
            receipt_prior(
                forged,
                "people.evaluation.criteria.save",
                "evaluation-skill-test-key-1234",
                "hash-1",
                Some(("u-1", "co-1")),
            )
            .unwrap_err()
            .code,
            "IDEMPOTENCY_KEY_REUSED"
        );
    }

    #[test]
    fn receipt_select_for_update_locks_prior_row() {
        assert!(SQL_RECEIPT_SELECT_FOR_UPDATE.ends_with("FOR UPDATE"));
        assert!(!SQL_RECEIPT_SELECT.ends_with("FOR UPDATE"));
    }

    #[test]
    fn retry_err_keeps_serialization_failure_retryable() {
        let error = retry_err(PersistenceError::serialization_failure(
            "EVALUATION_RECEIPT_SER",
        ));
        assert!(
            matches!(error, PgTransactionError::Persistence(ref e) if e.retryable() && e.sql_state() == Some("40001"))
        );
        let error = retry_err(PersistenceError::new("POSTGRES_OPERATION_FAILED"));
        assert!(
            matches!(error, PgTransactionError::Business(ref e) if e.code == "PEOPLE_PAYROLL_EVALUATION_UNAVAILABLE" && e.kind == FailureKind::Unavailable)
        );
    }

    #[test]
    fn guard_sql_wraps_condition_as_ok() {
        assert_eq!(
            guard_sql(GuardKind::UniqueCycle),
            "SELECT (NOT EXISTS(SELECT 1 FROM hr_evaluation_definitions WHERE company_id=$1 AND kind='cycle' AND id<>$2 AND (payload_json::jsonb->>'year')::integer=$3)) AS ok"
        );
        assert!(guard_sql(GuardKind::EngagementVersion).starts_with("SELECT (EXISTS("));
        assert!(guard_sql(GuardKind::ProposedSnapshot).ends_with(") AS ok"));
    }
}
