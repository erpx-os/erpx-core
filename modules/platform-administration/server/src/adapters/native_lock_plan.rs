//! Native-owned lock-plan registry for Platform Administration's remaining
//! TypeScript guard and source leases.
//!
//! The exact `LOCK TABLE` and row-lock statements formerly embedded in
//! TypeScript adapters live in this owner's JSON contract. Rust binds the
//! contract with `include_str!`; the TypeScript bridge imports the same file and
//! executes the selected statement on the caller's already-open unit, so the
//! lock still covers the caller's transaction. Unknown kinds fail closed and no
//! caller-supplied SQL is accepted.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection};
use sqlx::{Arguments, AssertSqlSafe};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Native-owned lock-plan SQL contract.
pub const PLATFORM_LOCK_PLAN_SOURCES_JSON: &str = include_str!("lock-plan-sources.json");

/// Fixed scheduled release/engineering source lease.
pub const PL_LOCK_SCHEDULED_RELEASE_SOURCES: &str = "pl_lock_scheduled_release_sources";
/// Fixed Company release evidence source lease.
pub const PL_LOCK_RELEASE_ATTACHMENT_SOURCES: &str = "pl_lock_release_attachment_sources";
/// Company release row lock for review/revoke.
pub const PL_LOCK_RELEASE_ROW: &str = "pl_lock_release_row";
/// Production configuration revision share lock.
pub const PL_LOCK_RELEASE_REVISION_SHARE: &str = "pl_lock_release_revision_share";
/// Legal configuration revision share lock.
pub const PL_LOCK_LEGAL_RELEASE_REVISION_SHARE: &str = "pl_lock_legal_release_revision_share";
/// PMS rollout acceptance share lock.
pub const PL_LOCK_RELEASE_ACCEPTANCE_SHARE: &str = "pl_lock_release_acceptance_share";
/// Engineering verification context share lock for social replies.
pub const PL_LOCK_ENGINEERING_REPLY: &str = "pl_lock_engineering_reply";

static LOCKS: OnceLock<BTreeMap<String, String>> = OnceLock::new();

fn locks() -> &'static BTreeMap<String, String> {
    LOCKS.get_or_init(|| {
        serde_json::from_str(PLATFORM_LOCK_PLAN_SOURCES_JSON)
            .expect("platform administration lock-plan SQL contract must be valid JSON")
    })
}

/// Resolve one allow-listed lock kind to its exact owner statement.
pub fn lock_plan_sql(kind: &str) -> Option<&'static str> {
    locks().get(kind).map(String::as_str)
}

/// Every registry kind in stable sorted order.
pub fn lock_plan_kinds() -> impl Iterator<Item = &'static str> {
    locks().keys().map(String::as_str)
}

pub fn lock_plan_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "PLATFORM_LOCK_PLAN_INVALID",
        "Use one allow-listed Platform lock plan with its exact binds.",
    )
}

pub fn lock_plan_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PLATFORM_LOCK_PLAN_UNAVAILABLE",
        "The native Platform lock plan could not be executed.",
    )
}

pub(crate) fn positional_sql(sql: &str) -> String {
    positional_sql_with_count(sql).0
}

pub(crate) fn bind_placeholder_count(sql: &str) -> usize {
    positional_sql_with_count(sql).1
}

fn positional_sql_with_count(sql: &str) -> (String, usize) {
    let mut out = String::with_capacity(sql.chars().count() + 8);
    let mut binds = 0usize;
    let mut chars = sql.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '\'' | '"' => {
                out.push(character);
                while let Some(next) = chars.next() {
                    out.push(next);
                    if next == character {
                        if chars.peek() == Some(&character) {
                            out.push(chars.next().unwrap());
                            continue;
                        }
                        break;
                    }
                }
            }
            '?' => {
                binds += 1;
                out.push('$');
                out.push_str(&binds.to_string());
            }
            _ => out.push(character),
        }
    }
    (out, binds)
}

