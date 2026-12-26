//! Pure domain for the native Collaboration command path.
//!
//! A command is an owner-allow-listed statement `kind`, a full-parity positional
//! payload, a caller clock reading and an optional workflow-compatible receipt
//! envelope. This module is transport- and storage-free: it validates shape,
//! bounds and follow-up counts before any I/O. SQL is resolved from the owner
//! allow-list in the application adapter, never accepted from the caller.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

/// Maximum positional values admitted on one command or follow-up.
pub const MAX_VALUES: usize = 64;
/// Maximum serialized size of a single bound value.
pub const MAX_VALUE_SCALARS: usize = 16 * 1024;
/// Maximum follow-up statements carried by one fixed command family.
pub const MAX_STATEMENTS: usize = 64;
/// Maximum length of an owner statement kind.
pub const MAX_KIND: usize = 120;

/// One fixed follow-up statement in a bounded owner command family.
#[derive(Clone, Debug)]
pub struct NativeFollowup {
    pub kind: String,
    pub values: Vec<Value>,
    /// Typed table/column selector for owner templates that need one.
    pub target: Option<String>,
    /// Bounded owner-policy SQL fragment for fixed insertion points.
    pub predicate: Option<String>,
}

/// A validated native Collaboration write command.
#[derive(Clone, Debug, Default)]
pub struct NativeCommand {
    pub kind: String,
    pub values: Vec<Value>,
    pub now: i64,
    pub target: Option<String>,
    pub predicate: Option<String>,
    pub followups: Vec<NativeFollowup>,
    /// Workflow-compatible receipt envelope. `kind` still selects the owner SQL;
    /// these fields carry replay/result identity for one atomic native ledger.
    pub operation: Option<String>,
    pub record_id: Option<String>,
    pub request_hash: Option<String>,
    pub result: Option<Value>,
    pub authority: Option<Value>,
}

impl NativeCommand {
    /// Strict parse of a native write command. Every bound is checked here so a
    /// malformed family can never reach the database.
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let Some(kind) = raw.get("kind").and_then(Value::as_str) else {
            return Err(invalid());
        };
        kind_value(kind)?;
        let values = values_array(raw.get("values"), false)?;
        let now = match raw.get("now") {
            None | Some(Value::Null) => 0,
            Some(Value::Number(number)) => number
                .as_i64()
                .filter(|value| *value >= 0)
                .ok_or_else(invalid)?,
            Some(_) => return Err(invalid()),
        };
        let target = bounded_selector(raw.get("target"))?;
        let predicate = bounded_fragment(raw.get("predicate"))?;
        let followups = match raw.get("statements") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(items)) => {
                if items.is_empty() || items.len() > MAX_STATEMENTS {
                    return Err(invalid());
                }
                items
                    .iter()
                    .map(|item| {
                        let Some(fk) = item.get("kind").and_then(Value::as_str) else {
                            return Err(invalid());
                        };
                        kind_value(fk)?;
                        Ok(NativeFollowup {
                            kind: fk.to_owned(),
                            values: values_array(item.get("values"), false)?,
                            target: bounded_selector(item.get("target"))?,
                            predicate: bounded_fragment(item.get("predicate"))?,
                        })
                    })
                    .collect::<Result<Vec<_>, BusinessError>>()?
            }
            Some(_) => return Err(invalid()),
        };
        let operation = envelope_string(raw, "operation", 180)?;
        if let Some(value) = operation.as_deref()
            && (value.is_empty()
                || !value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')))
        {
            return Err(invalid());
        }
        let record_id = envelope_string(raw, "recordId", 200)?;
        if let Some(value) = record_id.as_deref()
            && (value.is_empty()
                || value.contains('\0')
                || value.bytes().any(|b| b.is_ascii_control()))
        {
            return Err(invalid());
        }
        let request_hash = envelope_string(raw, "requestHash", 128)?;
        if let Some(value) = request_hash.as_deref()
            && (value.chars().count() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(invalid());
        }
        let result = envelope_value(raw, "result", 64 * 1024)?;
        let authority = envelope_value(raw, "authority", 16 * 1024)?;
        if authority.as_ref().is_some_and(|value| !value.is_object()) {
            return Err(invalid());
        }
        Ok(Self {
            kind: kind.to_owned(),
            values,
            now,
            target,
            predicate,
            followups,
            operation,
            record_id,
            request_hash,
            result,
            authority,
        })
    }
}

fn kind_value(kind: &str) -> Result<(), BusinessError> {
    if kind.is_empty()
        || kind.chars().count() > MAX_KIND
        || !kind
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return Err(invalid());
    }
    Ok(())
}

fn values_array(value: Option<&Value>, allow_empty: bool) -> Result<Vec<Value>, BusinessError> {
    let Some(values) = value.and_then(Value::as_array) else {
        return Err(invalid());
    };
    if (values.is_empty() && !allow_empty) || values.len() > MAX_VALUES {
        return Err(invalid());
    }
    for value in values {
        if serialized_len(value) > MAX_VALUE_SCALARS {
            return Err(invalid());
        }
    }
    Ok(values.clone())
}

fn bounded_selector(value: Option<&Value>) -> Result<Option<String>, BusinessError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text))
            if !text.is_empty()
                && text.chars().count() <= 40
                && text
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_') =>
        {
            Ok(Some(text.clone()))
        }
        Some(_) => Err(invalid()),
    }
}

