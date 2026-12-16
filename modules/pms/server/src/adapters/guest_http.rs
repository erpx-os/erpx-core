//! Native PMS guest directory decode for the bare workspace path.
//!
//! No exact subpath router exists for this family: composition dispatches
//! `POST /pms` (and the front catch-all) through the bare
//! `PmsService::guest` entry, so this module owns only the strict body
//! decode and the service response envelope. Account session resolution,
//! current IAM/assignment authority, the serializable owner unit and the
//! PMS actor remain composition responsibilities; decoded
//! property/version facts are selectors the owner re-checks inside the
//! unit, never authority.
use crate::domain::guest::{
    PmsGuestCommand, PmsGuestInput, PmsGuestOperation, PmsGuestSaveInput, PmsServiceRequestInput,
    PmsServiceRequestState, invalid as command_invalid,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Map, Value};

fn invalid() -> BusinessError {
    command_invalid()
}

fn req_str(object: &Map<String, Value>, key: &str) -> Result<String, BusinessError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(invalid)
}

fn opt_str(object: &Map<String, Value>, key: &str) -> Result<Option<String>, BusinessError> {
    match object.get(key) {
        None => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(invalid()),
    }
}

fn str_or(object: &Map<String, Value>, key: &str, default: &str) -> Result<String, BusinessError> {
    match object.get(key) {
        None => Ok(default.to_owned()),
        Some(Value::String(value)) => Ok(value.clone()),
        Some(_) => Err(invalid()),
    }
}

fn req_int(object: &Map<String, Value>, key: &str) -> Result<i64, BusinessError> {
    object.get(key).and_then(Value::as_i64).ok_or_else(invalid)
}

fn strict_keys(object: &Map<String, Value>, allowed: &[&str]) -> Result<(), BusinessError> {
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(invalid());
    }
    Ok(())
}

const ENVELOPE: [&str; 4] = ["operation", "propertyId", "expectedVersion", "input"];

/// Decode one bare guest directory command body.
///
/// Wire shape (bare `POST /pms`, retained): root
/// `{operation, propertyId, expectedVersion, input}` with the operation
/// fields inside `input`. The front catch-all sends the same fields flat
/// at the root; both layouts decode here, unknown fields fail closed with
/// the family invalid code, and retained engine defaults apply
/// (`guest.save` texts default `""`; `guest.service_request` `state`
/// defaults `open`).
pub fn decode_guest_command(value: Value) -> Result<PmsGuestCommand, BusinessError> {
    let root = value.as_object().ok_or_else(invalid)?;
    let operation = PmsGuestOperation::parse(
        root.get("operation")
            .and_then(Value::as_str)
            .ok_or_else(invalid)?,
    )
    .ok_or_else(invalid)?;
    let property_id = req_str(root, "propertyId")?;
    let expected_version = req_int(root, "expectedVersion")?;
    let (input, flat) = match root.get("input") {
        Some(value) => (value.as_object().ok_or_else(invalid)?, false),
        None => (root, true),
    };
    let (decoded, allowed): (PmsGuestInput, &[&str]) = match operation {
        PmsGuestOperation::GuestSave => (
            PmsGuestInput::Save(PmsGuestSaveInput {
                id: opt_str(input, "id")?,
                name: req_str(input, "name")?,
                email: str_or(input, "email", "")?,
                phone: str_or(input, "phone", "")?,
                nationality: str_or(input, "nationality", "")?,
                document_ref: str_or(input, "documentRef", "")?,
                notes: str_or(input, "notes", "")?,
                preferred_language: opt_str(input, "preferredLanguage")?,
                room_preference: opt_str(input, "roomPreference")?,
            }),
            &[
                "id",
                "name",
                "email",
                "phone",
                "nationality",
                "documentRef",
                "notes",
                "preferredLanguage",
                "roomPreference",
            ][..],
        ),
        PmsGuestOperation::ServiceRequest => (
            PmsGuestInput::ServiceRequest(PmsServiceRequestInput {
                guest_id: req_str(input, "guestId")?,
                request_id: opt_str(input, "requestId")?,
                text: req_str(input, "text")?,
                state: match input.get("state") {
                    None => PmsServiceRequestState::Open,
                    Some(value) => value
                        .as_str()
                        .and_then(PmsServiceRequestState::parse)
                        .ok_or_else(invalid)?,
                },
            }),
            &["guestId", "requestId", "text", "state"][..],
        ),
    };
    if flat {
        let mut root_allowed = ENVELOPE.to_vec();
        root_allowed.extend(allowed.iter().copied());
        strict_keys(root, &root_allowed)?;
    } else {
        strict_keys(root, &ENVELOPE)?;
        strict_keys(input, allowed)?;
    }
    let mut command = PmsGuestCommand {
        operation,
        property_id,
        expected_version,
        input: decoded,
    };
    command.normalize();
    command.validate()?;
    Ok(command)
}

