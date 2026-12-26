//! Native Finance attachment target-version guard.
//!
//! This is the owner-owned counterpart of the retired dynamic `UPDATE`
//! writers in `attachments-finance-facts.ts` and
//! `attachments-service-facts.ts`. It runs entirely on the caller's
//! serializable unit: it never opens a pool, commits, retries or mints
//! authority. The composition supplies the already-authorized actor and
//! command key; this adapter rechecks Company scope and the expected target
//! version inside the owner boundary before a single version step, and writes
//! the receipt, audit event and outbox event in the same unit.
use crate::domain::attachment_version::{
    AttachmentVersionTarget, attachment_version_target, require_actor_scope, target_changed,
    target_not_found, unavailable, version_fingerprint,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

pub const VERSION_STEP_OPERATION: &str = "finance.attachment.version-step";

/// Current command identity. The composition supplies this after the retained
/// finance.write capability proof; the adapter never widens it.
#[derive(Clone, Debug)]
pub struct AttachmentVersionActor {
    pub user_id: String,
    pub assignment_id: String,
    pub company_id: String,
    pub role: String,
    pub scope_kind: String,
    pub permissions: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AttachmentVersionStep {
    pub target_type: String,
    pub target_id: String,
    pub changed: bool,
    pub version: i64,
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(
            PersistenceError::new("FINANCE_ATTACHMENT_VERSION_TRANSACTION_REQUIRED").into(),
        );
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(
            PersistenceError::new("FINANCE_ATTACHMENT_VERSION_SERIALIZABLE_REQUIRED").into(),
        );
    }
    Ok(())
}

fn contended(state: Option<&str>) -> bool {
    state == Some("55P03")
}

fn lock_error(error: sqlx::Error) -> Error {
    if contended(
        error
            .as_database_error()
            .and_then(|database| database.code())
            .as_deref(),
    ) {
        PersistenceError::pre_snapshot_lock_conflict(error).into()
    } else {
        error.into()
    }
}

fn resolve(target_type: &str) -> Result<AttachmentVersionTarget, Error> {
    attachment_version_target(target_type)
        .ok_or_else(|| crate::domain::attachment_version::unsupported_target().into())
}

fn require_capability(actor: &AttachmentVersionActor, capability: &str) -> Result<(), Error> {
    if actor.permissions.iter().any(|permission| permission == capability) {
        return Ok(());
    }
    Err(BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
    .into())
}

/// The guard and the step fence the target id identically: an empty or
/// over-long id can never name an allow-listed row in the mounted command
/// (Files `validate` bounds it to 400), so both fail closed as not found
/// before any receipt or row read, never as a fabricated version.
fn require_target_id(target_id: &str) -> Result<(), Error> {
    if target_id.is_empty() || target_id.chars().count() > 400 {
        return Err(crate::domain::attachment_version::target_not_found().into());
    }
    Ok(())
}

/// Audit/outbox record type for an operation: its first two dot segments,
/// e.g. `finance.attachment.version-step` -> `finance_attachment`.
fn record_type(operation: &str) -> String {
    operation.split('.').take(2).collect::<Vec<_>>().join("_")
}

fn current_version_sql(target: AttachmentVersionTarget) -> String {
    let extra_ok = match target.extra {
        Some(extra) => format!("CASE WHEN ({extra}) THEN true ELSE false END"),
        None => "true".to_owned(),
    };
    format!(
        "SELECT company_id,{} AS version,{extra_ok} AS extra_ok FROM {} WHERE id=$1 AND company_id=$2 FOR UPDATE",
        target.column, target.table
    )
}

fn matches_expected(version: i64, extra_ok: bool, expected_version: i64) -> bool {
    extra_ok && version == expected_version
}

/// Lock and read the live version of an allow-listed target under the caller's
/// Company scope. A foreign or missing row is absent, never a fabricated
/// version. All SQL fragments come from the owner allow-list.
async fn current_version(
    c: &mut PgConnection,
    target: AttachmentVersionTarget,
    company_id: &str,
    target_id: &str,
) -> Result<Option<(i64, bool)>, Error> {
    let row = sqlx::query(AssertSqlSafe(current_version_sql(target)))
        .bind(target_id)
        .bind(company_id)
        .fetch_optional(&mut *c)
        .await
        .map_err(lock_error)?;
    row.map(|row| -> Result<(i64, bool), Error> {
        let company: String = row.try_get("company_id").map_err(|_| unavailable())?;
        if company != company_id {
            return Err(crate::domain::attachment_version::scope_forbidden().into());
        }
        let version: i64 = row.try_get("version").map_err(|_| unavailable())?;
        let extra_ok: bool = row.try_get("extra_ok").map_err(|_| unavailable())?;
        Ok((version, extra_ok))
    })
    .transpose()
}

fn conflict() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
    .into()
}

