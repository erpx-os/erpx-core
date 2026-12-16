//! Native PMS cashier credit/shift decode for the bare workspace path.
//!
//! No exact subpath router exists for this family: composition dispatches
//! `POST /pms` (and the front catch-all) through the bare
//! `PmsService::cashier` entry, so this module owns only the strict body
//! decode and the service response envelope. Account session resolution,
//! current IAM/assignment authority, the linked-person aliases for the
//! retained `samePerson` independence check, the serializable owner unit
//! and the PMS actor remain composition responsibilities; decoded
//! property/version facts are selectors the owner re-checks inside the
//! unit, never authority. Journal posting for `cash.move` and nonzero
//! shift variances stays with the Finance posting port on the plan.
use crate::domain::cashier::{
    PmsCashMoveInput, PmsCashierCommand, PmsCashierInput, PmsCashierOperation,
    PmsCreditDecisionInput, PmsCreditRequestInput, PmsShiftCloseInput, PmsShiftOpenInput,
    PmsShiftReviewInput, invalid as command_invalid,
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

/// Decode one bare cashier command body.
///
/// Wire shape (bare `POST /pms`, retained): root
/// `{operation, propertyId, expectedVersion, input}` with the operation
/// fields inside `input`. The front catch-all sends the same fields flat
/// at the root; both layouts decode here and unknown fields fail closed
/// with the family invalid code. `credit.approve`/`credit.reject` share
/// the retained `{id}` ref input; `shift.close`/`shift.review` take the
/// shift as `{id}` in the retained engine while `cash.move` names it
/// `shiftId` (receipt acknowledgement keys on `input.shiftId` there).
pub fn decode_cashier_command(value: Value) -> Result<PmsCashierCommand, BusinessError> {
    let root = value.as_object().ok_or_else(invalid)?;
    let operation = PmsCashierOperation::parse(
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
    let (decoded, allowed): (PmsCashierInput, &[&str]) = match operation {
        PmsCashierOperation::CreditRequest => (
            PmsCashierInput::CreditRequest(PmsCreditRequestInput {
                party_id: req_str(input, "partyId")?,
                limit: req_int(input, "limit")?,
                terms: req_int(input, "terms")?,
            }),
            &["partyId", "limit", "terms"][..],
        ),
        PmsCashierOperation::CreditApprove | PmsCashierOperation::CreditReject => (
            PmsCashierInput::CreditDecision(PmsCreditDecisionInput {
                credit_id: req_str(input, "id")?,
            }),
            &["id"][..],
        ),
        PmsCashierOperation::ShiftOpen => (
            PmsCashierInput::ShiftOpen(PmsShiftOpenInput {
                name: req_str(input, "name")?,
                opening: req_int(input, "opening")?,
            }),
            &["name", "opening"][..],
        ),
        PmsCashierOperation::ShiftClose => (
            PmsCashierInput::ShiftClose(PmsShiftCloseInput {
                shift_id: req_str(input, "id")?,
                counted: req_int(input, "counted")?,
                handover: req_str(input, "handover")?,
            }),
            &["id", "counted", "handover"][..],
        ),
        PmsCashierOperation::ShiftReview => (
            PmsCashierInput::ShiftReview(PmsShiftReviewInput {
                shift_id: req_str(input, "id")?,
            }),
            &["id"][..],
        ),
        PmsCashierOperation::CashMove => (
            PmsCashierInput::CashMove(PmsCashMoveInput {
                shift_id: req_str(input, "shiftId")?,
                amount: req_int(input, "amount")?,
                reason: req_str(input, "reason")?,
            }),
            &["shiftId", "amount", "reason"][..],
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
    let mut command = PmsCashierCommand {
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
pub struct PmsCashierHttpResponse {
    pub data: Value,
    pub context: Value,
}

impl PmsCashierHttpResponse {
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
        let open = decode_cashier_command(json!({
            "operation": "shift.open", "propertyId": "prop-1", "expectedVersion": 3,
            "input": {"name": " Morning ", "opening": 1000}
        }))
        .unwrap();
        match open.input {
            PmsCashierInput::ShiftOpen(input) => {
                assert_eq!(input.name, "Morning");
                assert_eq!(input.opening, 1000);
            }
            other => panic!("unexpected input {other:?}"),
        }
        let close = decode_cashier_command(json!({
            "operation": "shift.close", "propertyId": "prop-1", "expectedVersion": 4,
            "id": "shift-1", "counted": 900, "handover": ""
        }))
        .unwrap();
        match close.input {
            PmsCashierInput::ShiftClose(input) => {
                assert_eq!(input.shift_id, "shift-1");
                assert_eq!(input.counted, 900);
            }
            other => panic!("unexpected input {other:?}"),
        }
        let approve = decode_cashier_command(json!({
            "operation": "credit.approve", "propertyId": "prop-1", "expectedVersion": 5,
            "input": {"id": "credit-1"}
        }))
        .unwrap();
        assert_eq!(approve.operation(), PmsCashierOperation::CreditApprove);
        let movement = decode_cashier_command(json!({
            "operation": "cash.move", "propertyId": "prop-1", "expectedVersion": 6,
            "input": {"shiftId": "shift-1", "amount": -250, "reason": " payout "}
        }))
        .unwrap();
        match movement.input {
            PmsCashierInput::CashMove(input) => {
                assert_eq!(input.shift_id, "shift-1");
                assert_eq!(input.amount, -250);
                assert_eq!(input.reason, "payout");
            }
            other => panic!("unexpected input {other:?}"),
        }
    }

    #[test]
    fn rejects_unknown_op_field_and_bad_envelope() {
        for body in [
            json!({"operation": "payment.receive", "propertyId": "p", "expectedVersion": 1, "input": {"shiftId": "s", "amount": 1, "reason": "r"}}),
            json!({"operation": "cash.move", "propertyId": "p", "expectedVersion": 1, "input": {"shiftId": "s", "amount": 0, "reason": "r"}}),
            json!({"operation": "shift.open", "propertyId": "p", "expectedVersion": 1, "input": {"name": "n", "opening": 1, "extra": 1}}),
            json!({"operation": "shift.open", "propertyId": "p", "expectedVersion": 1, "input": {"name": "n"}}),
            json!({"operation": "shift.open", "propertyId": "p", "expectedVersion": 1.5, "input": {"name": "n", "opening": 1}}),
            json!({"operation": "shift.open", "propertyId": "p", "expectedVersion": 1, "name": "n", "opening": 1, "bogus": 1}),
        ] {
            let error = decode_cashier_command(body).unwrap_err();
            assert_eq!(error.code, "PMS_CASHIER_REQUEST_INVALID");
        }
    }

    #[test]
    fn response_value_wraps_data_and_context() {
        let reply = PmsCashierHttpResponse {
            data: json!({"id": "shift-1"}),
            context: json!({"companyId": "company-1"}),
        }
        .value();
        assert_eq!(reply["data"]["id"], "shift-1");
        assert_eq!(reply["context"]["companyId"], "company-1");
    }
}
