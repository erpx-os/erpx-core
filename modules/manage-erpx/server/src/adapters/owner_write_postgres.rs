use crate::application::owner_write::{OwnerWriteCommand, OwnerWritePort};
use crate::domain::owner_write_registry::{
    ME_COMMAND_RECEIPT,
    ME_ATTACHMENT_VERSION_STEP, ME_BETA_FEEDBACK_INSERT, ME_BETA_INVITATION_ACCEPT,
    ME_BETA_INVITATION_INSERT, ME_BETA_MEMBERSHIP_DELETE, ME_BETA_MEMBERSHIP_INSERT,
};
use crate::adapters::native_owner_guard_sql::guard_statement;
use crate::adapters::native_owner_lock_sql::lock_statement;
use crate::adapters::native_owner_read_sql::{NativeManageReadStatement, read_statement};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use sqlx::{Arguments, Column, Connection, Row, TypeInfo};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::{Database, PgConnection, Postgres, query::Query};

pub type OwnerWriteError = PgTransactionError<BusinessError>;

type BoundQuery<'q> = Query<'q, Postgres, <Postgres as Database>::Arguments>;

pub struct PgOwnerWrite<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgOwnerWrite<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    fn sql(kind: &str) -> Result<&'static str, BusinessError> {
        Ok(match kind {
            ME_ATTACHMENT_VERSION_STEP =>
                "UPDATE company_provisioning SET version=version+1,updated_at=$1 WHERE company_id=$2 AND version=$3",
            ME_BETA_FEEDBACK_INSERT =>
                "INSERT INTO beta_feedback(id,company_id,actor_id,body,created_at) VALUES($1,$2,$3,$4,$5)",
            ME_BETA_MEMBERSHIP_DELETE => "DELETE FROM beta_members WHERE user_id=$1",
            ME_BETA_MEMBERSHIP_INSERT =>
                "INSERT INTO beta_members(user_id,invitation_id,joined_at) VALUES($1,$2,$3) ON CONFLICT DO NOTHING",
            ME_BETA_INVITATION_INSERT =>
                "INSERT INTO beta_team_invitations(id,email,branch_id,invited_by,token_hash,expires_at,created_at,role) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
            ME_BETA_INVITATION_ACCEPT =>
                "UPDATE beta_team_invitations SET accepted_user_id=$1,accepted_at=$2 WHERE id=$3",
            _ => return Err(BusinessError::invalid(
                "MANAGE_ERPX_OWNER_WRITE_INVALID", "Unsupported owner write kind.")),
        })
    }
}

fn bind_one<'q>(query: BoundQuery<'q>, value: &'q Value) -> BoundQuery<'q> {
    match value {
        Value::Null => query.bind(Option::<String>::None),
        Value::Bool(value) => query.bind(*value),
        Value::Number(number) if number.is_i64() => query.bind(number.as_i64().unwrap_or(0)),
        Value::Number(number) if number.is_u64() => {
            query.bind(number.as_u64().unwrap_or(0) as i64)
        }
        Value::Number(number) => query.bind(number.as_f64().unwrap_or(0.0)),
        Value::String(value) => query.bind(value.clone()),
        other => query.bind(other.to_string()),
    }
}

fn bind_all<'q>(mut query: BoundQuery<'q>, values: &'q [Value]) -> BoundQuery<'q> {
    for value in values {
        query = bind_one(query, value);
    }
    query
}

fn dollar_form(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut rest = sql;
    let mut index = 1_usize;
    while let Some(at) = rest.find('?') {
        out.push_str(&rest[..at]);
        out.push('$');
        out.push_str(&index.to_string());
        rest = &rest[at + 1..];
        index += 1;
    }
    out.push_str(rest);
    out
}

fn decode_failed() -> OwnerWriteError {
    PersistenceError::new("MANAGE_ERPX_OWNER_READ_DECODE_FAILED").into()
}

