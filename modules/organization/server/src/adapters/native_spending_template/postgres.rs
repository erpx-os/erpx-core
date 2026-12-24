//! sqlx execution for the native spending-template save.
//!
//! Statements are the byte-identical Organization owner kinds
//! (`spending_template_read` guard condition, `spending_template_publish`,
//! `spending_active_position`) and the acceptance-read authority predicate,
//! with `?` changed to sqlx `$n`. All run on one owner unit: authority,
//! selector positions, version guard, then the publish upsert.

use crate::adapters::native_spending_template::application::{SaveOutcome, SpendingStore, StoreFuture};
use crate::adapters::native_spending_template::domain::{SpendingInput, SpendingQuery};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::collections::BTreeSet;
use std::time::{SystemTime, UNIX_EPOCH};

pub const ACTIVE_POSITION_SQL: &str =
    "SELECT 1 FROM organization_positions WHERE id=$1 AND company_id=$2 AND active=1";
pub const GUARD_SQL: &str =
    "SELECT COALESCE((SELECT version FROM spending_approval_templates WHERE company_id=$1),1)=$2";
pub const PUBLISH_SQL: &str = "INSERT INTO spending_approval_templates(company_id,version,exceptions_json,reason,updated_by,updated_at) VALUES($1,$2,CAST($3 AS text)::jsonb,$4,$5,$6) ON CONFLICT(company_id) DO UPDATE SET version=excluded.version,exceptions_json=excluded.exceptions_json,reason=excluded.reason,updated_by=excluded.updated_by,updated_at=excluded.updated_at";
pub const AUTHORITY_SQL: &str = concat!(
    "SELECT 1 FROM assignments WHERE id=$1 AND company_id=$2 AND iam_role_allows(role,company_id,$3)",
    " AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
    " AND scope_kind='holding' AND revoked_at IS NULL",
    " AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
    " AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
    " AND valid_from<=$4 AND valid_until>$5",
);
pub const RECEIPT_READ_SQL: &str =
    "SELECT operation,actor_id,record_id,request_hash,result_json FROM command_receipts WHERE command_id=$1 FOR UPDATE";
pub const RECEIPT_INSERT_SQL: &str = "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(command_id) DO NOTHING";
/// The retained commit operation for this save (`nativePpLedgerCommit`).
pub const OPERATION: &str = "spending.template.save";

/// Receipt fingerprint over the identity facts the native ingress carries
/// and the exact save input, mirroring the retained `replayCommand`
/// fingerprint shape (actor, assignment, company, branch, department,
/// operation, record, input) with the Company as the record. Role and
/// authority revision are not carried by the native headers, so receipts
/// written here are read back only on this native path.
pub fn fingerprint(query: &SpendingQuery, input: &SpendingInput) -> String {
    let exceptions: Vec<serde_json::Value> = input
        .exceptions
        .iter()
        .map(|exception| {
            serde_json::json!({
                "positionId": &exception.position_id,
                "requestKind": &exception.request_kind,
                "action": exception.action,
                "supervisorUserId": &exception.supervisor_user_id,
                "reason": exception.reason,
            })
        })
        .collect();
    let source = serde_json::json!({
        "actor": query.user,
        "assignment": query.assignment,
        "company": query.company,
        "branch": query.branch,
        "department": query.department,
        "operation": OPERATION,
        "recordId": query.company,
        "input": {
            "expectedVersion": input.expected_version,
            "reason": input.reason,
            "exceptions": exceptions,
        },
    })
    .to_string();
    format!("{:x}", Sha256::digest(source.as_bytes()))
}

fn receipt_bound(
    operation: &str,
    actor: &str,
    record: &str,
    hash: &str,
    user: &str,
    company: &str,
    digest: &str,
) -> bool {
    operation == OPERATION && actor == user && record == company && hash == digest
}

fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ORGANIZATION_SPENDING_TEMPLATE_UNAVAILABLE",
        "The native spending-template save is unavailable.",
    )
}

fn now_millis() -> i64 {
    i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis())
        .unwrap_or(i64::MAX)
}

pub struct PgSpendingTemplate {
    pool: DatabasePool,
}

