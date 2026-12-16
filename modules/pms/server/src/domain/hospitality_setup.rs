//! Pure domain facts for `GET /hospitality/setup` (wave-2).
//!
//! Mirrors the retained TypeScript `hospitalitySetup` application only for
//! the values this owner computes: the permission gate inputs, account-key
//! suggestions, hotel readiness, and the legacy guest-account key rename
//! applied to `pms_properties.config_json` by `loadPms`. Cross-owner facts
//! stay generic JSON rows behind the application port.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};

pub type Row = Map<String, Value>;

/// WorkContext projection resolved by composition. `permissions` holds the
/// already-authorized permission ids (the exact-match precedent of the
/// native Finance tax-document actor); this owner never re-evaluates IAM
/// catalogue scope/role rules.
#[derive(Clone, Debug, PartialEq)]
pub struct SetupActor {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub beta: bool,
    pub permissions: Vec<String>,
}

impl SetupActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|held| held == permission)
    }
}

pub fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Hotel, restaurant or Finance setup access is required.",
    )
}

pub fn branch_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "BRANCH_NOT_FOUND",
        "Choose an accessible company branch.",
    )
}

pub fn hotel_not_found_in_branch() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PMS_NOT_FOUND",
        "Hotel not found in this branch.",
    )
}

pub fn hotel_missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "PMS_NOT_FOUND", "Hotel not found")
}

pub fn hotel_outside_workspace() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PMS_NOT_FOUND",
        "Hotel not found in this workspace",
    )
}

pub fn configuration_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_NATIVE_READ_UNAVAILABLE",
        "The native PMS read service is unavailable.",
    )
}

pub fn setup_facts_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_SETUP_FACTS_UNAVAILABLE",
        "The hospitality setup facts service is unavailable.",
    )
}

/// TS `pmsAccountKeys` in declaration order.
pub const ACCOUNT_KEYS: [&str; 14] = [
    "cash",
    "bank",
    "edc",
    "receivable",
    "advance",
    "deposit",
    "revenue",
    "service",
    "tax",
    "prepaidTax",
    "inventory",
    "consumption",
    "commission",
    "cashDifference",
];

/// TS `pmsAccountCode`: `PMS-${key.replace(/[A-Z]/g, c => `-${c}`).toUpperCase()}`.
pub fn account_code(key: &str) -> String {
    let mut out = String::from("PMS-");
    for ch in key.chars() {
        if ch.is_ascii_uppercase() {
            out.push('-');
        }
        out.extend(ch.to_uppercase());
    }
    out
}

/// TS `pmsAccountCategory`.
pub fn account_category(key: &str) -> String {
    match key {
        "revenue" | "service" => "revenue".to_owned(),
        "advance" | "deposit" | "tax" => "liability".to_owned(),
        "consumption" | "commission" | "cashDifference" => "expense".to_owned(),
        _ => "asset".to_owned(),
    }
}

/// One `pms_properties` row as projected by `pms_rd_hospitality_setup_properties`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SetupProperty {
    pub id: String,
    pub name: String,
    pub state: String,
    pub business_date: String,
}

impl SetupProperty {
    pub fn value(&self) -> Value {
        serde_json::json!({
            "id": self.id,
            "name": self.name,
            "state": self.state,
            "business_date": self.business_date,
        })
    }
}

/// One decoded `pms_records` row (`decodePmsRecord`: plain `JSON.parse`).
#[derive(Clone, Debug, PartialEq)]
pub struct SetupRecord {
    pub id: String,
    pub kind: String,
    pub version: i64,
    pub updated_at: i64,
    pub data: Value,
}

impl SetupRecord {
    pub fn value(&self) -> Value {
        // TS key order: id, kind, data, version, updatedAt.
        serde_json::json!({
            "id": self.id,
            "kind": self.kind,
            "data": self.data,
            "version": self.version,
            "updatedAt": self.updated_at,
        })
    }
}

/// `loadPms` property projection (`property(row)`), config already parsed
/// and canonicalized.
#[derive(Clone, Debug, PartialEq)]
pub struct HotelProperty {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub name: String,
    pub business_date: String,
    pub state: String,
    pub version: i64,
    pub config: Value,
}

impl HotelProperty {
    pub fn value(&self) -> Value {
        // TS key order: id, companyId, branchId, name, businessDate,
        // state, config, version.
        serde_json::json!({
            "id": self.id,
            "companyId": self.company_id,
            "branchId": self.branch_id,
            "name": self.name,
            "businessDate": self.business_date,
            "state": self.state,
            "config": self.config,
            "version": self.version,
        })
    }
}

