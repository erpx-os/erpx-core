//! Native Files wave-1b Postgres adapter. Executes owner SQL in the caller's
//! serializable unit and writes receipt/audit/outbox rows in that same unit.
use crate::application::files_wave1b::{
    ActorContext, CommandResult, ExecuteCall, FilesCommandFuture, FilesCommandInput,
    FilesCommandPort, actor_id_valid, command_fingerprint, company_binds_match, context_mismatch,
    envelope, idempotency_conflict, resolve_company_binds, unit_error, validate,
};
use crate::domain::files_wave1b::{
    RD_FILES_ORPHAN_REFERENCE, company_bind_indexes, invalid, orphan_reference_sql, sql,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// One caller-unit statement: fixed owner SQL plus positional values.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedStatement {
    pub sql: String,
    pub values: Vec<Value>,
}

fn lit(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// Convert owner `$n` placeholders to the caller's `?` dialect, expanding a
/// repeated parameter into one value per occurrence.
fn question_placeholders(
    statement: &str,
    values: &[Value],
) -> Result<(String, Vec<Value>), BusinessError> {
    let mut sql = String::with_capacity(statement.len());
    let mut expanded = Vec::new();
    let mut chars = statement.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '$' {
            sql.push(ch);
            continue;
        }
        let mut digits = String::new();
        while let Some(next) = chars.peek().copied() {
            if next.is_ascii_digit() {
                digits.push(next);
                chars.next();
            } else {
                break;
            }
        }
        let index: usize = digits.parse().map_err(|_| invalid())?;
        if index == 0 || index > values.len() {
            return Err(invalid());
        }
        let value = values[index - 1].clone();
        sql.push('?');
        expanded.push(value);
    }
    Ok((sql, expanded))
}

/// Plan the full command for execution in the caller's unit. The ledger shape
/// matches the executed path statement-for-statement: the same tables, columns,
/// conflict targets and jsonb_build_object payloads, including the audit row's
/// authority read-back from the receipt written earlier in the same unit. The
/// receipt/outbox result carries the kind and a zero row count because the
/// count is only known after the caller executes the owner statement; the
/// caller's batch result carries the true count. This function never opens a
/// pool, commits, retries or mints authority: validation and SQL ownership
/// stay here, while source/authority rechecks stay in the owner's read and the
/// transport headers only scope rows, never substitute for authority.
fn receipt_assertion() -> PlannedStatement {
    PlannedStatement {
        sql: "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (NOT EXISTS(SELECT 1 FROM command_receipts existing WHERE existing.command_id=? AND NOT (existing.operation=? AND existing.actor_id=? AND existing.request_hash=? AND existing.record_id=?))) THEN 1 ELSE 0 END)".to_owned(),
        values: vec![],
    }
}