fn replay_matches(
    actor: &AttachmentVersionActor,
    capability: &str,
    target_id: &str,
    request_hash: &str,
    operation: &str,
    actor_id: &str,
    record_id: &str,
    authority: &str,
    saved_hash: &str,
) -> bool {
    if operation != VERSION_STEP_OPERATION
        || actor_id != actor.user_id
        || record_id != target_id
        || saved_hash != request_hash
    {
        return false;
    }
    let Ok(authority) = serde_json::from_str::<serde_json::Value>(authority) else {
        return false;
    };
    authority.get("userId").and_then(|v| v.as_str()) == Some(actor.user_id.as_str())
        && authority.get("assignmentId").and_then(|v| v.as_str())
            == Some(actor.assignment_id.as_str())
        && authority.get("companyId").and_then(|v| v.as_str())
            == Some(actor.company_id.as_str())
        && authority.get("capability").and_then(|v| v.as_str()) == Some(capability)
}

fn result_matches(step: &AttachmentVersionStep, target_type: &str, target_id: &str) -> bool {
    step.target_type == target_type && step.target_id == target_id
}

fn authority_json(actor: &AttachmentVersionActor, capability: &str) -> String {
    json!({
        "userId": actor.user_id,
        "assignmentId": actor.assignment_id,
        "companyId": actor.company_id,
        "role": actor.role,
        "scopeKind": actor.scope_kind,
        "capability": capability,
    })
    .to_string()
}

#[allow(clippy::too_many_arguments)]
async fn retain(
    c: &mut PgConnection,
    actor: &AttachmentVersionActor,
    authority: &str,
    command: &str,
    request_hash: &str,
    record: &str,
    result: &AttachmentVersionStep,
    now: i64,
) -> Result<(), Error> {
    let result_json = serde_json::to_value(result).map_err(|_| unavailable())?;
    sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(command)
    .bind(VERSION_STEP_OPERATION)
    .bind(&actor.user_id)
    .bind(request_hash)
    .bind(record)
    .bind(result_json.to_string())
    .bind(now)
    .bind(authority)
    .execute(&mut *c)
    .await
    .map_err(lock_error)?;
    let record_type = record_type(VERSION_STEP_OPERATION);
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7,$4,$8,$9)",
    )
    .bind(command)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(VERSION_STEP_OPERATION)
    .bind(&record_type)
    .bind(record)
    .bind(result.version)
    .bind(now)
    .bind(authority)
    .execute(&mut *c)
    .await?;
    let payload = json!({
        "authority": serde_json::from_str::<serde_json::Value>(authority).unwrap_or(serde_json::Value::Null),
        "targetType": result.target_type,
        "targetId": result.target_id,
        "companyId": actor.company_id,
        "version": result.version,
    });
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(command)
    .bind(VERSION_STEP_OPERATION)
    .bind(&record_type)
    .bind(record)
    .bind(result.version)
    .bind(payload.to_string())
    .bind(now)
    .execute(&mut *c)
    .await?;
    Ok(())
}

/// Native mirror of the Files `versionGuard` assertion. The guard is checked
/// here, on the caller transaction, against the live row and the caller's
/// Company scope; no transport-supplied assertion substitutes for it.
pub async fn assert_attachment_version(
    c: &mut PgConnection,
    actor: &AttachmentVersionActor,
    target_type: &str,
    target_id: &str,
    expected_version: i64,
) -> Result<(), Error> {
    let target = resolve(target_type)?;
    require_capability(actor, target.capability)?;
    serializable(c).await?;
    require_actor_scope(
        &actor.company_id,
        &actor.assignment_id,
        &actor.user_id,
        &actor.scope_kind,
    )
    .map_err(Error::Business)?;
    if expected_version <= 0 {
        return Err(crate::domain::attachment_version::invalid_expected_version().into());
    }
    require_target_id(target_id)?;
    let Some((version, extra_ok)) =
        current_version(c, target, &actor.company_id, target_id).await?
    else {
        return Err(target_not_found().into());
    };
    if !matches_expected(version, extra_ok, expected_version) {
        return Err(target_changed().into());
    }
    Ok(())
}

