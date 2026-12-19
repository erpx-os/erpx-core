use crate::application::branch_offline::{
    BranchOfflineFuture, BranchWorkQueue, BranchWorkQueueRead, HeadOfficePolicyRead,
};
use crate::domain::branch_offline::{
    AppliedField, FieldConflict, FieldMode, FieldWrite, OfflinePolicy, QueuedWork, RevokedField,
    WorkOutcome, WorkStatus,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sha2::{Digest, Sha256};
use sqlx::Row;

type Error = BusinessError;

pub const INSERT_WORK: &str = "INSERT INTO branch_offline_work(company_id,work_id,branch_id,queued_at,payload_json,payload_hash) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(company_id,work_id) DO NOTHING RETURNING work_id";
pub const WORK_HASH: &str =
    "SELECT payload_hash FROM branch_offline_work WHERE company_id=$1 AND work_id=$2";
pub const LOAD_QUEUED: &str = "SELECT payload_json FROM branch_offline_work WHERE company_id=$1 AND branch_id=$2 AND NOT EXISTS (SELECT 1 FROM branch_offline_outcomes WHERE company_id=$1 AND work_id=branch_offline_work.work_id) ORDER BY queued_at,work_id";
pub const UPSERT_OUTCOME: &str = "INSERT INTO branch_offline_outcomes(company_id,work_id,outcome_json) VALUES($1,$2,$3) ON CONFLICT(company_id,work_id) DO UPDATE SET outcome_json=EXCLUDED.outcome_json";
pub const LOAD_OUTCOME: &str =
    "SELECT outcome_json FROM branch_offline_outcomes WHERE company_id=$1 AND work_id=$2";
pub const LOAD_POLICIES: &str = "SELECT policy_json FROM branch_offline_policies WHERE company_id=$1 AND branch_id=$2 ORDER BY field_id";
pub const LOAD_REVOKED: &str = "SELECT field_id,revoked_at FROM branch_offline_revoked WHERE company_id=$1 AND branch_id=$2 ORDER BY field_id";
pub const DELETE_POLICIES: &str =
    "DELETE FROM branch_offline_policies WHERE company_id=$1 AND branch_id=$2";
pub const DELETE_REVOKED: &str =
    "DELETE FROM branch_offline_revoked WHERE company_id=$1 AND branch_id=$2";
pub const INSERT_POLICY: &str = "INSERT INTO branch_offline_policies(company_id,branch_id,field_id,policy_json) VALUES($1,$2,$3,$4)";
pub const INSERT_REVOKED: &str = "INSERT INTO branch_offline_revoked(company_id,branch_id,field_id,revoked_at) VALUES($1,$2,$3,$4)";

#[derive(Clone)]
pub struct PgBranchOffline {
    pool: DatabasePool,
    company_id: String,
}

impl PgBranchOffline {
    pub fn new(pool: DatabasePool, company_id: impl Into<String>) -> Self {
        Self {
            pool,
            company_id: company_id.into(),
        }
    }

    pub fn queue_port(&self) -> PgBranchOfflineQueue {
        PgBranchOfflineQueue {
            pool: self.pool.clone(),
            company_id: self.company_id.clone(),
        }
    }

    pub fn queue_read_port(&self) -> PgBranchOfflineQueueRead {
        PgBranchOfflineQueueRead {
            pool: self.pool.clone(),
            company_id: self.company_id.clone(),
        }
    }

    pub fn policy_port(&self) -> PgBranchOfflinePolicies {
        PgBranchOfflinePolicies {
            pool: self.pool.clone(),
            company_id: self.company_id.clone(),
        }
    }

    pub async fn outcome(&self, work_id: &str) -> Result<Option<WorkOutcome>, Error> {
        load_outcome(&self.pool, &self.company_id, work_id).await
    }
}

pub struct PgBranchOfflineQueue {
    pool: DatabasePool,
    company_id: String,
}

impl BranchWorkQueue for PgBranchOfflineQueue {
    type Error = Error;

    fn enqueue<'a>(
        &'a mut self,
        work: &'a QueuedWork,
    ) -> BranchOfflineFuture<'a, bool, Self::Error> {
        Box::pin(async move { enqueue(&self.pool, &self.company_id, work).await })
    }

    fn record_outcome<'a>(
        &'a mut self,
        outcome: &'a WorkOutcome,
    ) -> BranchOfflineFuture<'a, (), Self::Error> {
        Box::pin(async move { record_outcome(&self.pool, &self.company_id, outcome).await })
    }

    fn outcome<'a>(
        &'a mut self,
        work_id: &'a str,
    ) -> BranchOfflineFuture<'a, Option<WorkOutcome>, Self::Error> {
        Box::pin(async move { load_outcome(&self.pool, &self.company_id, work_id).await })
    }
}

