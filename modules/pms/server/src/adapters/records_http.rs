//! Native PMS stock-record and lost-property decode for the bare
//! workspace path.
//!
//! No exact subpath router exists for this family: composition dispatches
//! `POST /pms` (and the front catch-all) through the bare
//! `PmsService::records` entry, so this module owns only the strict body
//! decode and the service response envelope. Account session resolution,
//! current IAM/assignment authority, the serializable owner unit, the
//! PMS actor and stock posting remain composition responsibilities;
//! decoded property/version facts are selectors the owner re-checks
//! inside the unit, never authority.
use crate::domain::records::{
    PmsLostReleaseInput, PmsLostReleaseState, PmsLostSaveInput, PmsMovementInput,
    PmsRecordsCommand, PmsRecordsInput, PmsRecordsOperation, invalid as command_invalid,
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

const MOVEMENT: [&str; 8] = [
    "minibar.charge",
    "supply.consume",
    "linen.receive",
    "linen.issue",
    "linen.return",
    "linen.wash",
    "linen.clean",
    "linen.loss",
];

fn is_movement(operation: PmsRecordsOperation) -> bool {
    MOVEMENT.contains(&operation.as_str())
}

/// Decode one bare stock-record / lost-property command body.
///
/// Wire shape (bare `POST /pms`, retained): root
/// `{operation, propertyId, expectedVersion, input}` with the operation
/// fields inside `input`. The front catch-all sends the same fields flat
/// at the root; both layouts decode here, unknown fields fail closed with
/// the family invalid code, and retained engine defaults apply
/// (movement `roomId`/`guestAccountId`/`reason` and `lost.save`
/// `guestId`/`notes` default `""`).
pub fn decode_records_command(value: Value) -> Result<PmsRecordsCommand, BusinessError> {
    let root = value.as_object().ok_or_else(invalid)?;
    let operation = PmsRecordsOperation::parse(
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
    let (decoded, allowed): (PmsRecordsInput, &[&str]) = if is_movement(operation) {
        (
            PmsRecordsInput::Movement(PmsMovementInput {
                item_id: req_str(input, "itemId")?,
                quantity: req_int(input, "quantity")?,
                room_id: str_or(input, "roomId", "")?,
                guest_account_id: str_or(input, "guestAccountId", "")?,
                reason: str_or(input, "reason", "")?,
            }),
            &["itemId", "quantity", "roomId", "guestAccountId", "reason"][..],
        )
    } else if operation == PmsRecordsOperation::LostSave {
        (
            PmsRecordsInput::LostSave(PmsLostSaveInput {
                id: opt_str(input, "id")?,
                description: req_str(input, "description")?,
                room_id: req_str(input, "roomId")?,
                guest_id: str_or(input, "guestId", "")?,
                location: req_str(input, "location")?,
                notes: str_or(input, "notes", "")?,
                found_date: req_str(input, "foundDate")?,
            }),
            &[
                "id",
                "description",
                "roomId",
                "guestId",
                "location",
                "notes",
                "foundDate",
            ][..],
        )
    } else {
        (
            PmsRecordsInput::LostRelease(PmsLostReleaseInput {
                id: req_str(input, "id")?,
                state: PmsLostReleaseState::parse(&req_str(input, "state")?).ok_or_else(invalid)?,
                notes: req_str(input, "notes")?,
            }),
            &["id", "state", "notes"][..],
        )
    };
    if flat {
        let mut root_allowed = ENVELOPE.to_vec();
        root_allowed.extend(allowed.iter().copied());
        strict_keys(root, &root_allowed)?;
    } else {
        strict_keys(root, &ENVELOPE)?;
        strict_keys(input, allowed)?;
    }
    let mut command = PmsRecordsCommand {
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
pub struct PmsRecordsHttpResponse {
    pub data: Value,
    pub context: Value,
}

impl PmsRecordsHttpResponse {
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
        let charge = decode_records_command(json!({
            "operation": "minibar.charge", "propertyId": "prop-1", "expectedVersion": 3,
            "input": {"itemId": "item-1", "quantity": 2, "roomId": " room-1 ", "guestAccountId": "acc-1"}
        }))
        .unwrap();
        match charge.input {
            PmsRecordsInput::Movement(input) => {
                assert_eq!(input.item_id, "item-1");
                assert_eq!(input.quantity, 2);
                assert_eq!(input.room_id, "room-1");
                assert_eq!(input.guest_account_id, "acc-1");
                assert_eq!(input.reason, "");
            }
            other => panic!("unexpected input {other:?}"),
        }
        for operation in MOVEMENT {
            let flat = decode_records_command(json!({
                "operation": operation, "propertyId": "prop-1", "expectedVersion": 4,
                "itemId": "item-1", "quantity": 1, "reason": " used "
            }))
            .unwrap();
            assert_eq!(flat.operation().as_str(), operation);
        }
        let lost = decode_records_command(json!({
            "operation": "lost.save", "propertyId": "prop-1", "expectedVersion": 5,
            "input": {"description": " Wallet ", "roomId": "room-1", "location": " Lobby ", "foundDate": "2026-11-04"}
        }))
        .unwrap();
        match lost.input {
            PmsRecordsInput::LostSave(input) => {
                assert_eq!(input.id, None);
                assert_eq!(input.description, "Wallet");
                assert_eq!(input.guest_id, "");
                assert_eq!(input.location, "Lobby");
                assert_eq!(input.notes, "");
            }
            other => panic!("unexpected input {other:?}"),
        }
        let flat_lost = decode_records_command(json!({
            "operation": "lost.save", "propertyId": "prop-1", "expectedVersion": 6,
            "id": "lost-1", "description": "Keys", "roomId": "room-1", "guestId": "guest-1",
            "location": "Desk", "notes": " frag ", "foundDate": "2026-11-05"
        }))
        .unwrap();
        assert_eq!(flat_lost.operation(), PmsRecordsOperation::LostSave);
        let release = decode_records_command(json!({
            "operation": "lost.release", "propertyId": "prop-1", "expectedVersion": 7,
            "input": {"id": "lost-1", "state": "returned", "notes": " handed over "}
        }))
        .unwrap();
        match release.input {
            PmsRecordsInput::LostRelease(input) => {
                assert_eq!(input.state, PmsLostReleaseState::Returned);
                assert_eq!(input.notes, "handed over");
            }
            other => panic!("unexpected input {other:?}"),
        }
        let flat_release = decode_records_command(json!({
            "operation": "lost.release", "propertyId": "prop-1", "expectedVersion": 8,
            "id": "lost-1", "state": "disposed", "notes": "binned"
        }))
        .unwrap();
        assert_eq!(flat_release.operation(), PmsRecordsOperation::LostRelease);
    }

    #[test]
    fn rejects_unknown_op_field_and_bad_envelope() {
        for body in [
            json!({"operation": "linen.count", "propertyId": "p", "expectedVersion": 1, "input": {"itemId": "i", "quantity": 1}}),
            json!({"operation": "minibar.charge", "propertyId": "p", "expectedVersion": 1, "input": {"itemId": "i", "quantity": 1, "extra": 1}}),
            json!({"operation": "supply.consume", "propertyId": "p", "expectedVersion": 1, "input": {"itemId": "i", "quantity": 0}}),
            json!({"operation": "lost.save", "propertyId": "p", "expectedVersion": 1, "input": {"description": "d", "roomId": "r", "location": "l"}}),
            json!({"operation": "lost.release", "propertyId": "p", "expectedVersion": 1, "id": "l", "state": "lost", "notes": "n"}),
            json!({"operation": "linen.wash", "propertyId": "p", "expectedVersion": 1, "itemId": "i", "quantity": 1, "bogus": 1}),
        ] {
            let error = decode_records_command(body).unwrap_err();
            assert_eq!(error.code, "PMS_RECORDS_REQUEST_INVALID");
        }
    }

    #[test]
    fn response_value_wraps_data_and_context() {
        let reply = PmsRecordsHttpResponse {
            data: json!({"id": "movement-1"}),
            context: json!({"companyId": "company-1"}),
        }
        .value();
        assert_eq!(reply["data"]["id"], "movement-1");
        assert_eq!(reply["context"]["companyId"], "company-1");
    }
}
