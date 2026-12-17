//! Pure domain for native Commerce product/party/warehouse masters.
//! Strict successor of TS `productSchema` / `partyMasterSchema` /
//! `warehouseSchema` in `domain/commerce.ts` (saveMaster branches).
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProductInput {
    pub item_type: String,
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub tracking_mode: String,
    pub price_minor: i64,
    pub tax_bps: i64,
    pub status: String,
    pub expected_version: Option<i64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PartyInput {
    pub kind: String,
    pub code: String,
    pub name: String,
    pub payment_terms_days: i64,
    pub credit_limit_minor: i64,
    pub status: String,
    pub notification_email: String,
    pub notification_consent: String,
    pub expected_version: Option<i64>,
}

pub fn invalid(code: &'static str) -> BusinessError {
    BusinessError::invalid(code, "Use a valid master record.")
}
pub fn product_invalid() -> BusinessError {
    invalid("COMMERCE_PRODUCT_INVALID")
}
pub fn party_invalid() -> BusinessError {
    invalid("COMMERCE_PARTY_INVALID")
}
pub fn warehouse_invalid() -> BusinessError {
    invalid("COMMERCE_WAREHOUSE_INVALID")
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WarehouseInput {
    pub code: String,
    pub name: String,
    pub branch_id: String,
    pub status: String,
    pub expected_version: Option<i64>,
}

fn text(
    raw: &Value,
    field: &str,
    min: usize,
    max: usize,
    err: &BusinessError,
) -> Result<String, BusinessError> {
    let v = raw
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| err.clone())?;
    let t = v.trim();
    if t.chars().count() < min || t.chars().count() > max || t.chars().any(char::is_control) {
        return Err(err.clone());
    }
    Ok(t.to_owned())
}

/// TS `amount` `^\d+(\.\d{1,2})?$` to minor units (x100).
pub fn decimal_to_minor(raw: &str, err: &BusinessError) -> Result<i64, BusinessError> {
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
        return Err(err.clone());
    }
    let whole: i64 = whole.parse().map_err(|_| err.clone())?;
    let frac: i64 = if frac.is_empty() {
        0
    } else {
        format!("{frac:0<2}").parse().map_err(|_| err.clone())?
    };
    whole
        .checked_mul(100)
        .and_then(|v| v.checked_add(frac))
        .ok_or_else(|| err.clone())
}

fn expected_version(raw: &Value, err: &BusinessError) -> Result<Option<i64>, BusinessError> {
    match raw.get("expectedVersion") {
        None => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .filter(|v| *v > 0)
            .map(Some)
            .ok_or_else(|| err.clone()),
        _ => Err(err.clone()),
    }
}

fn enum_field(
    raw: &Value,
    field: &str,
    allowed: &[&str],
    default: &str,
    err: &BusinessError,
) -> Result<String, BusinessError> {
    match raw.get(field) {
        None => Ok(default.to_owned()),
        Some(Value::String(s)) if allowed.contains(&s.as_str()) => Ok(s.clone()),
        _ => Err(err.clone()),
    }
}

pub fn parse_product(raw: &Value) -> Result<ProductInput, BusinessError> {
    let err = product_invalid();
    let obj = raw.as_object().ok_or_else(|| err.clone())?;
    const ALLOWED: &[&str] = &[
        "itemType",
        "sku",
        "name",
        "unit",
        "trackingMode",
        "price",
        "taxBps",
        "status",
        "expectedVersion",
    ];
    if obj.keys().any(|k| !ALLOWED.contains(&k.as_str())) {
        return Err(err);
    }
    let item_type = enum_field(raw, "itemType", &["stock", "service"], "stock", &err)?;
    let tracking_mode = enum_field(
        raw,
        "trackingMode",
        &["none", "lot", "serial"],
        "none",
        &err,
    )?;
    if item_type == "service" && tracking_mode != "none" {
        return Err(err); // TS refine: services cannot use lot/serial tracking
    }
    let unit = match raw.get("unit") {
        None => "each".to_owned(),
        _ => text(raw, "unit", 1, 30, &err)?,
    };
    let tax_bps = match raw.get("taxBps") {
        None => 0,
        Some(Value::Number(n)) => n
            .as_i64()
            .filter(|v| (0..=10000).contains(v))
            .ok_or(err.clone())?,
        _ => return Err(err),
    };
    Ok(ProductInput {
        item_type,
        sku: text(raw, "sku", 2, 40, &err)?,
        name: text(raw, "name", 2, 160, &err)?,
        unit,
        tracking_mode,
        price_minor: decimal_to_minor(
            raw.get("price")
                .and_then(Value::as_str)
                .ok_or(err.clone())?,
            &err,
        )?,
        tax_bps,
        status: enum_field(raw, "status", &["active", "archived"], "active", &err)?,
        expected_version: expected_version(raw, &err)?,
    })
}