pub struct PgBranchOfflineQueueRead {
    pool: DatabasePool,
    company_id: String,
}

impl BranchWorkQueueRead for PgBranchOfflineQueueRead {
    type Error = Error;

    fn load_queued<'a>(
        &'a mut self,
        branch_id: &'a str,
    ) -> BranchOfflineFuture<'a, Vec<QueuedWork>, Self::Error> {
        Box::pin(async move { load_queued(&self.pool, &self.company_id, branch_id).await })
    }
}

pub struct PgBranchOfflinePolicies {
    pool: DatabasePool,
    company_id: String,
}

impl PgBranchOfflinePolicies {
    pub async fn replace(
        &mut self,
        branch_id: &str,
        current: &[OfflinePolicy],
        revoked: &[RevokedField],
    ) -> Result<(), Error> {
        validate_replacement(current, revoked)?;
        replace_policies(&self.pool, &self.company_id, branch_id, current, revoked).await
    }
}

impl HeadOfficePolicyRead for PgBranchOfflinePolicies {
    type Error = Error;

    fn current<'a>(
        &'a mut self,
        branch_id: &'a str,
    ) -> BranchOfflineFuture<'a, Vec<OfflinePolicy>, Self::Error> {
        Box::pin(async move { load_policies(&self.pool, &self.company_id, branch_id).await })
    }

    fn revoked<'a>(
        &'a mut self,
        branch_id: &'a str,
    ) -> BranchOfflineFuture<'a, Vec<RevokedField>, Self::Error> {
        Box::pin(async move { load_revoked(&self.pool, &self.company_id, branch_id).await })
    }
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "BRANCH_OFFLINE_UNAVAILABLE",
        "Branch offline persistence is unavailable.",
    )
}

fn source_invalid() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "BRANCH_OFFLINE_SOURCE_INVALID",
        "Stored branch offline data is invalid.",
    )
}

fn tenant_mismatch() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "BRANCH_OFFLINE_TENANT_MISMATCH",
        "This work belongs to another company.",
    )
}

fn idempotency_conflict() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command was already queued with a different payload.",
    )
}

fn policy_invalid() -> Error {
    BusinessError::invalid(
        "BRANCH_OFFLINE_POLICY_INVALID",
        "This field policy is invalid. Refresh the field policies and try again.",
    )
}

fn check_tenant(company_id: &str, work: &QueuedWork) -> Result<(), Error> {
    if work.company_id == company_id {
        Ok(())
    } else {
        Err(tenant_mismatch())
    }
}

fn validate_replacement(current: &[OfflinePolicy], revoked: &[RevokedField]) -> Result<(), Error> {
    for entry in revoked {
        entry.validate().map_err(|_| policy_invalid())?;
    }
    for (index, policy) in current.iter().enumerate() {
        policy.validate().map_err(|_| policy_invalid())?;
        if current[..index]
            .iter()
            .any(|seen| seen.field_id == policy.field_id)
        {
            return Err(policy_invalid());
        }
    }
    Ok(())
}

