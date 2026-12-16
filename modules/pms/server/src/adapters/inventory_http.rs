//! Native PMS inventory configuration decode for the bare workspace path.
//!
//! No exact subpath router exists for this family: composition dispatches
//! `POST /pms` (and the front catch-all) through the bare
//! `PmsService::inventory` entry, so this module owns only the strict
//! body decode and the service response envelope. Account session
//! resolution, current IAM/assignment authority, the retained
//! application-level party/item scope checks, the serializable owner
//! unit and the PMS actor remain composition responsibilities; decoded
//! property/version facts are selectors the owner re-checks inside the
//! unit, never authority.
use crate::domain::inventory::{
    PmsChildBand, PmsCollectionMethod, PmsCollectionPolicy, PmsInventoryCommand, PmsInventoryInput,
    PmsInventoryOperation, PmsItemKind, PmsItemSaveInput, PmsRateCalendarInput, PmsRateMarket,
    PmsRateSaveInput, invalid as command_invalid,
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

fn req_bool(object: &Map<String, Value>, key: &str) -> Result<bool, BusinessError> {
    object.get(key).and_then(Value::as_bool).ok_or_else(invalid)
}

fn opt_bool_or(
    object: &Map<String, Value>,
    key: &str,
    default: bool,
) -> Result<bool, BusinessError> {
    match object.get(key) {
        None => Ok(default),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err(invalid()),
    }
}

fn strict_keys(object: &Map<String, Value>, allowed: &[&str]) -> Result<(), BusinessError> {
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(invalid());
    }
    Ok(())
}

const ENVELOPE: [&str; 4] = ["operation", "propertyId", "expectedVersion", "input"];

fn child_bands(object: &Map<String, Value>) -> Result<Option<Vec<PmsChildBand>>, BusinessError> {
    match object.get("childBands") {
        None => Ok(None),
        Some(Value::Array(entries)) => {
            let mut bands = Vec::with_capacity(entries.len());
            for entry in entries {
                let entry = entry.as_object().ok_or_else(invalid)?;
                strict_keys(entry, &["minAge", "maxAge", "price"])?;
                bands.push(PmsChildBand {
                    min_age: req_int(entry, "minAge")?,
                    max_age: req_int(entry, "maxAge")?,
                    price: req_int(entry, "price")?,
                });
            }
            Ok(Some(bands))
        }
        Some(_) => Err(invalid()),
    }
}

fn collection(object: &Map<String, Value>) -> Result<Option<PmsCollectionPolicy>, BusinessError> {
    match object.get("collection") {
        None => Ok(None),
        Some(Value::Object(policy)) => {
            strict_keys(
                policy,
                &[
                    "method",
                    "depositPercent",
                    "changesAllowed",
                    "cancellationsAllowed",
                    "cancellationDays",
                    "cancellationTime",
                    "cancellationFeePercent",
                ],
            )?;
            Ok(Some(PmsCollectionPolicy {
                method: PmsCollectionMethod::parse(&req_str(policy, "method")?)
                    .ok_or_else(invalid)?,
                deposit_percent: Some(opt_int_or(policy, "depositPercent", 30)?),
                changes_allowed: Some(opt_bool_or(policy, "changesAllowed", true)?),
                cancellations_allowed: match policy.get("cancellationsAllowed") {
                    None => None,
                    Some(Value::Bool(value)) => Some(*value),
                    Some(_) => return Err(invalid()),
                },
                cancellation_days: opt_int(policy, "cancellationDays")?,
                cancellation_time: opt_str(policy, "cancellationTime")?,
                cancellation_fee_percent: opt_int(policy, "cancellationFeePercent")?,
            }))
        }
        Some(_) => Err(invalid()),
    }
}

