//! Pure classification for the exact-path `POST /crm` dispatch.
//!
//! Mirrors the retained TypeScript route plus its native-command bridge:
//! `domain:"identity"` stays on the identity branch, the lead/opportunity
//! actions in `leads_native` are stripped to their exact bridge bodies, a
//! missing `id` creates a lead, and every other string-`id` command fails
//! closed because its TypeScript writer was deleted. No transport, session
//! or SQL lives here.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};

/// One classified exact-path CRM command. Lead/opportunity bodies are the
/// already-stripped bridge bodies; identity and create pass the raw body to
/// their backend routers' validators.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CrmRouteCommand<'a> {
    Identity,
    CreateLead,
    LeadChange { lead_id: &'a str, body: Value },
    OpportunityChange { lead_id: &'a str, body: Value },
}

fn command_required() -> BusinessError {
    BusinessError::invalid("COMMAND_REQUIRED", "Provide a CRM command.")
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "NATIVE_CRM_COMMAND_REQUEST_INVALID",
        "Use one bounded native CRM command.",
    )
}

fn not_native() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_CRM_COMMAND_UNAVAILABLE",
        "The native CRM command service is unavailable.",
    )
}

fn identifier(input: &Map<String, Value>, key: &str) -> Result<String, BusinessError> {
    let value = input
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty() && value.chars().count() <= 200)
        .ok_or_else(request_invalid)?;
    Ok(value.to_owned())
}

fn positive(input: &Map<String, Value>, key: &str) -> Result<i64, BusinessError> {
    let value = input
        .get(key)
        .and_then(Value::as_i64)
        .filter(|value| *value >= 1)
        .ok_or_else(request_invalid)?;
    Ok(value)
}

fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if value.chars().count() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| {
        bytes[range.clone()]
            .iter()
            .all(u8::is_ascii_digit)
            .then(|| {
                bytes[range]
                    .iter()
                    .fold(0_i32, |acc, byte| acc * 10 + i32::from(byte - b'0'))
            })
    };
    let (Some(year), Some(month), Some(day)) = (digits(0..4), digits(5..7), digits(8..10)) else {
        return false;
    };
    if !(1..=12).contains(&month) {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=days).contains(&day)
}

fn date_field(input: &Map<String, Value>, key: &str) -> Result<String, BusinessError> {
    let value = input
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| valid_date(value))
        .ok_or_else(request_invalid)?;
    Ok(value.to_owned())
}

