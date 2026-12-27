//! sqlx execution for the organization draft writes: retained
//! statement texts (`organization_owner_write` registry draft
//! family, people-payroll lifecycle-cases/leave-assignment reads,
//! roster/access reads, staff-default recommendation reads;
//! `?` renumbered to `$n`) and one-transaction units closing
//! with the workflow ledger for submit. Draft reads decode the
//! jsonb definition/base snapshot exactly as retained.

use super::application::{
    DeptRow, DraftFuture, DraftStore, GroupRow, OrgDataPort, RecommendationPort, RequestRow,
    RuleFacts, SaveRow, StoredDraft, take_leave,
};
use super::domain::{
    AccessData, DraftActor, Mapping, canonical, changed, changed_people, decode_value,
    draft_graph_blockers, err, field_i64, field_opt_str, field_str, hash_value,
    leave_default_recommendation, person_placement, project_access, project_organization,
    relevant, remap_definition, remap_snapshot, saved_actor, sha256_hex, snapshot, unavailable,
    utc_date_of_ms,
};
use crate::adapters::postgres_people_lifecycle_drain::LifecycleFinanceFlushPort;
use erpx_commercial_server::public::purchase_command_boundary::lock_holding_purchase_read_sources;
use erpx_workflow_server::public::workflow_wave3::{
    ORG_DRAFT_AUDIT, ORG_DRAFT_OUTBOX, plan as workflow_plan,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Column, PgConnection, Row};
use std::sync::Arc;

/// `draft_read_active` (binds `[companyId, ownerId]`).
pub const SQL_DRAFT_ACTIVE: &str =
    "SELECT * FROM organization_drafts WHERE company_id=$1 AND owner_id=$2 AND state='draft'";
/// `draft_read_by_id` (binds `[companyId, ownerId, id]`).
pub const SQL_DRAFT_BY_ID: &str =
    "SELECT * FROM organization_drafts WHERE company_id=$1 AND owner_id=$2 AND id=$3";
/// `draft_read_requests` (binds `[draftId]`).
pub const SQL_REQUESTS: &str = "SELECT id,item_keys,state,last_error,change_id FROM organization_draft_requests WHERE draft_id=$1 ORDER BY created_at,id";
/// `draft_read_recent` (binds `[companyId, ownerId]`).
pub const SQL_RECENT: &str = "SELECT id,updated_at,jsonb_array_length(definition->'items') count FROM organization_drafts WHERE company_id=$1 AND owner_id=$2 AND state='submitted' ORDER BY updated_at DESC LIMIT 20";
/// `draft_open` (binds `[id, companyId, ownerId, definitionJson, now, now]`).
pub const SQL_OPEN: &str = "INSERT INTO organization_drafts(id,company_id,owner_id,definition,created_at,updated_at) VALUES($1,$2,$3,CAST($4 AS text)::jsonb,$5,$6) ON CONFLICT(company_id,owner_id) WHERE state='draft' DO NOTHING";
/// `draft_save` (binds `[definitionJson, baseJson, state, now, id, version]`, `RETURNING *`).
pub const SQL_SAVE: &str = "UPDATE organization_drafts SET definition=CAST($1 AS text)::jsonb,base_snapshot=CAST($2 AS text)::jsonb,state=$3,version=version+1,updated_at=$4 WHERE id=$5 AND version=$6 RETURNING *";
/// `draft_read_gpo_policies` (binds `[companyId]`).
pub const SQL_GPO_POLICIES: &str = "SELECT id,target_kind,target_id,version,revision,active FROM (SELECT \"id\",\"company_id\",\"target_kind\",\"target_id\",\"version\",\"revision\",\"connection_id\",\"gpo_id\",\"user_filter_group_id\",\"computer_target_ou_id\",\"active\",\"directory_config_status\",\"directory_config_error\",\"legacy_position_id\",\"last_actor_id\",\"last_reason\",\"updated_at\" FROM organization_gpo_rules) organization_gpo_rules WHERE company_id=$1 ORDER BY id";
/// `draft_read_leave_defaults` (binds `[companyId]`).
pub const SQL_LEAVE_DEFAULTS: &str = "SELECT level_id,version,policy_version_id FROM level_leave_defaults WHERE company_id=$1 ORDER BY level_id,version";
/// `people_payroll_rd_organization_draft_leave_assignments` (binds `[companyId]`).
pub const SQL_LEAVE_ASSIGNMENTS: &str = "SELECT engagement_id,id,policy_version_id,effective_from,effective_to,version FROM leave_policy_assignments WHERE company_id=$1 ORDER BY engagement_id,id";
/// `people_payroll_rd_organization_draft_lifecycle_cases` (binds `[companyId]`).
pub const SQL_LIFECYCLE_CASES: &str = "SELECT id,engagement_id,person_id,workflow,status,version,definition FROM people_lifecycle_cases WHERE company_id=$1 AND status IN ('draft','waiting_it','pending_review','scheduled')";
/// `draft_read_pending_positions` (binds `[companyId]`).
pub const SQL_PENDING: &str = "SELECT position_id FROM organization_position_moves WHERE company_id=$1 AND status='scheduled'";
/// `draft_read_reservations` (binds `[companyId]`).
pub const SQL_RESERVATIONS: &str =
    "SELECT kind,entity_id FROM organization_draft_reservations WHERE company_id=$1";
/// `draft_read_level_leave_default` (binds `[companyId, levelId]`).
pub const SQL_HAS_LEAVE: &str =
    "SELECT 1 FROM level_leave_defaults WHERE company_id=$1 AND level_id=$2";
/// `draft_request_department` (binds `[requestId, draftId, companyId, itemKeysJson, definitionJson, changeId, actorJson, effectiveAt, now, now]`).
pub const SQL_DEPT_REQUEST: &str = "INSERT INTO organization_draft_requests(id,draft_id,company_id,item_keys,definition,baseline,dependencies,change_id,state,actor_json,effective_at,created_at,updated_at) VALUES($1,$2,$3,CAST($4 AS text)::jsonb,CAST($5 AS text)::jsonb,'{}','[]',$6,'waiting_approval',CAST($7 AS text)::jsonb,$8,$9,$10)";
/// `draft_request_group` (binds `[requestId, draftId, companyId, itemKeysJson, definitionJson, baselineJson, dependenciesJson, state, actorJson, effectiveAt, now, now]`).
pub const SQL_GROUP_REQUEST: &str = "INSERT INTO organization_draft_requests(id,draft_id,company_id,item_keys,definition,baseline,dependencies,state,actor_json,effective_at,created_at,updated_at) VALUES($1,$2,$3,CAST($4 AS text)::jsonb,CAST($5 AS text)::jsonb,CAST($6 AS text)::jsonb,CAST($7 AS text)::jsonb,$8,CAST($9 AS text)::jsonb,$10,$11,$12)";
/// `draft_reservation_insert` (binds `[companyId, kind, entityId, requestId]`).
pub const SQL_RESERVE: &str = "INSERT INTO organization_draft_reservations(company_id,kind,entity_id,request_id) VALUES($1,$2,$3,$4)";
/// `draft_submit` (binds `[now, id, version]`).
pub const SQL_SUBMIT: &str = "UPDATE organization_drafts SET state='submitted',version=version+1,updated_at=$1 WHERE id=$2 AND state='draft' AND version=$3";
/// `change_event_snapshot_applied` (binds `[changeId]`).
pub const SQL_APPLIED_MAPPING: &str = "SELECT snapshot_json FROM organization_node_change_events WHERE change_id=$1 AND action='applied' ORDER BY created_at DESC LIMIT 1";
/// Workflow replay read (binds `[key]`).
pub const SQL_REPLAY: &str =
    "SELECT operation,actor_id,record_id,request_hash,result_json,authority_json FROM command_receipts WHERE command_id=$1";