fn valid_email(v: &str) -> bool {
    // TS: empty or zod email. Local successor: one @, dotted domain, no spaces/controls.
    if v.is_empty() || v.chars().count() > 320 || v.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return v.is_empty();
    }
    let mut parts = v.split('@');
    let (local, domain) = match (parts.next(), parts.next(), parts.next()) {
        (Some(l), Some(d), None) => (l, d),
        _ => return false,
    };
    !local.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.')
}

pub fn parse_party(raw: &Value) -> Result<PartyInput, BusinessError> {
    let err = party_invalid();
    let obj = raw.as_object().ok_or_else(|| err.clone())?;
    const ALLOWED: &[&str] = &[
        "kind",
        "code",
        "name",
        "paymentTermsDays",
        "creditLimit",
        "status",
        "notificationEmail",
        "notificationConsent",
        "expectedVersion",
    ];
    if obj.keys().any(|k| !ALLOWED.contains(&k.as_str())) {
        return Err(err);
    }
    let kind =
        enum_field(raw, "kind", &["customer", "supplier"], "", &err).map_err(|_| err.clone())?;
    if kind.is_empty() {
        return Err(err);
    }
    let payment_terms_days = match raw.get("paymentTermsDays") {
        None => 30,
        Some(Value::Number(n)) => n
            .as_i64()
            .filter(|v| (0..=365).contains(v))
            .ok_or(err.clone())?,
        _ => return Err(err.clone()),
    };
    let credit_raw = match raw.get("creditLimit") {
        None => "0".to_owned(),
        Some(Value::String(s)) => s.clone(),
        _ => return Err(err.clone()),
    };
    let notification_email = match raw.get("notificationEmail") {
        None => String::new(),
        Some(Value::String(s)) => s.trim().to_owned(),
        _ => return Err(err.clone()),
    };
    if !valid_email(&notification_email) {
        return Err(err.clone());
    }
    Ok(PartyInput {
        kind,
        code: text(raw, "code", 2, 40, &err)?,
        name: text(raw, "name", 2, 160, &err)?,
        payment_terms_days,
        credit_limit_minor: decimal_to_minor(&credit_raw, &err)?,
        status: enum_field(raw, "status", &["active", "blocked"], "active", &err)?,
        notification_email,
        notification_consent: enum_field(
            raw,
            "notificationConsent",
            &["unknown", "granted", "revoked"],
            "unknown",
            &err,
        )?,
        expected_version: expected_version(raw, &err)?,
    })
}

pub fn parse_warehouse(raw: &Value) -> Result<WarehouseInput, BusinessError> {
    let err = warehouse_invalid();
    let obj = raw.as_object().ok_or_else(|| err.clone())?;
    const ALLOWED: &[&str] = &["code", "name", "branchId", "status", "expectedVersion"];
    if obj.keys().any(|k| !ALLOWED.contains(&k.as_str())) {
        return Err(err);
    }
    // TS warehouseSchema branchId: z.string().min(1) with no trim, so the
    // value is kept verbatim (controls and emptiness still rejected, as in
    // the sibling text fields).
    let branch_id = raw
        .get("branchId")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty() && !v.chars().any(char::is_control))
        .ok_or_else(|| err.clone())?
        .to_owned();
    Ok(WarehouseInput {
        code: text(raw, "code", 2, 40, &err)?,
        name: text(raw, "name", 2, 160, &err)?,
        branch_id,
        status: enum_field(raw, "status", &["active", "archived"], "active", &err)?,
        expected_version: expected_version(raw, &err)?,
    })
}