fn cell(row: &sqlx::postgres::PgRow, column: &sqlx::postgres::PgColumn) -> Result<Value, OwnerWriteError> {
    let name = column.name();
    let value = match column.type_info().name() {
        "BOOL" => row
            .try_get::<Option<bool>, _>(name)
            .map_err(|_| decode_failed())?
            .map(Value::from)
            .unwrap_or(Value::Null),
        "INT2" => row
            .try_get::<Option<i16>, _>(name)
            .map_err(|_| decode_failed())?
            .map(|v| Value::from(i64::from(v)))
            .unwrap_or(Value::Null),
        "INT4" => row
            .try_get::<Option<i32>, _>(name)
            .map_err(|_| decode_failed())?
            .map(|v| Value::from(i64::from(v)))
            .unwrap_or(Value::Null),
        "INT8" => row
            .try_get::<Option<i64>, _>(name)
            .map_err(|_| decode_failed())?
            .map(Value::from)
            .unwrap_or(Value::Null),
        "FLOAT4" | "FLOAT8" => row
            .try_get::<Option<f64>, _>(name)
            .map_err(|_| decode_failed())?
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        "JSON" | "JSONB" => row
            .try_get::<Option<Value>, _>(name)
            .map_err(|_| decode_failed())?
            .unwrap_or(Value::Null),
        "NUMERIC" => row
            .try_get::<Option<String>, _>(name)
            .map_err(|_| decode_failed())?
            .map(Value::String)
            .unwrap_or(Value::Null),
        _ => row
            .try_get::<Option<String>, _>(name)
            .map_err(|_| decode_failed())?
            .map(Value::String)
            .unwrap_or(Value::Null),
    };
    Ok(value)
}

fn check_arity(statement: &NativeManageReadStatement, values: &[Value]) -> Result<(), OwnerWriteError> {
    if statement.bind_count != values.len() {
        return Err(BusinessError::invalid(
            "MANAGE_ERPX_OWNER_WRITE_INVALID",
            "Unexpected owner write value count.",
        )
        .into());
    }
    Ok(())
}

fn build_arguments(values: &[Value]) -> Result<sqlx::postgres::PgArguments, OwnerWriteError> {
    let mut arguments = sqlx::postgres::PgArguments::default();
    for value in values {
        match value {
            Value::Null => arguments
                .add(Option::<String>::None)
                .map_err(|_| decode_failed())?,
            Value::Bool(flag) => arguments.add(*flag).map_err(|_| decode_failed())?,
            Value::Number(number) if number.is_i64() => arguments
                .add(number.as_i64().unwrap_or(0))
                .map_err(|_| decode_failed())?,
            Value::Number(number) if number.is_u64() => arguments
                .add(number.as_u64().unwrap_or(0) as i64)
                .map_err(|_| decode_failed())?,
            Value::Number(number) => arguments
                .add(number.as_f64().unwrap_or(0.0))
                .map_err(|_| decode_failed())?,
            Value::String(text) => arguments.add(text.clone()).map_err(|_| decode_failed())?,
            other => arguments.add(other.to_string()).map_err(|_| decode_failed())?,
        };
    }
    Ok(arguments)
}

async fn execute_read(
    connection: &mut PgConnection,
    statement: &NativeManageReadStatement,
    values: &[Value],
) -> Result<Value, OwnerWriteError> {
    check_arity(statement, values)?;
    let sql = dollar_form(statement.sql);
    let rows = sqlx::query_with(sqlx::AssertSqlSafe(sql), build_arguments(values)?)
        .fetch_all(&mut *connection)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        let mut object = serde_json::Map::new();
        for column in row.columns() {
            object.insert(column.name().to_owned(), cell(row, column)?);
        }
        out.push(Value::Object(object));
    }
    Ok(json!({"rows": out}))
}

async fn execute_lock(
    connection: &mut PgConnection,
    statement: &NativeManageReadStatement,
    values: &[Value],
) -> Result<Value, OwnerWriteError> {
    check_arity(statement, values)?;
    let sql = dollar_form(statement.sql);
    sqlx::query_with(sqlx::AssertSqlSafe(sql), build_arguments(values)?)
        .execute(&mut *connection)
        .await?;
    Ok(json!({"locked": true}))
}

async fn execute_guard(
    connection: &mut PgConnection,
    statement: &NativeManageReadStatement,
    values: &[Value],
) -> Result<Value, OwnerWriteError> {
    check_arity(statement, values)?;
    let sql = format!("SELECT ({})", dollar_form(statement.sql));
    let row = sqlx::query_with(sqlx::AssertSqlSafe(sql), build_arguments(values)?)
        .fetch_one(&mut *connection)
        .await?;
    let holds = match row.columns().first() {
        Some(column) => match cell(&row, column)? {
            Value::Bool(value) => value,
            Value::Null => false,
            _ => return Err(decode_failed()),
        },
        None => return Err(decode_failed()),
    };
    Ok(json!({"holds": holds}))
}

