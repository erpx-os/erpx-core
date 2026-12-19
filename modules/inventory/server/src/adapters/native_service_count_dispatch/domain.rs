//! Pure contract for the service-writer dispatch behind the
//! stock-counts catch-all.
//!
//! Owns the retained TS route predicates (`route.ts` GET/POST
//! service branches), the writer-owner classification result, its
//! retained workspace 404, and the generic `countSchema` /
//! `countActionSchema` body shapes the field-service backend
//! consumes for updates and generic actions. Unlike the
//! initial-physical schemas these generic schemas are plain zod
//! objects: unknown keys are stripped, not rejected. No SQL, I/O
//! or authority here; the probe runs in `postgres`, and composition
//! branches inside the already-wired generic count read/command
//! handlers (the `{id}` paths have exactly one Rust registration
//! each, so no second router may claim them).

use crate::domain::counts::{CountAllocationInput, CountLineInput, CountSaveInput, count_action};
use crate::domain::service_initial_physical_count::{CountAction, js_trim, valid_date};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

/// Which writer owns a stock count id (`serviceCountWriterOwner`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WriterOwner {
    Service,
    Other,
}

/// Retained TS writer-probe failure: marked id without a scoped
/// native row or source proof (404).
pub fn workspace_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "COUNT_NOT_FOUND",
        "Stock count not found in this workspace.",
    )
}

/// Retained schema failure for the generic update/action bodies (422).
pub fn input_invalid() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid input.")
}

/// One service-owned read route (`GET {id}` generic-detail branch).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ServiceCountRead {
    GenericDetail { id: String },
}

/// One service-owned command route (`POST {id}` update and
/// `POST {id}/{action}` generic-action branches).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ServiceCountCommand {
    Update { id: String },
    GenericAction { id: String, action: CountAction },
}

/// Mirror the TS GET predicate: a single segment other than the
/// `initial-physical` namespace selects the service/generic detail
/// dispatch. Composition's static `page` route wins over `{id}` in
/// axum, so `page` never reaches this predicate at runtime.
pub fn service_detail_route(segments: &[&str]) -> Option<ServiceCountRead> {
    match segments {
        [id] if *id != "initial-physical" => Some(ServiceCountRead::GenericDetail {
            id: (*id).to_owned(),
        }),
        _ => None,
    }
}

/// Mirror the TS POST predicate: outside the `initial-physical`
/// namespace, one segment is an update and two segments are a
/// generic action only when the second is a retained action.
/// Anything else falls through to the generic branches (and their
/// retained 404s) in composition.
pub fn service_command_route(segments: &[&str]) -> Option<ServiceCountCommand> {
    match segments {
        [id] if *id != "initial-physical" => Some(ServiceCountCommand::Update {
            id: (*id).to_owned(),
        }),
        [id, segment] if *id != "initial-physical" => {
            count_action(segment).map(|action| ServiceCountCommand::GenericAction {
                id: (*id).to_owned(),
                action,
            })
        }
        _ => None,
    }
}

fn int_value(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_u64().and_then(|n| i64::try_from(n).ok()))
        .filter(|_n| value.as_f64().is_some_and(|f| f.fract() == 0.0))
}

/// `^\d{1,12}(\.\d{1,scale})?$` (retained zod quantity/cost regex).
fn decimal_text(value: &Value, scale: usize) -> bool {
    let Some(text) = value.as_str() else {
        return false;
    };
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (text, None),
    };
    !whole.is_empty()
        && whole.chars().count() <= 12
        && whole.bytes().all(|b| b.is_ascii_digit())
        && fraction.is_none_or(|f| {
            !f.is_empty() && f.chars().count() <= scale && f.bytes().all(|b| b.is_ascii_digit())
        })
}

fn trimmed_len(value: &Value, min: usize, max: usize) -> Option<String> {
    let text = js_trim(value.as_str()?);
    let count = text.chars().count();
    (min..=max).contains(&count).then_some(text.to_owned())
}