pub(crate) fn bind_values(values: &[Value]) -> Result<PgArguments, BusinessError> {
    let mut arguments = PgArguments::default();
    for value in values {
        match value {
            Value::Null => arguments
                .add(Option::<String>::None)
                .map_err(|_| lock_plan_invalid())?,
            Value::Bool(flag) => arguments.add(*flag).map_err(|_| lock_plan_invalid())?,
            Value::Number(number) => {
                if let Some(integer) = number.as_i64() {
                    arguments.add(integer).map_err(|_| lock_plan_invalid())?;
                } else if let Some(unsigned) = number.as_u64() {
                    arguments
                        .add(i64::try_from(unsigned).map_err(|_| lock_plan_invalid())?)
                        .map_err(|_| lock_plan_invalid())?;
                } else if let Some(float) = number.as_f64() {
                    arguments.add(float).map_err(|_| lock_plan_invalid())?;
                } else {
                    return Err(lock_plan_invalid());
                }
            }
            Value::String(text) => arguments.add(text.clone()).map_err(|_| lock_plan_invalid())?,
            Value::Array(items) => {
                if items.iter().all(|item| matches!(item, Value::String(_))) {
                    let texts: Vec<String> = items
                        .iter()
                        .map(|item| item.as_str().unwrap_or_default().to_owned())
                        .collect();
                    arguments.add(texts).map_err(|_| lock_plan_invalid())?;
                } else if items.iter().all(|item| matches!(item, Value::Number(_))) {
                    let mut numbers = Vec::with_capacity(items.len());
                    for item in items {
                        numbers.push(
                            item.as_i64()
                                .ok_or_else(lock_plan_invalid)?,
                        );
                    }
                    arguments.add(numbers).map_err(|_| lock_plan_invalid())?;
                } else {
                    return Err(lock_plan_invalid());
                }
            }
            Value::Object(_) => arguments
                .add(value.to_string())
                .map_err(|_| lock_plan_invalid())?,
        }
    }
    Ok(arguments)
}

#[derive(Clone, Debug, PartialEq)]
pub struct LockPlanPayload {
    pub kind: String,
    pub sql: String,
    pub values: Vec<Value>,
}

