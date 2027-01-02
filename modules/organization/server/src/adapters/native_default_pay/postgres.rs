//! sqlx execution for the native position pay-default save.
//!
//! Statements are the byte-identical Organization owner kinds
//! (`staff_default_position_active`, `staff_default_pay_group`,
//! `staff_default_pay_version`, `position_pay_default_insert`) and the
//! acceptance-read authority predicate, with `?` changed to sqlx `$n`. The
//! pay-group lookup is a read-only projection-subquery SELECT over the
//! People Payroll `hr_pay_groups` relation, the same cross-owner read the
//! acceptance read already uses for placements; no write crosses to that
//! owner. All statements run on one owner unit: authority, active position,
//! matching monthly pay group, version guard, then the insert.

use crate::adapters::native_default_pay::application::{
    DefaultPayStore, SaveOutcome, StoreFuture,
};
use crate::adapters::native_default_pay::domain::{DefaultPayInput, DefaultPayQuery};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::time::{SystemTime, UNIX_EPOCH};

pub const POSITION_SQL: &str = "SELECT id FROM organization_positions WHERE id=$1 AND company_id=$2 AND active=1 AND ($3::text IS NULL OR branch_id=$4) AND ($5::text IS NULL OR department_id=$6)";
pub const PAY_GROUP_SQL: &str = "SELECT id FROM (SELECT \"id\",\"company_id\",\"name\",\"country_code\",\"currency\",\"frequency\",\"timezone\",\"calendar_json\",\"status\",\"created_by\",\"created_at\",\"updated_at\",\"overtime_multiplier_bps\",\"proration_method\",\"schedule_enabled\",\"pay_delay_days\",\"schedule_anchor_date\",\"schedule_version\" FROM hr_pay_groups) hr_pay_groups WHERE id=$1 AND company_id=$2 AND status='active' AND frequency='monthly' AND currency=$3";
pub const VERSION_SQL: &str =
    "SELECT coalesce(max(version),0)::bigint FROM position_pay_defaults WHERE company_id=$1 AND position_id=$2";
pub const INSERT_SQL: &str = "INSERT INTO position_pay_defaults(id,company_id,position_id,version,pay_group_id,currency,monthly_amount_minor,created_by,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)";
/// The retained writer checks `people.manage` on the verified actor with no
/// Holding-only fence, so this predicate drops the spending-template
/// `scope_kind='holding'` clause; the position lookup above enforces the
/// actor's branch/department scope instead.
pub const AUTHORITY_SQL: &str = concat!(
    "SELECT 1 FROM assignments WHERE id=$1 AND company_id=$2 AND iam_role_allows(role,company_id,$3)",
    " AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
    " AND revoked_at IS NULL",
    " AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
    " AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
    " AND valid_from<=$4 AND valid_until>$5",
);
pub const RECEIPT_READ_SQL: &str =
    "SELECT operation,actor_id,record_id,request_hash,result_json FROM command_receipts WHERE command_id=$1 FOR UPDATE";
pub const RECEIPT_INSERT_SQL: &str = "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(command_id) DO NOTHING";
/// The retained commit operation for this save (`savePay` replay/commit).
pub const OPERATION: &str = "position.pay-default.save";

/// Receipt fingerprint over the identity facts the native ingress carries
/// and the exact save input, mirroring the retained `replayCommand`
/// fingerprint shape in `savePay`. As there, the input is the pay-default
/// body and the record is `position-pay-{key}`; the position id is not part
/// of the fingerprint. Role and authority revision are not carried by the
/// native headers, so receipts written here are read back only on this
/// native path.
pub fn fingerprint(query: &DefaultPayQuery, input: &DefaultPayInput, record_id: &str) -> String {
    let source = serde_json::json!({
        "actor": query.user,
        "assignment": query.assignment,
        "company": query.company,
        "branch": query.branch,
        "department": query.department,
        "operation": OPERATION,
        "recordId": record_id,
        "input": {
            "payGroupId": input.pay_group_id,
            "currency": input.currency,
            "monthlyAmount": input.monthly_amount,
            "expectedVersion": input.expected_version,
        },
    })
    .to_string();
    format!("{:x}", Sha256::digest(source.as_bytes()))
}

fn bound(
    operation: &str,
    actor: &str,
    stored_record: &str,
    stored_hash: &str,
    user: &str,
    record: &str,
    digest: &str,
) -> bool {
    operation == OPERATION && actor == user && stored_record == record && stored_hash == digest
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
        "ORGANIZATION_DEFAULT_PAY_UNAVAILABLE",
        "The native position pay-default save is unavailable.",
    )
}

fn now_millis() -> i64 {
    i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis())
        .unwrap_or(i64::MAX)
}