pub fn plan(
    company: &CompanyId,
    user_id: &str,
    assignment_id: &str,
    key: &str,
    input: &FilesCommandInput,
) -> Result<Vec<PlannedStatement>, BusinessError> {
    if input.company_id != company.as_str() {
        return Err(context_mismatch());
    }
    if let Some(guard) = crate::domain::files_wave1b::guard_statement(&input.kind) {
        let operation = input.operation.as_deref().ok_or_else(invalid)?;
        if input.values.len() != guard.bind_count {
            return Err(invalid());
        }
        if !actor_id_valid(user_id) || !actor_id_valid(assignment_id) {
            return Err(invalid());
        }
        let indexes = company_bind_indexes(guard.condition);
        if !company_binds_match(&input.values, &indexes, company.as_str()) {
            return Err(context_mismatch());
        }
        let mut resolved = input.values.clone();
        resolve_company_binds(&mut resolved, &indexes, company.as_str());
        let statement = format!(
            "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({}) THEN 1 ELSE 0 END)",
            guard.condition
        );
        let mut values = vec![
            serde_json::Value::String(key.to_owned()),
            serde_json::Value::String(operation.to_owned()),
        ];
        values.extend(resolved.iter().cloned());
        return Ok(vec![PlannedStatement {
            sql: statement,
            values,
        }]);
    }
    if input.kind == RD_FILES_ORPHAN_REFERENCE {
        if input.has_envelope() || input.values.len() != 3 {
            return Err(invalid());
        }
        let table = input.values[0].as_str().ok_or_else(invalid)?;
        let column = input.values[1].as_str().ok_or_else(invalid)?;
        let keys = input.values[2].as_str().ok_or_else(invalid)?;
        let statement =
            orphan_reference_sql(table, column, company.as_str()).ok_or_else(invalid)?;
        let (statement, values) = question_placeholders(
            &statement,
            &[
                Value::String(keys.to_owned()),
                Value::String(company.as_str().to_owned()),
            ],
        )?;
        return Ok(vec![PlannedStatement {
            sql: statement,
            values,
        }]);
    }
    validate(input)?;
    let statement = sql(&input.kind).ok_or_else(invalid)?;
    let indexes = company_bind_indexes(statement);
    if !company_binds_match(&input.values, &indexes, company.as_str()) {
        return Err(context_mismatch());
    }
    let mut resolved_values = input.values.clone();
    resolve_company_binds(&mut resolved_values, &indexes, company.as_str());
    let (statement, statement_values) = question_placeholders(statement, &resolved_values)?;
    // Read kinds carry no write ledger: the statement is executed on the
    // caller's already-open unit, whose read scope is the authority. Returning
    // receipt/audit/outbox here would turn a pure read into a write.
    if crate::domain::files_wave1b::is_read(&input.kind) {
        return Ok(vec![PlannedStatement {
            sql: statement,
            values: statement_values,
        }]);
    }
    if !actor_id_valid(user_id) || !actor_id_valid(assignment_id) {
        return Err(invalid());
    }
    if input.has_envelope() {
        return plan_envelope(
            company,
            user_id,
            assignment_id,
            key,
            input,
            statement,
            statement_values,
        );
    }
    let id = format!("files-{}", key);
    let operation = format!("files.command.{}", input.kind);
    let fingerprint =
        command_fingerprint(&input.kind, &resolved_values, company.as_str(), user_id);
    let mut assertion = receipt_assertion();
    assertion.values = vec![
        Value::String(key.to_owned()),
        Value::String(operation.clone()),
        Value::String(id.clone()),
        Value::String(operation.clone()),
        Value::String(user_id.to_owned()),
        Value::String(fingerprint.clone()),
        Value::String(company.as_str().to_owned()),
    ];
    let receipt = format!(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES({}, {}, {}, {}, {}, jsonb_build_object('kind', {}, 'rows', 0), {}, '{{}}'::jsonb) \
         ON CONFLICT(command_id) DO NOTHING",
        lit(&id),
        lit(&operation),
        lit(user_id),
        lit(&fingerprint),
        lit(company.as_str()),
        lit(&input.kind),
        input.now,
    );
    let audit = format!(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES({}, {}, {}, {}, {}, 'files', {}, 1, 'files-command', {}, (SELECT authority_json FROM command_receipts WHERE command_id = {})) \
         ON CONFLICT(id) DO NOTHING",
        lit(&format!("files-audit-{}", key)),
        lit(&id),
        lit(user_id),
        lit(assignment_id),
        lit(&operation),
        lit(company.as_str()),
        input.now,
        lit(&id),
    );
    let outbox = format!(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES({}, {}, {}, 'files', {}, 1, jsonb_build_object('kind', {}, 'rows', 0), {}) \
         ON CONFLICT(id) DO NOTHING",
        lit(&format!("files-outbox-{}", key)),
        lit(&id),
        lit(&operation),
        lit(company.as_str()),
        lit(&input.kind),
        input.now,
    );
    Ok(vec![
        assertion,
        PlannedStatement {
            sql: statement,
            values: statement_values,
        },
        PlannedStatement {
            sql: receipt,
            values: vec![],
        },
        PlannedStatement {
            sql: audit,
            values: vec![],
        },
        PlannedStatement {
            sql: outbox,
            values: vec![],
        },
    ])
}

