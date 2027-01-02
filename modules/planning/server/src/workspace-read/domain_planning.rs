//! Native Planning workspace facts.
//!
//! The workspace is a bounded owner read over planning scenarios,
//! recommendations, production resources, resource-calendar overrides and
//! active planning allocations. It does not calculate a new scenario, reserve
//! capacity, release a recommendation or create a manufacturing order. Current
//! IAM authority, the Holding transaction and the selected Company/branch are
//! supplied by composition; this module enforces the read policy and every
//! source fact before presentation.
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeSet;

pub const MAX_SCENARIOS: usize = 200;
pub const MAX_RECOMMENDATIONS: usize = 200;
pub const MAX_RESOURCES: usize = 200;
pub const MAX_CALENDAR: usize = 500;
pub const MAX_ALLOCATIONS: usize = 5_000;
pub const MAX_SHORTAGES_PER_SCENARIO: usize = 1_000;
pub const MAX_TOTAL_SHORTAGES: usize = 20_000;
pub const MAX_CONTEXT_ROWS: usize = 1_000;
pub const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlanningActor {
    pub user_id: String,
    pub company_id: CompanyId,
    pub branch_id: Option<RecordId>,
    pub department_id: Option<RecordId>,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    pub expires_at: i64,
}

impl PlanningActor {
    fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    fn has_module(&self) -> bool {
        self.modules.iter().any(|value| value == "planning")
    }

    fn require_current_module(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        if !self.has_module() {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PLANNING_MODULE_FORBIDDEN",
                "Your current role cannot access Planning.",
            ));
        }
        self.require_current_context(now)
    }

    pub fn require_current_context(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        if self.expires_at <= 0 || now.get() >= self.expires_at {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your selected work context changed. Review the current workspace and role.",
            ));
        }
        Ok(())
    }

    pub fn require_read(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        if !self.has("records.read") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PLANNING_PERMISSION_REQUIRED",
                "Your selected role does not grant Planning read access.",
            ));
        }
        self.require_current_module(now)
    }

    /// The retained Planning command policy checks `records.write` and the
    /// `planning` module only; review permission is a separate decision.
    pub fn require_write(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        if !self.has("records.write") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PLANNING_PERMISSION_REQUIRED",
                "Your selected role does not grant Planning write access.",
            ));
        }
        self.require_current_module(now)
    }

    pub fn require_review(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        if !self.has("records.review") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PLANNING_REVIEW_REQUIRED",
                "Your selected role does not grant Planning review access.",
            ));
        }
        self.require_write(now)
    }

    pub fn in_scope(&self, company_id: &str, branch_id: Option<&str>) -> bool {
        self.company_id.as_str() == company_id
            && self
                .branch_id
                .as_ref()
                .is_none_or(|branch| Some(branch.as_str()) == branch_id)
    }

    /// Bounded actor/authority snapshot stored with each receipt so a replay
    /// cannot silently cross Company, branch or department scope.
    pub fn authority_json(&self) -> String {
        json!({
            "userId": self.user_id,
            "companyId": self.company_id.as_str(),
            "branchId": self.branch_id.as_ref().map(RecordId::as_str),
            "departmentId": self.department_id.as_ref().map(RecordId::as_str),
            "permissions": self.permissions,
            "modules": self.modules,
            "expiresAt": self.expires_at,
        })
        .to_string()
    }
}

pub fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PLANNING_SOURCE_INVALID",
        "The current planning workspace source is invalid.",
    )
}

pub(crate) fn limit_exceeded() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PLANNING_WORKSPACE_LIMIT",
        "This planning workspace exceeds its bounded read.",
    )
}

pub fn scenario_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PLANNING_SCENARIO_NOT_FOUND",
        "Planning scenario not found.",
    )
}

pub fn recommendation_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PLANNING_RECOMMENDATION_NOT_FOUND",
        "Planning recommendation not found.",
    )
}

pub fn scenario_id_invalid() -> BusinessError {
    BusinessError::invalid(
        "PLANNING_REQUEST_INVALID",
        "Use a bounded Planning scenario id.",
    )
}

