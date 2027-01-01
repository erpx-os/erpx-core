use std::collections::BTreeMap;
use std::fmt;

pub const PLAN_IDS: [&str; 3] = ["infrastructure", "standard", "priority"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CatalogError {
    Invalid(String),
    Conflict(String),
    Unavailable(String),
    Forbidden,
    NotFound,
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(message) | Self::Conflict(message) | Self::Unavailable(message) => {
                write!(f, "{message}")
            }
            Self::Forbidden => write!(f, "The signed-in account cannot manage catalog plans."),
            Self::NotFound => write!(f, "The billing workspace was not found."),
        }
    }
}

impl std::error::Error for CatalogError {}

pub fn retryable(error: &CatalogError) -> bool {
    matches!(error, CatalogError::Unavailable(_))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogPlan {
    pub id: String,
    pub revision: i64,
    pub name: String,
    pub support_satang: i64,
    pub effective_month: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogWorkspace {
    pub plans: Vec<CatalogPlan>,
    pub account_version: Option<i64>,
    pub can_manage: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviseInput {
    pub expected_version: i64,
    pub reason: String,
    pub plan_id: String,
    pub support_satang: i64,
    pub plan_revision: i64,
}

pub fn latest_revision(plans: &[CatalogPlan], plan_id: &str) -> Option<i64> {
    plans
        .iter()
        .filter(|plan| plan.id == plan_id)
        .map(|plan| plan.revision)
        .max()
}

pub fn latest_plans(plans: &[CatalogPlan]) -> Vec<CatalogPlan> {
    let mut latest: BTreeMap<String, CatalogPlan> = BTreeMap::new();
    for plan in plans {
        let entry = latest.entry(plan.id.clone());
        match entry {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(plan.clone());
            }
            std::collections::btree_map::Entry::Occupied(mut slot) => {
                if plan.revision > slot.get().revision {
                    slot.insert(plan.clone());
                }
            }
        }
    }
    latest.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plans::revise::{revise_body, revise_key};
    use erpx_client::wire::valid_command_key;
    use serde_json::Value;

    fn input() -> ReviseInput {
        ReviseInput {
            expected_version: 3,
            reason: "Independent reviewed plan revision".to_owned(),
            plan_id: "priority".to_owned(),
            support_satang: 180_000,
            plan_revision: 1,
        }
    }

    fn plan(id: &str, revision: i64, support_satang: i64) -> CatalogPlan {
        CatalogPlan {
            id: id.to_owned(),
            revision,
            name: id.to_owned(),
            support_satang,
            effective_month: "2026-01".to_owned(),
        }
    }

    #[test]
    fn revise_body_matches_native_contract() {
        let body: Value = serde_json::from_str(&revise_body(&input()).unwrap()).unwrap();
        assert_eq!(body["version"], 3);
        assert_eq!(body["planId"], "priority");
        assert_eq!(body["supportSatang"], 180_000);
        assert_eq!(body["planRevision"], 1);
    }

    #[test]
    fn revise_rejects_infrastructure_support_and_short_reason() {
        let mut bad = input();
        bad.plan_id = "infrastructure".into();
        bad.support_satang = 100;
        assert!(matches!(revise_body(&bad), Err(CatalogError::Conflict(_))));
        let mut short = input();
        short.reason = "no".into();
        assert!(matches!(revise_body(&short), Err(CatalogError::Invalid(_))));
        let mut stale = input();
        stale.plan_revision = 0;
        assert!(matches!(revise_body(&stale), Err(CatalogError::Invalid(_))));
    }

    #[test]
    fn revise_reason_matches_server_trim_and_controls() {
        let mut bom_short = input();
        bom_short.reason = "\u{feff}ab".into();
        assert!(matches!(
            revise_body(&bom_short),
            Err(CatalogError::Invalid(_))
        ));
        let mut bom_limit = input();
        bom_limit.reason = format!("\u{feff}{}", "a".repeat(1000));
        assert!(revise_body(&bom_limit).is_ok());
        let mut carriage = input();
        carriage.reason = "abc\rdef".into();
        assert!(revise_body(&carriage).is_ok());
    }

    #[test]
    fn revise_key_is_deterministic_and_valid() {
        let first = revise_key(&input());
        assert_eq!(first, revise_key(&input()));
        assert!(valid_command_key(&first));
    }

    #[test]
    fn latest_plans_keep_highest_revision_per_plan() {
        let plans = vec![
            plan("priority", 1, 150_000),
            plan("priority", 2, 180_000),
            plan("standard", 1, 90_000),
        ];
        let latest = latest_plans(&plans);
        assert_eq!(latest.len(), 2);
        assert_eq!(latest_revision(&plans, "priority"), Some(2));
        assert_eq!(latest_revision(&plans, "missing"), None);
    }

    #[test]
    fn latest_plans_orders_by_id_and_keeps_first_on_revision_tie() {
        let plans = vec![
            plan("standard", 1, 90_000),
            plan("priority", 2, 180_000),
            plan("priority", 2, 111_111),
            plan("priority", 1, 150_000),
            plan("infrastructure", 1, 0),
        ];
        assert_eq!(
            latest_plans(&plans),
            vec![
                plan("infrastructure", 1, 0),
                plan("priority", 2, 180_000),
                plan("standard", 1, 90_000),
            ]
        );
    }
}
