//! Native PMS stay-lifecycle command decode for the bare workspace path.
//!
//! No exact subpath router exists for this family: composition dispatches
//! `POST /pms` (and the front catch-all) through the bare
//! `PmsService::stay_lifecycle` entry, so this module owns only the strict
//! body decode and the service response envelope. Account session
//! resolution, current IAM/assignment authority, the Commercial
//! entitlement (`pms.front-desk` settle-existing), the serializable owner
//! unit and the PMS actor remain composition responsibilities; decoded
//! property/version facts are selectors the owner re-checks inside the
//! unit, never authority.
use crate::domain::stay_lifecycle::{
    PmsStayCheckOutInput, PmsStayGuestInput, PmsStayLifecycleCommand, PmsStayLifecycleInput,
    PmsStayLifecycleOperation, PmsStayRefInput, PmsStayRouteInput, PmsStayVoidInput,
    invalid as command_invalid,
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

fn opt_int(object: &Map<String, Value>, key: &str) -> Result<Option<i64>, BusinessError> {
    match object.get(key) {
        None => Ok(None),
        Some(Value::Number(value)) => value.as_i64().map(Some).ok_or_else(invalid),
        Some(_) => Err(invalid()),
    }
}

fn req_int(object: &Map<String, Value>, key: &str) -> Result<i64, BusinessError> {
    opt_int(object, key)?.ok_or_else(invalid)
}

fn opt_int_or(object: &Map<String, Value>, key: &str, default: i64) -> Result<i64, BusinessError> {
    Ok(opt_int(object, key)?.unwrap_or(default))
}

fn strict_keys(object: &Map<String, Value>, allowed: &[&str]) -> Result<(), BusinessError> {
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(invalid());
    }
    Ok(())
}

const ENVELOPE: [&str; 4] = ["operation", "propertyId", "expectedVersion", "input"];

