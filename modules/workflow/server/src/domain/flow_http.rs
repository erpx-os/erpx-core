//! Portable flow-route facts for the browser `flows/{kind}/{id}` paths.
//!
//! Field contract mirrors the retained workplace route exactly: `kind` is
//! the eleven-value `flowKinds` enum (`platform/contracts/command-flow`),
//! and the assign body is the route's zod schema — `stepKey` 1..=100,
//! `userId` 1..=180, `expectedVersion` integer >= 0, `recordVersion`
//! integer > 0, `reason` trimmed to 3..=2000, `saveDefault` boolean
//! defaulting to false. Unknown keys are stripped (zod object default).
//! Every violation is `422 VALIDATION_FAILED`, the route's ZodError map.
use crate::domain::routing_attention::FlowKind;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;

pub const MAX_SAFE: i64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssignFlowInput {
    pub step_key: String,
    pub user_id: String,
    pub expected_version: i64,
    pub record_version: i64,
    pub reason: String,
    pub save_default: bool,
}

fn malformed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid input.")
}

pub fn parse_flow_kind(value: &str) -> Result<FlowKind, BusinessError> {
    FlowKind::parse(value).ok_or_else(malformed)
}

fn text(body: &Value, key: &str, min: usize, max: usize) -> Result<String, BusinessError> {
    let value = body
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(malformed)?;
    let len = value.chars().count();
    if len < min || len > max {
        return Err(malformed());
    }
    Ok(value.to_owned())
}

fn integer(body: &Value, key: &str) -> Result<i64, BusinessError> {
    let value = body.get(key).ok_or_else(malformed)?;
    if let Some(int) = value.as_i64() {
        return i64::try_from(int).map_err(|_| malformed());
    }
    if let Some(uint) = value.as_u64() {
        return i64::try_from(uint).map_err(|_| malformed());
    }
    match value.as_f64() {
        Some(float)
            if float.fract() == 0.0 && float >= i64::MIN as f64 && float <= MAX_SAFE as f64 =>
        {
            Ok(float as i64)
        }
        _ => Err(malformed()),
    }
}

pub fn parse_assign(body: &Value) -> Result<AssignFlowInput, BusinessError> {
    if !body.is_object() {
        return Err(malformed());
    }
    let step_key = text(body, "stepKey", 1, 100)?;
    let user_id = text(body, "userId", 1, 180)?;
    let expected_version = integer(body, "expectedVersion")?;
    if expected_version < 0 || expected_version > MAX_SAFE {
        return Err(malformed());
    }
    let record_version = integer(body, "recordVersion")?;
    if record_version <= 0 || record_version > MAX_SAFE {
        return Err(malformed());
    }
    let reason_raw = body
        .get("reason")
        .and_then(Value::as_str)
        .ok_or_else(malformed)?;
    let reason = reason_raw.trim().to_owned();
    let reason_len = reason.chars().count();
    if reason_len < 3 || reason_len > 2000 {
        return Err(malformed());
    }
    let save_default = match body.get("saveDefault") {
        None | Some(Value::Bool(_)) => body
            .get("saveDefault")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        Some(_) => return Err(malformed()),
    };
    Ok(AssignFlowInput {
        step_key,
        user_id,
        expected_version,
        record_version,
        reason,
        save_default,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn good() -> Value {
        serde_json::json!({
            "stepKey": "review", "userId": "u2", "expectedVersion": 4,
            "recordVersion": 3, "reason": "  Approver left  "
        })
    }

    #[test]
    fn parses_assign_and_trims_reason() {
        let input = parse_assign(&good()).unwrap();
        assert_eq!(input.step_key, "review");
        assert_eq!(input.user_id, "u2");
        assert_eq!(input.expected_version, 4);
        assert_eq!(input.record_version, 3);
        assert_eq!(input.reason, "Approver left");
        assert!(!input.save_default);
    }

    #[test]
    fn save_default_defaults_false_and_accepts_true() {
        let mut body = good();
        body["saveDefault"] = Value::Bool(true);
        assert!(parse_assign(&body).unwrap().save_default);
        body["saveDefault"] = Value::String("yes".into());
        assert!(parse_assign(&body).is_err());
    }

    #[test]
    fn rejects_schema_violations() {
        for mutate in [
            |b: &mut Value| b["stepKey"] = Value::String(String::new()),
            |b: &mut Value| b["stepKey"] = Value::String("x".repeat(101)),
            |b: &mut Value| b["userId"] = Value::String("x".repeat(181)),
            |b: &mut Value| b["expectedVersion"] = serde_json::json!(-1),
            |b: &mut Value| b["expectedVersion"] = serde_json::json!(1.5),
            |b: &mut Value| b["recordVersion"] = serde_json::json!(0),
            |b: &mut Value| b["reason"] = Value::String("  ab ".into()),
            |b: &mut Value| b["reason"] = Value::String(" aborted ".repeat(300)),
            |b: &mut Value| {
                b.as_object_mut().unwrap().remove("userId");
            },
        ] {
            let mut body = good();
            mutate(&mut body);
            assert_eq!(
                parse_assign(&body).unwrap_err().code,
                "VALIDATION_FAILED",
                "{body}"
            );
        }
        assert!(parse_assign(&Value::Array(vec![])).is_err());
    }

    #[test]
    fn kind_parse_covers_the_eleven_kinds() {
        for kind in [
            "expense",
            "leave",
            "staff_task",
            "request",
            "stock_count",
            "transfer",
            "order",
            "invoice",
            "journal",
            "payroll",
            "record",
        ] {
            assert_eq!(parse_flow_kind(kind).unwrap().as_str(), kind);
        }
        assert_eq!(
            parse_flow_kind("Task").unwrap_err().code,
            "VALIDATION_FAILED"
        );
        assert!(parse_flow_kind("").is_err());
    }
}