/// `org_readrosterpeople` (binds `[companyId]`).
pub const SQL_ROSTER_PEOPLE: &str = "SELECT p.id person_id,p.user_id,p.legal_name,p.email,p.version person_version,p.status person_status,e.id engagement_id,e.version engagement_version,e.company_id,e.branch_id,e.department_id,e.position_id,e.manager_person_id,e.level_id,l.level_number,l.name level_name,e.status,e.start_date,e.end_date,e.job_title FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id LEFT JOIN (SELECT \"id\",\"company_id\",\"code\",\"name\",\"rank\",\"active\",\"version\",\"created_at\",\"updated_at\",\"level_number\" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id AND l.active=1 WHERE p.company_id=$1 AND p.merged_into_id IS NULL AND p.status!='archived' AND e.worker_type='employee' AND e.status!='ended' ORDER BY p.legal_name,e.id";
/// `org_readrosterpositions` (binds `[companyId]`).
pub const SQL_ROSTER_POSITIONS: &str = "SELECT p.*,l.level_number FROM organization_positions p JOIN staff_levels l ON l.id=p.level_id AND l.company_id=p.company_id WHERE p.company_id=$1 ORDER BY l.level_number,p.title,p.id";
/// `org_access_read_nodes` (binds `[companyId, branchId, branchId, branchId, departmentId, departmentId]`).
pub const SQL_NODES: &str = "SELECT id,kind,slug,display_name,branch_id,status,hierarchy_revision FROM organization_nodes WHERE company_id=$1 AND kind IN ('company','branch','department') AND ($2::text IS NULL OR kind='company' OR id=$3 OR branch_id=$4) AND ($5::text IS NULL OR kind!='department' OR id=$6) ORDER BY display_name,id";
/// `org_access_read_levels` (binds `[companyId]`).
pub const SQL_LEVELS: &str = "SELECT id,name,level_number FROM staff_levels WHERE company_id=$1 AND active=1 AND level_number IS NOT NULL ORDER BY level_number";
/// `staff_default_leave_default` (binds `[companyId, levelId]`).
pub const SQL_LEAVE_POLICY: &str = "SELECT d.policy_version_id,p.effective_from FROM level_leave_defaults d JOIN (SELECT \"id\",\"company_id\",\"policy_key\",\"version\",\"name\",\"status\",\"effective_from\",\"effective_to\",\"timezone\",\"workweek_json\",\"allow_negative\",\"created_by\",\"created_at\" FROM leave_policy_versions) p ON p.id=d.policy_version_id WHERE d.company_id=$1 AND d.level_id=$2 ORDER BY d.version DESC LIMIT 1";
/// `staff_default_existing_leave` (binds `[companyId, engagementId, startDate]`).
pub const SQL_EXISTING_LEAVE: &str = "SELECT a.id,a.effective_from,a.effective_to,p.policy_key FROM (SELECT \"id\",\"company_id\",\"engagement_id\",\"policy_version_id\",\"holiday_calendar_id\",\"effective_from\",\"effective_to\",\"created_by\",\"created_at\",\"version\" FROM leave_policy_assignments) a JOIN (SELECT \"id\",\"company_id\",\"policy_key\",\"version\",\"name\",\"status\",\"effective_from\",\"effective_to\",\"timezone\",\"workweek_json\",\"allow_negative\",\"created_by\",\"created_at\" FROM leave_policy_versions) p ON p.id=a.policy_version_id WHERE a.company_id=$1 AND a.engagement_id=$2 AND (a.effective_to IS NULL OR a.effective_to>=$3) ORDER BY a.effective_from DESC LIMIT 1";

pub const SQL_DRAFT_SCHEDULED: &str = "SELECT id,company_id FROM organization_draft_requests WHERE state IN ('scheduled','waiting_dependency','waiting_approval') ORDER BY effective_at,id LIMIT 100";
pub const SQL_DRAFT_CLAIM_ADVISORY: &str = "SELECT pg_try_advisory_xact_lock(821039320) acquired";
pub const SQL_DRAFT_CLAIM_REQUEST: &str = "SELECT * FROM organization_draft_requests WHERE id=$1 AND state IN ('scheduled','waiting_dependency','waiting_approval') FOR UPDATE";
pub const SQL_DRAFT_CHANGE_STATE: &str = "SELECT state FROM organization_node_changes WHERE id=$1 AND company_id=$2";
pub const SQL_DRAFT_REQUEST_APPLIED: &str = "UPDATE organization_draft_requests SET state='applied',applied_at=$1,updated_at=$2 WHERE id=$3";
pub const SQL_DRAFT_REQUEST_SCHEDULED: &str = "UPDATE organization_draft_requests SET state='scheduled',updated_at=$1 WHERE id=$2";
pub const SQL_DRAFT_REQUEST_NEEDS_REVIEW: &str = "UPDATE organization_draft_requests SET state='needs_review',last_error=$1,updated_at=$2 WHERE id=$3 AND state!='applied'";
pub const SQL_DRAFT_ASSIGNMENT_VALID: &str = "SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a WHERE a.id=$1 AND a.company_id=$2 AND a.user_id=$3 AND a.scope_kind='holding' AND iam_assignment_active(a.id,$4) AND iam_principal_active(a.user_id,a.company_id,$5) AND iam_role_allows(a.role,a.company_id,'people.manage') AND iam_role_allows(a.role,a.company_id,'organization.manage')";
pub const SQL_DRAFT_LOCAL_DATE: &str = "SELECT (to_timestamp($1::double precision / 1000.0) AT TIME ZONE $2)::date::text AS local_date";
pub const SQL_DRAFT_SET_PAYROLL_DATE: &str = "SELECT set_config('erpx.payroll_assignment_date',$1,true)";
pub const SQL_DRAFT_POSITION_APPLY: &str = "UPDATE organization_positions SET branch_id=$1,department_id=$2,level_id=$3,reports_to_position_id=$4,version=version+1,updated_at=$5 WHERE company_id=$6 AND id=$7";
pub const SQL_PEOPLE_DRAFT_ENGAGEMENT: &str = "UPDATE hr_engagements SET position_id=$1,branch_id=$2,department_id=$3,level_id=$4,manager_person_id=$5,job_title=$6,version=version+1,updated_at=$7 WHERE company_id=$8 AND id=$9";
pub const SQL_PEOPLE_DRAFT_EMPLOYEE: &str = "UPDATE employees SET branch_id=$1,department_id=$2 WHERE company_id=$3 AND person_id=$4";
pub const SQL_PEOPLE_DRAFT_HISTORY: &str = "INSERT INTO staff_organization_history(id,company_id,engagement_id,before_json,after_json,actor_id,reason,command_id,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)";
pub const SQL_STAFF_LEVEL_HISTORY_INSERT: &str = "INSERT INTO staff_level_history(id,engagement_id,previous_level_id,level_id,actor_id,reason,command_id,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)";
pub const SQL_LEAVE_END_ASSIGNMENT: &str = "UPDATE leave_policy_assignments SET effective_to=$1,version=version+1 WHERE id=$2";
pub const SQL_LEAVE_INSERT_ASSIGNMENT: &str = "INSERT INTO leave_policy_assignments(id,company_id,engagement_id,policy_version_id,effective_from,created_by,created_at) VALUES($1,$2,$3,$4,$5,$6,$7)";
pub const SQL_DRAFT_RESERVATION_DELETE: &str = "DELETE FROM organization_draft_reservations WHERE request_id=$1";

pub const ALL_STATEMENTS: [&str; 12] = [
    SQL_DRAFT_ACTIVE,
    SQL_DRAFT_BY_ID,
    SQL_REQUESTS,
    SQL_RECENT,
    SQL_OPEN,
    SQL_SAVE,
    SQL_DEPT_REQUEST,
    SQL_GROUP_REQUEST,
    SQL_RESERVE,
    SQL_SUBMIT,
    SQL_ROSTER_PEOPLE,
    SQL_NODES,
];

type TxError = PgTransactionError<BusinessError>;

fn biz(error: BusinessError) -> TxError {
    PgTransactionError::Business(error)
}

fn map_tx(error: TxError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(
            "PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE",
            "The native People Payroll organization draft service is unavailable.",
        ),
    }
}

fn conflict_existing() -> BusinessError {
    err(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.".to_owned(),
    )
}

fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn replay_hash(
    authority: &Value,
    actor_id: &str,
    draft_id: &str,
    payload: &Value,
) -> Result<String, BusinessError> {
    let user_id = authority
        .get("userId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let assignment_id = authority
        .get("assignmentId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let company_id = authority
        .get("companyId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if user_id != actor_id || user_id.is_empty() || assignment_id.is_empty() || company_id.is_empty()
    {
        return Err(conflict_existing());
    }
    let persisted = DraftActor {
        user_id: user_id.to_owned(),
        assignment_id: assignment_id.to_owned(),
        company_id: company_id.to_owned(),
        ..DraftActor::default()
    };
    Ok(submit_hash(&persisted, draft_id, payload))
}

fn row_replay_hash(
    row: &sqlx::postgres::PgRow,
    draft_id: &str,
    payload: &Value,
) -> Result<String, BusinessError> {
    let actor_id: String = row.try_get("actor_id").map_err(|_| {
        unavailable(
            "PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE",
            "The native People Payroll organization draft service is unavailable.",
        )
    })?;
    let authority_text: String = row.try_get("authority_json").map_err(|_| {
        unavailable(
            "PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE",
            "The native People Payroll organization draft service is unavailable.",
        )
    })?;
    let authority: Value =
        serde_json::from_str(&authority_text).map_err(|_| conflict_existing())?;
    replay_hash(&authority, &actor_id, draft_id, payload)
}

fn prior_result(
    operation: &str,
    record_id: &str,
    stored: &str,
    expected: &str,
    raw: Option<String>,
    draft_id: &str,
) -> Result<Value, BusinessError> {
    if operation != "organization.draft.submit" || record_id != draft_id || stored != expected {
        return Err(conflict_existing());
    }
    let text = raw.ok_or_else(|| {
        unavailable(
            "PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE",
            "The native People Payroll organization draft service is unavailable.",
        )
    })?;
    let result: Value = serde_json::from_str(&text).map_err(|_| {
        unavailable(
            "PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE",
            "The native People Payroll organization draft service is unavailable.",
        )
    })?;
    if result.get("id").and_then(Value::as_str) != Some(draft_id)
        || result.get("state").and_then(Value::as_str) != Some("submitted")
    {
        return Err(conflict_existing());
    }
    Ok(result)
}

fn row_prior(
    row: &sqlx::postgres::PgRow,
    draft_id: &str,
    expected: &str,
) -> Result<Value, BusinessError> {
    let unavailable_err = || {
        unavailable(
            "PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE",
            "The native People Payroll organization draft service is unavailable.",
        )
    };
    let operation: String = row.try_get("operation").map_err(|_| unavailable_err())?;
    let record_id: String = row.try_get("record_id").map_err(|_| unavailable_err())?;
    let stored: String = row
        .try_get("request_hash")
        .map_err(|_| unavailable_err())?;
    let raw: Option<String> = row
        .try_get("result_json")
        .map_err(|_| unavailable_err())?;
    prior_result(&operation, &record_id, &stored, expected, raw, draft_id)
}

fn submit_hash(actor: &DraftActor, draft_id: &str, payload: &Value) -> String {
    let payload_json = serde_json::to_string(&canonical(payload)).unwrap_or_default();
    sha256_hex(&format!(
        "{{\"actor\":{},\"assignment\":{},\"company\":{},\"operation\":\"organization.draft.submit\",\"recordId\":{},\"input\":{}}}",
        quoted(&actor.user_id),
        quoted(&actor.assignment_id),
        quoted(&actor.company_id),
        quoted(draft_id),
        payload_json,
    ))
}

/// One Pg store implementing the draft store, org-data and
/// recommendation ports.
pub struct PgOrgDrafts {
    pool: DatabasePool,
}

impl PgOrgDrafts {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    fn unit(&self) -> PgUnitOfWork {
        PgUnitOfWork::new(self.pool.clone())
    }
}

/// Dynamic row projection (column types probed in order:
/// i64, f64, bool, text, json — dates fall through to Value).
fn row_value(row: &sqlx::postgres::PgRow) -> Value {
    let mut map = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name().to_owned();
        let value = if let Ok(value) = row.try_get::<i64, _>(name.as_str()) {
            Value::Number(value.into())
        } else if let Ok(value) = row.try_get::<f64, _>(name.as_str()) {
            serde_json::Number::from_f64(value).map_or(Value::Null, Value::Number)
        } else if let Ok(value) = row.try_get::<bool, _>(name.as_str()) {
            Value::Bool(value)
        } else if let Ok(value) = row.try_get::<String, _>(name.as_str()) {
            Value::String(value)
        } else if let Ok(value) = row.try_get::<Value, _>(name.as_str()) {
            value
        } else {
            Value::Null
        };
        map.insert(name, value);
    }
    Value::Object(map)
}

fn opt_string(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(ToOwned::to_owned)
}

fn stored_draft(row: &Value) -> StoredDraft {
    StoredDraft {
        id: opt_string(row, "id").unwrap_or_default(),
        company_id: opt_string(row, "company_id").unwrap_or_default(),
        owner_id: opt_string(row, "owner_id").unwrap_or_default(),
        state: opt_string(row, "state").unwrap_or_default(),
        version: field_i64(row, "version").unwrap_or(0),
        definition: decode_value(row.get("definition").unwrap_or(&Value::Null)),
        base_snapshot: decode_value(row.get("base_snapshot").unwrap_or(&Value::Null)),
        created_at: field_i64(row, "created_at").unwrap_or(0),
        updated_at: field_i64(row, "updated_at").unwrap_or(0),
    }
}

fn request_row(row: &Value) -> RequestRow {
    let item_keys: Vec<String> = decode_value(row.get("item_keys").unwrap_or(&Value::Null))
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(ToOwned::to_owned))
                .collect()
        })
        .unwrap_or_default();
    RequestRow {
        id: opt_string(row, "id").unwrap_or_default(),
        item_keys,
        state: opt_string(row, "state").unwrap_or_default(),
        last_error: opt_string(row, "last_error"),
        change_id: opt_string(row, "change_id"),
    }
}

async fn fetch_value(
    pool: &DatabasePool,
    sql: &str,
    binds: &[Option<String>],
) -> Result<Option<Value>, BusinessError> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        query = query.bind(bind.as_deref());
    }
    let row = query.fetch_optional(pool.raw()).await.map_err(|_| {
        unavailable(
            "PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE",
            "The native People Payroll organization draft service is unavailable.",
        )
    })?;
    Ok(row.as_ref().map(row_value))
}

async fn fetch_all_values(
    pool: &DatabasePool,
    sql: &str,
    binds: &[Option<String>],
) -> Result<Vec<Value>, BusinessError> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        query = query.bind(bind.as_deref());
    }
    let rows = query.fetch_all(pool.raw()).await.map_err(|_| {
        unavailable(
            "PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE",
            "The native People Payroll organization draft service is unavailable.",
        )
    })?;
    Ok(rows.iter().map(row_value).collect())
}

