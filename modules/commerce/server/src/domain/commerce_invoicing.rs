//! Pure domain for native Commerce fulfillment invoicing and invoice
//! settlement. Strict successor of `invoiceFromDeliverySchema` /
//! `settlementSchema` in `domain/commerce.ts`.
use super::commerce_masters::decimal_to_minor;
use super::commerce_returns::{invalid, valid_date};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;

pub const INVOICE_OPERATION: &str = "commerce.invoice.create";
pub const SETTLE_OPERATION: &str = "commerce.invoice.settle";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdditionalFulfillmentInput {
    pub id: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InvoiceFromDeliveryInput {
    pub use_sales_defaults: Option<bool>,
    pub additional_fulfillments: Vec<AdditionalFulfillmentInput>,
    pub match_id: Option<String>,
    pub match_version: Option<i64>,
    pub expected_version: i64,
    pub date: String,
    pub due_date: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettlementInput {
    pub period_id: Option<String>,
    pub bank_account_id: Option<String>,
    pub payment_slip_id: Option<String>,
    pub attachment_set_ids: Vec<String>,
    pub expected_version: i64,
    pub date: String,
    pub amount_minor: i64,
    pub reference: String,
}

fn invoice_invalid() -> BusinessError {
    invalid("COMMERCE_INVOICE_CREATE_INVALID")
}
fn settlement_invalid() -> BusinessError {
    invalid("COMMERCE_INVOICE_SETTLE_INVALID")
}

fn positive_int(raw: &Value, field: &str, err: &BusinessError) -> Result<i64, BusinessError> {
    raw.get(field)
        .and_then(Value::as_i64)
        .filter(|v| *v > 0)
        .ok_or_else(|| err.clone())
}

fn opt_id(raw: &Value, field: &str, err: &BusinessError) -> Result<Option<String>, BusinessError> {
    match raw.get(field) {
        None => Ok(None),
        Some(Value::String(s)) if !s.is_empty() && s.chars().count() <= 180 => Ok(Some(s.clone())),
        _ => Err(err.clone()),
    }
}

pub fn parse_invoice_from_delivery(raw: &Value) -> Result<InvoiceFromDeliveryInput, BusinessError> {
    let err = invoice_invalid();
    let obj = raw.as_object().ok_or_else(|| err.clone())?;
    const ALLOWED: &[&str] = &[
        "useSalesDefaults",
        "additionalFulfillments",
        "matchId",
        "matchVersion",
        "expectedVersion",
        "date",
        "dueDate",
    ];
    if obj.keys().any(|k| !ALLOWED.contains(&k.as_str())) {
        return Err(err);
    }
    let date = raw
        .get("date")
        .and_then(Value::as_str)
        .filter(|s| valid_date(s))
        .ok_or_else(|| err.clone())?
        .to_owned();
    let due_date = raw
        .get("dueDate")
        .and_then(Value::as_str)
        .filter(|s| valid_date(s))
        .ok_or_else(|| err.clone())?
        .to_owned();
    let use_sales_defaults = match raw.get("useSalesDefaults") {
        None => None,
        Some(Value::Bool(b)) => Some(*b),
        _ => return Err(err.clone()),
    };
    let mut additional = Vec::new();
    if let Some(items) = raw.get("additionalFulfillments") {
        let arr = items.as_array().ok_or_else(|| err.clone())?;
        if arr.len() > 20 {
            return Err(err.clone());
        }
        for item in arr {
            let iobj = item.as_object().ok_or_else(|| err.clone())?;
            if iobj
                .keys()
                .any(|k| !["id", "expectedVersion"].contains(&k.as_str()))
            {
                return Err(err.clone());
            }
            additional.push(AdditionalFulfillmentInput {
                id: item
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| err.clone())?
                    .to_owned(),
                expected_version: positive_int(item, "expectedVersion", &err)?,
            });
        }
    }
    let match_version = match raw.get("matchVersion") {
        None => None,
        Some(_) => Some(positive_int(raw, "matchVersion", &err)?),
    };
    Ok(InvoiceFromDeliveryInput {
        use_sales_defaults,
        additional_fulfillments: additional,
        match_id: opt_id(raw, "matchId", &err)?,
        match_version,
        expected_version: positive_int(raw, "expectedVersion", &err)?,
        date,
        due_date,
    })
}

pub fn parse_settlement(raw: &Value) -> Result<SettlementInput, BusinessError> {
    let err = settlement_invalid();
    let obj = raw.as_object().ok_or_else(|| err.clone())?;
    const ALLOWED: &[&str] = &[
        "periodId",
        "bankAccountId",
        "paymentSlipId",
        "attachmentSetIds",
        "expectedVersion",
        "date",
        "amount",
        "reference",
    ];
    if obj.keys().any(|k| !ALLOWED.contains(&k.as_str())) {
        return Err(err);
    }
    let date = raw
        .get("date")
        .and_then(Value::as_str)
        .filter(|s| valid_date(s))
        .ok_or_else(|| err.clone())?
        .to_owned();
    let reference = raw
        .get("reference")
        .and_then(Value::as_str)
        .ok_or_else(|| err.clone())?;
    let reference = reference.trim();
    if !(2..=100).contains(&reference.chars().count()) {
        return Err(err.clone());
    }
    let mut attachment_set_ids = Vec::new();
    if let Some(items) = raw.get("attachmentSetIds") {
        let arr = items.as_array().ok_or_else(|| err.clone())?;
        if arr.len() > 10 {
            return Err(err.clone());
        }
        for item in arr {
            attachment_set_ids.push(
                item.as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| err.clone())?
                    .to_owned(),
            );
        }
    }
    Ok(SettlementInput {
        period_id: opt_id(raw, "periodId", &err)?,
        bank_account_id: opt_id(raw, "bankAccountId", &err)?,
        payment_slip_id: opt_id(raw, "paymentSlipId", &err)?,
        attachment_set_ids,
        expected_version: positive_int(raw, "expectedVersion", &err)?,
        date,
        amount_minor: decimal_to_minor(
            raw.get("amount")
                .and_then(Value::as_str)
                .ok_or_else(|| err.clone())?,
            &err,
        )?,
        reference: reference.to_owned(),
    })
}

