//! Pure Ezze-demo envelope rules for `POST .../executive/ezze-demo` in the
//! retained catch-all route: `{data, context}` verification against the
//! acting WorkContext, the eight safe-integer metric fields and the
//! narrative status union.
//!
//! Failure codes are the retained `ezzeFail` strings; the adapter maps them
//! through the retained `errorResponse` table (all but the demo-access
//! lower collapse to 500 `INTERNAL_ERROR`).
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// JS `Number.MAX_SAFE_INTEGER`; retained checks use `isSafeInteger`.
pub const MAX_SAFE: i64 = 9_007_199_254_740_991;
/// Retained generated-narrative content bound (`content.length <= 2400`,
/// UTF-16 code units in JS).
pub const MAX_CONTENT_UTF16: usize = 2400;
/// Retained outbound narrative request bound (encoded bytes).
pub const MAX_REQUEST_BYTES: usize = 4096;

pub const CODE_RESPONSE_INVALID: &str = "NATIVE_EXECUTIVE_READS_RESPONSE_INVALID";
pub const CODE_REQUEST_INVALID: &str = "NATIVE_EXECUTIVE_READS_REQUEST_INVALID";
pub const CODE_CONTEXT_CHANGED: &str = "WORK_CONTEXT_CHANGED";

/// Verified WorkContext facts the context echo must match, mirroring the
/// retained `expected` object plus the same-set module/permission lists.
#[derive(Clone, Debug)]
pub struct EzzeActor {
    pub holding_id: String,
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    /// `actor.scope.kind` (`holding` suppresses branchSlug, `department`
    /// carries departmentSlug).
    pub scope_kind: String,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
    pub assignment_id: String,
    pub assignment_version: i64,
    pub revision: i64,
    pub role: String,
    pub assignment_scope: Option<String>,
    pub modules: Vec<String>,
    pub permissions: Vec<String>,
    /// `actor.iam` must be present (retained `!actor.iam` guard).
    pub iam_present: bool,
}

/// The eight synthetic aggregates, in retained field order.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EzzeMetrics {
    pub sales_count: i64,
    pub sales_minor: i64,
    pub staff_count: i64,
    pub receivable_count: i64,
    pub receivable_minor: i64,
    pub payable_count: i64,
    pub payable_minor: i64,
    pub updated_at: i64,
}

/// Narrative outcome union returned inside the demo payload.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum EzzeNarrative {
    Missing,
    Unauthorized,
    Unavailable,
    Generated { content: String },
}

/// `Number.isSafeInteger` over a parsed JSON value.
pub fn safe_integer(value: &Value) -> Option<i64> {
    if let Some(v) = value.as_i64() {
        if v.abs() <= MAX_SAFE {
            return Some(v);
        }
    } else if let Some(v) = value.as_u64() {
        if v <= MAX_SAFE as u64 {
            return Some(v as i64);
        }
    }
    None
}

/// Retained `ezzeSameSet`: right side is an array of non-empty strings with
/// the same length and set as the left side.
pub fn same_set(left: &[String], right: &Value) -> bool {
    let Some(items) = right.as_array() else {
        return false;
    };
    if items.len() != left.len() {
        return false;
    }
    let texts: Vec<&str> = items
        .iter()
        .filter_map(Value::as_str)
        .filter(|s| !s.is_empty())
        .collect();
    if texts.len() != items.len() {
        return false;
    }
    let right_set: std::collections::HashSet<&str> = texts.iter().copied().collect();
    right_set.len() == texts.len()
        && texts.len() == left.len()
        && left.iter().all(|v| right_set.contains(v.as_str()))
}

/// The retained `expected` context object for an actor.
pub fn expected_context(actor: &EzzeActor) -> Map<String, Value> {
    let mut expected = Map::new();
    let mut put = |key: &str, value: Value| {
        expected.insert(key.to_owned(), value);
    };
    put("holdingId", json!(actor.holding_id));
    put("userId", json!(actor.user_id));
    put("companyId", json!(actor.company_id));
    put("branchId", json!(actor.branch_id));
    put("departmentId", json!(actor.department_id));
    put(
        "branchSlug",
        if actor.scope_kind == "holding" {
            Value::Null
        } else {
            json!(actor.branch_slug)
        },
    );
    put(
        "departmentSlug",
        if actor.scope_kind == "department" {
            json!(actor.department_slug)
        } else {
            Value::Null
        },
    );
    put("assignmentId", json!(actor.assignment_id));
    put("assignmentVersion", json!(actor.assignment_version));
    put("revision", json!(actor.revision));
    put("role", json!(actor.role));
    put("assignmentScopeKind", json!(actor.assignment_scope));
    expected
}

