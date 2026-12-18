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
//! raw-key workflow receipts are not read: their fingerprint needs the
//! full authority snapshot this gateway actor does not carry.
use crate::adapters::daily_plan_http::{
    DailyPlanActor, DailyPlanBackend, DailyPlanFuture, DailyPlanReadRequest, DailyPlanSaveRequest,
};
use crate::adapters::http_ingress::{request_invalid, unique_header};
use crate::domain::daily_plan::{
    DAILY_PLAN_READ_SQL, DAILY_PLAN_WRITE_SQL, PlanRow, WorkSnapshot, assemble_read,
    checked_stored_items, parse_plan_save, record_id,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row as _;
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
            let now = now_ms();
            let mut tx = self
                .pool
                .raw()
                .begin()
                .await
                .map_err(|_| unavailable("The daily plan could not be saved."))?;
            let existing = sqlx::query(
                "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1",
            )
            .bind(&receipt_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| unavailable("The daily plan could not be saved."))?;
            if let Some(row) = existing {
                let stored_hash: String = row
                    .try_get("request_hash")
                    .map_err(|_| unavailable("The daily plan could not be saved."))?;
                if stored_hash != hash {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "IDEMPOTENCY_CONFLICT",
                        "This command key belongs to a different request.",
                    ));
                }
                let raw: Option<String> = row
                    .try_get("result_json")
                    .map_err(|_| unavailable("The daily plan could not be saved."))?;
                let raw = raw.ok_or_else(|| unavailable("The daily plan could not be saved."))?;
                let result: Value = serde_json::from_str(&raw)
                    .map_err(|_| unavailable("The daily plan could not be saved."))?;
                return Ok(result);
            }
            let stored_items = checked_stored_items(&save, &snapshot)?;
            let result = json!({"date": save.date, "version": save.expected_version + 1});
            let result_json = serde_json::to_string(&result)
                .map_err(|_| unavailable("The daily plan could not be saved."))?;
            let outcome = sqlx::query(DAILY_PLAN_WRITE_SQL)
                .bind(&actor.company_id)
                .bind(&actor.user_id)
                .bind(&save.date)
                .bind(&stored_items)
                .bind(result["version"].as_i64().unwrap_or_default())
                .bind(request.key)
                .bind(now)
                .bind(save.expected_version)
                .execute(&mut *tx)
                .await
                .map_err(|_| unavailable("The daily plan could not be saved."))?;
            if outcome.rows_affected() == 0 {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "DAILY_PLAN_VERSION_CONFLICT",
                    "The daily plan changed. Reload it before saving.",
                ));
            }
            let authority = json!({
                "companyId": actor.company_id,
                "userId": actor.user_id,
                "assignmentId": actor.assignment_id,
                "branchId": actor.branch_id,
                "departmentId": actor.department_id,
            });
            let inserted = sqlx::query(
                "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
            )
            .bind(&receipt_id)
            .bind("daily.plan.save")
            .bind(&actor.user_id)
            .bind(&hash)
            .bind(&record)
            .bind(&result_json)
            .bind(now)
            .bind(authority.to_string())
            .execute(&mut *tx)
            .await
            .map_err(|_| unavailable("The daily plan could not be saved."))?;
            if inserted.rows_affected() == 0 {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "IDEMPOTENCY_CONFLICT",
                    "This command key belongs to a different request.",
                ));
            }
            sqlx::query(
                "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,(SELECT authority_json FROM command_receipts WHERE command_id=$2)) ON CONFLICT(id) DO NOTHING",
            )
            .bind(format!("wp-daily-plan-audit-{}", request.key))
            .bind(&receipt_id)
            .bind(&actor.user_id)
            .bind(actor.assignment_id.as_deref().unwrap_or(""))
            .bind("daily.plan.save")
            .bind("daily_plan")
            .bind(&record)
            .bind(result["version"].as_i64().unwrap_or_default())
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(|_| unavailable("The daily plan could not be saved."))?;
            sqlx::query(
                "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
            )
            .bind(format!("wp-daily-plan-outbox-{}", request.key))
            .bind(&receipt_id)
            .bind("daily.plan.save")
            .bind("daily_plan")
            .bind(&record)
            .bind(result["version"].as_i64().unwrap_or_default())
            .bind(&result_json)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(|_| unavailable("The daily plan could not be saved."))?;
            tx.commit()
                .await
                .map_err(|_| unavailable("The daily plan could not be saved."))?;
            Ok(result)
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
    }
}