impl PgSpendingTemplate {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl SpendingStore for PgSpendingTemplate {
    fn save<'a>(
        &'a self,
        query: &'a SpendingQuery,
        input: &'a SpendingInput,
        exceptions_json: &'a str,
        key: &'a str,
        _now: i64,
    ) -> StoreFuture<'a, SaveOutcome> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = query.company.clone();
        let assignment = query.assignment.clone();
        let user = query.user.clone();
        let expected = input.expected_version;
        let reason = input.reason.clone();
        let json = exceptions_json.to_owned();
        let exceptions = input.exceptions.clone();
        let key = key.to_owned();
        let digest = fingerprint(query, input);
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let assignment = assignment.clone();
                let user = user.clone();
                let reason = reason.clone();
                let json = json.clone();
                let exceptions = exceptions.clone();
                let key = key.clone();
                let digest = digest.clone();
                Box::pin(async move {
                    let now = now_millis();
                    let authority = sqlx::query_scalar::<_, i32>(AUTHORITY_SQL)
                        .bind(assignment.as_str())
                        .bind(company.as_str())
                        .bind("organization.manage")
                        .bind(now)
                        .bind(now)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?
                        .is_some();
                    if !authority {
                        return Ok(SaveOutcome {
                            authority: false,
                            selector_invalid: false,
                            inactive_position: None,
                            supervisor_required: false,
                            guard_ok: false,
                            replay: None,
                        });
                    }
                    // Retained `saveSpendingTemplate` loop order, per
                    // exception: selector uniqueness, active position,
                    // named-supervisor presence. The first failure wins, so
                    // an earlier inactive position beats a later unnamed
                    // supervisor.
                    let mut seen: BTreeSet<(Option<String>, Option<String>)> = BTreeSet::new();
                    for exception in &exceptions {
                        let selector = (exception.position_id.clone(), exception.request_kind.clone());
                        if (selector.0.is_none() && selector.1.is_none()) || !seen.insert(selector) {
                            return Ok(SaveOutcome {
                                authority: true,
                                selector_invalid: true,
                                inactive_position: None,
                                supervisor_required: false,
                                guard_ok: false,
                                replay: None,
                            });
                        }
                        if let Some(position) = &exception.position_id {
                            let active = sqlx::query_scalar::<_, i32>(ACTIVE_POSITION_SQL)
                                .bind(position.as_str())
                                .bind(company.as_str())
                                .fetch_optional(&mut *connection)
                                .await
                                .map_err(|_| unavailable())?;
                            if active.is_none() {
                                return Ok(SaveOutcome {
                                    authority: true,
                                    selector_invalid: false,
                                    inactive_position: Some(position.clone()),
                                    supervisor_required: false,
                                    guard_ok: false,
                                    replay: None,
                                });
                            }
                        }
                        if exception.action == "named_supervisor"
                            && exception.supervisor_user_id.is_none()
                        {
                            return Ok(SaveOutcome {
                                authority: true,
                                selector_invalid: false,
                                inactive_position: None,
                                supervisor_required: true,
                                guard_ok: false,
                                replay: None,
                            });
                        }
                    }
                    // Idempotent replay read-back, as in the retained
                    // commit's `replayCommand` before its version guard: the
                    // persisted operation, actor and Company record plus an
                    // exact fingerprint return the stored result; any other
                    // persisted context under this key conflicts before the
                    // stored result is decoded.
                    let receipt = sqlx::query(RECEIPT_READ_SQL)
                        .bind(key.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    if let Some(row) = receipt {
                        let operation: String =
                            row.try_get("operation").map_err(|_| unavailable())?;
                        let actor: String =
                            row.try_get("actor_id").map_err(|_| unavailable())?;
                        let record: String =
                            row.try_get("record_id").map_err(|_| unavailable())?;
                        let saved: String =
                            row.try_get("request_hash").map_err(|_| unavailable())?;
                        if !receipt_bound(
                            &operation,
                            &actor,
                            &record,
                            &saved,
                            &user,
                            &company,
                            &digest,
                        ) {
                            return Err(idempotency_conflict().into());
                        }
                        let raw: Option<String> =
                            row.try_get("result_json").map_err(|_| unavailable())?;
                        let value: serde_json::Value = raw
                            .and_then(|text| serde_json::from_str(&text).ok())
                            .ok_or_else(unavailable)?;
                        let id = value
                            .get("id")
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_owned)
                            .ok_or_else(unavailable)?;
                        let version = value
                            .get("version")
                            .and_then(serde_json::Value::as_i64)
                            .ok_or_else(unavailable)?;
                        return Ok(SaveOutcome {
                            authority: true,
                            selector_invalid: false,
                            inactive_position: None,
                            supervisor_required: false,
                            guard_ok: true,
                            replay: Some((id, version)),
                        });
                    }
                    let guard_ok = sqlx::query_scalar::<_, bool>(GUARD_SQL)
                        .bind(company.as_str())
                        .bind(expected)
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    if !guard_ok {
                        return Ok(SaveOutcome {
                            authority: true,
                            selector_invalid: false,
                            inactive_position: None,
                            supervisor_required: false,
                            guard_ok: false,
                            replay: None,
                        });
                    }
                    sqlx::query(PUBLISH_SQL)
                        .bind(company.as_str())
                        .bind(expected + 1)
                        .bind(json.as_str())
                        .bind(reason.as_str())
                        .bind(user.as_str())
                        .bind(now)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let result_json =
                        serde_json::json!({"id": company, "version": expected + 1}).to_string();
                    let inserted = sqlx::query(RECEIPT_INSERT_SQL)
                        .bind(key.as_str())
                        .bind(OPERATION)
                        .bind(user.as_str())
                        .bind(digest.as_str())
                        .bind(company.as_str())
                        .bind(result_json.as_str())
                        .bind(now)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?
                        .rows_affected();
                    if inserted != 1 {
                        return Err(idempotency_conflict().into());
                    }
                    Ok(SaveOutcome {
                        authority: true,
                        selector_invalid: false,
                        inactive_position: None,
                        supervisor_required: false,
                        guard_ok: true,
                        replay: None,
                    })
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_owner_statement_is_scoped_and_bound() {
        for statement in [ACTIVE_POSITION_SQL, GUARD_SQL, PUBLISH_SQL] {
            assert!(!statement.contains('?'), "binds must be sqlx placeholders");
            assert!(statement.contains("company_id"), "statement must be Company-keyed");
        }
        assert!(ACTIVE_POSITION_SQL.to_ascii_uppercase().starts_with("SELECT 1 FROM ORGANIZATION_POSITIONS"));
        assert!(PUBLISH_SQL.to_ascii_uppercase().starts_with("INSERT INTO SPENDING_APPROVAL_TEMPLATES"));
        assert!(GUARD_SQL.contains("COALESCE"));
        assert!(AUTHORITY_SQL.contains("scope_kind='holding'"));
        assert!(AUTHORITY_SQL.contains("iam_role_allows(role,company_id,$3)"));
    }

    #[test]
    fn stated_placeholder_counts_match_the_bind_order() {
        assert_eq!(ACTIVE_POSITION_SQL.matches('$').count(), 2);
        assert_eq!(GUARD_SQL.matches('$').count(), 2);
        assert_eq!(PUBLISH_SQL.matches('$').count(), 6);
        assert_eq!(AUTHORITY_SQL.matches('$').count(), 5);
        assert_eq!(RECEIPT_READ_SQL.matches('$').count(), 1);
        assert_eq!(RECEIPT_INSERT_SQL.matches('$').count(), 7);
    }

    fn query() -> SpendingQuery {
        SpendingQuery {
            company: "acme-co".into(),
            user: "user-1".into(),
            assignment: "assignment-1".into(),
            permissions: vec!["organization.manage".into()],
            scope: "holding".into(),
            branch: None,
            department: None,
        }
    }

    fn input() -> SpendingInput {
        SpendingInput {
            expected_version: 2,
            reason: "Company default routing".into(),
            exceptions: vec![crate::adapters::native_spending_template::domain::SpendingException {
                position_id: Some("pos-1".into()),
                request_kind: None,
                action: "skip_supervisor".into(),
                supervisor_user_id: None,
                reason: "No supervisor needed".into(),
            }],
        }
    }

    #[test]
    fn fingerprint_is_stable_and_input_sensitive() {
        let digest = fingerprint(&query(), &input());
        assert_eq!(digest.len(), 64);
        assert_eq!(digest, fingerprint(&query(), &input()));
        let mut changed = input();
        changed.reason = "Company default routing revised".into();
        assert_ne!(digest, fingerprint(&query(), &changed));
        let mut changed_actor = query();
        changed_actor.user = "user-2".into();
        assert_ne!(digest, fingerprint(&changed_actor, &input()));
        let mut changed_version = input();
        changed_version.expected_version = 3;
        assert_ne!(digest, fingerprint(&query(), &changed_version));
    }

    #[test]
    fn replay_requires_persisted_actor_company_operation_and_digest() {
        assert!(RECEIPT_READ_SQL.contains("operation,actor_id,record_id,request_hash,result_json"));
        assert!(RECEIPT_READ_SQL.contains("FOR UPDATE"));
        let (query, digest) = (query(), fingerprint(&query(), &input()));
        assert!(receipt_bound(
            OPERATION,
            &query.user,
            &query.company,
            &digest,
            &query.user,
            &query.company,
            &digest,
        ));
        for (operation, actor, record, hash) in [
            (OPERATION, "user-2", query.company.as_str(), digest.as_str()),
            (OPERATION, query.user.as_str(), "other-co", digest.as_str()),
            ("other.operation", query.user.as_str(), query.company.as_str(), digest.as_str()),
        ] {
            assert!(!receipt_bound(
                operation,
                actor,
                record,
                hash,
                &query.user,
                &query.company,
                &digest,
            ));
        }
        let mut other = query();
        other.user = "user-2".into();
        assert!(!receipt_bound(
            OPERATION,
            &query.user,
            &query.company,
            &digest,
            &other.user,
            &other.company,
            &digest,
        ));
        assert!(!receipt_bound(
            OPERATION,
            &query.user,
            &query.company,
            &"0".repeat(64),
            &query.user,
            &query.company,
            &digest,
        ));
    }
}
