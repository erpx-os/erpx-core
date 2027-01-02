//! Postgres owner backend for the native daily-plan route.
//!
//! Read/write SQL is the exact `wp_daily_plan_read` / `wp_daily_plan_write`
//! text from the work-projection owner registry (version-guarded upsert
//! into `staff_daily_plans`). The authorized-work snapshot stays a
//! composition port ([`DailyPlanSnapshotSource`], the TS `workSnapshot`);
//! this crate never invents visibility from other owners' tables.
//!
//! Replay: the TS layer replayed the raw Idempotency-Key through the
//! workflow ledger (full `WorkContext` fingerprint). Here the receipt is
//! keyed `wp-daily-plan:{key}` with a SHA-256 fingerprint over
//! `{actor, companyId, operation, recordId, input}` and the
//! `{date, version}` result, written with receipt/audit/outbox in the
//! same transaction as the upsert (owner-write ledger shape). Legacy
//! raw-key workflow receipts are also replayed: the historical actor is
//! rebuilt from the stamped authority and the workflow fingerprint is
//! verified before the stored result is returned.
use crate::adapters::command_ledger;
use crate::adapters::daily_plan_http::{
    DailyPlanActor, DailyPlanBackend, DailyPlanFuture, DailyPlanReadRequest, DailyPlanSaveRequest,
};
use crate::adapters::http_ingress::{request_invalid, unique_header};
use crate::domain::daily_plan::{
    DAILY_PLAN_READ_SQL, DAILY_PLAN_WRITE_SQL, PlanRow, PlanSave, WorkSnapshot, assemble_read,
    checked_stored_items, parse_plan_save, record_id,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row as _};
use std::sync::Arc;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");

pub type DailyPlanSnapshotFuture<'a, T> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Composition-supplied authorized work snapshot (TS `workSnapshot`).
pub trait DailyPlanSnapshotSource: Send + Sync {
    fn snapshot<'a>(
        &'a self,
        actor: &'a DailyPlanActor,
    ) -> DailyPlanSnapshotFuture<'a, WorkSnapshot>;
}

fn unavailable(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, "DAILY_PLAN_UNAVAILABLE", message)
}

pub fn daily_plan_actor(headers: &HeaderMap) -> Result<DailyPlanActor, BusinessError> {
    let company_id = unique_header(headers, CONTEXT_COMPANY)?
        .filter(|v| !v.is_empty())
        .ok_or_else(request_invalid)?
        .to_owned();
    let user_id = unique_header(headers, CONTEXT_USER)?
        .filter(|v| !v.is_empty())
        .ok_or_else(request_invalid)?
        .to_owned();
    Ok(DailyPlanActor {
        company_id,
        user_id,
        assignment_id: unique_header(headers, CONTEXT_ASSIGNMENT)?.map(str::to_owned),
        branch_id: unique_header(headers, CONTEXT_BRANCH)?.map(str::to_owned),
        department_id: unique_header(headers, CONTEXT_DEPARTMENT)?.map(str::to_owned),
    })
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

fn fingerprint(
    actor: &DailyPlanActor,
    record: &str,
    save: &crate::domain::daily_plan::PlanSave,
) -> String {
    let payload = json!({
        "actor": actor.user_id,
        "companyId": actor.company_id,
        "operation": "daily.plan.save",
        "recordId": record,
        "input": serde_json::to_value(save).unwrap_or(Value::Null),
    });
    let bytes = serde_json::to_vec(&payload).unwrap_or_default();
    let digest = Sha256::digest(&bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn json_text(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn save_input_text(save: &PlanSave) -> String {
    fn int_or_null(value: Option<i64>) -> String {
        value
            .map(|value| value.to_string())
            .unwrap_or_else(|| "null".to_owned())
    }
    let mut out = String::from("{\"date\":");
    out.push_str(&json_text(&save.date));
    out.push_str(",\"expectedVersion\":");
    out.push_str(&save.expected_version.to_string());
    out.push_str(",\"items\":[");
    for (index, item) in save.items.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str("{\"type\":");
        out.push_str(&json_text(&item.item_type));
        out.push_str(",\"id\":");
        out.push_str(&json_text(&item.id));
        out.push_str(",\"variant\":");
        out.push_str(&json_text(&item.variant));
        out.push_str(",\"startMinute\":");
        out.push_str(&int_or_null(item.start_minute));
        out.push_str(",\"plannedMinutes\":");
        out.push_str(&int_or_null(item.planned_minutes));
        out.push_str(",\"sourceUpdatedAt\":");
        out.push_str(&item.source_updated_at.to_string());
        out.push('}');
    }
    out.push_str("]}");
    out
}

enum Tri {
    Omitted,
    Null,
    Value(String),
}

struct LegacyActor {
    assignment_id: String,
    role: String,
    company_id: String,
    branch_id: Tri,
    department_id: Tri,
    session_id: String,
    revision: i64,
    assignment_version: i64,
}

#[derive(Clone, Copy)]
struct LegacyReceipt<'a> {
    operation: &'a str,
    actor_id: &'a str,
    record_id: &'a str,
    request_hash: &'a str,
    result_json: Option<&'a str>,
    authority_json: Option<&'a str>,
}

fn key_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn receipt_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "COLLABORATION_RECEIPT_INVALID",
        "The stored receipt is unavailable.",
    )
}

fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 200
        && !value.chars().any(char::is_control)
}

fn tri_field(value: &Value, key: &str) -> Option<Tri> {
    match value.get(key) {
        None => Some(Tri::Omitted),
        Some(Value::Null) => Some(Tri::Null),
        Some(Value::String(text)) => Some(Tri::Value(text.clone())),
        Some(_) => None,
    }
}

fn int_field(value: &Value, key: &str) -> Option<i64> {
    let number = value.get(key)?;
    number.as_i64().or_else(|| {
        number
            .as_f64()
            .filter(|f| f.fract() == 0.0)
            .map(|f| f as i64)
    })
}

fn legacy_actor(authority_json: Option<&str>) -> Option<LegacyActor> {
    let value: Value = serde_json::from_str(authority_json?).ok()?;
    let object = value.as_object()?;
    let get = |key: &str| object.get(key).and_then(Value::as_str);
    let scope_kind = get("scopeKind")?;
    if !matches!(scope_kind, "platform" | "holding" | "branch" | "department") {
        return None;
    }
    match object.get("scopeNodeId") {
        None | Some(Value::Null) | Some(Value::String(_)) => {}
        Some(_) => return None,
    }
    let assignment_id = get("assignmentId")?;
    let company_id = get("companyId")?;
    if !valid_identifier(assignment_id) || !valid_identifier(company_id) {
        return None;
    }
    Some(LegacyActor {
        assignment_id: assignment_id.to_owned(),
        role: get("role")?.to_owned(),
        company_id: company_id.to_owned(),
        branch_id: tri_field(&value, "branchId")?,
        department_id: tri_field(&value, "departmentId")?,
        session_id: get("sessionId")?.to_owned(),
        revision: int_field(&value, "revision")?,
        assignment_version: int_field(&value, "assignmentVersion")?,
    })
}