/// TS `prepareInvoiceSettlement` guard: amount in (0, outstanding].
pub fn settleable(amount_minor: i64, outstanding_minor: i64) -> bool {
    amount_minor > 0 && amount_minor <= outstanding_minor
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_invoice_and_settlement() {
        let v = parse_invoice_from_delivery(&json!({
            "expectedVersion":2,"date":"2026-12-01","dueDate":"2026-12-31",
            "additionalFulfillments":[{"id":"f2","expectedVersion":1}]
        }))
        .unwrap();
        assert_eq!(v.additional_fulfillments.len(), 1);
        let s = parse_settlement(&json!({
            "expectedVersion":1,"date":"2026-12-02","amount":"25.50","reference":"PAY-1"
        }))
        .unwrap();
        assert_eq!(s.amount_minor, 2550);
        assert!(settleable(2550, 2550));
        assert!(!settleable(2551, 2550));
        assert!(!settleable(0, 2550));
    }

    #[test]
    fn rejects_bad_shapes() {
        assert!(
            parse_invoice_from_delivery(&json!({"expectedVersion":1,"date":"2026-12-01"})).is_err()
        );
        assert!(parse_settlement(
            &json!({"expectedVersion":1,"date":"2026-12-01","amount":"0.001","reference":"PAY-1"})
        )
        .is_err());
        assert!(
            parse_settlement(
                &json!({"expectedVersion":1,"date":"2026-12-01","amount":"1.00","reference":"x"})
            )
            .is_err()
        );
    }

    #[test]
    fn settlement_strict_keys_and_calendar_dates() {
        // Unknown keys are rejected (TS settlementSchema is strict here in Rust).
        assert!(parse_settlement(&json!({"expectedVersion":1,"date":"2026-12-02","amount":"1.00","reference":"PAY-1","extra":true})).is_err());
        // Impossible calendar dates rejected via the shared valid_date.
        assert!(parse_settlement(
            &json!({"expectedVersion":1,"date":"2026-02-31","amount":"1.00","reference":"PAY-1"})
        )
        .is_err());
        // Empty optional id rejected (TS z.string().min(1)).
        assert!(parse_settlement(&json!({"expectedVersion":1,"date":"2026-12-02","amount":"1.00","reference":"PAY-1","paymentSlipId":""})).is_err());
        // More than 10 attachment sets rejected.
        let many: Vec<&str> = (0..11)
            .map(|i| match i {
                0 => "a1",
                1 => "a2",
                2 => "a3",
                3 => "a4",
                4 => "a5",
                5 => "a6",
                6 => "a7",
                7 => "a8",
                8 => "a9",
                9 => "b1",
                _ => "b2",
            })
            .collect();
        assert!(parse_settlement(&json!({"expectedVersion":1,"date":"2026-12-02","amount":"1.00","reference":"PAY-1","attachmentSetIds":many})).is_err());
        // Reference is stored trimmed (TS z.string().trim()).
        let s = parse_settlement(
            &json!({"expectedVersion":1,"date":"2026-12-02","amount":"0","reference":"  PAY-1  "}),
        )
        .unwrap();
        assert_eq!(s.reference, "PAY-1");
        assert_eq!(s.amount_minor, 0); // bounds enforced later by settleable()
    }

    #[test]
    fn settlement_reference_counts_unicode_scalars() {
        let reference = "é".repeat(100);
        let parsed = parse_settlement(
            &json!({"expectedVersion":1,"date":"2026-12-02","amount":"0","reference":reference}),
        )
        .expect("100 scalars");
        assert_eq!(parsed.reference.chars().count(), 100);
        assert!(parsed.reference.len() > 100);
        let too_long = "é".repeat(101);
        assert!(
            parse_settlement(
                &json!({"expectedVersion":1,"date":"2026-12-02","amount":"0","reference":too_long}),
            )
            .is_err()
        );
    }
}
