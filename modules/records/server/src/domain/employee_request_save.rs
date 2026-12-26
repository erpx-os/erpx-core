//! Pure validation for the native employee-request draft save.
//!
//! Mirrors the retained `employeeRequestSchema` (trim defaults and bounds) so
//! the Axum owner rejects exactly the payloads the TypeScript schema rejected.
//! No SQL, no authority and no clock live here; the caller owns the serializable
//! unit and the command ledger.
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};

pub const CATEGORIES: &[&str] = &[
    "it",
    "engineering",
    "maintenance",
    "facilities",
    "housekeeping",
    "people",
    "finance",
    "purchasing",
    "operations",
    "sales",
];
pub const KINDS: &[&str] = &["service", "equipment", "purchase"];
pub const IMPACTS: &[&str] = &["normal", "urgent", "critical"];
pub const EDITABLE: &[&str] = &["draft", "returned"];
pub const TERMINAL: &[&str] = &["closed", "cancelled", "rejected"];

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveItem {
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub quantity: String,
    #[serde(default = "each")]
    pub unit: String,
    #[serde(default)]
    pub estimated_cost: String,
}
fn each() -> String {
    "each".into()
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveEmployeeRequestInput {
    pub kind: String,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub location: String,
    #[serde(default = "default_impact")]
    pub impact: String,
    #[serde(default)]
    pub branch_id: Option<String>,
    #[serde(default)]
    pub department_id: Option<String>,
    #[serde(default)]
    pub needed_date: String,
    #[serde(default)]
    pub currency: String,
    #[serde(default)]
    pub items: Vec<SaveItem>,
    #[serde(default)]
    pub parent_request_id: Option<String>,
    #[serde(default = "one")]
    pub expected_version: i64,
}

/// Decision actions the act path routes to the decide arm.
pub const DECISION_ACTIONS: &[&str] = &["approve", "return", "reject"];

/// One employee-request action (`POST .../requests/{id}/actions` body).
/// Field-for-field the composition act input; composition executes it.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActEmployeeRequestInput {
    pub action: String,
    #[serde(default)]
    pub expected_version: i64,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub asset_reference: String,
    #[serde(default)]
    pub assignee_user_id: Option<String>,
    #[serde(default)]
    pub team_id: Option<String>,
    #[serde(default)]
    pub purchase_order_id: Option<String>,
    #[serde(default, rename = "override")]
    pub override_decision: bool,
    #[serde(default)]
    pub approver_user_id: Option<String>,
    #[serde(default)]
    pub attachment_set_ids: Vec<String>,
}

impl ActEmployeeRequestInput {
    /// Department-override decision arm: approve/reject with override set.
    pub fn with_override(action: &str, expected_version: i64, note: &str) -> Self {
        Self {
            action: action.to_owned(),
            expected_version,
            note: note.to_owned(),
            override_decision: true,
            ..Self::default()
        }
    }
}

fn default_category() -> String {
    "it".into()
}
fn default_impact() -> String {
    "normal".into()
}
fn one() -> i64 {
    1
}

/// Trimmed and category-resolved payload the owner writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidatedSave {
    pub kind: String,
    pub category: String,
    pub title: String,
    pub description: String,
    pub location: String,
    pub impact: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub needed_date: Option<String>,
    pub currency: String,
    pub items: Vec<SaveItem>,
    pub items_json: String,
    pub parent_request_id: Option<String>,
    pub expected_version: i64,
}

/// Zod-shaped canonical command input used for the command fingerprint.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveEmployeeRequestWire {
    pub kind: String,
    pub category: String,
    pub title: String,
    pub description: String,
    pub location: String,
    pub impact: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub needed_date: String,
    pub currency: String,
    pub items: Vec<SaveItem>,
    pub parent_request_id: Option<String>,
    pub expected_version: i64,
}

impl ValidatedSave {
    pub fn wire(&self) -> SaveEmployeeRequestWire {
        SaveEmployeeRequestWire {
            kind: self.kind.clone(),
            category: self.category.clone(),
            title: self.title.clone(),
            description: self.description.clone(),
            location: self.location.clone(),
            impact: self.impact.clone(),
            branch_id: self.branch_id.clone(),
            department_id: self.department_id.clone(),
            needed_date: self.needed_date.clone().unwrap_or_default(),
            currency: self.currency.clone(),
            items: self.items.clone(),
            parent_request_id: self.parent_request_id.clone(),
            expected_version: self.expected_version,
        }
    }
}

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

fn bounded(value: &str, max: usize) -> bool {
    value.chars().count() <= max
}

