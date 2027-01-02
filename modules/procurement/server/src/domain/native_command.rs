//! Pure domain for the native Procurement command path.
//! A command is an owner-allow-listed statement `kind`, a full-parity positional
//! payload and a caller clock reading. No SQL and no IO live here.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

pub const MAX_VALUES: usize = 64;
pub const MAX_VALUE_BYTES: usize = 16 * 1024;
/// Maximum follow-up statements carried by one fixed multi-statement command.
pub const MAX_STATEMENTS: usize = 64;

/// One fixed follow-up statement in a bounded owner command family. Every kind
/// is checked against the owner allow-list and every bind arity is checked by
/// the application before execution; no caller SQL is ever admitted.
#[derive(Clone, Debug)]
pub struct NativeFollowup {
    pub kind: String,
    pub values: Vec<Value>,
}

/// Workflow-compatible receipt envelope carried by one native write. The
/// statement kind still selects the owner SQL; these fields only supply replay
/// identity so one native command writes the same receipt shape as the retired
/// TypeScript `executeCommand`.
#[derive(Clone, Debug)]
pub struct NativeEnvelope {
    pub operation: String,
    pub record_id: String,
    pub request_hash: String,
    pub result: Value,
    pub authority: Value,
}

/// A validated owner write plus its bounded follow-up family and receipt
/// envelope. The whole family executes on one caller-owned unit under one key.
#[derive(Clone, Debug)]
pub struct NativeLedgerCommand {
    pub command: NativeCommand,
    pub followups: Vec<NativeFollowup>,
    pub envelope: NativeEnvelope,
}

impl NativeLedgerCommand {
    /// Strict parse of a ledger-bearing write command. The envelope is
    /// mandatory: a command that cannot carry replay identity is not admitted
    /// onto this path.
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let command = NativeCommand::parse(raw)?;
        let operation = envelope_string(raw, "operation", 180)?
            .filter(|value| {
                !value.is_empty()
                    && value
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
            })
            .ok_or_else(invalid)?;
        let record_id = envelope_string(raw, "recordId", 200)?
            .filter(|value| {
                !value.is_empty()
                    && !value.contains('\0')
                    && !value.bytes().any(|b| b.is_ascii_control())
            })
            .ok_or_else(invalid)?;
        let request_hash = envelope_string(raw, "requestHash", 128)?
            .filter(|value| value.chars().count() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(invalid)?;
        let result = envelope_value(raw, "result", 64 * 1024)?.ok_or_else(invalid)?;
        let authority = envelope_value(raw, "authority", 16 * 1024)?
            .filter(Value::is_object)
            .ok_or_else(invalid)?;
        let followups = match raw.get("statements") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(items)) => {
                if items.is_empty() || items.len() > MAX_STATEMENTS {
                    return Err(invalid());
                }
                items
                    .iter()
                    .map(|item| {
                        let Some(kind) = item.get("kind").and_then(Value::as_str) else {
                            return Err(invalid());
                        };
                        if kind.is_empty()
                            || kind.chars().count() > 120
                            || !kind
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
                        {
                            return Err(invalid());
                        }
                        let Some(values) = item.get("values").and_then(Value::as_array) else {
                            return Err(invalid());
                        };
                        if values.is_empty() || values.len() > MAX_VALUES {
                            return Err(invalid());
                        }
                        if values.iter().any(|value| serialized_len(value) > MAX_VALUE_BYTES) {
                            return Err(invalid());
                        }
                        Ok(NativeFollowup {
                            kind: kind.to_owned(),
                            values: values.clone(),
                        })
                    })
                    .collect::<Result<Vec<_>, BusinessError>>()?
            }
            Some(_) => return Err(invalid()),
        };
        Ok(Self {
            command,
            followups,
            envelope: NativeEnvelope {
                operation,
                record_id,
                request_hash,
                result,
                authority,
            },
        })
    }
}

fn envelope_string(raw: &Value, field: &str, max: usize) -> Result<Option<String>, BusinessError> {
    match raw.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if value.chars().count() <= max => Ok(Some(value.clone())),
        Some(_) => Err(invalid()),
    }
}

fn envelope_value(raw: &Value, field: &str, max: usize) -> Result<Option<Value>, BusinessError> {
    match raw.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(value) if value.to_string().chars().count() <= max => Ok(Some(value.clone())),
        Some(_) => Err(invalid()),
    }
}

#[derive(Clone, Debug)]
pub struct NativeCommand {
    pub kind: String,
    pub values: Vec<Value>,
    pub now: i64,
}

