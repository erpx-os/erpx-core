//! Existing invoice-post schema order and logical/physical string separation.
use crate::domain::service_invoice_posting::validate_service_invoice_post_request;
use erpx_platform_shared_server::public::BusinessError;
use erpx_workflow_server::public::commands::CommandJson;
use serde_json::{Map, Value};
const KEYS: [&str; 7] = [
    "periodId",
    "entryDate",
    "expectedVersion",
    "fxRate",
    "attachmentSetIds",
    "fxGainAccountId",
    "fxLossAccountId",
];
fn invalid() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Posting period, date and a valid exchange rate are required.",
    )
}
/// Physical decoding never replaces the logical CommandJson used for receipts.
pub fn service_invoice_post_physical_input(doc: &CommandJson) -> Result<Value, BusinessError> {
    // No object-keys probe here: the retained Zod schema strips unknown keys
    // whatever their JS string content, including lone UTF-16 units, so
    // converting every key to UTF-8 would wrongly reject a stripped key.
    // A non-object simply has no known properties and fails the required
    // period check below with the same VALIDATION_FAILED outcome.
    let mut values = Map::new();
    for key in KEYS {
        let Some(value) = doc.property(key)? else {
            continue;
        };
        let physical = if key == "expectedVersion" {
            let value: Value = serde_json::from_str(value.as_str()).map_err(|_| invalid())?;
            let number = value.as_f64().ok_or_else(invalid)?;
            if !number.is_finite()
                || number.fract() != 0.0
                || !(1.0..=9_007_199_254_740_991.0).contains(&number)
            {
                return Err(invalid());
            }
            Value::from(number as i64)
        } else if key == "attachmentSetIds" {
            let items = value.array_elements()?.ok_or_else(invalid)?;
            if items.len() > 20 {
                return Err(invalid());
            }
            Value::Array(
                items
                    .into_iter()
                    .map(|item| {
                        let text = item.string_utf8_storage()?.ok_or_else(invalid)?;
                        if text.is_empty() {
                            return Err(invalid());
                        }
                        Ok(Value::String(text))
                    })
                    .collect::<Result<_, BusinessError>>()?,
            )
        } else {
            let text = value.string_utf8_storage()?.ok_or_else(invalid)?;
            if text.is_empty() {
                return Err(invalid());
            }
            Value::String(text)
        };
        values.insert(key.into(), physical);
    }
    let text = |k: &str| values.get(k).and_then(Value::as_str).ok_or_else(invalid);
    let attachments = values
        .get("attachmentSetIds")
        .and_then(Value::as_array)
        .map(|v| {
            v.iter()
                .map(|s| s.as_str().unwrap_or_default().to_owned())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    validate_service_invoice_post_request(
        text("periodId")?,
        text("entryDate")?,
        values.get("expectedVersion").and_then(Value::as_i64),
        values.get("fxRate").and_then(Value::as_str),
        &attachments,
    )?;
    Ok(Value::Object(values))
}
/// Public REST requires expectedVersion. Unknown keys are stripped in the same
/// schema order as the retained parser, without losing lone UTF-16 identity.
pub fn normalize_service_invoice_post(body: &[u8]) -> Result<CommandJson, BusinessError> {
    let text = String::from_utf8_lossy(body);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let doc = CommandJson::parse(text)
        .map_err(|_| BusinessError::invalid("INVALID_JSON", "Request body must be valid JSON."))?;
    let physical = service_invoice_post_physical_input(&doc)?;
    if physical.get("expectedVersion").is_none() {
        return Err(invalid());
    }
    let mut members = Vec::new();
    for key in KEYS {
        if let Some(value) = doc.property(key)? {
            members.push(format!("\"{key}\":{}", value.as_str()));
        }
    }
    CommandJson::parse(&format!("{{{}}}", members.join(",")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;

    fn physical(text: &str) -> Result<Value, BusinessError> {
        let doc = CommandJson::parse(text).expect("test document is JSON");
        service_invoice_post_physical_input(&doc)
    }

    fn assert_validation_failed(error: BusinessError) {
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "VALIDATION_FAILED");
        assert_eq!(
            error.message,
            "Posting period, date and a valid exchange rate are required."
        );
    }

    fn assert_invalid_json(error: BusinessError) {
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "INVALID_JSON");
        assert_eq!(error.message, "Request body must be valid JSON.");
    }

    // Retained TS `invoicePostingSchema` (domain/finance.ts) strips unknown
    // keys and emits known keys in schema order.
    #[test]
    fn service_invoice_post_wire_physical_minimal_and_full_strip_unknown() {
        let minimal =
            physical(r#"{"periodId":"period-1","entryDate":"2026-01-15","expectedVersion":2}"#)
                .expect("minimal");
        assert_eq!(minimal["periodId"], "period-1");
        assert_eq!(minimal["entryDate"], "2026-01-15");
        assert_eq!(minimal["expectedVersion"], 2);
        assert!(minimal["expectedVersion"].is_i64());
        assert_eq!(minimal.as_object().expect("object").len(), 3);

        let full = physical(
            r#"{"unknown":1,"fxLossAccountId":"loss-1","entryDate":"2026-01-15","periodId":"period-1","expectedVersion":2,"fxRate":"-0.5","attachmentSetIds":["set-1"],"fxGainAccountId":"gain-1"}"#,
        )
        .expect("full");
        assert_eq!(full["fxRate"], "-0.5");
        assert_eq!(full["attachmentSetIds"], serde_json::json!(["set-1"]));
        assert_eq!(full["fxGainAccountId"], "gain-1");
        assert_eq!(full["fxLossAccountId"], "loss-1");
        assert!(full.get("unknown").is_none());
        assert_eq!(full.as_object().expect("object").len(), 7);
    }

    #[test]
    fn service_invoice_post_wire_expected_version_bounds_and_types() {
        let body = |version: &str| {
            format!(r#"{{"periodId":"p1","entryDate":"2026-01-15","expectedVersion":{version}}}"#)
        };
        for (text, expected) in [
            ("1", 1_i64),
            ("9007199254740991", 9_007_199_254_740_991),
            ("2.0", 2),
            ("1e2", 100),
        ] {
            let value = physical(&body(text)).expect("accepted version");
            assert_eq!(value["expectedVersion"], expected, "{text}");
        }
        for text in [
            "0",
            "-1",
            "2.5",
            r#""2""#,
            "null",
            "true",
            "9007199254740992",
            "9007199254740993",
            "1e100",
            "1e400",
        ] {
            assert_validation_failed(physical(&body(text)).expect_err("rejected version"));
        }
    }

    #[test]
    fn service_invoice_post_wire_entry_date_calendar() {
        let body =
            |date: &str| format!(r#"{{"periodId":"p1","entryDate":"{date}","expectedVersion":2}}"#);
        for accepted in [
            "2024-02-29",
            "2000-02-29",
            "0000-01-01",
            "0000-02-29",
            "9999-12-31",
            "2026-01-15",
        ] {
            assert!(physical(&body(accepted)).is_ok(), "accept {accepted}");
        }
        for rejected in [
            "2023-02-29",
            "1900-02-29",
            "2026-02-30",
            "2026-04-31",
            "2026-13-01",
            "2026-00-10",
            "2026-01-00",
            "2026-1-15",
            "2026/01/15",
            "10000-01-01",
            "",
        ] {
            assert_validation_failed(physical(&body(rejected)).expect_err("rejected date"));
        }
    }

    #[test]
    fn service_invoice_post_wire_fx_rate_money_schema() {
        let body = |rate: &str| {
            format!(
                r#"{{"periodId":"p1","entryDate":"2026-01-15","expectedVersion":2,"fxRate":{rate}}}"#
            )
        };
        for accepted in [r#""-0.5""#, r#""-0""#, r#""0.123456""#, r#""01.10""#] {
            assert!(physical(&body(accepted)).is_ok(), "accept {accepted}");
        }
        for rejected in [
            r#""0.1234567""#,
            r#""-.5""#,
            r#""5.""#,
            r#""+1""#,
            r#""1e2""#,
            r#"" 1""#,
            r#""1 ""#,
            r#""""#,
            "1",
            "null",
        ] {
            assert_validation_failed(physical(&body(rejected)).expect_err("rejected fxRate"));
        }
    }

    #[test]
    fn service_invoice_post_wire_attachment_set_ids() {
        let body = |ids: &str| {
            format!(
                r#"{{"periodId":"p1","entryDate":"2026-01-15","expectedVersion":2,"attachmentSetIds":{ids}}}"#
            )
        };
        assert_eq!(
            physical(&body("[]")).expect("empty")["attachmentSetIds"],
            serde_json::json!([])
        );
        let twenty = (0..20)
            .map(|i| format!(r#""set-{i}""#))
            .collect::<Vec<_>>()
            .join(",");
        assert!(physical(&body(&format!("[{twenty}]"))).is_ok());
        let twenty_one = (0..21)
            .map(|i| format!(r#""set-{i}""#))
            .collect::<Vec<_>>()
            .join(",");
        for rejected in [
            format!("[{twenty_one}]").as_str(),
            r#"[""]"#,
            "[123]",
            "{}",
            r#""set-1""#,
            "null",
        ] {
            assert_validation_failed(
                physical(&body(rejected)).expect_err("rejected attachmentSetIds"),
            );
        }
    }

    #[test]
    fn service_invoice_post_wire_string_fields_and_missing_required() {
        for rejected in [
            r#"{"periodId":"","entryDate":"2026-01-15","expectedVersion":2}"#,
            r#"{"periodId":123,"entryDate":"2026-01-15","expectedVersion":2}"#,
            r#"{"periodId":null,"entryDate":"2026-01-15","expectedVersion":2}"#,
            r#"{"entryDate":"2026-01-15","expectedVersion":2}"#,
            r#"{"periodId":"p1","expectedVersion":2}"#,
            r#"{"periodId":"p1","entryDate":20260115,"expectedVersion":2}"#,
            r#"{"periodId":"p1","entryDate":"2026-01-15","expectedVersion":2,"fxGainAccountId":""}"#,
            r#"{"periodId":"p1","entryDate":"2026-01-15","expectedVersion":2,"fxLossAccountId":null}"#,
        ] {
            assert_validation_failed(physical(rejected).expect_err("rejected string field"));
        }
        // No trimming in the retained schema: a single space satisfies min(1).
        assert!(
            physical(r#"{"periodId":" ","entryDate":"2026-01-15","expectedVersion":2}"#).is_ok()
        );
        // expectedVersion is optional for the physical/domain schema.
        assert!(physical(r#"{"periodId":"p1","entryDate":"2026-01-15"}"#).is_ok());
    }

    #[test]
    fn service_invoice_post_wire_non_object_and_unknown_lone_key() {
        for rejected in ["[]", r#""x""#, "null", "2", "true"] {
            assert_validation_failed(physical(rejected).expect_err("non-object"));
        }
        // Zod strips unknown keys whatever their JS string content, so a
        // lone-surrogate unknown key is stripped, not a rejection.
        let text = r#"{"periodId":"p1","entryDate":"2026-01-15","expectedVersion":2,"\ud800":1}"#;
        let value = physical(text).expect("unknown lone key stripped");
        assert_eq!(value["periodId"], "p1");
        let normalized = normalize_service_invoice_post(text.as_bytes()).expect("normalize");
        assert_eq!(
            normalized.as_str(),
            r#"{"periodId":"p1","entryDate":"2026-01-15","expectedVersion":2}"#
        );
    }

    #[test]
    fn service_invoice_post_wire_normalize_schema_order_duplicates_and_numbers() {
        let shuffled = normalize_service_invoice_post(
            br#"{"fxLossAccountId":"loss-1","unknown":[1,2],"expectedVersion":2,"entryDate":"2026-01-15","attachmentSetIds":["set-1"],"periodId":"period-1","fxRate":"-0.5","fxGainAccountId":"gain-1"}"#,
        )
        .expect("normalized");
        assert_eq!(
            shuffled.as_str(),
            r#"{"periodId":"period-1","entryDate":"2026-01-15","expectedVersion":2,"fxRate":"-0.5","attachmentSetIds":["set-1"],"fxGainAccountId":"gain-1","fxLossAccountId":"loss-1"}"#
        );
        let duplicate = normalize_service_invoice_post(
            br#"{"periodId":"first","periodId":"second","entryDate":"2026-01-15","expectedVersion":2}"#,
        )
        .expect("duplicate last wins");
        assert_eq!(
            duplicate.as_str(),
            r#"{"periodId":"second","entryDate":"2026-01-15","expectedVersion":2}"#
        );
        assert_validation_failed(
            normalize_service_invoice_post(
                br#"{"periodId":"p1","entryDate":"2026-01-15","expectedVersion":2,"expectedVersion":0}"#,
            )
            .expect_err("duplicate invalid last"),
        );
        for (input, expected) in [
            (
                br#"{"periodId":"p1","entryDate":"2026-01-15","expectedVersion":2.0}"#.as_slice(),
                r#"{"periodId":"p1","entryDate":"2026-01-15","expectedVersion":2}"#,
            ),
            (
                br#"{"periodId":"p1","entryDate":"2026-01-15","expectedVersion":1e2}"#.as_slice(),
                r#"{"periodId":"p1","entryDate":"2026-01-15","expectedVersion":100}"#,
            ),
        ] {
            assert_eq!(
                normalize_service_invoice_post(input)
                    .expect("canonical")
                    .as_str(),
                expected
            );
        }
    }

    #[test]
    fn service_invoice_post_wire_normalize_requires_version_and_exact_json_errors() {
        assert_validation_failed(
            normalize_service_invoice_post(br#"{"periodId":"p1","entryDate":"2026-01-15"}"#)
                .expect_err("public REST requires expectedVersion"),
        );
        assert_validation_failed(
            normalize_service_invoice_post(b"[]").expect_err("non-object body"),
        );
        for rejected in [
            b"".as_slice(),
            b"{".as_slice(),
            b"{} x".as_slice(),
            br#"{"periodId":}"#.as_slice(),
        ] {
            assert_invalid_json(normalize_service_invoice_post(rejected).expect_err("bad JSON"));
        }
        let bom = format!(
            "\u{feff}{{\"periodId\":\"p1\",\"entryDate\":\"2026-01-15\",\"expectedVersion\":2}}"
        );
        assert_eq!(
            normalize_service_invoice_post(bom.as_bytes())
                .expect("BOM")
                .as_str(),
            r#"{"periodId":"p1","entryDate":"2026-01-15","expectedVersion":2}"#
        );
    }

    #[test]
    fn service_invoice_post_wire_lone_utf16_logical_and_physical_separation() {
        let text = r#"{"periodId":"\ud800","entryDate":"2026-01-15","expectedVersion":2,"attachmentSetIds":["\ud800"]}"#;
        let value = physical(text).expect("lone units accepted");
        assert_eq!(value["periodId"], "\u{fffd}");
        assert_eq!(value["attachmentSetIds"][0], "\u{fffd}");
        let normalized = normalize_service_invoice_post(text.as_bytes()).expect("normalized");
        assert_eq!(
            normalized.as_str(),
            r#"{"periodId":"\ud800","entryDate":"2026-01-15","expectedVersion":2,"attachmentSetIds":["\ud800"]}"#
        );
    }
}