fn require_affected(kind: &str, affected: u64) -> Result<(), OwnerWriteError> {
    let required = matches!(kind, ME_ATTACHMENT_VERSION_STEP | ME_BETA_INVITATION_ACCEPT);
    if required && affected != 1 {
        return Err(BusinessError::new(
            erpx_platform_shared_server::public::FailureKind::NotFound,
            "NOT_FOUND",
            "Not found.",
        )
        .into());
    }
    Ok(())
}

async fn write_command_receipt(
    connection: &mut PgConnection,
    command: &OwnerWriteCommand<'_>,
    key: &str,
) -> Result<Value, OwnerWriteError> {
    let text = |index: usize, max: usize| -> Result<&str, OwnerWriteError> {
        command
            .values
            .get(index)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty() && value.chars().count() <= max)
            .ok_or_else(|| {
                BusinessError::invalid(
                    "MANAGE_ERPX_OWNER_WRITE_INVALID",
                    "Invalid command receipt value.",
                )
                .into()
            })
    };
    let operation = text(0, 180)?;
    let record_id = text(1, 200)?;
    let request_hash = text(2, 64)?;
    if request_hash.chars().count() != 64 || !request_hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(BusinessError::invalid(
            "MANAGE_ERPX_OWNER_WRITE_INVALID",
            "Invalid replay fingerprint.",
        )
        .into());
    }
    let result_json = text(3, 64 * 1024)?;
    let authority_json = text(4, 16 * 1024)?;
    let actor_id = text(5, 200)?;
    let assignment_id = text(6, 200)?;
    serde_json::from_str::<Value>(result_json).map_err(|_| {
        BusinessError::invalid("MANAGE_ERPX_OWNER_WRITE_INVALID", "Invalid result JSON.")
    })?;
    serde_json::from_str::<Value>(authority_json).map_err(|_| {
        BusinessError::invalid("MANAGE_ERPX_OWNER_WRITE_INVALID", "Invalid authority JSON.")
    })?;
    let record_version = serde_json::from_str::<Value>(result_json)
        .ok()
        .and_then(|value| value.get("version")?.as_i64())
        .filter(|version| *version >= 1)
        .unwrap_or(1);
    let record_type = operation.split('.').next().unwrap_or(operation);
    let stored = sqlx::query_scalar::<_, String>(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO UPDATE SET command_id=excluded.command_id RETURNING request_hash",
    )
    .bind(key)
    .bind(operation)
    .bind(actor_id)
    .bind(request_hash)
    .bind(record_id)
    .bind(result_json)
    .bind(command.now)
    .bind(authority_json)
    .fetch_one(&mut *connection)
    .await?;
    if stored != request_hash {
        return Err(BusinessError::new(
            erpx_platform_shared_server::public::FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        )
        .into());
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("manage-command-audit-{key}"))
    .bind(key)
    .bind(actor_id)
    .bind(assignment_id)
    .bind(operation)
    .bind(record_type)
    .bind(record_id)
    .bind(record_version)
    .bind("Manage ERPX native command")
    .bind(command.now)
    .bind(authority_json)
    .execute(&mut *connection)
    .await?;
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("manage-command-outbox-{key}"))
    .bind(key)
    .bind(operation)
    .bind(record_type)
    .bind(record_id)
    .bind(record_version)
    .bind(result_json)
    .bind(command.now)
    .execute(&mut *connection)
    .await?;
    Ok(serde_json::json!({"ok": true, "operation": operation}))
}