fn map_error(error: PgTransactionError<Error>) -> Error {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

async fn enqueue(pool: &DatabasePool, company_id: &str, work: &QueuedWork) -> Result<bool, Error> {
    check_tenant(company_id, work)?;
    work.validate()?;
    let payload = work_json(work);
    let hash = payload_hash(&payload);
    let company = company_id.to_owned();
    let work_id = work.work_id.clone();
    let branch_id = work.branch_id.clone();
    let queued_at = work.queued_at;
    PgUnitOfWork::new(pool.clone())
        .run::<_, Error, _>(TransactionOptions::default(), |connection| {
            let company = company.clone();
            let work_id = work_id.clone();
            let branch_id = branch_id.clone();
            let payload = payload.clone();
            let hash = hash.clone();
            Box::pin(async move {
                let inserted = sqlx::query_scalar::<_, String>(INSERT_WORK)
                    .bind(&company)
                    .bind(&work_id)
                    .bind(&branch_id)
                    .bind(queued_at)
                    .bind(&payload)
                    .bind(&hash)
                    .fetch_optional(&mut *connection)
                    .await?;
                if inserted.is_some() {
                    return Ok(true);
                }
                let existing = sqlx::query_scalar::<_, String>(WORK_HASH)
                    .bind(&company)
                    .bind(&work_id)
                    .fetch_one(&mut *connection)
                    .await?;
                if existing == hash {
                    Ok(false)
                } else {
                    Err(idempotency_conflict().into())
                }
            })
        })
        .await
        .map_err(map_error)
}

async fn record_outcome(
    pool: &DatabasePool,
    company_id: &str,
    outcome: &WorkOutcome,
) -> Result<(), Error> {
    validate_text(&outcome.work_id)?;
    let encoded = outcome_json(outcome);
    let company = company_id.to_owned();
    let work_id = outcome.work_id.clone();
    PgUnitOfWork::new(pool.clone())
        .run::<_, Error, _>(TransactionOptions::default(), |connection| {
            let company = company.clone();
            let work_id = work_id.clone();
            let encoded = encoded.clone();
            Box::pin(async move {
                sqlx::query(UPSERT_OUTCOME)
                    .bind(&company)
                    .bind(&work_id)
                    .bind(&encoded)
                    .execute(&mut *connection)
                    .await?;
                Ok(())
            })
        })
        .await
        .map_err(map_error)
}

async fn load_outcome(
    pool: &DatabasePool,
    company_id: &str,
    work_id: &str,
) -> Result<Option<WorkOutcome>, Error> {
    let company = company_id.to_owned();
    let work_id = work_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<_, Error, _>(TransactionOptions::default(), |connection| {
            let company = company.clone();
            let work_id = work_id.clone();
            Box::pin(async move {
                let row = sqlx::query_scalar::<_, String>(LOAD_OUTCOME)
                    .bind(&company)
                    .bind(&work_id)
                    .fetch_optional(&mut *connection)
                    .await?;
                match row {
                    Some(encoded) => Ok(Some(outcome_from_json(&encoded)?)),
                    None => Ok(None),
                }
            })
        })
        .await
        .map_err(map_error)
}

async fn load_queued(
    pool: &DatabasePool,
    company_id: &str,
    branch_id: &str,
) -> Result<Vec<QueuedWork>, Error> {
    let company = company_id.to_owned();
    let branch = branch_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<_, Error, _>(TransactionOptions::default(), |connection| {
            let company = company.clone();
            let branch = branch.clone();
            Box::pin(async move {
                let rows = sqlx::query_scalar::<_, String>(LOAD_QUEUED)
                    .bind(&company)
                    .bind(&branch)
                    .fetch_all(&mut *connection)
                    .await?;
                rows.iter()
                    .map(|row| work_from_json(row).map_err(PgTransactionError::from))
                    .collect()
            })
        })
        .await
        .map_err(map_error)
}

async fn load_policies(
    pool: &DatabasePool,
    company_id: &str,
    branch_id: &str,
) -> Result<Vec<OfflinePolicy>, Error> {
    let company = company_id.to_owned();
    let branch = branch_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<_, Error, _>(TransactionOptions::default(), |connection| {
            let company = company.clone();
            let branch = branch.clone();
            Box::pin(async move {
                let rows = sqlx::query_scalar::<_, String>(LOAD_POLICIES)
                    .bind(&company)
                    .bind(&branch)
                    .fetch_all(&mut *connection)
                    .await?;
                rows.iter()
                    .map(|row| policy_from_json(row).map_err(PgTransactionError::from))
                    .collect()
            })
        })
        .await
        .map_err(map_error)
}

async fn load_revoked(
    pool: &DatabasePool,
    company_id: &str,
    branch_id: &str,
) -> Result<Vec<RevokedField>, Error> {
    let company = company_id.to_owned();
    let branch = branch_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<_, Error, _>(TransactionOptions::default(), |connection| {
            let company = company.clone();
            let branch = branch.clone();
            Box::pin(async move {
                let rows = sqlx::query(LOAD_REVOKED)
                    .bind(&company)
                    .bind(&branch)
                    .fetch_all(&mut *connection)
                    .await?;
                let mut revoked = Vec::with_capacity(rows.len());
                for row in &rows {
                    revoked.push(RevokedField {
                        field_id: row.try_get("field_id")?,
                        revoked_at: row.try_get("revoked_at")?,
                    });
                }
                Ok(revoked)
            })
        })
        .await
        .map_err(map_error)
}

async fn replace_policies(
    pool: &DatabasePool,
    company_id: &str,
    branch_id: &str,
    current: &[OfflinePolicy],
    revoked: &[RevokedField],
) -> Result<(), Error> {
    let company = company_id.to_owned();
    let branch = branch_id.to_owned();
    let policies: Vec<(String, String)> = current
        .iter()
        .map(|policy| (policy.field_id.clone(), policy_json(policy)))
        .collect();
    let revoked_rows: Vec<(String, i64)> = revoked
        .iter()
        .map(|entry| (entry.field_id.clone(), entry.revoked_at))
        .collect();
    PgUnitOfWork::new(pool.clone())
        .run::<_, Error, _>(TransactionOptions::default(), |connection| {
            let company = company.clone();
            let branch = branch.clone();
            let policies = policies.clone();
            let revoked_rows = revoked_rows.clone();
            Box::pin(async move {
                sqlx::query(DELETE_POLICIES)
                    .bind(&company)
                    .bind(&branch)
                    .execute(&mut *connection)
                    .await?;
                sqlx::query(DELETE_REVOKED)
                    .bind(&company)
                    .bind(&branch)
                    .execute(&mut *connection)
                    .await?;
                for (field_id, encoded) in &policies {
                    sqlx::query(INSERT_POLICY)
                        .bind(&company)
                        .bind(&branch)
                        .bind(field_id)
                        .bind(encoded)
                        .execute(&mut *connection)
                        .await?;
                }
                for (field_id, revoked_at) in &revoked_rows {
                    sqlx::query(INSERT_REVOKED)
                        .bind(&company)
                        .bind(&branch)
                        .bind(field_id)
                        .bind(revoked_at)
                        .execute(&mut *connection)
                        .await?;
                }
                Ok(())
            })
        })
        .await
        .map_err(map_error)
}

fn validate_text(value: &str) -> Result<(), Error> {
    if value.is_empty() || value.chars().count() > 200 || value.chars().any(char::is_control) {
        Err(source_invalid())
    } else {
        Ok(())
    }
}

fn payload_hash(payload: &str) -> String {
    hex::encode(Sha256::digest(payload.as_bytes()))
}

fn kind_tag(kind: FailureKind) -> &'static str {
    match kind {
        FailureKind::InvalidInput => "invalid_input",
        FailureKind::Unauthenticated => "unauthenticated",
        FailureKind::Forbidden => "forbidden",
        FailureKind::NotFound => "not_found",
        FailureKind::Conflict => "conflict",
        FailureKind::Unavailable => "unavailable",
    }
}