impl DraftStore for PgOrgDrafts {
    fn draft_read<'a>(
        &'a self,
        actor: &'a DraftActor,
        id: Option<&'a str>,
    ) -> DraftFuture<'a, Option<StoredDraft>> {
        let actor = actor.clone();
        let id = id.map(ToOwned::to_owned);
        Box::pin(async move {
            let row = match &id {
                Some(draft_id) => {
                    fetch_value(
                        &self.pool,
                        SQL_DRAFT_BY_ID,
                        &[
                            Some(actor.company_id.clone()),
                            Some(actor.user_id.clone()),
                            Some(draft_id.clone()),
                        ],
                    )
                    .await?
                }
                None => {
                    fetch_value(
                        &self.pool,
                        SQL_DRAFT_ACTIVE,
                        &[Some(actor.company_id.clone()), Some(actor.user_id.clone())],
                    )
                    .await?
                }
            };
            Ok(row.as_ref().map(stored_draft))
        })
    }

    fn requests<'a>(&'a self, draft_id: &'a str) -> DraftFuture<'a, Vec<RequestRow>> {
        let draft_id = draft_id.to_owned();
        Box::pin(async move {
            let rows = fetch_all_values(&self.pool, SQL_REQUESTS, &[Some(draft_id)]).await?;
            Ok(rows.iter().map(request_row).collect())
        })
    }

    fn recent<'a>(&'a self, actor: &'a DraftActor) -> DraftFuture<'a, Vec<Value>> {
        let actor = actor.clone();
        Box::pin(async move {
            fetch_all_values(
                &self.pool,
                SQL_RECENT,
                &[Some(actor.company_id.clone()), Some(actor.user_id.clone())],
            )
            .await
        })
    }

    fn open_draft<'a>(
        &'a self,
        actor: &'a DraftActor,
        id: &'a str,
        definition_json: &'a str,
        now_ms: i64,
    ) -> DraftFuture<'a, ()> {
        let actor = actor.clone();
        let id = id.to_owned();
        let definition_json = definition_json.to_owned();
        Box::pin(async move {
            sqlx::query(sqlx::AssertSqlSafe(SQL_OPEN))
                .bind(id.as_str())
                .bind(&actor.company_id)
                .bind(&actor.user_id)
                .bind(definition_json.as_str())
                .bind(now_ms)
                .bind(now_ms)
                .execute(self.pool.raw())
                .await
                .map_err(|_| {
                    unavailable(
                        "PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE",
                        "The native People Payroll organization draft service is unavailable.",
                    )
                })?;
            Ok(())
        })
    }

    fn save_draft<'a>(&'a self, row: SaveRow<'a>) -> DraftFuture<'a, Option<StoredDraft>> {
        let SaveRow {
            id,
            version,
            definition_json,
            base_json,
            discard,
            now_ms,
            ..
        } = row;
        let id = id.to_owned();
        let definition_json = definition_json.to_owned();
        let base_json = base_json.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_SAVE))
                .bind(definition_json.as_str())
                .bind(base_json.as_str())
                .bind(if discard { "discarded" } else { "draft" })
                .bind(now_ms)
                .bind(id.as_str())
                .bind(version)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| {
                    unavailable(
                        "PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE",
                        "The native People Payroll organization draft service is unavailable.",
                    )
                })?;
            Ok(row.as_ref().map(|row| stored_draft(&row_value(row))))
        })
    }

    fn policy_facts<'a>(&'a self, company_id: &'a str) -> DraftFuture<'a, RuleFacts> {
        let company_id = company_id.to_owned();
        Box::pin(async move {
            Ok(RuleFacts {
                policies: fetch_all_values(
                    &self.pool,
                    SQL_GPO_POLICIES,
                    &[Some(company_id.clone())],
                )
                .await?,
                leave: fetch_all_values(
                    &self.pool,
                    SQL_LEAVE_DEFAULTS,
                    &[Some(company_id.clone())],
                )
                .await?,
                assignments: fetch_all_values(
                    &self.pool,
                    SQL_LEAVE_ASSIGNMENTS,
                    &[Some(company_id)],
                )
                .await?,
            })
        })
    }

    fn lifecycle_cases<'a>(&'a self, company_id: &'a str) -> DraftFuture<'a, Vec<Value>> {
        let company_id = company_id.to_owned();
        Box::pin(async move {
            fetch_all_values(&self.pool, SQL_LIFECYCLE_CASES, &[Some(company_id)]).await
        })
    }

    fn pending_positions<'a>(&'a self, company_id: &'a str) -> DraftFuture<'a, Vec<String>> {
        let company_id = company_id.to_owned();
        Box::pin(async move {
            let rows = fetch_all_values(&self.pool, SQL_PENDING, &[Some(company_id)]).await?;
            Ok(rows
                .iter()
                .filter_map(|row| opt_string(row, "position_id"))
                .collect())
        })
    }

    fn reservations<'a>(&'a self, company_id: &'a str) -> DraftFuture<'a, Vec<(String, String)>> {
        let company_id = company_id.to_owned();
        Box::pin(async move {
            let rows = fetch_all_values(&self.pool, SQL_RESERVATIONS, &[Some(company_id)]).await?;
            Ok(rows
                .iter()
                .map(|row| {
                    (
                        opt_string(row, "kind").unwrap_or_default(),
                        opt_string(row, "entity_id").unwrap_or_default(),
                    )
                })
                .collect())
        })
    }

    fn has_leave_default<'a>(
        &'a self,
        company_id: &'a str,
        level_id: Option<&'a str>,
    ) -> DraftFuture<'a, bool> {
        let company_id = company_id.to_owned();
        let level_id = level_id.map(ToOwned::to_owned);
        Box::pin(async move {
            let row = fetch_value(&self.pool, SQL_HAS_LEAVE, &[Some(company_id), level_id]).await?;
            Ok(row.is_some())
        })
    }

    fn insert_department_request<'a>(&'a self, row: DeptRow<'a>) -> DraftFuture<'a, ()> {
        let DeptRow {
            actor,
            draft_id,
            request_id,
            item_key,
            definition_json,
            change_id,
            saved_actor_json,
            effective_at,
            now_ms,
        } = row;
        let actor = actor.clone();
        let draft_id = draft_id.to_owned();
        let request_id = request_id.to_owned();
        let item_key = item_key.to_owned();
        let definition_json = definition_json.to_owned();
        let change_id = change_id.to_owned();
        let saved_actor_json = saved_actor_json.to_owned();
        Box::pin(async move {
            sqlx::query(sqlx::AssertSqlSafe(SQL_DEPT_REQUEST))
                .bind(request_id.as_str())
                .bind(draft_id.as_str())
                .bind(&actor.company_id)
                .bind(serde_json::json!([item_key]).to_string())
                .bind(definition_json.as_str())
                .bind(change_id.as_str())
                .bind(saved_actor_json.as_str())
                .bind(effective_at)
                .bind(now_ms)
                .bind(now_ms)
                .execute(self.pool.raw())
                .await
                .map_err(|_| {
                    unavailable(
                        "PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE",
                        "The native People Payroll organization draft service is unavailable.",
                    )
                })?;
            Ok(())
        })
    }

    fn insert_group_request<'a>(&'a self, row: GroupRow<'a>) -> DraftFuture<'a, ()> {
        let GroupRow {
            actor,
            draft_id,
            request_id,
            item_keys_json,
            definition_json,
            baseline_json,
            dependencies_json,
            state,
            saved_actor_json,
            effective_at,
            now_ms,
        } = row;
        let actor = actor.clone();
        let draft_id = draft_id.to_owned();
        let request_id = request_id.to_owned();
        let item_keys_json = item_keys_json.to_owned();
        let definition_json = definition_json.to_owned();
        let baseline_json = baseline_json.to_owned();
        let dependencies_json = dependencies_json.to_owned();
        let state = state.to_owned();
        let saved_actor_json = saved_actor_json.to_owned();
        Box::pin(async move {
            sqlx::query(sqlx::AssertSqlSafe(SQL_GROUP_REQUEST))
                .bind(request_id.as_str())
                .bind(draft_id.as_str())
                .bind(&actor.company_id)
                .bind(item_keys_json.as_str())
                .bind(definition_json.as_str())
                .bind(baseline_json.as_str())
                .bind(dependencies_json.as_str())
                .bind(state.as_str())
                .bind(saved_actor_json.as_str())
                .bind(effective_at)
                .bind(now_ms)
                .bind(now_ms)
                .execute(self.pool.raw())
                .await
                .map_err(|_| {
                    unavailable(
                        "PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE",
                        "The native People Payroll organization draft service is unavailable.",
                    )
                })?;
            Ok(())
        })
    }

    fn reserve_entity<'a>(
        &'a self,
        actor: &'a DraftActor,
        kind: &'a str,
        entity_id: &'a str,
        request_id: &'a str,
        _now_ms: i64,
    ) -> DraftFuture<'a, ()> {
        let actor = actor.clone();
        let kind = kind.to_owned();
        let entity_id = entity_id.to_owned();
        let request_id = request_id.to_owned();
        Box::pin(async move {
            sqlx::query(sqlx::AssertSqlSafe(SQL_RESERVE))
                .bind(&actor.company_id)
                .bind(kind.as_str())
                .bind(entity_id.as_str())
                .bind(request_id.as_str())
                .execute(self.pool.raw())
                .await
                .map_err(|_| {
                    unavailable(
                        "PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE",
                        "The native People Payroll organization draft service is unavailable.",
                    )
                })?;
            Ok(())
        })
    }

    fn replay_submit<'a>(
        &'a self,
        key: &'a str,
        draft_id: &'a str,
        payload: &'a Value,
    ) -> DraftFuture<'a, Option<Value>> {
        let key = key.to_owned();
        let draft_id = draft_id.to_owned();
        let payload = payload.clone();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY))
                .bind(key.as_str())
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| {
                    unavailable(
                        "PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE",
                        "The native People Payroll organization draft service is unavailable.",
                    )
                })?;
            match row {
                Some(row) => {
                    let expected = row_replay_hash(&row, &draft_id, &payload)?;
                    Ok(Some(row_prior(&row, &draft_id, &expected)?))
                }
                None => Ok(None),
            }
        })
    }

    fn commit_submit<'a>(
        &'a self,
        actor: &'a DraftActor,
        draft_id: &'a str,
        version: i64,
        key: &'a str,
        payload: &'a Value,
        now_ms: i64,
    ) -> DraftFuture<'a, Value> {
        let actor = actor.clone();
        let draft_id = draft_id.to_owned();
        let key = key.to_owned();
        let payload = payload.clone();
        let unit = self.unit();
        Box::pin(async move {
            let hash = submit_hash(&actor, &draft_id, &payload);
            let operation = "organization.draft.submit";
            let result =
                serde_json::json!({"id": draft_id, "version": version + 1, "state": "submitted"});
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let draft_id = draft_id.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    let prior = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY))
                        .bind(key.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable("PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE", "The native People Payroll organization draft service is unavailable.")))?;
                    if let Some(row) = &prior {
                        return Ok(row_prior(row, &draft_id, &hash).map_err(biz)?);
                    }
                    let updated = sqlx::query(sqlx::AssertSqlSafe(SQL_SUBMIT))
                        .bind(now_ms)
                        .bind(draft_id.as_str())
                        .bind(version)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable("PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE", "The native People Payroll organization draft service is unavailable.")))?
                        .rows_affected();
                    if updated != 1 {
                        return Err(biz(super::domain::changed_code(
                            "DRAFT_VERSION_CHANGED",
                            "Reload the latest draft.",
                        )));
                    }
                    let authority = serde_json::json!({
                        "role": "",
                        "assignmentId": actor.assignment_id,
                        "companyId": actor.company_id,
                        "branchId": actor.branch_id,
                        "departmentId": actor.department_id,
                        "userId": actor.user_id,
                    })
                    .to_string();
                    let changed = sqlx::query("INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING")
                        .bind(key.as_str())
                        .bind(operation)
                        .bind(&actor.user_id)
                        .bind(hash.as_str())
                        .bind(draft_id.as_str())
                        .bind(serde_json::to_string(&result).map_err(|_| biz(unavailable("PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE", "The native People Payroll organization draft service is unavailable.")))?)
                        .bind(now_ms)
                        .bind(authority.as_str())
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable("PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE", "The native People Payroll organization draft service is unavailable.")))?
                        .rows_affected();
                    if changed != 1 {
                        return Err(biz(conflict_existing()));
                    }
                    sqlx::query("INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$7,$9,$10) ON CONFLICT(id) DO NOTHING")
                        .bind(format!("org-draft-audit-{key}"))
                        .bind(key.as_str())
                        .bind(&actor.user_id)
                        .bind(&actor.assignment_id)
                        .bind(operation)
                        .bind("organization_draft")
                        .bind(draft_id.as_str())
                        .bind(version + 1)
                        .bind(now_ms)
                        .bind(authority.as_str())
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable("PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE", "The native People Payroll organization draft service is unavailable.")))?;
                    let payload = serde_json::json!({
                        "authority": serde_json::from_str::<Value>(&authority).unwrap_or(Value::Null),
                        "id": draft_id,
                        "state": "submitted",
                        "companyId": actor.company_id,
                        "version": version + 1,
                    })
                    .to_string();
                    sqlx::query("INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING")
                        .bind(format!("org-draft-outbox-{key}"))
                        .bind(key.as_str())
                        .bind(operation)
                        .bind("organization_draft")
                        .bind(draft_id.as_str())
                        .bind(version + 1)
                        .bind(payload)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable("PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE", "The native People Payroll organization draft service is unavailable.")))?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn applied_mapping<'a>(
        &'a self,
        _company_id: &'a str,
        change_id: &'a str,
    ) -> DraftFuture<'a, Option<String>> {
        let change_id = change_id.to_owned();
        Box::pin(async move {
            let row = fetch_value(&self.pool, SQL_APPLIED_MAPPING, &[Some(change_id)]).await?;
            let Some(row) = row else {
                return Ok(None);
            };
            let snapshot_text = opt_string(&row, "snapshot_json").unwrap_or_default();
            let parsed: Value = serde_json::from_str(&snapshot_text).unwrap_or(Value::Null);
            Ok(parsed
                .get("appliedNodeId")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned))
        })
    }
}