/// Verify a `{data, context}` envelope against the actor: shape first
/// (`..._RESPONSE_INVALID`), then identity (`WORK_CONTEXT_CHANGED` for any
/// expected-field, set or expiry mismatch), returning the data payload.
pub fn verified_data<'a>(
    actor: &EzzeActor,
    body: &'a Value,
    now_ms: i64,
) -> Result<&'a Value, &'static str> {
    let object = body.as_object().filter(|_| !body.is_array());
    let (Some(object), Some(context)) = (object, body.get("context").and_then(Value::as_object))
    else {
        return Err(CODE_RESPONSE_INVALID);
    };
    let Some(data) = object.get("data") else {
        return Err(CODE_RESPONSE_INVALID);
    };
    if !(data.is_object() || data.is_array()) {
        return Err(CODE_RESPONSE_INVALID);
    }
    let mismatch = expected_context(actor)
        .iter()
        .any(|(key, value)| context.get(key) != Some(value));
    let expires_ok = context
        .get("expiresAt")
        .and_then(safe_integer)
        .is_some_and(|expires| expires > now_ms);
    if mismatch
        || !actor.iam_present
        || !same_set(&actor.modules, context_get(context, "modules"))
        || !same_set(&actor.permissions, context_get(context, "permissions"))
        || !expires_ok
    {
        return Err(CODE_CONTEXT_CHANGED);
    }
    Ok(data)
}

fn context_get<'a>(context: &'a Map<String, Value>, key: &str) -> &'a Value {
    context.get(key).unwrap_or(&Value::Null)
}

const METRIC_FIELDS: [&str; 8] = [
    "salesCount",
    "salesMinor",
    "staffCount",
    "receivableCount",
    "receivableMinor",
    "payableCount",
    "payableMinor",
    "updatedAt",
];

/// Parse the metrics payload: an object whose eight fields are all safe
/// integers (extra fields ignored, as retained).
pub fn parse_metrics(value: &Value) -> Result<EzzeMetrics, &'static str> {
    let Some(object) = value.as_object() else {
        return Err(CODE_RESPONSE_INVALID);
    };
    let mut fields = [0i64; 8];
    for (slot, name) in fields.iter_mut().zip(METRIC_FIELDS) {
        let Some(field) = object.get(name).and_then(safe_integer) else {
            return Err(CODE_RESPONSE_INVALID);
        };
        *slot = field;
    }
    Ok(EzzeMetrics {
        sales_count: fields[0],
        sales_minor: fields[1],
        staff_count: fields[2],
        receivable_count: fields[3],
        receivable_minor: fields[4],
        payable_count: fields[5],
        payable_minor: fields[6],
        updated_at: fields[7],
    })
}

/// Retained outbound bound: the encoded `{metrics}` body must fit 4096
/// bytes before the narrative lower is called.
pub fn narrative_request_valid(metrics: &EzzeMetrics) -> bool {
    json!({ "metrics": metrics }).to_string().len() <= MAX_REQUEST_BYTES
}