pub fn recommendation_id_invalid() -> BusinessError {
    BusinessError::invalid(
        "PLANNING_REQUEST_INVALID",
        "Use a bounded Planning recommendation id.",
    )
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanningShortage {
    pub product_id: String,
    pub required_milli: i64,
    pub available_milli: i64,
    pub incoming_milli: i64,
    pub shortage_milli: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanningDemandSource {
    pub id: String,
    pub version: i64,
    pub quantity_milli: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanningIncomingSupply {
    pub id: String,
    pub version: i64,
    pub product_id: String,
    pub quantity_milli: i64,
    pub due_date: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanningStock {
    pub product_id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanningContextAllocation {
    pub resource_id: String,
    pub work_date: String,
    pub minutes: i64,
    pub resource_version: i64,
    pub calendar_version: i64,
    pub available_minutes: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanningContextOperation {
    pub id: String,
    pub name: String,
    pub resource_id: String,
    pub required_minutes: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanningComparison {
    pub scenario_id: String,
    pub source_version: i64,
    pub shortage_delta_milli: i64,
    pub required_minutes_delta: i64,
    pub feasible_date: String,
    pub current_feasible_date: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct PlanningContext {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub demand_source: Option<PlanningDemandSource>,
    pub incoming_supply: Vec<PlanningIncomingSupply>,
    pub stock: Vec<PlanningStock>,
    pub allocations: Vec<PlanningContextAllocation>,
    pub operations: Vec<PlanningContextOperation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capacity_basis: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comparison_scenario_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comparison: Option<PlanningComparison>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlanningScenario {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub warehouse_id: String,
    pub specification_id: String,
    pub specification_version: i64,
    pub demand_quantity_milli: i64,
    pub due_date: String,
    pub capacity_minutes: i64,
    pub status: String,
    pub created_by: String,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub shortages: Vec<PlanningShortage>,
    pub context: PlanningContext,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlanningRecommendation {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub scenario_id: String,
    pub scenario_version: i64,
    pub recommended_quantity_milli: i64,
    pub required_minutes: i64,
    pub feasible_date: String,
    pub status: String,
    pub created_by: String,
    pub reviewed_by: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlanningResource {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub code: String,
    pub name: String,
    pub daily_minutes: i64,
    pub work_weekdays: Vec<i64>,
    pub status: String,
    pub version: i64,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlanningCalendarDay {
    pub resource_id: String,
    pub work_date: String,
    pub available_minutes: i64,
    pub reason: String,
    pub version: i64,
    pub updated_by: String,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlanningAllocation {
    pub id: String,
    pub scenario_id: String,
    pub resource_id: String,
    pub work_date: String,
    pub minutes: i64,
    pub created_by: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlanningWorkspace {
    pub scenarios: Vec<PlanningScenario>,
    pub recommendations: Vec<PlanningRecommendation>,
    pub resources: Vec<PlanningResource>,
    pub calendar: Vec<PlanningCalendarDay>,
    pub allocations: Vec<PlanningAllocation>,
}

pub fn identifier(value: &str) -> bool {
    RecordId::new(value).is_ok()
}

/// ECMAScript `String.prototype.trim` edge whitespace: White_Space plus
/// Line_Terminator, including U+FEFF. Rust `str::trim` additionally strips
/// U+0085 (White_Space in Unicode but not trimmed by the TypeScript
/// `text` validator) and keeps U+FEFF, so the exact set is spelled out.
pub(crate) fn js_trim(value: &str) -> &str {
    value.trim_matches(|character| {
        matches!(character,
            '\u{0009}'..='\u{000d}'
                | '\u{0020}'
                | '\u{00a0}'
                | '\u{1680}'
                | '\u{2000}'..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}')
    })
}

pub(crate) fn text(value: &str, maximum: usize) -> bool {
    let chars = value.chars().count();
    chars >= 1
        && value.len() <= maximum
        && js_trim(value) == value
        && !value.chars().any(char::is_control)
}

pub(crate) fn nonnegative(value: i64) -> bool {
    (0..=MAX_SAFE_INTEGER).contains(&value)
}

pub(crate) fn positive(value: i64) -> bool {
    (1..=MAX_SAFE_INTEGER).contains(&value)
}

pub(crate) fn signed(value: i64) -> bool {
    (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&value)
}

pub(crate) fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    value.chars().count() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
}

fn valid_scenario_status(value: &str) -> bool {
    matches!(value, "calculated" | "released" | "cancelled")
}

fn valid_recommendation_status(value: &str) -> bool {
    matches!(value, "proposed" | "approved" | "rejected")
}

fn valid_resource_status(value: &str) -> bool {
    matches!(value, "active" | "archived")
}

fn valid_weekday(value: i64) -> bool {
    (0..=6).contains(&value)
}

pub(crate) fn valid_shortage(shortage: &PlanningShortage) -> bool {
    identifier(&shortage.product_id)
        && nonnegative(shortage.required_milli)
        && nonnegative(shortage.available_milli)
        && nonnegative(shortage.incoming_milli)
        && nonnegative(shortage.shortage_milli)
        && shortage.shortage_milli
            == (shortage.required_milli - shortage.available_milli - shortage.incoming_milli).max(0)
}

fn valid_context(context: &PlanningContext) -> bool {
    context.incoming_supply.len() <= MAX_CONTEXT_ROWS
        && context.stock.len() <= MAX_CONTEXT_ROWS
        && context.allocations.len() <= MAX_CONTEXT_ROWS
        && context.operations.len() <= 50
        && context.demand_source.as_ref().is_none_or(|source| {
            identifier(&source.id) && positive(source.version) && positive(source.quantity_milli)
        })
        && context.incoming_supply.iter().all(|source| {
            identifier(&source.id)
                && positive(source.version)
                && identifier(&source.product_id)
                && nonnegative(source.quantity_milli)
                && valid_date(&source.due_date)
        })
        && context
            .stock
            .iter()
            .all(|stock| identifier(&stock.product_id) && nonnegative(stock.version))
        && context.allocations.iter().all(|allocation| {
            identifier(&allocation.resource_id)
                && valid_date(&allocation.work_date)
                && positive(allocation.minutes)
                && positive(allocation.resource_version)
                && nonnegative(allocation.calendar_version)
                && (0..=1_440).contains(&allocation.available_minutes)
        })
        && context.operations.iter().all(|operation| {
            identifier(&operation.id)
                && text(&operation.name, 160)
                && identifier(&operation.resource_id)
                && nonnegative(operation.required_minutes)
        })
        && context.start_date.as_deref().is_none_or(valid_date)
        && context
            .capacity_basis
            .as_deref()
            .is_none_or(|basis| text(basis, 80))
        && context
            .comparison_scenario_id
            .as_deref()
            .is_none_or(identifier)
        && match (&context.comparison_scenario_id, &context.comparison) {
            (Some(id), Some(comparison)) => id == &comparison.scenario_id,
            _ => true,
        }
        && context.comparison.as_ref().is_none_or(|comparison| {
            identifier(&comparison.scenario_id)
                && positive(comparison.source_version)
                && signed(comparison.shortage_delta_milli)
                && signed(comparison.required_minutes_delta)
                && valid_date(&comparison.feasible_date)
                && valid_date(&comparison.current_feasible_date)
        })
}

fn valid_scenario(scenario: &PlanningScenario, company: &CompanyId) -> bool {
    identifier(&scenario.id)
        && scenario.company_id == company.as_str()
        && identifier(&scenario.branch_id)
        && identifier(&scenario.warehouse_id)
        && identifier(&scenario.specification_id)
        && positive(scenario.specification_version)
        && positive(scenario.demand_quantity_milli)
        && valid_date(&scenario.due_date)
        && nonnegative(scenario.capacity_minutes)
        && valid_scenario_status(&scenario.status)
        && identifier(&scenario.created_by)
        && positive(scenario.version)
        && nonnegative(scenario.created_at)
        && nonnegative(scenario.updated_at)
        && scenario.updated_at >= scenario.created_at
        && scenario.shortages.len() <= MAX_SHORTAGES_PER_SCENARIO
        && scenario.shortages.iter().all(valid_shortage)
        && valid_context(&scenario.context)
}

fn valid_recommendation_row(recommendation: &PlanningRecommendation, company: &CompanyId) -> bool {
    identifier(&recommendation.id)
        && recommendation.company_id == company.as_str()
        && positive(recommendation.scenario_version)
        && positive(recommendation.recommended_quantity_milli)
        && nonnegative(recommendation.required_minutes)
        && valid_date(&recommendation.feasible_date)
        && valid_recommendation_status(&recommendation.status)
        && identifier(&recommendation.created_by)
        && match recommendation.status.as_str() {
            "proposed" => recommendation.reviewed_by.is_none(),
            "approved" => recommendation
                .reviewed_by
                .as_deref()
                .is_some_and(|reviewer| {
                    identifier(reviewer) && reviewer != recommendation.created_by
                }),
            // A planner may cancel their own unreleased scenario, which marks
            // its proposed recommendation rejected with that same actor.
            "rejected" => recommendation
                .reviewed_by
                .as_deref()
                .is_some_and(identifier),
            _ => false,
        }
        && positive(recommendation.version)
        && nonnegative(recommendation.created_at)
        && nonnegative(recommendation.updated_at)
        && recommendation.updated_at >= recommendation.created_at
}

fn valid_recommendation(
    recommendation: &PlanningRecommendation,
    scenario: &PlanningScenario,
    company: &CompanyId,
) -> bool {
    valid_recommendation_row(recommendation, company)
        && recommendation.company_id == scenario.company_id
        && recommendation.branch_id == scenario.branch_id
        && recommendation.scenario_id == scenario.id
}

pub fn validate_recommendation_row(
    actor: &PlanningActor,
    recommendation: &PlanningRecommendation,
) -> Result<(), BusinessError> {
    if !valid_recommendation_row(recommendation, &actor.company_id) {
        return Err(source_invalid());
    }
    if actor
        .branch_id
        .as_ref()
        .is_some_and(|branch| recommendation.branch_id != branch.as_str())
    {
        return Err(source_invalid());
    }
    Ok(())
}

fn valid_resource(resource: &PlanningResource, company: &CompanyId) -> bool {
    let mut weekdays = BTreeSet::new();
    identifier(&resource.id)
        && resource.company_id == company.as_str()
        && identifier(&resource.branch_id)
        && text(&resource.code, 64)
        && text(&resource.name, 160)
        && (0..=1_440).contains(&resource.daily_minutes)
        && (1..=7).contains(&resource.work_weekdays.len())
        && resource
            .work_weekdays
            .iter()
            .all(|day| valid_weekday(*day) && weekdays.insert(*day))
        && valid_resource_status(&resource.status)
        && positive(resource.version)
        && identifier(&resource.created_by)
        && nonnegative(resource.created_at)
        && nonnegative(resource.updated_at)
        && resource.updated_at >= resource.created_at
}

fn valid_calendar(day: &PlanningCalendarDay) -> bool {
    identifier(&day.resource_id)
        && valid_date(&day.work_date)
        && (0..=1_440).contains(&day.available_minutes)
        && text(&day.reason, 3_000)
        && positive(day.version)
        && identifier(&day.updated_by)
        && nonnegative(day.updated_at)
}

fn valid_allocation(allocation: &PlanningAllocation) -> bool {
    identifier(&allocation.id)
        && identifier(&allocation.scenario_id)
        && identifier(&allocation.resource_id)
        && valid_date(&allocation.work_date)
        && positive(allocation.minutes)
        && identifier(&allocation.created_by)
        && nonnegative(allocation.created_at)
}

pub fn validate_workspace(
    actor: &PlanningActor,
    workspace: PlanningWorkspace,
) -> Result<PlanningWorkspace, BusinessError> {
    if workspace.scenarios.len() > MAX_SCENARIOS
        || workspace.recommendations.len() > MAX_RECOMMENDATIONS
        || workspace.resources.len() > MAX_RESOURCES
        || workspace.calendar.len() > MAX_CALENDAR
        || workspace.allocations.len() > MAX_ALLOCATIONS
    {
        return Err(limit_exceeded());
    }

    let mut scenario_ids = BTreeSet::new();
    let mut total_shortages = 0usize;
    for scenario in &workspace.scenarios {
        if scenario.shortages.len() > MAX_SHORTAGES_PER_SCENARIO {
            return Err(limit_exceeded());
        }
        if !valid_scenario(scenario, &actor.company_id) || !scenario_ids.insert(scenario.id.clone())
        {
            return Err(source_invalid());
        }
        total_shortages += scenario.shortages.len();
        if total_shortages > MAX_TOTAL_SHORTAGES {
            return Err(limit_exceeded());
        }
        if actor
            .branch_id
            .as_ref()
            .is_some_and(|branch| scenario.branch_id != branch.as_str())
        {
            return Err(source_invalid());
        }
    }

    let mut recommendation_ids = BTreeSet::new();
    let mut recommended_scenarios = BTreeSet::new();
    for recommendation in &workspace.recommendations {
        let scenario = workspace
            .scenarios
            .iter()
            .find(|scenario| scenario.id == recommendation.scenario_id)
            .ok_or_else(source_invalid)?;
        if !valid_recommendation(recommendation, scenario, &actor.company_id)
            || !recommendation_ids.insert(recommendation.id.clone())
            || !recommended_scenarios.insert(recommendation.scenario_id.clone())
        {
            return Err(source_invalid());
        }
    }

    let mut resource_ids = BTreeSet::new();
    for resource in &workspace.resources {
        if !valid_resource(resource, &actor.company_id)
            || !resource_ids.insert(resource.id.clone())
            || actor
                .branch_id
                .as_ref()
                .is_some_and(|branch| resource.branch_id != branch.as_str())
        {
            return Err(source_invalid());
        }
    }

    let mut calendar_keys = BTreeSet::new();
    for day in &workspace.calendar {
        if !valid_calendar(day)
            || !resource_ids.contains(&day.resource_id)
            || !calendar_keys.insert((day.resource_id.clone(), day.work_date.clone()))
        {
            return Err(source_invalid());
        }
    }

    let mut allocation_ids = BTreeSet::new();
    for allocation in &workspace.allocations {
        if !valid_allocation(allocation)
            || !allocation_ids.insert(allocation.id.clone())
            || !scenario_ids.contains(&allocation.scenario_id)
            || !resource_ids.contains(&allocation.resource_id)
        {
            return Err(source_invalid());
        }
    }

    Ok(workspace)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_bounds_use_chars_min_and_bytes_max() {
        assert!(text(&"ก".repeat(53), 160));
        assert!(!text(&"ก".repeat(54), 160));
        assert!(text(&"😀".repeat(16), 64));
        assert!(!text(&"😀".repeat(17), 64));
        assert!(!text("", 160));
        assert!(!text("\u{feff}CELL", 160));
        assert!(!text("Assembly cell\u{00a0}", 160));
        assert!(!text("Assembly\u{0007}cell", 160));
        assert!(text(&"ก".repeat(1_000), 3_000));
        assert!(!text(&"ก".repeat(1_001), 3_000));
    }

    #[test]
    fn context_comparison_ids_must_agree() {
        let comparison = PlanningComparison {
            scenario_id: "plan-1".to_owned(),
            source_version: 1,
            shortage_delta_milli: 0,
            required_minutes_delta: 0,
            feasible_date: "2026-11-20".to_owned(),
            current_feasible_date: "2026-11-22".to_owned(),
        };
        let agreed = PlanningContext {
            comparison_scenario_id: Some("plan-1".to_owned()),
            comparison: Some(comparison.clone()),
            ..PlanningContext::default()
        };
        assert!(valid_context(&agreed));
        let mismatched = PlanningContext {
            comparison_scenario_id: Some("plan-2".to_owned()),
            ..agreed.clone()
        };
        assert!(!valid_context(&mismatched));
        assert!(valid_context(&PlanningContext::default()));
        assert!(valid_context(&PlanningContext {
            comparison: Some(comparison.clone()),
            ..PlanningContext::default()
        }));
        assert!(valid_context(&PlanningContext {
            comparison_scenario_id: Some("plan-1".to_owned()),
            ..PlanningContext::default()
        }));
        let legacy_invalid = PlanningContext {
            comparison: Some(PlanningComparison {
                source_version: 0,
                ..comparison
            }),
            ..PlanningContext::default()
        };
        assert!(!valid_context(&legacy_invalid));
    }

    #[test]
    fn date_bounds_count_unicode_scalars() {
        assert!(valid_date("2026-01-31"));
        assert!(!valid_date("2026-1-31"));
        assert!(!valid_date(&"ก".repeat(10)));
        assert!(!valid_date("2026-01-0é"));
        assert!(!valid_date("é026-01-01"));
        assert!(!valid_date("2026-é1-01"));
    }
}