impl OrgDataPort for PgOrgDrafts {
    fn data<'a>(&'a self, actor: &'a DraftActor, now_ms: i64) -> DraftFuture<'a, AccessData> {
        let actor = actor.clone();
        Box::pin(async move {
            let snapshot = AccessData {
                people: fetch_all_values(
                    &self.pool,
                    SQL_ROSTER_PEOPLE,
                    &[Some(actor.company_id.clone())],
                )
                .await?,
                positions: fetch_all_values(
                    &self.pool,
                    SQL_ROSTER_POSITIONS,
                    &[Some(actor.company_id.clone())],
                )
                .await?,
                nodes: fetch_all_values(
                    &self.pool,
                    SQL_NODES,
                    &[
                        Some(actor.company_id.clone()),
                        actor.branch_id.clone(),
                        actor.branch_id.clone(),
                        actor.branch_id.clone(),
                        actor.department_id.clone(),
                        actor.department_id.clone(),
                    ],
                )
                .await?,
                levels: fetch_all_values(&self.pool, SQL_LEVELS, &[Some(actor.company_id.clone())])
                    .await?,
            };
            project_access(
                actor.branch_id.as_deref(),
                actor.department_id.as_deref(),
                actor.has("iam.read"),
                actor.has("people.manage"),
                actor.has("organization.manage"),
                snapshot,
                &utc_date_of_ms(now_ms),
            )
        })
    }

    fn local_date<'a>(
        &'a self,
        effective_at: i64,
        timezone: &'a str,
    ) -> DraftFuture<'a, String> {
        let timezone = timezone.to_owned();
        Box::pin(async move {
            let row = sqlx::query(SQL_DRAFT_LOCAL_DATE)
                .bind(effective_at as f64)
                .bind(timezone)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| {
                    unavailable(
                        "PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE",
                        "The native People Payroll organization draft service is unavailable.",
                    )
                })?;
            let row = row.as_ref().map(row_value);
            row.as_ref()
                .and_then(|row| opt_string(row, "local_date"))
                .ok_or_else(|| {
                    unavailable(
                        "PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE",
                        "The native People Payroll organization draft service is unavailable.",
                    )
                })
        })
    }
}

impl RecommendationPort for PgOrgDrafts {
    fn count<'a>(
        &'a self,
        actor: &'a DraftActor,
        definition: &'a Value,
        person: &'a Value,
        prior: &'a Value,
        accept_leave: bool,
        now_ms: i64,
    ) -> DraftFuture<'a, usize> {
        let actor = actor.clone();
        let definition = definition.clone();
        let person = person.clone();
        let prior = prior.clone();
        Box::pin(async move {
            let _ = now_ms;
            if !accept_leave {
                return Ok(0);
            }
            let Some(level_id) = super::domain::field_opt_str(&person, "level_id") else {
                return Ok(0);
            };
            let policy_row = fetch_value(
                &self.pool,
                SQL_LEAVE_POLICY,
                &[Some(actor.company_id.clone()), Some(level_id.clone())],
            )
            .await?;
            let Some(policy_row) = policy_row else {
                return Ok(0);
            };
            let policy = (
                opt_string(&policy_row, "policy_version_id").unwrap_or_default(),
                opt_string(&policy_row, "effective_from").unwrap_or_default(),
            );
            let effective_at = definition
                .get("effectiveAt")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let Some(timezone) = field_str(&definition, "timezone")
                .filter(|value| !value.is_empty())
            else {
                return Err(unavailable(
                    "PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE",
                    "The native People Payroll organization draft service is unavailable.",
                ));
            };
            let start_date =
                <Self as OrgDataPort>::local_date(self, effective_at, &timezone).await?;
            let engagement_id = field_str(&person, "engagement_id").unwrap_or_default();
            let existing_row = fetch_value(
                &self.pool,
                SQL_EXISTING_LEAVE,
                &[
                    Some(actor.company_id.clone()),
                    Some(engagement_id),
                    Some(start_date.clone()),
                ],
            )
            .await?;
            let existing = existing_row.as_ref().map(|row| {
                (
                    opt_string(row, "id").unwrap_or_default(),
                    opt_string(row, "effective_from").unwrap_or_default(),
                    opt_string(row, "effective_to"),
                    opt_string(row, "policy_key").unwrap_or_default(),
                )
            });
            let prior_level = super::domain::field_opt_str(&prior, "level_id");
            let recommendation = super::domain::leave_default_recommendation(
                Some(policy),
                existing,
                prior_level.as_deref(),
                Some(level_id.as_str()),
                &start_date,
            )?;
            Ok(recommendation.map_or(0, |rec| {
                if rec.end_assignment_id.is_some() {
                    2
                } else {
                    1
                }
            }))
        })
    }
}


fn infra() -> TxError {
    biz(unavailable(
        "PEOPLE_PAYROLL_ORG_DRAFTS_UNAVAILABLE",
        "The native People Payroll organization draft service is unavailable.",
    ))
}

fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut index = 0usize;
    for c in sql.chars() {
        if c == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(c);
        }
    }
    out
}

fn bind_values<'q>(
    mut query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    values: &[Value],
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    for value in values {
        query = match value {
            Value::String(text) => match serde_json::from_str::<Value>(text) {
                Ok(parsed @ (Value::Object(_) | Value::Array(_))) => query.bind(parsed),
                _ => query.bind(text.clone()),
            },
            Value::Number(number) => match number.as_i64() {
                Some(value) => query.bind(value),
                None => query.bind(number.as_f64().unwrap_or(0.0)),
            },
            Value::Bool(value) => query.bind(*value),
            Value::Null => query.bind(Option::<String>::None),
            Value::Object(_) | Value::Array(_) => query.bind(value.clone()),
        };
    }
    query
}

async fn fetch_conn(
    connection: &mut PgConnection,
    sql: &str,
    values: &[Value],
) -> Result<Vec<Value>, TxError> {
    let rows = bind_values(sqlx::query(AssertSqlSafe(sql)), values)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| infra())?;
    Ok(rows.iter().map(row_value).collect())
}

async fn fetch_one_conn(
    connection: &mut PgConnection,
    sql: &str,
    values: &[Value],
) -> Result<Option<Value>, TxError> {
    Ok(fetch_conn(connection, sql, values).await?.into_iter().next())
}

async fn exec_conn(
    connection: &mut PgConnection,
    sql: &str,
    values: &[Value],
) -> Result<(), TxError> {
    bind_values(sqlx::query(AssertSqlSafe(sql)), values)
        .execute(&mut *connection)
        .await
        .map_err(|_| infra())?;
    Ok(())
}

