//! sqlx execution for the organization draft writes: retained
//! statement texts (`organization_owner_write` registry draft
//! family, people-payroll lifecycle-cases/leave-assignment reads,
//! roster/access reads, staff-default recommendation reads;
//! `?` renumbered to `$n`) and one-transaction units closing
//! with the workflow ledger for submit. Draft reads decode the
//! jsonb definition/base snapshot exactly as retained.

use super::application::{
    DeptRow, DraftFuture, DraftStore, GroupRow, OrgDataPort, RecommendationPort, RequestRow,
    RuleFacts, SaveRow, StoredDraft,
};
use super::domain::{
    AccessData, DraftActor, canonical, decode_value, err, field_i64, field_str, project_access,
    sha256_hex, unavailable, utc_date_of_ms,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Column, Row};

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
            let start_date = utc_date_of_ms(effective_at);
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

#[cfg(test)]
mod tests {
    use super::*;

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