/// Execute the allow-listed, single version step on the caller transaction.
/// A stale expected version is a no-op (no row change, no receipt), matching
/// the retired SQL statement's zero-row result. A successful step writes the
/// receipt, audit event and outbox event in this same unit.
pub async fn bump_attachment_version(
    c: &mut PgConnection,
    actor: &AttachmentVersionActor,
    command: &CommandKey,
    target_type: &str,
    target_id: &str,
    expected_version: i64,
    now: i64,
) -> Result<AttachmentVersionStep, Error> {
    let target = resolve(target_type)?;
    require_capability(actor, target.capability)?;
    serializable(c).await?;
    require_actor_scope(
        &actor.company_id,
        &actor.assignment_id,
        &actor.user_id,
        &actor.scope_kind,
    )
    .map_err(Error::Business)?;
    if expected_version <= 0 {
        return Err(crate::domain::attachment_version::invalid_expected_version().into());
    }
    require_target_id(target_id)?;
    let request_hash = version_fingerprint(
        &actor.user_id,
        &actor.assignment_id,
        &actor.company_id,
        VERSION_STEP_OPERATION,
        target_id,
        expected_version,
        target_type,
    );

    let existing = sqlx::query(
        "SELECT operation,actor_id,record_id,authority_json,request_hash,result_json \
         FROM command_receipts WHERE command_id=$1 FOR UPDATE",
    )
    .bind(command.as_str())
    .fetch_optional(&mut *c)
    .await
    .map_err(lock_error)?;
    if let Some(row) = existing {
        let operation: String = row.try_get("operation").map_err(|_| unavailable())?;
        let actor_id: String = row.try_get("actor_id").map_err(|_| unavailable())?;
        let record_id: String = row.try_get("record_id").map_err(|_| unavailable())?;
        let authority: Option<String> =
            row.try_get("authority_json").map_err(|_| unavailable())?;
        let saved: String = row.try_get("request_hash").map_err(|_| unavailable())?;
        if !replay_matches(
            actor,
            target.capability,
            target_id,
            &request_hash,
            &operation,
            &actor_id,
            &record_id,
            authority.as_deref().unwrap_or(""),
            &saved,
        ) {
            return Err(conflict());
        }
        let raw: Option<String> = row.try_get("result_json").map_err(|_| unavailable())?;
        let step = raw
            .and_then(|value| serde_json::from_str::<AttachmentVersionStep>(&value).ok())
            .ok_or_else(|| Error::Business(unavailable()))?;
        if !result_matches(&step, target_type, target_id) {
            return Err(conflict());
        }
        return Ok(step);
    }

    let Some((version, extra_ok)) =
        current_version(c, target, &actor.company_id, target_id).await?
    else {
        return Err(target_not_found().into());
    };
    if !matches_expected(version, extra_ok, expected_version) {
        return Ok(AttachmentVersionStep {
            target_type: target_type.to_owned(),
            target_id: target_id.to_owned(),
            changed: false,
            version,
        });
    }

    let sql = target.step_update();
    let updated = if target.updated_at {
        sqlx::query(AssertSqlSafe(sql))
            .bind(now)
            .bind(target_id)
            .bind(expected_version)
            .bind(&actor.company_id)
            .execute(&mut *c)
            .await?
            .rows_affected()
    } else {
        sqlx::query(AssertSqlSafe(sql))
            .bind(target_id)
            .bind(expected_version)
            .bind(&actor.company_id)
            .execute(&mut *c)
            .await?
            .rows_affected()
    };
    if updated == 0 {
        return Ok(AttachmentVersionStep {
            target_type: target_type.to_owned(),
            target_id: target_id.to_owned(),
            changed: false,
            version,
        });
    }
    let result = AttachmentVersionStep {
        target_type: target_type.to_owned(),
        target_id: target_id.to_owned(),
        changed: true,
        version: expected_version + 1,
    };
    retain(
        c,
        actor,
        &authority_json(actor, target.capability),
        command.as_str(),
        &request_hash,
        target_id,
        &result,
        now,
    )
    .await?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> AttachmentVersionActor {
        AttachmentVersionActor {
            user_id: "user-1".to_owned(),
            assignment_id: "grant-1".to_owned(),
            company_id: "co".to_owned(),
            role: "finance_writer".to_owned(),
            scope_kind: "company".to_owned(),
            permissions: vec!["finance.write".to_owned()],
        }
    }

    fn business_code(error: Error) -> &'static str {
        match error {
            Error::Business(error) => error.code,
            other => panic!("expected a business refusal, got {other:?}"),
        }
    }

    #[test]
    fn resolve_fails_closed_for_unknown_or_injected_targets() {
        for target in [
            "finance_unknown",
            "",
            "finance_journal; DROP TABLE finance_journals",
            "FINANCE_JOURNAL",
        ] {
            assert_eq!(
                business_code(resolve(target).unwrap_err()),
                "ATTACHMENT_TARGET_UNSUPPORTED",
                "{target} must fail closed"
            );
        }
        let journal = resolve("finance_journal").unwrap();
        assert_eq!(journal.table, "finance_journals");
        assert_eq!(journal.column, "version");
        assert_eq!(journal.capability, "finance.write");
        let payment = resolve("finance_payment").unwrap();
        assert_eq!(payment.table, "finance_payments");
        assert_eq!(payment.capability, "finance.pay");
        let period = resolve("finance_period").unwrap();
        assert_eq!(period.column, "close_version");
        assert!(!period.updated_at);
    }

    #[test]
    fn capability_gate_requires_exact_permission() {
        assert!(require_capability(&actor(), "finance.write").is_ok());
        let mut wrong = actor();
        wrong.permissions = vec!["finance.pay".to_owned()];
        assert!(require_capability(&wrong, "finance.pay").is_ok());
        assert_eq!(
            business_code(require_capability(&wrong, "finance.write").unwrap_err()),
            "PERMISSION_REQUIRED"
        );
        let mut absent = actor();
        absent.permissions = Vec::new();
        assert_eq!(
            business_code(require_capability(&absent, "finance.write").unwrap_err()),
            "PERMISSION_REQUIRED"
        );
        let mut near = actor();
        near.permissions = vec!["FINANCE.WRITE".to_owned(), "finance.write ".to_owned()];
        assert_eq!(
            business_code(require_capability(&near, "finance.write").unwrap_err()),
            "PERMISSION_REQUIRED"
        );
        assert_eq!(
            business_code(
                require_capability(&actor(), resolve("finance_payment").unwrap().capability)
                    .unwrap_err()
            ),
            "PERMISSION_REQUIRED"
        );
    }

    #[test]
    fn guard_and_step_share_the_same_target_id_fence() {
        assert_eq!(
            business_code(require_target_id("").unwrap_err()),
            "ATTACHMENT_TARGET_NOT_FOUND"
        );
        assert_eq!(
            business_code(require_target_id(&"x".repeat(401)).unwrap_err()),
            "ATTACHMENT_TARGET_NOT_FOUND"
        );
        assert!(require_target_id("journal-1").is_ok());
        assert!(require_target_id(&"x".repeat(400)).is_ok());
    }

    #[test]
    fn authority_json_carries_exact_actor_and_capability_facts() {
        let value: serde_json::Value =
            serde_json::from_str(&authority_json(&actor(), "finance.pay")).unwrap();
        assert_eq!(
            value,
            json!({
                "userId": "user-1",
                "assignmentId": "grant-1",
                "companyId": "co",
                "role": "finance_writer",
                "scopeKind": "company",
                "capability": "finance.pay",
            })
        );
    }

    #[test]
    fn operation_and_record_type_keep_the_retained_receipt_shape() {
        assert_eq!(VERSION_STEP_OPERATION, "finance.attachment.version-step");
        assert_eq!(record_type(VERSION_STEP_OPERATION), "finance_attachment");
        let step = AttachmentVersionStep {
            target_type: "finance_journal".to_owned(),
            target_id: "journal-1".to_owned(),
            changed: true,
            version: 2,
        };
        let stored = serde_json::to_string(&step).unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&stored).unwrap(),
            json!({
                "target_type": "finance_journal",
                "target_id": "journal-1",
                "changed": true,
                "version": 2,
            })
        );
        assert_eq!(
            serde_json::from_str::<AttachmentVersionStep>(&stored).unwrap(),
            step
        );
    }

    #[test]
    fn replay_requires_operation_actor_record_and_tenant_binding() {
        let actor = actor();
        let hash = version_fingerprint(
            "user-1",
            "grant-1",
            "co",
            VERSION_STEP_OPERATION,
            "journal-1",
            1,
            "finance_journal",
        );
        let authority = authority_json(&actor, "finance.write");
        let matches = |operation: &str,
                       actor_id: &str,
                       record_id: &str,
                       authority: &str,
                       capability: &str,
                       hash_arg: &str| {
            replay_matches(
                &actor,
                capability,
                "journal-1",
                &hash,
                operation,
                actor_id,
                record_id,
                authority,
                hash_arg,
            )
        };
        assert!(matches(
            VERSION_STEP_OPERATION,
            "user-1",
            "journal-1",
            &authority,
            "finance.write",
            &hash
        ));
        assert!(!matches(
            "finance.invoice.post",
            "user-1",
            "journal-1",
            &authority,
            "finance.write",
            &hash
        ));
        assert!(!matches(
            VERSION_STEP_OPERATION,
            "user-2",
            "journal-1",
            &authority,
            "finance.write",
            &hash
        ));
        assert!(!matches(
            VERSION_STEP_OPERATION,
            "user-1",
            "journal-2",
            &authority,
            "finance.write",
            &hash
        ));
        assert!(!matches(
            VERSION_STEP_OPERATION,
            "user-1",
            "journal-1",
            &authority,
            "finance.pay",
            &hash
        ));
        assert!(!matches(
            VERSION_STEP_OPERATION,
            "user-1",
            "journal-1",
            &authority,
            "finance.write",
            "other-hash"
        ));
        let mut other = actor.clone();
        other.company_id = "other".to_owned();
        assert!(!matches(
            VERSION_STEP_OPERATION,
            "user-1",
            "journal-1",
            &authority_json(&other, "finance.write"),
            "finance.write",
            &hash
        ));
        let step = AttachmentVersionStep {
            target_type: "finance_payment".to_owned(),
            target_id: "journal-1".to_owned(),
            changed: true,
            version: 2,
        };
        assert!(!result_matches(&step, "finance_journal", "journal-1"));
        assert!(result_matches(&step, "finance_payment", "journal-1"));
    }

    #[test]
    fn current_version_sql_keeps_extra_out_of_where() {
        for (target_type, fragment) in [
            ("finance_billing_correction", "status='draft'"),
            ("finance_tax_identity", "party_id IS NULL AND status='draft'"),
            (
                "finance_business_bill",
                "no_charge_status='draft' AND NOT EXISTS(SELECT 1 FROM finance_business_billing_runs child WHERE child.parent_run_id=finance_business_billing_runs.id)",
            ),
        ] {
            let sql = current_version_sql(resolve(target_type).unwrap());
            assert!(
                sql.contains(&format!("CASE WHEN ({fragment}) THEN true ELSE false END AS extra_ok")),
                "{target_type}: {sql}"
            );
            assert_eq!(
                sql.rsplit(" WHERE ").next(),
                Some("id=$1 AND company_id=$2 FOR UPDATE"),
                "{target_type}: {sql}"
            );
        }
        let sql = current_version_sql(resolve("finance_journal").unwrap());
        assert!(sql.contains("true AS extra_ok"), "{sql}");
        assert_eq!(
            sql.rsplit(" WHERE ").next(),
            Some("id=$1 AND company_id=$2 FOR UPDATE")
        );
    }

    #[test]
    fn matches_expected_requires_extra_and_version() {
        assert!(matches_expected(2, true, 2));
        assert!(!matches_expected(2, false, 2));
        assert!(!matches_expected(3, true, 2));
        assert!(!matches_expected(3, false, 2));
    }

    #[test]
    fn lock_contended_is_55p03_only() {
        assert!(contended(Some("55P03")));
        assert!(!contended(Some("40001")));
        assert!(!contended(Some("40P01")));
        assert!(!contended(None));
    }

    #[derive(Debug)]
    struct DbError(&'static str);

    impl std::fmt::Display for DbError {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str(self.0)
        }
    }

    impl std::error::Error for DbError {}

    impl sqlx::error::DatabaseError for DbError {
        fn message(&self) -> &str {
            self.0
        }

        fn code(&self) -> Option<std::borrow::Cow<'_, str>> {
            Some(self.0.into())
        }

        fn kind(&self) -> sqlx::error::ErrorKind {
            sqlx::error::ErrorKind::Other
        }

        fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
            self
        }

        fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
            self
        }

        fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
            self
        }
    }

    #[test]
    fn lock_error_maps_only_55p03_to_retryable_contention() {
        let contended_error = lock_error(sqlx::Error::Database(Box::new(DbError("55P03"))));
        match contended_error {
            Error::Persistence(error) => {
                assert_eq!(error.code, "PRE_SNAPSHOT_LOCK_CONTENDED");
                assert!(error.retryable());
            }
            other => panic!("expected retryable contention, got {other:?}"),
        }
        let plain_error = lock_error(sqlx::Error::Database(Box::new(DbError("23505"))));
        match plain_error {
            Error::Persistence(error) => {
                assert_eq!(error.code, "POSTGRES_OPERATION_FAILED");
                assert!(!error.retryable());
            }
            other => panic!("expected ordinary persistence failure, got {other:?}"),
        }
    }
}