pub fn lock_plan_payload(kind: &str, values: &[Value]) -> Result<LockPlanPayload, BusinessError> {
    let sql = lock_plan_sql(kind).ok_or_else(lock_plan_invalid)?;
    if bind_placeholder_count(sql) != values.len() {
        return Err(lock_plan_invalid());
    }
    Ok(LockPlanPayload {
        kind: kind.to_owned(),
        sql: sql.to_owned(),
        values: values.to_vec(),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct LockExecution {
    pub kind: String,
    pub sql: String,
    pub values: Vec<Value>,
    pub affected: u64,
}

pub async fn execute_lock_plan(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<LockExecution, BusinessError> {
    let payload = lock_plan_payload(kind, values)?;
    let sql = positional_sql(&payload.sql);
    let arguments = bind_values(&payload.values)?;
    let outcome = sqlx::query_with(AssertSqlSafe(sql), arguments)
        .execute(&mut *connection)
        .await
        .map_err(|_| lock_plan_unavailable())?;
    Ok(LockExecution {
        kind: payload.kind,
        sql: payload.sql,
        values: payload.values,
        affected: outcome.rows_affected(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn sha(value: &str) -> String {
        hex::encode(Sha256::digest(value.as_bytes()))
    }

    #[test]
    fn every_kind_resolves_to_its_exact_lock_statement() {
        for (kind, sql) in [
            (
                PL_LOCK_SCHEDULED_RELEASE_SOURCES,
                "LOCK TABLE company_release_acceptances,company_release_gate_reviews,company_release_revisions,company_legal_release_revisions,engineering_verification_contexts IN SHARE MODE",
            ),
            (
                PL_LOCK_RELEASE_ATTACHMENT_SOURCES,
                "LOCK TABLE company_release_acceptances,company_release_gate_reviews,company_release_events,company_release_revisions IN SHARE ROW EXCLUSIVE MODE",
            ),
            (
                PL_LOCK_RELEASE_ROW,
                "SELECT id FROM company_release_acceptances WHERE company_id=? AND id=? FOR UPDATE",
            ),
            (
                PL_LOCK_RELEASE_REVISION_SHARE,
                "SELECT revision FROM company_release_revisions WHERE company_id=? FOR SHARE",
            ),
            (
                PL_LOCK_LEGAL_RELEASE_REVISION_SHARE,
                "SELECT revision FROM company_legal_release_revisions WHERE company_id=? FOR SHARE",
            ),
            (
                PL_LOCK_RELEASE_ACCEPTANCE_SHARE,
                "SELECT id FROM company_release_acceptances WHERE id=? FOR SHARE",
            ),
            (
                PL_LOCK_ENGINEERING_REPLY,
                "SELECT company_id FROM engineering_verification_contexts WHERE company_id=? FOR SHARE",
            ),
        ] {
            assert_eq!(lock_plan_sql(kind), Some(sql), "{kind}");
            assert!(!sql.contains("INSERT INTO"));
            assert!(!sql.contains("DELETE FROM"));
            assert!(!sql.contains("UPDATE "));
        }
        assert_eq!(lock_plan_sql("pl_lock_unknown"), None);
        assert_eq!(lock_plan_kinds().count(), 7);
    }

    #[test]
    fn payload_carries_full_statement_and_values() {
        let payload = lock_plan_payload(
            PL_LOCK_RELEASE_ROW,
            &[serde_json::json!("company-1"), serde_json::json!("release-1")],
        )
        .unwrap();
        assert_eq!(payload.kind, "pl_lock_release_row");
        assert_eq!(
            payload.sql,
            "SELECT id FROM company_release_acceptances WHERE company_id=? AND id=? FOR UPDATE"
        );
        assert_eq!(payload.values.len(), 2);
        assert_eq!(
            positional_sql(&payload.sql),
            "SELECT id FROM company_release_acceptances WHERE company_id=$1 AND id=$2 FOR UPDATE"
        );
        let table = lock_plan_payload(PL_LOCK_SCHEDULED_RELEASE_SOURCES, &[]).unwrap();
        assert_eq!(positional_sql(&table.sql), table.sql);
        assert!(table.sql.starts_with("LOCK TABLE "));
    }

    #[test]
    fn payload_fails_closed_on_unknown_kind_and_arity() {
        assert!(lock_plan_payload("pl_lock_unknown", &[]).is_err());
        assert!(lock_plan_payload(PL_LOCK_RELEASE_ROW, &[serde_json::json!(1)]).is_err());
        assert!(
            lock_plan_payload(
                PL_LOCK_RELEASE_ROW,
                &[serde_json::json!(1), serde_json::json!(2), serde_json::json!(3)]
            )
            .is_err()
        );
    }

    #[test]
    fn positional_sql_ignores_literals() {
        assert_eq!(
            positional_sql("SELECT '?', ?, \"a?b\", c=?"),
            "SELECT '?', $1, \"a?b\", c=$2"
        );
        assert_eq!(bind_placeholder_count("SELECT '?', ?"), 1);
    }

    #[test]
    fn contract_is_pinned_and_contains_only_locks() {
        assert_eq!(
            sha(PLATFORM_LOCK_PLAN_SOURCES_JSON),
            "1a4b00a7d34bb9f3d4987b99565528b65aab3b665d684e77dbf13fb197e1189c"
        );
        for sql in locks().values() {
            assert!(
                sql.starts_with("LOCK TABLE ")
                    || sql.ends_with(" FOR SHARE")
                    || sql.ends_with(" FOR UPDATE"),
                "{sql}"
            );
        }
    }
}
