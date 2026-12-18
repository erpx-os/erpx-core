//! Owner receipt, audit and outbox rows shared by the native collaboration
//! units. The caller owns the serializable transaction; nothing here commits,
//! retries or mints authority.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row};

pub(crate) type Error = PgTransactionError<BusinessError>;

pub(crate) fn source_changed(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

/// Exact retained-TypeScript conflict for a key reused by another request
/// (`IDEMPOTENCY_CONFLICT`, workflow `application/commands.ts` and
/// collaboration `native-collaboration-command.ts`).
pub(crate) fn idempotency_conflict() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
    .into()
}

pub(crate) async fn require_serializable(
    connection: &mut PgConnection,
    required: &'static str,
) -> Result<(), Error> {
    if !connection.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *connection)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new(required).into());
    }
    Ok(())
}

pub(crate) async fn replay(
    connection: &mut PgConnection,
    key: &str,
    operation: &str,
    actor: &str,
    record_id: &str,
    fingerprint: &str,
    company: &str,
) -> Result<Option<Value>, Error> {
    let row = sqlx::query(
        "SELECT operation,actor_id,record_id,request_hash,result_json,authority_json FROM command_receipts WHERE command_id=$1 FOR SHARE",
    )
    .bind(key)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let stored_operation: String = row.try_get(0)?;
    let stored_actor: String = row.try_get(1)?;
    let stored_record: String = row.try_get(2)?;
    let stored_fingerprint: String = row.try_get(3)?;
    let stored_authority: Option<String> = row.try_get(5)?;
    let stored_company = stored_authority
        .as_deref()
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .and_then(|value| value.get("companyId").and_then(Value::as_str).map(str::to_owned));
    if legacy_receipt(&stored_fingerprint, stored_company.as_deref()) {
        sqlx::query("DELETE FROM command_receipts WHERE command_id=$1")
            .bind(key)
            .execute(&mut *connection)
            .await?;
        return Ok(None);
    }
    if stored_operation != operation
        || stored_actor != actor
        || stored_record != record_id
        || stored_fingerprint != fingerprint
        || stored_company.as_deref() != Some(company)
    {
        return Err(idempotency_conflict());
    }
    let raw: Option<String> = row.try_get(4)?;
    let raw = raw.ok_or_else(|| {
        source_changed(
            "COLLABORATION_RECEIPT_INVALID",
            "The stored receipt is unavailable.",
        )
    })?;
    serde_json::from_str(&raw).map(Some).map_err(|_| {
        source_changed(
            "COLLABORATION_RECEIPT_INVALID",
            "The stored receipt is unavailable.",
        )
    })
}

pub(crate) struct LedgerRows<'a> {
    pub key: &'a str,
    pub operation: &'a str,
    pub actor: &'a str,
    pub company: &'a str,
    pub assignment: &'a str,
    pub record_id: &'a str,
    pub record_version: i64,
    pub fingerprint: &'a str,
    pub result: &'a Value,
    pub record_type: &'a str,
    pub purpose: &'a str,
    pub event_type: &'a str,
    pub now: i64,
}

/// Stage receipt, audit and outbox rows for an already applied owner plan.
/// Row images must have been retained before this call.
pub(crate) async fn write_ledger(
    connection: &mut PgConnection,
    rows: LedgerRows<'_>,
) -> Result<(), Error> {
    let raw = serde_json::to_string(rows.result).map_err(|_| {
        source_changed(
            "COLLABORATION_RECEIPT_INVALID",
            "The owner result could not be encoded.",
        )
    })?;
    let authority = serde_json::json!({"companyId": rows.company}).to_string();
    sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(rows.key)
    .bind(rows.operation)
    .bind(rows.actor)
    .bind(rows.fingerprint)
    .bind(rows.record_id)
    .bind(&raw)
    .bind(rows.now)
    .bind(&authority)
    .execute(&mut *connection)
    .await?;
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    )
    .bind(format!("audit-{}", rows.key))
    .bind(rows.key)
    .bind(rows.actor)
    .bind(rows.assignment)
    .bind(rows.operation)
    .bind(rows.record_type)
    .bind(rows.record_id)
    .bind(rows.record_version)
    .bind(rows.purpose)
    .bind(rows.now)
    .execute(&mut *connection)
    .await?;
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(format!("outbox-{}", rows.key))
    .bind(rows.key)
    .bind(rows.event_type)
    .bind(rows.record_type)
    .bind(rows.record_id)
    .bind(rows.record_version)
    .bind(&raw)
    .bind(rows.now)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

