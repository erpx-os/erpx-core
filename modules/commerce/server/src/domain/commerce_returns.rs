//! Pure domain for native Commerce returns.
//! Strict successor of `returnRequestSchema` / `returnDecisionSchema` /
//! `returnCompleteSchema` plus TS `quantityMilli` / `scaledAmount` /
//! `returnCompletionValues` money math.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

pub const REQUEST_OPERATION: &str = "commerce.return.request";
pub const APPROVE_OPERATION: &str = "commerce.return.approve";
pub const REJECT_OPERATION: &str = "commerce.return.reject";
pub const COMPLETE_OPERATION: &str = "commerce.return.complete";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReturnAllocationInput {
    pub lot_id: String,
    pub quantity: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReturnLineInput {
    pub line_id: String,
    pub quantity: String,
    pub allocations: Vec<ReturnAllocationInput>,
    pub condition: String,
    pub condition_note: String,
    pub quality_due_date: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReturnRequestInput {
    pub expected_version: i64,
    pub attachment_set_ids: Vec<String>,
    pub date: String,
    pub reason: String,
    pub lines: Vec<ReturnLineInput>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReturnDecisionInput {
    pub expected_version: i64,
    pub reason: String,
    pub attachment_set_ids: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReturnCompleteInput {
    pub expected_version: i64,
    pub fx_gain_account_id: Option<String>,
    pub fx_loss_account_id: Option<String>,
}

pub fn invalid(code: &'static str) -> BusinessError {
    BusinessError::invalid(code, "Use a valid return request.")
}
pub fn request_invalid() -> BusinessError {
    invalid("COMMERCE_RETURN_REQUEST_INVALID")
}
pub fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn positive_int(raw: &Value, field: &str, err: &BusinessError) -> Result<i64, BusinessError> {
    raw.get(field)
        .and_then(Value::as_i64)
        .filter(|v| *v > 0)
        .ok_or_else(|| err.clone())
}

fn id_list(raw: &Value, field: &str, err: &BusinessError) -> Result<Vec<String>, BusinessError> {
    match raw.get(field) {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) if items.len() <= 10 => items
            .iter()
            .map(|i| {
                i.as_str()
                    .filter(|s| !s.is_empty() && s.chars().count() <= 180)
                    .map(str::to_owned)
                    .ok_or_else(|| err.clone())
            })
            .collect(),
        _ => Err(err.clone()),
    }
}

pub fn valid_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    if !b.iter().enumerate().all(|(i, c)| {
        if i == 4 || i == 7 {
            *c == b'-'
        } else {
            c.is_ascii_digit()
        }
    }) {
        return false;
    }
    let (Ok(y), Ok(m), Ok(d)) = (
        s[0..4].parse::<i64>(),
        s[5..7].parse::<i64>(),
        s[8..10].parse::<i64>(),
    ) else {
        return false;
    };
    if !(0..=9999).contains(&y) || !(1..=12).contains(&m) || d < 1 {
        return false;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match m {
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    d <= days
}

/// TS `quantityMilli`: `^\d+(\.\d{1,3})?$`, must be positive; returns milli.
pub fn quantity_milli(raw: &str, err: &BusinessError) -> Result<i64, BusinessError> {
    let (whole, frac) = match raw.split_once('.') {
        Some((w, f)) => (w, f),
        None => (raw, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || frac.chars().count() > 3
        || !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(err.clone());
    }
    let whole: i64 = whole.parse().map_err(|_| err.clone())?;
    let frac: i64 = if frac.is_empty() {
        0
    } else {
        format!("{frac:0<3}").parse().map_err(|_| err.clone())?
    };
    let v = whole
        .checked_mul(1000)
        .and_then(|w| w.checked_add(frac))
        .ok_or_else(|| err.clone())?;
    if v <= 0 {
        return Err(err.clone());
    }
    Ok(v)
}

/// TS `scaledAmount`: `(amount*num + floor(den/2)) / den`, integer half-up.
pub fn scaled_amount(amount: i64, numerator: i64, denominator: i64) -> Option<i64> {
    if denominator <= 0 {
        return None;
    }
    let n = (amount as i128) * (numerator as i128) + ((denominator / 2) as i128);
    let v = n / (denominator as i128);
    i64::try_from(v).ok()
}

/// TS `returnCompletionValues` (commerce-return-accounting).
pub fn return_completion_values(
    total_minor: i64,
    base_credit_minor: i64,
    outstanding_minor: i64,
    base_outstanding_minor: i64,
) -> (i64, i64, i64, i64, i64) {
    let credited = total_minor.min(outstanding_minor);
    let refund = total_minor - credited;
    let proportional = |base: i64, part: i64, whole: i64| -> i64 {
        if whole == 0 {
            0
        } else {
            scaled_amount(base, part, whole).unwrap_or(0)
        }
    };
    let original_applied = if credited == total_minor {
        base_credit_minor
    } else {
        proportional(base_credit_minor, credited, total_minor)
    };
    let current_applied = if credited != 0 {
        proportional(base_outstanding_minor, credited, outstanding_minor)
    } else {
        0
    };
    (
        credited,
        refund,
        current_applied,
        base_credit_minor - original_applied,
        current_applied - original_applied,
    )
}

pub fn parse_return_request(raw: &Value) -> Result<ReturnRequestInput, BusinessError> {
    let err = request_invalid();
    let obj = raw.as_object().ok_or_else(|| err.clone())?;
    const ALLOWED: &[&str] = &[
        "expectedVersion",
        "attachmentSetIds",
        "date",
        "reason",
        "lines",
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
    let reason = raw
        .get("reason")
        .and_then(Value::as_str)
        .ok_or_else(|| err.clone())?;
    let reason = reason.trim();
    if !(3..=500).contains(&reason.chars().count()) {
        return Err(err.clone());
    }
    let lines_raw = raw
        .get("lines")
        .and_then(Value::as_array)
        .ok_or_else(|| err.clone())?;
    if lines_raw.is_empty() || lines_raw.len() > 20 {
        return Err(err.clone());
    }
    let mut lines = Vec::new();
    for line in lines_raw {
        let lobj = line.as_object().ok_or_else(|| err.clone())?;
        const LALLOWED: &[&str] = &[
            "lineId",
            "quantity",
            "allocations",
            "condition",
            "conditionNote",
            "qualityDueDate",
        ];
        if lobj.keys().any(|k| !LALLOWED.contains(&k.as_str())) {
            return Err(err.clone());
        }
        let line_id = line
            .get("lineId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| err.clone())?
            .to_owned();
        let quantity = line
            .get("quantity")
            .and_then(Value::as_str)
            .ok_or_else(|| err.clone())?;
        quantity_milli(quantity, &err)?;
        let mut allocations = Vec::new();
        if let Some(items) = line.get("allocations") {
            let arr = items.as_array().ok_or_else(|| err.clone())?;
            if arr.len() > 200 {
                return Err(err.clone());
            }
            for a in arr {
                let aobj = a.as_object().ok_or_else(|| err.clone())?;
                if aobj
                    .keys()
                    .any(|k| !["lotId", "quantity"].contains(&k.as_str()))
                {
                    return Err(err.clone());
                }
                let lot_id = a
                    .get("lotId")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| err.clone())?
                    .to_owned();
                let q = a
                    .get("quantity")
                    .and_then(Value::as_str)
                    .ok_or_else(|| err.clone())?;
                quantity_milli(q, &err)?;
                allocations.push(ReturnAllocationInput {
                    lot_id,
                    quantity: q.to_owned(),
                });
            }
        }
        let condition = match line.get("condition") {
            None => "unknown".to_owned(),
            Some(Value::String(s)) if ["unopened", "damaged", "unknown"].contains(&s.as_str()) => {
                s.clone()
            }
            _ => return Err(err.clone()),
        };
        let condition_note = match line.get("conditionNote") {
            None => String::new(),
            Some(Value::String(s)) if s.trim().chars().count() <= 500 => s.trim().to_owned(),
            _ => return Err(err.clone()),
        };
        let quality_due_date = match line.get("qualityDueDate") {
            None => String::new(),
            Some(Value::String(s)) if s.is_empty() || valid_date(s) => s.clone(),
            _ => return Err(err.clone()),
        };
        lines.push(ReturnLineInput {
            line_id,
            quantity: quantity.to_owned(),
            allocations,
            condition,
            condition_note,
            quality_due_date,
        });
    }
    // TS requestCommerceReturn application guards, folded into the strict
    // parser: each fulfillment line once, each returned lot once per line.
    let mut seen_lines: Vec<&str> = Vec::with_capacity(lines.len());
    for line in &lines {
        if seen_lines.contains(&line.line_id.as_str()) {
            return Err(BusinessError::invalid(
                "DUPLICATE_LINE",
                "Each fulfillment line may appear once.",
            ));
        }
        seen_lines.push(&line.line_id);
        let mut seen_lots: Vec<&str> = Vec::with_capacity(line.allocations.len());
        for allocation in &line.allocations {
            if seen_lots.contains(&allocation.lot_id.as_str()) {
                return Err(BusinessError::invalid(
                    "DUPLICATE_RETURN_LOT",
                    "Select each returned lot or serial once.",
                ));
            }
            seen_lots.push(&allocation.lot_id);
        }
    }
    Ok(ReturnRequestInput {
        expected_version: positive_int(raw, "expectedVersion", &err)?,
        attachment_set_ids: id_list(raw, "attachmentSetIds", &err)?,
        date,
        reason: reason.to_owned(),
        lines,
    })
}

pub fn parse_return_decision(raw: &Value) -> Result<ReturnDecisionInput, BusinessError> {
    let err = invalid("COMMERCE_RETURN_DECISION_INVALID");
    let obj = raw.as_object().ok_or_else(|| err.clone())?;
    if obj
        .keys()
        .any(|k| !["expectedVersion", "reason", "attachmentSetIds"].contains(&k.as_str()))
    {
        return Err(err.clone());
    }
    let reason = raw
        .get("reason")
        .and_then(Value::as_str)
        .ok_or_else(|| err.clone())?;
    let reason = reason.trim();
    if !(3..=500).contains(&reason.chars().count()) {
        return Err(err.clone());
    }
    Ok(ReturnDecisionInput {
        expected_version: positive_int(raw, "expectedVersion", &err)?,
        reason: reason.to_owned(),
        attachment_set_ids: id_list(raw, "attachmentSetIds", &err)?,
    })
}

pub fn parse_return_complete(raw: &Value) -> Result<ReturnCompleteInput, BusinessError> {
    let err = invalid("COMMERCE_RETURN_COMPLETE_INVALID");
    let obj = raw.as_object().ok_or_else(|| err.clone())?;
    if obj
        .keys()
        .any(|k| !["expectedVersion", "fxGainAccountId", "fxLossAccountId"].contains(&k.as_str()))
    {
        return Err(err.clone());
    }
    let account = |field: &str| -> Result<Option<String>, BusinessError> {
        match raw.get(field) {
            None => Ok(None),
            Some(Value::String(s)) if !s.is_empty() && s.chars().count() <= 180 => Ok(Some(s.clone())),
            _ => Err(err.clone()),
        }
    };
    Ok(ReturnCompleteInput {
        expected_version: positive_int(raw, "expectedVersion", &err)?,
        fx_gain_account_id: account("fxGainAccountId")?,
        fx_loss_account_id: account("fxLossAccountId")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn quantity_and_scaled_math_match_ts() {
        let err = request_invalid();
        assert_eq!(quantity_milli("1.5", &err).unwrap(), 1500);
        assert!(quantity_milli("0", &err).is_err());
        assert!(quantity_milli("1.0001", &err).is_err());
        assert_eq!(scaled_amount(100, 1, 3), Some(33));
        assert_eq!(scaled_amount(101, 1, 2), Some(51)); // half-up
    }

    #[test]
    fn completion_values_split_credit_and_refund() {
        let (credited, refund, base_credited, base_refund, fx) =
            return_completion_values(1000, 900, 400, 360);
        assert_eq!((credited, refund), (400, 600));
        assert_eq!(base_credited, 360);
        assert_eq!(base_refund, 900 - 360);
        assert_eq!(fx, 0);
    }

    #[test]
    fn parses_request_decision_complete_and_rejects_bad_shapes() {
        let v = parse_return_request(&json!({
            "expectedVersion":1,"date":"2026-12-01","reason":"Damaged goods",
            "lines":[{"lineId":"l1","quantity":"1"}]
        }))
        .unwrap();
        assert_eq!(v.lines[0].condition, "unknown");
        assert!(parse_return_request(&json!({"expectedVersion":1,"date":"2026-13-01","reason":"Damaged goods","lines":[{"lineId":"l1","quantity":"1"}]})).is_err());
        assert!(parse_return_decision(&json!({"expectedVersion":1,"reason":"ok"})).is_err());
        assert!(parse_return_complete(&json!({"expectedVersion":1})).is_ok());
        assert!(parse_return_complete(&json!({"expectedVersion":0})).is_err());
    }

    #[test]
    fn valid_date_uses_real_calendar() {
        assert!(valid_date("2026-02-28"));
        assert!(valid_date("2024-02-29")); // leap year
        assert!(valid_date("2000-02-29")); // divisible by 400
        assert!(!valid_date("2026-02-29")); // not a leap year
        assert!(!valid_date("1900-02-29")); // divisible by 100 only
        assert!(!valid_date("2026-02-31"));
        assert!(!valid_date("2026-04-31"));
        assert!(valid_date("2026-04-30"));
        assert!(!valid_date("2026-13-01"));
        assert!(!valid_date("2026-00-10"));
        assert!(!valid_date("2026-01-00"));
        assert!(!valid_date("2026-1a-01"));
        assert!(!valid_date("2026/01/01"));
    }

    #[test]
    fn duplicate_lines_and_lots_rejected_with_ts_codes() {
        let dup_line = parse_return_request(&json!({
            "expectedVersion":1,"date":"2026-12-01","reason":"Damaged goods",
            "lines":[{"lineId":"l1","quantity":"1"},{"lineId":"l1","quantity":"1"}]
        }))
        .unwrap_err();
        assert_eq!(dup_line.code, "DUPLICATE_LINE");
        let dup_lot = parse_return_request(&json!({
            "expectedVersion":1,"date":"2026-12-01","reason":"Damaged goods",
            "lines":[{"lineId":"l1","quantity":"2","allocations":[{"lotId":"lot-1","quantity":"1"},{"lotId":"lot-1","quantity":"1"}]}]
        }))
        .unwrap_err();
        assert_eq!(dup_lot.code, "DUPLICATE_RETURN_LOT");
    }

    #[test]
    fn return_reasons_count_unicode_scalars() {
        let reason = "é".repeat(500);
        let request = parse_return_request(&json!({
            "expectedVersion": 1,
            "date": "2026-12-01",
            "reason": reason,
            "lines": [{"lineId": "l1", "quantity": "1"}]
        }))
        .expect("500 scalars");
        assert_eq!(request.reason.chars().count(), 500);
        assert!(request.reason.len() > 500);
        let decision = parse_return_decision(&json!({
            "expectedVersion": 1,
            "reason": reason
        }))
        .expect("500 scalars");
        assert_eq!(decision.reason.chars().count(), 500);
        let too_long = "é".repeat(501);
        assert!(
            parse_return_request(&json!({
                "expectedVersion": 1,
                "date": "2026-12-01",
                "reason": too_long,
                "lines": [{"lineId": "l1", "quantity": "1"}]
            }))
            .is_err()
        );
        assert!(
            parse_return_decision(&json!({
                "expectedVersion": 1,
                "reason": too_long
            }))
            .is_err()
        );
    }
}