fn error_from_parts(code: &str, kind: &str) -> Result<BusinessError, Error> {
    let error = match code {
        "FIELD_SHARING_NOT_REGISTERED" => BusinessError::new(
            FailureKind::Forbidden,
            "FIELD_SHARING_NOT_REGISTERED",
            "This field is not registered for sharing on this pair.",
        ),
        "FIELD_SHARING_POLICY_STALE" => BusinessError::new(
            FailureKind::Conflict,
            "FIELD_SHARING_POLICY_STALE",
            "This field sharing policy is not at the current grant revision.",
        ),
        "FIELD_SHARING_POLICY_EXPIRED" => BusinessError::new(
            FailureKind::Conflict,
            "FIELD_SHARING_POLICY_EXPIRED",
            "This field permission expired. Reconnect to request fresh permission.",
        ),
        "FIELD_SHARING_WRITE_DENIED" => BusinessError::new(
            FailureKind::Forbidden,
            "FIELD_SHARING_WRITE_DENIED",
            "This field may not be written under its current permission.",
        ),
        "FIELD_SHARING_LOCKED" => BusinessError::new(
            FailureKind::Forbidden,
            "FIELD_SHARING_LOCKED",
            "This field is locked and rejects every write.",
        ),
        "FIELD_SHARING_VALUE_OUT_OF_RANGE" => BusinessError::new(
            FailureKind::Forbidden,
            "FIELD_SHARING_VALUE_OUT_OF_RANGE",
            "This value is outside the most recent fresh permission range for this field.",
        ),
        "FIELD_SHARING_REVOKED" => BusinessError::new(
            FailureKind::Conflict,
            "FIELD_SHARING_REVOKED",
            "This field sharing permission was revoked. A successor grant at a higher field version is required.",
        ),
        "BRANCH_OFFLINE_WORK_INVALID" => BusinessError::invalid(
            "BRANCH_OFFLINE_WORK_INVALID",
            "Queued branch work is invalid. Queue it again under the current field policies.",
        ),
        "BRANCH_OFFLINE_POLICY_INVALID" => policy_invalid(),
        "IDEMPOTENCY_CONFLICT" => idempotency_conflict(),
        _ => return Err(source_invalid()),
    };
    if kind_tag(error.kind) == kind {
        Ok(error)
    } else {
        Err(source_invalid())
    }
}