/// Decode one bare stay-lifecycle command body.
///
/// Wire shape (bare `POST /pms`, retained): root
/// `{operation, propertyId, expectedVersion, input}` with the operation
/// fields inside `input`. The front catch-all sends the same fields flat
/// at the root; both layouts decode here, unknown fields fail closed with
/// the family invalid code, and engine defaults apply (`fee`/`lateFee`
/// default `0`, check-out `reason` defaults empty). The void record
/// guard travels as `input.expectedVersion` in the nested layout; in the
/// flat layout it travels as `expectedStayVersion` because the root
/// `expectedVersion` is the property version.
pub fn decode_stay_lifecycle_command(
    value: Value,
) -> Result<PmsStayLifecycleCommand, BusinessError> {
    let root = value.as_object().ok_or_else(invalid)?;
    let operation = PmsStayLifecycleOperation::parse(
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
    let void = |input: &Map<String, Value>| -> Result<PmsStayVoidInput, BusinessError> {
        Ok(PmsStayVoidInput {
            id: req_str(input, "id")?,
            reason: req_str(input, "reason")?,
            fee: opt_int_or(input, "fee", 0)?,
            expected_version: if flat {
                opt_int(input, "expectedStayVersion")?
            } else {
                opt_int(input, "expectedVersion")?
            },
        })
    };
    let ref_input = |input: &Map<String, Value>| -> Result<PmsStayRefInput, BusinessError> {
        Ok(PmsStayRefInput {
            stay_id: req_str(input, "id")?,
        })
    };
    let (decoded, allowed): (PmsStayLifecycleInput, &[&str]) = match operation {
        PmsStayLifecycleOperation::ReservationNoShow => (
            PmsStayLifecycleInput::ReservationNoShow(void(input)?),
            &[
                "id",
                "reason",
                "fee",
                "expectedVersion",
                "expectedStayVersion",
            ][..],
        ),
        PmsStayLifecycleOperation::StayCancel => (
            PmsStayLifecycleInput::StayCancel(void(input)?),
            &[
                "id",
                "reason",
                "fee",
                "expectedVersion",
                "expectedStayVersion",
            ][..],
        ),
        PmsStayLifecycleOperation::StayNoShow => (
            PmsStayLifecycleInput::StayNoShow(void(input)?),
            &[
                "id",
                "reason",
                "fee",
                "expectedVersion",
                "expectedStayVersion",
            ][..],
        ),
        PmsStayLifecycleOperation::StayGuest => (
            PmsStayLifecycleInput::StayGuest(PmsStayGuestInput {
                stay_id: req_str(input, "id")?,
                guest_id: req_str(input, "guestId")?,
            }),
            &["id", "guestId"][..],
        ),
        PmsStayLifecycleOperation::StayRouteGuestAccount => (
            PmsStayLifecycleInput::StayRouteGuestAccount(PmsStayRouteInput {
                stay_id: req_str(input, "id")?,
                guest_account_id: req_str(input, "guestAccountId")?,
            }),
            &["id", "guestAccountId"][..],
        ),
        PmsStayLifecycleOperation::StayCheckIn => (
            PmsStayLifecycleInput::StayCheckIn(ref_input(input)?),
            &["id"][..],
        ),
        PmsStayLifecycleOperation::StayPreviewCheckout => (
            PmsStayLifecycleInput::StayPreviewCheckout(ref_input(input)?),
            &["id"][..],
        ),
        PmsStayLifecycleOperation::StayCheckOut => (
            PmsStayLifecycleInput::StayCheckOut(PmsStayCheckOutInput {
                stay_id: req_str(input, "id")?,
                late_fee: opt_int_or(input, "lateFee", 0)?,
                reason: input
                    .get("reason")
                    .map(|value| value.as_str().map(str::to_owned).ok_or_else(invalid))
                    .transpose()?
                    .unwrap_or_default(),
            }),
            &["id", "lateFee", "reason"][..],
        ),
    };
    if flat {
        let mut root_allowed = ENVELOPE.to_vec();
        root_allowed.extend(allowed.iter().copied());
        root_allowed.push("expectedStayVersion");
        strict_keys(root, &root_allowed)?;
    } else {
        strict_keys(root, &ENVELOPE)?;
        strict_keys(input, allowed)?;
    }
    let mut command = PmsStayLifecycleCommand {
        operation,
        property_id,
        expected_version,
        expected_stay_version: None,
        input: decoded,
    };
    command.normalize();
    command.validate()?;
    Ok(command)
}

/// Bare service-entry reply. The composition entry adds the validated
/// current context; the front/workspace caller returns `data`.
#[derive(Clone, Debug)]
pub struct PmsStayLifecycleHttpResponse {
    pub data: Value,
    pub context: Value,
}

impl PmsStayLifecycleHttpResponse {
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
        let nested = decode_stay_lifecycle_command(json!({
            "operation": "stay.check_out", "propertyId": "prop-1", "expectedVersion": 3,
            "input": {"id": "stay-1", "lateFee": 500, "reason": " late "}
        }))
        .unwrap();
        assert_eq!(nested.property_id, "prop-1");
        assert_eq!(nested.expected_version, 3);
        match nested.input {
            PmsStayLifecycleInput::StayCheckOut(input) => {
                assert_eq!(input.stay_id, "stay-1");
                assert_eq!(input.late_fee, 500);
                assert_eq!(input.reason, "late");
            }
            other => panic!("unexpected input {other:?}"),
        }
        let flat = decode_stay_lifecycle_command(json!({
            "operation": "stay.check_in", "propertyId": "prop-1", "expectedVersion": 3,
            "id": "stay-1"
        }))
        .unwrap();
        assert_eq!(flat.operation(), PmsStayLifecycleOperation::StayCheckIn);
        let void = decode_stay_lifecycle_command(json!({
            "operation": "stay.cancel", "propertyId": "prop-1", "expectedVersion": 3,
            "input": {"id": "stay-1", "reason": "guest left", "expectedVersion": 2}
        }))
        .unwrap();
        match void.input {
            PmsStayLifecycleInput::StayCancel(input) => {
                assert_eq!(input.id, "stay-1");
                assert_eq!(input.fee, 0);
                assert_eq!(input.expected_version, Some(2));
            }
            other => panic!("unexpected input {other:?}"),
        }
    }

    #[test]
    fn rejects_unknown_op_field_and_bad_envelope() {
        for body in [
            json!({"operation": "stay.upgrade", "propertyId": "p", "expectedVersion": 1, "input": {"id": "s"}}),
            json!({"operation": "stay.check_in", "propertyId": "p", "expectedVersion": 1, "input": {"id": "s", "roomId": "r"}}),
            json!({"operation": "stay.check_in", "propertyId": "p", "expectedVersion": 1, "input": {}}),
            json!({"operation": "stay.check_in", "propertyId": "p", "expectedVersion": "1", "input": {"id": "s"}}),
            json!({"operation": "stay.check_in", "propertyId": "p", "expectedVersion": 1, "input": {"id": "s"}, "extra": 1}),
            json!({"operation": "stay.check_in", "propertyId": "p", "expectedVersion": 1, "id": "s", "bogus": 1}),
        ] {
            let error = decode_stay_lifecycle_command(body).unwrap_err();
            assert_eq!(error.code, "PMS_STAY_LIFECYCLE_REQUEST_INVALID");
        }
    }

    #[test]
    fn response_value_wraps_data_and_context() {
        let reply = PmsStayLifecycleHttpResponse {
            data: json!({"id": "stay-1"}),
            context: json!({"companyId": "company-1"}),
        }
        .value();
        assert_eq!(reply["data"]["id"], "stay-1");
        assert_eq!(reply["context"]["companyId"], "company-1");
    }
}