/// Plan the caller-envelope ledger exactly as `ledger_envelope` executes it:
/// the caller Idempotency-Key is the receipt command id, the actor and
/// assignment are the caller facts, and the receipt result/authority are the
/// caller's envelope values. The owner statement stays first in the batch.
fn plan_envelope(
    company: &CompanyId,
    user_id: &str,
    assignment_id: &str,
    key: &str,
    input: &FilesCommandInput,
    statement: String,
    statement_values: Vec<Value>,
) -> Result<Vec<PlannedStatement>, BusinessError> {
    let receipt = envelope(input)?;
    if let Some(authority_company) = receipt
        .authority
        .get("companyId")
        .and_then(Value::as_str)
        && authority_company != company.as_str()
    {
        return Err(context_mismatch());
    }
    let mut assertion = receipt_assertion();
    assertion.values = vec![
        Value::String(key.to_owned()),
        Value::String(receipt.operation.clone()),
        Value::String(key.to_owned()),
        Value::String(receipt.operation.clone()),
        Value::String(user_id.to_owned()),
        Value::String(receipt.request_hash.clone()),
        Value::String(receipt.record_id.clone()),
    ];
    let result = serde_json::to_string(&receipt.result).map_err(|_| invalid())?;
    let authority = serde_json::to_string(&receipt.authority).map_err(|_| invalid())?;
    let version = receipt
        .result
        .get("version")
        .and_then(Value::as_i64)
        .filter(|value| *value >= 1)
        .unwrap_or(1);
    let record_type = receipt
        .operation
        .split('.')
        .take(2)
        .collect::<Vec<_>>()
        .join("_");
    let command_receipt = format!(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES({}, {}, {}, {}, {}, {}, {}, {}) ON CONFLICT(command_id) DO UPDATE SET command_id=excluded.command_id",
        lit(key),
        lit(&receipt.operation),
        lit(user_id),
        lit(&receipt.request_hash),
        lit(&receipt.record_id),
        lit(&result),
        input.now,
        lit(&authority),
    );
    let audit = format!(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES({}, {}, {}, {}, {}, {}, {}, {}, {}, {}, (SELECT authority_json FROM command_receipts WHERE command_id = {})) ON CONFLICT(id) DO NOTHING",
        lit(&format!("files-native-audit-{}", key)),
        lit(key),
        lit(user_id),
        lit(assignment_id),
        lit(&receipt.operation),
        lit(&record_type),
        lit(&receipt.record_id),
        version,
        lit(&receipt.operation),
        input.now,
        lit(key),
    );
    let outbox = format!(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES({}, {}, {}, {}, {}, {}, jsonb_build_object('rows', 0), {}) ON CONFLICT(id) DO NOTHING",
        lit(&format!("files-native-outbox-{}", key)),
        lit(key),
        lit(&receipt.operation),
        lit(&record_type),
        lit(&receipt.record_id),
        version,
        input.now,
    );
    Ok(vec![
        assertion,
        PlannedStatement {
            sql: statement,
            values: statement_values,
        },
        PlannedStatement {
            sql: command_receipt,
            values: vec![],
        },
        PlannedStatement {
            sql: audit,
            values: vec![],
        },
        PlannedStatement {
            sql: outbox,
            values: vec![],
        },
    ])
}

pub struct PostgresFilesCommandPort;

