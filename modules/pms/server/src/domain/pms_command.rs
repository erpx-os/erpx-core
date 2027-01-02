//! Pure domain for the native PMS command ledger cutover.
//!
//! A command is the workflow-compatible receipt envelope: the caller's exact
//! idempotency key, operation, fingerprint and prepared result, plus the actor
//! and event scope. The owner crate owns the receipt/audit/outbox SQL; no
//! caller SQL or authority is accepted. Business statements stay on the
//! existing native owner-write path, and replay/assertions stay in TypeScript.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

pub const MAX_KEY: usize = 180;
pub const MAX_FIELD: usize = 200;
pub const MAX_OPERATION: usize = 180;
pub const MAX_AUTHORITY: usize = 16 * 1024;
pub const MAX_RESULT: usize = 64 * 1024;
pub const MAX_SAFE: i64 = 9_007_199_254_740_991;

/// One event scope carried into the outbox payload by the ledger.
#[derive(Clone, Debug, Default)]
pub struct PmsEventScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Validated command ledger request. All fields are bounded before any I/O.
#[derive(Clone, Debug)]
pub struct PmsCommandLedger {
    pub key: String,
    pub operation: String,
    pub record_id: String,
    pub request_hash: String,
    pub version: i64,
    pub result_json: String,
    pub state: Option<String>,
    pub user_id: String,
    pub assignment_id: String,
    pub company_id: String,
    pub authority_json: String,
    pub scope: PmsEventScope,
    pub now: i64,
}

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "PMS_COMMAND_INVALID",
        "Review the hotel command request.",
    )
}

pub fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn safe_id(value: Option<&Value>, field: &str) -> Result<Option<String>, BusinessError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text))
            if !text.is_empty()
                && text.chars().count() <= MAX_FIELD
                && !text.contains('\0')
                && !text.chars().any(char::is_control) =>
        {
            Ok(Some(text.clone()))
        }
        _ => Err(field_invalid(field)),
    }
}

fn field_invalid(_field: &str) -> BusinessError {
    invalid()
}