fn valid_quantity(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    !whole.is_empty()
        && whole.chars().count() <= 9
        && whole.bytes().all(|b| b.is_ascii_digit())
        && fraction.is_none_or(|f| {
            !f.is_empty() && f.chars().count() <= 3 && f.bytes().all(|b| b.is_ascii_digit())
        })
}

fn valid_cost(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    !whole.is_empty()
        && whole.chars().count() <= 12
        && whole.bytes().all(|b| b.is_ascii_digit())
        && fraction.is_none_or(|f| {
            !f.is_empty() && f.chars().count() <= 2 && f.bytes().all(|b| b.is_ascii_digit())
        })
}

fn valid_date(value: &str) -> bool {
    let chars: Vec<char> = value.chars().collect();
    chars.len() == 10
        && chars[4] == '-'
        && chars[7] == '-'
        && chars
            .iter()
            .enumerate()
            .all(|(index, c)| matches!(index, 4 | 7) || c.is_ascii_digit())
        && {
            let month: u32 = value[5..7].parse().unwrap_or(0);
            let day: u32 = value[8..10].parse().unwrap_or(0);
            (1..=12).contains(&month) && (1..=31).contains(&day)
        }
}

fn optional_id(value: Option<String>, max: usize) -> Result<Option<String>, BusinessError> {
    value
        .map(|value| {
            if value.is_empty() || !bounded(&value, max) {
                Err(invalid(
                    "REQUEST_INVALID",
                    "Provide a valid request reference.",
                ))
            } else {
                Ok(value)
            }
        })
        .transpose()
}

/// Exact retained schema validation with zod's trim/transform order.
pub fn validate(input: SaveEmployeeRequestInput) -> Result<ValidatedSave, BusinessError> {
    if !KINDS.contains(&input.kind.as_str()) {
        return Err(invalid("REQUEST_INVALID", "Choose a request type."));
    }
    if !CATEGORIES.contains(&input.category.as_str()) {
        return Err(invalid("REQUEST_INVALID", "Choose a request category."));
    }
    if !IMPACTS.contains(&input.impact.as_str()) {
        return Err(invalid("REQUEST_INVALID", "Choose a request impact."));
    }
    let title = input.title.trim().to_owned();
    if !bounded(&title, 200) {
        return Err(invalid("REQUEST_INVALID", "Shorten the request title."));
    }
    let description = input.description.trim().to_owned();
    if !bounded(&description, 10_000) {
        return Err(invalid(
            "REQUEST_INVALID",
            "Shorten the request description.",
        ));
    }
    let location = input.location.trim().to_owned();
    if !bounded(&location, 300) {
        return Err(invalid("REQUEST_INVALID", "Shorten the request location."));
    }
    let needed_date = input.needed_date.trim().to_owned();
    if !needed_date.is_empty() && !valid_date(&needed_date) {
        return Err(invalid(
            "REQUEST_INVALID",
            "Provide a valid needed date.",
        ));
    }
    let currency = input.currency.trim().to_owned();
    if !currency.is_empty()
        && (currency.chars().count() != 3
            || !currency
                .bytes()
                .all(|byte| byte.is_ascii_uppercase()))
    {
        return Err(invalid("REQUEST_INVALID", "Use a three-letter currency."));
    }
    if input.items.len() > 20 {
        return Err(invalid("REQUEST_INVALID", "Use at most 20 items."));
    }
    let mut items = Vec::with_capacity(input.items.len());
    for item in input.items {
        let description = item.description.trim().to_owned();
        if !bounded(&description, 500) {
            return Err(invalid("REQUEST_INVALID", "Shorten an item description."));
        }
        let unit = item.unit.trim().to_owned();
        if unit.is_empty() || unit.chars().count() > 30 {
            return Err(invalid("REQUEST_INVALID", "Use a valid item unit."));
        }
        let quantity = item.quantity.trim().to_owned();
        if !valid_quantity(&quantity) {
            return Err(invalid("REQUEST_INVALID", "Use a valid item quantity."));
        }
        let estimated_cost = item.estimated_cost.trim().to_owned();
        if !valid_cost(&estimated_cost) {
            return Err(invalid("REQUEST_INVALID", "Use a valid estimated cost."));
        }
        items.push(SaveItem {
            description,
            quantity,
            unit,
            estimated_cost,
        });
    }
    if input.expected_version < 1 || input.expected_version > 9_007_199_254_740_991 {
        return Err(invalid("REQUEST_INVALID", "Provide a valid expected version."));
    }
    let category = match input.kind.as_str() {
        "equipment" => "operations".to_owned(),
        "purchase" => "purchasing".to_owned(),
        _ => input.category,
    };
    Ok(ValidatedSave {
        kind: input.kind,
        category,
        title,
        description,
        location,
        impact: input.impact,
        branch_id: optional_id(input.branch_id, 200)?,
        department_id: optional_id(input.department_id, 200)?,
        needed_date: (!needed_date.is_empty()).then_some(needed_date),
        currency,
        items: items.clone(),
        items_json: serde_json::to_string(&items)
            .map_err(|_| invalid("REQUEST_INVALID", "Provide valid request items."))?,
        parent_request_id: optional_id(input.parent_request_id, 180)?,
        expected_version: input.expected_version,
    })
}