fn mode_value(mode: FieldMode) -> serde_json::Value {
    match mode {
        FieldMode::Locked => serde_json::json!({"kind": "locked"}),
        FieldMode::Ranged { min, max } => {
            serde_json::json!({"kind": "ranged", "min": min, "max": max})
        }
        FieldMode::Delegated { min, max } => {
            serde_json::json!({"kind": "delegated", "min": min, "max": max})
        }
    }
}

fn policy_value(policy: &OfflinePolicy) -> serde_json::Value {
    serde_json::json!({
        "field_id": policy.field_id,
        "mode": mode_value(policy.mode),
        "can_write": policy.can_write,
        "grant_revision": policy.grant_revision,
        "version": policy.version,
        "fresh_until": policy.fresh_until,
    })
}

fn policy_json(policy: &OfflinePolicy) -> String {
    policy_value(policy).to_string()
}

fn work_json(work: &QueuedWork) -> String {
    serde_json::json!({
        "work_id": work.work_id,
        "company_id": work.company_id,
        "branch_id": work.branch_id,
        "queued_at": work.queued_at,
        "fields": work.fields.iter().map(|field| serde_json::json!({
            "field_id": field.field_id, "value": field.value,
        })).collect::<Vec<_>>(),
        "policies": work.policies.iter().map(policy_value).collect::<Vec<_>>(),
    })
    .to_string()
}