async fn exec_workflow(
    connection: &mut PgConnection,
    kind: &str,
    values: Vec<Value>,
) -> Result<(), TxError> {
    let plan = workflow_plan(kind, values).map_err(biz)?;
    bind_values(sqlx::query(AssertSqlSafe(numbered(&plan.sql))), &plan.values)
        .execute(&mut *connection)
        .await
        .map_err(|_| infra())?;
    Ok(())
}

fn normalize_hash_value(value: &Value) -> Value {
    match value {
        Value::String(text) => {
            let bytes = text.as_bytes();
            let midnight = bytes.len() > 19
                && bytes[4] == b'-'
                && bytes[7] == b'-'
                && bytes[10] == b'T'
                && &bytes[11..19] == b"00:00:00";
            if midnight {
                Value::String(text[..10].to_owned())
            } else {
                value.clone()
            }
        }
        Value::Array(items) => Value::Array(items.iter().map(normalize_hash_value).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| (key.clone(), normalize_hash_value(item)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn draft_fail_message(error: &BusinessError) -> &'static str {
    if error.kind == FailureKind::Unavailable {
        "No changes applied. Review this group again."
    } else {
        error.message
    }
}

async fn draft_local_date(
    connection: &mut PgConnection,
    ms: i64,
    timezone: &str,
) -> Result<String, TxError> {
    let row = fetch_one_conn(
        connection,
        SQL_DRAFT_LOCAL_DATE,
        &[serde_json::json!(ms), serde_json::json!(timezone)],
    )
    .await?;
    row.as_ref()
        .and_then(|row| opt_string(row, "local_date"))
        .ok_or_else(infra)
}

struct ClaimedDraft {
    id: String,
    company_id: String,
    draft_id: String,
    change_id: Option<String>,
    definition: Value,
    baseline: Value,
    dependencies: Value,
    actor_json: Value,
    effective_at: i64,
}

fn claimed_draft(row: &Value) -> ClaimedDraft {
    ClaimedDraft {
        id: opt_string(row, "id").unwrap_or_default(),
        company_id: opt_string(row, "company_id").unwrap_or_default(),
        draft_id: opt_string(row, "draft_id").unwrap_or_default(),
        change_id: opt_string(row, "change_id"),
        definition: decode_value(row.get("definition").unwrap_or(&Value::Null)),
        baseline: decode_value(row.get("baseline").unwrap_or(&Value::Null)),
        dependencies: decode_value(row.get("dependencies").unwrap_or(&Value::Null)),
        actor_json: decode_value(row.get("actor_json").unwrap_or(&Value::Null)),
        effective_at: field_i64(row, "effective_at").unwrap_or(0),
    }
}

async fn draft_change_state(
    connection: &mut PgConnection,
    change_id: &str,
    company_id: &str,
) -> Result<Option<String>, TxError> {
    let row = fetch_one_conn(
        connection,
        SQL_DRAFT_CHANGE_STATE,
        &[serde_json::json!(change_id), serde_json::json!(company_id)],
    )
    .await?;
    Ok(row.and_then(|row| opt_string(&row, "state")))
}

async fn draft_applied_mapping(
    connection: &mut PgConnection,
    change_id: &str,
) -> Result<Option<String>, TxError> {
    let row = fetch_one_conn(connection, SQL_APPLIED_MAPPING, &[serde_json::json!(change_id)]).await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let parsed = decode_value(row.get("snapshot_json").unwrap_or(&Value::Null));
    Ok(parsed
        .get("appliedNodeId")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned))
}

async fn draft_access_data(
    connection: &mut PgConnection,
    actor: &DraftActor,
    now: i64,
) -> Result<AccessData, TxError> {
    let branch = actor.branch_id.clone();
    let department = actor.department_id.clone();
    let snapshot = AccessData {
        people: fetch_conn(
            connection,
            SQL_ROSTER_PEOPLE,
            &[serde_json::json!(actor.company_id.as_str())],
        )
        .await?,
        positions: fetch_conn(
            connection,
            SQL_ROSTER_POSITIONS,
            &[serde_json::json!(actor.company_id.as_str())],
        )
        .await?,
        nodes: fetch_conn(
            connection,
            SQL_NODES,
            &[
                serde_json::json!(actor.company_id.as_str()),
                serde_json::json!(branch.as_deref()),
                serde_json::json!(branch.as_deref()),
                serde_json::json!(branch.as_deref()),
                serde_json::json!(department.as_deref()),
                serde_json::json!(department.as_deref()),
            ],
        )
        .await?,
        levels: fetch_conn(
            connection,
            SQL_LEVELS,
            &[serde_json::json!(actor.company_id.as_str())],
        )
        .await?,
    };
    project_access(
        actor.branch_id.as_deref(),
        actor.department_id.as_deref(),
        actor.has("iam.read"),
        actor.has("people.manage"),
        actor.has("organization.manage"),
        snapshot,
        &utc_date_of_ms(now),
    )
    .map_err(biz)
}

async fn draft_policies_and_leave(
    connection: &mut PgConnection,
    company_id: &str,
    definition: &Value,
    data: &AccessData,
) -> Result<RuleFacts, TxError> {
    let keys = relevant(data, definition);
    let assignments = fetch_conn(
        connection,
        SQL_LEAVE_ASSIGNMENTS,
        &[serde_json::json!(company_id)],
    )
    .await?;
    Ok(RuleFacts {
        policies: fetch_conn(connection, SQL_GPO_POLICIES, &[serde_json::json!(company_id)]).await?,
        leave: fetch_conn(connection, SQL_LEAVE_DEFAULTS, &[serde_json::json!(company_id)]).await?,
        assignments: assignments
            .into_iter()
            .filter(|row| {
                let engagement_id = field_str(row, "engagement_id").unwrap_or_default();
                keys.people.contains(&engagement_id) && take_leave(definition, &engagement_id)
            })
            .collect(),
    })
}

async fn draft_apply_person(
    connection: &mut PgConnection,
    claimed: &ClaimedDraft,
    actor: &DraftActor,
    definition: &Value,
    person: &Value,
    before: &Value,
    now: i64,
) -> Result<(), TxError> {
    let engagement_id = field_str(person, "engagement_id").unwrap_or_default();
    let company_id = claimed.company_id.as_str();
    exec_conn(
        connection,
        SQL_PEOPLE_DRAFT_ENGAGEMENT,
        &[
            serde_json::json!(field_opt_str(person, "position_id")),
            serde_json::json!(field_opt_str(person, "branch_id")),
            serde_json::json!(field_opt_str(person, "department_id")),
            serde_json::json!(field_opt_str(person, "level_id")),
            serde_json::json!(field_opt_str(person, "manager_person_id")),
            serde_json::json!(field_opt_str(person, "job_title")),
            serde_json::json!(now),
            serde_json::json!(company_id),
            serde_json::json!(engagement_id.as_str()),
        ],
    )
    .await?;
    exec_conn(
        connection,
        SQL_PEOPLE_DRAFT_EMPLOYEE,
        &[
            serde_json::json!(field_opt_str(person, "branch_id")),
            serde_json::json!(field_opt_str(person, "department_id")),
            serde_json::json!(company_id),
            serde_json::json!(field_opt_str(person, "person_id")),
        ],
    )
    .await?;
    let mut after = person_placement(person);
    if let Some(map) = after.as_object_mut() {
        map.insert("effectiveAt".to_owned(), serde_json::json!(claimed.effective_at));
    }
    let reason = field_str(definition, "reason").unwrap_or_default();
    exec_conn(
        connection,
        SQL_PEOPLE_DRAFT_HISTORY,
        &[
            serde_json::json!(format!("history-{}-{}", claimed.id, engagement_id)),
            serde_json::json!(company_id),
            serde_json::json!(engagement_id.as_str()),
            serde_json::json!(serde_json::to_string(&person_placement(before)).map_err(|_| infra())?),
            serde_json::json!(serde_json::to_string(&after).map_err(|_| infra())?),
            serde_json::json!(actor.user_id.as_str()),
            serde_json::json!(reason.as_str()),
            serde_json::json!(claimed.id.as_str()),
            serde_json::json!(now),
        ],
    )
    .await?;
    if field_opt_str(before, "level_id") != field_opt_str(person, "level_id") {
        exec_conn(
            connection,
            SQL_STAFF_LEVEL_HISTORY_INSERT,
            &[
                serde_json::json!(format!("level-{}-{}", claimed.id, engagement_id)),
                serde_json::json!(engagement_id.as_str()),
                serde_json::json!(field_opt_str(before, "level_id")),
                serde_json::json!(field_opt_str(person, "level_id")),
                serde_json::json!(actor.user_id.as_str()),
                serde_json::json!(reason.as_str()),
                serde_json::json!(claimed.id.as_str()),
                serde_json::json!(now),
            ],
        )
        .await?;
    }
    Ok(())
}

async fn draft_recommend_leave(
    connection: &mut PgConnection,
    claimed: &ClaimedDraft,
    actor: &DraftActor,
    person: &Value,
    before: &Value,
    accept_leave: bool,
    local_date: &str,
    now: i64,
) -> Result<(), TxError> {
    if !accept_leave {
        return Ok(());
    }
    let Some(level_id) = field_opt_str(person, "level_id") else {
        return Ok(());
    };
    let engagement_id = field_str(person, "engagement_id").unwrap_or_default();
    let policy_row = fetch_one_conn(
        connection,
        SQL_LEAVE_POLICY,
        &[
            serde_json::json!(claimed.company_id.as_str()),
            serde_json::json!(level_id.as_str()),
        ],
    )
    .await?;
    let Some(policy_row) = policy_row else {
        return Ok(());
    };
    let policy = (
        opt_string(&policy_row, "policy_version_id").unwrap_or_default(),
        opt_string(&policy_row, "effective_from").unwrap_or_default(),
    );
    let existing_row = fetch_one_conn(
        connection,
        SQL_EXISTING_LEAVE,
        &[
            serde_json::json!(claimed.company_id.as_str()),
            serde_json::json!(engagement_id.as_str()),
            serde_json::json!(local_date),
        ],
    )
    .await?;
    let existing = existing_row.as_ref().map(|row| {
        (
            opt_string(row, "id").unwrap_or_default(),
            opt_string(row, "effective_from").unwrap_or_default(),
            opt_string(row, "effective_to"),
            opt_string(row, "policy_key").unwrap_or_default(),
        )
    });
    let prior_level = field_opt_str(before, "level_id");
    let recommendation = leave_default_recommendation(
        Some(policy),
        existing,
        prior_level.as_deref(),
        Some(level_id.as_str()),
        local_date,
    )
    .map_err(biz)?;
    let Some(recommendation) = recommendation else {
        return Ok(());
    };
    if let Some(end_assignment_id) = &recommendation.end_assignment_id {
        exec_conn(
            connection,
            SQL_LEAVE_END_ASSIGNMENT,
            &[
                serde_json::json!(recommendation.end.as_str()),
                serde_json::json!(end_assignment_id.as_str()),
            ],
        )
        .await?;
    }
    exec_conn(
        connection,
        SQL_LEAVE_INSERT_ASSIGNMENT,
        &[
            serde_json::json!(format!("leave-default-{}-{}", claimed.id, engagement_id)),
            serde_json::json!(claimed.company_id.as_str()),
            serde_json::json!(engagement_id.as_str()),
            serde_json::json!(recommendation.policy_version_id.as_str()),
            serde_json::json!(recommendation.effective.as_str()),
            serde_json::json!(actor.user_id.as_str()),
            serde_json::json!(now),
        ],
    )
    .await?;
    Ok(())
}

async fn drain_claimed(
    connection: &mut PgConnection,
    request_id: &str,
    now: i64,
) -> Result<bool, TxError> {
    let advisory = fetch_one_conn(connection, SQL_DRAFT_CLAIM_ADVISORY, &[]).await?;
    if advisory.and_then(|row| row.get("acquired").cloned()) != Some(Value::Bool(true)) {
        return Ok(false);
    }
    let claimed_row = fetch_one_conn(
        connection,
        SQL_DRAFT_CLAIM_REQUEST,
        &[serde_json::json!(request_id)],
    )
    .await?;
    let Some(claimed_row) = claimed_row else {
        return Ok(false);
    };
    let claimed = claimed_draft(&claimed_row);
    if let Some(change_id) = &claimed.change_id {
        let state = draft_change_state(connection, change_id, &claimed.company_id).await?;
        if state.as_deref() == Some("applied") {
            exec_conn(
                connection,
                SQL_DRAFT_REQUEST_APPLIED,
                &[
                    serde_json::json!(now),
                    serde_json::json!(now),
                    serde_json::json!(claimed.id.as_str()),
                ],
            )
            .await?;
            return Ok(true);
        }
        if state.is_none() || matches!(state.as_deref(), Some("rejected" | "cancelled")) {
            return Err(biz(changed(
                "The department move was rejected or cancelled.".to_owned(),
            )));
        }
        return Ok(false);
    }
    let mut mappings: Vec<Mapping> = Vec::new();
    let dependencies = claimed.dependencies.as_array().cloned().unwrap_or_default();
    for dependency in &dependencies {
        let change_id = field_str(dependency, "changeId").unwrap_or_default();
        let state = draft_change_state(connection, &change_id, &claimed.company_id).await?;
        if state.is_none() || matches!(state.as_deref(), Some("rejected" | "cancelled")) {
            return Err(biz(changed(
                "A required department move was rejected. Review these related changes.".to_owned(),
            )));
        }
        if state.as_deref() != Some("applied") {
            return Ok(false);
        }
        let Some(new_id) = draft_applied_mapping(connection, &change_id).await? else {
            return Err(biz(changed(
                "Approved department mapping is unavailable.".to_owned(),
            )));
        };
        mappings.push(Mapping {
            old_id: field_str(dependency, "oldId").unwrap_or_default(),
            new_id,
            branch_id: field_str(dependency, "branchId").unwrap_or_default(),
        });
    }
    if claimed.effective_at > now {
        exec_conn(
            connection,
            SQL_DRAFT_REQUEST_SCHEDULED,
            &[serde_json::json!(now), serde_json::json!(claimed.id.as_str())],
        )
        .await?;
        return Ok(false);
    }
    let actor = saved_actor(&claimed.actor_json, &claimed.company_id);
    let valid = fetch_one_conn(
        connection,
        SQL_DRAFT_ASSIGNMENT_VALID,
        &[
            serde_json::json!(actor.assignment_id.as_str()),
            serde_json::json!(claimed.company_id.as_str()),
            serde_json::json!(actor.user_id.as_str()),
            serde_json::json!(now),
            serde_json::json!(now),
        ],
    )
    .await?;
    if valid.is_none() {
        return Err(biz(changed("The authorizing HR role changed.".to_owned())));
    }
    let definition = remap_definition(&claimed.definition, &mappings);
    let data = draft_access_data(connection, &actor, now).await?;
    let rules = draft_policies_and_leave(connection, &claimed.company_id, &definition, &data).await?;
    let baseline_snapshot = claimed.baseline.get("snapshot").cloned().unwrap_or(Value::Null);
    let baseline_rules = claimed.baseline.get("rules").cloned().unwrap_or(Value::Null);
    if hash_value(&normalize_hash_value(&snapshot(&data, &definition)))
        != hash_value(&normalize_hash_value(&remap_snapshot(&baseline_snapshot, &mappings)))
        || hash_value(&normalize_hash_value(&rules.to_value()))
            != hash_value(&normalize_hash_value(&baseline_rules))
    {
        return Err(biz(changed(
            "The reviewed organization or policy defaults changed. Review this group again.".to_owned(),
        )));
    }
    let Some(timezone) = field_str(&definition, "timezone").filter(|value| !value.is_empty()) else {
        return Err(infra());
    };
    let effective_at = definition
        .get("effectiveAt")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let blocker_date = draft_local_date(connection, effective_at, &timezone).await?;
    let blockers = draft_graph_blockers(&data, &definition, &blocker_date);
    if !blockers.is_empty() {
        return Err(biz(changed(blockers.join(" "))));
    }
    let projected = project_organization(&data, &definition);
    let people = changed_people(&data, &projected);
    let local_date = draft_local_date(connection, claimed.effective_at, &timezone).await?;
    exec_conn(
        connection,
        SQL_DRAFT_SET_PAYROLL_DATE,
        &[serde_json::json!(local_date.as_str())],
    )
    .await?;
    let items = definition.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
    for item in &items {
        if field_str(item, "kind").as_deref() != Some("position") {
            continue;
        }
        let item_id = field_str(item, "id").unwrap_or_default();
        let position = projected
            .positions
            .iter()
            .find(|row| field_str(row, "id").as_deref() == Some(item_id.as_str()))
            .ok_or_else(infra)?;
        exec_conn(
            connection,
            SQL_DRAFT_POSITION_APPLY,
            &[
                serde_json::json!(field_opt_str(position, "branch_id")),
                serde_json::json!(field_opt_str(position, "department_id")),
                serde_json::json!(field_opt_str(position, "level_id")),
                serde_json::json!(field_opt_str(position, "reports_to_position_id")),
                serde_json::json!(now),
                serde_json::json!(claimed.company_id.as_str()),
                serde_json::json!(item_id.as_str()),
            ],
        )
        .await?;
    }
    for person in &people {
        let engagement_id = field_str(person, "engagement_id").unwrap_or_default();
        let before = data
            .people
            .iter()
            .find(|row| field_str(row, "engagement_id").as_deref() == Some(engagement_id.as_str()))
            .ok_or_else(infra)?;
        draft_apply_person(connection, &claimed, &actor, &definition, person, before, now).await?;
        let accept_leave = take_leave(&definition, &engagement_id);
        draft_recommend_leave(
            connection,
            &claimed,
            &actor,
            person,
            before,
            accept_leave,
            &local_date,
            now,
        )
        .await?;
    }
    exec_conn(
        connection,
        SQL_DRAFT_REQUEST_APPLIED,
        &[
            serde_json::json!(now),
            serde_json::json!(now),
            serde_json::json!(claimed.id.as_str()),
        ],
    )
    .await?;
    exec_conn(
        connection,
        SQL_DRAFT_RESERVATION_DELETE,
        &[serde_json::json!(claimed.id.as_str())],
    )
    .await?;
    let reason = field_str(&definition, "reason").unwrap_or_default();
    exec_workflow(
        connection,
        ORG_DRAFT_AUDIT,
        vec![
            serde_json::json!(format!("audit-{}", claimed.id)),
            serde_json::json!(claimed.id.as_str()),
            serde_json::json!(actor.user_id.as_str()),
            serde_json::json!(actor.assignment_id.as_str()),
            serde_json::json!(claimed.id.as_str()),
            serde_json::json!(reason.as_str()),
            serde_json::json!(now),
        ],
    )
    .await?;
    exec_workflow(
        connection,
        ORG_DRAFT_OUTBOX,
        vec![
            serde_json::json!(format!("event-{}", claimed.id)),
            serde_json::json!(claimed.id.as_str()),
            serde_json::json!(claimed.id.as_str()),
            serde_json::json!({
                "companyId": claimed.company_id.as_str(),
                "draftId": claimed.draft_id.as_str(),
                "affectedCount": people.len() as i64,
                "state": "applied",
            }),
            serde_json::json!(now),
        ],
    )
    .await?;
    Ok(true)
}

async fn flush_finance(
    connection: &mut PgConnection,
    finance: &Arc<dyn LifecycleFinanceFlushPort<TxError>>,
) -> Result<(), TxError> {
    finance.flush(connection).await
}

async fn fail_draft_group(
    pool: DatabasePool,
    id: &str,
    message: &str,
    now: i64,
    finance: &Arc<dyn LifecycleFinanceFlushPort<TxError>>,
) -> Result<(), BusinessError> {
    let id = id.to_owned();
    let message = message.to_owned();
    let finance = finance.clone();
    PgUnitOfWork::new(pool)
        .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let id = id.clone();
            let message = message.clone();
            let finance = finance.clone();
            Box::pin(async move {
                lock_holding_purchase_read_sources(&mut *connection)
                    .await
                    .map_err(|_| infra())?;
                exec_conn(
                    connection,
                    SQL_DRAFT_REQUEST_NEEDS_REVIEW,
                    &[
                        serde_json::json!(message.as_str()),
                        serde_json::json!(now),
                        serde_json::json!(id.as_str()),
                    ],
                )
                .await?;
                exec_conn(
                    connection,
                    SQL_DRAFT_RESERVATION_DELETE,
                    &[serde_json::json!(id.as_str())],
                )
                .await?;
                flush_finance(&mut *connection, &finance).await?;
                Ok(())
            })
        })
        .await
        .map_err(map_tx)
}

