//! Pure response types, request validation and invariants for native lane 17.
//!
//! This module owns no SQL and no I/O. It admits one of seven closed owner-local
//! read kinds (four landed-cost reads, two replenishment reads and the
//! count-scoped lot-line read), bounds every
//! caller value, and fixes the response shape that the owner-local axum route
//! returns. Nothing here grants authority; the caller's Holding/company context
//! is carried by headers and checked against the row scope on the application side.

use erpx_platform_runtime_server::public::http_support::serde_json::Value;
use erpx_platform_shared_server::public::BusinessError;

/// Owner-local native route mounted by composition.
pub const READ_PATH: &str = "/api/v1/holdings/{holding_slug}/inventory/native-lane-17/read";

/// The closed owner-local read kinds: landed-cost reads, the replenishment
/// reads (reorder policies and service spares) and the count-scoped lot lines.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LaneReadKind {
    /// `scopedCost`: one cost in the caller's company/branch.
    LandedCostScoped,
    /// `landedCostsForOrder`: costs joined to a purchase order in scope.
    LandedCostsForOrder,
    /// `landedCostOptions` moved-stock blocker probe.
    LandedCostMovedStock,
    /// `landedCostWork` open-cost rows in scope.
    LandedCostWorkRows,
    /// `listInventoryReorderPolicies`: company/branch scoped policy rows.
    ReorderPolicies,
    /// `availableServiceSpares`: company/branch scoped lot spares.
    ServiceSpares,
    /// `countLotLines`: count-scoped lot lines with a balance snapshot.
    CountLotLines,
}

impl LaneReadKind {
    pub const ALL: [Self; 7] = [
        Self::LandedCostScoped,
        Self::LandedCostsForOrder,
        Self::LandedCostMovedStock,
        Self::LandedCostWorkRows,
        Self::ReorderPolicies,
        Self::ServiceSpares,
        Self::CountLotLines,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::LandedCostScoped => "landed_cost_scoped",
            Self::LandedCostsForOrder => "landed_costs_for_order",
            Self::LandedCostMovedStock => "landed_cost_moved_stock",
            Self::LandedCostWorkRows => "landed_cost_work_rows",
            Self::ReorderPolicies => "reorder_policies",
            Self::ServiceSpares => "service_spares",
            Self::CountLotLines => "count_lot_lines",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == value)
    }

    /// Number of values the retained TS read binds into the owner statement.
    pub fn value_count(self) -> usize {
        match self {
            Self::LandedCostScoped => 4,
            Self::LandedCostsForOrder => 4,
            Self::LandedCostMovedStock => 3,
            Self::LandedCostWorkRows => 3,
            Self::ReorderPolicies => 3,
            Self::ServiceSpares => 2,
            Self::CountLotLines => 2,
        }
    }

    /// Position of the company id among the caller values, when the retained
    /// statement already carries a company predicate. The moved-stock probe and
    /// the count-lot-line read are order/count-scoped in the TS source, so the
    /// native route adds its own company witness instead of trusting an absent
    /// caller company value.
    pub fn company_value_index(self) -> Option<usize> {
        match self {
            Self::LandedCostScoped | Self::LandedCostsForOrder => Some(1),
            Self::LandedCostWorkRows | Self::ReorderPolicies | Self::ServiceSpares => Some(0),
            Self::LandedCostMovedStock | Self::CountLotLines => None,
        }
    }

    /// Whether the owner must append its own company witness to the statement.
    pub fn needs_company_witness(self) -> bool {
        self.company_value_index().is_none()
    }

    pub fn branch_value_indexes(self) -> &'static [usize] {
        match self {
            Self::LandedCostScoped | Self::LandedCostsForOrder => &[2, 3],
            Self::LandedCostWorkRows | Self::ReorderPolicies => &[1, 2],
            Self::ServiceSpares => &[1],
            Self::LandedCostMovedStock | Self::CountLotLines => &[],
        }
    }
}

/// A bounded, already-authorized read request. The native app owns the SQL and
/// the projection; this struct is the entire wire contract.
#[derive(Clone, Debug)]
pub struct LaneReadRequest {
    pub company: String,
    pub branch: Option<String>,
    pub kind: LaneReadKind,
    pub values: Vec<Value>,
}

/// Fixed owner response: only an array of row objects is ever returned.
#[derive(Clone, Debug, serde::Serialize)]
pub struct LaneReadResponse {
    pub rows: Vec<Value>,
}

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

pub fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// A caller value is a bounded scalar or an explicit null (branch scope).
fn valid_value(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Bool(_) => true,
        Value::Number(number) => number.as_i64().is_some(),
        // Values are always bound parameters, never SQL text. A bounded scalar
        // is enough here; identity-shaped values are checked against the header.
        Value::String(text) => !text.is_empty() && text.chars().count() <= 200,
        Value::Array(_) | Value::Object(_) => false,
    }
}