fn outcome_json(outcome: &WorkOutcome) -> String {
    serde_json::json!({
        "work_id": outcome.work_id,
        "status": match outcome.status {
            WorkStatus::Reconciled => "reconciled",
            WorkStatus::Conflicted => "conflicted",
        },
        "applied": outcome.applied.iter().map(|field| serde_json::json!({
            "field_id": field.field_id,
            "value": field.value,
            "policy_version": field.policy_version,
            "grant_revision": field.grant_revision,
        })).collect::<Vec<_>>(),
        "conflicts": outcome.conflicts.iter().map(|conflict| serde_json::json!({
            "field_id": conflict.field_id,
            "code": conflict.error.code,
            "kind": kind_tag(conflict.error.kind),
        })).collect::<Vec<_>>(),
    })
    .to_string()
}

fn parse(encoded: &str) -> Result<serde_json::Value, Error> {
    serde_json::from_str(encoded).map_err(|_| source_invalid())
}

fn str_at(value: &serde_json::Value, key: &str) -> Result<String, Error> {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(source_invalid)
}

fn i64_at(value: &serde_json::Value, key: &str) -> Result<i64, Error> {
    value
        .get(key)
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(source_invalid)
}

fn bool_at(value: &serde_json::Value, key: &str) -> Result<bool, Error> {
    value
        .get(key)
        .and_then(serde_json::Value::as_bool)
        .ok_or_else(source_invalid)
}

fn arr_at<'a>(
    value: &'a serde_json::Value,
    key: &str,
) -> Result<&'a Vec<serde_json::Value>, Error> {
    value
        .get(key)
        .and_then(serde_json::Value::as_array)
        .ok_or_else(source_invalid)
}

fn mode_from(value: &serde_json::Value) -> Result<FieldMode, Error> {
    match str_at(value, "kind")?.as_str() {
        "locked" => Ok(FieldMode::Locked),
        "ranged" => Ok(FieldMode::Ranged {
            min: i64_at(value, "min")?,
            max: i64_at(value, "max")?,
        }),
        "delegated" => Ok(FieldMode::Delegated {
            min: i64_at(value, "min")?,
            max: i64_at(value, "max")?,
        }),
        _ => Err(source_invalid()),
    }
}

fn policy_from(value: &serde_json::Value) -> Result<OfflinePolicy, Error> {
    let fresh_until = match value.get("fresh_until") {
        Some(serde_json::Value::Null) | None => None,
        Some(other) => Some(other.as_i64().ok_or_else(source_invalid)?),
    };
    let policy = OfflinePolicy {
        field_id: str_at(value, "field_id")?,
        mode: mode_from(value.get("mode").ok_or_else(source_invalid)?)?,
        can_write: bool_at(value, "can_write")?,
        grant_revision: str_at(value, "grant_revision")?,
        version: i64_at(value, "version")?,
        fresh_until,
    };
    policy.validate().map_err(|_| source_invalid())?;
    Ok(policy)
}

fn policy_from_json(encoded: &str) -> Result<OfflinePolicy, Error> {
    policy_from(&parse(encoded)?)
}

fn work_from_json(encoded: &str) -> Result<QueuedWork, Error> {
    let value = parse(encoded)?;
    let mut fields = Vec::new();
    for field in arr_at(&value, "fields")? {
        fields.push(FieldWrite {
            field_id: str_at(field, "field_id")?,
            value: i64_at(field, "value")?,
        });
    }
    let mut policies = Vec::new();
    for policy in arr_at(&value, "policies")? {
        policies.push(policy_from(policy)?);
    }
    let work = QueuedWork {
        work_id: str_at(&value, "work_id")?,
        company_id: str_at(&value, "company_id")?,
        branch_id: str_at(&value, "branch_id")?,
        fields,
        policies,
        queued_at: i64_at(&value, "queued_at")?,
    };
    work.validate().map_err(|_| source_invalid())?;
    Ok(work)
}

