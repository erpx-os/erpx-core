//! Pure domain facts for the Manufacturing production subtrees:
//! `initial-physical-stock/[[...path]]` and `posting-setup/[...path]`.
//!
//! Only the route-local decisions of the retained handlers live here:
//! the initial-stock selection query rules, the five count actions, the
//! two master kinds, and the accounting-profile input extraction (with
//! the retained review-then-create fallback). Owner schemas for the
//! count, master, existing-mapping and finance-prerequisite commands,
//! session/scope resolution and every SQL statement stay behind the
//! composition backend ports in `adapters::production_subtrees_http`.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeSet;

/// Retained initial-stock missing-route error.
pub fn initial_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Manufacturing initial physical stock route not found.",
    )
}

/// Retained posting-setup missing-route error.
pub fn posting_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Manufacturing setup action not found.",
    )
}

/// Selection query rejected (record GET with a query, unknown or repeated
/// keys, empty values, or a non-ISO count date).
pub fn selection_invalid() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Use one exact warehouse, product and count date selection.",
    )
}

/// Flow GET received a selection query.
pub fn flow_query_invalid() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "The record Flow does not accept a selection query.",
    )
}

/// Neither the review nor the create profile schema accepted the body.
pub fn profile_invalid() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_ACCOUNTING_REQUEST_INVALID",
        "Review the accounting profile details.",
    )
}

/// One exact initial-stock workspace selection. Every field is optional
/// in the retained schema; the record form (`countId`) travels in the
/// path instead of this struct.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Selection {
    pub warehouse_id: Option<String>,
    pub product_id: Option<String>,
    pub count_date: Option<String>,
}

fn is_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if ![0, 1, 2, 3, 5, 6, 8, 9]
        .iter()
        .all(|&at| bytes[at].is_ascii_digit())
    {
        return false;
    }
    let number = |start: usize, len: usize| value[start..start + len].parse::<u32>().ok();
    let (Some(year), Some(month), Some(day)) = (number(0, 4), number(5, 2), number(8, 2)) else {
        return false;
    };
    if !(1..=12).contains(&month) {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if leap {
                29
            } else {
                28
            }
        }
    };
    (1..=days).contains(&day)
}

/// Parse the retained selection rules over decoded query pairs: only
/// `warehouseId`/`productId`/`countDate`, each at most once, non-empty,
/// with an ISO `countDate`. Unknown/repeated/empty/invalid pairs fail.
pub fn parse_selection(pairs: &[(String, String)]) -> Result<Selection, BusinessError> {
    let mut selection = Selection::default();
    for (key, value) in pairs {
        let slot = match key.as_str() {
            "warehouseId" => &mut selection.warehouse_id,
            "productId" => &mut selection.product_id,
            "countDate" => &mut selection.count_date,
            _ => return Err(selection_invalid()),
        };
        if slot.is_some() || value.is_empty() {
            return Err(selection_invalid());
        }
        if key == "countDate" && !is_iso_date(value) {
            return Err(selection_invalid());
        }
        *slot = Some(value.clone());
    }
    Ok(selection)
}

/// The five retained initial-stock actions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CountAction {
    Submit,
    Approve,
    Post,
    Reject,
    Cancel,
}

impl CountAction {
    pub fn parse(segment: &str) -> Option<Self> {
        Some(match segment {
            "submit" => Self::Submit,
            "approve" => Self::Approve,
            "post" => Self::Post,
            "reject" => Self::Reject,
            "cancel" => Self::Cancel,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Submit => "submit",
            Self::Approve => "approve",
            Self::Post => "post",
            Self::Reject => "reject",
            Self::Cancel => "cancel",
        }
    }
}

/// The two create-only master kinds under the initial-stock transport.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MasterKind {
    Products,
    Warehouses,
}