fn non_empty(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// Optional text field: absent is `None`; a present value must be a
/// string inside the retained trimmed bounds (zod `.optional()`
/// does not admit `null`).
fn optional_trimmed(
    object: &serde_json::Map<String, Value>,
    key: &str,
    min: usize,
    max: usize,
) -> Result<Option<String>, BusinessError> {
    match object.get(key) {
        None => Ok(None),
        Some(raw) => trimmed_len(raw, min, max)
            .map(Some)
            .ok_or_else(input_invalid),
    }
}

fn optional_decimal(
    object: &serde_json::Map<String, Value>,
    key: &str,
    scale: usize,
) -> Result<Option<String>, BusinessError> {
    match object.get(key) {
        None => Ok(None),
        Some(raw) if decimal_text(raw, scale) => Ok(Some(raw.as_str().expect("text").to_owned())),
        Some(_) => Err(input_invalid()),
    }
}

fn parse_allocation(value: &Value) -> Result<CountAllocationInput, BusinessError> {
    let object = value.as_object().ok_or_else(input_invalid)?;
    let date = |key: &str| -> Result<Option<String>, BusinessError> {
        // zod: `z.union([z.iso.date(), z.literal('')]).default('')`.
        match object.get(key) {
            None => Ok(Some(String::new())),
            Some(Value::String(text)) if text.is_empty() || valid_date(text) => {
                Ok(Some(text.clone()))
            }
            Some(_) => Err(input_invalid()),
        }
    };
    if !object
        .get("countedQuantity")
        .is_some_and(|v| decimal_text(v, 3))
    {
        return Err(input_invalid());
    }
    // zod `lotId` is `z.string().min(1).optional()` (no trim).
    let lot_id = match object.get("lotId") {
        None => None,
        Some(raw) => Some(non_empty(raw).ok_or_else(input_invalid)?),
    };
    Ok(CountAllocationInput {
        lot_id,
        lot_code: optional_trimmed(object, "lotCode", 1, 100)?,
        serial_number: optional_trimmed(object, "serialNumber", 1, 160)?,
        manufactured_date: date("manufacturedDate")?,
        expiry_date: date("expiryDate")?,
        counted_quantity: object["countedQuantity"].as_str().expect("text").to_owned(),
        unit_cost: optional_decimal(object, "unitCost", 2)?,
    })
}

fn parse_line(value: &Value) -> Result<CountLineInput, BusinessError> {
    let object = value.as_object().ok_or_else(input_invalid)?;
    let product_id = object
        .get("productId")
        .and_then(non_empty)
        .ok_or_else(input_invalid)?;
    if !object
        .get("countedQuantity")
        .is_some_and(|v| decimal_text(v, 3))
    {
        return Err(input_invalid());
    }
    let allocations = match object.get("allocations") {
        None => Vec::new(),
        Some(Value::Array(items)) if items.len() <= 500 => items
            .iter()
            .map(parse_allocation)
            .collect::<Result<Vec<_>, _>>()?,
        _ => return Err(input_invalid()),
    };
    Ok(CountLineInput {
        product_id,
        counted_quantity: object["countedQuantity"].as_str().expect("text").to_owned(),
        unit_cost: optional_decimal(object, "unitCost", 2)?,
        allocations,
    })
}

/// Validate the generic update body (`countSchema`): `warehouseId`
/// non-empty, ISO `countDate`, trimmed `reason` of 5..2000,
/// optional positive `expectedVersion`, 1..50 lines (allocations
/// bounded at 500). Unknown keys are stripped like zod, matching
/// the field-service backend projection.
pub fn parse_service_update_input(value: &Value) -> Result<CountSaveInput, BusinessError> {
    let object = value.as_object().ok_or_else(input_invalid)?;
    let warehouse_id = object
        .get("warehouseId")
        .and_then(non_empty)
        .ok_or_else(input_invalid)?;
    let count_date = object
        .get("countDate")
        .and_then(Value::as_str)
        .filter(|text| valid_date(text))
        .ok_or_else(input_invalid)?
        .to_owned();
    let reason = object
        .get("reason")
        .and_then(|raw| trimmed_len(raw, 5, 2000))
        .ok_or_else(input_invalid)?;
    let expected_version = match object.get("expectedVersion") {
        None => None,
        Some(raw) => Some(
            int_value(raw)
                .filter(|version| *version > 0)
                .ok_or_else(input_invalid)?,
        ),
    };
    let lines = object
        .get("lines")
        .and_then(Value::as_array)
        .filter(|lines| (1..=50).contains(&lines.len()))
        .ok_or_else(input_invalid)?;
    Ok(CountSaveInput {
        warehouse_id,
        count_date,
        reason,
        expected_version,
        lines: lines
            .iter()
            .map(parse_line)
            .collect::<Result<Vec<_>, _>>()?,
    })
}

/// Validated generic-action body (`countActionSchema`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenericActionInput {
    pub expected_version: i64,
    pub attachment_set_ids: Vec<String>,
    pub reason: Option<String>,
}