fn outcome_from_json(encoded: &str) -> Result<WorkOutcome, Error> {
    let value = parse(encoded)?;
    let status = match str_at(&value, "status")?.as_str() {
        "reconciled" => WorkStatus::Reconciled,
        "conflicted" => WorkStatus::Conflicted,
        _ => return Err(source_invalid()),
    };
    let mut applied = Vec::new();
    for field in arr_at(&value, "applied")? {
        applied.push(AppliedField {
            field_id: str_at(field, "field_id")?,
            value: i64_at(field, "value")?,
            policy_version: i64_at(field, "policy_version")?,
            grant_revision: str_at(field, "grant_revision")?,
        });
    }
    let mut conflicts = Vec::new();
    for conflict in arr_at(&value, "conflicts")? {
        conflicts.push(FieldConflict {
            field_id: str_at(conflict, "field_id")?,
            error: error_from_parts(&str_at(conflict, "code")?, &str_at(conflict, "kind")?)?,
        });
    }
    Ok(WorkOutcome {
        work_id: str_at(&value, "work_id")?,
        status,
        applied,
        conflicts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(field_id: &str, mode: FieldMode, version: i64, revision: &str) -> OfflinePolicy {
        OfflinePolicy {
            field_id: field_id.to_owned(),
            mode,
            can_write: true,
            grant_revision: revision.to_owned(),
            version,
            fresh_until: Some(10_000),
        }
    }

    fn fixture_work() -> QueuedWork {
        QueuedWork {
            work_id: "work-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: "branch-1".to_owned(),
            fields: vec![
                FieldWrite {
                    field_id: "amount".to_owned(),
                    value: 2_100,
                },
                FieldWrite {
                    field_id: "note".to_owned(),
                    value: 7,
                },
            ],
            policies: vec![
                policy(
                    "amount",
                    FieldMode::Ranged {
                        min: 2_000,
                        max: 3_000,
                    },
                    1,
                    "rev-1",
                ),
                OfflinePolicy {
                    field_id: "note".to_owned(),
                    mode: FieldMode::Delegated { min: 0, max: 99 },
                    can_write: false,
                    grant_revision: "rev-1".to_owned(),
                    version: 3,
                    fresh_until: None,
                },
            ],
            queued_at: 100,
        }
    }

    #[test]
    fn work_json_round_trips_all_modes() {
        let work = fixture_work();
        assert_eq!(work_from_json(&work_json(&work)), Ok(work));
    }

    #[test]
    fn policy_json_round_trips_locked_without_fresh_until() {
        let locked = OfflinePolicy {
            field_id: "sealed".to_owned(),
            mode: FieldMode::Locked,
            can_write: true,
            grant_revision: "rev-9".to_owned(),
            version: 4,
            fresh_until: None,
        };
        assert_eq!(policy_from_json(&policy_json(&locked)), Ok(locked));
    }

    #[test]
    fn outcome_json_round_trips_applied_and_known_conflicts() {
        let outcome = WorkOutcome {
            work_id: "work-1".to_owned(),
            status: WorkStatus::Conflicted,
            applied: Vec::new(),
            conflicts: vec![
                FieldConflict {
                    field_id: "amount".to_owned(),
                    error: error_from_parts("FIELD_SHARING_VALUE_OUT_OF_RANGE", "forbidden")
                        .unwrap(),
                },
                FieldConflict {
                    field_id: "note".to_owned(),
                    error: error_from_parts("FIELD_SHARING_REVOKED", "conflict").unwrap(),
                },
            ],
        };
        assert_eq!(outcome_from_json(&outcome_json(&outcome)), Ok(outcome));
        let applied = WorkOutcome {
            work_id: "work-2".to_owned(),
            status: WorkStatus::Reconciled,
            applied: vec![AppliedField {
                field_id: "amount".to_owned(),
                value: 2_400,
                policy_version: 2,
                grant_revision: "rev-2".to_owned(),
            }],
            conflicts: Vec::new(),
        };
        assert_eq!(outcome_from_json(&outcome_json(&applied)), Ok(applied));
    }

    #[test]
    fn outcome_decode_rejects_unknown_code_and_kind_mismatch() {
        let unknown = r#"{"work_id":"w","status":"conflicted","applied":[],"conflicts":[{"field_id":"amount","code":"NOPE","kind":"conflict"}]}"#;
        assert_eq!(
            outcome_from_json(unknown).unwrap_err().code,
            "BRANCH_OFFLINE_SOURCE_INVALID"
        );
        let mismatched = r#"{"work_id":"w","status":"conflicted","applied":[],"conflicts":[{"field_id":"amount","code":"FIELD_SHARING_REVOKED","kind":"forbidden"}]}"#;
        assert_eq!(
            outcome_from_json(mismatched).unwrap_err().code,
            "BRANCH_OFFLINE_SOURCE_INVALID"
        );
    }

    #[test]
    fn every_statement_is_tenant_scoped() {
        for sql in [
            INSERT_WORK,
            WORK_HASH,
            LOAD_QUEUED,
            UPSERT_OUTCOME,
            LOAD_OUTCOME,
            LOAD_POLICIES,
            LOAD_REVOKED,
            DELETE_POLICIES,
            DELETE_REVOKED,
            INSERT_POLICY,
            INSERT_REVOKED,
        ] {
            assert!(sql.contains("company_id"), "{sql} lacks tenant column");
            assert!(!sql.contains('?'), "{sql} uses placeholder style");
        }
        for sql in [
            WORK_HASH,
            LOAD_QUEUED,
            LOAD_OUTCOME,
            LOAD_POLICIES,
            LOAD_REVOKED,
            DELETE_POLICIES,
            DELETE_REVOKED,
        ] {
            assert!(
                sql.contains("company_id=$1"),
                "{sql} lacks tenant predicate"
            );
        }
        for sql in [INSERT_WORK, UPSERT_OUTCOME, INSERT_POLICY, INSERT_REVOKED] {
            assert!(sql.contains("VALUES($1"), "{sql} lacks tenant bind");
        }
        assert!(LOAD_QUEUED.contains("branch_id=$2"));
        assert!(LOAD_QUEUED.contains("NOT EXISTS"));
        assert!(LOAD_QUEUED.contains("branch_offline_outcomes"));
        assert!(LOAD_QUEUED.contains("work_id=branch_offline_work.work_id"));
        assert!(LOAD_POLICIES.contains("branch_id=$2"));
        assert!(LOAD_REVOKED.contains("branch_id=$2"));
    }

    #[test]
    fn payload_hash_is_stable_and_sensitive() {
        let work = fixture_work();
        let encoded = work_json(&work);
        assert_eq!(payload_hash(&encoded), payload_hash(&encoded));
        let mut changed = work.clone();
        changed.fields[0].value = 2_200;
        assert_ne!(payload_hash(&encoded), payload_hash(&work_json(&changed)));
    }

    #[test]
    fn tenant_check_rejects_other_company() {
        let mut work = fixture_work();
        assert_eq!(check_tenant("company-1", &work), Ok(()));
        work.company_id = "company-2".to_owned();
        let error = check_tenant("company-1", &work).unwrap_err();
        assert_eq!(error.code, "BRANCH_OFFLINE_TENANT_MISMATCH");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn replacement_validation_rejects_duplicates() {
        let first = policy("amount", FieldMode::Ranged { min: 0, max: 9 }, 1, "rev-1");
        let duplicate = first.clone();
        assert_eq!(
            validate_replacement(&[first, duplicate], &[])
                .unwrap_err()
                .code,
            "BRANCH_OFFLINE_POLICY_INVALID"
        );
        let revoked = RevokedField {
            field_id: "amount".to_owned(),
            revoked_at: 0,
        };
        assert_eq!(
            validate_replacement(&[], &[revoked]).unwrap_err().code,
            "BRANCH_OFFLINE_POLICY_INVALID"
        );
        assert_eq!(
            validate_replacement(
                &[policy("amount", FieldMode::Locked, 1, "rev-1")],
                &[RevokedField {
                    field_id: "note".to_owned(),
                    revoked_at: 5,
                }],
            ),
            Ok(())
        );
    }
}