impl PostgresFilesCommandPort {
    pub async fn execute(
        connection: &mut PgConnection,
        actor: &ActorContext,
        key: &str,
        operation: &str,
        kind: &str,
        values: &[Value],
        now: i64,
    ) -> Result<CommandResult, Error> {
        let company = &actor.company;
        if !connection.is_in_transaction()
            || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
                .fetch_one(&mut *connection)
                .await?
                != "serializable"
        {
            return Err(
                erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                    "FILES_COMMAND_UNIT_REQUIRED",
                )
                .into(),
            );
        }
        let statement = sql(kind).ok_or_else(invalid)?;
        let indexes = company_bind_indexes(statement);
        if !company_binds_match(values, &indexes, company.as_str()) {
            return Err(PgTransactionError::Business(context_mismatch()));
        }
        let receipt_id = format!("files-{}", key);
        let fingerprint = command_fingerprint(kind, values, company.as_str(), &actor.user_id);
        let prior: Option<(String, String, String, String, Option<String>)> =
            sqlx::query_as(
                "SELECT operation,actor_id,request_hash,record_id,CAST(result_json AS text) FROM command_receipts WHERE command_id=$1 AND actor_id=$2 AND record_id=$3",
            )
            .bind(&receipt_id)
            .bind(&actor.user_id)
            .bind(company.as_str())
            .fetch_optional(&mut *connection)
            .await?;
        if let Some((prior_operation, _, prior_hash, _, prior_result)) = prior {
            if prior_operation != operation || prior_hash != fingerprint {
                return Err(PgTransactionError::Business(idempotency_conflict()));
            }
            let prior_result = prior_result.ok_or_else(|| {
                PgTransactionError::Business(BusinessError::new(
                    FailureKind::Unavailable,
                    "FILES_COMMAND_UNAVAILABLE",
                    "The native Files command unit is unavailable.",
                ))
            })?;
            let parsed: Value = serde_json::from_str(&prior_result).map_err(|_| {
                PgTransactionError::Business(BusinessError::new(
                    FailureKind::Unavailable,
                    "FILES_COMMAND_UNAVAILABLE",
                    "The native Files command unit is unavailable.",
                ))
            })?;
            let rows = parsed
                .get("rows")
                .and_then(Value::as_u64)
                .unwrap_or_default();
            return Ok(CommandResult {
                rows,
                row: None,
                rows_affected: Some(rows),
                batch: None,
            });
        }
        let foreign: Option<String> = sqlx::query_scalar(
            "SELECT command_id FROM command_receipts WHERE command_id=$1",
        )
        .bind(&receipt_id)
        .fetch_optional(&mut *connection)
        .await?;
        if foreign.is_some() {
            return Err(PgTransactionError::Business(idempotency_conflict()));
        }
        let mut query = sqlx::query(statement);
        for value in values {
            query = bind_value(query, value)
                .map_err(|error| PgTransactionError::Business(error))?;
        }
        // Batch kinds are data-modifying CTEs that return one json text column
        // with every affected row, so multi-row RETURNING stays lossless.
        let (rows, row, batch) = if statement.starts_with("WITH ") {
            let fetched = query.fetch_all(&mut *connection).await?;
            let text = fetched
                .first()
                .and_then(|row| row.try_get::<String, _>(0).ok())
                .unwrap_or_else(|| "[]".to_owned());
            let parsed: Value =
                serde_json::from_str(&text).unwrap_or_else(|_| Value::Array(Vec::new()));
            let count = parsed
                .as_array()
                .map(|items| items.len() as u64)
                .unwrap_or(0);
            (count, None, Some(parsed))
        } else {
            let result = query.execute(&mut *connection).await?;
            let rows = result.rows_affected();
            let returning = statement.contains("RETURNING");
            let row = if returning {
                sqlx::query_scalar::<_, String>(
                    "SELECT company_id FROM attachments WHERE id=$1 AND company_id=$2",
                )
                .bind(values.first().and_then(|v| v.as_str()).unwrap_or_default())
                .bind(company.as_str())
                .fetch_optional(&mut *connection)
                    .await?
                    .map(|company_id| serde_json::json!({"company_id": company_id}))
            } else {
                None
            };
            (rows, row, None)
        };
        // Receipt, audit and outbox are part of the same caller-owned unit.
        let id = format!("files-{}", key);
        sqlx::query(
            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
             VALUES($1,$2,$3,$4,$5,$6::jsonb,$7,$8::jsonb) ON CONFLICT(command_id) DO NOTHING",
        )
        .bind(&id)
        .bind(operation)
        .bind(&actor.user_id)
        .bind(&fingerprint)
        .bind(company.as_str())
        .bind(sqlx::types::Json(serde_json::json!({"kind":kind,"rows":rows})))
        .bind(now)
        .bind(sqlx::types::Json(serde_json::json!({})))
        .execute(&mut *connection)
        .await?;
        sqlx::query(
            "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,(SELECT authority_json FROM command_receipts WHERE command_id=$11)) \
             ON CONFLICT(id) DO NOTHING",
        )
        .bind(format!("files-audit-{}", key))
        .bind(&id)
        .bind(&actor.user_id)
        .bind(&actor.assignment_id)
        .bind(operation)
        .bind("files")
        .bind(company.as_str())
        .bind(1_i64)
        .bind("files-command")
        .bind(now)
        .bind(&id)
        .execute(&mut *connection)
        .await?;
        sqlx::query(
            "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
             VALUES($1,$2,$3,$4,$5,$6,$7::jsonb,$8) ON CONFLICT(id) DO NOTHING",
        )
        .bind(format!("files-outbox-{}", key))
        .bind(&id)
        .bind(operation)
        .bind("files")
        .bind(company.as_str())
        .bind(1_i64)
        .bind(sqlx::types::Json(serde_json::json!({"kind":kind,"rows":rows})))
        .bind(now)
        .execute(&mut *connection)
        .await?;
        Ok(CommandResult {
            rows,
            row,
            rows_affected: Some(rows),
            batch,
        })
    }
}

fn bind_value<'a>(
    query: sqlx::query::Query<'a, sqlx::Postgres, sqlx::postgres::PgArguments>,
    value: &'a Value,
) -> Result<sqlx::query::Query<'a, sqlx::Postgres, sqlx::postgres::PgArguments>, BusinessError> {
    match value {
        Value::Null => Ok(query.bind(Option::<String>::None)),
        Value::Bool(value) => Ok(query.bind(*value)),
        Value::Number(value) if value.is_i64() => match value.as_i64() {
            Some(integer) => Ok(query.bind(integer)),
            None => Err(invalid()),
        },
        Value::Number(value) if value.is_u64() => match value.as_u64() {
            Some(integer) if integer <= i64::MAX as u64 => Ok(query.bind(integer as i64)),
            _ => Err(invalid()),
        },
        Value::Number(value) => match value.as_f64() {
            Some(number) if number.is_finite() => Ok(query.bind(number)),
            _ => Err(invalid()),
        },
        Value::String(value) => Ok(query.bind(value.clone())),
        Value::Array(_) | Value::Object(_) => Ok(query.bind(value.to_string())),
    }
}

