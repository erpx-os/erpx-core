//! Pure domain for native Commerce posting setup and Sales goods posting
//! setup. Strict successor of TS `commercePostingSetupSchema` and
//! `salesGoodsPostingSetupSchema` (`expectedVersion` literal 0, strict keys).
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

pub const POSTING_OPERATION: &str = "commerce.posting-setup.initialize";
pub const SALES_GOODS_OPERATION: &str = "commerce.sales-goods-posting-setup.initialize";
/// Deleted-TS manufacturing operation (`commerce.manufacturing-posting-setup.initialize`).
/// Receipts under this operation replay through the owner `canonical()` hash,
/// which does not byte-match the TS `nativePostingCommit` fingerprint, so a
/// TS-issued receipt replays as source-changed (D3, commerce OC39 precedent;
/// Rust-issued receipts round-trip internally).
pub const MANUFACTURING_OPERATION: &str = "commerce.manufacturing-posting-setup.initialize";
/// Deleted-TS POS operation (`commerce.pos-posting-setup.initialize`),
/// named by the read assembler's census; the write pin lands with it.
pub const POS_POSTING_OPERATION: &str = "commerce.pos-posting-setup.initialize";

/// The 11 mapping fields, in TS `columns` order.
pub const MAPPING_FIELDS: [&str; 11] = [
    "chartId",
    "currency",
    "receivableAccountId",
    "payableAccountId",
    "revenueAccountId",
    "inventoryAccountId",
    "clearingAccountId",
    "cogsAccountId",
    "inputTaxAccountId",
    "outputTaxAccountId",
    "cashAccountId",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PostingSetupInput {
    pub context_key: String,
    pub values: Vec<(String, String)>,
    pub reason: String,
}

impl PostingSetupInput {
    pub fn get(&self, field: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(k, _)| k == field)
            .map(|(_, v)| v.as_str())
    }
    pub fn same_mapping(&self, other: &PostingSetupInput) -> bool {
        MAPPING_FIELDS.iter().all(|f| self.get(f) == other.get(f))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SalesGoodsPostingSetupInput {
    pub base: PostingSetupInput,
    pub expected_sales_defaults: Option<(String, i64)>,
}

fn invalid(code: &'static str) -> BusinessError {
    BusinessError::invalid(code, "Use a valid posting setup.")
}
pub fn setup_invalid() -> BusinessError {
    invalid("COMMERCE_POSTING_SETUP_INVALID")
}
pub fn sales_goods_invalid() -> BusinessError {
    invalid("SALES_GOODS_POSTING_SETUP_INVALID")
}
pub fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

/// TS zod string length counts UTF-16 code units, not UTF-8 bytes.
fn js_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn account(raw: &Value, field: &str, err: BusinessError) -> Result<String, BusinessError> {
    let v = raw
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| err.clone())?;
    let t = v.trim();
    if t.is_empty() || js_len(t) > 180 || t.chars().any(char::is_control) {
        return Err(err);
    }
    Ok(t.to_owned())
}

fn parse_base(raw: &Value, err: BusinessError) -> Result<PostingSetupInput, BusinessError> {
    let obj = raw.as_object().ok_or_else(|| err.clone())?;
    let mut allowed: Vec<&str> = vec!["expectedVersion", "contextKey", "reason"];
    allowed.extend(MAPPING_FIELDS.iter().copied());
    if obj.keys().any(|k| !allowed.contains(&k.as_str())) {
        return Err(err);
    }
    if raw.get("expectedVersion").and_then(Value::as_i64) != Some(0) {
        return Err(err.clone());
    }
    let context_key = raw
        .get("contextKey")
        .and_then(Value::as_str)
        .filter(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
        .ok_or_else(|| err.clone())?
        .to_owned();
    let currency = raw
        .get("currency")
        .and_then(Value::as_str)
        .filter(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase()))
        .ok_or_else(|| err.clone())?;
    let _ = currency;
    let reason = raw
        .get("reason")
        .and_then(Value::as_str)
        .ok_or_else(|| err.clone())?;
    let reason = reason.trim();
    if !(3..=1000).contains(&js_len(reason)) {
        return Err(err.clone());
    }
    let mut values = Vec::with_capacity(11);
    for field in MAPPING_FIELDS {
        values.push((field.to_owned(), account(raw, field, err.clone())?));
    }
    Ok(PostingSetupInput {
        context_key,
        values,
        reason: reason.to_owned(),
    })
}

pub fn parse_posting_setup(raw: &Value) -> Result<PostingSetupInput, BusinessError> {
    parse_base(raw, setup_invalid())
}

pub fn parse_sales_goods_posting_setup(
    raw: &Value,
) -> Result<SalesGoodsPostingSetupInput, BusinessError> {
    let err = sales_goods_invalid();
    let obj = raw.as_object().ok_or_else(|| err.clone())?;
    if !readonly_keys_ok(obj) {
        return Err(err.clone());
    }
    // TS: base schema extended with required-but-nullable
    // `expectedSalesDefaults`; unknown keys stay strict.
    let mut base_obj = obj.clone();
    let defaults = base_obj
        .remove("expectedSalesDefaults")
        .ok_or_else(|| err.clone())?;
    let expected = match &defaults {
        Value::Null => None,
        Value::Object(d) => {
            if d.len() != 2 {
                return Err(err.clone());
            }
            let id = d
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty() && js_len(s) <= 180)
                .ok_or_else(|| err.clone())?
                .to_owned();
            let version = d
                .get("version")
                .and_then(Value::as_i64)
                .filter(|v| *v > 0)
                .ok_or_else(|| err.clone())?;
            Some((id, version))
        }
        _ => return Err(err.clone()),
    };
    let base = parse_into(&Value::Object(base_obj)).map_err(|_| err.clone())?;
    Ok(SalesGoodsPostingSetupInput {
        base,
        expected_sales_defaults: expected,
    })
}