/// Bare service-entry reply. The composition entry adds the validated
/// current context; the front/workspace caller returns `data`.
#[derive(Clone, Debug)]
pub struct PmsGuestHttpResponse {
    pub data: Value,
    pub context: Value,
}

impl PmsGuestHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn decodes_bare_nested_and_flat_layouts() {
        let save = decode_guest_command(json!({
            "operation": "guest.save", "propertyId": "prop-1", "expectedVersion": 3,
            "input": {"name": " Ada Lovelace ", "email": "ada@example.com", "phone": " 081 ", "preferredLanguage": " en "}
        }))
        .unwrap();
        match save.input {
            PmsGuestInput::Save(input) => {
                assert_eq!(input.id, None);
                assert_eq!(input.name, "Ada Lovelace");
                assert_eq!(input.email, "ada@example.com");
                assert_eq!(input.phone, "081");
                assert_eq!(input.nationality, "");
                assert_eq!(input.document_ref, "");
                assert_eq!(input.notes, "");
                assert_eq!(input.preferred_language.as_deref(), Some("en"));
                assert_eq!(input.room_preference, None);
            }
            other => panic!("unexpected input {other:?}"),
        }
        let flat = decode_guest_command(json!({
            "operation": "guest.save", "propertyId": "prop-1", "expectedVersion": 4,
            "id": "guest-1", "name": "Grace", "notes": "vip"
        }))
        .unwrap();
        assert_eq!(flat.operation(), PmsGuestOperation::GuestSave);
        match flat.input {
            PmsGuestInput::Save(input) => {
                assert_eq!(input.id.as_deref(), Some("guest-1"));
                assert_eq!(input.email, "");
            }
            other => panic!("unexpected input {other:?}"),
        }
        let request = decode_guest_command(json!({
            "operation": "guest.service_request", "propertyId": "prop-1", "expectedVersion": 5,
            "input": {"guestId": "guest-1", "text": " extra towels "}
        }))
        .unwrap();
        match request.input {
            PmsGuestInput::ServiceRequest(input) => {
                assert_eq!(input.guest_id, "guest-1");
                assert_eq!(input.request_id, None);
                assert_eq!(input.text, "extra towels");
                assert_eq!(input.state, PmsServiceRequestState::Open);
            }
            other => panic!("unexpected input {other:?}"),
        }
        let flat_request = decode_guest_command(json!({
            "operation": "guest.service_request", "propertyId": "prop-1", "expectedVersion": 6,
            "guestId": "guest-1", "requestId": "req-1", "text": "done", "state": "completed"
        }))
        .unwrap();
        match flat_request.input {
            PmsGuestInput::ServiceRequest(input) => {
                assert_eq!(input.request_id.as_deref(), Some("req-1"));
                assert_eq!(input.state, PmsServiceRequestState::Completed);
            }
            other => panic!("unexpected input {other:?}"),
        }
    }

    #[test]
    fn rejects_unknown_op_field_and_bad_envelope() {
        for body in [
            json!({"operation": "guest.delete", "propertyId": "p", "expectedVersion": 1, "input": {"name": "n"}}),
            json!({"operation": "guest.save", "propertyId": "p", "expectedVersion": 1, "input": {"name": "n", "extra": 1}}),
            json!({"operation": "guest.save", "propertyId": "p", "expectedVersion": 1, "input": {"email": "a@b.co"}}),
            json!({"operation": "guest.save", "propertyId": "p", "expectedVersion": 1, "name": "n", "bogus": 1}),
            json!({"operation": "guest.service_request", "propertyId": "p", "expectedVersion": 1, "input": {"guestId": "g", "text": "t", "state": "pending"}}),
            json!({"operation": "guest.service_request", "propertyId": "p", "expectedVersion": "1", "input": {"guestId": "g", "text": "t"}}),
        ] {
            let error = decode_guest_command(body).unwrap_err();
            assert_eq!(error.code, "PMS_GUEST_REQUEST_INVALID");
        }
    }

    #[test]
    fn response_value_wraps_data_and_context() {
        let reply = PmsGuestHttpResponse {
            data: json!({"id": "guest-1"}),
            context: json!({"companyId": "company-1"}),
        }
        .value();
        assert_eq!(reply["data"]["id"], "guest-1");
        assert_eq!(reply["context"]["companyId"], "company-1");
    }
}