fn valid_expected_value(value: &str) -> bool {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    !whole.is_empty()
        && whole.chars().count() <= 12
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && fraction.is_none_or(|fraction| {
            !fraction.is_empty()
                && fraction.chars().count() <= 2
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn lead_body(input: &Map<String, Value>, action: &str) -> Result<Value, BusinessError> {
    let mut body = Map::new();
    body.insert("action".into(), Value::String(action.to_owned()));
    body.insert(
        "expectedVersion".into(),
        Value::from(positive(input, "expectedVersion")?),
    );
    body.insert("reason".into(), Value::String(identifier(input, "reason")?));
    if action == "reassign" {
        body.insert(
            "ownerId".into(),
            Value::String(identifier(input, "ownerId")?),
        );
        body.insert(
            "dueDate".into(),
            Value::String(date_field(input, "dueDate")?),
        );
    }
    if action == "qualify" {
        body.insert(
            "customerId".into(),
            Value::String(identifier(input, "customerId")?),
        );
        let expected = input
            .get("expectedValue")
            .and_then(Value::as_str)
            .filter(|value| valid_expected_value(value))
            .ok_or_else(request_invalid)?;
        body.insert("expectedValue".into(), Value::String(expected.to_owned()));
        body.insert(
            "closeDate".into(),
            Value::String(date_field(input, "closeDate")?),
        );
    }
    Ok(Value::Object(body))
}

const LOSS_REASONS: [&str; 6] = [
    "price",
    "availability",
    "competitor",
    "timing",
    "no_response",
    "other",
];

fn opportunity_body(input: &Map<String, Value>, action: &str) -> Result<Value, BusinessError> {
    let mut body = Map::new();
    body.insert("action".into(), Value::String(action.to_owned()));
    body.insert(
        "expectedVersion".into(),
        Value::from(positive(input, "expectedVersion")?),
    );
    body.insert(
        "leadVersion".into(),
        Value::from(positive(input, "leadVersion")?),
    );
    body.insert("reason".into(), Value::String(identifier(input, "reason")?));
    if action == "link-quote" {
        body.insert(
            "quoteId".into(),
            Value::String(identifier(input, "quoteId")?),
        );
        body.insert(
            "quoteVersion".into(),
            Value::from(positive(input, "quoteVersion")?),
        );
    }
    if action == "win" {
        body.insert(
            "salesId".into(),
            Value::String(identifier(input, "salesId")?),
        );
        body.insert(
            "salesVersion".into(),
            Value::from(positive(input, "salesVersion")?),
        );
    }
    if action == "lose" && input.contains_key("lossReason") {
        let reason = input
            .get("lossReason")
            .and_then(Value::as_str)
            .filter(|value| LOSS_REASONS.contains(value))
            .ok_or_else(request_invalid)?;
        body.insert("lossReason".into(), Value::String(reason.to_owned()));
    }
    if action == "win-pms" {
        body.insert(
            "reservationId".into(),
            Value::String(identifier(input, "reservationId")?),
        );
        body.insert(
            "propertyId".into(),
            Value::String(identifier(input, "propertyId")?),
        );
    }
    Ok(Value::Object(body))
}

/// Classify one decoded exact-path body. Non-native string-`id` commands
/// and native actions without a usable `id` fail closed with the retained
/// route's 503, never a TypeScript fallback.
pub fn crm_route_command(input: &Value) -> Result<CrmRouteCommand<'_>, BusinessError> {
    let Value::Object(input) = input else {
        return Err(command_required());
    };
    if input.get("domain").and_then(Value::as_str) == Some("identity") {
        return Ok(CrmRouteCommand::Identity);
    }
    let action = input.get("action").and_then(Value::as_str);
    let lead_id = input
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty());
    let domain = input.get("domain").and_then(Value::as_str);
    if domain == Some("opportunity")
        && action.is_some_and(super::leads_native::native_opportunity_action)
    {
        return lead_id.map_or_else(
            || Err(not_native()),
            |id| {
                opportunity_body(input, action.unwrap())
                    .map(|body| CrmRouteCommand::OpportunityChange { lead_id: id, body })
            },
        );
    }
    if domain.is_none() && action.is_some_and(super::leads_native::native_lead_action) {
        return lead_id.map_or_else(
            || Err(not_native()),
            |id| {
                lead_body(input, action.unwrap())
                    .map(|body| CrmRouteCommand::LeadChange { lead_id: id, body })
            },
        );
    }
    if input.get("id").and_then(Value::as_str).is_some() {
        return Err(not_native());
    }
    Ok(CrmRouteCommand::CreateLead)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn non_object_requires_a_command() {
        assert_eq!(
            crm_route_command(&json!([])).unwrap_err().code,
            "COMMAND_REQUIRED"
        );
        assert_eq!(
            crm_route_command(&json!(null)).unwrap_err().code,
            "COMMAND_REQUIRED"
        );
    }

    #[test]
    fn identity_and_create_classify_before_native_actions() {
        assert_eq!(
            crm_route_command(&json!({"domain":"identity","action":"create-account"})),
            Ok(CrmRouteCommand::Identity)
        );
        assert_eq!(
            crm_route_command(&json!({"title":"New lead"})),
            Ok(CrmRouteCommand::CreateLead)
        );
        assert_eq!(
            crm_route_command(&json!({"id":7,"title":"New lead"})),
            Ok(CrmRouteCommand::CreateLead)
        );
    }

    #[test]
    fn lead_bodies_are_stripped_to_the_bridge_shape() {
        let input = json!({
            "id":"lead-1","action":"reassign","expectedVersion":2,
            "reason":"Territory move","ownerId":"user-2","dueDate":"2026-02-28",
            "extra":true
        });
        assert_eq!(
            crm_route_command(&input),
            Ok(CrmRouteCommand::LeadChange {
                lead_id: "lead-1",
                body: json!({
                    "action":"reassign","expectedVersion":2,
                    "reason":"Territory move","ownerId":"user-2",
                    "dueDate":"2026-02-28"
                }),
            })
        );
        let qualify = json!({
            "id":"lead-1","action":"qualify","expectedVersion":1,
            "reason":"Ready","customerId":"customer-1",
            "expectedValue":"1200.50","closeDate":"2026-02-29"
        });
        assert_eq!(
            crm_route_command(&qualify).unwrap_err().code,
            "NATIVE_CRM_COMMAND_REQUEST_INVALID"
        );
    }

    #[test]
    fn opportunity_bodies_carry_only_their_action_fields() {
        let win = json!({
            "domain":"opportunity","id":"lead-1","action":"win",
            "expectedVersion":3,"leadVersion":2,"reason":"Signed",
            "salesId":"sales-1","salesVersion":4,"quoteId":"dropped"
        });
        assert_eq!(
            crm_route_command(&win),
            Ok(CrmRouteCommand::OpportunityChange {
                lead_id: "lead-1",
                body: json!({
                    "action":"win","expectedVersion":3,"leadVersion":2,
                    "reason":"Signed","salesId":"sales-1","salesVersion":4
                }),
            })
        );
        let lose = json!({
            "domain":"opportunity","id":"lead-1","action":"lose",
            "expectedVersion":1,"leadVersion":1,"reason":"Late","lossReason":"price"
        });
        let routed = crm_route_command(&lose).unwrap();
        assert_eq!(
            routed,
            CrmRouteCommand::OpportunityChange {
                lead_id: "lead-1",
                body: json!({
                    "action":"lose","expectedVersion":1,"leadVersion":1,
                    "reason":"Late","lossReason":"price"
                }),
            }
        );
    }

    #[test]
    fn native_actions_without_a_usable_id_fail_closed() {
        let missing = json!({
            "action":"reassign","expectedVersion":1,"reason":"Move",
            "ownerId":"user-2","dueDate":"2026-03-01"
        });
        assert_eq!(
            crm_route_command(&missing).unwrap_err().code,
            "NATIVE_CRM_COMMAND_UNAVAILABLE"
        );
        let empty = json!({
            "domain":"opportunity","id":"","action":"lose",
            "expectedVersion":1,"leadVersion":1,"reason":"Late"
        });
        assert_eq!(
            crm_route_command(&empty).unwrap_err().code,
            "NATIVE_CRM_COMMAND_UNAVAILABLE"
        );
    }

    #[test]
    fn other_string_id_commands_fail_closed_instead_of_creating() {
        let input = json!({"id":"lead-1","action":"archive"});
        assert_eq!(
            crm_route_command(&input).unwrap_err().code,
            "NATIVE_CRM_COMMAND_UNAVAILABLE"
        );
        let bad_loss = json!({
            "domain":"opportunity","id":"lead-1","action":"lose",
            "expectedVersion":1,"leadVersion":1,"reason":"Late","lossReason":"unknown"
        });
        assert_eq!(
            crm_route_command(&bad_loss).unwrap_err().code,
            "NATIVE_CRM_COMMAND_REQUEST_INVALID"
        );
    }
}
