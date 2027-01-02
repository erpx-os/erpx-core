//! Pure domain for the native Platform Administration release command path.
//!
//! A command is an owner-allow-listed statement `kind`, a full-parity positional
//! payload, a caller clock reading and the workflow-compatible receipt envelope
//! that keeps replay on the TypeScript side. This module is transport- and
//! storage-free: it validates shape and bounds before any I/O. SQL is resolved
//! from the owner allow-list in the application layer, never accepted from the
//! caller.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

/// Maximum positional values admitted on one statement or follow-up.
pub const MAX_VALUES: usize = 64;
/// Maximum serialized size of a single bound value.
pub const MAX_VALUE_BYTES: usize = 16 * 1024;
/// Maximum fixed follow-up statements carried by one command.
pub const MAX_STATEMENTS: usize = 64;
/// Maximum length of an owner statement kind.
pub const MAX_KIND: usize = 120;

/// One fixed follow-up statement in a bounded owner command family.
#[derive(Clone, Debug)]
pub struct ReleaseFollowup {
    pub kind: String,
    pub values: Vec<Value>,
}

/// A validated native release command executed in one owner unit.
#[derive(Clone, Debug)]
pub struct ReleaseCommand {
    pub kind: String,
    pub values: Vec<Value>,
    pub now: i64,
    pub statements: Vec<ReleaseFollowup>,
    /// Workflow-compatible receipt envelope. `kind` selects owner SQL; these
    /// fields carry replay/result identity for one atomic native ledger.
    pub operation: String,
    pub record_id: String,
    pub request_hash: String,
    pub result: Value,
    pub authority: Value,
}