/// The bounded snapshot `hospitalitySetup` consumes: the property plus its
/// `room` / `room_type` / `rate` records. `loadPms` reads every record and
/// the TS application filters to these kinds; readiness only reads them.
#[derive(Clone, Debug, PartialEq)]
pub struct HotelSnapshot {
    pub property: HotelProperty,
    pub records: Vec<SetupRecord>,
}

impl HotelSnapshot {
    pub fn of_kind(&self, kind: &str) -> impl Iterator<Item = &SetupRecord> {
        self.records.iter().filter(move |r| r.kind == kind)
    }
}

/// JS truthiness for the scalar shapes facts carry.
pub fn ts_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// TS `String(row[key] ?? "")` for scalar fact values.
pub fn str_field(row: &Row, key: &str) -> String {
    match row.get(key) {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(_) => "[object Object]".to_owned(),
    }
}

/// TS `Number(value)` for scalar fact values; NaN becomes 0 for `> 0` tests.
pub fn ts_number(value: Option<&Value>) -> f64 {
    match value {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(0.0),
        Some(Value::Bool(true)) => 1.0,
        _ => 0.0,
    }
}

fn config_text<'a>(config: &'a Value, key: &str) -> Option<&'a Value> {
    config.as_object().and_then(|obj| obj.get(key))
}

/// `readinessFromFacts` from `pms-read.ts`, values verbatim.
pub fn readiness_from_facts(
    property: &HotelProperty,
    has_room_types: bool,
    has_active_rooms: bool,
    has_active_rates: bool,
) -> Vec<String> {
    let config = &property.config;
    let mut issues = Vec::new();
    if !has_room_types {
        issues.push("Add a room type".to_owned());
    }
    if !has_active_rooms {
        issues.push("Add rooms".to_owned());
    }
    if !has_active_rates {
        issues.push("Add a rate plan".to_owned());
    }
    if !ts_truthy(config_text(config, "approvedBy")) {
        issues.push("Have Finance approve the setup".to_owned());
    }
    let accounts = config_text(config, "accounts").and_then(Value::as_object);
    let incomplete = !ts_truthy(config_text(config, "chartId"))
        || ACCOUNT_KEYS
            .iter()
            .any(|key| !ts_truthy(accounts.and_then(|a| a.get(*key))));
    if incomplete {
        issues.push("Complete the chart of accounts setup".to_owned());
    }
    let currency_ok = config_text(config, "currency") == Some(&Value::String("THB".to_owned()));
    let minor_ok = config_text(config, "minorUnit") == Some(&Value::from(2));
    if !currency_ok || !minor_ok {
        issues.push("The pilot supports THB".to_owned());
    }
    issues
}

pub fn readiness(snapshot: &HotelSnapshot) -> Vec<String> {
    readiness_from_facts(
        &snapshot.property,
        snapshot.of_kind("room_type").next().is_some(),
        snapshot
            .of_kind("room")
            .any(|r| ts_truthy(r.data.get("active"))),
        snapshot
            .of_kind("rate")
            .any(|r| ts_truthy(r.data.get("active"))),
    )
}

const LEGACY_KEYS: [(&str, &str); 8] = [
    ("folio", "guestAccount"),
    ("folios", "guestAccounts"),
    ("folioId", "guestAccountId"),
    ("toFolioId", "toGuestAccountId"),
    ("folioIds", "guestAccountIds"),
    ("folio_id", "guest_account_id"),
    ("folio_entry_id", "guest_account_entry_id"),
    ("folioEntryId", "guestAccountEntryId"),
];

fn legacy_operation(value: &str) -> String {
    let routed = value.replacen("stay.route_folio", "stay.route_guest_account", 1);
    // /^((?:pms\.)?)folio\./ -> $1guest_account.
    let stripped = routed
        .strip_prefix("pms.folio.")
        .map(|rest| format!("pms.guest_account.{rest}"));
    let stripped = stripped.or_else(|| {
        routed
            .strip_prefix("folio.")
            .map(|rest| format!("guest_account.{rest}"))
    });
    stripped.unwrap_or(routed)
}