impl LaneReadRequest {
    /// Fail-closed validation before any SQL is chosen or bound.
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_id(&self.company) {
            return Err(invalid(
                "INVENTORY_LANE17_COMPANY_INVALID",
                "Use one bounded Company context.",
            ));
        }
        if self.values.len() != self.kind.value_count() || !self.values.iter().all(valid_value) {
            return Err(invalid(
                "INVENTORY_LANE17_VALUES_INVALID",
                "Use the bounded native Inventory read values.",
            ));
        }
        if let Some(index) = self.kind.company_value_index()
            && self.values[index].as_str() != Some(self.company.as_str()) {
                return Err(invalid(
                    "INVENTORY_LANE17_SCOPE_INVALID",
                    "The read Company differs from the request Company.",
                ));
            }
        if let Some(branch) = &self.branch {
            if !valid_id(branch) {
                return Err(invalid(
                    "INVENTORY_LANE17_SCOPE_INVALID",
                    "The read branch differs from the actor branch.",
                ));
            }
            for index in self.kind.branch_value_indexes() {
                if self.values[*index].as_str() != Some(branch.as_str()) {
                    return Err(invalid(
                        "INVENTORY_LANE17_SCOPE_INVALID",
                        "The read branch differs from the actor branch.",
                    ));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serde_json::json;

    #[test]
    fn read_kinds_are_a_closed_allow_list() {
        for kind in LaneReadKind::ALL {
            assert_eq!(LaneReadKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(LaneReadKind::parse("landed_cost_write"), None);
        assert_eq!(LaneReadKind::parse(""), None);
    }

    #[test]
    fn company_context_must_match_the_bound_company_value() {
        let request = LaneReadRequest {
            company: "company-1".into(),
            branch: None,
            kind: LaneReadKind::LandedCostScoped,
            values: vec![
                json!("cost-1"),
                json!("company-1"),
                json!(null),
                json!(null),
            ],
        };
        assert!(request.validate().is_ok());
        let changed = LaneReadRequest {
            company: "company-2".into(),
            ..request
        };
        assert_eq!(
            changed.validate().unwrap_err().code,
            "INVENTORY_LANE17_SCOPE_INVALID"
        );
    }

    #[test]
    fn caller_values_are_bounded_scalars() {
        let base = LaneReadRequest {
            company: "company-1".into(),
            branch: None,
            kind: LaneReadKind::LandedCostsForOrder,
            values: vec![
                json!("order-1"),
                json!("company-1"),
                json!(null),
                json!(null),
            ],
        };
        assert!(base.validate().is_ok());
        for bad in [
            vec![json!("order-1"), json!("company-1"), json!(null)],
            vec![json!(["x"]), json!("company-1"), json!(null), json!(null)],
            vec![
                json!("order-1"),
                json!("company-1"),
                json!({"x": 1}),
                json!(null),
            ],
            vec![
                json!("x".repeat(201)),
                json!("company-1"),
                json!(null),
                json!(null),
            ],
        ] {
            assert_eq!(
                LaneReadRequest {
                    values: bad,
                    ..base.clone()
                }
                .validate()
                .unwrap_err()
                .code,
                "INVENTORY_LANE17_VALUES_INVALID"
            );
        }
    }

    #[test]
    fn replenishment_reads_are_company_scoped_without_a_witness() {
        for kind in [LaneReadKind::ReorderPolicies, LaneReadKind::ServiceSpares] {
            assert!(!kind.needs_company_witness());
            assert_eq!(kind.company_value_index(), Some(0));
        }
        assert_eq!(LaneReadKind::ReorderPolicies.value_count(), 3);
        assert_eq!(LaneReadKind::ServiceSpares.value_count(), 2);
        let request = LaneReadRequest {
            company: "company-1".into(),
            branch: None,
            kind: LaneReadKind::ReorderPolicies,
            values: vec![json!("company-1"), json!("branch-1"), json!("branch-1")],
        };
        assert!(request.validate().is_ok());
        assert_eq!(
            LaneReadRequest {
                company: "company-2".into(),
                ..request
            }
            .validate()
            .unwrap_err()
            .code,
            "INVENTORY_LANE17_SCOPE_INVALID"
        );
    }

    #[test]
    fn branch_scoped_actor_values_must_match_the_actor_branch() {
        let scoped = LaneReadRequest {
            company: "company-1".into(),
            branch: Some("branch-1".into()),
            kind: LaneReadKind::LandedCostScoped,
            values: vec![
                json!("cost-1"),
                json!("company-1"),
                json!(null),
                json!(null),
            ],
        };
        assert_eq!(
            scoped.validate().unwrap_err().code,
            "INVENTORY_LANE17_SCOPE_INVALID"
        );
        let matched = LaneReadRequest {
            values: vec![
                json!("cost-1"),
                json!("company-1"),
                json!("branch-1"),
                json!("branch-1"),
            ],
            ..scoped
        };
        assert!(matched.validate().is_ok());
    }

    #[test]
    fn order_scoped_reads_need_an_owner_company_witness() {
        for kind in [
            LaneReadKind::LandedCostMovedStock,
            LaneReadKind::CountLotLines,
        ] {
            assert!(kind.needs_company_witness());
        }
        for kind in LaneReadKind::ALL {
            if !matches!(
                kind,
                LaneReadKind::LandedCostMovedStock | LaneReadKind::CountLotLines
            ) {
                assert!(!kind.needs_company_witness());
            }
        }
        assert_eq!(LaneReadKind::CountLotLines.value_count(), 2);
    }
}
