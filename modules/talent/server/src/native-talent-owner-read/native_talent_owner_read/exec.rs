//! sqlx/Postgres execution of the native Talent owner read (W1).
//!
//! [`execute_on_connection`] is the caller-unit executor: it runs one
//! allow-listed registry statement on the caller's already-open
//! connection, so the read observes the caller's snapshot and any locks
//! the caller holds stay in place — the executor never begins, commits
//! or rolls back. The HTTP route's [`PgTalentOwnerRead`] opens exactly
//! one owner unit per request through `PgUnitOfWork` and runs the same
//! executor inside it, mirroring the evidence adapter. Registry SQL
//! uses `?` binds; execution renumbers them to Postgres `$n` positionally
//! and binds only validated scalar JSON values. No SQL is accepted from
//! the wire and no lock or guard kind can resolve here.

use crate::native_talent_owner_read::native_talent_owner_read::postgres::PgTalentOwnerRead;
use crate::native_talent_read_sql::adapters_native_talent_read_sql::{NativeTalentReadStatement, read_statement};
use crate::native_talent_owner_read::application_native_talent_owner_read::{
    OwnerReadFuture, OwnerReadQuery, TalentOwnerRead,
};
use crate::native_talent_owner_read::domain_native_talent_owner_read::{apply_actor, invalid, unavailable, validate_values};
use erpx_platform_runtime_server::public::postgres::{
    PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::AssertSqlSafe;

type Error = PgTransactionError<BusinessError>;

#[derive(Clone, Debug, Eq, PartialEq)]
enum Bind {
    Text(String),
    Int(i64),
    Bool(bool),
    Null,
}

fn bind_of(value: &Value) -> Result<Bind, BusinessError> {
    match value {
        Value::Null => Ok(Bind::Null),
        Value::Bool(value) => Ok(Bind::Bool(*value)),
        Value::Number(number) => number.as_i64().map(Bind::Int).ok_or_else(invalid),
        Value::String(value) => Ok(Bind::Text(value.clone())),
        Value::Array(_) | Value::Object(_) => Err(invalid()),
    }
}

/// Renumber registry `?` markers to Postgres `$1..$n` in order. The
/// allow-listed statements carry `?` only as bind markers (the registry
/// tests pin marker count == bind count for these kinds).
fn renumbered(sql: &str, binds: usize) -> Option<String> {
    if sql.matches('?').count() != binds {
        return None;
    }
    let mut out = String::with_capacity(sql.len() + binds * 2);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    Some(out)
}

/// Resolve one allow-listed kind to its registry statement. A kind
/// outside the W1 allow-list is caller-invalid; an allow-listed kind
/// missing from the registry (or with drifted binds) is an owner
/// configuration failure and fails closed as unavailable.
fn owner_statement(
    kind: &str,
    values: &[Value],
) -> Result<&'static NativeTalentReadStatement, BusinessError> {
    validate_values(kind, values)?;
    let statement = read_statement(kind).ok_or_else(unavailable)?;
    if statement.bind_count != values.len() {
        return Err(unavailable());
    }
    Ok(statement)
}