pub async fn drain_organization_drafts(
    pool: DatabasePool,
    now: i64,
    finance: Arc<dyn LifecycleFinanceFlushPort<TxError>>,
) -> Result<u32, BusinessError> {
    let selected = fetch_all_values(&pool, SQL_DRAFT_SCHEDULED, &[]).await?;
    let mut processed = 0u32;
    for row in &selected {
        let id = opt_string(row, "id").unwrap_or_default();
        if id.is_empty() {
            continue;
        }
        let request_id = id.clone();
        let finance = finance.clone();
        let fail_finance = finance.clone();
        let result = PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let request_id = request_id.clone();
                let finance = finance.clone();
                Box::pin(async move {
                    lock_holding_purchase_read_sources(&mut *connection)
                        .await
                        .map_err(|_| infra())?;
                    let outcome = drain_claimed(connection, &request_id, now).await?;
                    flush_finance(&mut *connection, &finance).await?;
                    Ok(outcome)
                })
            })
            .await;
        match result {
            Ok(true) => processed += 1,
            Ok(false) => {}
            Err(error) => {
                let business = map_tx(error);
                let message = draft_fail_message(&business);
                fail_draft_group(pool.clone(), &id, message, now, &fail_finance).await?;
            }
        }
    }
    Ok(processed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_hash_normalizes_midnight_datetimes() {
        assert_eq!(
            normalize_hash_value(&serde_json::json!({"d": "2026-01-01T00:00:00.000Z"})),
            serde_json::json!({"d": "2026-01-01"})
        );
        assert_eq!(
            normalize_hash_value(&serde_json::json!({"d": "2026-01-01T09:30:00.000Z"})),
            serde_json::json!({"d": "2026-01-01T09:30:00.000Z"})
        );
    }

    #[test]
    fn draft_fail_message_hides_infrastructure_detail() {
        assert_eq!(
            draft_fail_message(&unavailable("X", "hidden")),
            "No changes applied. Review this group again."
        );
        assert_eq!(
            draft_fail_message(&changed("Review this group".to_owned())),
            "Review this group"
        );
    }

    #[test]
    fn statements_keep_retained_shape() {
        assert!(SQL_OPEN.contains("ON CONFLICT(company_id,owner_id)"));
        assert!(SQL_SAVE.contains("RETURNING *"));
        assert!(SQL_SUBMIT.contains("state='draft' AND version="));
        assert!(SQL_ROSTER_PEOPLE.contains("e.worker_type='employee'"));
        assert!(SQL_REPLAY.contains("operation,actor_id,record_id,request_hash"));
        assert!(SQL_REPLAY.contains("authority_json"));
        assert_eq!(ALL_STATEMENTS.len(), 12);
    }

    #[test]
    fn replay_binds_persisted_authority_before_decoding() {
        let draft_id = "org-draft-9f1c2a4e-0000-4000-8000-000000000001";
        let payload = serde_json::json!({"version": 2, "token": "tok-1"});
        let authority =
            serde_json::json!({"userId": "user-1", "assignmentId": "asg-1", "companyId": "co-1"});
        let stored = replay_hash(&authority, "user-1", draft_id, &payload).unwrap();
        let raw = Some(
            serde_json::json!({"id": draft_id, "version": 3, "state": "submitted"}).to_string(),
        );
        let valid = prior_result(
            "organization.draft.submit",
            draft_id,
            &stored,
            &stored,
            raw.clone(),
            draft_id,
        )
        .unwrap();
        assert_eq!(valid["id"].as_str(), Some(draft_id));
        let foreign_authority =
            serde_json::json!({"userId": "user-1", "assignmentId": "asg-1", "companyId": "co-2"});
        let foreign_hash = replay_hash(&foreign_authority, "user-1", draft_id, &payload).unwrap();
        for result in [
            prior_result(
                "people.other",
                draft_id,
                &stored,
                &stored,
                raw.clone(),
                draft_id,
            ),
            prior_result(
                "organization.draft.submit",
                "org-draft-other",
                &stored,
                &stored,
                raw.clone(),
                draft_id,
            ),
            prior_result(
                "organization.draft.submit",
                draft_id,
                &foreign_hash,
                &stored,
                raw.clone(),
                draft_id,
            ),
            prior_result(
                "organization.draft.submit",
                draft_id,
                &stored,
                &foreign_hash,
                raw.clone(),
                draft_id,
            ),
        ] {
            assert_eq!(result.unwrap_err().code, "IDEMPOTENCY_CONFLICT");
        }
        assert_eq!(
            replay_hash(&authority, "user-2", draft_id, &payload).unwrap_err().code,
            "IDEMPOTENCY_CONFLICT"
        );
        let wrong_payload = serde_json::json!({"version": 3, "token": "tok-1"});
        assert_ne!(
            replay_hash(&authority, "user-1", draft_id, &wrong_payload).unwrap(),
            stored
        );
        let wrong_result = Some(
            r#"{"id":"org-draft-other","version":3,"state":"submitted"}"#.to_owned(),
        );
        assert_eq!(
            prior_result(
                "organization.draft.submit",
                draft_id,
                &stored,
                &stored,
                wrong_result,
                draft_id,
            )
            .unwrap_err()
            .code,
            "IDEMPOTENCY_CONFLICT"
        );
    }
}