impl MasterKind {
    pub fn parse(segment: &str) -> Option<Self> {
        Some(match segment {
            "products" => Self::Products,
            "warehouses" => Self::Warehouses,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Products => "products",
            Self::Warehouses => "warehouses",
        }
    }
}

fn keys(value: &Value) -> Option<BTreeSet<&str>> {
    value
        .as_object()
        .map(|object| object.keys().map(String::as_str).collect())
}

fn exact_keys(value: &Value, expected: &[&str]) -> bool {
    keys(value).is_some_and(|found| {
        found.len() == expected.len() && expected.iter().all(|key| found.contains(key))
    })
}

fn context_key(body: &Value) -> bool {
    // Retained outer schemas are strict `{contextKey, input}` with a
    // 64-char lowercase-hex context key.
    exact_keys(body, &["contextKey", "input"])
        && body["contextKey"].as_str().is_some_and(|key| {
            key.len() == 64
                && key
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        })
}

const CREATE_FIELDS: [&str; 6] = [
    "chartId",
    "inventoryAccountId",
    "wipAccountId",
    "laborAccountId",
    "overheadAccountId",
    "scrapAccountId",
];

fn create_input(body: &Value) -> Option<Value> {
    if !context_key(body) {
        return None;
    }
    let input = &body["input"];
    if !exact_keys(input, &CREATE_FIELDS) {
        return None;
    }
    if !CREATE_FIELDS
        .iter()
        .all(|field| input[field].as_str().is_some_and(|value| !value.is_empty()))
    {
        return None;
    }
    Some(input.clone())
}

fn review_input(body: &Value) -> Option<Value> {
    if !context_key(body) {
        return None;
    }
    let input = &body["input"];
    if !exact_keys(input, &["expectedVersion", "action", "reason"]) {
        return None;
    }
    let version_ok = input["expectedVersion"]
        .as_i64()
        .is_some_and(|value| value > 0 && input["expectedVersion"].as_u64().is_some());
    let action_ok = matches!(
        input["action"].as_str(),
        Some("approve" | "reject" | "retire")
    );
    let reason_ok = input["reason"].as_str().is_some_and(|reason| {
        let trimmed = reason.trim();
        (3..=3000).contains(&trimmed.chars().count())
    });
    (version_ok && action_ok && reason_ok).then(|| input.clone())
}

/// Extract the profile `input` exactly as the retained route does: for a
/// review (`profiles/{id}/decide`) the decision schema is tried first and
/// the create schema is the fallback; for a create only the create schema
/// runs. `None` becomes the retained 422 in the adapter.
pub fn profile_input(body: &Value, review: bool) -> Option<Value> {
    if review {
        if let Some(input) = review_input(body) {
            return Some(input);
        }
    }
    create_input(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn selection_accepts_exact_optional_fields() {
        assert_eq!(parse_selection(&[]).unwrap(), Selection::default());
        let selection = parse_selection(&pairs(&[
            ("warehouseId", "wh-1"),
            ("productId", "prod-1"),
            ("countDate", "2024-02-29"),
        ]))
        .unwrap();
        assert_eq!(selection.warehouse_id.as_deref(), Some("wh-1"));
        assert_eq!(selection.product_id.as_deref(), Some("prod-1"));
        assert_eq!(selection.count_date.as_deref(), Some("2024-02-29"));
    }

    #[test]
    fn selection_rejects_unknown_repeated_empty_and_bad_dates() {
        for bad in [
            pairs(&[("countId", "c-1")]),
            pairs(&[("warehouseId", "wh-1"), ("warehouseId", "wh-2")]),
            pairs(&[("warehouseId", "")]),
            pairs(&[("countDate", "2026-13-01")]),
            pairs(&[("countDate", "2025-02-29")]),
            pairs(&[("countDate", "2026-1-01")]),
            pairs(&[("countDate", "2026-01-01T00:00:00Z")]),
        ] {
            let error = parse_selection(&bad).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED", "{bad:?}");
            assert_eq!(
                error.message,
                "Use one exact warehouse, product and count date selection."
            );
        }
    }

    #[test]
    fn actions_and_master_kinds_are_exact() {
        for (segment, action) in [
            ("submit", CountAction::Submit),
            ("approve", CountAction::Approve),
            ("post", CountAction::Post),
            ("reject", CountAction::Reject),
            ("cancel", CountAction::Cancel),
        ] {
            assert_eq!(CountAction::parse(segment), Some(action));
            assert_eq!(action.as_str(), segment);
        }
        assert_eq!(CountAction::parse("update"), None);
        assert_eq!(CountAction::parse("flow"), None);
        assert_eq!(MasterKind::parse("products"), Some(MasterKind::Products));
        assert_eq!(
            MasterKind::parse("warehouses"),
            Some(MasterKind::Warehouses)
        );
        assert_eq!(MasterKind::parse("flow"), None);
        assert_eq!(MasterKind::Products.as_str(), "products");
    }

    fn key() -> String {
        "a".repeat(64)
    }

    #[test]
    fn create_profile_input_requires_exact_strict_shape() {
        let body = json!({
            "contextKey": key(),
            "input": {
                "chartId": "chart-1", "inventoryAccountId": "inv", "wipAccountId": "wip",
                "laborAccountId": "labor", "overheadAccountId": "overhead", "scrapAccountId": "scrap"
            }
        });
        assert_eq!(profile_input(&body, false), Some(body["input"].clone()));
        let mut extra = body.clone();
        extra["input"]["extra"] = json!("x");
        assert_eq!(profile_input(&extra, false), None);
        let mut empty = body.clone();
        empty["input"]["chartId"] = json!("");
        assert_eq!(profile_input(&empty, false), None);
        let mut outer = body.clone();
        outer["extra"] = json!(1);
        assert_eq!(profile_input(&outer, false), None);
        let mut bad_key = body.clone();
        bad_key["contextKey"] = json!("A".repeat(64));
        assert_eq!(profile_input(&bad_key, false), None);
    }

    #[test]
    fn review_profile_input_wins_then_create_falls_back() {
        let review = json!({
            "contextKey": key(),
            "input": {"expectedVersion": 2, "action": "approve", "reason": "Independent review"}
        });
        assert_eq!(profile_input(&review, true), Some(review["input"].clone()));
        // The retained fallback: a create-shaped body on the decide path
        // still yields its input (the route then reviews by path id).
        let create = json!({
            "contextKey": key(),
            "input": {
                "chartId": "chart-1", "inventoryAccountId": "inv", "wipAccountId": "wip",
                "laborAccountId": "labor", "overheadAccountId": "overhead", "scrapAccountId": "scrap"
            }
        });
        assert_eq!(profile_input(&create, true), Some(create["input"].clone()));
        // Create path never tries the review schema.
        assert_eq!(profile_input(&review, false), None);
        let mut bad = review.clone();
        bad["input"]["reason"] = json!("no");
        bad["input"]["expectedVersion"] = json!(0);
        assert_eq!(profile_input(&bad, true), None);
        let mut float_version = review.clone();
        float_version["input"]["expectedVersion"] = json!(1.5);
        assert_eq!(profile_input(&float_version, true), None);
    }
}
