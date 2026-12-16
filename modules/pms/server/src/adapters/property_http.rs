//! Native PMS property configuration decode for the bare workspace path.
//!
//! No exact subpath router exists for this family: composition dispatches
//! `POST /pms` (and the front catch-all) through the bare
//! `PmsService::property` entry, so this module owns only the strict body
//! decode and the service response envelope. Account session resolution,
//! current IAM/assignment authority, Finance chart/account validation,
//! the accounting bootstrap account creation, party/product references,
//! the booking publish gates, the serializable owner unit and the PMS
//! actor remain composition responsibilities; decoded property/version
//! facts are selectors the owner re-checks inside the unit, never
//! authority.
use crate::domain::property::{
    ACCOUNT_KEYS, PmsAccountIds, PmsAccountingBootstrapInput, PmsAccountingSaveInput,
    PmsBookingFeesPrepareInput, PmsBookingImageInput, PmsBookingRetryInput,
    PmsBookingSettingsInput, PmsOnlineAccountingPrepareInput, PmsPropertyCommand,
    PmsPropertyCreateInput, PmsPropertyInput, PmsPropertyOperation, PmsPropertySaveInput,
    PmsRoomContentInput, invalid as command_invalid,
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

fn req_bool(object: &Map<String, Value>, key: &str) -> Result<bool, BusinessError> {
    object.get(key).and_then(Value::as_bool).ok_or_else(invalid)
}

fn opt_f64(object: &Map<String, Value>, key: &str) -> Result<Option<f64>, BusinessError> {
    match object.get(key) {
        None => Ok(None),
        Some(Value::Number(value)) => value.as_f64().map(Some).ok_or_else(invalid),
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

fn account_ids(object: &Map<String, Value>) -> Result<PmsAccountIds, BusinessError> {
    let accounts = object
        .get("accounts")
        .and_then(Value::as_object)
        .ok_or_else(invalid)?;
    strict_keys(accounts, &ACCOUNT_KEYS)?;
    let read = |key: &str| req_str(accounts, key);
    Ok(PmsAccountIds {
        cash: read("cash")?,
        bank: read("bank")?,
        edc: read("edc")?,
        receivable: read("receivable")?,
        advance: read("advance")?,
        deposit: read("deposit")?,
        revenue: read("revenue")?,
        service: read("service")?,
        tax: read("tax")?,
        prepaid_tax: read("prepaidTax")?,
        inventory: read("inventory")?,
        consumption: read("consumption")?,
        commission: read("commission")?,
        cash_difference: read("cashDifference")?,
    })
}

fn bootstrap_accounts(object: &Map<String, Value>) -> Result<Vec<(String, String)>, BusinessError> {
    match object.get("accounts") {
        None => Ok(Vec::new()),
        Some(Value::Object(accounts)) => {
            let mut pairs = Vec::with_capacity(accounts.len());
            for (key, value) in accounts {
                pairs.push((
                    key.clone(),
                    value.as_str().map(str::to_owned).ok_or_else(invalid)?,
                ));
            }
            Ok(pairs)
        }
        Some(_) => Err(invalid()),
    }
}

fn image(entry: &Value) -> Result<PmsBookingImageInput, BusinessError> {
    let entry = entry.as_object().ok_or_else(invalid)?;
    strict_keys(entry, &["publicationId", "alt"])?;
    Ok(PmsBookingImageInput {
        publication_id: req_str(entry, "publicationId")?,
        alt: req_str(entry, "alt")?,
    })
}

fn images(
    object: &Map<String, Value>,
    key: &str,
) -> Result<Option<Vec<PmsBookingImageInput>>, BusinessError> {
    match object.get(key) {
        None => Ok(None),
        Some(Value::Array(entries)) => entries
            .iter()
            .map(image)
            .collect::<Result<_, _>>()
            .map(Some),
        Some(_) => Err(invalid()),
    }
}

fn room_content(object: &Map<String, Value>) -> Result<Vec<PmsRoomContentInput>, BusinessError> {
    let entries = object
        .get("roomContent")
        .and_then(Value::as_array)
        .ok_or_else(invalid)?;
    let mut rooms = Vec::with_capacity(entries.len());
    for entry in entries {
        let entry = entry.as_object().ok_or_else(invalid)?;
        strict_keys(
            entry,
            &[
                "typeId",
                "description",
                "images",
                "beds",
                "sizeSqm",
                "amenities",
            ],
        )?;
        rooms.push(PmsRoomContentInput {
            type_id: req_str(entry, "typeId")?,
            description: req_str(entry, "description")?,
            images: images(entry, "images")?,
            beds: opt_str(entry, "beds")?,
            size_sqm: opt_f64(entry, "sizeSqm")?,
            amenities: opt_str(entry, "amenities")?,
        });
    }
    Ok(rooms)
}

fn rate_ids(object: &Map<String, Value>) -> Result<Vec<String>, BusinessError> {
    let entries = object
        .get("rateIds")
        .and_then(Value::as_array)
        .ok_or_else(invalid)?;
    entries
        .iter()
        .map(|entry| entry.as_str().map(str::to_owned).ok_or_else(invalid))
        .collect()
}

fn booking_save(object: &Map<String, Value>) -> Result<PmsBookingSettingsInput, BusinessError> {
    Ok(PmsBookingSettingsInput {
        published: req_bool(object, "published")?,
        description: req_str(object, "description")?,
        address: req_str(object, "address")?,
        contact_email: req_str(object, "contactEmail")?,
        contact_phone: req_str(object, "contactPhone")?,
        cancellation_days: req_int(object, "cancellationDays")?,
        cancellation_time: req_str(object, "cancellationTime")?,
        images: images(object, "images")?,
        room_content: room_content(object)?,
        rate_ids: rate_ids(object)?,
    })
}

/// Decode one bare property configuration command body.
///
/// Wire shape (bare `POST /pms`, retained): root
/// `{operation, propertyId, expectedVersion, input}` with the operation
/// fields inside `input`. The front catch-all sends the same fields flat
/// at the root; both layouts decode here and unknown fields fail closed
/// with the family invalid code. `property.create` is the retained
/// exception: its id derives from the command key, so the envelope
/// property/version (optional on the retained wire, type-checked when
/// present) decodes to the empty selector the domain requires. The
/// no-field operations (`property.enable`, `accounting.approve`,
/// `booking_fees.approve`, `online_accounting.approve`) take an empty
/// `input` in the nested layout and no extra root fields when flat.
pub fn decode_property_command(value: Value) -> Result<PmsPropertyCommand, BusinessError> {
    let root = value.as_object().ok_or_else(invalid)?;
    let operation = PmsPropertyOperation::parse(
        root.get("operation")
            .and_then(Value::as_str)
            .ok_or_else(invalid)?,
    )
    .ok_or_else(invalid)?;
    let (property_id, expected_version) = if operation.is_create() {
        if let Some(value) = root.get("propertyId") {
            value.as_str().ok_or_else(invalid)?;
        }
        if let Some(value) = root.get("expectedVersion") {
            value.as_i64().ok_or_else(invalid)?;
        }
        (String::new(), 0)
    } else {
        (
            req_str(root, "propertyId")?,
            req_int(root, "expectedVersion")?,
        )
    };
    let (input, flat) = match root.get("input") {
        Some(value) => (value.as_object().ok_or_else(invalid)?, false),
        None => (root, true),
    };
    let (decoded, allowed): (PmsPropertyInput, &[&str]) = match operation {
        PmsPropertyOperation::PropertyCreate => (
            PmsPropertyInput::Create(PmsPropertyCreateInput {
                name: req_str(input, "name")?,
                branch_id: req_str(input, "branchId")?,
                business_date: req_str(input, "businessDate")?,
            }),
            &["name", "branchId", "businessDate"][..],
        ),
        PmsPropertyOperation::PropertySave => (
            PmsPropertyInput::PropertySave(PmsPropertySaveInput {
                name: req_str(input, "name")?,
                country: req_str(input, "country")?,
                timezone: req_str(input, "timezone")?,
                check_in: req_str(input, "checkIn")?,
                check_out: req_str(input, "checkOut")?,
                cancellation_policy: req_str(input, "cancellationPolicy")?,
            }),
            &[
                "name",
                "country",
                "timezone",
                "checkIn",
                "checkOut",
                "cancellationPolicy",
            ][..],
        ),
        PmsPropertyOperation::PropertyEnable => (PmsPropertyInput::PropertyEnable, &[][..]),
        PmsPropertyOperation::AccountingSave => (
            PmsPropertyInput::AccountingSave(PmsAccountingSaveInput {
                chart_id: req_str(input, "chartId")?,
                accounts: account_ids(input)?,
                tax_bps: req_int(input, "taxBps")?,
                service_bps: req_int(input, "serviceBps")?,
                tax_inclusive: req_bool(input, "taxInclusive")?,
                advance_tax: req_bool(input, "advanceTax")?,
            }),
            &[
                "chartId",
                "accounts",
                "taxBps",
                "serviceBps",
                "taxInclusive",
                "advanceTax",
            ][..],
        ),
        PmsPropertyOperation::AccountingApprove => (PmsPropertyInput::AccountingApprove, &[][..]),
        PmsPropertyOperation::AccountingBootstrap => (
            PmsPropertyInput::AccountingBootstrap(PmsAccountingBootstrapInput {
                chart_id: req_str(input, "chartId")?,
                accounts: bootstrap_accounts(input)?,
                tax_bps: req_int(input, "taxBps")?,
                service_bps: req_int(input, "serviceBps")?,
                tax_inclusive: req_bool(input, "taxInclusive")?,
                advance_tax: req_bool(input, "advanceTax")?,
                finance_reviewed: req_bool(input, "financeReviewed")?,
            }),
            &[
                "chartId",
                "accounts",
                "taxBps",
                "serviceBps",
                "taxInclusive",
                "advanceTax",
                "financeReviewed",
            ][..],
        ),
        PmsPropertyOperation::BookingSave => (
            PmsPropertyInput::BookingSave(booking_save(input)?),
            &[
                "published",
                "description",
                "address",
                "contactEmail",
                "contactPhone",
                "cancellationDays",
                "cancellationTime",
                "images",
                "roomContent",
                "rateIds",
            ][..],
        ),
        PmsPropertyOperation::BookingRetryEmail => (
            PmsPropertyInput::BookingRetryEmail(PmsBookingRetryInput {
                id: req_str(input, "id")?,
            }),
            &["id"][..],
        ),
        PmsPropertyOperation::BookingFeesPrepare => (
            PmsPropertyInput::BookingFeesPrepare(PmsBookingFeesPrepareInput {
                account: req_str(input, "account")?,
            }),
            &["account"][..],
        ),
        PmsPropertyOperation::BookingFeesApprove => (PmsPropertyInput::BookingFeesApprove, &[][..]),
        PmsPropertyOperation::OnlineAccountingPrepare => (
            PmsPropertyInput::OnlineAccountingPrepare(PmsOnlineAccountingPrepareInput {
                refund_payable: req_str(input, "refundPayable")?,
                unallocated: req_str(input, "unallocated")?,
            }),
            &["refundPayable", "unallocated"][..],
        ),
        PmsPropertyOperation::OnlineAccountingApprove => {
            (PmsPropertyInput::OnlineAccountingApprove, &[][..])
        }
    };
    if flat {
        let mut root_allowed = ENVELOPE.to_vec();
        root_allowed.extend(allowed.iter().copied());
        strict_keys(root, &root_allowed)?;
    } else {
        strict_keys(root, &ENVELOPE)?;
        strict_keys(input, allowed)?;
    }
    let mut command = PmsPropertyCommand {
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
pub struct PmsPropertyHttpResponse {
    pub data: Value,
    pub context: Value,
}

impl PmsPropertyHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn accounts() -> Value {
        json!({"cash": "a1", "bank": "a2", "edc": "a3", "receivable": "a4", "advance": "a5",
               "deposit": "a6", "revenue": "a7", "service": "a8", "tax": "a9", "prepaidTax": "a10",
               "inventory": "a11", "consumption": "a12", "commission": "a13", "cashDifference": "a14"})
    }

    fn booking() -> Value {
        json!({"published": false, "description": " Seaside stay ", "address": "1 Beach Rd",
               "contactEmail": "stay@example.com", "contactPhone": " 0812345678 ",
               "cancellationDays": 7, "cancellationTime": "12:00",
               "roomContent": [{"typeId": "type-1", "description": " Sea view ", "sizeSqm": 42.5}],
               "rateIds": ["rate-1"]})
    }

    #[test]
    fn decodes_bare_nested_and_flat_layouts() {
        let create = decode_property_command(json!({
            "operation": "property.create", "propertyId": "ignored", "expectedVersion": 9,
            "input": {"name": " Seaside ", "branchId": "north", "businessDate": "2026-11-04"}
        }))
        .unwrap();
        assert_eq!(create.property_id, "");
        assert_eq!(create.expected_version, 0);
        match create.input {
            PmsPropertyInput::Create(input) => assert_eq!(input.name, "Seaside"),
            other => panic!("unexpected input {other:?}"),
        }
        let flat_create = decode_property_command(json!({
            "operation": "property.create",
            "name": "Seaside", "branchId": "north", "businessDate": "2026-11-04"
        }))
        .unwrap();
        assert_eq!(
            flat_create.operation(),
            PmsPropertyOperation::PropertyCreate
        );
        let save = decode_property_command(json!({
            "operation": "property.save", "propertyId": "prop-1", "expectedVersion": 3,
            "input": {"name": " New Name ", "country": "TH", "timezone": " Asia/Bangkok ",
                      "checkIn": "14:00", "checkOut": "12:00", "cancellationPolicy": " free "}
        }))
        .unwrap();
        match save.input {
            PmsPropertyInput::PropertySave(input) => {
                assert_eq!(input.name, "New Name");
                assert_eq!(input.timezone, "Asia/Bangkok");
                assert_eq!(input.cancellation_policy, "free");
            }
            other => panic!("unexpected input {other:?}"),
        }
        for (operation, body) in [
            (
                "property.enable",
                json!({"operation": "property.enable", "propertyId": "prop-1", "expectedVersion": 3, "input": {}}),
            ),
            (
                "accounting.approve",
                json!({"operation": "accounting.approve", "propertyId": "prop-1", "expectedVersion": 3}),
            ),
            (
                "booking_fees.approve",
                json!({"operation": "booking_fees.approve", "propertyId": "prop-1", "expectedVersion": 3, "input": {}}),
            ),
            (
                "online_accounting.approve",
                json!({"operation": "online_accounting.approve", "propertyId": "prop-1", "expectedVersion": 3}),
            ),
        ] {
            let decoded = decode_property_command(body).unwrap();
            assert_eq!(decoded.operation().as_str(), operation);
        }
        let accounting = decode_property_command(json!({
            "operation": "accounting.save", "propertyId": "prop-1", "expectedVersion": 3,
            "input": {"chartId": "chart-1", "accounts": accounts(), "taxBps": 700, "serviceBps": 1000,
                      "taxInclusive": true, "advanceTax": false}
        }))
        .unwrap();
        match accounting.input {
            PmsPropertyInput::AccountingSave(input) => {
                assert_eq!(input.chart_id, "chart-1");
                assert_eq!(input.accounts.cash_difference, "a14");
                assert_eq!(input.tax_bps, 700);
            }
            other => panic!("unexpected input {other:?}"),
        }
        let bootstrap = decode_property_command(json!({
            "operation": "accounting.bootstrap", "propertyId": "prop-1", "expectedVersion": 3,
            "chartId": "chart-1", "accounts": {"cash": "a1"}, "taxBps": 0, "serviceBps": 0,
            "taxInclusive": false, "advanceTax": true, "financeReviewed": true
        }))
        .unwrap();
        match bootstrap.input {
            PmsPropertyInput::AccountingBootstrap(input) => {
                assert!(input.finance_reviewed);
                assert_eq!(input.accounts.first().unwrap().1, "a1");
            }
            other => panic!("unexpected input {other:?}"),
        }
        let mut booking_body =
            json!({"operation": "booking.save", "propertyId": "prop-1", "expectedVersion": 3});
        booking_body["input"] = booking();
        let booking_cmd = decode_property_command(booking_body).unwrap();
        match booking_cmd.input {
            PmsPropertyInput::BookingSave(input) => {
                assert_eq!(input.description, "Seaside stay");
                assert_eq!(input.room_content[0].size_sqm, Some(42.5));
                assert_eq!(input.rate_ids, ["rate-1"]);
            }
            other => panic!("unexpected input {other:?}"),
        }
        let mut flat_booking = booking();
        flat_booking["operation"] = json!("booking.save");
        flat_booking["propertyId"] = json!("prop-1");
        flat_booking["expectedVersion"] = json!(4);
        flat_booking["id"] = json!("prop-1");
        assert!(decode_property_command(flat_booking).is_err());
        let mut flat_booking2 = booking();
        flat_booking2["operation"] = json!("booking.save");
        flat_booking2["propertyId"] = json!("prop-1");
        flat_booking2["expectedVersion"] = json!(4);
        assert_eq!(
            decode_property_command(flat_booking2).unwrap().operation(),
            PmsPropertyOperation::BookingSave
        );
        let retry = decode_property_command(json!({
            "operation": "booking.retry_email", "propertyId": "prop-1", "expectedVersion": 3, "id": "email-1"
        }))
        .unwrap();
        assert_eq!(retry.operation(), PmsPropertyOperation::BookingRetryEmail);
        let fees = decode_property_command(json!({
            "operation": "booking_fees.prepare", "propertyId": "prop-1", "expectedVersion": 3,
            "input": {"account": "acc-1"}
        }))
        .unwrap();
        match fees.input {
            PmsPropertyInput::BookingFeesPrepare(input) => assert_eq!(input.account, "acc-1"),
            other => panic!("unexpected input {other:?}"),
        }
        let online = decode_property_command(json!({
            "operation": "online_accounting.prepare", "propertyId": "prop-1", "expectedVersion": 3,
            "refundPayable": "acc-2", "unallocated": "acc-3"
        }))
        .unwrap();
        assert_eq!(
            online.operation(),
            PmsPropertyOperation::OnlineAccountingPrepare
        );
    }

    #[test]
    fn rejects_unknown_op_field_and_bad_envelope() {
        let mut partial = accounts();
        partial.as_object_mut().unwrap().remove("cash");
        for body in [
            json!({"operation": "property.delete", "propertyId": "p", "expectedVersion": 1, "input": {}}),
            json!({"operation": "property.enable", "propertyId": "p", "expectedVersion": 1, "input": {"force": true}}),
            json!({"operation": "accounting.save", "propertyId": "p", "expectedVersion": 1, "input": {"chartId": "c", "accounts": partial, "taxBps": 0, "serviceBps": 0, "taxInclusive": false, "advanceTax": true}}),
            json!({"operation": "accounting.bootstrap", "propertyId": "p", "expectedVersion": 1, "input": {"chartId": "c", "taxBps": 0, "serviceBps": 0, "taxInclusive": false, "advanceTax": true, "financeReviewed": false}}),
            json!({"operation": "booking.save", "propertyId": "p", "expectedVersion": 1, "input": {"published": false}}),
            json!({"operation": "booking.retry_email", "propertyId": "p", "expectedVersion": 1, "id": "e", "bogus": 1}),
            json!({"operation": "property.create", "propertyId": 7, "input": {"name": "n", "branchId": "b", "businessDate": "2026-11-04"}}),
        ] {
            let error = decode_property_command(body).unwrap_err();
            assert_eq!(error.code, "PMS_PROPERTY_REQUEST_INVALID");
        }
    }

    #[test]
    fn response_value_wraps_data_and_context() {
        let reply = PmsPropertyHttpResponse {
            data: json!({"id": "prop-1"}),
            context: json!({"companyId": "company-1"}),
        }
        .value();
        assert_eq!(reply["data"]["id"], "prop-1");
        assert_eq!(reply["context"]["companyId"], "company-1");
    }
}