impl NativeCommand {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let Some(kind) = raw.get("kind").and_then(Value::as_str) else {
            return Err(invalid());
        };
        if kind.is_empty()
            || kind.chars().count() > 120
            || !kind
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        {
            return Err(invalid());
        }
        let Some(values) = raw.get("values").and_then(Value::as_array) else {
            return Err(invalid());
        };
        if values.len() > MAX_VALUES {
            return Err(invalid());
        }
        for value in values {
            if serialized_len(value) > MAX_VALUE_BYTES {
                return Err(invalid());
            }
        }
        let now = match raw.get("now") {
            None | Some(Value::Null) => 0,
            Some(Value::Number(number)) => {
                number.as_i64().filter(|v| *v >= 0).ok_or_else(invalid)?
            }
            Some(_) => return Err(invalid()),
        };
        Ok(Self {
            kind: kind.to_owned(),
            values: values.clone(),
            now,
        })
    }

    pub fn plan<'a>(
        &'a self,
        statement: &'a crate::adapters::native_command_sql::NativeStatement,
    ) -> Result<CommandPlan<'a>, BusinessError> {
        if statement.kind != self.kind || self.values.len() != statement.bind_count {
            return Err(invalid());
        }
        Ok(CommandPlan {
            kind: statement.kind,
            sql: statement.sql,
            values: &self.values,
            now: self.now,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CommandPlan<'a> {
    pub kind: &'a str,
    pub sql: &'a str,
    pub values: &'a [Value],
    pub now: i64,
}

fn serialized_len(value: &Value) -> usize {
    match value {
        Value::String(text) => text.chars().count() + 2,
        Value::Null | Value::Bool(_) | Value::Number(_) => 32,
        other => other.to_string().chars().count(),
    }
}

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "PROCUREMENT_NATIVE_COMMAND_INVALID",
        "Use one bounded native Procurement command.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROCUREMENT_NATIVE_COMMAND_UNAVAILABLE",
        "The native Procurement service is unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_bounded_command() {
        let c = NativeCommand::parse(&json!({"kind":"procurement_stmt_1","values":["a",2,null],"now":42})).unwrap();
        assert_eq!(c.values.len(), 3);
        assert_eq!(c.now, 42);
    }

    #[test]
    fn rejects_bad_envelope() {
        assert!(NativeCommand::parse(&json!({"kind":"x"})).is_err());
        assert!(NativeCommand::parse(&json!({"kind":"bad kind","values":[1]})).is_err());
    }

    #[test]
    fn request_hash_bound_counts_unicode_scalars() {
        let raw = json!({
            "kind":"procurement_stmt_8",
            "values":["a",2],
            "operation":"procurement.invoice-policy.update",
            "recordId":"co-1",
            "requestHash":"é".repeat(64),
            "result":{"version":2},
            "authority":{"companyId":"co-1"}
        });
        assert!(NativeLedgerCommand::parse(&raw).is_err());
    }

    #[test]
    fn serialized_value_bounds_count_unicode_scalars() {
        let at_bound =
            json!({"kind":"procurement_stmt_1","values":["\u{00e9}".repeat(MAX_VALUE_BYTES - 2)]});
        assert!(NativeCommand::parse(&at_bound).is_ok());
        let wide_over =
            json!({"kind":"procurement_stmt_1","values":["\u{1f600}".repeat(MAX_VALUE_BYTES - 1)]});
        assert!(NativeCommand::parse(&wide_over).is_err());
        let nested_at_bound = json!({"kind":"procurement_stmt_1","values":[{"k":"\u{00e9}".repeat(MAX_VALUE_BYTES - 8)}]});
        assert!(NativeCommand::parse(&nested_at_bound).is_ok());
        let nested_over = json!({"kind":"procurement_stmt_1","values":[{"k":"\u{00e9}".repeat(MAX_VALUE_BYTES - 7)}]});
        assert!(NativeCommand::parse(&nested_over).is_err());
    }

    #[test]
    fn envelope_value_bounds_count_unicode_scalars() {
        let base = |authority: Value| {
            json!({
                "kind":"procurement_stmt_8",
                "values":["a",2],
                "operation":"procurement.invoice-policy.update",
                "recordId":"co-1",
                "requestHash":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                "result":{"version":2},
                "authority":authority
            })
        };
        let at_bound = base(json!({"k": "\u{00e9}".repeat(16 * 1024 - 8)}));
        assert!(NativeLedgerCommand::parse(&at_bound).is_ok());
        let over_bound = base(json!({"k": "\u{00e9}".repeat(16 * 1024 - 7)}));
        assert!(NativeLedgerCommand::parse(&over_bound).is_err());
    }

    #[test]
    fn parses_ledger_command_with_bounded_followups() {
        let raw = json!({
            "kind":"procurement_stmt_8",
            "values":["a",2],
            "now":42,
            "operation":"procurement.invoice-policy.update",
            "recordId":"co-1",
            "requestHash":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "result":{"version":2},
            "authority":{"companyId":"co-1"},
            "statements":[{"kind":"procurement_stmt_7","values":["co-1","strict",2,"u",42]}]
        });
        let parsed = NativeLedgerCommand::parse(&raw).unwrap();
        assert_eq!(parsed.followups.len(), 1);
        assert_eq!(parsed.followups[0].kind, "procurement_stmt_7");
        assert_eq!(parsed.envelope.operation, "procurement.invoice-policy.update");
        assert_eq!(parsed.envelope.request_hash.len(), 64);
        // The envelope is mandatory on the ledger path.
        assert!(NativeLedgerCommand::parse(&json!({"kind":"procurement_stmt_8","values":[1]})).is_err());
        // Follow-up kinds and arity are shape-checked at ingress; the statement
        // registry is checked by the application before any I/O.
        assert!(NativeLedgerCommand::parse(&json!({
            "kind":"procurement_stmt_8","values":[1],
            "operation":"procurement.invoice-policy.update","recordId":"co",
            "requestHash":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "result":{},"authority":{},
            "statements":[{"kind":"bad kind","values":[1]}]
        })).is_err());
    }
}