fn workflow_fingerprint(
    actor: &LegacyActor,
    user_id: &str,
    record: &str,
    save: &PlanSave,
) -> String {
    let mut out = String::from("{\"actor\":");
    out.push_str(&json_text(user_id));
    out.push_str(",\"assignment\":");
    out.push_str(&json_text(&actor.assignment_id));
    out.push_str(",\"role\":");
    out.push_str(&json_text(&actor.role));
    out.push_str(",\"authority\":{\"sessionId\":");
    out.push_str(&json_text(&actor.session_id));
    out.push_str(",\"revision\":");
    out.push_str(&actor.revision.to_string());
    out.push_str(",\"assignmentVersion\":");
    out.push_str(&actor.assignment_version.to_string());
    out.push_str("},\"company\":");
    out.push_str(&json_text(&actor.company_id));
    match &actor.branch_id {
        Tri::Omitted => {}
        Tri::Null => out.push_str(",\"branch\":null"),
        Tri::Value(text) => {
            out.push_str(",\"branch\":");
            out.push_str(&json_text(text));
        }
    }
    match &actor.department_id {
        Tri::Omitted => {}
        Tri::Null => out.push_str(",\"department\":null"),
        Tri::Value(text) => {
            out.push_str(",\"department\":");
            out.push_str(&json_text(text));
        }
    }
    out.push_str(",\"operation\":\"daily.plan.save\",\"recordId\":");
    out.push_str(&json_text(record));
    out.push_str(",\"input\":");
    out.push_str(&save_input_text(save));
    out.push('}');
    let digest = Sha256::digest(out.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn legacy_replay(
    receipt: &LegacyReceipt<'_>,
    company_id: &str,
    user_id: &str,
    record_id: &str,
    save: &PlanSave,
) -> Result<Value, BusinessError> {
    if receipt.operation != "daily.plan.save"
        || receipt.actor_id != user_id
        || receipt.record_id != record_id
    {
        return Err(key_conflict());
    }
    let actor = legacy_actor(receipt.authority_json).ok_or_else(key_conflict)?;
    if actor.company_id != company_id {
        return Err(key_conflict());
    }
    if actor.role.is_empty()
        || actor.role.chars().count() > 128
        || actor.role.chars().any(char::is_control)
        || actor.session_id.is_empty()
        || !(1..=9_007_199_254_740_991).contains(&actor.revision)
        || !(1..=9_007_199_254_740_991).contains(&actor.assignment_version)
    {
        return Err(BusinessError::invalid(
            "COMMAND_ACTOR_INVALID",
            "A current trusted command actor is required.",
        ));
    }
    if receipt.request_hash != workflow_fingerprint(&actor, user_id, record_id, save) {
        return Err(key_conflict());
    }
    let raw = receipt.result_json.ok_or_else(receipt_invalid)?;
    let result: Value = serde_json::from_str(raw).map_err(|_| receipt_invalid())?;
    if result.get("date").and_then(Value::as_str).is_none()
        || result.get("version").and_then(Value::as_i64).is_none()
    {
        return Err(receipt_invalid());
    }
    Ok(result)
}

async fn legacy_replay_row(
    connection: &mut PgConnection,
    key: &str,
    company_id: &str,
    user_id: &str,
    record_id: &str,
    save: &PlanSave,
) -> Result<Option<Value>, PgTransactionError<BusinessError>> {
    let row = sqlx::query(
        "SELECT operation,actor_id,record_id,request_hash,result_json,authority_json FROM command_receipts WHERE command_id=$1 FOR SHARE",
    )
    .bind(key)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let operation: String = row.try_get(0)?;
    let actor_id: String = row.try_get(1)?;
    let record: String = row.try_get(2)?;
    let request_hash: String = row.try_get(3)?;
    let result_json: Option<String> = row.try_get(4)?;
    let authority_json: Option<String> = row.try_get(5)?;
    let receipt = LegacyReceipt {
        operation: &operation,
        actor_id: &actor_id,
        record_id: &record,
        request_hash: &request_hash,
        result_json: result_json.as_deref(),
        authority_json: authority_json.as_deref(),
    };
    legacy_replay(&receipt, company_id, user_id, record_id, save)
        .map(Some)
        .map_err(PgTransactionError::Business)
}

pub struct PgDailyPlanBackend {
    pool: DatabasePool,
    snapshots: Arc<dyn DailyPlanSnapshotSource>,
}

impl PgDailyPlanBackend {
    pub fn new(pool: DatabasePool, snapshots: Arc<dyn DailyPlanSnapshotSource>) -> Self {
        Self { pool, snapshots }
    }

    async fn read_row(
        &self,
        actor: &DailyPlanActor,
        date: &str,
    ) -> Result<Option<PlanRow>, BusinessError> {
        let row = sqlx::query(DAILY_PLAN_READ_SQL)
            .bind(&actor.company_id)
            .bind(&actor.user_id)
            .bind(date)
            .fetch_optional(self.pool.raw())
            .await
            .map_err(|_| unavailable("The daily plan could not be read."))?;
        row.map(|r| {
            Ok(PlanRow {
                items_json: r
                    .try_get::<Option<String>, _>("items_json")
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| "[]".into()),
                version: r.try_get::<i64, _>("version").unwrap_or(0),
            })
        })
        .transpose()
    }
}

impl DailyPlanBackend for PgDailyPlanBackend {
    fn read<'a>(&'a self, request: DailyPlanReadRequest<'a>) -> DailyPlanFuture<'a, Value> {
        Box::pin(async move {
            let actor = daily_plan_actor(request.headers)?;
            let snapshot = self.snapshots.snapshot(&actor).await?;
            let row = self.read_row(&actor, request.date).await?;
            assemble_read(
                request.date,
                &actor.company_id,
                &actor.user_id,
                row.as_ref(),
                &snapshot,
            )
        })
    }

    fn save<'a>(&'a self, request: DailyPlanSaveRequest<'a>) -> DailyPlanFuture<'a, Value> {
        Box::pin(async move {
            let actor = daily_plan_actor(request.headers)?;
            let save = parse_plan_save(&request.input)?;
            let record = record_id(&actor.company_id, &actor.user_id, &save.date);
            let receipt_id = format!("wp-daily-plan:{}", request.key);
            let hash = fingerprint(&actor, &record, &save);
            let snapshot = self.snapshots.snapshot(&actor).await?;
            let unit = PgUnitOfWork::new(self.pool.clone());
            let (company, user, assignment, branch, department, key) = (
                actor.company_id.clone(),
                actor.user_id.clone(),
                actor.assignment_id.clone(),
                actor.branch_id.clone(),
                actor.department_id.clone(),
                request.key.to_owned(),
            );
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (
                    company,
                    user,
                    assignment,
                    branch,
                    department,
                    key,
                    receipt_id,
                    hash,
                    record,
                    save,
                    snapshot,
                ) = (
                    company.clone(),
                    user.clone(),
                    assignment.clone(),
                    branch.clone(),
                    department.clone(),
                    key.clone(),
                    receipt_id.clone(),
                    hash.clone(),
                    record.clone(),
                    save.clone(),
                    snapshot.clone(),
                );
                Box::pin(async move {
                    command_ledger::require_serializable(
                        &mut *connection,
                        "DAILY_PLAN_SERIALIZABLE_REQUIRED",
                    )
                    .await?;
                    let replayed = command_ledger::replay(
                        &mut *connection,
                        &receipt_id,
                        "daily.plan.save",
                        &user,
                        &record,
                        &hash,
                        &company,
                    )
                    .await?;
                    if let Some(result) = replayed {
                        return Ok(result);
                    }
                    if let Some(result) =
                        legacy_replay_row(&mut *connection, &key, &company, &user, &record, &save)
                            .await?
                    {
                        return Ok(result);
                    }
                    let stored_items = checked_stored_items(&save, &snapshot)?;
                    let now = now_ms();
                    let result = json!({"date": save.date, "version": save.expected_version + 1});
                    let result_json = serde_json::to_string(&result).map_err(|_| {
                        PgTransactionError::Business(unavailable(
                            "The daily plan could not be saved.",
                        ))
                    })?;
                    let outcome = sqlx::query(DAILY_PLAN_WRITE_SQL)
                        .bind(&company)
                        .bind(&user)
                        .bind(&save.date)
                        .bind(&stored_items)
                        .bind(result["version"].as_i64().unwrap_or_default())
                        .bind(&key)
                        .bind(now)
                        .bind(save.expected_version)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| {
                            PgTransactionError::Business(unavailable(
                                "The daily plan could not be saved.",
                            ))
                        })?;
                    if outcome.rows_affected() == 0 {
                        return Err(PgTransactionError::Business(BusinessError::new(
                            FailureKind::Conflict,
                            "DAILY_PLAN_VERSION_CONFLICT",
                            "The daily plan changed. Reload it before saving.",
                        )));
                    }
                    let authority = json!({
                        "companyId": &company,
                        "userId": &user,
                        "assignmentId": assignment.as_deref(),
                        "branchId": branch.as_deref(),
                        "departmentId": department.as_deref(),
                    });
                    let inserted = sqlx::query(
                        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6::text,$7,$8::text) ON CONFLICT(command_id) DO NOTHING",
                    )
                    .bind(&receipt_id)
                    .bind("daily.plan.save")
                    .bind(&user)
                    .bind(&hash)
                    .bind(&record)
                    .bind(&result_json)
                    .bind(now)
                    .bind(authority.to_string())
                    .execute(&mut *connection)
                    .await
                    .map_err(|_| {
                        PgTransactionError::Business(unavailable(
                            "The daily plan could not be saved.",
                        ))
                    })?;
                    if inserted.rows_affected() == 0 {
                        return Err(PgTransactionError::Business(BusinessError::new(
                            FailureKind::Conflict,
                            "IDEMPOTENCY_CONFLICT",
                            "This command key belongs to a different request.",
                        )));
                    }
                    sqlx::query(
                        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,(SELECT authority_json FROM command_receipts WHERE command_id=$2)) ON CONFLICT(id) DO NOTHING",
                    )
                    .bind(format!("wp-daily-plan-audit-{key}"))
                    .bind(&receipt_id)
                    .bind(&user)
                    .bind(assignment.as_deref().unwrap_or(""))
                    .bind("daily.plan.save")
                    .bind("daily_plan")
                    .bind(&record)
                    .bind(result["version"].as_i64().unwrap_or_default())
                    .bind(now)
                    .execute(&mut *connection)
                    .await
                    .map_err(|_| {
                        PgTransactionError::Business(unavailable(
                            "The daily plan could not be saved.",
                        ))
                    })?;
                    sqlx::query(
                        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
                    )
                    .bind(format!("wp-daily-plan-outbox-{key}"))
                    .bind(&receipt_id)
                    .bind("daily.plan.save")
                    .bind("daily_plan")
                    .bind(&record)
                    .bind(result["version"].as_i64().unwrap_or_default())
                    .bind(&result_json)
                    .bind(now)
                    .execute(&mut *connection)
                    .await
                    .map_err(|_| {
                        PgTransactionError::Business(unavailable(
                            "The daily plan could not be saved.",
                        ))
                    })?;
                    Ok(result)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => {
                    unavailable("The daily plan could not be saved.")
                }
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderValue};

    #[test]
    fn actor_requires_single_company_and_user() {
        let mut headers = HeaderMap::new();
        headers.insert(CONTEXT_COMPANY, HeaderValue::from_static("company"));
        headers.insert(CONTEXT_USER, HeaderValue::from_static("user"));
        let actor = daily_plan_actor(&headers).unwrap();
        assert_eq!(actor.company_id, "company");
        assert!(daily_plan_actor(&HeaderMap::new()).is_err());
    }

    #[test]
    fn fingerprint_is_stable_and_input_sensitive() {
        let actor = DailyPlanActor {
            company_id: "c".into(),
            user_id: "u".into(),
            assignment_id: None,
            branch_id: None,
            department_id: None,
        };
        let save =
            parse_plan_save(&json!({"date": "2026-09-26", "expectedVersion": 0, "items": []}))
                .unwrap();
        let a = fingerprint(&actor, "daily-plan:c:u:2026-09-26", &save);
        assert_eq!(a.len(), 64);
        assert_eq!(a, fingerprint(&actor, "daily-plan:c:u:2026-09-26", &save));
        let other =
            parse_plan_save(&json!({"date": "2026-09-26", "expectedVersion": 1, "items": []}))
                .unwrap();
        assert_ne!(a, fingerprint(&actor, "daily-plan:c:u:2026-09-26", &other));
        let other_company = DailyPlanActor {
            company_id: "other".into(),
            ..actor.clone()
        };
        assert_ne!(
            a,
            fingerprint(
                &other_company,
                "daily-plan:other:u:2026-09-26",
                &save
            )
        );
        let other_user = DailyPlanActor {
            user_id: "other".into(),
            ..actor
        };
        assert_ne!(
            a,
            fingerprint(&other_user, "daily-plan:c:other:2026-09-26", &save)
        );
        assert_ne!(a, fingerprint(&other_user, "daily-plan:c:u:2026-09-27", &save));
    }

    fn legacy_save() -> PlanSave {
        parse_plan_save(&json!({"date": "2026-09-26", "expectedVersion": 3, "items": [{"type": "task", "id": "task-1", "startMinute": 60, "plannedMinutes": 30, "sourceUpdatedAt": 10}]}))
            .unwrap()
    }

    fn legacy_authority() -> &'static str {
        r#"{"role":"staff","assignmentId":"assignment-1","companyId":"company-1","branchId":"branch-1","departmentId":null,"sessionId":"session-1","revision":3,"assignmentVersion":2,"scopeKind":"holding","scopeNodeId":null}"#
    }

    fn legacy_hash(save: &PlanSave) -> String {
        let actor = legacy_actor(Some(legacy_authority())).unwrap();
        workflow_fingerprint(&actor, "user-1", "daily-plan:company-1:user-1:2026-09-26", save)
    }

    fn legacy_receipt<'a>(hash: &'a str, authority: Option<&'a str>) -> LegacyReceipt<'a> {
        LegacyReceipt {
            operation: "daily.plan.save",
            actor_id: "user-1",
            record_id: "daily-plan:company-1:user-1:2026-09-26",
            request_hash: hash,
            result_json: Some(r#"{"date":"2026-09-26","version":4}"#),
            authority_json: authority,
        }
    }

    #[test]
    fn save_input_text_matches_ts_schema_order() {
        assert_eq!(
            save_input_text(&legacy_save()),
            r#"{"date":"2026-09-26","expectedVersion":3,"items":[{"type":"task","id":"task-1","variant":"record","startMinute":60,"plannedMinutes":30,"sourceUpdatedAt":10}]}"#
        );
        let plain =
            parse_plan_save(&json!({"date": "2026-09-26", "expectedVersion": 0, "items": [{"type": "task", "id": "task-2", "sourceUpdatedAt": 5}]}))
                .unwrap();
        assert_eq!(
            save_input_text(&plain),
            r#"{"date":"2026-09-26","expectedVersion":0,"items":[{"type":"task","id":"task-2","variant":"record","startMinute":null,"plannedMinutes":null,"sourceUpdatedAt":5}]}"#
        );
    }

    #[test]
    fn workflow_fingerprint_preimage_is_exact() {
        let preimage = r#"{"actor":"user-1","assignment":"assignment-1","role":"staff","authority":{"sessionId":"session-1","revision":3,"assignmentVersion":2},"company":"company-1","branch":"branch-1","department":null,"operation":"daily.plan.save","recordId":"daily-plan:company-1:user-1:2026-09-26","input":{"date":"2026-09-26","expectedVersion":3,"items":[{"type":"task","id":"task-1","variant":"record","startMinute":60,"plannedMinutes":30,"sourceUpdatedAt":10}]}}"#;
        let expected: String = Sha256::digest(preimage.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(legacy_hash(&legacy_save()), expected);
    }

    #[test]
    fn legacy_replay_round_trips_and_conflicts_closed() {
        let save = legacy_save();
        let hash = legacy_hash(&save);
        let receipt = legacy_receipt(&hash, Some(legacy_authority()));
        let prior = legacy_replay(
            &receipt,
            "company-1",
            "user-1",
            "daily-plan:company-1:user-1:2026-09-26",
            &save,
        )
        .unwrap();
        assert_eq!(prior, json!({"date": "2026-09-26", "version": 4}));

        let mut changed = save.clone();
        changed.items[0].source_updated_at = 11;
        assert_eq!(
            legacy_replay(
                &receipt,
                "company-1",
                "user-1",
                "daily-plan:company-1:user-1:2026-09-26",
                &changed,
            )
            .unwrap_err()
            .code,
            "IDEMPOTENCY_CONFLICT"
        );

        let wrong_actor = LegacyReceipt {
            actor_id: "user-2",
            ..receipt
        };
        assert_eq!(
            legacy_replay(
                &wrong_actor,
                "company-1",
                "user-1",
                "daily-plan:company-1:user-1:2026-09-26",
                &save,
            )
            .unwrap_err()
            .code,
            "IDEMPOTENCY_CONFLICT"
        );

        let no_authority = legacy_receipt(&hash, None);
        assert_eq!(
            legacy_replay(
                &no_authority,
                "company-1",
                "user-1",
                "daily-plan:company-1:user-1:2026-09-26",
                &save,
            )
            .unwrap_err()
            .code,
            "IDEMPOTENCY_CONFLICT"
        );

        let bad_branch = r#"{"role":"staff","assignmentId":"assignment-1","companyId":"company-1","branchId":7,"departmentId":null,"sessionId":"session-1","revision":3,"assignmentVersion":2,"scopeKind":"holding","scopeNodeId":null}"#;
        let bad_branch = legacy_receipt(&hash, Some(bad_branch));
        assert_eq!(
            legacy_replay(
                &bad_branch,
                "company-1",
                "user-1",
                "daily-plan:company-1:user-1:2026-09-26",
                &save,
            )
            .unwrap_err()
            .code,
            "IDEMPOTENCY_CONFLICT"
        );

        let empty_role = r#"{"role":"","assignmentId":"assignment-1","companyId":"company-1","branchId":"branch-1","departmentId":null,"sessionId":"session-1","revision":3,"assignmentVersion":2,"scopeKind":"holding","scopeNodeId":null}"#;
        let empty_role = legacy_receipt(&hash, Some(empty_role));
        assert_eq!(
            legacy_replay(
                &empty_role,
                "company-1",
                "user-1",
                "daily-plan:company-1:user-1:2026-09-26",
                &save,
            )
            .unwrap_err()
            .code,
            "COMMAND_ACTOR_INVALID"
        );

        let corrupt = LegacyReceipt {
            result_json: Some("not json"),
            ..receipt
        };
        assert_eq!(
            legacy_replay(
                &corrupt,
                "company-1",
                "user-1",
                "daily-plan:company-1:user-1:2026-09-26",
                &save,
            )
            .unwrap_err()
            .code,
            "COLLABORATION_RECEIPT_INVALID"
        );

        let missing = LegacyReceipt {
            result_json: None,
            ..receipt
        };
        assert_eq!(
            legacy_replay(
                &missing,
                "company-1",
                "user-1",
                "daily-plan:company-1:user-1:2026-09-26",
                &save,
            )
            .unwrap_err()
            .code,
            "COLLABORATION_RECEIPT_INVALID"
        );
    }

    #[test]
    fn legacy_fingerprint_binds_omitted_branch_vs_null_department() {
        let save = legacy_save();
        let omitted = r#"{"role":"staff","assignmentId":"assignment-1","companyId":"company-1","branchId":"branch-1","sessionId":"session-1","revision":3,"assignmentVersion":2,"scopeKind":"holding","scopeNodeId":null}"#;
        let omitted_actor = legacy_actor(Some(omitted)).unwrap();
        let present_actor = legacy_actor(Some(legacy_authority())).unwrap();
        assert_ne!(
            workflow_fingerprint(
                &omitted_actor,
                "user-1",
                "daily-plan:company-1:user-1:2026-09-26",
                &save
            ),
            workflow_fingerprint(
                &present_actor,
                "user-1",
                "daily-plan:company-1:user-1:2026-09-26",
                &save
            )
        );
    }
}
