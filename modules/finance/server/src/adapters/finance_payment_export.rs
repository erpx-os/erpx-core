//! Native Finance released-payment export.
//!
//! Owner successor of the retained TS chain
//! `application/payments.ts` (`exportPaymentFile`) over
//! `adapters/finance.ts` for `POST .../finance/payments/export`
//! (200). The read executes the registered
//! `finance_rd_exported_payments_ids` plan verbatim on the
//! caller's serializable unit (Company-scoped, `released` only,
//! `payment_number` order); the commit retains the CSV and its
//! digest through the ledger-only `finance_command_receipt`
//! plan, exactly like the TS `saveCommand(..., [])` receipt
//! (record id is the command key, version 1). The TS digest
//! port JSON-stringifies the CSV before hashing, so the
//! retained `sha256` is the digest of the JSON-encoded
//! content, not of the raw bytes.
//!
//! Composition owns the session, the `finance.write` grant,
//! the purchase decision (capability `finance.banking`,
//! purpose `history`) and the serializable unit; this module
//! rechecks the decided facts and never mints authority. The
//! Company-scope refusal follows the sibling payment
//! commands: a branch- or department-scoped assignment
//! cannot export.
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::native_finance_read_sql::{FINANCE_RD_EXPORTED_PAYMENTS_IDS, read_statement};
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Exact browser request shape of the route's export selection.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PaymentExportInput {
    pub payment_ids: Vec<String>,
}

/// Retained export file result (`CommitExportResult`).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PaymentExportResult {
    pub format: String,
    pub rows: i64,
    pub sha256: String,
    pub content: String,
    #[serde(rename = "settlementRequired")]
    pub settlement_required: bool,
}

/// The decided Finance actor (organization ids only).
#[derive(Clone, Debug)]
pub struct PaymentExportActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<Value>,
    pub iam: Option<Value>,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Facts composition already proved for the operation purpose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PaymentExportFacts {
    pub has_write_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_PAYMENT_EXPORT_UNAVAILABLE",
        "The payment export is unavailable.",
    )
    .into()
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::invalid(code, message).into()
}

fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn permission_required() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
    .into()
}

fn package_required() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "An accounting product or included foundation is required.",
    )
    .into()
}

fn idempotency_conflict() -> Error {
    conflict(
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FINANCE_OWNER_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("FINANCE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Snapshot lock for the payment export tables.
pub async fn lock_finance_payment_export_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query("LOCK TABLE finance_payments,command_receipts IN SHARE MODE")
        .execute(c)
        .await?;
    Ok(())
}

fn postgres_sql(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut position = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            position += 1;
            out.push('$');
            out.push_str(&position.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn bind_all<'q>(
    mut query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    values: &'q [Value],
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    query = query.persistent(false);
    for value in values {
        query = match value {
            Value::String(text) => query.bind(text.as_str()),
            Value::Number(number) => query.bind(number.as_i64().unwrap_or(0)),
            Value::Bool(flag) => query.bind(*flag),
            Value::Null => query.bind(Option::<i64>::None),
            _ => query.bind(value.to_string()),
        };
    }
    query
}

async fn json_rows(c: &mut PgConnection, kind: &str, binds: &[Value]) -> Result<Vec<Value>, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = format!(
        "SELECT to_jsonb(t)::text FROM ({}) t",
        postgres_sql(plan.sql)
    );
    let rows = bind_all(sqlx::query(sqlx::AssertSqlSafe(sql.as_str())), binds)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    rows.into_iter()
        .map(|row| {
            let text: String = row.try_get::<String, usize>(0).map_err(|_| unavailable())?;
            serde_json::from_str(&text).map_err(|_| unavailable())
        })
        .collect()
}

fn opt_text(row: &Value, column: &str) -> Option<String> {
    match row.get(column) {
        Some(Value::String(value)) => Some(value.clone()),
        _ => None,
    }
}

fn text(row: &Value, column: &str) -> Result<String, Error> {
    opt_text(row, column).ok_or_else(unavailable)
}

fn num(row: &Value, column: &str) -> Result<i64, Error> {
    match row.get(column) {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_u64().map(|v| v as i64))
            .ok_or_else(unavailable),
        Some(Value::String(value)) => value.parse().map_err(|_| unavailable()),
        _ => Err(unavailable()),
    }
}

fn withheld(row: &Value) -> Result<i64, Error> {
    match row.get("withheld_minor") {
        None | Some(Value::Null) => Ok(0),
        _ => num(row, "withheld_minor"),
    }
}

async fn replay<T>(
    c: &mut PgConnection,
    command: &CommandKey,
    operation: &str,
    request_hash: &str,
) -> Result<Option<T>, Error>
where
    T: serde::de::DeserializeOwned,
{
    let saved = sqlx::query(
        "SELECT operation,request_hash,result_json FROM command_receipts \
         WHERE command_id=$1 FOR UPDATE",
    )
    .bind(command.as_str())
    .fetch_optional(&mut *c)
    .await?;
    let Some(row) = saved else {
        return Ok(None);
    };
    let saved_operation: String = row.try_get("operation")?;
    let saved_hash: String = row.try_get("request_hash")?;
    if saved_operation != operation || saved_hash != request_hash {
        return Err(idempotency_conflict());
    }
    let raw: Option<String> = row.try_get("result_json")?;
    raw.and_then(|value| serde_json::from_str::<T>(&value).ok())
        .map(Some)
        .ok_or_else(unavailable)
}

struct ReceiptCommit<'a, T> {
    actor: &'a PaymentExportActor,
    key: &'a CommandKey,
    now: i64,
    operation: &'a str,
    record_id: &'a str,
    version: i64,
    request_hash: &'a str,
    result: &'a T,
}

