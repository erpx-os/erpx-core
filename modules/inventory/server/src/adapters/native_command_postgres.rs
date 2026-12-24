//! Owner Postgres adapter for native Inventory write statements. The only place
//! in the migrated path that holds SQL text; it executes admitted statements on
//! the caller-owned serializable connection and never opens a transaction.
use crate::application::native_command::{
    NativeCommandFuture, NativeCommandRepository, Receipt,
};
use crate::domain::native_command;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::postgres::PgArguments;
use sqlx::query::Query;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

pub struct PgNativeCommandRepository<'a> {
    connection: &'a mut PgConnection,
    user: String,
    company: String,
    branch: Option<String>,
}

impl<'a> PgNativeCommandRepository<'a> {
    pub fn new(connection: &'a mut PgConnection, actor: &native_command::ActorScope) -> Self {
        Self {
            connection,
            user: actor.user.clone(),
            company: actor.company.clone(),
            branch: actor.branch.clone(),
        }
    }
}

fn replay_rows(
    stored_actor: &str,
    authority: Option<&str>,
    result: &str,
    user: &str,
    company: &str,
    branch: Option<&str>,
) -> Result<u64, BusinessError> {
    let parsed = authority.and_then(|text| serde_json::from_str::<Value>(text).ok());
    let stored_company = parsed
        .as_ref()
        .and_then(|value| value.get("companyId"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let stored_branch = parsed
        .as_ref()
        .and_then(|value| value.get("branchId"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    if stored_actor != user
        || stored_company.as_deref() != Some(company)
        || stored_branch.as_deref() != branch
    {
        return Err(native_command::conflict());
    }
    Ok(serde_json::from_str::<Value>(result)
        .ok()
        .and_then(|value| {
            value
                .as_object()
                .and_then(|object| object.get("rows"))
                .and_then(Value::as_u64)
        })
        .unwrap_or(0))
}

type BoundQuery<'q> = Query<'q, sqlx::Postgres, PgArguments>;

fn bind_error() -> BusinessError {
    BusinessError::invalid(
        "INVENTORY_NATIVE_COMMAND_BIND_INVALID",
        "Use one bounded native Inventory command.",
    )
}

fn bind(
    query: BoundQuery<'_>,
    value: Value,
) -> Result<BoundQuery<'_>, BusinessError> {
    Ok(match value {
        Value::Null => query.bind(Option::<&str>::None),
        Value::Bool(flag) => query.bind(flag),
        Value::Number(number) => match number.as_i64() {
            Some(integer) => query.bind(integer),
            None => return Err(bind_error()),
        },
        Value::String(text) => query.bind(text),
        Value::Array(items) => {
            if !items.is_empty() && items.iter().all(|i| matches!(i, Value::String(_))) {
                query.bind(
                    items
                        .into_iter()
                        .map(|i| i.as_str().unwrap_or_default().to_owned())
                        .collect::<Vec<_>>(),
                )
            } else if !items.is_empty()
                && items.iter().all(|i| matches!(i, Value::Number(_)))
            {
                let mut integers = Vec::with_capacity(items.len());
                for item in items {
                    match item.as_i64() {
                        Some(integer) => integers.push(integer),
                        None => return Err(bind_error()),
                    }
                }
                query.bind(integers)
            } else {
                return Err(bind_error());
            }
        }
        Value::Object(_) => return Err(bind_error()),
    })
}

fn bind_batch(
    mut query: BoundQuery<'_>,
    values: Vec<Value>,
) -> Result<BoundQuery<'_>, BusinessError> {
    for value in values {
        query = bind(query, value)?;
    }
    Ok(query)
}

impl NativeCommandRepository for PgNativeCommandRepository<'_> {
    fn connection(&mut self) -> Option<&mut PgConnection> {
        Some(&mut *self.connection)
    }

    fn probe_receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> NativeCommandFuture<'a, Option<Receipt>> {
        Box::pin(async move {
            if !self.connection.is_in_transaction() {
                return Err(native_command::unavailable());
            }
            let row = sqlx::query(
                AssertSqlSafe(
                    "SELECT request_hash,result_json,actor_id,authority_json FROM command_receipts WHERE command_id=$1",
                ),
            )
            .bind(key)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(|_| native_command::unavailable())?;
            match row {
                None => Ok(None),
                Some(row) => {
                    let stored: String = row
                        .try_get("request_hash")
                        .map_err(|_| native_command::unavailable())?;
                    let result: String = row
                        .try_get("result_json")
                        .map_err(|_| native_command::unavailable())?;
                    let stored_actor: String = row
                        .try_get("actor_id")
                        .map_err(|_| native_command::unavailable())?;
                    let authority: Option<String> = row
                        .try_get("authority_json")
                        .map_err(|_| native_command::unavailable())?;
                    let rows = replay_rows(
                        &stored_actor,
                        authority.as_deref(),
                        &result,
                        &self.user,
                        &self.company,
                        self.branch.as_deref(),
                    )?;
                    Ok(Some(Receipt {
                        fingerprint: stored,
                        rows,
                    }))
                }
            }
        })
    }

    fn execute<'a>(
        &'a mut self,
        sql: &'static str,
        values: Vec<Value>,
        _key: &'a str,
    ) -> NativeCommandFuture<'a, u64> {
        Box::pin(async move {
            if !self.connection.is_in_transaction() {
                return Err(native_command::unavailable());
            }
            let query = bind_batch(sqlx::query(AssertSqlSafe(sql)), values)?;
            let result = query
                .execute(&mut *self.connection)
                .await
                .map_err(|_| native_command::unavailable())?;
            Ok(result.rows_affected())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scalar_and_array_values_are_accepted_by_the_binder() {
        let mut query = sqlx::query(AssertSqlSafe(
            "UPDATE t SET a=$1,b=$2,c=$3,d=$4,e=$5 WHERE id=$6",
        ));
        for value in [
            json!("text"),
            json!(42),
            json!(true),
            json!(["a", "b"]),
            json!([1, 2]),
            json!(null),
        ] {
            query = bind(query, value).expect("typed bind");
        }
        let _ = query;
    }

    #[test]
    fn replay_conflicts_across_user_company_and_missing_authority() {
        let authority = r#"{"companyId":"company-1","branchId":"branch-1","assignmentId":"assignment-1"}"#;
        let result = r#"{"kind":"inventory_stmt_9","rows":7}"#;
        assert_eq!(
            replay_rows("user-1", Some(authority), result, "user-1", "company-1", Some("branch-1")).unwrap(),
            7
        );
        assert_eq!(
            replay_rows(
                "user-1",
                Some(r#"{"companyId":"company-1","assignmentId":"assignment-1"}"#),
                result,
                "user-1",
                "company-1",
                None,
            )
            .unwrap(),
            7
        );
        for (actor, scope_authority, user, company, branch) in [
            ("user-2", Some(authority), "user-1", "company-1", Some("branch-1")),
            (
                "user-1",
                Some(r#"{"companyId":"company-2","branchId":"branch-1"}"#),
                "user-1",
                "company-1",
                Some("branch-1"),
            ),
            ("user-1", None, "user-1", "company-1", Some("branch-1")),
            (
                "user-1",
                Some(r#"{"assignmentId":"assignment-1"}"#),
                "user-1",
                "company-1",
                Some("branch-1"),
            ),
            ("user-1", Some(authority), "user-1", "company-1", Some("branch-2")),
            ("user-1", Some(authority), "user-1", "company-1", None),
            (
                "user-1",
                Some(r#"{"companyId":"company-1","assignmentId":"assignment-1"}"#),
                "user-1",
                "company-1",
                Some("branch-1"),
            ),
        ] {
            let error = replay_rows(actor, scope_authority, result, user, company, branch).unwrap_err();
            assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
        }
    }

    #[test]
    fn untyped_values_fail_closed_instead_of_falling_back() {
        for value in [
            json!(1.5),
            json!({"k": 1}),
            json!([]),
            json!([1, "a"]),
            json!([1.5, 2]),
        ] {
            let query = sqlx::query(AssertSqlSafe("UPDATE t SET a=$1"));
            assert!(bind(query, value).is_err());
        }
    }
}