/// Execute one allow-listed owner read on the caller's connection and
/// return complete rows. The caller owns the surrounding unit: this
/// executor takes no lock of its own and changes no transaction state.
pub async fn execute_on_connection(
    connection: &mut sqlx::PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<Vec<Value>, BusinessError> {
    let statement = owner_statement(kind, values)?;
    let sql = renumbered(statement.sql, statement.bind_count).ok_or_else(unavailable)?;
    let mut binds = Vec::with_capacity(values.len());
    for value in values {
        binds.push(bind_of(value)?);
    }
    let wrapped = format!("SELECT row_to_json(x)::text AS row_json FROM ({sql}) x");
    let mut query = sqlx::query_scalar::<_, Option<String>>(AssertSqlSafe(wrapped));
    for bind in binds {
        query = match bind {
            Bind::Text(value) => query.bind(value),
            Bind::Int(value) => query.bind(value),
            Bind::Bool(value) => query.bind(value),
            // Every nullable position in the allow-listed statements is
            // a `?::text` scope bind, so a text-typed null is exact.
            Bind::Null => query.bind(Option::<String>::None),
        };
    }
    let texts = query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let mut rows = Vec::with_capacity(texts.len());
    for text in texts {
        let text = text.ok_or_else(unavailable)?;
        rows.push(serde_json::from_str(&text).map_err(|_| unavailable())?);
    }
    Ok(rows)
}

/// HTTP-route execution: each request runs its single statement
/// inside one `PgUnitOfWork` transaction on the holding pool, so the
/// route read is one consistent snapshot — never a sequence of
/// autocommit statements.
impl TalentOwnerRead for PgTalentOwnerRead {
    fn owner_read<'a>(&'a self, query: &'a OwnerReadQuery) -> OwnerReadFuture<'a, Vec<Value>> {
        let actor = match query.require_actor() {
            Ok(actor) => actor.clone(),
            Err(error) => return Box::pin(async move { Err(error) }),
        };
        let bound = match apply_actor(&query.kind, &query.values, &actor) {
            Ok(values) => values,
            Err(error) => return Box::pin(async move { Err(error) }),
        };
        let unit = PgUnitOfWork::new(self.pool.clone());
        let kind = query.kind.clone();
        let values = bound;
        Box::pin(async move {
            let result = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let kind = kind.clone();
                    let values = values.clone();
                    Box::pin(async move {
                        execute_on_connection(connection, &kind, &values)
                            .await
                            .map_err(Error::Business)
                    })
                })
                .await;
            match result {
                Ok(rows) => Ok(rows),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(unavailable()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_talent_owner_read::domain_native_talent_owner_read::OWNER_READ_KINDS;
    use serde_json::json;

    #[test]
    fn renumbering_is_positional_and_exact() {
        // Registry statements repeat `?` per use and bind_count counts
        // every marker, so sequential renumbering is exact.
        assert_eq!(
            renumbered("a=? AND (?::text IS NULL OR b=?)", 3).as_deref(),
            Some("a=$1 AND ($2::text IS NULL OR b=$3)")
        );
        assert_eq!(renumbered("a=?", 2), None);
        assert_eq!(renumbered("a=1", 0).as_deref(), Some("a=1"));
    }

    #[test]
    fn every_allowlisted_kind_resolves_in_the_registry() {
        for (kind, binds) in OWNER_READ_KINDS {
            let values: Vec<Value> = (0..*binds).map(|_| json!("x")).collect();
            // bind_of/validate accept strings; resolution must find the
            // exact registry statement with the exact bind count.
            let statement = owner_statement(kind, &values).expect("allow-listed kind resolves");
            assert_eq!(statement.kind, *kind);
            assert_eq!(statement.bind_count, *binds);
            assert!(
                statement.sql.starts_with("SELECT ") || statement.sql.starts_with("WITH "),
                "{kind} must be a read"
            );
            for forbidden in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "RETURNING",
                ";",
                "FOR UPDATE",
                "FOR SHARE",
                "LOCK TABLE",
            ] {
                assert!(
                    !statement.sql.contains(forbidden),
                    "{kind} must not mutate or lock: {forbidden}"
                );
            }
            assert_eq!(statement.sql.matches('?').count(), *binds, "{kind}");
            assert!(renumbered(statement.sql, *binds).is_some(), "{kind}");
        }
    }

    #[test]
    fn caller_unit_kinds_never_resolve_here() {
        // Registered caller-unit statements (locks, other images) are
        // still invalid on this route: execution stays with the TS
        // caller-unit transports until their own W2/W4 migrations.
        for kind in [
            "talent_rd_owner_source_locks",
            "talent_rd_attachment_source_locks",
            "talent_rd_package_obligation_locks",
            "talent_rd_package_obligation_facts",
            "talent_rd_assignment_share_lock",
            "talent_rd_candidate_source_image",
            "talent_rd_offer_source_image",
            "talent_rd_requisition_source_image_file",
            "talent_rd_handoff_source_image_file",
            "talent_rd_metric_history",
            "talent_rd_workspace_record_read",
        ] {
            assert!(read_statement(kind).is_some(), "{kind} stays registered");
            let error = owner_statement(kind, &[]).expect_err("not executable here");
            assert_eq!(error.code, "TALENT_OWNER_READ_INVALID", "{kind}");
        }
    }

    #[test]
    fn scalar_binds_convert_and_composite_binds_fail_closed() {
        assert_eq!(
            bind_of(&json!("company-1")).unwrap(),
            Bind::Text("company-1".into())
        );
        assert_eq!(bind_of(&json!(7)).unwrap(), Bind::Int(7));
        assert_eq!(bind_of(&json!(true)).unwrap(), Bind::Bool(true));
        assert_eq!(bind_of(&Value::Null).unwrap(), Bind::Null);
        assert!(bind_of(&json!(1.5)).is_err());
        assert!(bind_of(&json!([1])).is_err());
        assert!(bind_of(&json!({"a": 1})).is_err());
    }
}