impl PmsCommandLedger {
    /// Strict parse of a native command ledger envelope. The key format matches
    /// the retired workflow command validator; the hash is the exact SHA-256
    /// fingerprint of the caller's operation/actor/input.
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let str_field = |field: &str| -> Result<String, BusinessError> {
            raw.get(field)
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| field_invalid(field))
        };
        let key = str_field("key")?;
        if key.chars().count() < 8
            || key.chars().count() > MAX_KEY
            || !key.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-')
            })
        {
            return Err(field_invalid("key"));
        }
        let operation = str_field("operation")?;
        if operation.chars().count() > MAX_OPERATION
            || !operation
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
        {
            return Err(field_invalid("operation"));
        }
        let record_id = str_field("recordId")?;
        if record_id.chars().count() > MAX_FIELD || record_id.contains('\0') {
            return Err(field_invalid("recordId"));
        }
        let request_hash = str_field("requestHash")?;
        if request_hash.chars().count() != 64
            || !request_hash.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(field_invalid("requestHash"));
        }
        let version = raw
            .get("version")
            .and_then(Value::as_i64)
            .filter(|value| (0..=MAX_SAFE).contains(value))
            .ok_or_else(|| field_invalid("version"))?;
        let now = raw
            .get("now")
            .and_then(Value::as_i64)
            .filter(|value| (0..=MAX_SAFE).contains(value))
            .ok_or_else(|| field_invalid("now"))?;
        let result = raw.get("result").ok_or_else(|| field_invalid("result"))?;
        if !result.is_object() || result.to_string().chars().count() > MAX_RESULT {
            return Err(field_invalid("result"));
        }
        let result_json = serde_json::to_string(result).map_err(|_| field_invalid("result"))?;
        let state = match raw.get("state") {
            None | Some(Value::Null) => None,
            Some(Value::String(value))
                if value.chars().count() <= MAX_FIELD && !value.contains('\0') =>
            {
                Some(value.clone())
            }
            _ => return Err(field_invalid("state")),
        };
        let user_id = str_field("userId")?;
        let assignment_id = str_field("assignmentId")?;
        let company_id = str_field("companyId")?;
        for (name, value) in [
            ("userId", &user_id),
            ("assignmentId", &assignment_id),
            ("companyId", &company_id),
        ] {
            if value.chars().count() > MAX_FIELD || value.contains('\0') {
                return Err(field_invalid(name));
            }
        }
        let authority = raw
            .get("authority")
            .ok_or_else(|| field_invalid("authority"))?;
        if !authority.is_object() || authority.to_string().chars().count() > MAX_AUTHORITY {
            return Err(field_invalid("authority"));
        }
        let authority_json =
            serde_json::to_string(authority).map_err(|_| field_invalid("authority"))?;
        let scope_value = raw.get("scope").ok_or_else(|| field_invalid("scope"))?;
        let scope_company = scope_value
            .get("companyId")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty() && value.chars().count() <= MAX_FIELD)
            .ok_or_else(|| field_invalid("scope"))?;
        let scope = PmsEventScope {
            company_id: scope_company.to_owned(),
            branch_id: safe_id(scope_value.get("branchId"), "scope.branchId")?,
            department_id: safe_id(scope_value.get("departmentId"), "scope.departmentId")?,
        };
        Ok(Self {
            key,
            operation,
            record_id,
            request_hash,
            version,
            result_json,
            state,
            user_id,
            assignment_id,
            company_id,
            authority_json,
            scope,
            now,
        })
    }

    /// Aggregate type used by both audit and outbox rows, identical to the
    /// retired workflow command application's two-segment operation prefix.
    pub fn record_type(&self) -> String {
        self.operation
            .split('.')
            .take(2)
            .collect::<Vec<_>>()
            .join("_")
    }

    pub fn audit_id(&self) -> String {
        format!("pms-command-audit-{}", self.key)
    }

    pub fn outbox_id(&self) -> String {
        format!("pms-command-outbox-{}", self.key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn command() -> serde_json::Value {
        json!({
            "key": "pms-command-0001",
            "operation": "pms.charge.reverse",
            "recordId": "entry-1",
            "requestHash": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "version": 3,
            "result": {"id": "entry-1", "version": 3},
            "state": "applied",
            "userId": "user-1",
            "assignmentId": "assignment-1",
            "companyId": "company-1",
            "authority": {"revision": 2},
            "scope": {"companyId": "company-1", "branchId": null, "departmentId": null},
            "now": 1_700_000_000_000i64
        })
    }

    #[test]
    fn parses_bounded_command() {
        let command = PmsCommandLedger::parse(&command()).unwrap();
        assert_eq!(command.record_type(), "pms_charge");
        assert_eq!(command.version, 3);
        assert_eq!(command.audit_id(), "pms-command-audit-pms-command-0001");
        assert_eq!(command.outbox_id(), "pms-command-outbox-pms-command-0001");
    }

    #[test]
    fn rejects_malformed_envelope() {
        let mut raw = command();
        raw["key"] = json!("short");
        assert!(PmsCommandLedger::parse(&raw).is_err());
        let mut raw = command();
        raw["requestHash"] = json!("nope");
        assert!(PmsCommandLedger::parse(&raw).is_err());
        let mut raw = command();
        raw["version"] = json!(-1);
        assert!(PmsCommandLedger::parse(&raw).is_err());
        let mut raw = command();
        raw["result"] = json!([]);
        assert!(PmsCommandLedger::parse(&raw).is_err());
        let mut raw = command();
        raw["scope"]["companyId"] = json!("");
        assert!(PmsCommandLedger::parse(&raw).is_err());
    }

    #[test]
    fn field_bounds_count_unicode_scalars_not_bytes() {
        let mut raw = command();
        raw["recordId"] = json!("\u{00e9}".repeat(MAX_FIELD));
        assert!(PmsCommandLedger::parse(&raw).is_ok());
        let mut raw = command();
        raw["recordId"] = json!("\u{1f600}".repeat(MAX_FIELD + 1));
        assert!(PmsCommandLedger::parse(&raw).is_err());
        let mut raw = command();
        raw["userId"] = json!("\u{00e9}".repeat(MAX_FIELD));
        assert!(PmsCommandLedger::parse(&raw).is_ok());
        let mut raw = command();
        raw["scope"]["companyId"] = json!("\u{00e9}".repeat(MAX_FIELD));
        assert!(PmsCommandLedger::parse(&raw).is_ok());
        let mut raw = command();
        raw["scope"]["companyId"] = json!("\u{1f600}".repeat(MAX_FIELD + 1));
        assert!(PmsCommandLedger::parse(&raw).is_err());
    }
}
