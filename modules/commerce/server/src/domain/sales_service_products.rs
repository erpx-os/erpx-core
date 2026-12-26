//! Pure domain for the native Commerce Sales service-product catalogue.
//! Strict successor of TS `salesServiceProductSchema` (productSchema with
//! `itemType=service`, `trackingMode=none` default, `expectedVersion` banned).
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const CREATE_OPERATION: &str = "commerce.products.create";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SalesServiceProductInput {
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub price_minor: i64,
    pub tax_bps: i64,
    pub status: String,
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "COMMERCE_SALES_SERVICE_PRODUCT_INVALID",
        "Use a valid service product.",
    )
}

pub fn changed() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Conflict,
        "SALES_SERVICE_PRODUCT_SOURCE_CHANGED",
        "The original Sales posting, product or price source changed before completion.",
    )
}

/// TS zod string length counts UTF-16 code units, not UTF-8 bytes.
fn js_len(value: &str) -> usize {
    value.chars().count()
}

fn text(raw: &Value, field: &str, min: usize, max: usize) -> Result<String, BusinessError> {
    let v = raw.get(field).and_then(Value::as_str).ok_or_else(invalid)?;
    let t = v.trim();
    let len = js_len(t);
    if len < min || len > max || t.chars().any(char::is_control) {
        return Err(invalid());
    }
    Ok(t.to_owned())
}

/// TS `amount` is `^\d+(\.\d{1,2})?$`; minor units are x100.
pub fn decimal_to_minor(raw: &str) -> Result<i64, BusinessError> {
    let (whole, frac, dotted) = match raw.split_once('.') {
        Some((w, f)) => (w, f, true),
        None => (raw, "", false),
    };
    if whole.is_empty()
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || frac.chars().count() > 2
        || (dotted && frac.is_empty())
        || !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(invalid());
    }
    let whole: i64 = whole.parse().map_err(|_| invalid())?;
    let frac: i64 = if frac.is_empty() {
        0
    } else {
        format!("{frac:0<2}").parse().map_err(|_| invalid())?
    };
    whole.checked_mul(100).and_then(|v| v.checked_add(frac)).ok_or_else(invalid)
}

pub fn parse(raw: &Value) -> Result<SalesServiceProductInput, BusinessError> {
    let obj = raw.as_object().ok_or_else(invalid)?;
    const ALLOWED: &[&str] = &[
        "itemType", "trackingMode", "sku", "name", "unit", "price", "taxBps", "status",
    ];
    if obj.keys().any(|k| !ALLOWED.contains(&k.as_str())) {
        return Err(invalid());
    }
    if raw.get("itemType").and_then(Value::as_str) != Some("service") {
        return Err(invalid());
    }
    match raw.get("trackingMode") {
        None => {}
        Some(Value::String(s)) if s == "none" => {}
        _ => return Err(invalid()),
    }
    // TS `.default(...)` applies only when the field is absent; an
    // explicit JSON null is invalid today and stays invalid (no fallback).
    let status = match raw.get("status") {
        None => "active".to_owned(),
        Some(Value::String(s)) if s == "active" || s == "archived" => s.clone(),
        _ => return Err(invalid()),
    };
    let tax_bps = match raw.get("taxBps") {
        None => 0,
        Some(Value::Number(n)) => n.as_i64().filter(|v| (0..=10000).contains(v)).ok_or_else(invalid)?,
        _ => return Err(invalid()),
    };
    let unit = match raw.get("unit") {
        None => "each".to_owned(),
        _ => text(raw, "unit", 1, 30)?,
    };
    Ok(SalesServiceProductInput {
        sku: text(raw, "sku", 2, 40)?,
        name: text(raw, "name", 2, 160)?,
        unit,
        price_minor: decimal_to_minor(raw.get("price").and_then(Value::as_str).ok_or_else(invalid)?)?,
        tax_bps,
        status,
    })
}

/// TS record id for a create: `products-${key}`.
pub fn product_id(key: &str) -> String {
    format!("products-{key}")
}

/// TS `SalesServiceProductsView.unavailableReason` closed set.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SalesServiceUnavailableReason {
    AuthorityRequired,
    PurchaseRequired,
    SalesPostingRequired,
}

impl SalesServiceUnavailableReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::AuthorityRequired => "authority-required",
            Self::PurchaseRequired => "purchase-required",
            Self::SalesPostingRequired => "sales-posting-required",
        }
    }
}

/// TS `SalesServiceProductsView` (domain/sales-service-products.ts:7).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SalesServiceProductsView {
    pub company_id: String,
    pub available: bool,
    pub context_key: Option<String>,
    pub currency: Option<String>,
    pub can_create: bool,
    pub products: Vec<Value>,
    pub unavailable_reason: Option<SalesServiceUnavailableReason>,
}

impl SalesServiceProductsView {
    /// TS `empty(reason)`: unavailable with no context, currency or rows.
    pub fn unavailable(company_id: &str, reason: SalesServiceUnavailableReason) -> Self {
        Self {
            company_id: company_id.to_owned(),
            available: false,
            context_key: None,
            currency: None,
            can_create: false,
            products: Vec::new(),
            unavailable_reason: Some(reason),
        }
    }

    pub fn to_value(&self) -> Value {
        json!({
            "companyId": self.company_id,
            "available": self.available,
            "contextKey": self.context_key,
            "currency": self.currency,
            "canCreate": self.can_create,
            "products": self.products,
            "unavailableReason": self.unavailable_reason.map(|r| r.as_str()),
        })
    }
}