/// Validate the generic-action body: positive `expectedVersion`,
/// `attachmentSetIds` up to 10 non-empty strings (default empty),
/// optional trimmed `reason` of 3..2000. Unknown keys are stripped
/// like zod, matching the field-service backend projection.
pub fn parse_generic_action_input(value: &Value) -> Result<GenericActionInput, BusinessError> {
    let object = value.as_object().ok_or_else(input_invalid)?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(int_value)
        .filter(|version| *version > 0)
        .ok_or_else(input_invalid)?;
    let attachment_set_ids = match object.get("attachmentSetIds") {
        None => Vec::new(),
        Some(Value::Array(items)) if items.len() <= 10 => items
            .iter()
            .map(|item| {
                item.as_str()
                    .filter(|text| !text.is_empty())
                    .map(str::to_owned)
                    .ok_or_else(input_invalid)
            })
            .collect::<Result<Vec<_>, _>>()?,
        _ => return Err(input_invalid()),
    };
    let reason = optional_trimmed(object, "reason", 3, 2000)?;
    Ok(GenericActionInput {
        expected_version,
        attachment_set_ids,
        reason,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detail_route_mirrors_ts_single_segment_predicate() {
        assert_eq!(
            service_detail_route(&["count-1"]),
            Some(ServiceCountRead::GenericDetail {
                id: "count-1".into()
            })
        );
        assert_eq!(service_detail_route(&[]), None);
        assert_eq!(service_detail_route(&["count-1", "flow"]), None);
        assert_eq!(service_detail_route(&["initial-physical"]), None);
    }

    #[test]
    fn command_route_mirrors_ts_update_and_action_predicates() {
        assert_eq!(
            service_command_route(&["count-1"]),
            Some(ServiceCountCommand::Update {
                id: "count-1".into()
            })
        );
        assert_eq!(
            service_command_route(&["count-1", "post"]),
            Some(ServiceCountCommand::GenericAction {
                id: "count-1".into(),
                action: CountAction::Post,
            })
        );
        assert_eq!(service_command_route(&["count-1", "bogus"]), None);
        assert_eq!(service_command_route(&["initial-physical"]), None);
        assert_eq!(
            service_command_route(&["initial-physical", "count-1"]),
            None
        );
        assert_eq!(service_command_route(&["a", "submit", "extra"]), None);
        assert_eq!(service_command_route(&[]), None);
    }

    fn update_value() -> Value {
        json!({
            "warehouseId": "warehouse-1",
            "countDate": "2026-09-06",
            "reason": "  Opening physical count  ",
            "expectedVersion": 2,
            "lines": [{
                "productId": "product-1",
                "countedQuantity": "12.500",
                "unitCost": "10.00",
                "allocations": [{"countedQuantity": "12.500", "lotCode": "L1"}],
                "unknownLineKey": true,
            }],
            "unknownTopKey": true,
        })
    }

    #[test]
    fn update_input_strips_unknown_keys_and_trims_reason() {
        let parsed = parse_service_update_input(&update_value()).expect("valid update");
        assert_eq!(parsed.warehouse_id, "warehouse-1");
        assert_eq!(parsed.reason, "Opening physical count");
        assert_eq!(parsed.expected_version, Some(2));
        assert_eq!(parsed.lines.len(), 1);
        assert_eq!(parsed.lines[0].allocations.len(), 1);
        assert_eq!(
            parsed.lines[0].allocations[0].lot_code.as_deref(),
            Some("L1")
        );
        // zod defaults allocation dates to ''.
        assert_eq!(
            parsed.lines[0].allocations[0].manufactured_date.as_deref(),
            Some("")
        );
    }

    #[test]
    fn update_input_rejects_retained_schema_violations() {
        let mut bad_date = update_value();
        bad_date["countDate"] = json!("2026-02-30");
        let mut short_reason = update_value();
        short_reason["reason"] = json!("no");
        let mut zero_version = update_value();
        zero_version["expectedVersion"] = json!(0);
        let mut no_lines = update_value();
        no_lines["lines"] = json!([]);
        let mut bad_quantity = update_value();
        bad_quantity["lines"][0]["countedQuantity"] = json!("1.2345");
        let mut null_cost = update_value();
        null_cost["lines"][0]["unitCost"] = Value::Null;
        for body in [
            bad_date,
            short_reason,
            zero_version,
            no_lines,
            bad_quantity,
            null_cost,
        ] {
            let error = parse_service_update_input(&body).expect_err("schema rejects");
            assert_eq!(error.code, "VALIDATION_FAILED", "{body}");
        }
    }

    #[test]
    fn generic_action_defaults_attachments_and_strips_unknown_keys() {
        let parsed = parse_generic_action_input(&json!({
            "expectedVersion": 4,
            "reason": "  ready to post  ",
            "unknownKey": 1,
        }))
        .expect("valid action");
        assert_eq!(parsed.expected_version, 4);
        assert!(parsed.attachment_set_ids.is_empty());
        assert_eq!(parsed.reason.as_deref(), Some("ready to post"));

        for body in [
            json!({"expectedVersion": 0}),
            json!({"expectedVersion": 1, "reason": "ab"}),
            json!({"expectedVersion": 1, "attachmentSetIds": [""]}),
            json!({"expectedVersion": 1, "reason": null}),
        ] {
            let error = parse_generic_action_input(&body).expect_err("schema rejects");
            assert_eq!(error.code, "VALIDATION_FAILED", "{body}");
        }
    }

    #[test]
    fn retained_workspace_404_is_exact() {
        let error = workspace_not_found();
        assert_eq!(error.code, "COUNT_NOT_FOUND");
        assert_eq!(error.message, "Stock count not found in this workspace.");
        assert_eq!(error.kind, FailureKind::NotFound);
    }
}