impl ReleaseCommand {
    /// Strict parse of a native release command. Every bound is checked here so
    /// a malformed family can never reach the database.
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let Some(kind) = raw.get("kind").and_then(Value::as_str) else {
            return Err(invalid());
        };
        kind_value(kind)?;
        let values = values_array(raw.get("values"))?;
        let now = match raw.get("now") {
            None | Some(Value::Null) => 0,
            Some(Value::Number(number)) => number
                .as_i64()
                .filter(|value| *value >= 0)
                .ok_or_else(invalid)?,
            Some(_) => return Err(invalid()),
        };
        let statements = match raw.get("statements") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(items)) => {
                if items.is_empty() || items.len() > MAX_STATEMENTS {
                    return Err(invalid());
                }
                items
                    .iter()
                    .map(|item| {
                        let Some(followup_kind) = item.get("kind").and_then(Value::as_str) else {
                            return Err(invalid());
                        };
                        kind_value(followup_kind)?;
                        Ok(ReleaseFollowup {
                            kind: followup_kind.to_owned(),
                            values: values_array(item.get("values"))?,
                        })
                    })
                    .collect::<Result<Vec<_>, BusinessError>>()?
            }
            Some(_) => return Err(invalid()),
        };
        let operation = required_string(raw, "operation", 180)?;
        if !operation
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        {
            return Err(invalid());
        }
        let record_id = required_string(raw, "recordId", 200)?;
        if record_id.is_empty()
            || record_id.bytes().any(|byte| byte.is_ascii_control())
        {
            return Err(invalid());
        }
        let request_hash = required_string(raw, "requestHash", 64)?;
        if request_hash.chars().count() != 64
            || !request_hash.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(invalid());
        }
        let result = match raw.get("result") {
            Some(value) if serialized_len(value) <= 64 * 1024 => value.clone(),
            _ => return Err(invalid()),
        };
        let authority = match raw.get("authority") {
            Some(value @ Value::Object(_)) if serialized_len(value) <= 16 * 1024 => value.clone(),
            _ => return Err(invalid()),
        };
        Ok(Self {
            kind: kind.to_owned(),
            values,
            now,
            statements,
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
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
    {
        return Err(invalid());
    }
    Ok(())
}

fn values_array(value: Option<&Value>) -> Result<Vec<Value>, BusinessError> {
    let Some(values) = value.and_then(Value::as_array) else {
        return Err(invalid());
    };
    if values.is_empty() || values.len() > MAX_VALUES {
        return Err(invalid());
    }
    for value in values {
        if serialized_len(value) > MAX_VALUE_BYTES {
            return Err(invalid());
        }
    }
    Ok(values.clone())
}

fn required_string(raw: &Value, field: &str, max: usize) -> Result<String, BusinessError> {
    match raw.get(field) {
        Some(Value::String(value)) if !value.is_empty() && value.chars().count() <= max => Ok(value.clone()),
        _ => Err(invalid()),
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
        "PLATFORM_RELEASE_COMMAND_INVALID",
        "Use one bounded native Platform Administration command.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PLATFORM_RELEASE_COMMAND_UNAVAILABLE",
        "The native Platform Administration service is unavailable.",
    )
}

pub fn context_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PLATFORM_RELEASE_CONTEXT_INVALID",
        "The current Company context is unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> serde_json::Value {
        json!({
            "kind":"pl_release_revoke",
            "values":[1,2,3,"c-1","r-1"],
            "now":42,
            "operation":"release.acceptance.revoke",
            "recordId":"r-1",
            "requestHash":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "result":{"id":"r-1","version":2,"state":"pending"},
            "authority":{"companyId":"c-1"}
        })
    }

    #[test]
    fn parses_bounded_command() {
        let command = ReleaseCommand::parse(&sample()).unwrap();
        assert_eq!(command.kind, "pl_release_revoke");
        assert_eq!(command.values.len(), 5);
        assert_eq!(command.now, 42);
        assert_eq!(command.operation, "release.acceptance.revoke");
        assert!(command.statements.is_empty());
    }

    #[test]
    fn rejects_empty_oversized_and_malformed_payload() {
        assert!(ReleaseCommand::parse(&json!({"kind":"x","values":[]})).is_err());
        let values: Vec<Value> = (0..MAX_VALUES + 1).map(|_| json!(1)).collect();
        let mut raw = sample();
        raw["values"] = json!(values);
        assert!(ReleaseCommand::parse(&raw).is_err());
        raw = sample();
        raw["requestHash"] = json!("short");
        assert!(ReleaseCommand::parse(&raw).is_err());
        raw = sample();
        raw["authority"] = json!([]);
        assert!(ReleaseCommand::parse(&raw).is_err());
        raw = sample();
        raw["operation"] = json!("bad operation");
        assert!(ReleaseCommand::parse(&raw).is_err());
    }

    #[test]
    fn parses_bounded_followup_family() {
        let mut raw = sample();
        raw["statements"] = json!([{"kind":"pl_release_version_step","values":[2,42,"c-1","r-1"]}]);
        let command = ReleaseCommand::parse(&raw).unwrap();
        assert_eq!(command.statements.len(), 1);
        assert_eq!(command.statements[0].kind, "pl_release_version_step");
        raw = sample();
        raw["statements"] = json!([]);
        assert!(ReleaseCommand::parse(&raw).is_err());
        raw = sample();
        raw["statements"] = json!([{"kind":"bad kind","values":[1]}]);
        assert!(ReleaseCommand::parse(&raw).is_err());
    }

    #[test]
    fn serialized_value_bounds_count_unicode_scalars() {
        let mut raw = sample();
        raw["values"] = json!(["é".repeat(MAX_VALUE_BYTES - 2)]);
        assert!(ReleaseCommand::parse(&raw).is_ok());
        raw["values"] = json!(["😀".repeat(MAX_VALUE_BYTES - 1)]);
        assert!(ReleaseCommand::parse(&raw).is_err());
        raw = sample();
        raw["result"] = json!({"id": "é".repeat(64 * 1024 - 16)});
        assert!(ReleaseCommand::parse(&raw).is_ok());
    }

    #[test]
    fn required_string_bounds_count_unicode_scalars() {
        let mut raw = sample();
        raw["recordId"] = json!("ก".repeat(200));
        assert!(ReleaseCommand::parse(&raw).is_ok());
        raw["recordId"] = json!("ก".repeat(201));
        assert!(ReleaseCommand::parse(&raw).is_err());
        raw = sample();
        raw["recordId"] = json!("😀".repeat(200));
        assert!(ReleaseCommand::parse(&raw).is_ok());
    }
}