fn canonical_value(value: &Value) -> Result<Value, BusinessError> {
    match value {
        Value::Array(items) => items
            .iter()
            .map(canonical_value)
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array),
        Value::Object(obj) => {
            let mut out = Map::with_capacity(obj.len());
            for (key, item) in obj {
                let name = LEGACY_KEYS
                    .iter()
                    .find(|(legacy, _)| legacy == key)
                    .map_or(key.as_str(), |(_, canonical)| canonical);
                let next = match (key.as_str(), item) {
                    ("operation" | "eventType", Value::String(s)) => {
                        Value::String(legacy_operation(s))
                    }
                    ("kind" | "recordKind", Value::String(s)) if s == "folio" => {
                        Value::String("guest_account".to_owned())
                    }
                    ("section", Value::String(s)) if s == "folios" => {
                        Value::String("guest-accounts".to_owned())
                    }
                    _ => canonical_value(item)?,
                };
                if let Some(existing) = out.get(name) {
                    if existing != &next {
                        return Err(configuration_unavailable());
                    }
                }
                out.insert(name.to_owned(), next);
            }
            Ok(Value::Object(out))
        }
        other => Ok(other.clone()),
    }
}

/// `parseGuestAccountJson` = `JSON.parse` + `canonicalGuestAccount` (the
/// pre-Guest-Accounts vocabulary rename) applied by `property(row)` to
/// `config_json`. A rename conflict fails closed like the TS throw.
pub fn canonical_config(config: Value) -> Result<Value, BusinessError> {
    canonical_value(&config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_code_and_category_match_typescript() {
        assert_eq!(account_code("cash"), "PMS-CASH");
        assert_eq!(account_code("prepaidTax"), "PMS-PREPAID-TAX");
        assert_eq!(account_code("cashDifference"), "PMS-CASH-DIFFERENCE");
        assert_eq!(account_code("edc"), "PMS-EDC");
        assert_eq!(account_category("revenue"), "revenue");
        assert_eq!(account_category("service"), "revenue");
        assert_eq!(account_category("advance"), "liability");
        assert_eq!(account_category("deposit"), "liability");
        assert_eq!(account_category("tax"), "liability");
        assert_eq!(account_category("consumption"), "expense");
        assert_eq!(account_category("commission"), "expense");
        assert_eq!(account_category("cashDifference"), "expense");
        assert_eq!(account_category("cash"), "asset");
        assert_eq!(account_category("receivable"), "asset");
    }

    fn property(config: Value) -> HotelProperty {
        HotelProperty {
            id: "hotel-1".into(),
            company_id: "company-1".into(),
            branch_id: "branch-1".into(),
            name: "Grand".into(),
            business_date: "2026-11-28".into(),
            state: "setup".into(),
            version: 3,
            config,
        }
    }

    #[test]
    fn readiness_lists_every_issue_in_order() {
        let p = property(serde_json::json!({
            "currency": "EUR", "minorUnit": 3, "approvedBy": null,
            "chartId": "", "accounts": {},
        }));
        assert_eq!(
            readiness_from_facts(&p, false, false, false),
            vec![
                "Add a room type",
                "Add rooms",
                "Add a rate plan",
                "Have Finance approve the setup",
                "Complete the chart of accounts setup",
                "The pilot supports THB",
            ]
        );
    }

    #[test]
    fn readiness_passes_when_complete() {
        let mut accounts = Map::new();
        for key in ACCOUNT_KEYS {
            accounts.insert(key.into(), Value::String("acct".into()));
        }
        let p = property(serde_json::json!({
            "currency": "THB", "minorUnit": 2, "approvedBy": "fin-1",
            "chartId": "chart-1", "accounts": accounts,
        }));
        assert!(readiness_from_facts(&p, true, true, true).is_empty());
    }

    #[test]
    fn canonical_config_renames_legacy_keys() {
        let out = canonical_config(serde_json::json!({
            "folioId": "acc-1",
            "kind": "folio",
            "operation": "pms.folio.create",
            "nested": {"folios": []},
        }))
        .unwrap();
        assert_eq!(out["guestAccountId"], "acc-1");
        assert_eq!(out["kind"], "guest_account");
        assert_eq!(out["operation"], "pms.guest_account.create");
        assert_eq!(out["nested"]["guestAccounts"], serde_json::json!([]));
    }

    #[test]
    fn canonical_config_conflict_fails_closed() {
        let bad = canonical_config(serde_json::json!({
            "folioId": "a", "guestAccountId": "b",
        }));
        assert_eq!(bad.unwrap_err().code, "PMS_NATIVE_READ_UNAVAILABLE");
    }
}