/// Parse the narrative payload: `generated` needs non-empty content of at
/// most 2400 UTF-16 units; the three bare statuses pass through.
pub fn parse_narrative(value: &Value) -> Result<EzzeNarrative, &'static str> {
    let Some(object) = value.as_object() else {
        return Err(CODE_RESPONSE_INVALID);
    };
    match object.get("status").and_then(Value::as_str) {
        Some("missing") => Ok(EzzeNarrative::Missing),
        Some("unauthorized") => Ok(EzzeNarrative::Unauthorized),
        Some("unavailable") => Ok(EzzeNarrative::Unavailable),
        Some("generated") => {
            let content = object
                .get("content")
                .and_then(Value::as_str)
                .filter(|c| !c.is_empty() && c.encode_utf16().count() <= MAX_CONTENT_UTF16)
                .ok_or(CODE_RESPONSE_INVALID)?;
            Ok(EzzeNarrative::Generated {
                content: content.to_owned(),
            })
        }
        _ => Err(CODE_RESPONSE_INVALID),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> EzzeActor {
        EzzeActor {
            holding_id: "h004".into(),
            user_id: "usr_ezze_owner".into(),
            company_id: "ezze-co".into(),
            branch_id: Some("ezze-main".into()),
            department_id: None,
            scope_kind: "branch".into(),
            branch_slug: Some("main".into()),
            department_slug: None,
            assignment_id: "asg-1".into(),
            assignment_version: 7,
            revision: 11,
            role: "holding_owner".into(),
            assignment_scope: Some("branch".into()),
            modules: vec!["pos".into(), "finance".into()],
            permissions: vec!["pos.read".into(), "finance.read".into()],
            iam_present: true,
        }
    }

    fn envelope(actor: &EzzeActor) -> Value {
        let mut context = expected_context(actor);
        context.insert("modules".into(), json!(actor.modules));
        context.insert("permissions".into(), json!(["finance.read", "pos.read"]));
        context.insert("expiresAt".into(), json!(2_000_000));
        json!({
            "data": {"salesCount": 3, "salesMinor": 1500, "staffCount": 4,
                "receivableCount": 1, "receivableMinor": 900, "payableCount": 2,
                "payableMinor": 300, "updatedAt": 123},
            "context": context,
        })
    }

    #[test]
    fn verified_envelope_passes_identical_and_reordered_sets() {
        let actor = actor();
        let body = envelope(&actor);
        let data = verified_data(&actor, &body, 1_000).unwrap();
        assert_eq!(data["salesCount"], json!(3));
    }

    #[test]
    fn verified_envelope_rejects_context_changes() {
        let actor = actor();
        for mutate in [
            |c: &mut Map<String, Value>| {
                c.insert("companyId".into(), json!("other-co"));
            },
            |c: &mut Map<String, Value>| {
                c.insert("modules".into(), json!(["pos"]));
            },
            |c: &mut Map<String, Value>| {
                c.insert("permissions".into(), json!(["pos.read", ""]));
            },
            |c: &mut Map<String, Value>| {
                c.insert("expiresAt".into(), json!(1_000));
            },
            |c: &mut Map<String, Value>| {
                c.remove("revision");
            },
        ] {
            let mut body = envelope(&actor);
            mutate(body["context"].as_object_mut().unwrap());
            assert_eq!(
                verified_data(&actor, &body, 1_000),
                Err(CODE_CONTEXT_CHANGED)
            );
        }
        let mut no_iam = actor.clone();
        no_iam.iam_present = false;
        assert_eq!(
            verified_data(&no_iam, &envelope(&actor), 1_000),
            Err(CODE_CONTEXT_CHANGED)
        );
    }

    #[test]
    fn verified_envelope_rejects_bad_shapes() {
        let actor = actor();
        assert_eq!(
            verified_data(&actor, &json!([1, 2]), 1_000),
            Err(CODE_RESPONSE_INVALID)
        );
        assert_eq!(
            verified_data(&actor, &json!({"context": {}}), 1_000),
            Err(CODE_RESPONSE_INVALID)
        );
        let mut body = envelope(&actor);
        body["data"] = json!("text");
        assert_eq!(
            verified_data(&actor, &body, 1_000),
            Err(CODE_RESPONSE_INVALID)
        );
    }

    #[test]
    fn metrics_require_all_safe_integers() {
        let metrics = parse_metrics(&json!({
            "salesCount": 3, "salesMinor": 1500, "staffCount": 4,
            "receivableCount": 1, "receivableMinor": 900, "payableCount": 2,
            "payableMinor": 300, "updatedAt": 123, "extra": true,
        }))
        .unwrap();
        assert_eq!(metrics.sales_minor, 1500);
        for bad in [
            json!({"salesCount": 1.5}),
            json!({"salesCount": 9_007_199_254_740_992u64}),
            json!({"salesCount": "3"}),
        ] {
            let mut value = json!({
                "salesCount": 3, "salesMinor": 1, "staffCount": 1, "receivableCount": 1,
                "receivableMinor": 1, "payableCount": 1, "payableMinor": 1, "updatedAt": 1,
            });
            value
                .as_object_mut()
                .unwrap()
                .insert("salesCount".into(), bad["salesCount"].clone());
            assert_eq!(parse_metrics(&value), Err(CODE_RESPONSE_INVALID));
        }
        assert!(narrative_request_valid(&metrics));
    }

    #[test]
    fn narrative_union_and_content_bound() {
        assert_eq!(
            parse_narrative(&json!({"status": "missing"})),
            Ok(EzzeNarrative::Missing)
        );
        assert_eq!(
            parse_narrative(&json!({"status": "generated", "content": "Briefing."})),
            Ok(EzzeNarrative::Generated {
                content: "Briefing.".into()
            })
        );
        // 1201 astral chars = 2402 UTF-16 units: over the retained bound.
        let long = "\u{1f600}".repeat(1201);
        assert_eq!(
            parse_narrative(&json!({"status": "generated", "content": long})),
            Err(CODE_RESPONSE_INVALID)
        );
        assert_eq!(
            parse_narrative(&json!({"status": "generated", "content": ""})),
            Err(CODE_RESPONSE_INVALID)
        );
        assert_eq!(
            parse_narrative(&json!({"status": "ready", "content": "x"})),
            Err(CODE_RESPONSE_INVALID)
        );
    }
}