/// TS saveMaster record id on create.
pub fn master_id(kind: &str, key: &str) -> String {
    format!("{kind}-{key}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn product_defaults_and_service_refine() {
        let v = parse_product(&json!({"sku":" AB-1 ","name":"Widget","price":"9.9"})).unwrap();
        assert_eq!(
            (
                v.item_type.as_str(),
                v.unit.as_str(),
                v.tracking_mode.as_str()
            ),
            ("stock", "each", "none")
        );
        assert_eq!(v.price_minor, 990);
        assert!(parse_product(&json!({"itemType":"service","trackingMode":"lot","sku":"S1","name":"Svc","price":"1"})).is_err());
        assert!(parse_product(&json!({"sku":"S1","name":"Svc","price":"1.005"})).is_err());
        // Amount regex rejects a trailing dot; explicit nulls never take
        // the TS `.default()` values (absent-only).
        assert!(parse_product(&json!({"sku":"S1","name":"Svc","price":"12."})).is_err());
        assert!(parse_product(&json!({"sku":"S1","name":"Svc","price":"1","unit":null})).is_err());
        assert!(
            parse_product(&json!({"sku":"S1","name":"Svc","price":"1","status":null})).is_err()
        );
        assert!(
            parse_product(&json!({"sku":"S1","name":"Svc","price":"1","taxBps":null})).is_err()
        );
    }

    #[test]
    fn party_defaults_and_email_gate() {
        let v = parse_party(&json!({"kind":"customer","code":"C1","name":"Acme"})).unwrap();
        assert_eq!(
            (
                v.payment_terms_days,
                v.credit_limit_minor,
                v.notification_consent.as_str()
            ),
            (30, 0, "unknown")
        );
        let v = parse_party(&json!({"kind":"customer","code":"C1","name":"Acme","notificationEmail":"a@b.co","creditLimit":"100.00"})).unwrap();
        assert_eq!(v.credit_limit_minor, 10000);
        assert!(
            parse_party(
                &json!({"kind":"customer","code":"C1","name":"Acme","notificationEmail":"nope"})
            )
            .is_err()
        );
        assert!(parse_party(&json!({"kind":"employee","code":"C1","name":"Acme"})).is_err());
    }

    #[test]
    fn warehouse_defaults_and_strict_keys() {
        let v =
            parse_warehouse(&json!({"code":" WH1 ","name":"Main","branchId":"branch-1"})).unwrap();
        assert_eq!(
            (
                v.code.as_str(),
                v.name.as_str(),
                v.branch_id.as_str(),
                v.status.as_str()
            ),
            ("WH1", "Main", "branch-1", "active")
        );
        assert_eq!(v.expected_version, None);
        let v = parse_warehouse(&json!({"code":"WH1","name":"Main","branchId":"branch-1","status":"archived","expectedVersion":3})).unwrap();
        assert_eq!(
            (v.status.as_str(), v.expected_version),
            ("archived", Some(3))
        );
        // TS branchId has no trim: surrounding spaces stay verbatim.
        let v = parse_warehouse(&json!({"code":"WH1","name":"Main","branchId":" b "})).unwrap();
        assert_eq!(v.branch_id, " b ");
        assert!(parse_warehouse(&json!({"code":"WH1","name":"Main","branchId":""})).is_err());
        assert!(parse_warehouse(&json!({"code":"WH1","name":"Main"})).is_err());
        assert!(parse_warehouse(&json!({"code":"W","name":"Main","branchId":"b"})).is_err());
        assert!(
            parse_warehouse(&json!({"code":"WH1","name":"Main","branchId":"b","status":"blocked"}))
                .is_err()
        );
        assert!(
            parse_warehouse(&json!({"code":"WH1","name":"Main","branchId":"b","extra":1})).is_err()
        );
        assert_eq!(warehouse_invalid().code, "COMMERCE_WAREHOUSE_INVALID");
    }
}