/// Decode one bare inventory configuration command body.
///
/// Wire shape (bare `POST /pms`, retained): root
/// `{operation, propertyId, expectedVersion, input}` with the operation
/// fields inside `input`. The front catch-all sends the same fields flat
/// at the root; both layouts decode here, unknown fields fail closed with
/// the family invalid code, and retained engine defaults apply
/// (`rate.save` amounts/flags/market, collection `depositPercent` 30 and
/// `changesAllowed` true, `item.save` `price` 0).
pub fn decode_inventory_command(value: Value) -> Result<PmsInventoryCommand, BusinessError> {
    let root = value.as_object().ok_or_else(invalid)?;
    let operation = PmsInventoryOperation::parse(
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
    let (decoded, allowed): (PmsInventoryInput, &[&str]) = match operation {
        PmsInventoryOperation::RateSave => (
            PmsInventoryInput::RateSave(Box::new(PmsRateSaveInput {
                id: opt_str(input, "id")?,
                name: req_str(input, "name")?,
                type_id: req_str(input, "typeId")?,
                from: req_str(input, "from")?,
                to: req_str(input, "to")?,
                price: req_int(input, "price")?,
                extra_adult: opt_int_or(input, "extraAdult", 0)?,
                child_bands: child_bands(input)?,
                collection: collection(input)?,
                included_guests: opt_int_or(input, "includedGuests", 2)?,
                min_nights: opt_int_or(input, "minNights", 1)?,
                max_nights: opt_int_or(input, "maxNights", 365)?,
                stop_sell: opt_bool_or(input, "stopSell", false)?,
                closed_arrival: opt_bool_or(input, "closedArrival", false)?,
                closed_departure: opt_bool_or(input, "closedDeparture", false)?,
                market: match input.get("market") {
                    None => PmsRateMarket::Public,
                    Some(value) => value
                        .as_str()
                        .and_then(PmsRateMarket::parse)
                        .ok_or_else(invalid)?,
                },
                party_id: str_or(input, "partyId", "")?,
                package: str_or(input, "package", "")?,
                active: opt_bool_or(input, "active", true)?,
            })),
            &[
                "id",
                "name",
                "typeId",
                "from",
                "to",
                "price",
                "extraAdult",
                "childBands",
                "collection",
                "includedGuests",
                "minNights",
                "maxNights",
                "stopSell",
                "closedArrival",
                "closedDeparture",
                "market",
                "partyId",
                "package",
                "active",
            ][..],
        ),
        PmsInventoryOperation::RateCalendar => (
            PmsInventoryInput::RateCalendar(PmsRateCalendarInput {
                id: req_str(input, "id")?,
                from: req_str(input, "from")?,
                to: req_str(input, "to")?,
                price: req_int(input, "price")?,
                stop_sell: req_bool(input, "stopSell")?,
                closed_arrival: req_bool(input, "closedArrival")?,
                closed_departure: req_bool(input, "closedDeparture")?,
            }),
            &[
                "id",
                "from",
                "to",
                "price",
                "stopSell",
                "closedArrival",
                "closedDeparture",
            ][..],
        ),
        PmsInventoryOperation::ItemSave => (
            PmsInventoryInput::ItemSave(PmsItemSaveInput {
                id: opt_str(input, "id")?,
                name: req_str(input, "name")?,
                kind: PmsItemKind::parse(&req_str(input, "kind")?).ok_or_else(invalid)?,
                product_id: req_str(input, "productId")?,
                warehouse_id: req_str(input, "warehouseId")?,
                price: opt_int_or(input, "price", 0)?,
            }),
            &["id", "name", "kind", "productId", "warehouseId", "price"][..],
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
    let mut command = PmsInventoryCommand {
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
pub struct PmsInventoryHttpResponse {
    pub data: Value,
    pub context: Value,
}

impl PmsInventoryHttpResponse {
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
        let rate = decode_inventory_command(json!({
            "operation": "rate.save", "propertyId": "prop-1", "expectedVersion": 3,
            "input": {"name": " Rack ", "typeId": "type-1", "from": "2026-01-01", "to": "2026-12-31", "price": 150000,
                      "childBands": [{"minAge": 0, "maxAge": 11, "price": 50000}],
                      "collection": {"method": "deposit"}}
        }))
        .unwrap();
        match rate.input {
            PmsInventoryInput::RateSave(input) => {
                let input = *input;
                assert_eq!(input.name, "Rack");
                assert_eq!(input.extra_adult, 0);
                assert_eq!(input.included_guests, 2);
                assert_eq!(input.min_nights, 1);
                assert_eq!(input.max_nights, 365);
                assert!(!input.stop_sell && input.active);
                assert_eq!(input.market, PmsRateMarket::Public);
                assert_eq!(input.party_id, "");
                let bands = input.child_bands.unwrap();
                assert_eq!(bands[0].price, 50000);
                let policy = input.collection.unwrap();
                assert_eq!(policy.method, PmsCollectionMethod::Deposit);
                assert_eq!(policy.deposit_percent, Some(30));
                assert_eq!(policy.changes_allowed, Some(true));
            }
            other => panic!("unexpected input {other:?}"),
        }
        let flat = decode_inventory_command(json!({
            "operation": "rate.calendar", "propertyId": "prop-1", "expectedVersion": 4,
            "id": "rate-1", "from": "2026-06-01", "to": "2026-06-07", "price": 180000,
            "stopSell": true, "closedArrival": false, "closedDeparture": true
        }))
        .unwrap();
        assert_eq!(flat.operation(), PmsInventoryOperation::RateCalendar);
        let item = decode_inventory_command(json!({
            "operation": "item.save", "propertyId": "prop-1", "expectedVersion": 5,
            "input": {"name": " Cola ", "kind": "minibar", "productId": "prod-1", "warehouseId": "wh-1"}
        }))
        .unwrap();
        match item.input {
            PmsInventoryInput::ItemSave(input) => {
                assert_eq!(input.name, "Cola");
                assert_eq!(input.kind, PmsItemKind::Minibar);
                assert_eq!(input.price, 0);
            }
            other => panic!("unexpected input {other:?}"),
        }
        let flat_item = decode_inventory_command(json!({
            "operation": "item.save", "propertyId": "prop-1", "expectedVersion": 6,
            "id": "item-1", "name": "Towel", "kind": "linen", "productId": "prod-2", "warehouseId": "wh-1", "price": 2500
        }))
        .unwrap();
        assert_eq!(flat_item.operation(), PmsInventoryOperation::ItemSave);
    }

    #[test]
    fn rejects_unknown_op_field_and_bad_envelope() {
        for body in [
            json!({"operation": "rate.delete", "propertyId": "p", "expectedVersion": 1, "input": {"id": "r"}}),
            json!({"operation": "rate.save", "propertyId": "p", "expectedVersion": 1, "input": {"name": "n", "typeId": "t", "from": "2026-01-01", "to": "2026-01-02", "price": 100, "extra": 1}}),
            json!({"operation": "rate.save", "propertyId": "p", "expectedVersion": 1, "input": {"name": "n", "typeId": "t", "from": "2026-01-01", "to": "2026-01-02", "price": 100, "collection": {"method": "deposit", "bogus": 1}}}),
            json!({"operation": "rate.calendar", "propertyId": "p", "expectedVersion": 1, "input": {"id": "r", "from": "2026-01-01", "to": "2026-01-02", "price": 100}}),
            json!({"operation": "item.save", "propertyId": "p", "expectedVersion": 1, "id": "i", "name": "n", "kind": "supply", "productId": "pr", "warehouseId": "w", "bogus": 1}),
            json!({"operation": "item.save", "propertyId": "p", "expectedVersion": 1, "input": {"name": "n", "kind": "food", "productId": "pr", "warehouseId": "w"}}),
        ] {
            let error = decode_inventory_command(body).unwrap_err();
            assert_eq!(error.code, "PMS_INVENTORY_REQUEST_INVALID");
        }
    }

    #[test]
    fn response_value_wraps_data_and_context() {
        let reply = PmsInventoryHttpResponse {
            data: json!({"id": "rate-1"}),
            context: json!({"companyId": "company-1"}),
        }
        .value();
        assert_eq!(reply["data"]["id"], "rate-1");
        assert_eq!(reply["context"]["companyId"], "company-1");
    }
}