fn receipt_values(operation: &str, record_id: &str, version: i64, user_id: &str, now: i64, key: &str) -> Vec<Value> {
    vec![
        json!(operation),
        json!(record_id),
        json!(version.to_string()),
        json!(user_id),
        json!(now.to_string()),
        json!("command"),
        json!("receipt"),
        json!(key),
    ]
}

async fn commit_receipt<T>(c: &mut PgConnection, p: &ReceiptCommit<'_, T>) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let ReceiptCommit {
        actor,
        key,
        now,
        operation,
        record_id,
        version,
        request_hash,
        result,
    } = *p;
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let expected = serde_json::to_value(result).map_err(|_| unavailable())?;
    let mut repository = PgFinanceOwnerWriteRepository::new(&mut *c, company);
    repository
        .set_actor(&actor.user_id, &actor.assignment_id)
        .map_err(Error::from)?;
    {
        let envelope = repository.envelope_mut();
        envelope.operation = Some(operation.to_owned());
        envelope.record_id = Some(record_id.to_owned());
        envelope.request_hash = Some(request_hash.to_owned());
        envelope.result = Some(expected.clone());
        envelope.authority = Some(authority_value(actor));
    }
    let outcome = execute_command(
        "finance_command_receipt",
        receipt_values(operation, record_id, version, &actor.user_id, now, key.as_str()),
        key.as_str(),
        now,
        &mut repository,
    )
    .await
    .map_err(Error::from)?;
    if outcome.result.as_ref() != Some(&expected) {
        return Err(unavailable());
    }
    Ok(result.clone())
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn optional_string(value: &Option<String>) -> String {
    value
        .as_deref()
        .map_or_else(|| "null".to_owned(), json_string)
}

fn sha256_hex(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn fingerprint(
    actor: &PaymentExportActor,
    operation: &str,
    record_id: &str,
    input_json: &str,
) -> String {
    let authority = actor
        .authority
        .as_ref()
        .map_or_else(String::new, |value| format!(",\"authority\":{value}"));
    sha256_hex(&format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":{}{},\"company\":{},\"branch\":{},\"department\":{},\"operation\":{},\"recordId\":{},\"input\":{}}}",
        json_string(&actor.user_id),
        json_string(&actor.assignment_id),
        json_string(&actor.role),
        authority,
        json_string(&actor.company_id),
        optional_string(&actor.branch_id),
        optional_string(&actor.department_id),
        json_string(operation),
        json_string(record_id),
        input_json,
    ))
}

fn authority_value(actor: &PaymentExportActor) -> Value {
    let mut authority = serde_json::Map::new();
    authority.insert("role".to_owned(), json!(actor.role));
    authority.insert("assignmentId".to_owned(), json!(actor.assignment_id));
    if let Some(iam) = &actor.iam {
        authority.insert("iam".to_owned(), iam.clone());
    }
    if let Some(Value::Object(fields)) = &actor.authority {
        for (key, value) in fields {
            authority.insert(key.clone(), value.clone());
        }
    }
    authority.insert("companyId".to_owned(), json!(actor.company_id));
    authority.insert(
        "branchId".to_owned(),
        actor.branch_id.clone().map_or(Value::Null, Value::String),
    );
    authority.insert(
        "departmentId".to_owned(),
        actor
            .department_id
            .clone()
            .map_or(Value::Null, Value::String),
    );
    Value::Object(authority)
}