/// TS `authorityImage(actor)`: JSON of the WorkContext identity fields,
/// with absent branch/department/authority/iam as `null`.
#[allow(clippy::too_many_arguments)]
pub fn authority_image(
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    user_id: &str,
    assignment_id: &str,
    role: &str,
    authority: &Value,
    iam: &Value,
) -> String {
    json!([
        company_id,
        branch_id,
        department_id,
        user_id,
        assignment_id,
        role,
        authority,
        iam,
    ])
    .to_string()
}

/// TS `contextKey`: hex SHA-256 of `JSON.stringify([authorityImage, financeImage])`.
pub fn context_key(authority_image: &str, finance_image: &str) -> String {
    let payload = json!([authority_image, finance_image]).to_string();
    let mut hasher = Sha256::new();
    hasher.update(payload.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// TS `matches()` against the `commerce_products` source image.
pub fn matches_image(
    image: &Value,
    company_id: &str,
    input: &SalesServiceProductInput,
    id: &str,
) -> bool {
    image.get("id").and_then(Value::as_str) == Some(id)
        && image.get("company_id").and_then(Value::as_str) == Some(company_id)
        && image.get("version").and_then(Value::as_i64) == Some(1)
        && image.get("item_type").and_then(Value::as_str) == Some("service")
        && image.get("tracking_mode").and_then(Value::as_str) == Some("none")
        && image.get("sku").and_then(Value::as_str) == Some(input.sku.as_str())
        && image.get("name").and_then(Value::as_str) == Some(input.name.as_str())
        && image.get("unit").and_then(Value::as_str) == Some(input.unit.as_str())
        && image.get("status").and_then(Value::as_str) == Some(input.status.as_str())
        && image.get("price_minor").and_then(Value::as_i64) == Some(input.price_minor)
        && image.get("tax_bps").and_then(Value::as_i64) == Some(input.tax_bps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn raw() -> Value {
        json!({"itemType":"service","sku":" SVC-1 ","name":"Support","price":"12.3","taxBps":700})
    }

    #[test]
    fn parses_defaults_and_minor() {
        let v = parse(&raw()).unwrap();
        assert_eq!(v.sku, "SVC-1");
        assert_eq!(v.unit, "each");
        assert_eq!(v.status, "active");
        assert_eq!(v.price_minor, 1230);
        assert_eq!(product_id("k1"), "products-k1");
    }

    #[test]
    fn lengths_count_utf16_units_like_zod() {
        // One Thai char is 3 bytes but 1 zod unit: sku min 2 rejects it.
        let mut v = raw();
        v["sku"] = json!("ก");
        assert!(parse(&v).is_err());
        let mut v = raw();
        v["name"] = json!("ก".repeat(160));
        assert!(parse(&v).is_ok());
        v["name"] = json!("ก".repeat(161));
        assert!(parse(&v).is_err());
    }

    #[test]
    fn rejects_null_defaults_and_trailing_dot_price() {
        // Zod `.default()` covers absent fields only: explicit null for
        // unit/status/taxBps is invalid, as is `price:"12."` (amount regex).
        for patch in [
            json!({"unit":null}),
            json!({"status":null}),
            json!({"taxBps":null}),
            json!({"price":"12."}),
        ] {
            let mut v = raw();
            v.as_object_mut().unwrap().extend(patch.as_object().unwrap().clone());
            assert!(parse(&v).is_err(), "{patch}");
        }
        // Absent fields still take the TS defaults.
        let v = parse(&json!({"itemType":"service","sku":"SVC-1","name":"Support","price":"12.3"})).unwrap();
        assert_eq!((v.unit.as_str(), v.status.as_str(), v.tax_bps), ("each", "active", 0));
    }

    #[test]
    fn rejects_non_service_tracking_and_expected_version() {
        let mut v = raw();
        v["itemType"] = json!("stock");
        assert!(parse(&v).is_err());
        let mut v = raw();
        v["trackingMode"] = json!("lot");
        assert!(parse(&v).is_err());
        let mut v = raw();
        v["expectedVersion"] = json!(1);
        assert!(parse(&v).is_err());
        let mut v = raw();
        v["price"] = json!("1.234");
        assert!(parse(&v).is_err());
    }

    #[test]
    fn view_unavailable_shape_is_exact() {
        let v = SalesServiceProductsView::unavailable(
            "co-1",
            SalesServiceUnavailableReason::AuthorityRequired,
        );
        assert_eq!(
            v.to_value(),
            json!({"companyId":"co-1","available":false,"contextKey":null,"currency":null,"canCreate":false,"products":[],"unavailableReason":"authority-required"})
        );
        assert_eq!(
            SalesServiceUnavailableReason::PurchaseRequired.as_str(),
            "purchase-required"
        );
        assert_eq!(
            SalesServiceUnavailableReason::SalesPostingRequired.as_str(),
            "sales-posting-required"
        );
    }

    #[test]
    fn authority_image_and_context_key_match_ts_shape() {
        let image = authority_image(
            "co-1",
            Some("br-1"),
            None,
            "u-1",
            "as-1",
            "sales_manager",
            &Value::Null,
            &Value::Null,
        );
        assert_eq!(
            image,
            "[\"co-1\",\"br-1\",null,\"u-1\",\"as-1\",\"sales_manager\",null,null]"
        );
        let mut hasher = Sha256::new();
        hasher.update(json!([image.as_str(), "fin-image"]).to_string().as_bytes());
        let expected: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(context_key(&image, "fin-image"), expected);
        assert_eq!(expected.len(), 64);
    }

    #[test]
    fn matches_image_exact() {
        let v = parse(&raw()).unwrap();
        let image = json!({"id":"products-k1","company_id":"c","version":1,"item_type":"service","tracking_mode":"none","sku":"SVC-1","name":"Support","unit":"each","status":"active","price_minor":1230,"tax_bps":700});
        assert!(matches_image(&image, "c", &v, "products-k1"));
        assert!(!matches_image(&image, "c", &v, "products-other"));
    }
}