fn bounded_fragment(value: Option<&Value>) -> Result<Option<String>, BusinessError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text))
            if !text.is_empty()
                && text.chars().count() <= 4_000
                && !text.contains(';')
                && !text.contains("--")
                && !text.contains("/*")
                && !text.contains("*/") =>
        {
            Ok(Some(text.clone()))
        }
        Some(_) => Err(invalid()),
    }
}

fn envelope_string(
    raw: &Value,
    field: &str,
    max: usize,
) -> Result<Option<String>, BusinessError> {
    match raw.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if value.chars().count() <= max => Ok(Some(value.clone())),
        Some(_) => Err(invalid()),
    }
}

fn envelope_value(
    raw: &Value,
    field: &str,
    max: usize,
) -> Result<Option<Value>, BusinessError> {
    match raw.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(value) if value.to_string().chars().count() <= max => Ok(Some(value.clone())),
        Some(_) => Err(invalid()),
    }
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
        "COLLABORATION_NATIVE_COMMAND_INVALID",
        "Use one bounded native Collaboration command.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COLLABORATION_NATIVE_UNAVAILABLE",
        "The native Collaboration service is unavailable.",
    )
}

pub fn context_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COLLABORATION_CONTEXT_INVALID",
        "The current Company context is unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_bounded_command() {
        let cmd = NativeCommand::parse(&json!({
            "kind":"msg_member_bind","values":["r-1","u-1"],"now":42,
            "operation":"messaging.create","recordId":"r-1",
            "requestHash":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "result":{"id":"r-1"},"authority":{"companyId":"c-1"}
        }))
        .unwrap();
        assert_eq!(cmd.kind, "msg_member_bind");
        assert_eq!(cmd.values.len(), 2);
        assert_eq!(cmd.now, 42);
        assert_eq!(cmd.operation.as_deref(), Some("messaging.create"));
        assert!(cmd.authority.is_some());
    }

    #[test]
    fn rejects_empty_oversized_and_malformed_payload() {
        assert!(NativeCommand::parse(&json!({"kind":"x","values":[]})).is_err());
        let values: Vec<Value> = (0..MAX_VALUES + 1).map(|_| json!(1)).collect();
        assert!(NativeCommand::parse(&json!({"kind":"x","values":values})).is_err());
        assert!(NativeCommand::parse(&json!({"kind":"bad kind","values":[1]})).is_err());
        assert!(NativeCommand::parse(&json!({"kind":"x","values":[1],"now":-1})).is_err());
        assert!(NativeCommand::parse(&json!({
            "kind":"x","values":[1],
            "requestHash":"short"
        }))
        .is_err());
        assert!(NativeCommand::parse(&json!({
            "kind":"x","values":[1],"authority":[]
        }))
        .is_err());
    }

    #[test]
    fn parses_bounded_followup_family() {
        let cmd = NativeCommand::parse(&json!({
            "kind":"msg_member_bind","values":["r-1","u-1"],
            "statements":[{"kind":"msg_member_bind","values":["r-2","u-2"]}]
        }))
        .unwrap();
        assert_eq!(cmd.followups.len(), 1);
        assert_eq!(cmd.followups[0].kind, "msg_member_bind");
        assert_eq!(cmd.followups[0].values.len(), 2);
        assert!(NativeCommand::parse(&json!({
            "kind":"x","values":[1],"statements":[]
        }))
        .is_err());
        assert!(NativeCommand::parse(&json!({
            "kind":"x","values":[1],"statements":[{"kind":"bad kind","values":[1]}]
        }))
        .is_err());
        let many: Vec<Value> = (0..MAX_STATEMENTS + 1)
            .map(|_| json!({"kind":"x","values":[1]}))
            .collect();
        assert!(NativeCommand::parse(&json!({
            "kind":"x","values":[1],"statements":many
        }))
        .is_err());
    }

    #[test]
    fn value_and_envelope_bounds_count_unicode_scalars() {
        let wide = NativeCommand::parse(&json!({"kind":"x","values":["é".repeat(16_382)],"now":42}));
        assert!(wide.is_ok());
        let over = NativeCommand::parse(&json!({"kind":"x","values":["é".repeat(16_383)],"now":42}));
        assert!(over.is_err());
        let wide_auth = NativeCommand::parse(&json!({
            "kind":"x","values":[1],
            "authority":{"companyId":"é".repeat(16_368)}
        }));
        assert!(wide_auth.is_ok());
        let over_auth = NativeCommand::parse(&json!({
            "kind":"x","values":[1],
            "authority":{"companyId":"é".repeat(16_369)}
        }));
        assert!(over_auth.is_err());
        let wide_result = NativeCommand::parse(&json!({
            "kind":"x","values":[1],
            "result":{"note":"é".repeat(65_525)}
        }));
        assert!(wide_result.is_ok());
    }

    #[test]
    fn rejects_unsafe_fragments_and_targets() {
        assert!(NativeCommand::parse(&json!({
            "kind":"x","values":[1],"predicate":"1=1; DROP TABLE x"
        }))
        .is_err());
        assert!(NativeCommand::parse(&json!({
            "kind":"x","values":[1],"target":"rooms;drop"
        }))
        .is_err());
    }
}