pub struct PgDefaultPay {
    pool: DatabasePool,
}

impl PgDefaultPay {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl DefaultPayStore for PgDefaultPay {
    fn save<'a>(
        &'a self,
        query: &'a DefaultPayQuery,
        position_id: &'a str,
        input: &'a DefaultPayInput,
        record_id: &'a str,
        key: &'a str,
    ) -> StoreFuture<'a, SaveOutcome> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = query.company.clone();
        let user = query.user.clone();
        let assignment = query.assignment.clone();
        let branch = query.branch.clone();
        let department = query.department.clone();
        let position = position_id.to_owned();
        let record = record_id.to_owned();
        let key = key.to_owned();
        let pay_group = input.pay_group_id.clone();
        let currency = input.currency.clone();
        let monthly_amount = input.monthly_amount;
        let expected = input.expected_version;
        let digest = fingerprint(query, input, record_id);
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let user = user.clone();
                let assignment = assignment.clone();
                let branch = branch.clone();
                let department = department.clone();
                let position = position.clone();
                let record = record.clone();
                let key = key.clone();
                let pay_group = pay_group.clone();
                let currency = currency.clone();
                let digest = digest.clone();
                Box::pin(async move {
                    let now = now_millis();
                    let authority = sqlx::query_scalar::<_, i32>(AUTHORITY_SQL)
                        .bind(assignment.as_str())
                        .bind(company.as_str())
                        .bind("people.manage")
                        .bind(now)
                        .bind(now)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?
                        .is_some();
                    if !authority {
                        return Ok(SaveOutcome {
                            authority: false,
                            facts_ok: false,
                            guard_ok: false,
                            replay: None,
                        });
                    }
                    // Idempotent replay read-back before the facts and
                    // version guard, as in `savePay`'s `replay` call: an
                    // exact fingerprint returns the stored result, a
                    // different fingerprint under this key conflicts. This
                    // also covers a same-key retry against another
                    // position, whose insert would otherwise fail on the
                    // record primary key.
                    let receipt = sqlx::query(RECEIPT_READ_SQL)
                        .bind(key.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    if let Some(row) = receipt {
                        let saved: String =
                            row.try_get("request_hash").map_err(|_| unavailable())?;
                        let operation: String =
                            row.try_get("operation").map_err(|_| unavailable())?;
                        let actor: String =
                            row.try_get("actor_id").map_err(|_| unavailable())?;
                        let stored_record: String =
                            row.try_get("record_id").map_err(|_| unavailable())?;
                        if !bound(&operation, &actor, &stored_record, &saved, &user, &record, &digest) {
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
                        if id != record {
                            return Err(idempotency_conflict().into());
                        }
                        let version = value
                            .get("version")
                            .and_then(serde_json::Value::as_i64)
                            .ok_or_else(unavailable)?;
                        return Ok(SaveOutcome {
                            authority: true,
                            facts_ok: true,
                            guard_ok: true,
                            replay: Some((id, version)),
                        });
                    }
                    let position_row = sqlx::query_scalar::<_, String>(POSITION_SQL)
                        .bind(position.as_str())
                        .bind(company.as_str())
                        .bind(branch.as_deref())
                        .bind(branch.as_deref())
                        .bind(department.as_deref())
                        .bind(department.as_deref())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    if position_row.is_none() {
                        return Ok(SaveOutcome {
                            authority: true,
                            facts_ok: false,
                            guard_ok: false,
                            replay: None,
                        });
                    }
                    let group_row = sqlx::query_scalar::<_, String>(PAY_GROUP_SQL)
                        .bind(pay_group.as_str())
                        .bind(company.as_str())
                        .bind(currency.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    if group_row.is_none() {
                        return Ok(SaveOutcome {
                            authority: true,
                            facts_ok: false,
                            guard_ok: false,
                            replay: None,
                        });
                    }
                    let current = sqlx::query_scalar::<_, i64>(VERSION_SQL)
                        .bind(company.as_str())
                        .bind(position.as_str())
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    if current != expected {
                        return Ok(SaveOutcome {
                            authority: true,
                            facts_ok: true,
                            guard_ok: false,
                            replay: None,
                        });
                    }
                    sqlx::query(INSERT_SQL)
                        .bind(record.as_str())
                        .bind(company.as_str())
                        .bind(position.as_str())
                        .bind(expected + 1)
                        .bind(pay_group.as_str())
                        .bind(currency.as_str())
                        .bind(monthly_amount)
                        .bind(user.as_str())
                        .bind(now)
                        .execute(&mut *connection)
                        .await
                        .map_err(|error| match &error {
                            sqlx::Error::Database(database)
                                if database.code().as_deref() == Some("23505") =>
                            {
                                idempotency_conflict()
                            }
                            _ => unavailable(),
                        })?;
                    let result_json =
                        serde_json::json!({"id": record, "version": expected + 1}).to_string();
                    let inserted = sqlx::query(RECEIPT_INSERT_SQL)
                        .bind(key.as_str())
                        .bind(OPERATION)
                        .bind(user.as_str())
                        .bind(digest.as_str())
                        .bind(record.as_str())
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
                        facts_ok: true,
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
        for statement in [POSITION_SQL, PAY_GROUP_SQL, VERSION_SQL, INSERT_SQL] {
            assert!(!statement.contains('?'), "binds must be sqlx placeholders");
            assert!(statement.contains("company_id"), "statement must be Company-keyed");
        }
        assert!(
            POSITION_SQL
                .to_ascii_uppercase()
                .starts_with("SELECT ID FROM ORGANIZATION_POSITIONS")
        );
        assert!(PAY_GROUP_SQL.contains("frequency='monthly'"));
        assert!(VERSION_SQL.contains("coalesce(max(version),0)"));
        assert!(
            INSERT_SQL
                .to_ascii_uppercase()
                .starts_with("INSERT INTO POSITION_PAY_DEFAULTS")
        );
        assert!(AUTHORITY_SQL.contains("iam_role_allows(role,company_id,$3)"));
        assert!(!AUTHORITY_SQL.contains("scope_kind"));
    }

    #[test]
    fn stated_placeholder_counts_match_the_bind_order() {
        assert_eq!(POSITION_SQL.matches('$').count(), 6);
        assert_eq!(PAY_GROUP_SQL.matches('$').count(), 3);
        assert_eq!(VERSION_SQL.matches('$').count(), 2);
        assert_eq!(INSERT_SQL.matches('$').count(), 9);
        assert_eq!(AUTHORITY_SQL.matches('$').count(), 5);
        assert_eq!(RECEIPT_READ_SQL.matches('$').count(), 1);
        assert_eq!(RECEIPT_INSERT_SQL.matches('$').count(), 7);
    }

    fn query() -> DefaultPayQuery {
        DefaultPayQuery {
            company: "acme-co".into(),
            user: "user-1".into(),
            assignment: "assignment-1".into(),
            permissions: vec![
                "people.manage".into(),
                "people.compensation.read".into(),
            ],
            scope: "holding".into(),
            branch: None,
            department: None,
        }
    }

    fn input() -> DefaultPayInput {
        DefaultPayInput {
            pay_group_id: "group-1".into(),
            currency: "THB".into(),
            monthly_amount: 5_000_000,
            expected_version: 2,
        }
    }

    #[test]
    fn fingerprint_is_stable_and_input_sensitive() {
        let record = "position-pay-command-key-1";
        let digest = fingerprint(&query(), &input(), record);
        assert_eq!(digest.len(), 64);
        assert_eq!(digest, fingerprint(&query(), &input(), record));
        let mut changed = input();
        changed.monthly_amount = 6_000_000;
        assert_ne!(digest, fingerprint(&query(), &changed, record));
        let mut changed_actor = query();
        changed_actor.user = "user-2".into();
        assert_ne!(digest, fingerprint(&changed_actor, &input(), record));
        assert_ne!(
            digest,
            fingerprint(&query(), &input(), "position-pay-command-key-2")
        );
    }

    #[test]
    fn receipt_read_selects_persisted_owner_context() {
        for column in ["operation", "actor_id", "record_id", "request_hash", "result_json"] {
            assert!(RECEIPT_READ_SQL.contains(column), "{column}");
        }
        assert!(RECEIPT_READ_SQL.contains("command_receipts WHERE command_id=$1 FOR UPDATE"));
    }

    #[test]
    fn receipt_replay_requires_bound_persisted_context() {
        let record = "position-pay-command-key-1";
        let digest = fingerprint(&query(), &input(), record);
        assert!(bound(OPERATION, "user-1", record, &digest, "user-1", record, &digest));
        assert!(!bound(OPERATION, "user-2", record, &digest, "user-1", record, &digest));
        assert!(!bound(
            "spending.template.save",
            "user-1",
            record,
            &digest,
            "user-1",
            record,
            &digest
        ));
        assert!(!bound(
            OPERATION,
            "user-1",
            "position-pay-command-key-2",
            &digest,
            "user-1",
            record,
            &digest
        ));
        let mut other_company = query();
        other_company.company = "other-co".into();
        assert!(!bound(
            OPERATION,
            "user-1",
            record,
            &digest,
            "user-1",
            record,
            &fingerprint(&other_company, &input(), record)
        ));
    }
}
