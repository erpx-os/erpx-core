use crate::{
    adapters::read_execute::{MAX_ROWS, bind_values, positional_sql, row_to_json},
    application::customer_authority_wave3::{
        CustomerAuthorityWave3Command, plan_customer_authority_wave3,
    },
    domain::customer_authority_wave3::{
        CustomerAuthorityWave3Statement, EVIDENCE_BINDING_VERSION, PORTAL_ACCESS_AUDIT,
    },
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection};

fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_AUTHORITY_WAVE3_TRANSACTION_REQUIRED",
        "The Customer Authority write requires the caller's transaction.",
    )
}

fn stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "CUSTOMER_AUTHORITY_WAVE3_STALE",
        "The Customer Authority binding changed. Review it and try again.",
    )
}

fn business(error: BusinessError) -> PgTransactionError<BusinessError> {
    PgTransactionError::Business(error)
}

pub async fn execute_customer_authority_wave3(
    connection: &mut PgConnection,
    command: &CustomerAuthorityWave3Command,
) -> Result<Value, PgTransactionError<BusinessError>> {
    if !connection.is_in_transaction() {
        return Err(business(transaction_required()));
    }
    let statement = plan_customer_authority_wave3(command).map_err(business)?;
    let sql = positional_sql(&statement.sql, statement.values.len()).map_err(business)?;
    let arguments = bind_values(&statement.values).map_err(business)?;
    if command.kind == PORTAL_ACCESS_AUDIT {
        let rows = sqlx::query_with(sqlx::AssertSqlSafe(sql), arguments)
            .fetch_all(&mut *connection)
            .await
            .map_err(|error| PgTransactionError::Persistence(PersistenceError::from(error)))?;
        if rows.len() > MAX_ROWS {
            return Err(business(crate::adapters::read_execute::unavailable()));
        }
        let rows = rows
            .iter()
            .map(row_to_json)
            .collect::<Result<Vec<_>, _>>()
            .map_err(business)?;
        return Ok(serde_json::json!({"rows": rows}));
    }
    let affected = sqlx::query_with(sqlx::AssertSqlSafe(sql), arguments)
        .execute(&mut *connection)
        .await
        .map_err(|error| PgTransactionError::Persistence(PersistenceError::from(error)))?
        .rows_affected();
    if command.kind == EVIDENCE_BINDING_VERSION && affected != 1 {
        return Err(business(stale()));
    }
    Ok(serde_json::json!({"rowsAffected": affected}))
}

pub async fn customer_authority_wave3_statement(
    connection: &mut PgConnection,
    command: &CustomerAuthorityWave3Command,
) -> Result<CustomerAuthorityWave3Statement, PgTransactionError<BusinessError>> {
    let statement = plan_customer_authority_wave3(command).map_err(business)?;
    let _ = execute_customer_authority_wave3(connection, command).await?;
    Ok(statement)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::customer_authority_wave3::plan;
    use serde_json::json;

    #[test]
    fn planned_statements_convert_to_executable_form() {
        let update = plan(
            EVIDENCE_BINDING_VERSION,
            vec![json!(1), json!("b"), json!("c"), json!(2)],
        )
        .unwrap();
        assert_eq!(
            positional_sql(&update.sql, update.values.len()).unwrap(),
            "UPDATE customer_access_bindings SET version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3 AND version=$4"
        );
        let audit = plan(
            PORTAL_ACCESS_AUDIT,
            vec![
                json!("u"),
                json!("e@x"),
                json!("e@x"),
                json!(1),
                json!("i"),
                json!(2),
                json!("u"),
                json!("u2"),
                json!("o.kind IN ('sales','quote')"),
            ],
        )
        .unwrap();
        let sql = positional_sql(&audit.sql, audit.values.len()).unwrap();
        assert!(!sql.contains('?'), "{sql}");
        assert!(sql.contains("%PREDICATE%") == false, "{sql}");
        assert!(sql.contains("o.kind IN ('sales','quote')"), "{sql}");
    }

    #[test]
    fn stale_version_is_a_conflict_not_silent_success() {
        assert_eq!(stale().code, "CUSTOMER_AUTHORITY_WAVE3_STALE");
        assert_eq!(stale().kind, FailureKind::Conflict);
        assert_eq!(
            transaction_required().code,
            "CUSTOMER_AUTHORITY_WAVE3_TRANSACTION_REQUIRED"
        );
    }
}