impl FilesCommandPort for PostgresFilesCommandPort {
    fn execute<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a ActorContext,
        call: ExecuteCall<'a>,
    ) -> FilesCommandFuture<'a, CommandResult> {
        let ExecuteCall {
            key,
            operation,
            kind,
            values,
            now,
        } = call;
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "FILES_COMMAND_UNAVAILABLE",
                    "The native Files command unit is unavailable.",
                ));
            };
            Self::execute(connection, actor, key, operation, kind, values, now)
                .await
                .map_err(unit_error)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(number: i64) -> Value {
        serde_json::json!(number)
    }

    #[test]
    fn placeholders_reject_zero_and_bare_markers() {
        // `$0` has no positional meaning and a bare `$` is never emitted by
        // the owner SQL: both fail closed instead of binding the wrong value.
        assert!(question_placeholders("SELECT $0", &[value(1)]).is_err());
        assert!(question_placeholders("SELECT $", &[value(1)]).is_err());
        assert!(question_placeholders("SELECT $1", &[]).is_err());
    }

    #[test]
    fn placeholders_support_multi_digit_indexes_and_casts() {
        let values: Vec<Value> = (1..=12).map(value).collect();
        let (sql, expanded) =
            question_placeholders("SELECT $10::bigint, $3::text, $10", &values).unwrap();
        assert_eq!(sql, "SELECT ?::bigint, ?::text, ?");
        assert_eq!(expanded, vec![value(10), value(3), value(10)]);
    }

    fn input(kind: &str, values: Vec<Value>) -> FilesCommandInput {
        FilesCommandInput {
            kind: kind.into(),
            values,
            now: 1,
            company_id: "company".into(),
            operation: None,
            record_id: None,
            request_hash: None,
            result: None,
            authority: None,
        }
    }

    #[test]
    fn bind_value_rejects_numbers_it_cannot_bind_declared() {
        let query = sqlx::query("SELECT $1");
        assert!(bind_value(query, &serde_json::json!(i64::MAX)).is_ok());
        let query = sqlx::query("SELECT $1");
        assert!(bind_value(query, &serde_json::json!(u64::MAX)).is_err());
        let query = sqlx::query("SELECT $1");
        assert!(bind_value(query, &serde_json::json!(1.5)).is_ok());
    }

    #[test]
    fn orphan_reference_plan_binds_only_the_key_list() {
        let company = CompanyId::new("company").unwrap();
        let statements = plan(
            &company,
            "user",
            "assignment",
            "orphan",
            &input(
                RD_FILES_ORPHAN_REFERENCE,
                vec![
                    Value::String("attachments".into()),
                    Value::String("object_key".into()),
                    Value::String("[\"key\"]".into()),
                ],
            ),
        )
        .unwrap();
        assert_eq!(statements.len(), 1);
        assert_eq!(
            statements[0].sql,
            "SELECT candidate.key,COUNT(*)::int rows FROM \"attachments\" source JOIN jsonb_array_elements_text(?::jsonb) candidate(key) ON strpos(source.\"object_key\"::text,candidate.key)>0 WHERE source.company_id=? GROUP BY candidate.key"
        );
        assert_eq!(
            statements[0].values,
            vec![
                Value::String("[\"key\"]".into()),
                Value::String("company".into())
            ]
        );
        assert!(
            plan(
                &company,
                "user",
                "assignment",
                "orphan",
                &input(
                    RD_FILES_ORPHAN_REFERENCE,
                    vec![
                        Value::String("attachments;drop".into()),
                        Value::String("object_key".into()),
                        Value::String("[]".into()),
                    ],
                ),
            )
            .is_err()
        );
    }

    #[test]
    fn beta_management_storage_plan_binds_six_company_values_without_ledger() {
        let company = CompanyId::new("company").unwrap();
        let values: Vec<Value> = vec![serde_json::json!("company"); 6];
        let statements = plan(
            &company,
            "user",
            "assignment",
            "beta",
            &input(
                crate::domain::files_wave1b::RD_FILES_BETA_MANAGEMENT_STORAGE,
                values.clone(),
            ),
        )
        .unwrap();
        assert_eq!(statements.len(), 1);
        assert_eq!(statements[0].values, values);
        assert_eq!(statements[0].sql.matches('?').count(), 6);
        assert!(!statements[0].sql.contains("command_receipts"));
        assert!(!statements[0].sql.contains("INSERT"));
    }
}