fn actor_coherent(actor: &PaymentExportActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

fn authorize(actor: &PaymentExportActor, facts: &PaymentExportFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "COMPANY_FINANCE_REQUIRED",
            "Use a Company finance assignment to export released payments.",
        )
        .into());
    }
    Ok(())
}

/// Retained `minorToDecimal(minor)` at the two-decimal ledger scale.
fn minor_to_decimal(minor: i64) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

fn csv_cell(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

/// Retained TS CSV: raw header, every cell quoted, LF-joined
/// with no trailing newline; the amount is the net of
/// outstanding minus withheld at two decimals.
fn payment_export_csv(rows: &[Value]) -> Result<String, Error> {
    let mut lines = vec![
        "payment_id,payment_number,payment_date,currency,amount,bank_account".to_owned(),
    ];
    for row in rows {
        let net = num(row, "outstanding_minor")? - withheld(row)?;
        let values = [
            text(row, "id")?,
            text(row, "payment_number")?,
            text(row, "payment_date")?,
            text(row, "currency")?,
            minor_to_decimal(net),
            opt_text(row, "bank_account").unwrap_or_default(),
        ];
        lines.push(
            values
                .iter()
                .map(|value| csv_cell(value))
                .collect::<Vec<_>>()
                .join(","),
        );
    }
    Ok(lines.join("\n"))
}

/// Retained TS digest port: SHA-256 of the JSON-encoded CSV
/// (`JSON.stringify(csv)`), hex-encoded.
fn payment_export_digest(content: &str) -> String {
    sha256_hex(&serde_json::to_string(content).unwrap_or_else(|_| "\"\"".to_owned()))
}

fn selection_failed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Select released payments.")
}

/// Mirror the route selection schema: every id is a non-empty
/// bounded string. An empty selection passes validation here
/// and fails in the service with `EMPTY_PAYMENT_BATCH`,
/// exactly like the retained application order.
pub fn validate_payment_export_input(
    input: &PaymentExportInput,
) -> Result<Vec<String>, BusinessError> {
    let valid = input.payment_ids.iter().all(|id| {
        !id.is_empty()
            && id.encode_utf16().count() <= 200
            && !id.chars().any(char::is_control)
    });
    if !valid {
        return Err(selection_failed());
    }
    Ok(input.payment_ids.clone())
}

fn payment_export_input_json(ids: &[String]) -> String {
    let mut out = String::from("{\"paymentIds\":[");
    for (index, id) in ids.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&json_string(id));
    }
    out.push_str("]}");
    out
}