impl OwnerWritePort for PgOwnerWrite<'_> {
    type Error = OwnerWriteError;

    async fn execute(
        &mut self,
        command: &OwnerWriteCommand<'_>,
        key: &str,
    ) -> Result<Value, Self::Error> {
        if !self.connection.is_in_transaction() {
            return Err(PersistenceError::new("MANAGE_ERPX_OWNER_WRITE_TRANSACTION_REQUIRED").into());
        }
        if command.kind == ME_COMMAND_RECEIPT {
            return write_command_receipt(&mut *self.connection, command, key).await;
        }
        if let Some(statement) = read_statement(command.kind) {
            return execute_read(&mut *self.connection, statement, command.values).await;
        }
        if let Some(statement) = lock_statement(command.kind) {
            return execute_lock(&mut *self.connection, statement, command.values).await;
        }
        if let Some(statement) = guard_statement(command.kind) {
            return execute_guard(&mut *self.connection, statement, command.values).await;
        }
        let sql = Self::sql(command.kind).map_err(OwnerWriteError::from)?;
        let affected = bind_all(sqlx::query(sql), command.values)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
        require_affected(command.kind, affected)?;

        let receipt_id = format!("manage-owner-write:{}:{}", command.kind, key);
        let audit_id = format!("manage-owner-write-audit:{}:{}", command.kind, key);
        let outbox_id = format!("manage-owner-write-outbox:{}:{}", command.kind, key);
        let result = json!({"kind": command.kind, "companyId": command.company_id});
        sqlx::query(
            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
        )
        .bind(&receipt_id)
        .bind(command.kind)
        .bind(command.actor_id)
        .bind(key)
        .bind(command.company_id)
        .bind(&result)
        .bind(command.now)
        .bind(json!({}))
        .execute(&mut *self.connection)
        .await?;
        sqlx::query(
            "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) ON CONFLICT(id) DO NOTHING",
        )
        .bind(&audit_id)
        .bind(&receipt_id)
        .bind(command.actor_id)
        .bind("")
        .bind(command.kind)
        .bind("owner_write")
        .bind(command.company_id)
        .bind(1_i64)
        .bind("Manage ERPX native owner write")
        .bind(command.now)
        .bind(json!({}))
        .execute(&mut *self.connection)
        .await?;
        sqlx::query(
            "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
        )
        .bind(&outbox_id)
        .bind(&receipt_id)
        .bind(format!("{}.written", command.kind))
        .bind("owner_write")
        .bind(command.company_id)
        .bind(1_i64)
        .bind(&result)
        .bind(command.now)
        .execute(&mut *self.connection)
        .await?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::owner_write_registry::{OWNER_READ_KINDS, validate};

    #[test]
    fn dollar_form_numbers_placeholders_in_order() {
        assert_eq!(dollar_form("SELECT ?::text,?"), "SELECT $1::text,$2");
        assert_eq!(dollar_form("LOCK TABLE t"), "LOCK TABLE t");
        assert_eq!(dollar_form("SELECT $1,$2"), "SELECT $1,$2");
    }

    #[test]
    fn every_registered_statement_matches_the_domain_arity_table() {
        assert_eq!(OWNER_READ_KINDS.len(), 24);
        for (kind, arity) in OWNER_READ_KINDS {
            let statement = read_statement(kind)
                .or_else(|| lock_statement(kind))
                .or_else(|| guard_statement(kind))
                .unwrap_or_else(|| panic!("{kind} must resolve in an owner registry"));
            assert_eq!(statement.kind, *kind);
            assert_eq!(statement.bind_count, *arity, "{kind}");
            assert!(validate(kind, *arity).is_ok(), "{kind}");
        }
    }

    #[test]
    fn version_step_and_invitation_accept_require_exactly_one_affected_row() {
        for kind in [ME_ATTACHMENT_VERSION_STEP, ME_BETA_INVITATION_ACCEPT] {
            assert!(require_affected(kind, 1).is_ok(), "{kind}");
            let error = require_affected(kind, 0).unwrap_err();
            match error {
                PgTransactionError::Business(error) => assert_eq!(
                    error.kind,
                    erpx_platform_shared_server::public::FailureKind::NotFound,
                    "{kind}"
                ),
                PgTransactionError::Persistence(error) => {
                    panic!("{kind} must fail as not-found, got persistence {error:?}")
                }
            }
            assert!(require_affected(kind, 2).is_err(), "{kind}");
        }
    }

    #[test]
    fn idempotent_write_kinds_allow_zero_affected_rows() {
        for kind in [
            ME_BETA_MEMBERSHIP_INSERT,
            ME_BETA_MEMBERSHIP_DELETE,
            ME_BETA_FEEDBACK_INSERT,
            ME_BETA_INVITATION_INSERT,
        ] {
            assert!(require_affected(kind, 0).is_ok(), "{kind}");
            assert!(require_affected(kind, 1).is_ok(), "{kind}");
        }
    }
}
