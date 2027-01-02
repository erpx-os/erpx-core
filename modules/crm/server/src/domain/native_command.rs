//! Pure domain for the native crm command path.
//! A command is an owner-allow-listed statement `kind`, a full-parity positional
//! payload and a caller clock reading. No SQL and no IO live here.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

pub const MAX_VALUES: usize = 64;
pub const MAX_VALUE_SCALARS: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
    pub scope: &'static str,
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
        if values.is_empty() || values.len() > MAX_VALUES {
            return Err(invalid());
        }
        for value in values {
            if serialized_len(value) > MAX_VALUE_SCALARS {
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
        statement: &'a NativeStatement,
    ) -> Result<CommandPlan<'a>, BusinessError> {
        if statement.kind != self.kind || self.values.len() != statement.bind_count {
            return Err(invalid());
        }
        if self.values.iter().any(|value| serialized_len(value) > MAX_VALUE_SCALARS) {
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
        "CRM_NATIVE_COMMAND_INVALID",
        "Use one bounded native crm command.",
    )
}
pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CRM_NATIVE_COMMAND_UNAVAILABLE",
        "The native crm service is unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn parses_bounded_command() {
        let c = NativeCommand::parse(&json!({"kind":"x","values":["a",2,null],"now":42})).unwrap();
        assert_eq!(c.values.len(), 3);
        assert_eq!(c.now, 42);
    }
    #[test]
    fn value_bound_counts_unicode_scalars() {
        let at_limit = "\u{1f600}".repeat(MAX_VALUE_SCALARS - 2);
        let parsed = NativeCommand::parse(&json!({"kind":"x","values":[at_limit]})).unwrap();
        assert_eq!(parsed.values.len(), 1);
        let over_limit = "\u{00e9}".repeat(MAX_VALUE_SCALARS - 1);
        assert!(NativeCommand::parse(&json!({"kind":"x","values":[over_limit]})).is_err());
    }
    #[test]
    fn plan_rejects_oversized_text_values_in_scalars() {
        let statement = &NativeStatement {
            kind: "crm_stmt_6",
            sql: "fixture",
            bind_count: 3,
            scope: "holding",
        };
        let at_limit = NativeCommand { kind: "crm_stmt_6".to_owned(), values: vec![json!("\u{1f600}".repeat(MAX_VALUE_SCALARS - 2)), json!(1), json!(2)], now: 0 };
        assert!(at_limit.plan(statement).is_ok());
        let over_limit = NativeCommand { kind: "crm_stmt_6".to_owned(), values: vec![json!("\u{00e9}".repeat(MAX_VALUE_SCALARS - 1)), json!(1), json!(2)], now: 0 };
        assert_eq!(over_limit.plan(statement).unwrap_err().code, "CRM_NATIVE_COMMAND_INVALID");
    }
    #[test]
    fn rejects_bad_envelope() {
        assert!(NativeCommand::parse(&json!({"kind":"x","values":[]})).is_err());
        assert!(NativeCommand::parse(&json!({"kind":"bad kind","values":[1]})).is_err());
    }
}