/// Export released payments as a retained CSV file. Retained
/// order: authorization, selection validation, replay, empty
/// batch, released Company rows, CSV and digest, receipt
/// commit. A row-count mismatch (missing, unreleased,
/// duplicate or cross-Company id) is the retained 409.
pub async fn export_payment_file(
    c: &mut PgConnection,
    actor: &PaymentExportActor,
    facts: &PaymentExportFacts,
    command: &CommandKey,
    input: &PaymentExportInput,
    now: i64,
) -> Result<PaymentExportResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize(actor, facts)?;
    let ids = validate_payment_export_input(input).map_err(Error::from)?;
    let operation = "finance.payment.export";
    let request_hash = fingerprint(
        actor,
        operation,
        command.as_str(),
        &payment_export_input_json(&ids),
    );
    if let Some(previous) =
        replay::<PaymentExportResult>(c, command, operation, &request_hash).await?
    {
        return Ok(previous);
    }
    if ids.is_empty() {
        return Err(invalid(
            "EMPTY_PAYMENT_BATCH",
            "Select at least one released payment.",
        ));
    }
    let rows = json_rows(
        c,
        FINANCE_RD_EXPORTED_PAYMENTS_IDS,
        &[json!(actor.company_id), json!(ids.join(","))],
    )
    .await?;
    if rows.len() != ids.len() {
        return Err(conflict(
            "PAYMENT_BATCH_INVALID",
            "Every payment must be released and belong to this company.",
        ));
    }
    let content = payment_export_csv(&rows)?;
    let result = PaymentExportResult {
        format: "csv".to_owned(),
        rows: rows.len() as i64,
        sha256: payment_export_digest(&content),
        content,
        settlement_required: true,
    };
    commit_receipt(
        c,
        &ReceiptCommit {
            actor,
            key: command,
            now,
            operation,
            record_id: command.as_str(),
            version: 1,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(outstanding: i64, withheld_value: Value, bank: Value) -> Value {
        json!({
            "id": "pay-1",
            "payment_number": "PAY-001",
            "payment_date": "2026-01-15",
            "currency": "THB",
            "outstanding_minor": outstanding,
            "withheld_minor": withheld_value,
            "bank_account": bank,
        })
    }

    #[test]
    fn csv_matches_retained_shape_and_net_amount() {
        let csv = payment_export_csv(&[row(2550, json!(50), json!("bank-1"))]).unwrap();
        assert_eq!(
            csv,
            "payment_id,payment_number,payment_date,currency,amount,bank_account\n\"pay-1\",\"PAY-001\",\"2026-01-15\",\"THB\",\"25.00\",\"bank-1\""
        );
    }

    #[test]
    fn csv_quotes_and_defaults_missing_bank() {
        let mut value = row(100, Value::Null, Value::Null);
        value["payment_number"] = json!("PAY\"1");
        let csv = payment_export_csv(&[value]).unwrap();
        assert!(csv.contains("\"PAY\"\"1\""), "{csv}");
        assert!(csv.ends_with("\"\""), "{csv}");
        assert!(!csv.ends_with('\n'), "{csv}");
    }

    #[test]
    fn digest_matches_ts_json_stringified_vector() {
        let csv = "payment_id,payment_number,payment_date,currency,amount,bank_account\n\"pay-1\",\"PAY-001\",\"2026-01-15\",\"THB\",\"25.50\",\"bank-1\"";
        assert_eq!(
            payment_export_digest(csv),
            "d0e7326651530dac54177e64b485c22e171cc0dfdd932dfd761d446245e407b5"
        );
        assert_eq!(
            payment_export_csv(&[row(2550, json!(0), json!("bank-1"))]).unwrap(),
            csv
        );
    }

    #[test]
    fn validates_selection_bounds() {
        let empty = PaymentExportInput { payment_ids: vec![] };
        assert_eq!(validate_payment_export_input(&empty).unwrap(), Vec::<String>::new());
        let blank = PaymentExportInput {
            payment_ids: vec!["".to_owned()],
        };
        assert_eq!(validate_payment_export_input(&blank).unwrap_err().code, "VALIDATION_FAILED");
        let long = PaymentExportInput {
            payment_ids: vec!["x".repeat(201)],
        };
        assert!(validate_payment_export_input(&long).is_err());
        let ok = PaymentExportInput {
            payment_ids: vec!["pay-1".to_owned(), "pay-2".to_owned()],
        };
        assert_eq!(validate_payment_export_input(&ok).unwrap().len(), 2);
    }

    #[test]
    fn formats_minor_decimals() {
        assert_eq!(minor_to_decimal(2550), "25.50");
        assert_eq!(minor_to_decimal(5), "0.05");
        assert_eq!(minor_to_decimal(-250), "-2.50");
        assert_eq!(minor_to_decimal(0), "0.00");
    }

    #[test]
    fn input_json_preserves_selection_order() {
        assert_eq!(
            payment_export_input_json(&["pay-2".to_owned(), "pay-1".to_owned()]),
            "{\"paymentIds\":[\"pay-2\",\"pay-1\"]}"
        );
    }

    #[test]
    fn result_serializes_in_retained_field_order() {
        let result = PaymentExportResult {
            format: "csv".to_owned(),
            rows: 1,
            sha256: "abc".to_owned(),
            content: "a,b".to_owned(),
            settlement_required: true,
        };
        assert_eq!(
            serde_json::to_string(&result).unwrap(),
            "{\"format\":\"csv\",\"rows\":1,\"sha256\":\"abc\",\"content\":\"a,b\",\"settlementRequired\":true}"
        );
    }

    #[test]
    fn receipt_values_match_admitted_statement_arity() {
        let values = receipt_values(
            "finance.payment.export",
            "export-key-0001",
            1,
            "fixture-a",
            123,
            "export-key-0001",
        );
        let sql = crate::adapters::finance_owner_write::statement_sql(
            "finance_command_receipt",
            values.len(),
        )
        .unwrap();
        assert_eq!(sql.matches('?').count(), values.len());
        assert_eq!(values.len(), 8);
    }
}