pub fn editable(state: &str) -> bool {
    EDITABLE.contains(&state)
}
pub fn terminal(state: &str) -> bool {
    TERMINAL.contains(&state)
}
pub fn record_id(key: &str) -> String {
    format!("request-{key}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(kind: &str) -> SaveEmployeeRequestInput {
        SaveEmployeeRequestInput {
            kind: kind.into(),
            category: "it".into(),
            title: "  Laptop  ".into(),
            description: "  Replacement  ".into(),
            location: "  Office  ".into(),
            impact: "normal".into(),
            branch_id: None,
            department_id: None,
            needed_date: String::new(),
            currency: String::new(),
            items: vec![],
            parent_request_id: None,
            expected_version: 1,
        }
    }

    #[test]
    fn trims_fields_and_maps_kind_categories() {
        let service = validate(input("service")).unwrap();
        assert_eq!(service.title, "Laptop");
        assert_eq!(service.category, "it");
        assert!(service.needed_date.is_none());
        let equipment = validate(input("equipment")).unwrap();
        assert_eq!(equipment.category, "operations");
        let purchase = validate(input("purchase")).unwrap();
        assert_eq!(purchase.category, "purchasing");
    }

    #[test]
    fn enforces_item_and_currency_bounds() {
        let mut item = input("purchase");
        item.currency = "thb".into();
        assert!(validate(item).is_err());
        let mut item = input("purchase");
        item.items = vec![SaveItem {
            description: "Laptop".into(),
            quantity: "1.000".into(),
            unit: "each".into(),
            estimated_cost: "25.00".into(),
        }];
        let saved = validate(item).unwrap();
        assert_eq!(
            saved.items_json,
            r#"[{"description":"Laptop","quantity":"1.000","unit":"each","estimatedCost":"25.00"}]"#
        );
        let mut item = input("purchase");
        item.items = vec![SaveItem {
            quantity: "0.0001".into(),
            unit: "each".into(),
            ..SaveItem::default()
        }];
        assert!(validate(item).is_err());
        let mut item = input("purchase");
        item.needed_date = "2026-02-30".into();
        assert!(validate(item).is_ok());
        let mut item = input("purchase");
        item.needed_date = "30-02-2026".into();
        assert!(validate(item).is_err());
        let mut item = input("purchase");
        item.needed_date = "2026-1\u{00e9}-10".into();
        assert!(validate(item).is_err());
        let mut item = input("purchase");
        item.needed_date = "\u{1f600}026-11-10".into();
        assert!(validate(item).is_err());
    }

    #[test]
    fn text_bounds_count_unicode_scalars() {
        let mut at_limit = input("service");
        at_limit.title = "ก".repeat(200);
        at_limit.description = "😀".repeat(10_000);
        assert!(validate(at_limit).is_ok());
        let mut long_title = input("service");
        long_title.title = "😀".repeat(201);
        assert!(validate(long_title).is_err());
        let mut long_description = input("service");
        long_description.description = "ก".repeat(10_001);
        assert!(validate(long_description).is_err());
    }

    #[test]
    fn rejects_unknown_fields_and_bad_versions() {
        assert!(
            serde_json::from_str::<SaveEmployeeRequestInput>(
                r#"{"kind":"service","unknown":true}"#
            )
            .is_err()
        );
        let mut item = input("service");
        item.expected_version = 0;
        assert!(validate(item).is_err());
    }

    #[test]
    fn override_act_shape_matches_the_wire() {
        let act = ActEmployeeRequestInput::with_override("approve", 3, "Covering");
        assert_eq!(act.action, "approve");
        assert!(act.override_decision);
        let wire = serde_json::to_value(&act).unwrap();
        assert_eq!(wire["override"], true);
        assert_eq!(wire["expectedVersion"], 3);
        let parsed: ActEmployeeRequestInput =
            serde_json::from_value(serde_json::json!({"action":"reject","override":true})).unwrap();
        assert!(parsed.override_decision);
        assert_eq!(DECISION_ACTIONS, &["approve", "return", "reject"]);
    }
}