pub(crate) fn fingerprint<T: std::fmt::Debug>(operation: &str, value: &T) -> String {
    use sha2::{Digest, Sha256};
    let preimage = format!("erpx-collaboration-command-v1\n{operation}\n{value:?}");
    let digest = Sha256::digest(preimage.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn fingerprint_value(operation: &str, value: &Value) -> String {
    use sha2::{Digest, Sha256};
    let mut canonical = String::new();
    canonical.push_str("erpx-collaboration-command-v1\n");
    canonical.push_str(operation);
    canonical.push('\n');
    write_canonical(value, &mut canonical);
    let digest = Sha256::digest(canonical.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn legacy_receipt(hash: &str, company: Option<&str>) -> bool {
    company.is_none()
        || hash.len() != 64
        || !hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn write_canonical(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                out.push_str(&integer.to_string());
            } else if number.is_u64() {
                out.push_str(&number.to_string());
            } else if let Some(float) = number.as_f64() {
                if float == 0.0 {
                    out.push_str("0");
                } else if float.fract() == 0.0
                    && float >= -9223372036854775808.0
                    && float < 9223372036854775808.0
                {
                    out.push_str(&(float as i64).to_string());
                } else {
                    out.push_str(&number.to_string());
                }
            } else {
                out.push_str(&number.to_string());
            }
        }
        Value::String(text) => {
            out.push_str(&serde_json::to_string(text).unwrap_or_default());
        }
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_canonical(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (index, key) in keys.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).unwrap_or_default());
                out.push(':');
                write_canonical(&map[*key], out);
            }
            out.push('}');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn business(error: Error) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            other => panic!("expected business error, got {other:?}"),
        }
    }

    #[test]
    fn command_ledger_fingerprint_pins_exact_format() {
        let send = fingerprint("messaging.send", &"hello");
        assert_eq!(send.len(), 64);
        assert!(send.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(send, "erpx-collaboration-command-v1|messaging.send|\"hello\"");
        assert_eq!(send, fingerprint("messaging.send", &"hello"));
        let export = fingerprint("collaboration.export", &"csv");
        assert_eq!(export.len(), 64);
        assert_ne!(send, export);
    }

    #[test]
    fn command_ledger_fingerprint_value_is_canonical() {
        let left = serde_json::json!({"b":1,"a":{"y":2,"x":3}});
        let right = serde_json::json!({"a":{"x":3,"y":2},"b":1});
        assert_eq!(
            fingerprint_value("op", &left),
            fingerprint_value("op", &right)
        );
        assert_ne!(
            fingerprint_value("op", &left),
            fingerprint_value("other", &left)
        );
        assert_eq!(fingerprint_value("op", &left).len(), 64);
    }

    #[test]
    fn command_ledger_fingerprint_normalizes_integral_numbers() {
        let one = serde_json::json!({"n": 1});
        let one_float = serde_json::json!({"n": 1.0});
        assert_eq!(
            fingerprint_value("op", &one),
            fingerprint_value("op", &one_float)
        );
        let zero = serde_json::json!({"n": 0});
        let neg_zero = serde_json::json!({"n": -0.0});
        assert_eq!(
            fingerprint_value("op", &zero),
            fingerprint_value("op", &neg_zero)
        );
        assert_ne!(
            fingerprint_value("op", &one),
            fingerprint_value("op", &serde_json::json!({"n": 1.5}))
        );
    }

    #[test]
    fn command_ledger_fingerprint_binds_operation_and_value() {
        let base = fingerprint("messaging.send", &"hello");
        assert_ne!(base, fingerprint("messaging.edit", &"hello"));
        assert_ne!(base, fingerprint("messaging.send", &"goodbye"));
        assert_eq!(base, fingerprint("messaging.send", &"hello"));
    }

    #[test]
    fn command_ledger_source_changed_is_conflict_with_exact_code_and_message() {
        let error = business(source_changed(
            "COLLABORATION_RECEIPT_INVALID",
            "The stored receipt is unavailable.",
        ));
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "COLLABORATION_RECEIPT_INVALID");
        assert_eq!(error.message, "The stored receipt is unavailable.");
    }

    #[test]
    fn command_ledger_idempotency_conflict_matches_retained_ts() {
        // Retained TS: ApiError/BusinessRuleError 409 IDEMPOTENCY_CONFLICT
        // "This command key belongs to a different request." (workflow
        // application/commands.ts; collaboration native-collaboration-command.ts).
        let error = business(idempotency_conflict());
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(
            error.message,
            "This command key belongs to a different request."
        );
        assert_eq!(
            error.to_string(),
            "IDEMPOTENCY_CONFLICT: This command key belongs to a different request."
        );
    }
}