fn readonly_keys_ok(obj: &serde_json::Map<String, Value>) -> bool {
    let mut allowed: Vec<&str> = vec![
        "expectedVersion",
        "contextKey",
        "reason",
        "expectedSalesDefaults",
    ];
    allowed.extend(MAPPING_FIELDS.iter().copied());
    obj.keys().all(|k| allowed.contains(&k.as_str()))
}

fn parse_into(raw: &Value) -> Result<PostingSetupInput, BusinessError> {
    parse_base(raw, setup_invalid())
}

/// TS result of both initialize commands.
pub fn configured_result(company_id: &str) -> Value {
    serde_json::json!({"id": company_id, "status": "configured", "version": 1})
}

/// Sales-goods `unavailableReason` precedence (TS view):
/// configured, else goods/history-invalid, else defaults-required.
#[allow(dead_code)]
pub fn sales_goods_unavailable_reason(
    configured: bool,
    goods: bool,
    history_invalid: bool,
    defaults_blocked: bool,
    history: bool,
    has_defaults: bool,
) -> Option<&'static str> {
    if configured {
        None
    } else if goods || history_invalid {
        Some("goods-history-requires-review")
    } else if defaults_blocked || (history && !has_defaults) {
        Some("sales-defaults-required")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn raw() -> Value {
        json!({
            "expectedVersion":0,
            "contextKey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "chartId":"chart-1","currency":"THB","reason":"Initial company setup",
            "receivableAccountId":"a1","payableAccountId":"a2","revenueAccountId":"a3",
            "inventoryAccountId":"a4","clearingAccountId":"a5","cogsAccountId":"a6",
            "inputTaxAccountId":"a7","outputTaxAccountId":"a8","cashAccountId":"a9"
        })
    }

    #[test]
    fn parses_mapping_in_field_order() {
        let v = parse_posting_setup(&raw()).unwrap();
        assert_eq!(v.get("chartId"), Some("chart-1"));
        assert_eq!(v.get("cashAccountId"), Some("a9"));
        assert_eq!(configured_result("c1")["status"], "configured");
    }

    #[test]
    fn rejects_version_currency_context_and_unknown_keys() {
        for patch in [
            json!({"expectedVersion":1}),
            json!({"currency":"thb"}),
            json!({"contextKey":"XYZ"}),
            json!({"reason":"ab"}),
            json!({"extra":1}),
        ] {
            let mut v = raw();
            v.as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            assert!(parse_posting_setup(&v).is_err(), "{patch}");
        }
    }

    #[test]
    fn sales_goods_defaults_are_required_but_nullable() {
        let mut v = raw();
        assert!(parse_sales_goods_posting_setup(&v).is_err());
        v["expectedSalesDefaults"] = Value::Null;
        assert!(parse_sales_goods_posting_setup(&v).is_ok());
        v["expectedSalesDefaults"] = json!({"id":"d1","version":2});
        let parsed = parse_sales_goods_posting_setup(&v).unwrap();
        assert_eq!(parsed.expected_sales_defaults, Some(("d1".into(), 2)));
        v["expectedSalesDefaults"] = json!({"id":"d1","version":0});
        assert!(parse_sales_goods_posting_setup(&v).is_err());
    }

    #[test]
    fn lengths_count_utf16_units_like_zod() {
        // Thai chars are 3 bytes but 1 UTF-16 unit; zod counts units.
        let mut v = raw();
        v["reason"] = json!("ก".repeat(1000));
        assert!(parse_posting_setup(&v).is_ok());
        v["reason"] = json!("ก".repeat(1001));
        assert!(parse_posting_setup(&v).is_err());
        let mut v = raw();
        v["chartId"] = json!("ก".repeat(180));
        assert!(parse_posting_setup(&v).is_ok());
        v["chartId"] = json!("ก".repeat(181));
        assert!(parse_posting_setup(&v).is_err());
        let mut w = raw();
        w["expectedSalesDefaults"] = json!({"id": "ก".repeat(180), "version": 1});
        assert!(parse_sales_goods_posting_setup(&w).is_ok());
        w["expectedSalesDefaults"] = json!({"id": "ก".repeat(181), "version": 1});
        assert!(parse_sales_goods_posting_setup(&w).is_err());
    }

    #[test]
    fn unavailable_reason_precedence() {
        assert_eq!(
            sales_goods_unavailable_reason(true, true, true, true, true, false),
            None
        );
        assert_eq!(
            sales_goods_unavailable_reason(false, true, false, false, false, false),
            Some("goods-history-requires-review")
        );
        assert_eq!(
            sales_goods_unavailable_reason(false, false, false, false, true, false),
            Some("sales-defaults-required")
        );
        assert_eq!(
            sales_goods_unavailable_reason(false, false, false, false, false, false),
            None
        );
    }
}
