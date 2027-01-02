use std::collections::HashSet;
use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::legal_wire::scoped_headers;
use erpx_client::wire::{error_message, escape, valid_command_key};
use erpx_client::{Context, ContextIdentity, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    pub id: String,
    pub name: String,
    pub mode: String,
    pub output_product_id: String,
    pub batch_quantity_milli: i64,
    pub expected_yield_bps: i64,
    pub state: String,
    pub version: i64,
    pub line_count: usize,
    pub operation_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scenario {
    pub id: String,
    pub specification_id: String,
    pub specification_version: i64,
    pub demand_quantity_milli: i64,
    pub due_date: String,
    pub capacity_minutes: i64,
    pub state: String,
    pub version: i64,
    pub shortage_count: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Access {
    pub read: bool,
    pub write: bool,
    pub review: bool,
    pub role: Option<String>,
}

impl Access {
    pub fn none() -> Self {
        Self::default()
    }

    pub fn can_write(&self) -> bool {
        self.write
    }

    pub fn can_review(&self) -> bool {
        self.review
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleOption {
    pub assignment_id: String,
    pub assignment_version: i64,
    pub label: String,
    pub role: String,
    pub href: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleChoices {
    pub company_id: String,
    pub revision: i64,
    pub selected_id: Option<String>,
    pub selected_version: Option<i64>,
    pub valid: bool,
    pub options: Vec<WorkRoleOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleSelected {
    pub assignment_id: String,
    pub revision: i64,
    pub href: String,
    pub company_id: String,
}

fn work_role_id_ok(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 128
}

fn work_role_href_ok(value: &str) -> bool {
    !value.is_empty()
        && value.starts_with('/')
        && !value.starts_with("//")
        && value.chars().all(|ch| ch != ' ' && !ch.is_control())
}

pub fn work_role_visible(choices: &WorkRoleChoices, company_id: &str) -> Vec<WorkRoleOption> {
    if !work_role_id_ok(company_id) || choices.company_id != company_id || choices.revision < 0 {
        return Vec::new();
    }
    choices
        .options
        .iter()
        .filter(|option| {
            work_role_id_ok(&option.assignment_id)
                && (1..=9_007_199_254_740_991).contains(&option.assignment_version)
                && !option.label.trim().is_empty()
                && work_role_href_ok(&option.href)
        })
        .cloned()
        .collect()
}

pub fn work_role_none_visible(
    value: Option<&Result<WorkRoleChoices, ManufacturingError>>,
    company_id: &str,
) -> bool {
    match value {
        Some(Ok(choices)) => work_role_visible(choices, company_id).is_empty(),
        Some(Err(ManufacturingError::Forbidden | ManufacturingError::NotFound)) => true,
        _ => false,
    }
}

pub fn work_role_pick_valid(
    choices: &WorkRoleChoices,
    company_id: &str,
    assignment_id: &str,
    assignment_version: i64,
    revision: i64,
) -> bool {
    revision == choices.revision
        && work_role_visible(choices, company_id).iter().any(|option| {
            option.assignment_id == assignment_id
                && option.assignment_version == assignment_version
        })
}

pub fn work_role_selected_href(choices: &WorkRoleChoices, company_id: &str) -> Option<String> {
    if !choices.valid {
        return None;
    }
    let selected_id = choices.selected_id.as_deref()?;
    let selected_version = choices.selected_version?;
    work_role_visible(choices, company_id)
        .iter()
        .find(|option| {
            option.assignment_id == selected_id
                && option.assignment_version == selected_version
        })
        .map(|option| option.href.clone())
}

fn work_role_select_input_ok(
    company_id: &str,
    assignment_id: &str,
    assignment_version: i64,
    revision: i64,
) -> bool {
    work_role_id_ok(company_id)
        && work_role_id_ok(assignment_id)
        && (1..=9_007_199_254_740_991).contains(&assignment_version)
        && (0..9_007_199_254_740_991).contains(&revision)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductEntryChoice {
    pub product_id: String,
    pub href: String,
    pub holding_slug: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductEntryHolding {
    pub holding_slug: String,
    pub origin: String,
}

fn entry_slug_ok(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() || first.is_ascii_digit() => {}
        _ => return false,
    }
    chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-')
}

fn entry_origin(value: &str) -> Option<String> {
    let rest = value.get(8..).filter(|_| {
        value
            .get(..8)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
    })?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let pathname = rest.get(authority.len()..).unwrap_or_default();
    if authority.is_empty()
        || authority.contains('@')
        || rest.contains('?')
        || rest.contains('#')
        || !matches!(pathname, "" | "/")
    {
        return None;
    }
    Some(format!("https://{authority}"))
}

pub fn direct_product_entry_href(
    host: &str,
    choices: &[ProductEntryChoice],
    holding: Option<&ProductEntryHolding>,
) -> Option<String> {
    if host.is_empty()
        || matches!(
            host,
            "apps" | "admin" | "account" | "booking" | "portal" | "legal-portal" | "forms"
        )
    {
        return None;
    }
    let [choice] = choices else {
        return None;
    };
    if choice.product_id != host || !entry_slug_ok(&choice.holding_slug) {
        return None;
    }
    let expected_origin = match holding {
        Some(holding) => {
            if !entry_slug_ok(&holding.holding_slug)
                || holding.holding_slug != choice.holding_slug
            {
                return None;
            }
            Some(entry_origin(&holding.origin)?)
        }
        None => None,
    };
    let href = &choice.href;
    if href.is_empty()
        || href.chars().count() > 4096
        || href.starts_with("//")
        || href
            .chars()
            .any(|ch| ch.is_whitespace() || ch == '\\' || ch.is_control() || ch == '\u{7f}')
    {
        return None;
    }
    if let Some(path) = href.strip_prefix('/') {
        let path = path.split(['?', '#']).next().unwrap_or_default();
        if path.is_empty() {
            return None;
        }
        return Some(href.clone());
    }
    if let Some(rest) = href.get(8..).filter(|_| {
        href.get(..8)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
    }) {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if authority.is_empty() || authority.contains('@') {
            return None;
        }
        if let Some(expected) = &expected_origin {
            if !format!("https://{authority}").eq_ignore_ascii_case(expected) {
                return None;
            }
        }
        return Some(href.clone());
    }
    let head = href.split(['/', '?', '#']).next().unwrap_or_default();
    if head.contains(':') || expected_origin.is_some() || head.is_empty() {
        return None;
    }
    Some(href.clone())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecPage {
    pub items: Vec<Spec>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecDetailLine {
    pub product_id: String,
    pub quantity_milli: i64,
    pub substitution_group: Option<String>,
    pub ordinal: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecDetailOperation {
    pub id: String,
    pub resource_id: String,
    pub resource_name: String,
    pub name: String,
    pub setup_minutes: i64,
    pub run_minutes_per_batch: i64,
    pub ordinal: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecDetail {
    pub specification_id: String,
    pub lines: Vec<SpecDetailLine>,
    pub operations: Vec<SpecDetailOperation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenarioShortage {
    pub product_id: String,
    pub required_milli: i64,
    pub available_milli: i64,
    pub incoming_milli: i64,
    pub shortage_milli: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenarioComparison {
    pub scenario_id: String,
    pub source_version: i64,
    pub shortage_delta_milli: i64,
    pub required_minutes_delta: i64,
    pub feasible_date: String,
    pub current_feasible_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenarioDetail {
    pub scenario_id: String,
    pub shortages: Vec<ScenarioShortage>,
    pub comparison: Option<ScenarioComparison>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenarioPage {
    pub items: Vec<Scenario>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecLine {
    pub product_id: String,
    pub quantity: String,
    pub substitution_group: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecOp {
    pub resource_id: String,
    pub name: String,
    pub setup_minutes: i64,
    pub run_minutes_per_batch: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateSpec {
    pub name: String,
    pub mode: String,
    pub output_product_id: String,
    pub batch_quantity: String,
    pub expected_yield_bps: i64,
    pub lines: Vec<SpecLine>,
    pub operations: Vec<SpecOp>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecCommand {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalculateScenario {
    pub warehouse_id: String,
    pub specification_id: String,
    pub specification_version: i64,
    pub demand_quantity: String,
    pub due_date: String,
    pub start_date: Option<String>,
    pub capacity_minutes: i64,
    pub comparison_scenario_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalculateCommand {
    pub id: String,
    pub recommendation_id: String,
    pub status: String,
    pub version: i64,
    pub feasible_date: String,
    pub required_minutes: i64,
    pub shortage_count: usize,
    pub comparison: Option<ScenarioComparison>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenarioCommand {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resource {
    pub id: String,
    pub branch_id: String,
    pub code: String,
    pub name: String,
    pub daily_minutes: i64,
    pub work_weekdays: Vec<i64>,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarDay {
    pub resource_id: String,
    pub work_date: String,
    pub available_minutes: i64,
    pub reason: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourcePage {
    pub items: Vec<Resource>,
    pub calendar: Vec<CalendarDay>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceInput {
    pub branch_id: String,
    pub code: String,
    pub name: String,
    pub daily_minutes: i64,
    pub work_weekdays: Vec<i64>,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveCalendar {
    pub resource_version: i64,
    pub expected_version: i64,
    pub work_date: String,
    pub available_minutes: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceCommand {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarCommand {
    pub id: String,
    pub work_date: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recommendation {
    pub id: String,
    pub scenario_id: String,
    pub scenario_version: i64,
    pub recommended_quantity_milli: i64,
    pub required_minutes: i64,
    pub feasible_date: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecommendationPage {
    pub items: Vec<Recommendation>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecommendationCommand {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub order_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventDetail {
    pub labor_minutes: Option<i64>,
    pub machine_minutes: Option<i64>,
    pub output_quantity: Option<String>,
    pub scrap_quantity: Option<String>,
    pub labor_cost: Option<String>,
    pub overhead_cost: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderEvent {
    pub id: String,
    pub order_id: String,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub status: String,
    pub created_at: i64,
    pub detail: EventDetail,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderEventPage {
    pub items: Vec<OrderEvent>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub id: String,
    pub specification_id: String,
    pub specification_version: i64,
    pub specification_name: String,
    pub planned_quantity_milli: i64,
    pub status: String,
    pub version: i64,
    pub warehouse_id: String,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderPage {
    pub items: Vec<Order>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderDetail {
    pub order: Order,
    pub events: Vec<OrderEvent>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderCommand {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialAllocation {
    pub product_id: String,
    pub lot_id: String,
    pub quantity: String,
    pub balance_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputAllocation {
    pub quantity: String,
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub expiry_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportOrder {
    pub output_quantity: String,
    pub scrap_quantity: String,
    pub labor_cost: String,
    pub overhead_cost: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompleteOperation {
    pub operation_id: String,
    pub labor_minutes: i64,
    pub machine_minutes: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingChart {
    pub id: String,
    pub name: String,
    pub base_currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingAccount {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub control_kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingConfig {
    pub chart_id: String,
    pub currency: String,
    pub receivable_account_id: String,
    pub payable_account_id: String,
    pub revenue_account_id: String,
    pub inventory_account_id: String,
    pub clearing_account_id: String,
    pub cogs_account_id: String,
    pub input_tax_account_id: String,
    pub output_tax_account_id: String,
    pub cash_account_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingDefaults {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingView {
    pub company_id: String,
    pub available: bool,
    pub configured: Option<bool>,
    pub version: Option<i64>,
    pub can_configure: bool,
    pub context_key: Option<String>,
    pub configuration: Option<PostingConfig>,
    pub charts: Vec<PostingChart>,
    pub accounts: Vec<PostingAccount>,
    pub expected_sales_defaults: Option<PostingDefaults>,
    pub requires_approved_defaults: bool,
    pub unsupported_existing_mapping: bool,
    pub unavailable_reason: Option<String>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingInput {
    pub company_id: String,
    pub context_key: String,
    pub chart_id: String,
    pub currency: String,
    pub reason: String,
    pub receivable_account_id: String,
    pub payable_account_id: String,
    pub revenue_account_id: String,
    pub inventory_account_id: String,
    pub clearing_account_id: String,
    pub cogs_account_id: String,
    pub input_tax_account_id: String,
    pub output_tax_account_id: String,
    pub cash_account_id: String,
    pub expected_sales_defaults: Option<PostingDefaults>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingCommand {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepPeriod {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepRate {
    pub id: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub confirmed_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepView {
    pub company_id: String,
    pub available: bool,
    pub configured: Option<bool>,
    pub functional_currency: String,
    pub context_key: Option<String>,
    pub unavailable_reason: Option<String>,
    pub unsupported_existing_mapping: bool,
    pub can_create_chart: bool,
    pub can_create_account: bool,
    pub can_create_period: bool,
    pub can_confirm_rate: bool,
    pub charts: Vec<PostingChart>,
    pub accounts: Vec<PostingAccount>,
    pub periods: Vec<PrepPeriod>,
    pub rates: Vec<PrepRate>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileAccount {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub control_kind: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub currency: String,
    pub chart_id: String,
    pub inventory_account_id: String,
    pub wip_account_id: String,
    pub labor_account_id: String,
    pub overhead_account_id: String,
    pub scrap_account_id: String,
    pub can_approve: bool,
    pub can_reject: bool,
    pub can_retire: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileView {
    pub company_id: String,
    pub available: bool,
    pub context_key: Option<String>,
    pub can_prepare: bool,
    pub unsupported_existing_mapping: bool,
    pub currency: Option<String>,
    pub chart_id: Option<String>,
    pub unavailable_reason: Option<String>,
    pub charts: Vec<PostingChart>,
    pub accounts: Vec<ProfileAccount>,
    pub profiles: Vec<Profile>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExistingPreview {
    pub id: String,
    pub code: String,
    pub name: String,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExistingSales {
    pub chart_id: String,
    pub currency: String,
    pub receivable_account_id: String,
    pub revenue_account_id: String,
    pub output_tax_account_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExistingView {
    pub company_id: String,
    pub available: bool,
    pub schema_available: bool,
    pub configured: Option<bool>,
    pub confirmed: Option<bool>,
    pub version: Option<i64>,
    pub can_confirm: bool,
    pub context_key: Option<String>,
    pub configuration: Option<PostingConfig>,
    pub preview_chart: Option<PostingChart>,
    pub preview_accounts: Vec<ExistingPreview>,
    pub effective_sales: Option<ExistingSales>,
    pub expected_sales_defaults: Option<PostingDefaults>,
    pub unavailable_reason: Option<String>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepChartInput {
    pub company_id: String,
    pub context_key: String,
    pub name: String,
    pub base_currency: String,
    pub accounting_basis: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepAccountInput {
    pub company_id: String,
    pub context_key: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub is_control: bool,
    pub control_kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepPeriodInput {
    pub company_id: String,
    pub context_key: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepRateInput {
    pub company_id: String,
    pub context_key: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepProfileInput {
    pub company_id: String,
    pub context_key: String,
    pub chart_id: String,
    pub inventory_account_id: String,
    pub wip_account_id: String,
    pub labor_account_id: String,
    pub overhead_account_id: String,
    pub scrap_account_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepDecisionInput {
    pub company_id: String,
    pub context_key: String,
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExistingConfirmInput {
    pub company_id: String,
    pub context_key: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepChartReceipt {
    pub id: String,
    pub company_id: String,
    pub name: String,
    pub base_currency: String,
    pub accounting_basis: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepAccountReceipt {
    pub id: String,
    pub company_id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub is_control: bool,
    pub control_kind: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepPeriodReceipt {
    pub id: String,
    pub company_id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepRateReceipt {
    pub id: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub confirmed_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepCommand {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InitialSelection {
    pub warehouse_id: Option<String>,
    pub product_id: Option<String>,
    pub count_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialReadiness {
    pub schema_available: bool,
    pub posting_configured: bool,
    pub variance_account_available: bool,
    pub posting_period_available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialWarehouse {
    pub id: String,
    pub name: String,
    pub branch_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialBranch {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialProduct {
    pub id: String,
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub tracking_mode: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialLot {
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub manufactured_date: Option<String>,
    pub expiry_date: Option<String>,
    pub counted_quantity: String,
    pub unit_cost: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialDecision {
    pub action: String,
    pub reason: Option<String>,
    pub actor_name: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialRecord {
    pub id: String,
    pub number: String,
    pub status: String,
    pub version: i64,
    pub count_date: String,
    pub reason: String,
    pub warehouse_id: String,
    pub warehouse_name: String,
    pub product_id: String,
    pub sku: String,
    pub product_name: String,
    pub unit: String,
    pub tracking_mode: String,
    pub counted_quantity: String,
    pub counted_value: String,
    pub unit_cost: Option<String>,
    pub lots: Vec<InitialLot>,
    pub journal_id: Option<String>,
    pub can_submit: bool,
    pub can_approve: bool,
    pub can_post: bool,
    pub can_reject: bool,
    pub can_cancel: bool,
    pub decisions: Vec<InitialDecision>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialView {
    pub company_id: String,
    pub available: bool,
    pub currency: Option<String>,
    pub document_currency: Option<String>,
    pub context_key: Option<String>,
    pub unavailable_reason: Option<String>,
    pub can_prepare: bool,
    pub can_create_warehouse: bool,
    pub can_create_product: bool,
    pub selection: InitialSelection,
    pub readiness: InitialReadiness,
    pub warehouses: Vec<InitialWarehouse>,
    pub branches: Vec<InitialBranch>,
    pub products: Vec<InitialProduct>,
    pub record: Option<InitialRecord>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialAllocation {
    pub lot_id: Option<String>,
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub manufactured_date: String,
    pub expiry_date: String,
    pub counted_quantity: String,
    pub unit_cost: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialLine {
    pub product_id: String,
    pub counted_quantity: String,
    pub unit_cost: Option<String>,
    pub allocations: Vec<InitialAllocation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepareInitial {
    pub warehouse_id: String,
    pub count_date: String,
    pub reason: String,
    pub lines: Vec<InitialLine>,
    pub context_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialReceipt {
    pub id: String,
    pub status: Option<String>,
    pub version: i64,
    pub journal_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MasterWarehouse {
    pub code: String,
    pub name: String,
    pub branch_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MasterProduct {
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub price: String,
    pub tracking_mode: String,
    pub tax_bps: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialFlowStep {
    pub key: String,
    pub action: String,
    pub primary_name: Option<String>,
    pub blocker: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialFlow {
    pub kind: String,
    pub record_id: String,
    pub record_version: i64,
    pub version: i64,
    pub can_act: bool,
    pub can_manage: bool,
    pub blocker: Option<String>,
    pub steps: Vec<InitialFlowStep>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowAssign {
    pub step_key: String,
    pub user_id: String,
    pub expected_version: i64,
    pub record_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManufacturingError {
    Unauthorized,
    Forbidden,
    NotFound,
    Unavailable(String),
    Invalid(String),
    Conflict(String),
}

impl fmt::Display for ManufacturingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ManufacturingError::Unauthorized => write!(f, "unauthorized"),
            ManufacturingError::Forbidden => write!(f, "forbidden"),
            ManufacturingError::NotFound => write!(f, "not found"),
            ManufacturingError::Unavailable(message) => write!(f, "unavailable: {message}"),
            ManufacturingError::Invalid(message) => write!(f, "invalid request: {message}"),
            ManufacturingError::Conflict(message) => write!(f, "conflict: {message}"),
        }
    }
}

impl std::error::Error for ManufacturingError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ManufacturingError>> + Send + 'a>>;

pub trait ManufacturingPort: Send + Sync {
    fn access<'a>(&'a self) -> Fut<'a, Access> {
        Box::pin(async { Ok(Access::none()) })
    }

    fn work_role_choices<'a>(&'a self, _company_id: &'a str) -> Fut<'a, WorkRoleChoices> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work role choices are unavailable here".to_owned(),
            ))
        })
    }

    fn select_work_role<'a>(
        &'a self,
        _company_id: &'a str,
        _assignment_id: &'a str,
        _assignment_version: i64,
        _revision: i64,
    ) -> Fut<'a, WorkRoleSelected> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work role selection is unavailable here".to_owned(),
            ))
        })
    }

    fn product_entry_choices<'a>(&'a self) -> Fut<'a, Vec<ProductEntryChoice>> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "product entry read is unavailable here".to_owned(),
            ))
        })
    }

    fn list_specs<'a>(&'a self) -> Fut<'a, SpecPage>;
    fn get_spec<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Spec>>;

    fn spec_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, SpecDetail> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "specification detail is unavailable here".to_owned(),
            ))
        })
    }
    fn list_scenarios<'a>(&'a self) -> Fut<'a, ScenarioPage>;
    fn get_scenario<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Scenario>>;

    fn scenario_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, ScenarioDetail> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "planning scenario detail is unavailable here".to_owned(),
            ))
        })
    }

    fn create_spec<'a>(&'a self, _input: &'a CreateSpec, _key: &'a str) -> Fut<'a, SpecCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "specification creation is unavailable here".to_owned(),
            ))
        })
    }

    fn review_spec<'a>(
        &'a self,
        _id: &'a str,
        _action: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, SpecCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "specification review is unavailable here".to_owned(),
            ))
        })
    }

    fn calculate_scenario<'a>(
        &'a self,
        _input: &'a CalculateScenario,
        _key: &'a str,
    ) -> Fut<'a, CalculateCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "planning scenario calculation is unavailable here".to_owned(),
            ))
        })
    }

    fn cancel_scenario<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, ScenarioCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "planning scenario cancellation is unavailable here".to_owned(),
            ))
        })
    }

    fn list_recommendations<'a>(&'a self) -> Fut<'a, RecommendationPage> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "recommendation read is unavailable here".to_owned(),
            ))
        })
    }

    fn list_scenario_recommendations<'a>(
        &'a self,
        _scenario_id: &'a str,
    ) -> Fut<'a, RecommendationPage> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "recommendation read is unavailable here".to_owned(),
            ))
        })
    }

    fn get_recommendation<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Recommendation>> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "recommendation read is unavailable here".to_owned(),
            ))
        })
    }

    fn review_recommendation<'a>(
        &'a self,
        _id: &'a str,
        _action: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, RecommendationCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "recommendation review is unavailable here".to_owned(),
            ))
        })
    }

    fn list_order_events<'a>(&'a self, _order_id: &'a str) -> Fut<'a, OrderEventPage> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "production progress read is unavailable here".to_owned(),
            ))
        })
    }

    fn list_orders<'a>(&'a self) -> Fut<'a, OrderPage> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order list is unavailable here".to_owned(),
            ))
        })
    }

    fn get_order<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Order>> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order read is unavailable here".to_owned(),
            ))
        })
    }

    fn order_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, OrderDetail> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order detail is unavailable here".to_owned(),
            ))
        })
    }

    fn cancel_order<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order cancellation is unavailable here".to_owned(),
            ))
        })
    }

    fn scrap_order<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order scrap is unavailable here".to_owned(),
            ))
        })
    }

    fn reserve_order<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _expires_at: i64,
        _reason: &'a str,
        _entry_date: Option<&'a str>,
        _key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order reservation is unavailable here".to_owned(),
            ))
        })
    }

    fn issue_order<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _entry_date: Option<&'a str>,
        _allocations: &'a [MaterialAllocation],
        _key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order issue is unavailable here".to_owned(),
            ))
        })
    }

    fn issue_order_tracked<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        allocations: &'a [MaterialAllocation],
        tracked: bool,
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            check_material_allocations(allocations, tracked)?;
            self.issue_order(id, expected_version, reason, entry_date, allocations, key)
                .await
        })
    }

    fn report_order<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _entry_date: Option<&'a str>,
        _report: &'a ReportOrder,
        _key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order output report is unavailable here".to_owned(),
            ))
        })
    }

    fn report_order_evidence<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        report: &'a ReportOrder,
        attachments: &'a [String],
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            check_evidence(attachments)?;
            if !attachments.is_empty() {
                return Err(ManufacturingError::Invalid(
                    "work order output report evidence attachment sets are unavailable here"
                        .to_owned(),
                ));
            }
            self.report_order(id, expected_version, reason, entry_date, report, key)
                .await
        })
    }

    fn pass_qc_order<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _entry_date: Option<&'a str>,
        _allocations: &'a [OutputAllocation],
        _key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order QC pass is unavailable here".to_owned(),
            ))
        })
    }

    fn pass_qc_order_tracked<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        allocations: &'a [OutputAllocation],
        tracking_mode: &'a str,
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            check_output_allocations(allocations, tracking_mode)?;
            self.pass_qc_order(id, expected_version, reason, entry_date, allocations, key)
                .await
        })
    }

    fn pass_qc_order_evidence<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        allocations: &'a [OutputAllocation],
        tracking_mode: &'a str,
        attachments: &'a [String],
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            check_output_allocations(allocations, tracking_mode)?;
            check_evidence(attachments)?;
            if !attachments.is_empty() {
                return Err(ManufacturingError::Invalid(
                    "work order QC pass evidence attachment sets are unavailable here".to_owned(),
                ));
            }
            self.pass_qc_order_tracked(
                id,
                expected_version,
                reason,
                entry_date,
                allocations,
                tracking_mode,
                key,
            )
            .await
        })
    }

    fn fail_qc_order<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _entry_date: Option<&'a str>,
        _key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order QC fail is unavailable here".to_owned(),
            ))
        })
    }

    fn fail_qc_order_evidence<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        attachments: &'a [String],
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            check_evidence(attachments)?;
            if !attachments.is_empty() {
                return Err(ManufacturingError::Invalid(
                    "work order QC fail evidence attachment sets are unavailable here".to_owned(),
                ));
            }
            self.fail_qc_order(id, expected_version, reason, entry_date, key)
                .await
        })
    }

    fn rework_order<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _entry_date: Option<&'a str>,
        _key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order rework is unavailable here".to_owned(),
            ))
        })
    }

    fn rework_order_evidence<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        attachments: &'a [String],
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            check_evidence(attachments)?;
            if !attachments.is_empty() {
                return Err(ManufacturingError::Invalid(
                    "work order rework evidence attachment sets are unavailable here".to_owned(),
                ));
            }
            self.rework_order(id, expected_version, reason, entry_date, key)
                .await
        })
    }

    fn complete_order_operation<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _entry_date: Option<&'a str>,
        _operation: &'a CompleteOperation,
        _key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order operation completion is unavailable here".to_owned(),
            ))
        })
    }

    fn posting_view<'a>(&'a self) -> Fut<'a, PostingView> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "manufacturing posting setup is unavailable here".to_owned(),
            ))
        })
    }

    fn init_posting<'a>(
        &'a self,
        _input: &'a PostingInput,
        _key: &'a str,
    ) -> Fut<'a, PostingCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "manufacturing posting setup is unavailable here".to_owned(),
            ))
        })
    }

    fn prep_view<'a>(&'a self) -> Fut<'a, PrepView> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "manufacturing posting preparation is unavailable here".to_owned(),
            ))
        })
    }

    fn create_prep_chart<'a>(
        &'a self,
        _input: &'a PrepChartInput,
        _key: &'a str,
    ) -> Fut<'a, PrepChartReceipt> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "manufacturing posting chart creation is unavailable here".to_owned(),
            ))
        })
    }

    fn create_prep_account<'a>(
        &'a self,
        _input: &'a PrepAccountInput,
        _key: &'a str,
    ) -> Fut<'a, PrepAccountReceipt> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "manufacturing posting account creation is unavailable here".to_owned(),
            ))
        })
    }

    fn create_prep_period<'a>(
        &'a self,
        _input: &'a PrepPeriodInput,
        _key: &'a str,
    ) -> Fut<'a, PrepPeriodReceipt> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "manufacturing posting period creation is unavailable here".to_owned(),
            ))
        })
    }

    fn confirm_prep_rate<'a>(
        &'a self,
        _input: &'a PrepRateInput,
        _key: &'a str,
    ) -> Fut<'a, PrepRateReceipt> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "manufacturing posting rate confirmation is unavailable here".to_owned(),
            ))
        })
    }

    fn profiles_view<'a>(&'a self) -> Fut<'a, ProfileView> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "manufacturing production account profiles are unavailable here".to_owned(),
            ))
        })
    }

    fn create_prep_profile<'a>(
        &'a self,
        _input: &'a PrepProfileInput,
        _key: &'a str,
    ) -> Fut<'a, PrepCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "manufacturing production account profile preparation is unavailable here"
                    .to_owned(),
            ))
        })
    }

    fn decide_prep_profile<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a PrepDecisionInput,
        _key: &'a str,
    ) -> Fut<'a, PrepCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "manufacturing production account profile review is unavailable here".to_owned(),
            ))
        })
    }

    fn existing_view<'a>(&'a self) -> Fut<'a, ExistingView> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "manufacturing existing posting setup is unavailable here".to_owned(),
            ))
        })
    }

    fn confirm_existing<'a>(
        &'a self,
        _input: &'a ExistingConfirmInput,
        _key: &'a str,
    ) -> Fut<'a, PrepCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "manufacturing existing posting confirmation is unavailable here".to_owned(),
            ))
        })
    }

    fn initial_view<'a>(&'a self, _selection: &'a InitialSelection) -> Fut<'a, InitialView> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "initial physical stock read is unavailable here".to_owned(),
            ))
        })
    }

    fn initial_record<'a>(&'a self, _id: &'a str) -> Fut<'a, InitialView> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "initial physical stock read is unavailable here".to_owned(),
            ))
        })
    }

    fn initial_flow<'a>(&'a self, _id: &'a str) -> Fut<'a, InitialFlow> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "initial physical stock flow read is unavailable here".to_owned(),
            ))
        })
    }

    fn prepare_initial<'a>(
        &'a self,
        _input: &'a PrepareInitial,
        _key: &'a str,
    ) -> Fut<'a, InitialReceipt> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "initial physical stock preparation is unavailable here".to_owned(),
            ))
        })
    }

    fn decide_initial<'a>(
        &'a self,
        _id: &'a str,
        _action: &'a str,
        _expected_version: i64,
        _reason: Option<&'a str>,
        _attachments: &'a [String],
        _key: &'a str,
    ) -> Fut<'a, InitialReceipt> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "initial physical stock decision is unavailable here".to_owned(),
            ))
        })
    }

    fn create_master_warehouse<'a>(
        &'a self,
        _input: &'a MasterWarehouse,
        _key: &'a str,
    ) -> Fut<'a, InitialReceipt> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "initial physical stock warehouse creation is unavailable here".to_owned(),
            ))
        })
    }

    fn create_master_product<'a>(
        &'a self,
        _input: &'a MasterProduct,
        _key: &'a str,
    ) -> Fut<'a, InitialReceipt> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "initial physical stock product creation is unavailable here".to_owned(),
            ))
        })
    }

    fn assign_initial_flow<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a FlowAssign,
        _key: &'a str,
    ) -> Fut<'a, InitialReceipt> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "initial physical stock flow assignment is unavailable here".to_owned(),
            ))
        })
    }

    fn list_resources<'a>(&'a self) -> Fut<'a, ResourcePage> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "planning resource read is unavailable here".to_owned(),
            ))
        })
    }

    fn get_resource<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Resource>> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "planning resource read is unavailable here".to_owned(),
            ))
        })
    }

    fn create_resource<'a>(
        &'a self,
        _input: &'a ResourceInput,
        _key: &'a str,
    ) -> Fut<'a, ResourceCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "planning resource creation is unavailable here".to_owned(),
            ))
        })
    }

    fn update_resource<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a ResourceInput,
        _expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, ResourceCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "planning resource update is unavailable here".to_owned(),
            ))
        })
    }

    fn save_calendar<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a SaveCalendar,
        _key: &'a str,
    ) -> Fut<'a, CalendarCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "planning resource calendar is unavailable here".to_owned(),
            ))
        })
    }
}

const STALE_HEADERS: [&str; 6] = [
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
    "x-erpx-context-role",
    "x-erpx-context-roles",
    "x-erpx-requested-company",
];

pub struct HttpManufacturingPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    context_user: Option<String>,
    transport: T,
    seen: std::sync::Mutex<Option<Access>>,
}

impl<T: Transport> HttpManufacturingPort<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Self {
        Self {
            base: base_url.into().trim_end_matches('/').to_owned(),
            slug: holding_slug.into(),
            headers,
            context: None,
            context_user: None,
            transport,
            seen: std::sync::Mutex::new(None),
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        let before =
            ContextIdentity::stamp_with_user(&self.context, self.context_user.as_deref());
        self.context = Some(context);
        if before
            != ContextIdentity::stamp_with_user(&self.context, self.context_user.as_deref())
        {
            self.seen = std::sync::Mutex::new(None);
        }
        self
    }

    pub fn with_context_user(mut self, user_id: impl Into<String>) -> Self {
        let before =
            ContextIdentity::stamp_with_user(&self.context, self.context_user.as_deref());
        let user_id = user_id.into();
        self.context_user =
            if !user_id.is_empty()
                && user_id.len() <= 256
                && user_id.chars().all(|ch| (' '..='~').contains(&ch))
            {
                Some(user_id)
            } else {
                None
            };
        if before
            != ContextIdentity::stamp_with_user(&self.context, self.context_user.as_deref())
        {
            self.seen = std::sync::Mutex::new(None);
        }
        self
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out = scoped_headers(
            &self.headers,
            self.context.as_ref(),
            self.context_user.as_deref(),
        );
        out.retain(|(name, _)| {
            !STALE_HEADERS
                .iter()
                .any(|seen| seen.eq_ignore_ascii_case(name))
        });
        out
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, ManufacturingError> {
        if self.slug.is_empty() {
            return Err(ManufacturingError::Invalid(
                "holding slug is required".into(),
            ));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(ManufacturingError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            self.store_access(&reply.body);
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn post(
        &self,
        suffix: &str,
        key: &str,
        body: &Value,
    ) -> Result<TransportResponse, ManufacturingError> {
        if self.slug.is_empty() {
            return Err(ManufacturingError::Invalid(
                "holding slug is required".into(),
            ));
        }
        check_key(key)?;
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let text = serde_json::to_string(body)
            .map_err(|error| ManufacturingError::Unavailable(error.to_string()))?;
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, &text)
            .map_err(ManufacturingError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            self.store_access(&reply.body);
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn store_access(&self, body: &str) {
        if let Some(found) = access_of_body(body) {
            if self.stamp_scope_ok(body) {
                self.store_access_value(found);
            }
        }
    }

    fn stamp_scope_ok(&self, body: &str) -> bool {
        let root: Value = match serde_json::from_str(body) {
            Ok(root) => root,
            Err(_) => return false,
        };
        let context = match root.get("context") {
            Some(context) => context,
            None => return false,
        };
        let text_ok = |key: &str, want: Option<&str>| match context.get(key) {
            None => true,
            Some(Value::Null) => want.is_none(),
            Some(Value::String(found)) => want == Some(found.as_str()),
            Some(_) => false,
        };
        let num_ok = |key: &str, want: u64| match context.get(key) {
            None => true,
            Some(value) => value.as_u64() == Some(want),
        };
        if let Some(ctx) = self.context.as_ref() {
            if !text_ok("companyId", Some(ctx.company()))
                || !text_ok("assignmentId", Some(ctx.assignment()))
                || !num_ok("assignmentVersion", ctx.assignment_version())
                || !num_ok("revision", ctx.revision())
                || !text_ok("branchSlug", ctx.branch())
                || !text_ok("departmentSlug", ctx.department())
            {
                return false;
            }
        }
        if let Some(user) = self.context_user.as_deref() {
            if !text_ok("userId", Some(user)) {
                return false;
            }
        }
        true
    }

    fn store_access_value(&self, value: Access) {
        if let Ok(mut slot) = self.seen.lock() {
            *slot = Some(value);
        }
    }

    fn check_record(&self, id: &str, missing: &str) -> Result<(), ManufacturingError> {
        if id.is_empty() {
            return Err(ManufacturingError::Invalid(missing.into()));
        }
        if self.slug.is_empty() {
            return Err(ManufacturingError::Invalid(
                "holding slug is required".into(),
            ));
        }
        Ok(())
    }

    fn role_headers(&self, company_id: &str) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = self
            .send_headers()
            .into_iter()
            .filter(|(name, _)| {
                !name.to_ascii_lowercase().starts_with("x-erpx-context-")
                    && !name.eq_ignore_ascii_case("x-erpx-requested-company")
                    && !name.eq_ignore_ascii_case("x-erpx-workspace-branch")
                    && !name.eq_ignore_ascii_case("x-erpx-workspace-department")
                    && !name.eq_ignore_ascii_case("content-type")
                    && !name.eq_ignore_ascii_case("origin")
            })
            .collect();
        out.push((
            "x-erpx-context-company".to_owned(),
            company_id.to_owned(),
        ));
        out.push((
            "x-erpx-requested-company".to_owned(),
            company_id.to_owned(),
        ));
        out
    }

    fn role_origin(&self) -> Option<String> {
        let (scheme, rest) = self.base.split_once("://")?;
        if scheme.is_empty() {
            return None;
        }
        let authority = rest.split('/').next()?;
        if authority.is_empty() {
            None
        } else {
            Some(format!("{scheme}://{authority}"))
        }
    }

    fn check_role_scope(&self, company_id: &str) -> Result<(), ManufacturingError> {
        if self.slug.is_empty() {
            return Err(ManufacturingError::Invalid(
                "holding slug is required".into(),
            ));
        }
        if !work_role_id_ok(company_id) {
            return Err(ManufacturingError::Invalid(
                "company id is required".into(),
            ));
        }
        Ok(())
    }

    fn get_work_roles(
        &self,
        company_id: &str,
    ) -> Result<TransportResponse, ManufacturingError> {
        self.check_role_scope(company_id)?;
        let reply = self
            .transport
            .get(
                &self.url("/assignments/active"),
                &self.role_headers(company_id),
            )
            .map_err(ManufacturingError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn post_work_role(
        &self,
        company_id: &str,
        body: &Value,
    ) -> Result<TransportResponse, ManufacturingError> {
        self.check_role_scope(company_id)?;
        let mut headers = self.role_headers(company_id);
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        if let Some(origin) = self.role_origin() {
            headers.push(("origin".to_owned(), origin));
        }
        let text = serde_json::to_string(body)
            .map_err(|error| ManufacturingError::Unavailable(error.to_string()))?;
        let reply = self
            .transport
            .post(&self.url("/assignments/active"), &headers, &text)
            .map_err(ManufacturingError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_product_entry(&self) -> Result<TransportResponse, ManufacturingError> {
        let url = format!("{}/api/v1/account/switcher-context", self.base);
        let reply = self
            .transport
            .get(&url, &self.send_headers())
            .map_err(ManufacturingError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }
}

fn check_key(key: &str) -> Result<(), ManufacturingError> {
    if valid_command_key(key) {
        Ok(())
    } else {
        Err(ManufacturingError::Invalid(
            "Use a valid Idempotency-Key for this action.".to_owned(),
        ))
    }
}

fn map_status(status: u16, body: &str) -> ManufacturingError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 => ManufacturingError::Unauthorized,
        403 => ManufacturingError::Forbidden,
        404 => ManufacturingError::NotFound,
        409 => ManufacturingError::Conflict(message),
        400 | 422 => ManufacturingError::Invalid(message),
        _ => ManufacturingError::Unavailable(message),
    }
}

fn text_req(row: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(value) = row.get(*key) {
            return value.as_str().map(str::to_owned);
        }
    }
    None
}

fn num_req(row: &Value, keys: &[&str]) -> Option<i64> {
    for key in keys {
        if let Some(value) = row.get(*key) {
            return value.as_i64();
        }
    }
    None
}

fn count_req(row: &Value, key: &str) -> Option<usize> {
    row.get(key)?.as_array().map(Vec::len)
}

fn spec_of(row: &Value) -> Option<Spec> {
    Some(Spec {
        id: row.get("id")?.as_str()?.to_owned(),
        name: text_req(row, &["name"])?,
        mode: text_req(row, &["mode"])?,
        output_product_id: text_req(row, &["output_product_id", "outputProductId"])?,
        batch_quantity_milli: num_req(row, &["batch_quantity_milli", "batchQuantityMilli"])?,
        expected_yield_bps: num_req(row, &["expected_yield_bps", "expectedYieldBps"])?,
        state: text_req(row, &["status", "state"])?,
        version: num_req(row, &["version"])?,
        line_count: count_req(row, "lines")?,
        operation_count: count_req(row, "operations")?,
    })
}

fn scenario_of(row: &Value) -> Option<Scenario> {
    Some(Scenario {
        id: row.get("id")?.as_str()?.to_owned(),
        specification_id: text_req(row, &["specification_id", "specificationId"])?,
        specification_version: num_req(row, &["specification_version", "specificationVersion"])?,
        demand_quantity_milli: num_req(row, &["demand_quantity_milli", "demandQuantityMilli"])?,
        due_date: text_req(row, &["due_date", "dueDate"])?,
        capacity_minutes: num_req(row, &["capacity_minutes", "capacityMinutes"])?,
        state: text_req(row, &["status", "state"])?,
        version: num_req(row, &["version"])?,
        shortage_count: count_req(row, "shortages")?,
    })
}

fn recommendation_of(row: &Value) -> Option<Recommendation> {
    Some(Recommendation {
        id: row.get("id")?.as_str()?.to_owned(),
        scenario_id: text_req(row, &["scenario_id", "scenarioId"])?,
        scenario_version: num_req(row, &["scenario_version", "scenarioVersion"])?,
        recommended_quantity_milli: num_req(
            row,
            &["recommended_quantity_milli", "recommendedQuantityMilli"],
        )?,
        required_minutes: num_req(row, &["required_minutes", "requiredMinutes"])?,
        feasible_date: text_req(row, &["feasible_date", "feasibleDate"])?,
        state: text_req(row, &["status", "state"])?,
        version: num_req(row, &["version"])?,
    })
}

fn rows_of<'a>(
    value: Option<&'a Value>,
    label: &str,
) -> Result<&'a Vec<Value>, ManufacturingError> {
    value
        .and_then(Value::as_array)
        .ok_or_else(|| ManufacturingError::Unavailable(format!("missing {label} list")))
}

fn specs_of(rows: &[Value]) -> Result<Vec<Spec>, ManufacturingError> {
    let items: Vec<Spec> = rows
        .iter()
        .map(|row| {
            spec_of(row)
                .ok_or_else(|| ManufacturingError::Unavailable("malformed specification row".to_owned()))
        })
        .collect::<Result<Vec<Spec>, ManufacturingError>>()?;
    let mut seen = HashSet::new();
    if items.iter().any(|item| !seen.insert(item.id.clone())) {
        return Err(ManufacturingError::Unavailable(
            "duplicate specification record".to_owned(),
        ));
    }
    Ok(items)
}

fn spec_detail_malformed() -> ManufacturingError {
    ManufacturingError::Unavailable("malformed specification detail row".to_owned())
}

fn spec_detail_line_of(row: &Value, specification_id: &str) -> Option<SpecDetailLine> {
    let owner = row.get("specification_id")?.as_str()?;
    let product_id = row.get("product_id")?.as_str()?;
    let quantity_milli = row.get("quantity_milli")?.as_i64()?;
    let ordinal = row.get("ordinal")?.as_i64()?;
    let substitution_group = match row.get("substitution_group") {
        Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() && value.chars().count() <= 80 => {
            Some(value.clone())
        }
        _ => return None,
    };
    if owner != specification_id
        || product_id.trim().is_empty()
        || product_id.len() > 180
        || quantity_milli < 1
        || ordinal < 0
    {
        return None;
    }
    Some(SpecDetailLine {
        product_id: product_id.to_owned(),
        quantity_milli,
        substitution_group,
        ordinal,
    })
}

fn spec_detail_operation_of(
    row: &Value,
    specification_id: &str,
) -> Option<SpecDetailOperation> {
    let owner = row.get("specification_id")?.as_str()?;
    let id = row.get("id")?.as_str()?;
    let resource_id = row.get("resource_id")?.as_str()?;
    let resource_name = row.get("resource_name")?.as_str()?;
    let name = row.get("name")?.as_str()?;
    let setup_minutes = row.get("setup_minutes")?.as_i64()?;
    let run_minutes_per_batch = row.get("run_minutes_per_batch")?.as_i64()?;
    let ordinal = row.get("ordinal")?.as_i64()?;
    let name_ok = |value: &str| (2..=160).contains(&value.chars().count());
    if owner != specification_id
        || !clean_alloc_id(id)
        || resource_id.trim().is_empty()
        || resource_id.len() > 180
        || !name_ok(resource_name)
        || !name_ok(name)
        || setup_minutes < 0
        || run_minutes_per_batch < 1
        || ordinal < 0
    {
        return None;
    }
    Some(SpecDetailOperation {
        id: id.trim().to_owned(),
        resource_id: resource_id.to_owned(),
        resource_name: resource_name.to_owned(),
        name: name.to_owned(),
        setup_minutes,
        run_minutes_per_batch,
        ordinal,
    })
}

fn spec_detail_of(row: &Value, specification_id: &str) -> Result<SpecDetail, ManufacturingError> {
    let lines_raw = rows_of(row.get("lines"), "specification lines")?;
    let operations_raw = rows_of(row.get("operations"), "specification operations")?;
    if lines_raw.is_empty() || lines_raw.len() > 100 || operations_raw.len() > 50 {
        return Err(spec_detail_malformed());
    }
    let mut lines = Vec::with_capacity(lines_raw.len());
    for line in lines_raw {
        lines.push(spec_detail_line_of(line, specification_id).ok_or_else(spec_detail_malformed)?);
    }
    let mut operations = Vec::with_capacity(operations_raw.len());
    for operation in operations_raw {
        operations.push(
            spec_detail_operation_of(operation, specification_id).ok_or_else(spec_detail_malformed)?,
        );
    }
    Ok(SpecDetail {
        specification_id: specification_id.to_owned(),
        lines,
        operations,
    })
}

fn scenario_shortage_malformed() -> ManufacturingError {
    ManufacturingError::Unavailable("malformed planning scenario shortage row".to_owned())
}

fn scenario_shortage_of(row: &Value) -> Option<ScenarioShortage> {
    let product_id = text_req(row, &["product_id", "productId"])?;
    let required_milli = num_req(row, &["required_milli", "requiredMilli"])?;
    let available_milli = num_req(row, &["available_milli", "availableMilli"])?;
    let incoming_milli = num_req(row, &["incoming_milli", "incomingMilli"])?;
    let shortage_milli = num_req(row, &["shortage_milli", "shortageMilli"])?;
    if !clean_alloc_id(&product_id)
        || required_milli < 0
        || available_milli < 0
        || incoming_milli < 0
        || shortage_milli < 0
    {
        return None;
    }
    let expected = required_milli
        .checked_sub(available_milli)?
        .checked_sub(incoming_milli)?
        .max(0);
    if expected != shortage_milli {
        return None;
    }
    Some(ScenarioShortage {
        product_id,
        required_milli,
        available_milli,
        incoming_milli,
        shortage_milli,
    })
}

fn comparison_of(
    context: Option<&Value>,
    stored: bool,
) -> Result<Option<ScenarioComparison>, ManufacturingError> {
    let malformed = || {
        ManufacturingError::Unavailable("malformed planning scenario comparison".to_owned())
    };
    let Some(context) = context.filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    if !context.is_object() {
        return Err(malformed());
    }
    let linked = context
        .get("comparisonScenarioId")
        .filter(|value| !value.is_null());
    let raw = context.get("comparison").filter(|value| !value.is_null());
    match (linked, raw) {
        (None, None) => Ok(None),
        (Some(_), None) => Err(malformed()),
        (None, Some(_)) if !stored => Err(malformed()),
        (linked, Some(raw)) => {
            let linked_id = match linked {
                Some(value) => Some(
                    value
                        .as_str()
                        .filter(|id| clean_alloc_id(id))
                        .ok_or_else(malformed)?,
                ),
                None => None,
            };
            let scenario_id = text_req(raw, &["scenarioId", "scenario_id"])
                .filter(|id| clean_alloc_id(id))
                .ok_or_else(malformed)?;
            let source_version = num_req(raw, &["sourceVersion", "source_version"])
                .filter(|version| (1..=9_007_199_254_740_991).contains(version))
                .ok_or_else(malformed)?;
            let delta_of = |keys: &[&str]| -> Result<i64, ManufacturingError> {
                if keys.iter().any(|key| raw.get(*key).is_some()) {
                    num_req(raw, keys)
                        .filter(|delta| {
                            (-9_007_199_254_740_991..=9_007_199_254_740_991).contains(delta)
                        })
                        .ok_or_else(malformed)
                } else {
                    Err(malformed())
                }
            };
            let date_of = |keys: &[&str]| -> Result<String, ManufacturingError> {
                if keys.iter().any(|key| raw.get(*key).is_some()) {
                    text_req(raw, keys)
                        .filter(|date| valid_entry_date(date))
                        .ok_or_else(malformed)
                } else {
                    Err(malformed())
                }
            };
            let shortage_delta_milli =
                delta_of(&["shortageDeltaMilli", "shortage_delta_milli"])?;
            let required_minutes_delta =
                delta_of(&["requiredMinutesDelta", "required_minutes_delta"])?;
            let feasible_date = date_of(&["feasibleDate", "feasible_date"])?;
            let current_feasible_date =
                date_of(&["currentFeasibleDate", "current_feasible_date"])?;
            if let Some(id) = linked_id {
                if scenario_id != id {
                    return Err(malformed());
                }
            }
            Ok(Some(ScenarioComparison {
                scenario_id,
                source_version,
                shortage_delta_milli,
                required_minutes_delta,
                feasible_date,
                current_feasible_date,
            }))
        }
    }
}

fn scenario_detail_of(
    row: &Value,
    scenario_id: &str,
) -> Result<ScenarioDetail, ManufacturingError> {
    let raw = rows_of(row.get("shortages"), "scenario shortages")?;
    if raw.len() > 1000 {
        return Err(scenario_shortage_malformed());
    }
    let mut shortages = Vec::with_capacity(raw.len());
    for line in raw {
        shortages.push(
            scenario_shortage_of(line).ok_or_else(scenario_shortage_malformed)?,
        );
    }
    Ok(ScenarioDetail {
        scenario_id: scenario_id.to_owned(),
        shortages,
        comparison: comparison_of(row.get("context"), true)?,
    })
}

fn scenarios_of(rows: &[Value]) -> Result<Vec<Scenario>, ManufacturingError> {
    let items: Vec<Scenario> = rows
        .iter()
        .map(|row| {
            scenario_of(row)
                .ok_or_else(|| ManufacturingError::Unavailable("malformed scenario row".to_owned()))
        })
        .collect::<Result<Vec<Scenario>, ManufacturingError>>()?;
    let mut seen = HashSet::new();
    if items.iter().any(|item| !seen.insert(item.id.clone())) {
        return Err(ManufacturingError::Unavailable(
            "duplicate planning scenario record".to_owned(),
        ));
    }
    Ok(items)
}

fn recommendations_of(rows: &[Value]) -> Result<Vec<Recommendation>, ManufacturingError> {
    let items: Vec<Recommendation> = rows
        .iter()
        .map(|row| {
            recommendation_of(row).ok_or_else(|| {
                ManufacturingError::Unavailable("malformed recommendation row".to_owned())
            })
        })
        .collect::<Result<Vec<Recommendation>, ManufacturingError>>()?;
    let mut seen = HashSet::new();
    if items.iter().any(|item| !seen.insert(item.id.clone())) {
        return Err(ManufacturingError::Unavailable(
            "duplicate recommendation record".to_owned(),
        ));
    }
    Ok(items)
}

fn one_spec(items: Vec<Spec>, id: &str) -> Result<Option<Spec>, ManufacturingError> {
    if items.len() != 1 {
        return Err(ManufacturingError::Unavailable(
            "malformed specification record".to_owned(),
        ));
    }
    let spec = items.into_iter().next().expect("one item");
    if spec.id != id {
        return Err(ManufacturingError::Unavailable(
            "specification id mismatch".to_owned(),
        ));
    }
    Ok(Some(spec))
}

fn one_scenario(items: Vec<Scenario>, id: &str) -> Result<Option<Scenario>, ManufacturingError> {
    let mut found = items.into_iter().filter(|item| item.id == id);
    let first = found.next();
    if found.next().is_some() {
        return Err(ManufacturingError::Unavailable(
            "duplicate planning scenario record".to_owned(),
        ));
    }
    Ok(first)
}

fn one_recommendation(
    items: Vec<Recommendation>,
    id: &str,
) -> Result<Option<Recommendation>, ManufacturingError> {
    let mut found = items.into_iter().filter(|item| item.id == id);
    let first = found.next();
    if found.next().is_some() {
        return Err(ManufacturingError::Unavailable(
            "duplicate recommendation record".to_owned(),
        ));
    }
    Ok(first)
}

fn rec_command_of(body: &str) -> Result<RecommendationCommand, ManufacturingError> {
    let data = data_of(body)?;
    let malformed =
        || ManufacturingError::Unavailable("malformed recommendation command result".to_owned());
    let id = data
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?
        .to_owned();
    let status = data
        .get("status")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?
        .to_owned();
    let version = data.get("version").and_then(Value::as_i64).ok_or_else(malformed)?;
    let order_raw = data
        .get("orderId")
        .or_else(|| data.get("order_id"))
        .ok_or_else(malformed)?;
    let order_id = match order_raw {
        Value::Null => None,
        Value::String(value) if !value.is_empty() => Some(value.clone()),
        _ => return Err(malformed()),
    };
    if (status == "approved") != order_id.is_some() {
        return Err(malformed());
    }
    Ok(RecommendationCommand {
        id,
        status,
        version,
        order_id,
    })
}

fn command_of(body: &str) -> Result<SpecCommand, ManufacturingError> {
    let data = data_of(body)?;
    let malformed = || ManufacturingError::Unavailable("malformed specification command result".to_owned());
    Ok(SpecCommand {
        id: data
            .get("id")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?
            .to_owned(),
        status: data
            .get("status")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?
            .to_owned(),
        version: data.get("version").and_then(Value::as_i64).ok_or_else(malformed)?,
    })
}

fn calculate_of(body: &str) -> Result<CalculateCommand, ManufacturingError> {
    let data = data_of(body)?;
    let malformed = || ManufacturingError::Unavailable("malformed planning command result".to_owned());
    Ok(CalculateCommand {
        id: data
            .get("id")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?
            .to_owned(),
        recommendation_id: data
            .get("recommendationId")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?
            .to_owned(),
        status: data
            .get("status")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?
            .to_owned(),
        version: data.get("version").and_then(Value::as_i64).ok_or_else(malformed)?,
        feasible_date: data
            .get("feasibleDate")
            .and_then(Value::as_str)
            .ok_or_else(malformed)?
            .to_owned(),
        required_minutes: data
            .get("requiredMinutes")
            .and_then(Value::as_i64)
            .ok_or_else(malformed)?,
        shortage_count: data
            .get("shortages")
            .and_then(Value::as_array)
            .map(Vec::len)
            .ok_or_else(malformed)?,
        comparison: comparison_of(data.get("context"), false)?,
    })
}

fn scenario_command_of(body: &str) -> Result<ScenarioCommand, ManufacturingError> {
    let data = data_of(body)?;
    let malformed = || ManufacturingError::Unavailable("malformed planning command result".to_owned());
    Ok(ScenarioCommand {
        id: data
            .get("id")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?
            .to_owned(),
        status: data
            .get("status")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?
            .to_owned(),
        version: data.get("version").and_then(Value::as_i64).ok_or_else(malformed)?,
    })
}

fn weekdays_of(row: &Value) -> Option<Vec<i64>> {
    let raw = row
        .get("work_weekdays")
        .or_else(|| row.get("workWeekdays"))?
        .as_array()?;
    if raw.is_empty() || raw.len() > 7 {
        return None;
    }
    let mut days = Vec::with_capacity(raw.len());
    for day in raw {
        let value = day.as_i64()?;
        if !(0..=6).contains(&value) {
            return None;
        }
        days.push(value);
    }
    Some(days)
}

fn resource_of(row: &Value) -> Option<Resource> {
    let resource = Resource {
        id: row.get("id")?.as_str()?.to_owned(),
        branch_id: text_req(row, &["branch_id", "branchId"])?,
        code: text_req(row, &["code"])?,
        name: text_req(row, &["name"])?,
        daily_minutes: num_req(row, &["daily_minutes", "dailyMinutes"])?,
        work_weekdays: weekdays_of(row)?,
        status: text_req(row, &["status", "state"])?,
        version: num_req(row, &["version"])?,
    };
    let clean = |value: &str| {
        let trimmed = value.trim();
        !trimmed.is_empty() && trimmed.len() <= 200 && !trimmed.chars().any(char::is_control)
    };
    if !clean(&resource.id)
        || !clean(&resource.branch_id)
        || !(2..=64).contains(&resource.code.trim().chars().count())
        || !(2..=160).contains(&resource.name.trim().chars().count())
        || !(1..=1440).contains(&resource.daily_minutes)
        || !matches!(resource.status.as_str(), "active" | "archived")
        || resource.version < 1
    {
        return None;
    }
    Some(resource)
}

fn calendar_of(row: &Value) -> Option<CalendarDay> {
    let day = CalendarDay {
        resource_id: text_req(row, &["resource_id", "resourceId"])?,
        work_date: text_req(row, &["work_date", "workDate"])?,
        available_minutes: num_req(row, &["available_minutes", "availableMinutes"])?,
        reason: text_req(row, &["reason"])?,
        version: num_req(row, &["version"])?,
    };
    if day.resource_id.trim().is_empty()
        || !valid_entry_date(day.work_date.trim())
        || !(0..=1440).contains(&day.available_minutes)
        || !reason_ok(&day.reason)
        || day.version < 1
    {
        return None;
    }
    Some(day)
}

fn resources_of(rows: &[Value]) -> Result<Vec<Resource>, ManufacturingError> {
    rows.iter()
        .map(|row| {
            resource_of(row).ok_or_else(|| {
                ManufacturingError::Unavailable("malformed planning resource row".to_owned())
            })
        })
        .collect()
}

fn calendars_of(rows: &[Value]) -> Result<Vec<CalendarDay>, ManufacturingError> {
    rows.iter()
        .map(|row| {
            calendar_of(row).ok_or_else(|| {
                ManufacturingError::Unavailable("malformed planning calendar row".to_owned())
            })
        })
        .collect()
}

fn resource_command_of(body: &str) -> Result<ResourceCommand, ManufacturingError> {
    let data = data_of(body)?;
    let malformed =
        || ManufacturingError::Unavailable("malformed planning resource command result".to_owned());
    Ok(ResourceCommand {
        id: data
            .get("id")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?
            .to_owned(),
        status: data
            .get("status")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?
            .to_owned(),
        version: data.get("version").and_then(Value::as_i64).ok_or_else(malformed)?,
    })
}

fn calendar_command_of(body: &str) -> Result<CalendarCommand, ManufacturingError> {
    let data = data_of(body)?;
    let malformed =
        || ManufacturingError::Unavailable("malformed planning calendar command result".to_owned());
    Ok(CalendarCommand {
        id: data
            .get("id")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?
            .to_owned(),
        work_date: data
            .get("workDate")
            .or_else(|| data.get("work_date"))
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?
            .to_owned(),
        version: data.get("version").and_then(Value::as_i64).ok_or_else(malformed)?,
    })
}

fn check_resource_input(input: &ResourceInput) -> Result<(), ManufacturingError> {
    let branch = input.branch_id.trim();
    let code = input.code.trim();
    let name = input.name.trim();
    let valid = !branch.is_empty()
        && branch.chars().count() <= 200
        && !branch.chars().any(char::is_control)
        && (2..=64).contains(&code.chars().count())
        && !code.chars().any(char::is_control)
        && (2..=160).contains(&name.chars().count())
        && !name.chars().any(char::is_control)
        && (1..=1440).contains(&input.daily_minutes)
        && (1..=7).contains(&input.work_weekdays.len())
        && input.work_weekdays.iter().all(|day| (0..=6).contains(day))
        && matches!(input.status.as_str(), "active" | "archived");
    if valid {
        Ok(())
    } else {
        Err(ManufacturingError::Invalid(
            "give the resource a branch, a code and name of at least 2 characters, daily minutes from 1 to 1440 and working weekdays".to_owned(),
        ))
    }
}

fn resource_body(input: &ResourceInput) -> Value {
    serde_json::json!({
        "branchId": input.branch_id.trim(),
        "code": input.code.trim(),
        "name": input.name.trim(),
        "dailyMinutes": input.daily_minutes,
        "workWeekdays": input.work_weekdays,
        "status": input.status,
    })
}

fn event_detail_of(row: &Value) -> Option<EventDetail> {
    let raw = match row.get("details_json") {
        None => return Some(EventDetail::default()),
        Some(value) => value.as_str()?,
    };
    let parsed: Value = serde_json::from_str(raw).ok()?;
    if !parsed.is_object() {
        return None;
    }
    let minutes = |name: &str| -> Option<Option<i64>> {
        match parsed.get(name) {
            None => Some(None),
            Some(value) => value
                .as_i64()
                .filter(|minutes| (0..=1_000_000).contains(minutes))
                .map(Some),
        }
    };
    let decimal = |name: &str, places: usize| -> Option<Option<String>> {
        match parsed.get(name) {
            None => Some(None),
            Some(value) => value
                .as_str()
                .filter(|text| decimal_ok(text, places, true))
                .map(|text| Some(text.trim().to_owned())),
        }
    };
    Some(EventDetail {
        labor_minutes: minutes("laborMinutes")?,
        machine_minutes: minutes("machineMinutes")?,
        output_quantity: decimal("outputQuantity", 3)?,
        scrap_quantity: decimal("scrapQuantity", 3)?,
        labor_cost: decimal("laborCost", 2)?,
        overhead_cost: decimal("overheadCost", 2)?,
    })
}

fn order_event_of(row: &Value) -> Option<OrderEvent> {
    let event = OrderEvent {
        id: row.get("id")?.as_str()?.to_owned(),
        order_id: row.get("order_id")?.as_str()?.to_owned(),
        version: row.get("version")?.as_i64()?,
        action: row.get("action")?.as_str()?.to_owned(),
        actor_id: row.get("actor_id")?.as_str()?.to_owned(),
        reason: row.get("reason")?.as_str()?.to_owned(),
        status: row.get("status")?.as_str()?.to_owned(),
        created_at: row.get("created_at")?.as_i64()?,
        detail: event_detail_of(row)?,
    };
    let action_ok = matches!(
        event.action.as_str(),
        "release"
            | "reserve"
            | "issue"
            | "report"
            | "pass-qc"
            | "fail-qc"
            | "rework"
            | "cancel"
            | "scrap"
            | "complete-operation"
    );
    let status_ok = matches!(
        event.status.as_str(),
        "planned" | "reserved" | "in_progress" | "awaiting_qc" | "qc_failed" | "completed"
            | "cancelled"
    );
    let numbers_ok = (1..=9_007_199_254_740_991).contains(&event.version)
        && (0..=9_007_199_254_740_991).contains(&event.created_at);
    let reason_len_ok = (3..=3000).contains(&event.reason.chars().count());
    if !action_ok
        || !status_ok
        || !numbers_ok
        || !reason_len_ok
        || !order_id_ok(&event.id)
        || !order_id_ok(&event.order_id)
        || !order_id_ok(&event.actor_id)
    {
        return None;
    }
    Some(event)
}

fn order_events_of(rows: &[Value]) -> Result<Vec<OrderEvent>, ManufacturingError> {
    if rows.len() > 1000 {
        return Err(ManufacturingError::Unavailable(
            "malformed production event row".to_owned(),
        ));
    }
    let items: Vec<OrderEvent> = rows
        .iter()
        .map(|row| {
            order_event_of(row).ok_or_else(|| {
                ManufacturingError::Unavailable("malformed production event row".to_owned())
            })
        })
        .collect::<Result<Vec<OrderEvent>, ManufacturingError>>()?;
    let mut seen = HashSet::new();
    if items.iter().any(|item| !seen.insert(item.id.clone())) {
        return Err(ManufacturingError::Unavailable(
            "duplicate production event record".to_owned(),
        ));
    }
    let mut versions = HashSet::new();
    if items.iter().any(|item| !versions.insert(item.version)) {
        return Err(ManufacturingError::Unavailable(
            "duplicate production event version".to_owned(),
        ));
    }
    Ok(items)
}

fn order_id_ok(value: &str) -> bool {
    !value.trim().is_empty()
        && value.encode_utf16().count() <= 200
        && !value.chars().any(char::is_control)
}

fn check_order_read(id: &str) -> Result<(), ManufacturingError> {
    if order_id_ok(id) {
        Ok(())
    } else {
        Err(ManufacturingError::Invalid(
            "use a bounded work order id".to_owned(),
        ))
    }
}

fn order_name_ok(value: &str) -> bool {
    let edge = |ch: char| {
        matches!(
            ch,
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
                | '\u{feff}'
        )
    };
    (1..=160).contains(&value.chars().count())
        && !value.chars().any(char::is_control)
        && value.chars().next().is_some_and(|ch| !edge(ch))
        && value.chars().next_back().is_some_and(|ch| !edge(ch))
}

fn order_of(row: &Value) -> Option<Order> {
    let order = Order {
        id: row.get("id")?.as_str()?.to_owned(),
        specification_id: text_req(row, &["specification_id", "specificationId"])?,
        specification_version: num_req(row, &["specification_version", "specificationVersion"])?,
        specification_name: text_req(row, &["specification_name", "specificationName"])?,
        planned_quantity_milli: num_req(row, &["planned_quantity_milli", "plannedQuantityMilli"])?,
        status: text_req(row, &["status", "state"])?,
        version: num_req(row, &["version"])?,
        warehouse_id: text_req(row, &["warehouse_id", "warehouseId"])?,
        updated_at: num_req(row, &["updated_at", "updatedAt"])?,
    };
    let status_ok = matches!(
        order.status.as_str(),
        "planned" | "reserved" | "in_progress" | "awaiting_qc" | "qc_failed" | "completed"
            | "cancelled"
    );
    let numbers_ok = (1..=9_007_199_254_740_991).contains(&order.specification_version)
        && (1..=9_007_199_254_740_991).contains(&order.planned_quantity_milli)
        && (1..=9_007_199_254_740_991).contains(&order.version)
        && (0..=9_007_199_254_740_991).contains(&order.updated_at);
    if !status_ok
        || !numbers_ok
        || !order_id_ok(&order.id)
        || !order_id_ok(&order.specification_id)
        || !order_id_ok(&order.warehouse_id)
        || !order_name_ok(&order.specification_name)
    {
        return None;
    }
    Some(order)
}

fn orders_of(rows: &[Value]) -> Result<Vec<Order>, ManufacturingError> {
    let items: Vec<Order> = rows
        .iter()
        .map(|row| {
            order_of(row).ok_or_else(|| {
                ManufacturingError::Unavailable("malformed work order row".to_owned())
            })
        })
        .collect::<Result<Vec<Order>, ManufacturingError>>()?;
    let mut seen = HashSet::new();
    if items.iter().any(|item| !seen.insert(item.id.clone())) {
        return Err(ManufacturingError::Unavailable(
            "duplicate work order record".to_owned(),
        ));
    }
    Ok(items)
}

fn order_command_of(body: &str) -> Result<OrderCommand, ManufacturingError> {
    let data = data_of(body)?;
    let malformed =
        || ManufacturingError::Unavailable("malformed work order command result".to_owned());
    let id = data
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?
        .to_owned();
    let status = data
        .get("status")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?
        .to_owned();
    let version = data
        .get("version")
        .and_then(Value::as_i64)
        .ok_or_else(malformed)?;
    let journal_raw = data.get("journalId").ok_or_else(malformed)?;
    let journal_id = match journal_raw {
        Value::Null => None,
        Value::String(value) if !value.is_empty() => Some(value.clone()),
        _ => return Err(malformed()),
    };
    Ok(OrderCommand {
        id,
        status,
        version,
        journal_id,
    })
}

fn bound_order_command(
    body: &str,
    id: &str,
    expected_version: i64,
    journal_expected: bool,
) -> Result<OrderCommand, ManufacturingError> {
    let command = bound_order_status(body, id, expected_version, "cancelled")?;
    let journal_ok = command.journal_id.is_some() == journal_expected;
    if !journal_ok {
        return Err(ManufacturingError::Unavailable(
            "work order command result does not match the submitted change".to_owned(),
        ));
    }
    Ok(command)
}

fn bound_order_status(
    body: &str,
    id: &str,
    expected_version: i64,
    status: &str,
) -> Result<OrderCommand, ManufacturingError> {
    let command = order_command_of(body)?;
    let version_ok = expected_version.checked_add(1) == Some(command.version);
    if command.id != id || !version_ok || command.status != status {
        return Err(ManufacturingError::Unavailable(
            "work order command result does not match the submitted change".to_owned(),
        ));
    }
    Ok(command)
}

fn cancel_event_ok(
    items: &[OrderEvent],
    done: &OrderCommand,
    reason: &str,
    key: &str,
    user: Option<&str>,
) -> bool {
    let mut found = items
        .iter()
        .filter(|event| event.version == done.version && event.action == "cancel");
    let Some(event) = found.next() else {
        return false;
    };
    if found.next().is_some() {
        return false;
    }
    let actor_ok = match user {
        None => true,
        Some(user) => event.actor_id == user,
    };
    event.id == format!("mfg-event-{key}")
        && event.order_id == done.id
        && event.status == "cancelled"
        && event.reason == reason.trim()
        && !event.actor_id.trim().is_empty()
        && actor_ok
}

fn bound_production_status(
    body: &str,
    id: &str,
    expected_version: i64,
    status: &str,
) -> Result<OrderCommand, ManufacturingError> {
    let command = bound_order_status(body, id, expected_version, status)?;
    if command.journal_id.is_some() {
        return Err(ManufacturingError::Unavailable(
            "work order command result does not match the submitted change".to_owned(),
        ));
    }
    Ok(command)
}

fn bound_report_status(
    body: &str,
    id: &str,
    expected_version: i64,
    journal_expected: bool,
) -> Result<OrderCommand, ManufacturingError> {
    let command = bound_order_status(body, id, expected_version, "awaiting_qc")?;
    if command.journal_id.is_some() != journal_expected {
        return Err(ManufacturingError::Unavailable(
            "work order command result does not match the submitted change".to_owned(),
        ));
    }
    Ok(command)
}

fn bound_issue_status(
    body: &str,
    id: &str,
    expected_version: i64,
) -> Result<OrderCommand, ManufacturingError> {
    let command = bound_order_status(body, id, expected_version, "in_progress")?;
    if command.journal_id.is_none() {
        return Err(ManufacturingError::Unavailable(
            "work order command result does not match the submitted change".to_owned(),
        ));
    }
    Ok(command)
}

fn order_common(
    id: &str,
    expected_version: i64,
    reason: &str,
    entry_date: Option<&str>,
) -> Result<Option<String>, ManufacturingError> {
    if id.trim().is_empty() || id.len() > 180 {
        return Err(ManufacturingError::Invalid(
            "work order id is required".to_owned(),
        ));
    }
    if expected_version < 1 {
        return Err(ManufacturingError::Invalid(
            "reload the work order before continuing".to_owned(),
        ));
    }
    if !reason_ok(reason) {
        return Err(ManufacturingError::Invalid(
            "give a reason of at least 3 characters".to_owned(),
        ));
    }
    match entry_date {
        None => Ok(None),
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else if valid_entry_date(trimmed) {
                Ok(Some(trimmed.to_owned()))
            } else {
                Err(ManufacturingError::Invalid(
                    "use a valid entry date such as 2026-12-31".to_owned(),
                ))
            }
        }
    }
}

fn valid_entry_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| {
        value[range].bytes().all(|byte| byte.is_ascii_digit())
    };
    if !(digits(0..4) && digits(5..7) && digits(8..10)) {
        return false;
    }
    let Ok(year) = value[0..4].parse::<i64>() else {
        return false;
    };
    let Ok(month) = value[5..7].parse::<i64>() else {
        return false;
    };
    let Ok(day) = value[8..10].parse::<i64>() else {
        return false;
    };
    if !(1..=12).contains(&month) {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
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

fn decimal_ok(text: &str, places: usize, allow_zero: bool) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > 30 {
        return false;
    }
    let (whole, fraction) = match trimmed.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (trimmed, ""),
    };
    if whole.is_empty()
        || !(1..=12).contains(&whole.len())
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > places
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return false;
    }
    allow_zero || trimmed.bytes().any(|byte| (b'1'..=b'9').contains(&byte))
}

fn clean_alloc_id(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 180
        && trimmed
            .chars()
            .all(|ch| !ch.is_control() && !ch.is_whitespace())
}

fn check_evidence(attachments: &[String]) -> Result<(), ManufacturingError> {
    if attachments.len() > 10 || attachments.iter().any(|item| !clean_alloc_id(item)) {
        return Err(ManufacturingError::Invalid(
            "give at most ten clean evidence attachment sets".to_owned(),
        ));
    }
    Ok(())
}

fn check_material_allocations(
    allocations: &[MaterialAllocation],
    tracked: bool,
) -> Result<(), ManufacturingError> {
    if allocations.len() > 500 {
        return Err(ManufacturingError::Invalid(
            "select at most five hundred material lots".to_owned(),
        ));
    }
    if tracked && allocations.is_empty() {
        return Err(ManufacturingError::Invalid(
            "give at least one material lot line".to_owned(),
        ));
    }
    let mut seen: HashSet<(&str, &str)> = HashSet::new();
    for allocation in allocations {
        if !clean_alloc_id(&allocation.product_id)
            || !clean_alloc_id(&allocation.lot_id)
            || !decimal_ok(&allocation.quantity, 3, false)
            || allocation.balance_version < 1
        {
            return Err(ManufacturingError::Invalid(
                "give each material lot a product, lot, positive quantity and current balance version"
                    .to_owned(),
            ));
        }
        if !seen.insert((allocation.product_id.trim(), allocation.lot_id.trim())) {
            return Err(ManufacturingError::Invalid(
                "each material lot may appear only once".to_owned(),
            ));
        }
    }
    Ok(())
}

fn check_output_allocations(
    allocations: &[OutputAllocation],
    tracking_mode: &str,
) -> Result<(), ManufacturingError> {
    if allocations.len() > 500 {
        return Err(ManufacturingError::Invalid(
            "select at most five hundred output lots".to_owned(),
        ));
    }
    if tracking_mode != "none" && allocations.is_empty() {
        return Err(ManufacturingError::Invalid(
            "give at least one output lot line".to_owned(),
        ));
    }
    let mut lots: HashSet<&str> = HashSet::new();
    let mut serials: HashSet<&str> = HashSet::new();
    let mut plain = false;
    for allocation in allocations {
        let identity_ok = [&allocation.lot_code, &allocation.serial_number]
            .iter()
            .all(|identity| match identity {
                None => true,
                Some(text) => {
                    let trimmed = text.trim();
                    (1..=120).contains(&trimmed.chars().count())
                }
            });
        let expiry_ok = match &allocation.expiry_date {
            None => true,
            Some(text) => valid_entry_date(text.trim()),
        };
        let lot_ok = tracking_mode != "lot"
            || allocation
                .lot_code
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty());
        let serial_ok = tracking_mode != "serial"
            || allocation
                .serial_number
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty());
        if !decimal_ok(&allocation.quantity, 3, false)
            || !identity_ok
            || !expiry_ok
            || !lot_ok
            || !serial_ok
        {
            return Err(ManufacturingError::Invalid(
                "give each output lot a positive quantity and a valid lot identity and expiry"
                    .to_owned(),
            ));
        }
        let lot = allocation.lot_code.as_deref().map(str::trim);
        let serial = allocation.serial_number.as_deref().map(str::trim);
        let dup_lot = lot.is_some_and(|value| !lots.insert(value));
        let dup_serial = serial.is_some_and(|value| !serials.insert(value));
        let dup_plain = lot.is_none() && serial.is_none() && plain;
        plain |= lot.is_none() && serial.is_none();
        if dup_lot || dup_serial || dup_plain {
            return Err(ManufacturingError::Invalid(
                "each output lot may appear only once".to_owned(),
            ));
        }
    }
    Ok(())
}

fn production_body(
    id: &str,
    action: &str,
    expected_version: i64,
    reason: &str,
    entry_date: Option<String>,
) -> Value {
    let mut body = serde_json::json!({
        "entity": "order",
        "id": id,
        "action": action,
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    });
    if let Some(entry) = entry_date {
        body["entryDate"] = Value::String(entry);
    }
    body
}

fn reason_ok(reason: &str) -> bool {
    let trimmed = reason.trim();
    (3..=3000).contains(&trimmed.chars().count())
        && trimmed.len() <= 3000
        && !trimmed.chars().any(char::is_control)
}

fn posting_bad() -> ManufacturingError {
    ManufacturingError::Unavailable("malformed manufacturing posting setup".to_owned())
}

fn posting_text(row: &Value, key: &str) -> Result<String, ManufacturingError> {
    row.get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(posting_bad)
}

fn posting_config_of(row: &Value) -> Result<PostingConfig, ManufacturingError> {
    Ok(PostingConfig {
        chart_id: posting_text(row, "chartId")?,
        currency: posting_text(row, "currency")?,
        receivable_account_id: posting_text(row, "receivableAccountId")?,
        payable_account_id: posting_text(row, "payableAccountId")?,
        revenue_account_id: posting_text(row, "revenueAccountId")?,
        inventory_account_id: posting_text(row, "inventoryAccountId")?,
        clearing_account_id: posting_text(row, "clearingAccountId")?,
        cogs_account_id: posting_text(row, "cogsAccountId")?,
        input_tax_account_id: posting_text(row, "inputTaxAccountId")?,
        output_tax_account_id: posting_text(row, "outputTaxAccountId")?,
        cash_account_id: posting_text(row, "cashAccountId")?,
    })
}

fn posting_view_of(body: &str, company: Option<&str>) -> Result<PostingView, ManufacturingError> {
    let data = data_of(body)?;
    let company_id = posting_text(&data, "companyId")?;
    if let Some(want) = company {
        if company_id != want {
            return Err(posting_bad());
        }
    }
    let available = data
        .get("available")
        .and_then(Value::as_bool)
        .ok_or_else(posting_bad)?;
    let can_configure = data
        .get("canConfigure")
        .and_then(Value::as_bool)
        .ok_or_else(posting_bad)?;
    let configured = match data.get("configured") {
        Some(Value::Null) => None,
        Some(Value::Bool(value)) => Some(*value),
        _ => return Err(posting_bad()),
    };
    let version = match data.get("version") {
        Some(Value::Null) => None,
        Some(Value::Number(value)) => Some(value.as_i64().ok_or_else(posting_bad)?),
        _ => return Err(posting_bad()),
    };
    let context_key = match data.get("contextKey") {
        Some(Value::Null) => None,
        Some(Value::String(value)) if valid_context_key(value) => Some(value.clone()),
        _ => return Err(posting_bad()),
    };
    let configuration = match data.get("configuration") {
        Some(Value::Null) => None,
        Some(row) if row.is_object() => Some(posting_config_of(row)?),
        _ => return Err(posting_bad()),
    };
    let chart_rows = data
        .get("charts")
        .and_then(Value::as_array)
        .ok_or_else(posting_bad)?;
    let mut charts = Vec::new();
    for row in chart_rows {
        if !row.is_object() {
            return Err(posting_bad());
        }
        charts.push(PostingChart {
            id: posting_text(row, "id")?,
            name: posting_text(row, "name")?,
            base_currency: posting_text(row, "baseCurrency")?,
        });
    }
    let account_rows = data
        .get("accounts")
        .and_then(Value::as_array)
        .ok_or_else(posting_bad)?;
    let mut accounts = Vec::new();
    for row in account_rows {
        if !row.is_object() {
            return Err(posting_bad());
        }
        accounts.push(PostingAccount {
            id: posting_text(row, "id")?,
            chart_id: posting_text(row, "chartId")?,
            code: posting_text(row, "code")?,
            name: posting_text(row, "name")?,
            category: posting_text(row, "category")?,
            currency: posting_text(row, "currency")?,
            control_kind: posting_text(row, "controlKind")?,
        });
    }
    let expected_sales_defaults = match data.get("expectedSalesDefaults") {
        Some(Value::Null) => None,
        Some(row) if row.is_object() => {
            let defaults_version =
                row.get("version").and_then(Value::as_i64).filter(|v| *v >= 1);
            match (row.get("id").and_then(Value::as_str), defaults_version) {
                (Some(id), Some(edition)) if !id.is_empty() => Some(PostingDefaults {
                    id: id.to_owned(),
                    version: edition,
                }),
                _ => return Err(posting_bad()),
            }
        }
        _ => return Err(posting_bad()),
    };
    let requires_approved_defaults =
        data.get("requiresApprovedDefaults")
            .and_then(Value::as_bool)
            .ok_or_else(posting_bad)?;
    let unsupported_existing_mapping = data
        .get("unsupportedExistingMapping")
        .and_then(Value::as_bool)
        .ok_or_else(posting_bad)?;
    let unavailable_reason = match data.get("unavailableReason") {
        Some(Value::Null) => None,
        Some(Value::String(value))
            if matches!(
                value.as_str(),
                "authority-required"
                    | "purchase-required"
                    | "history-requires-review"
                    | "sales-defaults-required"
            ) =>
        {
            Some(value.clone())
        }
        _ => return Err(posting_bad()),
    };
    let shape_ok = if !available {
        context_key.is_none()
            && configuration.is_none()
            && configured.is_none()
            && version.is_none()
            && !can_configure
            && expected_sales_defaults.is_none()
            && charts.is_empty()
            && accounts.is_empty()
            && matches!(
                unavailable_reason.as_deref(),
                Some("authority-required" | "purchase-required")
            )
    } else if configured == Some(true) {
        version == Some(1) && configuration.is_some() && !can_configure
    } else if configured == Some(false) {
        version == Some(0) && configuration.is_none()
    } else {
        false
    };
    let configure_ok = !can_configure
        || (unavailable_reason.is_none()
            && (!requires_approved_defaults || expected_sales_defaults.is_some()));
    if !shape_ok || !configure_ok {
        return Err(posting_bad());
    }
    let access = access_of_body(body).unwrap_or(Access {
        read: available,
        write: can_configure,
        review: false,
        role: None,
    });
    Ok(PostingView {
        company_id,
        available,
        configured,
        version,
        can_configure,
        context_key,
        configuration,
        charts,
        accounts,
        expected_sales_defaults,
        requires_approved_defaults,
        unsupported_existing_mapping,
        unavailable_reason,
        access,
    })
}

fn posting_command_of(body: &str, company_id: &str) -> Result<PostingCommand, ManufacturingError> {
    let data = data_of(body)?;
    let bad = || {
        ManufacturingError::Unavailable(
            "manufacturing posting receipt does not match the submitted setup".to_owned(),
        )
    };
    let id = data
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(bad)?
        .to_owned();
    let status = data
        .get("status")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(bad)?
        .to_owned();
    let version = data.get("version").and_then(Value::as_i64).ok_or_else(bad)?;
    if id != company_id || status != "configured" || version != 1 {
        return Err(bad());
    }
    Ok(PostingCommand { id, status, version })
}

fn prep_bad() -> ManufacturingError {
    ManufacturingError::Unavailable("malformed manufacturing posting preparation".to_owned())
}

fn prep_bool(row: &Value, key: &str) -> Result<bool, ManufacturingError> {
    row.get(key).and_then(Value::as_bool).ok_or_else(prep_bad)
}

fn prep_opt_bool(row: &Value, key: &str) -> Result<Option<bool>, ManufacturingError> {
    match row.get(key) {
        Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        _ => Err(prep_bad()),
    }
}

fn prep_opt_key(row: &Value) -> Result<Option<String>, ManufacturingError> {
    match row.get("contextKey") {
        Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if valid_context_key(value) => Ok(Some(value.clone())),
        _ => Err(prep_bad()),
    }
}

fn prep_charts(data: &Value) -> Result<Vec<PostingChart>, ManufacturingError> {
    let rows = data
        .get("charts")
        .and_then(Value::as_array)
        .ok_or_else(prep_bad)?;
    let mut charts = Vec::new();
    for row in rows {
        if !row.is_object() {
            return Err(prep_bad());
        }
        charts.push(PostingChart {
            id: posting_text(row, "id").map_err(|_| prep_bad())?,
            name: posting_text(row, "name").map_err(|_| prep_bad())?,
            base_currency: posting_text(row, "baseCurrency").map_err(|_| prep_bad())?,
        });
    }
    Ok(charts)
}

fn prep_accounts(data: &Value) -> Result<Vec<PostingAccount>, ManufacturingError> {
    let rows = data
        .get("accounts")
        .and_then(Value::as_array)
        .ok_or_else(prep_bad)?;
    let mut accounts = Vec::new();
    for row in rows {
        if !row.is_object() {
            return Err(prep_bad());
        }
        accounts.push(PostingAccount {
            id: posting_text(row, "id").map_err(|_| prep_bad())?,
            chart_id: posting_text(row, "chartId").map_err(|_| prep_bad())?,
            code: posting_text(row, "code").map_err(|_| prep_bad())?,
            name: posting_text(row, "name").map_err(|_| prep_bad())?,
            category: posting_text(row, "category").map_err(|_| prep_bad())?,
            currency: posting_text(row, "currency").map_err(|_| prep_bad())?,
            control_kind: posting_text(row, "controlKind").map_err(|_| prep_bad())?,
        });
    }
    Ok(accounts)
}

fn prep_periods(data: &Value) -> Result<Vec<PrepPeriod>, ManufacturingError> {
    let rows = data
        .get("periods")
        .and_then(Value::as_array)
        .ok_or_else(prep_bad)?;
    let mut periods = Vec::new();
    for row in rows {
        if !row.is_object() {
            return Err(prep_bad());
        }
        periods.push(PrepPeriod {
            id: posting_text(row, "id").map_err(|_| prep_bad())?,
            name: posting_text(row, "name").map_err(|_| prep_bad())?,
            start_date: posting_text(row, "startDate").map_err(|_| prep_bad())?,
            end_date: posting_text(row, "endDate").map_err(|_| prep_bad())?,
            state: posting_text(row, "state").map_err(|_| prep_bad())?,
            version: row.get("version").and_then(Value::as_i64).ok_or_else(prep_bad)?,
        });
    }
    Ok(periods)
}

fn prep_rates(data: &Value) -> Result<Vec<PrepRate>, ManufacturingError> {
    let rows = data
        .get("rates")
        .and_then(Value::as_array)
        .ok_or_else(prep_bad)?;
    let mut rates = Vec::new();
    for row in rows {
        if !row.is_object() {
            return Err(prep_bad());
        }
        rates.push(PrepRate {
            id: posting_text(row, "id").map_err(|_| prep_bad())?,
            currency: posting_text(row, "currency").map_err(|_| prep_bad())?,
            effective_date: posting_text(row, "effectiveDate").map_err(|_| prep_bad())?,
            currency_per_usd: posting_text(row, "currencyPerUsd").map_err(|_| prep_bad())?,
            confirmed_at: row
                .get("confirmedAt")
                .and_then(Value::as_i64)
                .ok_or_else(prep_bad)?,
        });
    }
    Ok(rates)
}

fn prep_view_of(body: &str, company: Option<&str>) -> Result<PrepView, ManufacturingError> {
    let data = data_of(body)?;
    let company_id = posting_text(&data, "companyId").map_err(|_| prep_bad())?;
    if let Some(want) = company {
        if company_id != want {
            return Err(prep_bad());
        }
    }
    let available = prep_bool(&data, "available")?;
    let configured = prep_opt_bool(&data, "configured")?;
    let functional_currency =
        posting_text(&data, "functionalCurrency").map_err(|_| prep_bad())?;
    let context_key = prep_opt_key(&data)?;
    let unsupported_existing_mapping = prep_bool(&data, "unsupportedExistingMapping")?;
    let can_create_chart = prep_bool(&data, "canCreateChart")?;
    let can_create_account = prep_bool(&data, "canCreateAccount")?;
    let can_create_period = prep_bool(&data, "canCreatePeriod")?;
    let can_confirm_rate = prep_bool(&data, "canConfirmRate")?;
    let charts = prep_charts(&data)?;
    let accounts = prep_accounts(&data)?;
    let periods = prep_periods(&data)?;
    let rates = prep_rates(&data)?;
    let unavailable_reason = match data.get("unavailableReason") {
        Some(Value::Null) => None,
        Some(Value::String(value))
            if matches!(
                value.as_str(),
                "authority-required" | "purchase-required" | "history-requires-review"
            ) =>
        {
            Some(value.clone())
        }
        _ => return Err(prep_bad()),
    };
    let flags_off = !can_create_chart
        && !can_create_account
        && !can_create_period
        && !can_confirm_rate;
    let shape_ok = if !available {
        configured.is_none()
            && context_key.is_none()
            && flags_off
            && charts.is_empty()
            && accounts.is_empty()
            && periods.is_empty()
            && rates.is_empty()
            && matches!(
                unavailable_reason.as_deref(),
                Some("authority-required" | "purchase-required" | "history-requires-review")
            )
    } else {
        functional_currency == "THB"
            && configured.is_some()
            && context_key.is_some()
            && matches!(
                unavailable_reason.as_deref(),
                None | Some("history-requires-review")
            )
    };
    if !shape_ok {
        return Err(prep_bad());
    }
    let access = access_of_body(body).unwrap_or(Access {
        read: available,
        write: can_create_chart || can_create_account || can_create_period || can_confirm_rate,
        review: can_confirm_rate,
        role: None,
    });
    Ok(PrepView {
        company_id,
        available,
        configured,
        functional_currency,
        context_key,
        unavailable_reason,
        unsupported_existing_mapping,
        can_create_chart,
        can_create_account,
        can_create_period,
        can_confirm_rate,
        charts,
        accounts,
        periods,
        rates,
        access,
    })
}

fn posting_view_from_prep(prep: PrepView) -> PostingView {
    let can_configure = prep.available
        && prep.configured == Some(false)
        && prep.context_key.is_some()
        && prep.unavailable_reason.is_none();
    PostingView {
        version: prep.configured.map(|configured| i64::from(configured)),
        can_configure,
        configuration: None,
        expected_sales_defaults: None,
        requires_approved_defaults: false,
        company_id: prep.company_id,
        available: prep.available,
        configured: prep.configured,
        context_key: prep.context_key,
        charts: prep.charts,
        accounts: prep.accounts,
        unsupported_existing_mapping: prep.unsupported_existing_mapping,
        unavailable_reason: prep.unavailable_reason,
        access: prep.access,
    }
}

fn profiles_view_of(body: &str, company: Option<&str>) -> Result<ProfileView, ManufacturingError> {
    let data = data_of(body)?;
    let company_id = posting_text(&data, "companyId").map_err(|_| prep_bad())?;
    if let Some(want) = company {
        if company_id != want {
            return Err(prep_bad());
        }
    }
    let available = prep_bool(&data, "available")?;
    let can_prepare = prep_bool(&data, "canPrepare")?;
    let unsupported_existing_mapping = prep_bool(&data, "unsupportedExistingMapping")?;
    let context_key = prep_opt_key(&data)?;
    let currency = match data.get("currency") {
        Some(Value::Null) => None,
        Some(Value::String(value)) if value == "THB" => Some(value.clone()),
        _ => return Err(prep_bad()),
    };
    let chart_id = match data.get("chartId") {
        Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        _ => return Err(prep_bad()),
    };
    let unavailable_reason = match data.get("unavailableReason") {
        Some(Value::Null) => None,
        Some(Value::String(value))
            if matches!(
                value.as_str(),
                "authority-required"
                    | "purchase-required"
                    | "posting-mapping-required"
                    | "unsupported-existing-mapping"
            ) =>
        {
            Some(value.clone())
        }
        _ => return Err(prep_bad()),
    };
    let charts = prep_charts(&data)?;
    let account_rows = data
        .get("accounts")
        .and_then(Value::as_array)
        .ok_or_else(prep_bad)?;
    let mut accounts = Vec::new();
    for row in account_rows {
        if !row.is_object() {
            return Err(prep_bad());
        }
        accounts.push(ProfileAccount {
            id: posting_text(row, "id").map_err(|_| prep_bad())?,
            chart_id: posting_text(row, "chartId").map_err(|_| prep_bad())?,
            code: posting_text(row, "code").map_err(|_| prep_bad())?,
            name: posting_text(row, "name").map_err(|_| prep_bad())?,
            category: posting_text(row, "category").map_err(|_| prep_bad())?,
            currency: posting_text(row, "currency").map_err(|_| prep_bad())?,
            control_kind: posting_text(row, "controlKind").map_err(|_| prep_bad())?,
            status: posting_text(row, "status").map_err(|_| prep_bad())?,
        });
    }
    let profile_rows = data
        .get("profiles")
        .and_then(Value::as_array)
        .ok_or_else(prep_bad)?;
    let mut profiles = Vec::new();
    for row in profile_rows {
        if !row.is_object() {
            return Err(prep_bad());
        }
        let version = row.get("version").and_then(Value::as_i64).ok_or_else(prep_bad)?;
        let status = posting_text(row, "status").map_err(|_| prep_bad())?;
        if version < 1 || !matches!(status.as_str(), "draft" | "approved" | "rejected" | "retired") {
            return Err(prep_bad());
        }
        profiles.push(Profile {
            id: posting_text(row, "id").map_err(|_| prep_bad())?,
            status,
            version,
            currency: posting_text(row, "currency").map_err(|_| prep_bad())?,
            chart_id: posting_text(row, "chartId").map_err(|_| prep_bad())?,
            inventory_account_id: posting_text(row, "inventoryAccountId").map_err(|_| prep_bad())?,
            wip_account_id: posting_text(row, "wipAccountId").map_err(|_| prep_bad())?,
            labor_account_id: posting_text(row, "laborAccountId").map_err(|_| prep_bad())?,
            overhead_account_id: posting_text(row, "overheadAccountId").map_err(|_| prep_bad())?,
            scrap_account_id: posting_text(row, "scrapAccountId").map_err(|_| prep_bad())?,
            can_approve: prep_bool(row, "canApprove")?,
            can_reject: prep_bool(row, "canReject")?,
            can_retire: prep_bool(row, "canRetire")?,
        });
    }
    let shape_ok = if !available {
        context_key.is_none()
            && !can_prepare
            && currency.is_none()
            && chart_id.is_none()
            && charts.is_empty()
            && accounts.is_empty()
            && profiles.is_empty()
            && matches!(
                unavailable_reason.as_deref(),
                Some("authority-required" | "purchase-required")
            )
    } else {
        context_key.is_some()
            && matches!(
                unavailable_reason.as_deref(),
                None | Some("posting-mapping-required" | "unsupported-existing-mapping")
            )
            && (!can_prepare
                || (unavailable_reason.is_none()
                    && !unsupported_existing_mapping
                    && currency.as_deref() == Some("THB")
                    && chart_id.is_some()))
    };
    if !shape_ok {
        return Err(prep_bad());
    }
    let access = access_of_body(body).unwrap_or(Access {
        read: available,
        write: can_prepare,
        review: profiles
            .iter()
            .any(|profile| profile.can_approve || profile.can_reject || profile.can_retire),
        role: None,
    });
    Ok(ProfileView {
        company_id,
        available,
        context_key,
        can_prepare,
        unsupported_existing_mapping,
        currency,
        chart_id,
        unavailable_reason,
        charts,
        accounts,
        profiles,
        access,
    })
}

fn existing_view_of(body: &str, company: Option<&str>) -> Result<ExistingView, ManufacturingError> {
    let data = data_of(body)?;
    let company_id = posting_text(&data, "companyId").map_err(|_| prep_bad())?;
    if let Some(want) = company {
        if company_id != want {
            return Err(prep_bad());
        }
    }
    let available = prep_bool(&data, "available")?;
    let schema_available = prep_bool(&data, "schemaAvailable")?;
    let configured = prep_opt_bool(&data, "configured")?;
    let confirmed = prep_opt_bool(&data, "confirmed")?;
    let can_confirm = prep_bool(&data, "canConfirm")?;
    let version = match data.get("version") {
        Some(Value::Null) => None,
        Some(Value::Number(value)) => Some(value.as_i64().ok_or_else(prep_bad)?),
        _ => return Err(prep_bad()),
    };
    let context_key = prep_opt_key(&data)?;
    let configuration = match data.get("configuration") {
        Some(Value::Null) => None,
        Some(row) if row.is_object() => Some(posting_config_of(row).map_err(|_| prep_bad())?),
        _ => return Err(prep_bad()),
    };
    let preview_chart = match data.get("previewChart") {
        Some(Value::Null) => None,
        Some(row) if row.is_object() => Some(PostingChart {
            id: posting_text(row, "id").map_err(|_| prep_bad())?,
            name: posting_text(row, "name").map_err(|_| prep_bad())?,
            base_currency: posting_text(row, "baseCurrency").map_err(|_| prep_bad())?,
        }),
        _ => return Err(prep_bad()),
    };
    let preview_rows = data
        .get("previewAccounts")
        .and_then(Value::as_array)
        .ok_or_else(prep_bad)?;
    let mut preview_accounts = Vec::new();
    for row in preview_rows {
        if !row.is_object() {
            return Err(prep_bad());
        }
        preview_accounts.push(ExistingPreview {
            id: posting_text(row, "id").map_err(|_| prep_bad())?,
            code: posting_text(row, "code").map_err(|_| prep_bad())?,
            name: posting_text(row, "name").map_err(|_| prep_bad())?,
            currency: posting_text(row, "currency").map_err(|_| prep_bad())?,
        });
    }
    let effective_sales = match data.get("effectiveSalesConfiguration") {
        Some(Value::Null) => None,
        Some(row) if row.is_object() => Some(ExistingSales {
            chart_id: posting_text(row, "chartId").map_err(|_| prep_bad())?,
            currency: posting_text(row, "currency").map_err(|_| prep_bad())?,
            receivable_account_id: posting_text(row, "receivableAccountId").map_err(|_| prep_bad())?,
            revenue_account_id: posting_text(row, "revenueAccountId").map_err(|_| prep_bad())?,
            output_tax_account_id: match row.get("outputTaxAccountId") {
                Some(Value::Null) => None,
                Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
                _ => return Err(prep_bad()),
            },
        }),
        _ => return Err(prep_bad()),
    };
    let expected_sales_defaults = match data.get("expectedSalesDefaults") {
        Some(Value::Null) => None,
        Some(row) if row.is_object() => {
            let edition = row.get("version").and_then(Value::as_i64).filter(|v| *v >= 1);
            match (row.get("id").and_then(Value::as_str), edition) {
                (Some(id), Some(edition)) if !id.is_empty() => Some(PostingDefaults {
                    id: id.to_owned(),
                    version: edition,
                }),
                _ => return Err(prep_bad()),
            }
        }
        _ => return Err(prep_bad()),
    };
    let unavailable_reason = match data.get("unavailableReason") {
        Some(Value::Null) => None,
        Some(Value::String(value))
            if matches!(
                value.as_str(),
                "authority-required"
                    | "purchase-required"
                    | "schema-required"
                    | "mapping-required"
                    | "invalid-existing-mapping"
                    | "already-manufacturing-configured"
            ) =>
        {
            Some(value.clone())
        }
        _ => return Err(prep_bad()),
    };
    let shape_ok = if !available {
        context_key.is_none()
            && configuration.is_none()
            && configured.is_none()
            && confirmed.is_none()
            && version.is_none()
            && !can_confirm
            && expected_sales_defaults.is_none()
            && preview_chart.is_none()
            && preview_accounts.is_empty()
            && effective_sales.is_none()
            && matches!(
                unavailable_reason.as_deref(),
                Some("authority-required" | "purchase-required")
            )
    } else {
        confirmed.is_some()
            && context_key.is_some()
            && configured.is_some()
            && matches!(
                unavailable_reason.as_deref(),
                None | Some(
                    "schema-required"
                        | "mapping-required"
                        | "invalid-existing-mapping"
                        | "already-manufacturing-configured"
                )
            )
            && ((confirmed == Some(true) && version == Some(1))
                || (confirmed == Some(false) && version == Some(0)))
            && ((configured == Some(true) && configuration.is_some())
                || (configured == Some(false) && configuration.is_none()))
            && (!can_confirm
                || (schema_available
                    && configured == Some(true)
                    && confirmed == Some(false)
                    && unavailable_reason.is_none()))
    };
    if !shape_ok {
        return Err(prep_bad());
    }
    let access = access_of_body(body).unwrap_or(Access {
        read: available,
        write: can_confirm,
        review: false,
        role: None,
    });
    Ok(ExistingView {
        company_id,
        available,
        schema_available,
        configured,
        confirmed,
        version,
        can_confirm,
        context_key,
        configuration,
        preview_chart,
        preview_accounts,
        effective_sales,
        expected_sales_defaults,
        unavailable_reason,
        access,
    })
}

fn prep_receipt_bad() -> ManufacturingError {
    ManufacturingError::Unavailable(
        "manufacturing posting preparation receipt does not match the submitted change".to_owned(),
    )
}

fn prep_command_of(body: &str) -> Result<PrepCommand, ManufacturingError> {
    let data = data_of(body)?;
    let id = data
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(prep_receipt_bad)?
        .to_owned();
    let status = data
        .get("status")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(prep_receipt_bad)?
        .to_owned();
    let version = data.get("version").and_then(Value::as_i64).ok_or_else(prep_receipt_bad)?;
    Ok(PrepCommand { id, status, version })
}

fn check_prep_base(company_id: &str, context_key: &str) -> Result<(), ManufacturingError> {
    let invalid = |message: &str| ManufacturingError::Invalid(message.to_owned());
    if !clean_alloc_id(company_id) {
        return Err(invalid("reload the posting preparation before continuing"));
    }
    if !valid_context_key(context_key) {
        return Err(invalid(
            "review the current manufacturing posting references before submitting",
        ));
    }
    Ok(())
}

fn check_prep_chart(input: &PrepChartInput) -> Result<(), ManufacturingError> {
    let invalid = |message: &str| ManufacturingError::Invalid(message.to_owned());
    check_prep_base(&input.company_id, &input.context_key)?;
    let name = input.name.trim();
    if !(1..=160).contains(&name.chars().count()) || name.len() > 160 {
        return Err(invalid("give the chart a name"));
    }
    if input.base_currency.trim().to_uppercase() != "THB" {
        return Err(invalid("choose the THB functional currency"));
    }
    if input.accounting_basis.trim().chars().count() > 40 {
        return Err(invalid("accounting basis must be at most 40 characters"));
    }
    Ok(())
}

fn check_prep_account(input: &PrepAccountInput) -> Result<(), ManufacturingError> {
    let invalid = |message: &str| ManufacturingError::Invalid(message.to_owned());
    check_prep_base(&input.company_id, &input.context_key)?;
    if !clean_alloc_id(&input.chart_id) {
        return Err(invalid("choose an actual chart"));
    }
    let code = input.code.trim();
    let name = input.name.trim();
    if !(1..=40).contains(&code.chars().count()) || code.len() > 40 {
        return Err(invalid("give the account a code"));
    }
    if !(1..=160).contains(&name.chars().count()) || name.len() > 160 {
        return Err(invalid("give the account a name"));
    }
    if !matches!(
        input.category.as_str(),
        "asset" | "liability" | "equity" | "revenue" | "expense" | "other_income" | "other_expense"
    ) {
        return Err(invalid("choose the actual account category"));
    }
    if !valid_currency(&input.currency) {
        return Err(invalid("account currency must be three uppercase letters"));
    }
    if !matches!(input.control_kind.as_str(), "none" | "receivable" | "payable" | "bank") {
        return Err(invalid("choose the actual account control role"));
    }
    if input.is_control != (input.control_kind != "none") {
        return Err(invalid("account control role does not match its control flag"));
    }
    Ok(())
}

fn check_prep_period(input: &PrepPeriodInput) -> Result<(), ManufacturingError> {
    let invalid = |message: &str| ManufacturingError::Invalid(message.to_owned());
    check_prep_base(&input.company_id, &input.context_key)?;
    let name = input.name.trim();
    if !(1..=100).contains(&name.chars().count()) || name.len() > 100 {
        return Err(invalid("give the period a name"));
    }
    if !valid_entry_date(input.start_date.trim()) || !valid_entry_date(input.end_date.trim()) {
        return Err(invalid("give valid period start and end dates"));
    }
    if input.start_date.trim() > input.end_date.trim() {
        return Err(invalid("period start must be on or before its end date"));
    }
    Ok(())
}

fn rate_quote_ok(text: &str) -> bool {
    let trimmed = text.trim();
    let (whole, fraction) = match trimmed.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (trimmed, None),
    };
    (1..=20).contains(&whole.len())
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && match fraction {
            None => true,
            Some(fraction) => {
                (1..=18).contains(&fraction.len())
                    && !fraction.is_empty()
                    && fraction.bytes().all(|byte| byte.is_ascii_digit())
            }
        }
}

fn check_prep_rate(input: &PrepRateInput) -> Result<(), ManufacturingError> {
    let invalid = |message: &str| ManufacturingError::Invalid(message.to_owned());
    check_prep_base(&input.company_id, &input.context_key)?;
    if !valid_currency(&input.currency) || input.currency == "USD" {
        return Err(invalid("choose a currency other than USD"));
    }
    if !valid_entry_date(input.effective_date.trim()) {
        return Err(invalid("give a valid rate effective date"));
    }
    if !rate_quote_ok(&input.currency_per_usd) {
        return Err(invalid("give the reviewed amount per USD"));
    }
    if input.note.trim().chars().count() > 500 || input.note.len() > 500 {
        return Err(invalid("rate note must be at most 500 characters"));
    }
    Ok(())
}

fn check_prep_profile(input: &PrepProfileInput) -> Result<(), ManufacturingError> {
    let invalid = |message: &str| ManufacturingError::Invalid(message.to_owned());
    check_prep_base(&input.company_id, &input.context_key)?;
    let ids = [
        &input.chart_id,
        &input.inventory_account_id,
        &input.wip_account_id,
        &input.labor_account_id,
        &input.overhead_account_id,
        &input.scrap_account_id,
    ];
    if ids.iter().any(|id| !clean_alloc_id(id)) {
        return Err(invalid("choose an actual account for every production profile role"));
    }
    if input.wip_account_id.trim() == input.inventory_account_id.trim()
        || input.wip_account_id.trim() == input.labor_account_id.trim()
        || input.wip_account_id.trim() == input.overhead_account_id.trim()
        || input.wip_account_id.trim() == input.scrap_account_id.trim()
    {
        return Err(invalid("WIP must be separate from the other profile accounts"));
    }
    Ok(())
}

fn prep_decision_status(action: &str) -> Option<&'static str> {
    match action {
        "approve" => Some("approved"),
        "reject" => Some("rejected"),
        "retire" => Some("retired"),
        _ => None,
    }
}

fn check_prep_decision(input: &PrepDecisionInput) -> Result<(), ManufacturingError> {
    let invalid = |message: &str| ManufacturingError::Invalid(message.to_owned());
    check_prep_base(&input.company_id, &input.context_key)?;
    if input.expected_version < 1 {
        return Err(invalid("reload the production account profile before reviewing"));
    }
    if prep_decision_status(input.action.trim()).is_none() {
        return Err(invalid("choose a production profile decision"));
    }
    let reason = input.reason.trim();
    if !(3..=3000).contains(&reason.chars().count()) || reason.len() > 3000 {
        return Err(invalid("give a review reason of at least 3 characters"));
    }
    Ok(())
}

fn check_existing_confirm(input: &ExistingConfirmInput) -> Result<(), ManufacturingError> {
    let invalid = |message: &str| ManufacturingError::Invalid(message.to_owned());
    check_prep_base(&input.company_id, &input.context_key)?;
    let reason = input.reason.trim();
    if !(3..=1000).contains(&reason.chars().count()) || reason.len() > 1000 {
        return Err(invalid("give a confirmation reason of at least 3 characters"));
    }
    Ok(())
}

fn initial_bad() -> ManufacturingError {
    ManufacturingError::Unavailable("malformed initial physical stock".to_owned())
}

fn initial_text(row: &Value, key: &str) -> Result<String, ManufacturingError> {
    row.get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(initial_bad)
}

fn initial_nullable(row: &Value, key: &str) -> Result<Option<String>, ManufacturingError> {
    match row.get(key) {
        Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if !value.is_empty() => Ok(Some(value.clone())),
        _ => Err(initial_bad()),
    }
}

fn initial_bool(row: &Value, key: &str) -> Result<bool, ManufacturingError> {
    row.get(key).and_then(Value::as_bool).ok_or_else(initial_bad)
}

fn initial_rows<'a>(row: &'a Value, key: &str) -> Result<&'a Vec<Value>, ManufacturingError> {
    row.get(key).and_then(Value::as_array).ok_or_else(initial_bad)
}

fn initial_lot_of(row: &Value) -> Result<InitialLot, ManufacturingError> {
    if !row.is_object() {
        return Err(initial_bad());
    }
    Ok(InitialLot {
        lot_code: initial_nullable(row, "lotCode")?,
        serial_number: initial_nullable(row, "serialNumber")?,
        manufactured_date: initial_nullable(row, "manufacturedDate")?,
        expiry_date: initial_nullable(row, "expiryDate")?,
        counted_quantity: initial_text(row, "countedQuantity")?,
        unit_cost: initial_nullable(row, "unitCost")?,
    })
}

fn initial_decision_of(row: &Value) -> Result<InitialDecision, ManufacturingError> {
    if !row.is_object() {
        return Err(initial_bad());
    }
    Ok(InitialDecision {
        action: initial_text(row, "action")?,
        reason: initial_nullable(row, "reason")?,
        actor_name: initial_text(row, "actorName")?,
        created_at: row.get("createdAt").and_then(Value::as_i64).ok_or_else(initial_bad)?,
    })
}

fn initial_record_of(row: &Value) -> Result<InitialRecord, ManufacturingError> {
    if !row.is_object() || row.get("sourceKind").and_then(Value::as_str) != Some("manufacturing-initial-physical-stock-count") {
        return Err(initial_bad());
    }
    let version = row.get("version").and_then(Value::as_i64).ok_or_else(initial_bad)?;
    if version < 1 {
        return Err(initial_bad());
    }
    let mut lots = Vec::new();
    for item in initial_rows(row, "lots")? {
        lots.push(initial_lot_of(item)?);
    }
    let mut decisions = Vec::new();
    for item in initial_rows(row, "decisions")? {
        decisions.push(initial_decision_of(item)?);
    }
    Ok(InitialRecord {
        id: initial_text(row, "id")?,
        number: initial_text(row, "number")?,
        status: initial_text(row, "status")?,
        version,
        count_date: initial_text(row, "countDate")?,
        reason: initial_text(row, "reason")?,
        warehouse_id: initial_text(row, "warehouseId")?,
        warehouse_name: initial_text(row, "warehouseName")?,
        product_id: initial_text(row, "productId")?,
        sku: initial_text(row, "sku")?,
        product_name: initial_text(row, "productName")?,
        unit: initial_text(row, "unit")?,
        tracking_mode: initial_text(row, "trackingMode")?,
        counted_quantity: initial_text(row, "countedQuantity")?,
        counted_value: initial_text(row, "countedValue")?,
        unit_cost: initial_nullable(row, "unitCost")?,
        lots,
        journal_id: initial_nullable(row, "journalId")?,
        can_submit: initial_bool(row, "canSubmit")?,
        can_approve: initial_bool(row, "canApprove")?,
        can_post: initial_bool(row, "canPost")?,
        can_reject: initial_bool(row, "canReject")?,
        can_cancel: initial_bool(row, "canCancel")?,
        decisions,
    })
}

const INITIAL_REASONS: [&str; 9] = [
    "purchase-required",
    "stock-authority-required",
    "manufacturing-posting-required",
    "selection-required",
    "selection-unavailable",
    "variance-account-required",
    "period-required",
    "prior-stock-history",
    "schema-required",
];

fn initial_view_of(body: &str, company: Option<&str>) -> Result<InitialView, ManufacturingError> {
    let data = data_of(body)?;
    if !data.is_object() {
        return Err(initial_bad());
    }
    let company_id = initial_text(&data, "companyId")?;
    if let Some(want) = company {
        if company_id != want {
            return Err(initial_bad());
        }
    }
    let available = initial_bool(&data, "available")?;
    let can_prepare = initial_bool(&data, "canPrepare")?;
    let can_create_warehouse = initial_bool(&data, "canCreateWarehouse")?;
    let can_create_product = initial_bool(&data, "canCreateProduct")?;
    let currency = initial_nullable(&data, "currency")?;
    let document_currency = initial_nullable(&data, "documentCurrency")?;
    let context_key = match data.get("contextKey") {
        Some(Value::Null) => None,
        Some(Value::String(value)) if valid_context_key(value) => Some(value.clone()),
        _ => return Err(initial_bad()),
    };
    let unavailable_reason = match &data["unavailableReason"] {
        Value::Null => None,
        Value::String(value) if INITIAL_REASONS.contains(&value.as_str()) => {
            Some(value.clone())
        }
        _ => return Err(initial_bad()),
    };
    let selection_row = data.get("selection").ok_or_else(initial_bad)?;
    if !selection_row.is_object() {
        return Err(initial_bad());
    }
    let selection = InitialSelection {
        warehouse_id: initial_nullable(selection_row, "warehouseId")?,
        product_id: initial_nullable(selection_row, "productId")?,
        count_date: initial_nullable(selection_row, "countDate")?,
    };
    let readiness_row = data.get("readiness").ok_or_else(initial_bad)?;
    if !readiness_row.is_object() {
        return Err(initial_bad());
    }
    let readiness = InitialReadiness {
        schema_available: initial_bool(readiness_row, "schemaAvailable")?,
        posting_configured: initial_bool(readiness_row, "postingConfigured")?,
        variance_account_available: initial_bool(readiness_row, "varianceAccountAvailable")?,
        posting_period_available: initial_bool(readiness_row, "postingPeriodAvailable")?,
    };
    let mut warehouses = Vec::new();
    for row in initial_rows(&data, "warehouses")? {
        if !row.is_object() {
            return Err(initial_bad());
        }
        warehouses.push(InitialWarehouse {
            id: initial_text(row, "id")?,
            name: initial_text(row, "name")?,
            branch_id: initial_text(row, "branchId")?,
        });
    }
    let mut branches = Vec::new();
    for row in initial_rows(&data, "branches")? {
        if !row.is_object() {
            return Err(initial_bad());
        }
        branches.push(InitialBranch {
            id: initial_text(row, "id")?,
            name: initial_text(row, "name")?,
        });
    }
    let mut products = Vec::new();
    for row in initial_rows(&data, "products")? {
        if !row.is_object() {
            return Err(initial_bad());
        }
        products.push(InitialProduct {
            id: initial_text(row, "id")?,
            sku: initial_text(row, "sku")?,
            name: initial_text(row, "name")?,
            unit: initial_text(row, "unit")?,
            tracking_mode: initial_text(row, "trackingMode")?,
        });
    }
    let record = match data.get("record") {
        Some(Value::Null) => None,
        Some(row) => Some(initial_record_of(row)?),
        None => return Err(initial_bad()),
    };
    if !available
        && (context_key.is_some()
            || record.is_some()
            || currency.is_some()
            || can_prepare
            || can_create_warehouse
            || can_create_product
            || !warehouses.is_empty()
            || !branches.is_empty()
            || !products.is_empty())
    {
        return Err(initial_bad());
    }
    if record.is_none()
        && can_prepare
        && !(context_key.is_some()
            && selection.warehouse_id.is_some()
            && selection.product_id.is_some()
            && selection.count_date.is_some())
    {
        return Err(initial_bad());
    }
    let access = access_of_body(body).unwrap_or_default();
    Ok(InitialView {
        company_id,
        available,
        currency,
        document_currency,
        context_key,
        unavailable_reason,
        can_prepare,
        can_create_warehouse,
        can_create_product,
        selection,
        readiness,
        warehouses,
        branches,
        products,
        record,
        access,
    })
}

fn initial_flow_of(body: &str, id: &str) -> Result<InitialFlow, ManufacturingError> {
    let data = data_of(body)?;
    if !data.is_object() || data.get("kind").and_then(Value::as_str) != Some("stock_count") {
        return Err(initial_bad());
    }
    let record_version = data
        .get("recordVersion")
        .and_then(Value::as_i64)
        .ok_or_else(initial_bad)?;
    let version = data.get("version").and_then(Value::as_i64).ok_or_else(initial_bad)?;
    if record_version < 1 || version < 0 {
        return Err(initial_bad());
    }
    if initial_text(&data, "recordId")? != id {
        return Err(initial_bad());
    }
    let mut steps = Vec::new();
    for row in initial_rows(&data, "steps")? {
        if !row.is_object() {
            return Err(initial_bad());
        }
        let primary_name = match row.get("primary") {
            Some(Value::Null) => None,
            Some(person) if person.is_object() => Some(initial_text(person, "name")?),
            _ => return Err(initial_bad()),
        };
        steps.push(InitialFlowStep {
            key: initial_text(row, "key")?,
            action: initial_text(row, "action")?,
            primary_name,
            blocker: initial_nullable(row, "blocker")?,
        });
    }
    Ok(InitialFlow {
        kind: "stock_count".to_owned(),
        record_id: id.to_owned(),
        record_version,
        version,
        can_act: initial_bool(&data, "canAct")?,
        can_manage: initial_bool(&data, "canManage")?,
        blocker: initial_nullable(&data, "blocker")?,
        steps,
    })
}

fn initial_receipt_of(
    body: &str,
    want_status: Option<&str>,
    want_version: i64,
) -> Result<InitialReceipt, ManufacturingError> {
    let data = data_of(body)?;
    let bad = || ManufacturingError::Unavailable("malformed initial physical stock receipt".to_owned());
    if !data.is_object() {
        return Err(bad());
    }
    let id = data
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(bad)?
        .to_owned();
    let status = match data.get("status") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        _ => return Err(bad()),
    };
    let version = data.get("version").and_then(Value::as_i64).ok_or_else(bad)?;
    let journal_id = match data.get("journalId") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        _ => return Err(bad()),
    };
    if version != want_version || (want_status.is_some() && status.as_deref() != want_status) {
        return Err(bad());
    }
    Ok(InitialReceipt {
        id,
        status,
        version,
        journal_id,
    })
}

fn wire_qty_ok(text: &str, places: usize) -> bool {
    let trimmed = text.trim();
    let (whole, fraction) = match trimmed.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (trimmed, ""),
    };
    (1..=12).contains(&whole.len())
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && (!trimmed.contains('.') || !fraction.is_empty())
        && fraction.len() <= places
        && fraction.bytes().all(|byte| byte.is_ascii_digit())
        && trimmed.len() <= 30
}

fn check_prepare(input: &PrepareInitial) -> Result<(), ManufacturingError> {
    let invalid = |message: &str| ManufacturingError::Invalid(message.to_owned());
    if !valid_context_key(&input.context_key) {
        return Err(invalid("review the physical-count sources before preparing"));
    }
    if !clean_alloc_id(&input.warehouse_id) || !valid_entry_date(input.count_date.trim()) {
        return Err(invalid("choose an actual warehouse and count date"));
    }
    let reason = input.reason.trim();
    if !(5..=2000).contains(&reason.chars().count()) || reason.len() > 2000 {
        return Err(invalid("give count evidence of at least 5 characters"));
    }
    if input.lines.len() != 1 {
        return Err(invalid("prepare exactly one stock item"));
    }
    let line = &input.lines[0];
    if !clean_alloc_id(&line.product_id) || !wire_qty_ok(&line.counted_quantity, 3) {
        return Err(invalid("give the stock item and a positive counted quantity"));
    }
    if let Some(cost) = &line.unit_cost {
        if !wire_qty_ok(cost, 2) {
            return Err(invalid("give a valid unit cost"));
        }
    }
    if line.allocations.len() > 500 {
        return Err(invalid("select at most five hundred lots"));
    }
    for allocation in &line.allocations {
        let lot_ok = match &allocation.lot_code {
            None => true,
            Some(text) => (1..=100).contains(&text.trim().chars().count()),
        };
        let serial_ok = match &allocation.serial_number {
            None => true,
            Some(text) => (1..=160).contains(&text.trim().chars().count()),
        };
        let lot_id_ok = match &allocation.lot_id {
            None => true,
            Some(text) => clean_alloc_id(text),
        };
        let date_ok = |text: &str| text.trim().is_empty() || valid_entry_date(text.trim());
        if !lot_ok
            || !serial_ok
            || !lot_id_ok
            || !date_ok(&allocation.manufactured_date)
            || !date_ok(&allocation.expiry_date)
            || !wire_qty_ok(&allocation.counted_quantity, 3)
        {
            return Err(invalid("give each lot a valid identity, dates and quantity"));
        }
        if let Some(cost) = &allocation.unit_cost {
            if !wire_qty_ok(cost, 2) {
                return Err(invalid("give a valid lot unit cost"));
            }
        }
    }
    Ok(())
}

fn initial_status(action: &str) -> Option<&'static str> {
    Some(match action {
        "submit" => "submitted",
        "approve" => "approved",
        "post" => "posted",
        "reject" => "rejected",
        "cancel" => "cancelled",
        _ => return None,
    })
}

fn valid_context_key(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn valid_currency(value: &str) -> bool {
    value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase())
}

fn check_posting_input(input: &PostingInput) -> Result<(), ManufacturingError> {
    let invalid = |message: &str| ManufacturingError::Invalid(message.to_owned());
    if !clean_alloc_id(&input.company_id) {
        return Err(invalid("reload the posting setup before continuing"));
    }
    if !valid_context_key(&input.context_key) {
        return Err(invalid(
            "review the current manufacturing posting references before starting a new setup",
        ));
    }
    if !clean_alloc_id(&input.chart_id) {
        return Err(invalid("choose an actual chart"));
    }
    if !valid_currency(&input.currency) {
        return Err(invalid("document currency must be three uppercase letters"));
    }
    let reason = input.reason.trim();
    if !(3..=1000).contains(&reason.chars().count()) || reason.len() > 1000 {
        return Err(invalid("give a setup reason of at least 3 characters"));
    }
    let accounts = [
        &input.receivable_account_id,
        &input.payable_account_id,
        &input.revenue_account_id,
        &input.inventory_account_id,
        &input.clearing_account_id,
        &input.cogs_account_id,
        &input.input_tax_account_id,
        &input.output_tax_account_id,
        &input.cash_account_id,
    ];
    if accounts.iter().any(|id| !clean_alloc_id(id)) {
        return Err(invalid("choose an actual account for every posting role"));
    }
    if let Some(defaults) = &input.expected_sales_defaults {
        if !clean_alloc_id(&defaults.id) || defaults.version < 1 {
            return Err(invalid("reload the approved sales defaults before continuing"));
        }
    }
    Ok(())
}

fn access_of_body(body: &str) -> Option<Access> {
    let root: Value = serde_json::from_str(body).ok()?;
    let context = root.get("context")?;
    let permissions = context.get("permissions")?.as_array()?;
    let has = |name: &str| permissions.iter().any(|item| item.as_str() == Some(name));
    Some(Access {
        read: has("records.read"),
        write: has("records.write"),
        review: has("records.review"),
        role: context
            .get("role")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned),
    })
}

fn merged_access(first: Option<Access>, second: Option<Access>) -> Option<Access> {
    match (first, second) {
        (Some(a), Some(b)) => Some(Access {
            read: a.read && b.read,
            write: a.write && b.write,
            review: a.review && b.review,
            role: if a.role == b.role { a.role } else { None },
        }),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

fn data_of(body: &str) -> Result<Value, ManufacturingError> {
    let root: Value = serde_json::from_str(body)
        .map_err(|error| ManufacturingError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| ManufacturingError::Unavailable("missing data envelope".into()))
}

fn work_role_option_of(row: &Value) -> Option<WorkRoleOption> {
    Some(WorkRoleOption {
        assignment_id: text_req(row, &["id"])?,
        assignment_version: num_req(row, &["version"])?,
        label: text_req(row, &["label"])?,
        role: text_req(row, &["role"])?,
        href: text_req(row, &["href"])?,
    })
}

fn work_role_choices_of(data: &Value, company_id: &str) -> Option<WorkRoleChoices> {
    if data.get("companyId")?.as_str()? != company_id {
        return None;
    }
    let revision = num_req(data, &["revision"])?;
    if !(0..=9_007_199_254_740_991).contains(&revision) {
        return None;
    }
    let valid = data.get("valid")?.as_bool()?;
    let rows = data.get("options")?.as_array()?;
    let mut options = Vec::new();
    let mut seen_ids = HashSet::new();
    for row in rows {
        match row.get("companyId").and_then(Value::as_str) {
            Some(seen) if seen == company_id => {}
            Some(_) => continue,
            None => return None,
        }
        let option = work_role_option_of(row)?;
        if !seen_ids.insert(option.assignment_id.clone()) {
            return None;
        }
        options.push(option);
    }
    let (selected_id, selected_version) = if valid {
        let selected_id = data.get("assignmentId")?.as_str()?;
        let selected_version = data.get("assignmentVersion")?.as_i64()?;
        if !work_role_id_ok(selected_id)
            || !(1..=9_007_199_254_740_991).contains(&selected_version)
            || !options.iter().any(|option| {
                option.assignment_id == selected_id
                    && option.assignment_version == selected_version
            })
        {
            return None;
        }
        (Some(selected_id.to_owned()), Some(selected_version))
    } else {
        if data
            .get("assignmentId")
            .is_some_and(|value| !value.is_null())
            || data
                .get("assignmentVersion")
                .is_some_and(|value| !value.is_null())
        {
            return None;
        }
        (None, None)
    };
    Some(WorkRoleChoices {
        company_id: company_id.to_owned(),
        revision,
        selected_id,
        selected_version,
        valid,
        options,
    })
}

fn work_role_selected_of(data: &Value, company_id: &str) -> Option<WorkRoleSelected> {
    if data.get("companyId")?.as_str()? != company_id {
        return None;
    }
    let assignment_id = text_req(data, &["assignmentId"])?;
    let revision = num_req(data, &["revision"])?;
    let href = text_req(data, &["href"])?;
    if !work_role_id_ok(&assignment_id)
        || !(0..=9_007_199_254_740_991).contains(&revision)
        || !work_role_href_ok(&href)
    {
        return None;
    }
    Some(WorkRoleSelected {
        assignment_id,
        revision,
        href,
        company_id: company_id.to_owned(),
    })
}

fn product_entry_choices_of(data: &Value) -> Option<Vec<ProductEntryChoice>> {
    let rows = data.get("workspaces")?.as_array()?;
    let mut choices = Vec::new();
    for row in rows {
        let product_id = text_req(row, &["productId"])?;
        if product_id != "manufacturing" {
            continue;
        }
        choices.push(ProductEntryChoice {
            product_id,
            href: text_req(row, &["key"])?,
            holding_slug: row.get("scope")?.get("holdingSlug")?.as_str()?.to_owned(),
        });
    }
    Some(choices)
}

impl<T: Transport + Send + Sync> ManufacturingPort for HttpManufacturingPort<T> {
    fn access<'a>(&'a self) -> Fut<'a, Access> {
        Box::pin(async move {
            if let Ok(slot) = self.seen.lock() {
                if let Some(found) = slot.as_ref() {
                    return Ok(found.clone());
                }
            }
            match self.get("/production/orders") {
                Ok(_) => {
                    if let Ok(slot) = self.seen.lock() {
                        if let Some(found) = slot.as_ref() {
                            return Ok(found.clone());
                        }
                    }
                    Err(ManufacturingError::Unavailable(
                        "access stamp unavailable".to_owned(),
                    ))
                }
                Err(ManufacturingError::Forbidden) => {
                    self.store_access_value(Access::none());
                    Ok(Access::none())
                }
                Err(error) => Err(error),
            }
        })
    }

    fn work_role_choices<'a>(&'a self, company_id: &'a str) -> Fut<'a, WorkRoleChoices> {
        Box::pin(async move {
            let reply = self.get_work_roles(company_id)?;
            let data = data_of(&reply.body)?;
            work_role_choices_of(&data, company_id).ok_or_else(|| {
                ManufacturingError::Unavailable("malformed work role choices".to_owned())
            })
        })
    }

    fn select_work_role<'a>(
        &'a self,
        company_id: &'a str,
        assignment_id: &'a str,
        assignment_version: i64,
        revision: i64,
    ) -> Fut<'a, WorkRoleSelected> {
        Box::pin(async move {
            if !work_role_select_input_ok(company_id, assignment_id, assignment_version, revision)
            {
                return Err(ManufacturingError::Invalid(
                    "invalid work role selection".to_owned(),
                ));
            }
            let body = serde_json::json!({
                "assignmentId": assignment_id,
                "assignmentVersion": assignment_version,
                "revision": revision,
            });
            let reply = self.post_work_role(company_id, &body)?;
            let data = data_of(&reply.body)?;
            work_role_selected_of(&data, company_id).ok_or_else(|| {
                ManufacturingError::Unavailable("malformed work role selection".to_owned())
            })
        })
    }

    fn product_entry_choices<'a>(&'a self) -> Fut<'a, Vec<ProductEntryChoice>> {
        Box::pin(async move {
            let reply = self.get_product_entry()?;
            let data = data_of(&reply.body)?;
            product_entry_choices_of(&data).ok_or_else(|| {
                ManufacturingError::Unavailable("malformed product entry choices".to_owned())
            })
        })
    }

    fn list_specs<'a>(&'a self) -> Fut<'a, SpecPage> {
        Box::pin(async move {
            let reply = self.get("/manufacturing/specifications")?;
            let access = access_of_body(&reply.body).unwrap_or_default();
            let data = data_of(&reply.body)?;
            let items = specs_of(rows_of(data.get("specifications"), "specifications")?)?;
            Ok(SpecPage { items, access })
        })
    }

    fn get_spec<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Spec>> {
        Box::pin(async move {
            self.check_record(id, "specification id is required")?;
            let suffix = format!("/manufacturing/specifications?specification={}", escape(id));
            let reply = match self.get(&suffix) {
                Ok(reply) => reply,
                Err(ManufacturingError::NotFound) => return Ok(None),
                Err(error) => return Err(error),
            };
            let data = data_of(&reply.body)?;
            let items = specs_of(rows_of(data.get("specifications"), "specifications")?)?;
            one_spec(items, id)
        })
    }

    fn spec_detail<'a>(&'a self, id: &'a str) -> Fut<'a, SpecDetail> {
        Box::pin(async move {
            self.check_record(id, "specification id is required")?;
            let suffix = format!("/manufacturing/specifications?specification={}", escape(id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let rows = rows_of(data.get("specifications"), "specifications")?;
            if rows.len() != 1 {
                return Err(ManufacturingError::Unavailable(
                    "malformed specification record".to_owned(),
                ));
            }
            let row = &rows[0];
            let spec = spec_of(row).ok_or_else(|| {
                ManufacturingError::Unavailable("malformed specification row".to_owned())
            })?;
            if spec.id != id {
                return Err(ManufacturingError::Unavailable(
                    "specification id mismatch".to_owned(),
                ));
            }
            spec_detail_of(row, id)
        })
    }

    fn list_scenarios<'a>(&'a self) -> Fut<'a, ScenarioPage> {
        Box::pin(async move {
            let reply = self.get("/planning/workspace")?;
            let access = access_of_body(&reply.body).unwrap_or_default();
            let data = data_of(&reply.body)?;
            let items = scenarios_of(rows_of(data.get("scenarios"), "scenarios")?)?;
            Ok(ScenarioPage { items, access })
        })
    }

    fn get_scenario<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Scenario>> {
        Box::pin(async move {
            self.check_record(id, "planning scenario id is required")?;
            let reply = match self.get("/planning/workspace") {
                Ok(reply) => reply,
                Err(ManufacturingError::NotFound) => return Ok(None),
                Err(error) => return Err(error),
            };
            let data = data_of(&reply.body)?;
            let items = scenarios_of(rows_of(data.get("scenarios"), "scenarios")?)?;
            one_scenario(items, id)
        })
    }

    fn scenario_detail<'a>(&'a self, id: &'a str) -> Fut<'a, ScenarioDetail> {
        Box::pin(async move {
            self.check_record(id, "planning scenario id is required")?;
            let reply = self.get("/planning/workspace")?;
            let data = data_of(&reply.body)?;
            let rows = rows_of(data.get("scenarios"), "scenarios")?;
            let mut found = rows
                .iter()
                .filter(|row| row.get("id").and_then(Value::as_str) == Some(id));
            let row = found.next().ok_or(ManufacturingError::NotFound)?;
            if found.next().is_some() {
                return Err(ManufacturingError::Unavailable(
                    "malformed planning scenario record".to_owned(),
                ));
            }
            let scenario = scenario_of(row).ok_or_else(|| {
                ManufacturingError::Unavailable("malformed planning scenario row".to_owned())
            })?;
            if scenario.id != id {
                return Err(ManufacturingError::Unavailable(
                    "planning scenario id mismatch".to_owned(),
                ));
            }
            scenario_detail_of(row, id)
        })
    }

    fn create_spec<'a>(&'a self, input: &'a CreateSpec, key: &'a str) -> Fut<'a, SpecCommand> {
        Box::pin(async move {
            check_key(key)?;
            let lines: Vec<Value> = input
                .lines
                .iter()
                .map(|line| {
                    let mut row = serde_json::json!({
                        "productId": line.product_id,
                        "quantity": line.quantity,
                    });
                    if let Some(group) = &line.substitution_group {
                        row["substitutionGroup"] = Value::String(group.clone());
                    }
                    row
                })
                .collect();
            let operations: Vec<Value> = input
                .operations
                .iter()
                .map(|operation| {
                    serde_json::json!({
                        "resourceId": operation.resource_id,
                        "name": operation.name,
                        "setupMinutes": operation.setup_minutes,
                        "runMinutesPerBatch": operation.run_minutes_per_batch,
                    })
                })
                .collect();
            let body = serde_json::json!({
                "name": input.name,
                "mode": input.mode,
                "outputProductId": input.output_product_id,
                "batchQuantity": input.batch_quantity,
                "expectedYieldBps": input.expected_yield_bps,
                "lines": lines,
                "operations": operations,
            });
            let reply = self.post("/manufacturing/specifications", key, &body)?;
            let done = command_of(&reply.body)?;
            if done.id != format!("mfg-spec-{key}") || done.status != "draft" || done.version != 1 {
                return Err(ManufacturingError::Unavailable(
                    "specification command result does not match the submitted change".to_owned(),
                ));
            }
            Ok(done)
        })
    }

    fn review_spec<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, SpecCommand> {
        Box::pin(async move {
            self.check_record(id, "specification id is required")?;
            check_key(key)?;
            if !matches!(action, "approve" | "reject" | "retire") {
                return Err(ManufacturingError::Invalid(
                    "choose approve, reject or retire".to_owned(),
                ));
            }
            if expected_version < 1 {
                return Err(ManufacturingError::Invalid(
                    "reload the specification before reviewing".to_owned(),
                ));
            }
            if !reason_ok(reason) {
                return Err(ManufacturingError::Invalid(
                    "give a review reason of at least 3 characters".to_owned(),
                ));
            }
            let body = serde_json::json!({
                "action": action,
                "expectedVersion": expected_version,
                "reason": reason.trim(),
            });
            let suffix = format!("/manufacturing/specifications/{}", escape(id));
            let reply = self.post(&suffix, key, &body)?;
            let done = command_of(&reply.body)?;
            let status = match action {
                "approve" => "approved",
                "reject" => "rejected",
                _ => "retired",
            };
            let version_ok = expected_version.checked_add(1) == Some(done.version);
            if done.id != id || !version_ok || done.status != status {
                return Err(ManufacturingError::Unavailable(
                    "specification command result does not match the submitted change"
                        .to_owned(),
                ));
            }
            Ok(done)
        })
    }

    fn calculate_scenario<'a>(
        &'a self,
        input: &'a CalculateScenario,
        key: &'a str,
    ) -> Fut<'a, CalculateCommand> {
        Box::pin(async move {
            check_key(key)?;
            if input.warehouse_id.trim().is_empty() {
                return Err(ManufacturingError::Invalid(
                    "warehouse id is required".to_owned(),
                ));
            }
            if input.specification_id.trim().is_empty() {
                return Err(ManufacturingError::Invalid(
                    "specification id is required".to_owned(),
                ));
            }
            if input.specification_version < 1 {
                return Err(ManufacturingError::Invalid(
                    "reload the approved specification before calculating".to_owned(),
                ));
            }
            if input.demand_quantity.trim().is_empty() {
                return Err(ManufacturingError::Invalid(
                    "demand quantity is required".to_owned(),
                ));
            }
            if input.due_date.trim().is_empty() {
                return Err(ManufacturingError::Invalid("due date is required".to_owned()));
            }
            if input.capacity_minutes < 0 {
                return Err(ManufacturingError::Invalid(
                    "capacity minutes must be zero or more".to_owned(),
                ));
            }
            let comparison_id = match &input.comparison_scenario_id {
                Some(id) if clean_alloc_id(id) => Some(id.trim().to_owned()),
                Some(_) => {
                    return Err(ManufacturingError::Invalid(
                        "comparison scenario id is invalid".to_owned(),
                    ));
                }
                None => None,
            };
            let mut body = serde_json::json!({
                "warehouseId": input.warehouse_id,
                "specificationId": input.specification_id,
                "specificationVersion": input.specification_version,
                "demandQuantity": input.demand_quantity,
                "dueDate": input.due_date,
                "capacityMinutes": input.capacity_minutes,
            });
            if let Some(start) = &input.start_date {
                body["startDate"] = Value::String(start.clone());
            }
            if let Some(id) = &comparison_id {
                body["comparisonScenarioId"] = Value::String(id.clone());
            }
            let reply = self.post("/planning/scenarios", key, &body)?;
            let done = calculate_of(&reply.body)?;
            if done.id != format!("plan-{key}")
                || done.recommendation_id != format!("plan-recommendation-{key}")
                || done.status != "calculated"
                || done.version != 1
            {
                return Err(ManufacturingError::Unavailable(
                    "planning command result does not match the submitted change".to_owned(),
                ));
            }
            if comparison_id.as_deref()
                != done
                    .comparison
                    .as_ref()
                    .map(|comparison| comparison.scenario_id.as_str())
            {
                return Err(ManufacturingError::Unavailable(
                    "planning command result does not match the submitted change".to_owned(),
                ));
            }
            Ok(done)
        })
    }

    fn cancel_scenario<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, ScenarioCommand> {
        Box::pin(async move {
            self.check_record(id, "planning scenario id is required")?;
            check_key(key)?;
            if expected_version < 1 {
                return Err(ManufacturingError::Invalid(
                    "reload the planning scenario before cancelling".to_owned(),
                ));
            }
            if !reason_ok(reason) {
                return Err(ManufacturingError::Invalid(
                    "give a cancellation reason of at least 3 characters".to_owned(),
                ));
            }
            let body = serde_json::json!({
                "action": "cancel",
                "expectedVersion": expected_version,
                "reason": reason.trim(),
            });
            let suffix = format!("/planning/scenarios/{}", escape(id));
            let reply = self.post(&suffix, key, &body)?;
            let done = scenario_command_of(&reply.body)?;
            let version_ok = expected_version.checked_add(1) == Some(done.version);
            if done.id != id || !version_ok || done.status != "cancelled" {
                return Err(ManufacturingError::Unavailable(
                    "planning command result does not match the submitted change".to_owned(),
                ));
            }
            Ok(done)
        })
    }

    fn list_recommendations<'a>(&'a self) -> Fut<'a, RecommendationPage> {
        Box::pin(async move {
            let reply = self.get("/planning/workspace")?;
            let access = access_of_body(&reply.body).unwrap_or_default();
            let data = data_of(&reply.body)?;
            let items = recommendations_of(rows_of(data.get("recommendations"), "recommendations")?)?;
            Ok(RecommendationPage { items, access })
        })
    }

    fn list_scenario_recommendations<'a>(
        &'a self,
        scenario_id: &'a str,
    ) -> Fut<'a, RecommendationPage> {
        Box::pin(async move {
            self.check_record(scenario_id, "planning scenario id is required")?;
            let reply = self.get("/planning/workspace")?;
            let access = access_of_body(&reply.body).unwrap_or_default();
            let data = data_of(&reply.body)?;
            let scenarios = scenarios_of(rows_of(data.get("scenarios"), "scenarios")?)?;
            let mut found = scenarios.iter().filter(|item| item.id == scenario_id);
            if found.next().is_none() {
                return Err(ManufacturingError::NotFound);
            }
            if found.next().is_some() {
                return Err(ManufacturingError::Unavailable(
                    "malformed planning scenario record".to_owned(),
                ));
            }
            let items =
                recommendations_of(rows_of(data.get("recommendations"), "recommendations")?)?;
            let items = items
                .into_iter()
                .filter(|rec| rec.scenario_id == scenario_id)
                .collect();
            Ok(RecommendationPage { items, access })
        })
    }

    fn get_recommendation<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Recommendation>> {
        Box::pin(async move {
            self.check_record(id, "recommendation id is required")?;
            let reply = match self.get("/planning/workspace") {
                Ok(reply) => reply,
                Err(ManufacturingError::NotFound) => return Ok(None),
                Err(error) => return Err(error),
            };
            let data = data_of(&reply.body)?;
            let items =
                recommendations_of(rows_of(data.get("recommendations"), "recommendations")?)?;
            one_recommendation(items, id)
        })
    }

    fn review_recommendation<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, RecommendationCommand> {
        Box::pin(async move {
            self.check_record(id, "recommendation id is required")?;
            check_key(key)?;
            if !matches!(action, "approve" | "reject") {
                return Err(ManufacturingError::Invalid(
                    "choose approve or reject".to_owned(),
                ));
            }
            if expected_version < 1 {
                return Err(ManufacturingError::Invalid(
                    "reload the recommendation before reviewing".to_owned(),
                ));
            }
            if !reason_ok(reason) {
                return Err(ManufacturingError::Invalid(
                    "give a review reason of at least 3 characters".to_owned(),
                ));
            }
            let body = serde_json::json!({
                "action": action,
                "expectedVersion": expected_version,
                "reason": reason.trim(),
            });
            let suffix = format!("/planning/recommendations/{}", escape(id));
            let reply = self.post(&suffix, key, &body)?;
            let done = rec_command_of(&reply.body)?;
            let status = if action == "approve" {
                "approved"
            } else {
                "rejected"
            };
            let version_ok = expected_version.checked_add(1) == Some(done.version);
            if done.id != id || !version_ok || done.status != status {
                return Err(ManufacturingError::Unavailable(
                    "recommendation command result does not match the submitted change"
                        .to_owned(),
                ));
            }
            Ok(done)
        })
    }

    fn list_order_events<'a>(&'a self, order_id: &'a str) -> Fut<'a, OrderEventPage> {
        Box::pin(async move {
            self.check_record(order_id, "work order id is required")?;
            check_order_read(order_id)?;
            let suffix = format!("/production/orders/{}/events", escape(order_id));
            let reply = self.get(&suffix)?;
            let access = access_of_body(&reply.body).unwrap_or_default();
            let data = data_of(&reply.body)?;
            let rows = data
                .as_array()
                .ok_or_else(|| ManufacturingError::Unavailable("missing events list".to_owned()))?;
            let items = order_events_of(rows)?;
            if items.iter().any(|event| event.order_id != order_id) {
                return Err(ManufacturingError::Unavailable(
                    "production event order mismatch".to_owned(),
                ));
            }
            Ok(OrderEventPage { items, access })
        })
    }

    fn list_orders<'a>(&'a self) -> Fut<'a, OrderPage> {
        Box::pin(async move {
            let reply = self.get("/production/orders")?;
            let access = access_of_body(&reply.body).unwrap_or_default();
            let data = data_of(&reply.body)?;
            let rows = data.as_array().ok_or_else(|| {
                ManufacturingError::Unavailable("missing orders list".to_owned())
            })?;
            let items = orders_of(rows)?;
            Ok(OrderPage { items, access })
        })
    }

    fn get_order<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Order>> {
        Box::pin(async move {
            self.check_record(id, "work order id is required")?;
            check_order_read(id)?;
            let suffix = format!("/production/orders/{}", escape(id));
            let reply = match self.get(&suffix) {
                Ok(reply) => reply,
                Err(ManufacturingError::NotFound) => return Ok(None),
                Err(error) => return Err(error),
            };
            let data = data_of(&reply.body)?;
            let order = order_of(&data).ok_or_else(|| {
                ManufacturingError::Unavailable("malformed work order row".to_owned())
            })?;
            if order.id != id {
                return Err(ManufacturingError::Unavailable(
                    "work order id mismatch".to_owned(),
                ));
            }
            if matches!(access_of_body(&reply.body), Some(found) if !found.read) {
                return Err(ManufacturingError::Forbidden);
            }
            Ok(Some(order))
        })
    }

    fn order_detail<'a>(&'a self, id: &'a str) -> Fut<'a, OrderDetail> {
        Box::pin(async move {
            self.check_record(id, "work order id is required")?;
            check_order_read(id)?;
            let suffix = format!("/production/orders/{}", escape(id));
            let reply = self.get(&suffix)?;
            let order_access = access_of_body(&reply.body);
            let data = data_of(&reply.body)?;
            let order = order_of(&data).ok_or_else(|| {
                ManufacturingError::Unavailable("malformed work order row".to_owned())
            })?;
            if order.id != id {
                return Err(ManufacturingError::Unavailable(
                    "work order id mismatch".to_owned(),
                ));
            }
            let events_suffix = format!("/production/orders/{}/events", escape(id));
            let events_reply = self.get(&events_suffix)?;
            let merged = merged_access(order_access, access_of_body(&events_reply.body));
            if let Some(value) = &merged {
                self.store_access_value(value.clone());
            }
            if matches!(&merged, Some(found) if !found.read) {
                return Err(ManufacturingError::Forbidden);
            }
            let access = merged.unwrap_or_default();
            let events_data = data_of(&events_reply.body)?;
            let rows = events_data.as_array().ok_or_else(|| {
                ManufacturingError::Unavailable("missing events list".to_owned())
            })?;
            let events = order_events_of(rows)?;
            if events.iter().any(|event| event.order_id != id) {
                return Err(ManufacturingError::Unavailable(
                    "production event order mismatch".to_owned(),
                ));
            }
            Ok(OrderDetail {
                order,
                events,
                access,
            })
        })
    }

    fn cancel_order<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            self.check_record(id, "work order id is required")?;
            check_key(key)?;
            if expected_version < 1 {
                return Err(ManufacturingError::Invalid(
                    "reload the work order before cancelling".to_owned(),
                ));
            }
            if !reason_ok(reason) {
                return Err(ManufacturingError::Invalid(
                    "give a cancellation reason of at least 3 characters".to_owned(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": expected_version,
                "reason": reason.trim(),
            });
            let suffix = format!("/manufacturing/orders/{}/cancel", escape(id));
            let reply = self.post(&suffix, key, &body)?;
            let done = bound_order_status(&reply.body, id, expected_version, "cancelled")?;
            let events_suffix = format!("/production/orders/{}/events", escape(id));
            let stored = self.get(&events_suffix)?;
            let data = data_of(&stored.body)?;
            let rows = data.as_array().ok_or_else(|| {
                ManufacturingError::Unavailable("missing events list".to_owned())
            })?;
            let items = order_events_of(rows)?;
            let mismatch = || {
                ManufacturingError::Unavailable(
                    "work order command result does not match the submitted change".to_owned(),
                )
            };
            if items.iter().any(|event| event.order_id != id) {
                return Err(mismatch());
            }
            if !cancel_event_ok(&items, &done, reason, key, self.context_user.as_deref()) {
                return Err(mismatch());
            }
            Ok(done)
        })
    }

    fn scrap_order<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            self.check_record(id, "work order id is required")?;
            check_key(key)?;
            if expected_version < 1 {
                return Err(ManufacturingError::Invalid(
                    "reload the work order before scrapping".to_owned(),
                ));
            }
            if !reason_ok(reason) {
                return Err(ManufacturingError::Invalid(
                    "give a scrap reason of at least 3 characters".to_owned(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": expected_version,
                "reason": reason.trim(),
            });
            let suffix = format!("/manufacturing/orders/{}/scrap", escape(id));
            let reply = self.post(&suffix, key, &body)?;
            bound_order_command(&reply.body, id, expected_version, true)
        })
    }

    fn reserve_order<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        expires_at: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            check_key(key)?;
            let entry = order_common(id, expected_version, reason, entry_date)?;
            if expires_at < 1 {
                return Err(ManufacturingError::Invalid(
                    "give a future reservation expiry".to_owned(),
                ));
            }
            let mut body = production_body(id, "reserve", expected_version, reason, entry);
            body["expiresAt"] = Value::from(expires_at);
            let reply = self.post("/production", key, &body)?;
            bound_production_status(&reply.body, id, expected_version, "reserved")
        })
    }

    fn issue_order<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        allocations: &'a [MaterialAllocation],
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            self.issue_order_tracked(
                id,
                expected_version,
                reason,
                entry_date,
                allocations,
                false,
                key,
            )
            .await
        })
    }

    fn issue_order_tracked<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        allocations: &'a [MaterialAllocation],
        tracked: bool,
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            check_key(key)?;
            let entry = order_common(id, expected_version, reason, entry_date)?;
            check_material_allocations(allocations, tracked)?;
            let mut body = serde_json::json!({
                "expectedVersion": expected_version,
                "reason": reason.trim(),
                "materialLotAllocations": allocations
                    .iter()
                    .map(|allocation| {
                        serde_json::json!({
                            "productId": allocation.product_id.trim(),
                            "lotId": allocation.lot_id.trim(),
                            "quantity": allocation.quantity.trim(),
                            "balanceVersion": allocation.balance_version,
                        })
                    })
                    .collect::<Vec<Value>>(),
            });
            if let Some(entry) = entry {
                body["entryDate"] = Value::String(entry);
            }
            let suffix = format!("/manufacturing/orders/{}/issue", escape(id));
            let reply = self.post(&suffix, key, &body)?;
            bound_issue_status(&reply.body, id, expected_version)
        })
    }

    fn report_order<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        report: &'a ReportOrder,
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            self.report_order_evidence(id, expected_version, reason, entry_date, report, &[], key)
                .await
        })
    }

    fn report_order_evidence<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        report: &'a ReportOrder,
        attachments: &'a [String],
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            check_key(key)?;
            check_evidence(attachments)?;
            let entry = order_common(id, expected_version, reason, entry_date)?;
            if !decimal_ok(&report.output_quantity, 3, false)
                || !decimal_ok(&report.scrap_quantity, 3, true)
                || !decimal_ok(&report.labor_cost, 2, true)
                || !decimal_ok(&report.overhead_cost, 2, true)
            {
                return Err(ManufacturingError::Invalid(
                    "report a positive output quantity and valid scrap and costs".to_owned(),
                ));
            }
            let mut body = production_body(id, "report", expected_version, reason, entry);
            body["outputQuantity"] = Value::String(report.output_quantity.trim().to_owned());
            body["scrapQuantity"] = Value::String(report.scrap_quantity.trim().to_owned());
            body["laborCost"] = Value::String(report.labor_cost.trim().to_owned());
            body["overheadCost"] = Value::String(report.overhead_cost.trim().to_owned());
            if !attachments.is_empty() {
                body["attachmentSetIds"] = Value::Array(
                    attachments
                        .iter()
                        .map(|item| Value::String(item.trim().to_owned()))
                        .collect(),
                );
            }
            let journal_expected = decimal_ok(&report.labor_cost, 2, false)
                || decimal_ok(&report.overhead_cost, 2, false);
            let reply = self.post("/production", key, &body)?;
            bound_report_status(&reply.body, id, expected_version, journal_expected)
        })
    }

    fn pass_qc_order<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        allocations: &'a [OutputAllocation],
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            self.pass_qc_order_tracked(
                id,
                expected_version,
                reason,
                entry_date,
                allocations,
                "none",
                key,
            )
            .await
        })
    }

    fn pass_qc_order_tracked<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        allocations: &'a [OutputAllocation],
        tracking_mode: &'a str,
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            self.pass_qc_order_evidence(
                id,
                expected_version,
                reason,
                entry_date,
                allocations,
                tracking_mode,
                &[],
                key,
            )
            .await
        })
    }

    fn pass_qc_order_evidence<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        allocations: &'a [OutputAllocation],
        tracking_mode: &'a str,
        attachments: &'a [String],
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            check_key(key)?;
            check_evidence(attachments)?;
            let entry = order_common(id, expected_version, reason, entry_date)?;
            check_output_allocations(allocations, tracking_mode)?;
            let mut body = serde_json::json!({
                "expectedVersion": expected_version,
                "reason": reason.trim(),
                "outputLotAllocations": allocations
                    .iter()
                    .map(|allocation| {
                        let mut row = serde_json::json!({
                            "quantity": allocation.quantity.trim(),
                        });
                        if let Some(lot_code) = &allocation.lot_code {
                            row["lotCode"] = Value::String(lot_code.trim().to_owned());
                        }
                        if let Some(serial) = &allocation.serial_number {
                            row["serialNumber"] = Value::String(serial.trim().to_owned());
                        }
                        if let Some(expiry) = &allocation.expiry_date {
                            row["expiryDate"] = Value::String(expiry.trim().to_owned());
                        }
                        row
                    })
                    .collect::<Vec<Value>>(),
            });
            if let Some(entry) = entry {
                body["entryDate"] = Value::String(entry);
            }
            if !attachments.is_empty() {
                body["attachmentSetIds"] = Value::Array(
                    attachments
                        .iter()
                        .map(|item| Value::String(item.trim().to_owned()))
                        .collect(),
                );
            }
            let suffix = format!("/manufacturing/orders/{}/pass-qc", escape(id));
            let reply = self.post(&suffix, key, &body)?;
            bound_order_status(&reply.body, id, expected_version, "completed")
        })
    }

    fn fail_qc_order<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            self.fail_qc_order_evidence(id, expected_version, reason, entry_date, &[], key)
                .await
        })
    }

    fn fail_qc_order_evidence<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        attachments: &'a [String],
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            check_key(key)?;
            check_evidence(attachments)?;
            let entry = order_common(id, expected_version, reason, entry_date)?;
            let mut body = production_body(id, "fail-qc", expected_version, reason, entry);
            if !attachments.is_empty() {
                body["attachmentSetIds"] = Value::Array(
                    attachments
                        .iter()
                        .map(|item| Value::String(item.trim().to_owned()))
                        .collect(),
                );
            }
            let reply = self.post("/production", key, &body)?;
            bound_production_status(&reply.body, id, expected_version, "qc_failed")
        })
    }

    fn rework_order<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            self.rework_order_evidence(id, expected_version, reason, entry_date, &[], key)
                .await
        })
    }

    fn rework_order_evidence<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        attachments: &'a [String],
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            check_key(key)?;
            check_evidence(attachments)?;
            let entry = order_common(id, expected_version, reason, entry_date)?;
            let mut body = production_body(id, "rework", expected_version, reason, entry);
            if !attachments.is_empty() {
                body["attachmentSetIds"] = Value::Array(
                    attachments
                        .iter()
                        .map(|item| Value::String(item.trim().to_owned()))
                        .collect(),
                );
            }
            let reply = self.post("/production", key, &body)?;
            bound_production_status(&reply.body, id, expected_version, "in_progress")
        })
    }

    fn complete_order_operation<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        operation: &'a CompleteOperation,
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            check_key(key)?;
            let entry = order_common(id, expected_version, reason, entry_date)?;
            if !clean_alloc_id(&operation.operation_id)
                || !(0..=1_000_000).contains(&operation.labor_minutes)
                || !(0..=1_000_000).contains(&operation.machine_minutes)
            {
                return Err(ManufacturingError::Invalid(
                    "give the routing operation and nonnegative labor and machine minutes"
                        .to_owned(),
                ));
            }
            let mut body =
                production_body(id, "complete-operation", expected_version, reason, entry);
            body["operationId"] = Value::String(operation.operation_id.trim().to_owned());
            body["laborMinutes"] = Value::from(operation.labor_minutes);
            body["machineMinutes"] = Value::from(operation.machine_minutes);
            let reply = self.post("/production", key, &body)?;
            bound_production_status(&reply.body, id, expected_version, "in_progress")
        })
    }

    fn posting_view<'a>(&'a self) -> Fut<'a, PostingView> {
        Box::pin(async move {
            let company = self.context.as_ref().map(|ctx| ctx.company().to_owned());
            if self.slug.is_empty() {
                return Err(ManufacturingError::Invalid(
                    "holding slug is required".into(),
                ));
            }
            let reply = self
                .transport
                .get(
                    &self.url("/production/posting-setup"),
                    &self.send_headers(),
                )
                .map_err(ManufacturingError::Unavailable)?;
            if (200..300).contains(&reply.status) {
                self.store_access(&reply.body);
                return posting_view_of(&reply.body, company.as_deref());
            }
            let original = map_status(reply.status, &reply.body);
            if reply.status != 404 && reply.status != 503 {
                return Err(original);
            }
            match self.get("/production/posting-setup/prerequisites") {
                Ok(prep_reply) => prep_view_of(&prep_reply.body, company.as_deref())
                    .map(posting_view_from_prep)
                    .map_err(|_| original),
                Err(_) => Err(original),
            }
        })
    }

    fn init_posting<'a>(
        &'a self,
        input: &'a PostingInput,
        key: &'a str,
    ) -> Fut<'a, PostingCommand> {
        Box::pin(async move {
            check_key(key)?;
            check_posting_input(input)?;
            let defaults = match &input.expected_sales_defaults {
                Some(edition) => serde_json::json!({
                    "id": edition.id,
                    "version": edition.version,
                }),
                None => Value::Null,
            };
            let body = serde_json::json!({
                "expectedVersion": 0,
                "contextKey": input.context_key,
                "chartId": input.chart_id,
                "currency": input.currency,
                "reason": input.reason.trim(),
                "receivableAccountId": input.receivable_account_id,
                "payableAccountId": input.payable_account_id,
                "revenueAccountId": input.revenue_account_id,
                "inventoryAccountId": input.inventory_account_id,
                "clearingAccountId": input.clearing_account_id,
                "cogsAccountId": input.cogs_account_id,
                "inputTaxAccountId": input.input_tax_account_id,
                "outputTaxAccountId": input.output_tax_account_id,
                "cashAccountId": input.cash_account_id,
                "expectedSalesDefaults": defaults,
            });
            let reply = self.post("/production/posting-setup", key, &body)?;
            posting_command_of(&reply.body, &input.company_id)
        })
    }

    fn prep_view<'a>(&'a self) -> Fut<'a, PrepView> {
        Box::pin(async move {
            let company = self.context.as_ref().map(|ctx| ctx.company().to_owned());
            let reply = self.get("/production/posting-setup/prerequisites")?;
            prep_view_of(&reply.body, company.as_deref())
        })
    }

    fn create_prep_chart<'a>(
        &'a self,
        input: &'a PrepChartInput,
        key: &'a str,
    ) -> Fut<'a, PrepChartReceipt> {
        Box::pin(async move {
            check_key(key)?;
            check_prep_chart(input)?;
            let body = serde_json::json!({
                "expectedVersion": 0,
                "contextKey": input.context_key,
                "input": {
                    "name": input.name.trim(),
                    "baseCurrency": input.base_currency.trim().to_uppercase(),
                    "accountingBasis": input.accounting_basis.trim(),
                },
            });
            let reply = self.post("/production/posting-setup/charts", key, &body)?;
            let data = data_of(&reply.body)?;
            let done = PrepChartReceipt {
                id: posting_text(&data, "id").map_err(|_| prep_receipt_bad())?,
                company_id: posting_text(&data, "companyId").map_err(|_| prep_receipt_bad())?,
                name: posting_text(&data, "name").map_err(|_| prep_receipt_bad())?,
                base_currency: posting_text(&data, "baseCurrency").map_err(|_| prep_receipt_bad())?,
                accounting_basis: data
                    .get("accountingBasis")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or_else(prep_receipt_bad)?,
                version: data.get("version").and_then(Value::as_i64).ok_or_else(prep_receipt_bad)?,
            };
            if done.company_id != input.company_id
                || done.version != 1
                || done.name != input.name.trim()
                || done.base_currency != input.base_currency.trim().to_uppercase()
                || done.accounting_basis != input.accounting_basis.trim()
            {
                return Err(prep_receipt_bad());
            }
            Ok(done)
        })
    }

    fn create_prep_account<'a>(
        &'a self,
        input: &'a PrepAccountInput,
        key: &'a str,
    ) -> Fut<'a, PrepAccountReceipt> {
        Box::pin(async move {
            check_key(key)?;
            check_prep_account(input)?;
            let body = serde_json::json!({
                "expectedVersion": 0,
                "contextKey": input.context_key,
                "input": {
                    "chartId": input.chart_id.trim(),
                    "code": input.code.trim(),
                    "name": input.name.trim(),
                    "category": input.category,
                    "currency": input.currency,
                    "isControl": input.is_control,
                    "controlKind": input.control_kind,
                },
            });
            let reply = self.post("/production/posting-setup/accounts", key, &body)?;
            let data = data_of(&reply.body)?;
            let done = PrepAccountReceipt {
                id: posting_text(&data, "id").map_err(|_| prep_receipt_bad())?,
                company_id: posting_text(&data, "companyId").map_err(|_| prep_receipt_bad())?,
                chart_id: posting_text(&data, "chartId").map_err(|_| prep_receipt_bad())?,
                code: posting_text(&data, "code").map_err(|_| prep_receipt_bad())?,
                name: posting_text(&data, "name").map_err(|_| prep_receipt_bad())?,
                category: posting_text(&data, "category").map_err(|_| prep_receipt_bad())?,
                currency: posting_text(&data, "currency").map_err(|_| prep_receipt_bad())?,
                is_control: data
                    .get("isControl")
                    .and_then(Value::as_bool)
                    .ok_or_else(prep_receipt_bad)?,
                control_kind: posting_text(&data, "controlKind").map_err(|_| prep_receipt_bad())?,
                version: data.get("version").and_then(Value::as_i64).ok_or_else(prep_receipt_bad)?,
            };
            if done.company_id != input.company_id
                || done.version != 1
                || done.chart_id != input.chart_id.trim()
                || done.code != input.code.trim()
                || done.name != input.name.trim()
                || done.category != input.category
                || done.currency != input.currency
                || done.is_control != input.is_control
                || done.control_kind != input.control_kind
            {
                return Err(prep_receipt_bad());
            }
            Ok(done)
        })
    }

    fn create_prep_period<'a>(
        &'a self,
        input: &'a PrepPeriodInput,
        key: &'a str,
    ) -> Fut<'a, PrepPeriodReceipt> {
        Box::pin(async move {
            check_key(key)?;
            check_prep_period(input)?;
            let body = serde_json::json!({
                "expectedVersion": 0,
                "contextKey": input.context_key,
                "input": {
                    "name": input.name.trim(),
                    "startDate": input.start_date.trim(),
                    "endDate": input.end_date.trim(),
                },
            });
            let reply = self.post("/production/posting-setup/periods", key, &body)?;
            let data = data_of(&reply.body)?;
            let done = PrepPeriodReceipt {
                id: posting_text(&data, "id").map_err(|_| prep_receipt_bad())?,
                company_id: posting_text(&data, "companyId").map_err(|_| prep_receipt_bad())?,
                name: posting_text(&data, "name").map_err(|_| prep_receipt_bad())?,
                start_date: posting_text(&data, "startDate").map_err(|_| prep_receipt_bad())?,
                end_date: posting_text(&data, "endDate").map_err(|_| prep_receipt_bad())?,
                state: posting_text(&data, "state").map_err(|_| prep_receipt_bad())?,
                version: data.get("version").and_then(Value::as_i64).ok_or_else(prep_receipt_bad)?,
            };
            if done.company_id != input.company_id
                || done.version != 0
                || done.state != "open"
                || done.name != input.name.trim()
                || done.start_date != input.start_date.trim()
                || done.end_date != input.end_date.trim()
            {
                return Err(prep_receipt_bad());
            }
            Ok(done)
        })
    }

    fn confirm_prep_rate<'a>(
        &'a self,
        input: &'a PrepRateInput,
        key: &'a str,
    ) -> Fut<'a, PrepRateReceipt> {
        Box::pin(async move {
            check_key(key)?;
            check_prep_rate(input)?;
            let body = serde_json::json!({
                "expectedVersion": 0,
                "contextKey": input.context_key,
                "input": {
                    "currency": input.currency,
                    "effectiveDate": input.effective_date.trim(),
                    "currencyPerUsd": input.currency_per_usd.trim(),
                    "note": input.note.trim(),
                },
            });
            let reply = self.post("/production/posting-setup/rates", key, &body)?;
            let data = data_of(&reply.body)?;
            let done = PrepRateReceipt {
                id: posting_text(&data, "id").map_err(|_| prep_receipt_bad())?,
                currency: posting_text(&data, "currency").map_err(|_| prep_receipt_bad())?,
                effective_date: posting_text(&data, "effectiveDate").map_err(|_| prep_receipt_bad())?,
                currency_per_usd: posting_text(&data, "currencyPerUsd").map_err(|_| prep_receipt_bad())?,
                confirmed_at: data
                    .get("confirmedAt")
                    .and_then(Value::as_i64)
                    .ok_or_else(prep_receipt_bad)?,
            };
            if done.currency != input.currency
                || done.effective_date != input.effective_date.trim()
                || done.currency_per_usd != input.currency_per_usd.trim()
            {
                return Err(prep_receipt_bad());
            }
            Ok(done)
        })
    }

    fn profiles_view<'a>(&'a self) -> Fut<'a, ProfileView> {
        Box::pin(async move {
            let company = self.context.as_ref().map(|ctx| ctx.company().to_owned());
            let reply = self.get("/production/posting-setup/profiles")?;
            profiles_view_of(&reply.body, company.as_deref())
        })
    }

    fn create_prep_profile<'a>(
        &'a self,
        input: &'a PrepProfileInput,
        key: &'a str,
    ) -> Fut<'a, PrepCommand> {
        Box::pin(async move {
            check_key(key)?;
            check_prep_profile(input)?;
            let body = serde_json::json!({
                "contextKey": input.context_key,
                "input": {
                    "chartId": input.chart_id.trim(),
                    "inventoryAccountId": input.inventory_account_id.trim(),
                    "wipAccountId": input.wip_account_id.trim(),
                    "laborAccountId": input.labor_account_id.trim(),
                    "overheadAccountId": input.overhead_account_id.trim(),
                    "scrapAccountId": input.scrap_account_id.trim(),
                },
            });
            let reply = self.post("/production/posting-setup/profiles", key, &body)?;
            let done = prep_command_of(&reply.body)?;
            if done.id != format!("mfg-accounting-{key}") || done.status != "draft" || done.version != 1
            {
                return Err(prep_receipt_bad());
            }
            Ok(done)
        })
    }

    fn decide_prep_profile<'a>(
        &'a self,
        id: &'a str,
        input: &'a PrepDecisionInput,
        key: &'a str,
    ) -> Fut<'a, PrepCommand> {
        Box::pin(async move {
            self.check_record(id, "production account profile id is required")?;
            check_key(key)?;
            check_prep_decision(input)?;
            let action = input.action.trim();
            let status = prep_decision_status(action).ok_or_else(|| {
                ManufacturingError::Invalid("choose a production profile decision".to_owned())
            })?;
            let body = serde_json::json!({
                "contextKey": input.context_key,
                "input": {
                    "expectedVersion": input.expected_version,
                    "action": action,
                    "reason": input.reason.trim(),
                },
            });
            let want = input.expected_version.checked_add(1).ok_or_else(|| {
                ManufacturingError::Invalid(
                    "reload the production account profile before reviewing".to_owned(),
                )
            })?;
            let suffix = format!(
                "/production/posting-setup/profiles/{}/decide",
                escape(id.trim())
            );
            let reply = self.post(&suffix, key, &body)?;
            let done = prep_command_of(&reply.body)?;
            if done.id != id.trim() || done.status != status || done.version != want {
                return Err(prep_receipt_bad());
            }
            Ok(done)
        })
    }

    fn existing_view<'a>(&'a self) -> Fut<'a, ExistingView> {
        Box::pin(async move {
            let company = self.context.as_ref().map(|ctx| ctx.company().to_owned());
            let reply = self.get("/production/posting-setup/existing")?;
            existing_view_of(&reply.body, company.as_deref())
        })
    }

    fn confirm_existing<'a>(
        &'a self,
        input: &'a ExistingConfirmInput,
        key: &'a str,
    ) -> Fut<'a, PrepCommand> {
        Box::pin(async move {
            check_key(key)?;
            check_existing_confirm(input)?;
            let body = serde_json::json!({
                "expectedVersion": 0,
                "contextKey": input.context_key,
                "reason": input.reason.trim(),
            });
            let reply = self.post("/production/posting-setup/existing/confirm", key, &body)?;
            let done = prep_command_of(&reply.body)?;
            if done.id != input.company_id || done.status != "confirmed-existing" || done.version != 1 {
                return Err(prep_receipt_bad());
            }
            Ok(done)
        })
    }

    fn initial_view<'a>(&'a self, selection: &'a InitialSelection) -> Fut<'a, InitialView> {
        Box::pin(async move {
            let mut query: Vec<String> = Vec::new();
            if let Some(warehouse) = &selection.warehouse_id {
                if !clean_alloc_id(warehouse) {
                    return Err(ManufacturingError::Invalid(
                        "choose an actual warehouse".to_owned(),
                    ));
                }
                query.push(format!("warehouseId={}", escape(warehouse.trim())));
            }
            if let Some(product) = &selection.product_id {
                if !clean_alloc_id(product) {
                    return Err(ManufacturingError::Invalid(
                        "choose an actual stock item".to_owned(),
                    ));
                }
                query.push(format!("productId={}", escape(product.trim())));
            }
            if let Some(date) = &selection.count_date {
                if !valid_entry_date(date.trim()) {
                    return Err(ManufacturingError::Invalid(
                        "use a valid count date such as 2026-12-31".to_owned(),
                    ));
                }
                query.push(format!("countDate={}", escape(date.trim())));
            }
            let suffix = if query.is_empty() {
                "/production/initial-physical-stock".to_owned()
            } else {
                format!("/production/initial-physical-stock?{}", query.join("&"))
            };
            let reply = self.get(&suffix)?;
            let company = self.context.as_ref().map(|ctx| ctx.company().to_owned());
            initial_view_of(&reply.body, company.as_deref())
        })
    }

    fn initial_record<'a>(&'a self, id: &'a str) -> Fut<'a, InitialView> {
        Box::pin(async move {
            self.check_record(id, "initial physical stock count id is required")?;
            let suffix = format!("/production/initial-physical-stock/{}", escape(id));
            let reply = self.get(&suffix)?;
            let company = self.context.as_ref().map(|ctx| ctx.company().to_owned());
            let view = initial_view_of(&reply.body, company.as_deref())?;
            match &view.record {
                Some(record) if record.id == id => Ok(view),
                _ => Err(ManufacturingError::Unavailable(
                    "malformed initial physical stock record".to_owned(),
                )),
            }
        })
    }

    fn initial_flow<'a>(&'a self, id: &'a str) -> Fut<'a, InitialFlow> {
        Box::pin(async move {
            self.check_record(id, "initial physical stock count id is required")?;
            let suffix = format!("/production/initial-physical-stock/{}/flow", escape(id));
            let reply = self.get(&suffix)?;
            initial_flow_of(&reply.body, id)
        })
    }

    fn prepare_initial<'a>(
        &'a self,
        input: &'a PrepareInitial,
        key: &'a str,
    ) -> Fut<'a, InitialReceipt> {
        Box::pin(async move {
            check_key(key)?;
            check_prepare(input)?;
            let line = &input.lines[0];
            let allocations = line
                .allocations
                .iter()
                .map(|allocation| {
                    let mut row = serde_json::json!({
                        "manufacturedDate": allocation.manufactured_date.trim(),
                        "expiryDate": allocation.expiry_date.trim(),
                        "countedQuantity": allocation.counted_quantity.trim(),
                    });
                    if let Some(lot_id) = &allocation.lot_id {
                        row["lotId"] = Value::String(lot_id.trim().to_owned());
                    }
                    if let Some(lot_code) = &allocation.lot_code {
                        row["lotCode"] = Value::String(lot_code.trim().to_owned());
                    }
                    if let Some(serial) = &allocation.serial_number {
                        row["serialNumber"] = Value::String(serial.trim().to_owned());
                    }
                    if let Some(cost) = &allocation.unit_cost {
                        row["unitCost"] = Value::String(cost.trim().to_owned());
                    }
                    row
                })
                .collect::<Vec<Value>>();
            let mut line_row = serde_json::json!({
                "productId": line.product_id.trim(),
                "countedQuantity": line.counted_quantity.trim(),
                "allocations": allocations,
            });
            if let Some(cost) = &line.unit_cost {
                line_row["unitCost"] = Value::String(cost.trim().to_owned());
            }
            let body = serde_json::json!({
                "expectedVersion": 0,
                "contextKey": input.context_key,
                "input": {
                    "warehouseId": input.warehouse_id.trim(),
                    "countDate": input.count_date.trim(),
                    "reason": input.reason.trim(),
                    "lines": [line_row],
                },
            });
            let reply = self.post("/production/initial-physical-stock", key, &body)?;
            let receipt = initial_receipt_of(&reply.body, Some("draft"), 1)?;
            if receipt.id != format!("count-{key}") {
                return Err(ManufacturingError::Unavailable(
                    "malformed initial physical stock receipt".to_owned(),
                ));
            }
            Ok(receipt)
        })
    }

    fn decide_initial<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: Option<&'a str>,
        attachments: &'a [String],
        key: &'a str,
    ) -> Fut<'a, InitialReceipt> {
        Box::pin(async move {
            self.check_record(id, "initial physical stock count id is required")?;
            check_key(key)?;
            let Some(status) = initial_status(action) else {
                return Err(ManufacturingError::Invalid(
                    "choose a count action".to_owned(),
                ));
            };
            if expected_version < 1 {
                return Err(ManufacturingError::Invalid(
                    "reload the initial physical stock count before continuing".to_owned(),
                ));
            }
            let want_version = expected_version.checked_add(1).ok_or_else(|| {
                ManufacturingError::Invalid("reload the initial physical stock count".to_owned())
            })?;
            let body = if action == "submit" {
                if attachments.len() > 10
                    || attachments.iter().any(|item| !clean_alloc_id(item))
                {
                    return Err(ManufacturingError::Invalid(
                        "give at most ten attachment sets".to_owned(),
                    ));
                }
                serde_json::json!({
                    "expectedVersion": expected_version,
                    "attachmentSetIds": attachments
                        .iter()
                        .map(|item| item.trim().to_owned())
                        .collect::<Vec<String>>(),
                })
            } else {
                let Some(reason) = reason else {
                    return Err(ManufacturingError::Invalid(
                        "give a decision reason of at least 3 characters".to_owned(),
                    ));
                };
                let trimmed = reason.trim();
                if !(3..=2000).contains(&trimmed.chars().count()) || trimmed.len() > 2000 {
                    return Err(ManufacturingError::Invalid(
                        "give a decision reason of at least 3 characters".to_owned(),
                    ));
                }
                serde_json::json!({
                    "expectedVersion": expected_version,
                    "reason": trimmed,
                })
            };
            let suffix = format!(
                "/production/initial-physical-stock/{}/{}",
                escape(id),
                escape(action)
            );
            let reply = self.post(&suffix, key, &body)?;
            let receipt = initial_receipt_of(&reply.body, Some(status), want_version)?;
            if receipt.id != id {
                return Err(ManufacturingError::Unavailable(
                    "malformed initial physical stock receipt".to_owned(),
                ));
            }
            Ok(receipt)
        })
    }

    fn create_master_warehouse<'a>(
        &'a self,
        input: &'a MasterWarehouse,
        key: &'a str,
    ) -> Fut<'a, InitialReceipt> {
        Box::pin(async move {
            check_key(key)?;
            let code = input.code.trim();
            let name = input.name.trim();
            if !(2..=40).contains(&code.chars().count())
                || !(2..=160).contains(&name.chars().count())
                || !clean_alloc_id(&input.branch_id)
            {
                return Err(ManufacturingError::Invalid(
                    "give a warehouse code, name and actual branch".to_owned(),
                ));
            }
            let body = serde_json::json!({
                "code": code,
                "name": name,
                "branchId": input.branch_id.trim(),
                "status": "active",
            });
            let reply = self.post(
                "/production/initial-physical-stock/masters/warehouses",
                key,
                &body,
            )?;
            let receipt = initial_receipt_of(&reply.body, None, 1)?;
            if receipt.id != format!("warehouses-{key}") {
                return Err(ManufacturingError::Unavailable(
                    "malformed warehouse receipt".to_owned(),
                ));
            }
            Ok(receipt)
        })
    }

    fn create_master_product<'a>(
        &'a self,
        input: &'a MasterProduct,
        key: &'a str,
    ) -> Fut<'a, InitialReceipt> {
        Box::pin(async move {
            check_key(key)?;
            let sku = input.sku.trim();
            let name = input.name.trim();
            let unit = input.unit.trim();
            if !(2..=40).contains(&sku.chars().count())
                || !(2..=160).contains(&name.chars().count())
                || !(1..=30).contains(&unit.chars().count())
                || !wire_qty_ok(&input.price, 2)
                || !matches!(input.tracking_mode.as_str(), "none" | "lot" | "serial")
                || !(0..=10_000).contains(&input.tax_bps)
            {
                return Err(ManufacturingError::Invalid(
                    "give a valid stock item, price, tracking mode and tax".to_owned(),
                ));
            }
            let body = serde_json::json!({
                "sku": sku,
                "name": name,
                "unit": unit,
                "price": input.price.trim(),
                "trackingMode": input.tracking_mode,
                "itemType": "stock",
                "taxBps": input.tax_bps,
                "status": "active",
            });
            let reply = self.post(
                "/production/initial-physical-stock/masters/products",
                key,
                &body,
            )?;
            let receipt = initial_receipt_of(&reply.body, None, 1)?;
            if receipt.id != format!("products-{key}") {
                return Err(ManufacturingError::Unavailable(
                    "malformed product receipt".to_owned(),
                ));
            }
            Ok(receipt)
        })
    }

    fn assign_initial_flow<'a>(
        &'a self,
        id: &'a str,
        input: &'a FlowAssign,
        key: &'a str,
    ) -> Fut<'a, InitialReceipt> {
        Box::pin(async move {
            self.check_record(id, "initial physical stock count id is required")?;
            check_key(key)?;
            let step = input.step_key.trim();
            let reason = input.reason.trim();
            if !(1..=100).contains(&step.chars().count())
                || !clean_alloc_id(&input.user_id)
                || input.expected_version < 0
                || input.record_version < 1
                || !(3..=2000).contains(&reason.chars().count())
                || reason.len() > 2000
            {
                return Err(ManufacturingError::Invalid(
                    "give the flow step, responsible user and a reason".to_owned(),
                ));
            }
            let base = if input.expected_version == 0 {
                1
            } else {
                input.expected_version
            };
            let want_version = base.checked_add(1).ok_or_else(|| {
                ManufacturingError::Invalid("reload the initial physical stock count".to_owned())
            })?;
            let body = serde_json::json!({
                "stepKey": step,
                "userId": input.user_id.trim(),
                "expectedVersion": input.expected_version,
                "recordVersion": input.record_version,
                "reason": reason,
                "saveDefault": false,
            });
            let suffix = format!("/production/initial-physical-stock/{}/flow", escape(id));
            let reply = self.post(&suffix, key, &body)?;
            let receipt = initial_receipt_of(&reply.body, None, want_version)?;
            if receipt.id != id {
                return Err(ManufacturingError::Unavailable(
                    "malformed initial physical stock flow receipt".to_owned(),
                ));
            }
            Ok(receipt)
        })
    }

    fn list_resources<'a>(&'a self) -> Fut<'a, ResourcePage> {
        Box::pin(async move {
            let reply = self.get("/planning/workspace")?;
            let access = access_of_body(&reply.body).unwrap_or_default();
            let data = data_of(&reply.body)?;
            let items = resources_of(rows_of(data.get("resources"), "resources")?)?;
            let calendar = calendars_of(rows_of(data.get("calendar"), "calendar")?)?;
            let mut seen = std::collections::HashSet::new();
            if items.iter().any(|item| !seen.insert(item.id.clone())) {
                return Err(ManufacturingError::Unavailable(
                    "duplicate planning resource record".to_owned(),
                ));
            }
            let mut days = std::collections::HashSet::new();
            let orphan = calendar.iter().any(|day| {
                !seen.contains(&day.resource_id)
                    || !days.insert((day.resource_id.clone(), day.work_date.clone()))
            });
            if orphan {
                return Err(ManufacturingError::Unavailable(
                    "planning calendar resource mismatch".to_owned(),
                ));
            }
            Ok(ResourcePage {
                items,
                calendar,
                access,
            })
        })
    }

    fn get_resource<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Resource>> {
        Box::pin(async move {
            self.check_record(id, "planning resource id is required")?;
            let page = match self.list_resources().await {
                Ok(page) => page,
                Err(ManufacturingError::NotFound) => return Ok(None),
                Err(error) => return Err(error),
            };
            let mut found = page.items.into_iter().filter(|item| item.id == id);
            let first = found.next();
            if found.next().is_some() {
                return Err(ManufacturingError::Unavailable(
                    "duplicate planning resource record".to_owned(),
                ));
            }
            Ok(first)
        })
    }

    fn create_resource<'a>(
        &'a self,
        input: &'a ResourceInput,
        key: &'a str,
    ) -> Fut<'a, ResourceCommand> {
        Box::pin(async move {
            check_key(key)?;
            check_resource_input(input)?;
            let body = resource_body(input);
            let reply = self.post("/planning/resources", key, &body)?;
            let done = resource_command_of(&reply.body)?;
            if done.id != format!("production-resource-{key}")
                || done.version != 1
                || done.status != input.status
            {
                return Err(ManufacturingError::Unavailable(
                    "planning resource command result does not match the submitted change"
                        .to_owned(),
                ));
            }
            Ok(done)
        })
    }

    fn update_resource<'a>(
        &'a self,
        id: &'a str,
        input: &'a ResourceInput,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, ResourceCommand> {
        Box::pin(async move {
            self.check_record(id, "planning resource id is required")?;
            check_key(key)?;
            if expected_version < 1 {
                return Err(ManufacturingError::Invalid(
                    "reload the planning resource before updating".to_owned(),
                ));
            }
            check_resource_input(input)?;
            let mut body = resource_body(input);
            body["expectedVersion"] = Value::from(expected_version);
            let suffix = format!("/planning/resources/{}", escape(id));
            let reply = self.post(&suffix, key, &body)?;
            let done = resource_command_of(&reply.body)?;
            let version_ok = expected_version.checked_add(1) == Some(done.version);
            if done.id != id || !version_ok || done.status != input.status {
                return Err(ManufacturingError::Unavailable(
                    "planning resource command result does not match the submitted change"
                        .to_owned(),
                ));
            }
            Ok(done)
        })
    }

    fn save_calendar<'a>(
        &'a self,
        id: &'a str,
        input: &'a SaveCalendar,
        key: &'a str,
    ) -> Fut<'a, CalendarCommand> {
        Box::pin(async move {
            self.check_record(id, "planning resource id is required")?;
            check_key(key)?;
            let work_date = input.work_date.trim();
            if input.expected_version < 0
                || input.resource_version < 1
                || !valid_entry_date(work_date)
                || !(0..=1440).contains(&input.available_minutes)
                || !reason_ok(&input.reason)
            {
                return Err(ManufacturingError::Invalid(
                    "give a valid calendar date, available minutes and a reason of at least 3 characters".to_owned(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": input.expected_version,
                "resourceVersion": input.resource_version,
                "workDate": work_date,
                "availableMinutes": input.available_minutes,
                "reason": input.reason.trim(),
            });
            let suffix = format!("/planning/resources/{}/calendar", escape(id));
            let reply = self.post(&suffix, key, &body)?;
            let done = calendar_command_of(&reply.body)?;
            let version_ok = input.expected_version.checked_add(1) == Some(done.version);
            if done.id != id || done.work_date != work_date || !version_ok {
                return Err(ManufacturingError::Unavailable(
                    "planning calendar command result does not match the submitted change"
                        .to_owned(),
                ));
            }
            Ok(done)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::task::{Context as TaskContext, Poll, Waker};

    struct Fixed {
        reply: (u16, String),
    }

    impl Transport for Fixed {
        fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
        }
    }

    struct Scripted {
        replies: std::sync::Mutex<Vec<Result<TransportResponse, String>>>,
        calls: std::sync::Mutex<Vec<(String, Vec<(String, String)>, String)>>,
    }

    impl Scripted {
        fn new(replies: Vec<Result<TransportResponse, String>>) -> Self {
            Self {
                replies: std::sync::Mutex::new(replies),
                calls: std::sync::Mutex::new(Vec::new()),
            }
        }

        fn next(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls
                .lock()
                .expect("calls")
                .push((url.to_owned(), headers.to_vec(), body.to_owned()));
            let mut replies = self.replies.lock().expect("replies");
            if replies.is_empty() {
                return Err("no scripted reply".to_owned());
            }
            replies.remove(0)
        }

        fn calls(&self) -> Vec<(String, Vec<(String, String)>, String)> {
            self.calls.lock().expect("calls").clone()
        }
    }

    impl Transport for Scripted {
        fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.next(url, headers, "")
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.next(url, headers, body)
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unexpected patch".to_owned())
        }
    }

    fn run<T>(future: impl Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut cx = TaskContext::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn port(body: &str) -> HttpManufacturingPort<Fixed> {
        HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            Fixed {
                reply: (200, body.to_owned()),
            },
        )
    }

    fn values<'a>(out: &'a [(String, String)], name: &str) -> Vec<&'a str> {
        out.iter()
            .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .collect()
    }

    #[test]
    fn send_headers_replaces_stale_authority_headers() {
        let stale: Vec<(String, String)> = [
            ("x-erpx-context-company", "stale-co"),
            ("x-erpx-context-assignment", "stale-as"),
            ("x-erpx-context-revision", "1"),
            ("x-erpx-context-assignment-version", "1"),
            ("x-erpx-workspace-branch", "stale-branch"),
            ("x-erpx-workspace-department", "stale-dept"),
            ("X-ERPX-CONTEXT-USER", "stale-user"),
            ("x-erpx-context-role", "stale-role"),
            ("x-erpx-context-roles", "stale-roles"),
            ("x-erpx-context-module", "stale-mod"),
            ("x-erpx-context-destination", "stale-dest"),
            ("x-erpx-context-proof", "stale-proof"),
            ("x-erpx-requested-company", "stale-req"),
            ("X-ERPX-CONTEXT-RECORD", "stale-rec-1"),
            ("x-erpx-context-record", "stale-rec-2"),
            ("authorization", "Bearer kept"),
            ("x-custom", "kept"),
        ]
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
        let fixed = || Fixed {
            reply: (200, "{}".to_owned()),
        };
        let context = Context::new("co1", "as1", 7, 3, Some("main".to_owned()), Some("ops".to_owned()))
            .expect("context");
        let scoped = HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            stale.clone(),
            fixed(),
        )
        .with_context(context)
        .with_context_user("user-1")
        .send_headers();
        assert_eq!(values(&scoped, "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(values(&scoped, "x-erpx-context-assignment"), vec!["as1"]);
        assert_eq!(values(&scoped, "x-erpx-context-revision"), vec!["7"]);
        assert_eq!(values(&scoped, "x-erpx-workspace-branch"), vec!["main"]);
        assert_eq!(values(&scoped, "x-erpx-workspace-department"), vec!["ops"]);
        assert_eq!(values(&scoped, "x-erpx-context-user"), vec!["user-1"]);
        for name in [
            "x-erpx-context-role",
            "x-erpx-context-roles",
            "x-erpx-context-module",
            "x-erpx-context-destination",
            "x-erpx-context-proof",
            "x-erpx-requested-company",
            "x-erpx-context-record",
        ] {
            assert!(values(&scoped, name).is_empty(), "{name}");
        }
        assert_eq!(values(&scoped, "authorization"), vec!["Bearer kept"]);
        assert_eq!(values(&scoped, "x-custom"), vec!["kept"]);
        assert_eq!(values(&scoped, "accept"), vec!["application/json"]);
        let bare =
            HttpManufacturingPort::new("https://acme.example.test", "acme", stale, fixed())
                .send_headers();
        for name in [
            "x-erpx-context-company",
            "x-erpx-context-assignment",
            "x-erpx-context-revision",
            "x-erpx-context-assignment-version",
            "x-erpx-workspace-branch",
            "x-erpx-workspace-department",
            "x-erpx-context-user",
            "x-erpx-context-role",
            "x-erpx-context-roles",
            "x-erpx-context-module",
            "x-erpx-context-destination",
            "x-erpx-context-proof",
            "x-erpx-requested-company",
            "x-erpx-context-record",
        ] {
            assert!(values(&bare, name).is_empty(), "{name}");
        }
        assert_eq!(values(&bare, "authorization"), vec!["Bearer kept"]);
        assert_eq!(values(&bare, "x-custom"), vec!["kept"]);
    }

    #[test]
    fn sequential_context_user_invalid_clears_prior() {
        let fixed = || Fixed {
            reply: (200, "{}".to_owned()),
        };
        let stale = vec![
            (
                "X-ERPX-CONTEXT-USER".to_owned(),
                "stale-user".to_owned(),
            ),
            (
                "authorization".to_owned(),
                "Bearer kept".to_owned(),
            ),
        ];
        let cleared = HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            stale.clone(),
            fixed(),
        )
        .with_context_user("user-1")
        .with_context_user("")
        .send_headers();
        assert!(values(&cleared, "x-erpx-context-user").is_empty());
        assert_eq!(values(&cleared, "authorization"), vec!["Bearer kept"]);
        let invalid = HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            stale.clone(),
            fixed(),
        )
        .with_context_user("user-1")
        .with_context_user("bad\nuser")
        .send_headers();
        assert!(values(&invalid, "x-erpx-context-user").is_empty());
        let too_long = HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            stale.clone(),
            fixed(),
        )
        .with_context_user("user-1")
        .with_context_user("x".repeat(257))
        .send_headers();
        assert!(values(&too_long, "x-erpx-context-user").is_empty());
        let max_user = "y".repeat(256);
        let boundary = HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            stale.clone(),
            fixed(),
        )
        .with_context_user("user-1")
        .with_context_user(max_user.clone())
        .send_headers();
        assert_eq!(
            values(&boundary, "x-erpx-context-user"),
            vec![max_user.as_str()]
        );
        let kept = HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            stale.clone(),
            fixed(),
        )
        .with_context_user("user-1")
        .with_context(
            Context::new(
                "co1",
                "as1",
                7,
                3,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
        )
        .send_headers();
        assert_eq!(values(&kept, "x-erpx-context-user"), vec!["user-1"]);
        assert_eq!(values(&kept, "x-erpx-context-company"), vec!["co1"]);
        let still_cleared = HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            stale.clone(),
            fixed(),
        )
        .with_context_user("user-1")
        .with_context_user("")
        .with_context(
            Context::new(
                "co1",
                "as1",
                7,
                3,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
        )
        .send_headers();
        assert!(values(&still_cleared, "x-erpx-context-user").is_empty());
        assert_eq!(
            values(&still_cleared, "x-erpx-context-company"),
            vec!["co1"]
        );
        let replaced = HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            stale,
            fixed(),
        )
        .with_context_user("user-1")
        .with_context_user("user-2")
        .send_headers();
        assert_eq!(values(&replaced, "x-erpx-context-user"), vec!["user-2"]);
    }

    fn detail_body(lines: &str, operations: &str) -> String {
        format!(
            "{{\"data\":{{\"specifications\":[{{\"id\":\"spec1\",\"name\":\"Widget A\",\"mode\":\"bom\",\"output_product_id\":\"prod1\",\"batch_quantity_milli\":10000,\"expected_yield_bps\":9500,\"status\":\"approved\",\"version\":3,\"lines\":{lines},\"operations\":{operations}}}]}}}}"
        )
    }

    #[test]
    fn spec_detail_parses_lines_and_operations() {
        let body = detail_body(
            "[{\"id\":\"ln1\",\"specification_id\":\"spec1\",\"product_id\":\"mat1\",\"quantity_milli\":2000,\"substitution_group\":\"grp-a\",\"ordinal\":0},{\"id\":\"ln2\",\"specification_id\":\"spec1\",\"product_id\":\"mat2\",\"quantity_milli\":500,\"substitution_group\":null,\"ordinal\":1}]",
            "[{\"id\":\"op1\",\"specification_id\":\"spec1\",\"resource_id\":\"res1\",\"resource_name\":\"Mixer line\",\"name\":\"Mix\",\"setup_minutes\":15,\"run_minutes_per_batch\":40,\"ordinal\":0}]",
        );
        let got = run(port(&body).spec_detail("spec1")).expect("detail");
        assert_eq!(got.specification_id, "spec1");
        assert_eq!(got.lines.len(), 2);
        assert_eq!(got.lines[0].product_id, "mat1");
        assert_eq!(got.lines[0].quantity_milli, 2000);
        assert_eq!(got.lines[0].substitution_group.as_deref(), Some("grp-a"));
        assert_eq!(got.lines[1].substitution_group, None);
        assert_eq!(got.operations.len(), 1);
        assert_eq!(got.operations[0].id, "op1");
        assert_eq!(got.operations[0].resource_name, "Mixer line");
        assert_eq!(got.operations[0].run_minutes_per_batch, 40);
    }

    #[test]
    fn spec_detail_rejects_foreign_and_malformed_rows() {
        let foreign = detail_body(
            "[{\"id\":\"ln1\",\"specification_id\":\"other\",\"product_id\":\"mat1\",\"quantity_milli\":2000,\"substitution_group\":null,\"ordinal\":0}]",
            "[]",
        );
        assert!(matches!(
            run(port(&foreign).spec_detail("spec1")),
            Err(ManufacturingError::Unavailable(_))
        ));
        let bad_qty = detail_body(
            "[{\"id\":\"ln1\",\"specification_id\":\"spec1\",\"product_id\":\"mat1\",\"quantity_milli\":0,\"substitution_group\":null,\"ordinal\":0}]",
            "[]",
        );
        assert!(matches!(
            run(port(&bad_qty).spec_detail("spec1")),
            Err(ManufacturingError::Unavailable(_))
        ));
        let no_ops = detail_body(
            "[{\"id\":\"ln1\",\"specification_id\":\"spec1\",\"product_id\":\"mat1\",\"quantity_milli\":2000,\"substitution_group\":null,\"ordinal\":0}]",
            "[]",
        );
        assert!(run(port(&no_ops).spec_detail("spec1")).is_ok());
        let empty_lines = detail_body("[]", "[]");
        assert!(matches!(
            run(port(&empty_lines).spec_detail("spec1")),
            Err(ManufacturingError::Unavailable(_))
        ));
    }

    fn scenario_detail_body(shortages: &str) -> String {
        format!(
            "{{\"data\":{{\"scenarios\":[{{\"id\":\"scn1\",\"specification_id\":\"spec1\",\"specification_version\":3,\"demand_quantity_milli\":25000,\"due_date\":\"2026-09-01\",\"capacity_minutes\":480,\"status\":\"calculated\",\"version\":2,\"shortages\":{shortages}}}]}}}}"
        )
    }

    #[test]
    fn scenario_detail_parses_shortages() {
        let body = scenario_detail_body(
            "[{\"product_id\":\"mat1\",\"required_milli\":5000,\"available_milli\":2000,\"incoming_milli\":1000,\"shortage_milli\":2000},{\"productId\":\"mat2\",\"requiredMilli\":1500,\"availableMilli\":1500,\"incomingMilli\":0,\"shortageMilli\":0}]",
        );
        let got = run(port(&body).scenario_detail("scn1")).expect("detail");
        assert_eq!(got.scenario_id, "scn1");
        assert_eq!(got.shortages.len(), 2);
        assert_eq!(got.shortages[0].product_id, "mat1");
        assert_eq!(got.shortages[0].required_milli, 5000);
        assert_eq!(got.shortages[0].shortage_milli, 2000);
        assert_eq!(got.shortages[1].product_id, "mat2");
        assert_eq!(got.shortages[1].shortage_milli, 0);
        let empty = scenario_detail_body("[]");
        assert!(run(port(&empty).scenario_detail("scn1"))
            .expect("empty detail")
            .shortages
            .is_empty());
    }

    #[test]
    fn scenario_detail_rejects_inconsistent_or_malformed_shortages() {
        let inconsistent = scenario_detail_body(
            "[{\"product_id\":\"mat1\",\"required_milli\":5000,\"available_milli\":2000,\"incoming_milli\":1000,\"shortage_milli\":999}]",
        );
        assert!(matches!(
            run(port(&inconsistent).scenario_detail("scn1")),
            Err(ManufacturingError::Unavailable(_))
        ));
        let negative = scenario_detail_body(
            "[{\"product_id\":\"mat1\",\"required_milli\":5000,\"available_milli\":-1,\"incoming_milli\":1000,\"shortage_milli\":2000}]",
        );
        assert!(matches!(
            run(port(&negative).scenario_detail("scn1")),
            Err(ManufacturingError::Unavailable(_))
        ));
        let blank_product = scenario_detail_body(
            "[{\"product_id\":\" \",\"required_milli\":5000,\"available_milli\":2000,\"incoming_milli\":1000,\"shortage_milli\":2000}]",
        );
        assert!(matches!(
            run(port(&blank_product).scenario_detail("scn1")),
            Err(ManufacturingError::Unavailable(_))
        ));
        let foreign = scenario_detail_body("[]").replace("\"scn1\"", "\"other\"");
        assert!(matches!(
            run(port(&foreign).scenario_detail("scn1")),
            Err(ManufacturingError::NotFound)
        ));
        assert!(matches!(
            run(port(&scenario_detail_body("[]")).scenario_detail("")),
            Err(ManufacturingError::Invalid(_))
        ));
    }

    #[test]
    fn scenario_detail_picks_exact_id_from_unqueried_workspace() {
        let other = "{\"id\":\"scn2\",\"specification_id\":\"spec1\",\"specification_version\":3,\"demand_quantity_milli\":1000,\"due_date\":\"2026-09-02\",\"capacity_minutes\":60,\"status\":\"calculated\",\"version\":1,\"shortages\":[{\"product_id\":\"mat9\",\"required_milli\":10,\"available_milli\":10,\"incoming_milli\":0,\"shortage_milli\":0}]}";
        let target = "{\"id\":\"scn1\",\"specification_id\":\"spec1\",\"specification_version\":3,\"demand_quantity_milli\":25000,\"due_date\":\"2026-09-01\",\"capacity_minutes\":480,\"status\":\"calculated\",\"version\":2,\"shortages\":[{\"product_id\":\"mat1\",\"required_milli\":5000,\"available_milli\":2000,\"incoming_milli\":1000,\"shortage_milli\":2000}]}";
        let body = ["{\"data\":{\"scenarios\":[", other, ",", target, "]}}"].concat();
        let got = run(port(&body).scenario_detail("scn1")).expect("detail");
        assert_eq!(got.scenario_id, "scn1");
        assert_eq!(got.shortages.len(), 1);
        assert_eq!(got.shortages[0].product_id, "mat1");
        assert!(matches!(
            run(port(&body).scenario_detail("gone")),
            Err(ManufacturingError::NotFound)
        ));
        let duplicate = ["{\"data\":{\"scenarios\":[", target, ",", target, "]}}"].concat();
        assert!(matches!(
            run(port(&duplicate).scenario_detail("scn1")),
            Err(ManufacturingError::Unavailable(_))
        ));
    }

    #[test]
    fn spec_detail_rejects_operations_without_a_clean_id() {
        let line = "[{\"id\":\"ln1\",\"specification_id\":\"spec1\",\"product_id\":\"mat1\",\"quantity_milli\":2000,\"substitution_group\":null,\"ordinal\":0}]";
        let missing = detail_body(
            line,
            "[{\"specification_id\":\"spec1\",\"resource_id\":\"res1\",\"resource_name\":\"Mixer line\",\"name\":\"Mix\",\"setup_minutes\":15,\"run_minutes_per_batch\":40,\"ordinal\":0}]",
        );
        assert!(matches!(
            run(port(&missing).spec_detail("spec1")),
            Err(ManufacturingError::Unavailable(_))
        ));
        let blank = detail_body(
            line,
            "[{\"id\":\"  \",\"specification_id\":\"spec1\",\"resource_id\":\"res1\",\"resource_name\":\"Mixer line\",\"name\":\"Mix\",\"setup_minutes\":15,\"run_minutes_per_batch\":40,\"ordinal\":0}]",
        );
        assert!(matches!(
            run(port(&blank).spec_detail("spec1")),
            Err(ManufacturingError::Unavailable(_))
        ));
        let spaced = detail_body(
            line,
            "[{\"id\":\"op 1\",\"specification_id\":\"spec1\",\"resource_id\":\"res1\",\"resource_name\":\"Mixer line\",\"name\":\"Mix\",\"setup_minutes\":15,\"run_minutes_per_batch\":40,\"ordinal\":0}]",
        );
        assert!(matches!(
            run(port(&spaced).spec_detail("spec1")),
            Err(ManufacturingError::Unavailable(_))
        ));
    }

    #[test]
    fn spec_detail_default_port_is_unavailable() {
        struct Bare;
        impl ManufacturingPort for Bare {
            fn list_specs<'a>(&'a self) -> Fut<'a, SpecPage> {
                Box::pin(async { Ok(SpecPage { items: Vec::new(), access: Access::none() }) })
            }

            fn get_spec<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Spec>> {
                Box::pin(async { Ok(None) })
            }

            fn list_scenarios<'a>(&'a self) -> Fut<'a, ScenarioPage> {
                Box::pin(async { Ok(ScenarioPage { items: Vec::new(), access: Access::none() }) })
            }

            fn get_scenario<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Scenario>> {
                Box::pin(async { Ok(None) })
            }
        }
        assert!(matches!(
            run(Bare.spec_detail("spec1")),
            Err(ManufacturingError::Invalid(_))
        ));
        assert!(matches!(
            run(port(&detail_body("[]", "[]")).spec_detail("")),
            Err(ManufacturingError::Invalid(_))
        ));
    }

    #[test]
    fn evidence_defaults_reject_attachments_on_base_only_port() {
        struct Blind;
        impl ManufacturingPort for Blind {
            fn list_specs<'a>(&'a self) -> Fut<'a, SpecPage> {
                Box::pin(async { Ok(SpecPage { items: Vec::new(), access: Access::none() }) })
            }

            fn get_spec<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Spec>> {
                Box::pin(async { Ok(None) })
            }

            fn list_scenarios<'a>(&'a self) -> Fut<'a, ScenarioPage> {
                Box::pin(async { Ok(ScenarioPage { items: Vec::new(), access: Access::none() }) })
            }

            fn get_scenario<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Scenario>> {
                Box::pin(async { Ok(None) })
            }

            fn report_order<'a>(
                &'a self,
                _id: &'a str,
                _expected_version: i64,
                _reason: &'a str,
                _entry_date: Option<&'a str>,
                _report: &'a ReportOrder,
                _key: &'a str,
            ) -> Fut<'a, OrderCommand> {
                Box::pin(async {
                    Ok(OrderCommand {
                        id: "ord1".to_owned(),
                        status: "awaiting_qc".to_owned(),
                        version: 2,
                        journal_id: None,
                    })
                })
            }

            fn pass_qc_order<'a>(
                &'a self,
                _id: &'a str,
                _expected_version: i64,
                _reason: &'a str,
                _entry_date: Option<&'a str>,
                _allocations: &'a [OutputAllocation],
                _key: &'a str,
            ) -> Fut<'a, OrderCommand> {
                Box::pin(async {
                    Ok(OrderCommand {
                        id: "ord1".to_owned(),
                        status: "completed".to_owned(),
                        version: 2,
                        journal_id: None,
                    })
                })
            }

            fn fail_qc_order<'a>(
                &'a self,
                _id: &'a str,
                _expected_version: i64,
                _reason: &'a str,
                _entry_date: Option<&'a str>,
                _key: &'a str,
            ) -> Fut<'a, OrderCommand> {
                Box::pin(async {
                    Ok(OrderCommand {
                        id: "ord1".to_owned(),
                        status: "qc_failed".to_owned(),
                        version: 2,
                        journal_id: None,
                    })
                })
            }

            fn rework_order<'a>(
                &'a self,
                _id: &'a str,
                _expected_version: i64,
                _reason: &'a str,
                _entry_date: Option<&'a str>,
                _key: &'a str,
            ) -> Fut<'a, OrderCommand> {
                Box::pin(async {
                    Ok(OrderCommand {
                        id: "ord1".to_owned(),
                        status: "in_progress".to_owned(),
                        version: 2,
                        journal_id: None,
                    })
                })
            }
        }
        let attachments = vec!["set-1".to_owned()];
        let report = ReportOrder {
            output_quantity: "1".to_owned(),
            scrap_quantity: "0".to_owned(),
            labor_cost: "0".to_owned(),
            overhead_cost: "0".to_owned(),
        };
        assert_eq!(
            run(Blind.report_order_evidence(
                "ord1",
                1,
                "run finished",
                None,
                &report,
                &attachments,
                "key-evidence-2001",
            ))
            .expect_err("report evidence must fail on a base-only port"),
            ManufacturingError::Invalid(
                "work order output report evidence attachment sets are unavailable here".to_owned()
            )
        );
        assert_eq!(
            run(Blind.pass_qc_order_evidence(
                "ord1",
                1,
                "qc passed",
                None,
                &[],
                "none",
                &attachments,
                "key-evidence-2002",
            ))
            .expect_err("pass evidence must fail on a base-only port"),
            ManufacturingError::Invalid(
                "work order QC pass evidence attachment sets are unavailable here".to_owned()
            )
        );
        assert_eq!(
            run(Blind.fail_qc_order_evidence(
                "ord1",
                1,
                "surface defects",
                None,
                &attachments,
                "key-evidence-2003",
            ))
            .expect_err("fail evidence must fail on a base-only port"),
            ManufacturingError::Invalid(
                "work order QC fail evidence attachment sets are unavailable here".to_owned()
            )
        );
        assert_eq!(
            run(Blind.rework_order_evidence(
                "ord1",
                1,
                "rework defects",
                None,
                &attachments,
                "key-evidence-2004",
            ))
            .expect_err("rework evidence must fail on a base-only port"),
            ManufacturingError::Invalid(
                "work order rework evidence attachment sets are unavailable here".to_owned()
            )
        );
        let done = run(Blind.report_order_evidence(
            "ord1",
            1,
            "run finished",
            None,
            &report,
            &[],
            "key-evidence-2005",
        ))
        .expect("empty evidence delegates to the base method");
        assert_eq!(done.status, "awaiting_qc");
    }

    #[test]
    fn scrap_requires_journal_id() {
        let null_body =
            r#"{"data":{"id":"ord1","status":"cancelled","version":4,"journalId":null},"context":{}}"#;
        let err = run(port(null_body).scrap_order("ord1", 3, "qc failed batch", "key-oscrap-2001"))
            .expect_err("scrap without journal must fail");
        assert_eq!(
            err,
            ManufacturingError::Unavailable(
                "work order command result does not match the submitted change".to_owned()
            )
        );
        let jr_body =
            r#"{"data":{"id":"ord1","status":"cancelled","version":4,"journalId":"jr9"},"context":{}}"#;
        let done = run(port(jr_body).scrap_order("ord1", 3, "qc failed batch", "key-oscrap-2002"))
            .expect("scrap with journal");
        assert_eq!(done.journal_id.as_deref(), Some("jr9"));
    }

    fn stored_cancel_body(key: &str, actor: &str, reason: &str) -> String {
        format!(
            r#"{{"data":[{{"id":"mfg-event-{key}","order_id":"ord1","version":3,"action":"cancel","actor_id":"{actor}","reason":"{reason}","status":"cancelled","created_at":10}}],"context":{{}}}}"#
        )
    }

    #[test]
    fn cancel_order_posts_then_rereads_persisted_event() {
        let ack = |body: String| {
            Ok(TransportResponse {
                status: 200,
                body,
            })
        };
        let receipt = r#"{"data":{"id":"ord1","status":"cancelled","version":3,"journalId":null},"context":{}}"#.to_owned();
        let stored = stored_cancel_body("key-cancel-3001", "user1", "plan changed");
        let cancel_port = HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            Scripted::new(vec![ack(receipt), ack(stored)]),
        )
        .with_context_user("user1");
        let done = run(cancel_port.cancel_order("ord1", 2, "  plan changed  ", "key-cancel-3001"))
            .expect("persisted cancel");
        assert_eq!(done.id, "ord1");
        assert_eq!(done.status, "cancelled");
        assert_eq!(done.version, 3);
        assert_eq!(done.journal_id, None);
        let calls = cancel_port.transport.calls();
        assert_eq!(calls.len(), 2);
        assert!(calls[1].0.contains("/production/orders/ord1/events"));
    }

    #[test]
    fn cancel_order_unverified_when_stored_actor_differs() {
        let ack = |body: String| {
            Ok(TransportResponse {
                status: 200,
                body,
            })
        };
        let receipt = r#"{"data":{"id":"ord1","status":"cancelled","version":3,"journalId":"jr3"},"context":{}}"#.to_owned();
        let stored = stored_cancel_body("key-cancel-3002", "user2", "plan changed");
        let cancel_port = HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            Scripted::new(vec![ack(receipt), ack(stored)]),
        )
        .with_context_user("user1");
        let err = run(cancel_port.cancel_order("ord1", 2, "plan changed", "key-cancel-3002"))
            .expect_err("foreign stored actor must fail");
        assert_eq!(
            err,
            ManufacturingError::Unavailable(
                "work order command result does not match the submitted change".to_owned()
            )
        );
        assert_eq!(cancel_port.transport.calls().len(), 2);
    }

    #[test]
    fn cancel_order_unverified_when_persisted_event_missing() {
        let ack = |body: String| {
            Ok(TransportResponse {
                status: 200,
                body,
            })
        };
        let receipt = r#"{"data":{"id":"ord1","status":"cancelled","version":3,"journalId":null},"context":{}}"#.to_owned();
        let stored = r#"{"data":[{"id":"evt-2","order_id":"ord1","version":2,"action":"reserve","actor_id":"user1","reason":"reserve materials","status":"reserved","created_at":9}],"context":{}}"#.to_owned();
        let cancel_port = HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            Scripted::new(vec![ack(receipt), ack(stored)]),
        );
        let err = run(cancel_port.cancel_order("ord1", 2, "plan changed", "key-cancel-3003"))
            .expect_err("missing persisted cancel event must fail");
        assert_eq!(
            err,
            ManufacturingError::Unavailable(
                "work order command result does not match the submitted change".to_owned()
            )
        );
        assert_eq!(cancel_port.transport.calls().len(), 2);
    }

    #[test]
    fn cancel_order_rejects_wrong_receipt_without_readback() {
        let wrong = r#"{"data":{"id":"ord1","status":"in_progress","version":3,"journalId":null},"context":{}}"#;
        let cancel_port = port(wrong);
        let err = run(cancel_port.cancel_order("ord1", 2, "plan changed", "key-cancel-3004"))
            .expect_err("wrong cancel receipt must fail");
        assert_eq!(
            err,
            ManufacturingError::Unavailable(
                "work order command result does not match the submitted change".to_owned()
            )
        );
        let scripted = HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            Scripted::new(vec![Ok(TransportResponse {
                status: 200,
                body: wrong.to_owned(),
            })]),
        );
        let err = run(scripted.cancel_order("ord1", 2, "plan changed", "key-cancel-3004"))
            .expect_err("wrong cancel receipt must fail before readback");
        assert_eq!(
            err,
            ManufacturingError::Unavailable(
                "work order command result does not match the submitted change".to_owned()
            )
        );
        assert_eq!(scripted.transport.calls().len(), 1);
    }

    #[test]
    fn production_progress_receipts_reject_journal_id() {
        let operation = CompleteOperation {
            operation_id: "op1".to_owned(),
            labor_minutes: 10,
            machine_minutes: 5,
        };
        let journaled =
            r#"{"data":{"id":"ord1","status":"in_progress","version":2,"journalId":"jr9"},"context":{}}"#;
        let err = run(port(journaled).complete_order_operation(
            "ord1",
            1,
            "step done",
            None,
            &operation,
            "key-complete-2002",
        ))
        .expect_err("progress with journal must fail");
        assert_eq!(
            err,
            ManufacturingError::Unavailable(
                "work order command result does not match the submitted change".to_owned()
            )
        );
        let clean =
            r#"{"data":{"id":"ord1","status":"in_progress","version":2,"journalId":null},"context":{}}"#;
        let done = run(port(clean).complete_order_operation(
            "ord1",
            1,
            "step done",
            None,
            &operation,
            "key-complete-2003",
        ))
        .expect("progress without journal");
        assert_eq!(done.journal_id, None);
        let report = ReportOrder {
            output_quantity: "1".to_owned(),
            scrap_quantity: "0".to_owned(),
            labor_cost: "0".to_owned(),
            overhead_cost: "0".to_owned(),
        };
        let journaled =
            r#"{"data":{"id":"ord1","status":"awaiting_qc","version":4,"journalId":"jr9"},"context":{}}"#;
        let err = run(port(journaled).report_order(
            "ord1",
            3,
            "run finished",
            None,
            &report,
            "key-report-2001",
        ))
        .expect_err("report with journal must fail");
        assert_eq!(
            err,
            ManufacturingError::Unavailable(
                "work order command result does not match the submitted change".to_owned()
            )
        );
        let clean =
            r#"{"data":{"id":"ord1","status":"awaiting_qc","version":4,"journalId":null},"context":{}}"#;
        let done = run(port(clean).report_order(
            "ord1",
            3,
            "run finished",
            None,
            &report,
            "key-report-2002",
        ))
        .expect("report without journal");
        assert_eq!(done.journal_id, None);
        let costed = ReportOrder {
            output_quantity: "1".to_owned(),
            scrap_quantity: "0".to_owned(),
            labor_cost: "30.00".to_owned(),
            overhead_cost: "0".to_owned(),
        };
        let journaled =
            r#"{"data":{"id":"ord1","status":"awaiting_qc","version":4,"journalId":"jr9"},"context":{}}"#;
        let done = run(port(journaled).report_order(
            "ord1",
            3,
            "run finished",
            None,
            &costed,
            "key-report-2003",
        ))
        .expect("costed report with journal");
        assert_eq!(done.journal_id.as_deref(), Some("jr9"));
        let clean =
            r#"{"data":{"id":"ord1","status":"awaiting_qc","version":4,"journalId":null},"context":{}}"#;
        let err = run(port(clean).report_order(
            "ord1",
            3,
            "run finished",
            None,
            &costed,
            "key-report-2004",
        ))
        .expect_err("costed report without journal must fail");
        assert_eq!(
            err,
            ManufacturingError::Unavailable(
                "work order command result does not match the submitted change".to_owned()
            )
        );
    }

    #[test]
    fn assign_initial_flow_zero_version_mints_version_two() {
        let input = |expected_version: i64| FlowAssign {
            step_key: "approve".to_owned(),
            user_id: "user-2".to_owned(),
            expected_version,
            record_version: 2,
            reason: "hand to approver please".to_owned(),
        };
        let first = r#"{"data":{"id":"count-1","version":2}}"#;
        let done = run(port(first).assign_initial_flow("count-1", &input(0), "key-flow-2001"))
            .expect("first flow assignment");
        assert_eq!(done.version, 2);
        let stale = r#"{"data":{"id":"count-1","version":1}}"#;
        let err = run(port(stale).assign_initial_flow("count-1", &input(0), "key-flow-2002"))
            .expect_err("first assignment must not mint version one");
        assert_eq!(
            err,
            ManufacturingError::Unavailable(
                "malformed initial physical stock receipt".to_owned()
            )
        );
        let next = r#"{"data":{"id":"count-1","version":4}}"#;
        let done = run(port(next).assign_initial_flow("count-1", &input(3), "key-flow-2003"))
            .expect("later flow assignment");
        assert_eq!(done.version, 4);
    }

    #[test]
    fn exit_next_map_unverifiable_version_never_posts() {
        let ack = |body: &str| {
            Ok(TransportResponse {
                status: 200,
                body: body.to_owned(),
            })
        };
        let initial = HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            Scripted::new(vec![ack(
                r#"{"data":{"id":"count-1","status":"submitted","version":2}}"#,
            )]),
        );
        let err = run(initial.decide_initial(
            "count-1",
            "submit",
            i64::MAX,
            None,
            &[],
            "key-exit-map-9001",
        ))
        .expect_err("unverifiable initial decision");
        assert_eq!(
            err,
            ManufacturingError::Invalid("reload the initial physical stock count".to_owned())
        );
        assert!(initial.transport.calls().is_empty());
        let flow = FlowAssign {
            step_key: "approve".to_owned(),
            user_id: "user-2".to_owned(),
            expected_version: i64::MAX,
            record_version: 2,
            reason: "hand to approver please".to_owned(),
        };
        let assign = HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            Scripted::new(vec![ack(r#"{"data":{"id":"count-1","version":2}}"#)]),
        );
        let err = run(assign.assign_initial_flow("count-1", &flow, "key-exit-map-9002"))
            .expect_err("unverifiable flow assignment");
        assert_eq!(
            err,
            ManufacturingError::Invalid("reload the initial physical stock count".to_owned())
        );
        assert!(assign.transport.calls().is_empty());
        let decision = PrepDecisionInput {
            company_id: "co1".to_owned(),
            context_key: "a".repeat(64),
            expected_version: i64::MAX,
            action: "approve".to_owned(),
            reason: "profile looks correct".to_owned(),
        };
        let profile = HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            Scripted::new(vec![ack(
                r#"{"data":{"id":"profile-1","status":"approved","version":4}}"#,
            )]),
        );
        let err = run(profile.decide_prep_profile("profile-1", &decision, "key-exit-map-9003"))
            .expect_err("unverifiable profile decision");
        assert_eq!(
            err,
            ManufacturingError::Invalid(
                "reload the production account profile before reviewing".to_owned()
            )
        );
        assert!(profile.transport.calls().is_empty());
        let reachable = PrepDecisionInput {
            expected_version: 3,
            ..decision
        };
        let done = run(
            port(r#"{"data":{"id":"profile-1","status":"approved","version":4}}"#)
                .decide_prep_profile("profile-1", &reachable, "key-exit-map-9004"),
        )
        .expect("reachable profile decision");
        assert_eq!(done.version, 4);
    }

    #[test]
    fn initial_record_and_flow_bind_exact_company_and_record() {
        let scoped = |body: &str, company: &str| {
            HttpManufacturingPort::new(
                "https://acme.example.test",
                "acme",
                Vec::new(),
                Fixed {
                    reply: (200, body.to_owned()),
                },
            )
            .with_context(
                Context::new(company, "as1", 7, 3, None, None).expect("context"),
            )
        };
        let record_view = r#"{"data":{"companyId":"co1","available":true,"currency":"THB","documentCurrency":null,"contextKey":null,"unavailableReason":null,"canPrepare":false,"canCreateWarehouse":false,"canCreateProduct":false,"selection":{"warehouseId":null,"productId":null,"countDate":null},"readiness":{"schemaAvailable":true,"postingConfigured":false,"varianceAccountAvailable":false,"postingPeriodAvailable":false},"warehouses":[],"branches":[],"products":[],"record":{"sourceKind":"manufacturing-initial-physical-stock-count","id":"cnt1","number":"IC-1","status":"submitted","version":2,"countDate":"2026-09-01","reason":"opening physical count","warehouseId":"wh1","warehouseName":"Main warehouse","productId":"prod1","sku":"SKU-1","productName":"Widget A","unit":"each","trackingMode":"none","countedQuantity":"25","countedValue":"250.00","unitCost":"10.00","lots":[],"journalId":null,"canSubmit":false,"canApprove":true,"canPost":false,"canReject":true,"canCancel":false,"decisions":[{"action":"submit","reason":null,"actorName":"Planner One","createdAt":100}]}}}"#;
        let page = run(scoped(record_view, "co1").initial_record("cnt1"))
            .expect("initial record for exact company and id");
        let record = page.record.expect("record present");
        assert_eq!(record.id, "cnt1");
        assert!(record.can_approve);
        assert!(matches!(
            run(scoped(record_view, "co1").initial_record("cnt2"))
                .expect_err("foreign record id must fail"),
            ManufacturingError::Unavailable(_)
        ));
        assert!(matches!(
            run(scoped(record_view, "co2").initial_record("cnt1"))
                .expect_err("foreign company must fail"),
            ManufacturingError::Unavailable(_)
        ));
        let wrong_kind = record_view.replace(
            "manufacturing-initial-physical-stock-count",
            "initial-physical-stock-count",
        );
        assert!(matches!(
            run(scoped(&wrong_kind, "co1").initial_record("cnt1"))
                .expect_err("foreign source kind must fail"),
            ManufacturingError::Unavailable(_)
        ));
        let flow_body = r#"{"data":{"kind":"stock_count","recordId":"cnt1","recordVersion":2,"version":0,"canAct":true,"canManage":true,"blocker":null,"steps":[{"key":"review","action":"Review count","primary":null,"blocker":null}]}}"#;
        let flow = run(scoped(flow_body, "co1").initial_flow("cnt1"))
            .expect("initial flow for exact record");
        assert_eq!(flow.record_id, "cnt1");
        assert_eq!(flow.version, 0);
        assert!(matches!(
            run(scoped(flow_body, "co1").initial_flow("cnt2"))
                .expect_err("foreign flow record must fail"),
            ManufacturingError::Unavailable(_)
        ));
    }

    #[test]
    fn settings_views_bind_exact_company() {
        let scoped = |body: &str, company: &str| {
            HttpManufacturingPort::new(
                "https://acme.example.test",
                "acme",
                Vec::new(),
                Fixed {
                    reply: (200, body.to_owned()),
                },
            )
            .with_context(
                Context::new(company, "as1", 7, 3, None, None).expect("context"),
            )
        };
        let posting = r#"{"data":{"companyId":"co1","available":false,"canConfigure":false,"configured":null,"version":null,"contextKey":null,"configuration":null,"charts":[],"accounts":[],"expectedSalesDefaults":null,"requiresApprovedDefaults":false,"unsupportedExistingMapping":false,"unavailableReason":"authority-required"}}"#;
        assert_eq!(
            run(scoped(posting, "co1").posting_view())
                .expect("posting view for exact company")
                .company_id,
            "co1"
        );
        assert!(matches!(
            run(scoped(posting, "co2").posting_view()).expect_err("foreign posting company"),
            ManufacturingError::Unavailable(_)
        ));
        assert_eq!(
            run(port(posting).posting_view())
                .expect("posting view without held context")
                .company_id,
            "co1"
        );
        let prep = prereq_purchase_body();
        assert_eq!(
            run(scoped(&prep, "co1").prep_view())
                .expect("prep view for exact company")
                .company_id,
            "co1"
        );
        assert!(matches!(
            run(scoped(&prep, "co2").prep_view()).expect_err("foreign prep company"),
            ManufacturingError::Unavailable(_)
        ));
        let profiles = r#"{"data":{"companyId":"co1","available":false,"canPrepare":false,"unsupportedExistingMapping":false,"contextKey":null,"currency":null,"chartId":null,"unavailableReason":"authority-required","charts":[],"accounts":[],"profiles":[]}}"#;
        assert_eq!(
            run(scoped(profiles, "co1").profiles_view())
                .expect("profiles view for exact company")
                .company_id,
            "co1"
        );
        assert!(matches!(
            run(scoped(profiles, "co2").profiles_view()).expect_err("foreign profiles company"),
            ManufacturingError::Unavailable(_)
        ));
        let existing = r#"{"data":{"companyId":"co1","available":false,"schemaAvailable":false,"configured":null,"confirmed":null,"canConfirm":false,"version":null,"contextKey":null,"configuration":null,"previewChart":null,"previewAccounts":[],"effectiveSalesConfiguration":null,"expectedSalesDefaults":null,"unavailableReason":"authority-required"}}"#;
        assert_eq!(
            run(scoped(existing, "co1").existing_view())
                .expect("existing view for exact company")
                .company_id,
            "co1"
        );
        assert!(matches!(
            run(scoped(existing, "co2").existing_view()).expect_err("foreign existing company"),
            ManufacturingError::Unavailable(_)
        ));
    }

    #[test]
    fn tracked_issue_and_pass_qc_require_allocations() {
        let issue_body =
            r#"{"data":{"id":"ord1","status":"in_progress","version":3,"journalId":"jr-issue"},"context":{}}"#;
        assert!(matches!(
            run(port(issue_body).issue_order_tracked(
                "ord1",
                2,
                "issue materials",
                None,
                &[],
                true,
                "key-issue-2001",
            )),
            Err(ManufacturingError::Invalid(_))
        ));
        let allocation = MaterialAllocation {
            product_id: "prod1".to_owned(),
            lot_id: "lot1".to_owned(),
            quantity: "2.5".to_owned(),
            balance_version: 4,
        };
        let dup = vec![allocation.clone(), allocation.clone()];
        assert!(matches!(
            run(port(issue_body).issue_order_tracked(
                "ord1",
                2,
                "issue materials",
                None,
                &dup,
                true,
                "key-issue-2002",
            )),
            Err(ManufacturingError::Invalid(_))
        ));
        let huge = vec![MaterialAllocation {
            quantity: "1234567890123".to_owned(),
            ..allocation.clone()
        }];
        assert!(matches!(
            run(port(issue_body).issue_order_tracked(
                "ord1",
                2,
                "issue materials",
                None,
                &huge,
                true,
                "key-issue-2003",
            )),
            Err(ManufacturingError::Invalid(_))
        ));
        let unjournaled =
            r#"{"data":{"id":"ord1","status":"in_progress","version":3,"journalId":null},"context":{}}"#;
        let err = run(port(unjournaled).issue_order_tracked(
            "ord1",
            2,
            "issue materials",
            None,
            &[allocation.clone()],
            true,
            "key-issue-2005",
        ))
        .expect_err("tracked issue without journal must fail");
        assert_eq!(
            err,
            ManufacturingError::Unavailable(
                "work order command result does not match the submitted change".to_owned()
            )
        );
        let done = run(port(issue_body).issue_order_tracked(
            "ord1",
            2,
            "issue materials",
            None,
            &[allocation],
            true,
            "key-issue-2004",
        ))
        .expect("tracked issue with lot");
        assert_eq!(done.status, "in_progress");
        assert_eq!(done.journal_id.as_deref(), Some("jr-issue"));
        let pass_body =
            r#"{"data":{"id":"ord1","status":"completed","version":5,"journalId":null},"context":{}}"#;
        assert!(matches!(
            run(port(pass_body).pass_qc_order_tracked(
                "ord1",
                4,
                "qc passed",
                None,
                &[],
                "lot",
                "key-passqc-2001",
            )),
            Err(ManufacturingError::Invalid(_))
        ));
        let plain = OutputAllocation {
            quantity: "12.5".to_owned(),
            lot_code: None,
            serial_number: None,
            expiry_date: None,
        };
        assert!(matches!(
            run(port(pass_body).pass_qc_order_tracked(
                "ord1",
                4,
                "qc passed",
                None,
                &[plain.clone()],
                "lot",
                "key-passqc-2002",
            )),
            Err(ManufacturingError::Invalid(_))
        ));
        assert!(matches!(
            run(port(pass_body).pass_qc_order_tracked(
                "ord1",
                4,
                "qc passed",
                None,
                &[plain.clone(), plain.clone()],
                "none",
                "key-passqc-2003",
            )),
            Err(ManufacturingError::Invalid(_))
        ));
        let lot = OutputAllocation {
            lot_code: Some("FG-1".to_owned()),
            ..plain.clone()
        };
        let done = run(port(pass_body).pass_qc_order_tracked(
            "ord1",
            4,
            "qc passed",
            None,
            &[lot],
            "lot",
            "key-passqc-2004",
        ))
        .expect("lot pass qc");
        assert_eq!(done.status, "completed");
        let serial = OutputAllocation {
            serial_number: Some("SN-9".to_owned()),
            ..plain
        };
        let done = run(port(pass_body).pass_qc_order_tracked(
            "ord1",
            4,
            "qc passed",
            None,
            &[serial],
            "serial",
            "key-passqc-2005",
        ))
        .expect("serial pass qc");
        assert_eq!(done.status, "completed");
    }

    #[test]
    fn complete_operation_minutes_are_bounded() {
        let body =
            r#"{"data":{"id":"ord1","status":"in_progress","version":2,"journalId":null},"context":{}}"#;
        let operation = CompleteOperation {
            operation_id: "op1".to_owned(),
            labor_minutes: 1_000_001,
            machine_minutes: 0,
        };
        assert!(matches!(
            run(port(body).complete_order_operation(
                "ord1",
                1,
                "step done",
                None,
                &operation,
                "key-complete-2001",
            )),
            Err(ManufacturingError::Invalid(_))
        ));
    }

    struct Routed {
        posting: Option<(u16, String)>,
        prereq: Option<(u16, String)>,
        calls: std::sync::Mutex<Vec<String>>,
    }

    impl Routed {
        fn get_calls(&self) -> Vec<String> {
            self.calls.lock().expect("calls").clone()
        }
    }

    impl Transport for Routed {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("calls").push(url.to_owned());
            let reply = if url.ends_with("/prerequisites") {
                &self.prereq
            } else {
                &self.posting
            };
            match reply {
                Some((status, body)) => Ok(TransportResponse {
                    status: *status,
                    body: body.clone(),
                }),
                None => Err("connection refused".to_owned()),
            }
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unexpected post".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unexpected patch".to_owned())
        }
    }

    fn routed_port(
        posting: Option<(u16, String)>,
        prereq: Option<(u16, String)>,
    ) -> HttpManufacturingPort<Routed> {
        HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            Routed {
                posting,
                prereq,
                calls: std::sync::Mutex::new(Vec::new()),
            },
        )
    }

    fn prereq_ready_body() -> String {
        format!(
            r#"{{"data":{{"companyId":"co1","available":true,"configured":false,"functionalCurrency":"THB","contextKey":"{}","unavailableReason":null,"unsupportedExistingMapping":false,"canCreateChart":true,"canCreateAccount":false,"canCreatePeriod":false,"canConfirmRate":false,"charts":[{{"id":"chart1","name":"Main THB chart","baseCurrency":"THB"}}],"accounts":[],"periods":[],"rates":[]}}}}"#,
            "a".repeat(64)
        )
    }

    fn prereq_purchase_body() -> String {
        r#"{"data":{"companyId":"co1","available":false,"configured":null,"functionalCurrency":"THB","contextKey":null,"unavailableReason":"purchase-required","unsupportedExistingMapping":false,"canCreateChart":false,"canCreateAccount":false,"canCreatePeriod":false,"canConfirmRate":false,"charts":[],"accounts":[],"periods":[],"rates":[]}}"#
            .to_owned()
    }

    #[test]
    fn posting_view_404_and_503_render_prerequisites() {
        let ready = routed_port(
            Some((404, "missing".to_owned())),
            Some((200, prereq_ready_body())),
        );
        let page = run(ready.posting_view()).expect("404 posting view renders prerequisites");
        assert_eq!(page.company_id, "co1");
        assert!(page.available);
        assert_eq!(page.configured, Some(false));
        assert_eq!(page.version, Some(0));
        assert!(page.can_configure);
        assert_eq!(page.context_key, Some("a".repeat(64)));
        assert_eq!(page.configuration, None);
        assert_eq!(page.charts.len(), 1);
        assert_eq!(page.charts[0].id, "chart1");
        assert!(page.accounts.is_empty());
        assert_eq!(page.expected_sales_defaults, None);
        assert!(!page.requires_approved_defaults);
        assert!(!page.unsupported_existing_mapping);
        assert_eq!(page.unavailable_reason, None);
        assert!(page.access.read);
        let calls = ready.transport.get_calls();
        assert_eq!(calls.len(), 2);
        assert!(calls[0].ends_with("/production/posting-setup"));
        assert!(calls[1].ends_with("/production/posting-setup/prerequisites"));
        let purchase = routed_port(
            Some((503, "down".to_owned())),
            Some((200, prereq_purchase_body())),
        );
        let page = run(purchase.posting_view()).expect("503 posting view renders prerequisites");
        assert_eq!(page.company_id, "co1");
        assert!(!page.available);
        assert_eq!(page.configured, None);
        assert_eq!(page.version, None);
        assert!(!page.can_configure);
        assert_eq!(page.context_key, None);
        assert!(page.charts.is_empty());
        assert!(page.accounts.is_empty());
        assert_eq!(page.unavailable_reason.as_deref(), Some("purchase-required"));
        assert!(!page.access.read);
        let calls = purchase.transport.get_calls();
        assert_eq!(calls.len(), 2);
        assert!(calls[1].ends_with("/production/posting-setup/prerequisites"));
    }

    #[test]
    fn posting_view_prereq_failure_keeps_posting_error() {
        let denied = routed_port(
            Some((404, "missing".to_owned())),
            Some((403, "no".to_owned())),
        );
        assert_eq!(
            run(denied.posting_view()).expect_err("404 posting view"),
            ManufacturingError::NotFound
        );
        assert_eq!(denied.transport.get_calls().len(), 2);
        let stale = routed_port(Some((503, "down".to_owned())), Some((401, "no".to_owned())));
        assert!(matches!(
            run(stale.posting_view()).expect_err("503 posting view"),
            ManufacturingError::Unavailable(_)
        ));
        assert_eq!(stale.transport.get_calls().len(), 2);
        let malformed = routed_port(
            Some((404, "missing".to_owned())),
            Some((200, "{}".to_owned())),
        );
        assert_eq!(
            run(malformed.posting_view()).expect_err("404 with malformed prerequisites"),
            ManufacturingError::NotFound
        );
        assert_eq!(malformed.transport.get_calls().len(), 2);
        let foreign = routed_port(
            Some((503, "down".to_owned())),
            Some((200, prereq_ready_body().replace("co1", "co2"))),
        );
        let scoped = foreign.with_context(
            Context::new("co1", "as-1", 1, 1, None, None).expect("scoped context"),
        );
        assert!(matches!(
            run(scoped.posting_view()).expect_err("503 with foreign prerequisites"),
            ManufacturingError::Unavailable(_)
        ));
        assert_eq!(scoped.transport.get_calls().len(), 2);
    }

    #[test]
    fn posting_view_auth_conflict_and_malformed_surface_without_prereq_call() {
        let denied = routed_port(
            Some((403, "no".to_owned())),
            Some((200, prereq_ready_body())),
        );
        assert_eq!(
            run(denied.posting_view()).expect_err("403 posting view"),
            ManufacturingError::Forbidden
        );
        assert_eq!(denied.transport.get_calls().len(), 1);
        let stale = routed_port(
            Some((401, "no".to_owned())),
            Some((200, prereq_ready_body())),
        );
        assert_eq!(
            run(stale.posting_view()).expect_err("401 posting view"),
            ManufacturingError::Unauthorized
        );
        assert_eq!(stale.transport.get_calls().len(), 1);
        let bad = routed_port(
            Some((200, "{}".to_owned())),
            Some((200, prereq_ready_body())),
        );
        assert!(matches!(
            run(bad.posting_view()).expect_err("malformed posting view"),
            ManufacturingError::Unavailable(_)
        ));
        assert_eq!(bad.transport.get_calls().len(), 1);
        let changed = routed_port(
            Some((409, "changed".to_owned())),
            Some((200, prereq_ready_body())),
        );
        assert!(matches!(
            run(changed.posting_view()).expect_err("409 posting view"),
            ManufacturingError::Conflict(_)
        ));
        assert_eq!(changed.transport.get_calls().len(), 1);
    }

    #[test]
    fn posting_view_down_surfaces_unavailable_with_single_call() {
        let down = routed_port(None, None);
        assert_eq!(
            run(down.posting_view()).expect_err("down posting view"),
            ManufacturingError::Unavailable("connection refused".to_owned())
        );
        assert_eq!(down.transport.get_calls().len(), 1);
    }

    fn resource_row(id: &str) -> String {
        format!(
            "{{\"id\":\"{id}\",\"company_id\":\"co1\",\"branch_id\":\"br1\",\"code\":\"LINE-1\",\"name\":\"Assembly line\",\"daily_minutes\":480,\"work_weekdays\":[1,2,3,4,5],\"status\":\"active\",\"version\":2,\"created_by\":\"u1\",\"created_at\":1,\"updated_at\":2}}"
        )
    }

    fn recommendation_row(id: &str) -> String {
        format!(
            "{{\"id\":\"{id}\",\"company_id\":\"co1\",\"branch_id\":\"br1\",\"scenario_id\":\"scn1\",\"scenario_version\":2,\"recommended_quantity_milli\":25000,\"required_minutes\":440,\"feasible_date\":\"2026-09-01\",\"status\":\"pending\",\"reviewed_by\":null,\"version\":1,\"created_by\":\"u1\",\"created_at\":1,\"updated_at\":2}}"
        )
    }

    fn planning_workspace_body(recommendations: &str, resources: &str, calendar: &str) -> String {
        format!(
            "{{\"data\":{{\"scenarios\":[],\"recommendations\":{recommendations},\"resources\":{resources},\"calendar\":{calendar},\"allocations\":[]}},\"context\":{{\"permissions\":[\"records.read\"],\"role\":\"planner\"}}}}"
        )
    }

    fn order_row(id: &str) -> String {
        format!(
            "{{\"id\":\"{id}\",\"specification_id\":\"spec1\",\"specification_version\":3,\"specification_name\":\"Widget A\",\"planned_quantity_milli\":1000,\"status\":\"planned\",\"version\":1,\"warehouse_id\":\"wh1\",\"updated_at\":10}}"
        )
    }

    #[test]
    fn list_orders_rejects_duplicate_and_malformed_rows() {
        let single = format!("{{\"data\":[{}]}}", order_row("ord1"));
        assert_eq!(run(port(&single).list_orders()).expect("one order").items.len(), 1);
        let duplicate = format!(
            "{{\"data\":[{0},{0}]}}",
            order_row("ord1")
        );
        assert!(matches!(
            run(port(&duplicate).list_orders()),
            Err(ManufacturingError::Unavailable(_))
        ));
        let malformed = format!(
            "{{\"data\":[{}]}}",
            order_row("ord1").replace("\"planned\"", "\"bogus\"")
        );
        assert!(matches!(
            run(port(&malformed).list_orders()),
            Err(ManufacturingError::Unavailable(_))
        ));
    }

    #[test]
    fn list_scenarios_and_recommendations_reject_duplicate_rows() {
        let row = "{\"id\":\"scn1\",\"specification_id\":\"spec1\",\"specification_version\":3,\"demand_quantity_milli\":25000,\"due_date\":\"2026-09-01\",\"capacity_minutes\":480,\"status\":\"calculated\",\"version\":2,\"shortages\":[]}";
        let single = format!(
            "{{\"data\":{{\"scenarios\":[{row}],\"recommendations\":[],\"resources\":[],\"calendar\":[],\"allocations\":[]}}}}"
        );
        assert_eq!(
            run(port(&single).list_scenarios())
                .expect("one scenario")
                .items
                .len(),
            1
        );
        let duplicate = format!(
            "{{\"data\":{{\"scenarios\":[{row},{row}],\"recommendations\":[],\"resources\":[],\"calendar\":[],\"allocations\":[]}}}}"
        );
        assert_eq!(
            run(port(&duplicate).list_scenarios()).expect_err("duplicate scenario"),
            ManufacturingError::Unavailable("duplicate planning scenario record".to_owned())
        );
        let single_rec = planning_workspace_body(&format!("[{}]", recommendation_row("rec1")), "[]", "[]");
        assert_eq!(
            run(port(&single_rec).list_recommendations())
                .expect("one recommendation")
                .items
                .len(),
            1
        );
        let duplicate_rec =
            planning_workspace_body(&format!("[{0},{0}]", recommendation_row("rec1")), "[]", "[]");
        assert_eq!(
            run(port(&duplicate_rec).list_recommendations()).expect_err("duplicate recommendation"),
            ManufacturingError::Unavailable("duplicate recommendation record".to_owned())
        );
    }

    #[test]
    fn list_specs_rejects_duplicate_rows() {
        let row = "{\"id\":\"spec1\",\"name\":\"Widget A\",\"mode\":\"bom\",\"output_product_id\":\"prod1\",\"batch_quantity_milli\":10000,\"expected_yield_bps\":9500,\"status\":\"approved\",\"version\":3,\"lines\":[],\"operations\":[]}";
        let single = format!("{{\"data\":{{\"specifications\":[{row}]}}}}");
        assert_eq!(
            run(port(&single).list_specs()).expect("one specification").items.len(),
            1
        );
        let duplicate = format!("{{\"data\":{{\"specifications\":[{row},{row}]}}}}");
        assert_eq!(
            run(port(&duplicate).list_specs()).expect_err("duplicate specification"),
            ManufacturingError::Unavailable("duplicate specification record".to_owned())
        );
    }

    #[test]
    fn list_order_events_rejects_duplicate_rows() {
        let row = "{\"id\":\"evt1\",\"order_id\":\"ord1\",\"version\":1,\"action\":\"release\",\"actor_id\":\"usr1\",\"reason\":\"started\",\"status\":\"planned\",\"created_at\":10}";
        let duplicate = format!("{{\"data\":[{row},{row}]}}");
        assert!(matches!(
            run(port(&duplicate).list_order_events("ord1")),
            Err(ManufacturingError::Unavailable(_))
        ));
    }

    #[test]
    fn list_order_events_parses_labor_and_output_detail() {
        let complete = "{\"id\":\"evt2\",\"order_id\":\"ord1\",\"version\":2,\"action\":\"complete-operation\",\"actor_id\":\"usr1\",\"reason\":\"operation done\",\"status\":\"in_progress\",\"created_at\":20,\"details_json\":\"{\\\"operationId\\\":\\\"op1\\\",\\\"laborMinutes\\\":45,\\\"machineMinutes\\\":30}\"}";
        let report = "{\"id\":\"evt3\",\"order_id\":\"ord1\",\"version\":3,\"action\":\"report\",\"actor_id\":\"usr1\",\"reason\":\"output done\",\"status\":\"awaiting_qc\",\"created_at\":30,\"details_json\":\"{\\\"outputQuantity\\\":\\\"12.5\\\",\\\"scrapQuantity\\\":\\\"0.5\\\",\\\"laborCost\\\":\\\"30.00\\\",\\\"overheadCost\\\":\\\"5.25\\\"}\"}";
        let body = format!("{{\"data\":[{complete},{report}]}}");
        let page = run(port(&body).list_order_events("ord1")).expect("labor events");
        assert_eq!(page.items[0].detail.labor_minutes, Some(45));
        assert_eq!(page.items[0].detail.machine_minutes, Some(30));
        assert_eq!(page.items[1].detail.output_quantity.as_deref(), Some("12.5"));
        assert_eq!(page.items[1].detail.labor_cost.as_deref(), Some("30.00"));
        assert_eq!(page.items[1].detail.overhead_cost.as_deref(), Some("5.25"));
        let bad = "{\"id\":\"evt4\",\"order_id\":\"ord1\",\"version\":4,\"action\":\"complete-operation\",\"actor_id\":\"usr1\",\"reason\":\"operation done\",\"status\":\"in_progress\",\"created_at\":40,\"details_json\":\"{\\\"laborMinutes\\\":1000001,\\\"machineMinutes\\\":0}\"}";
        let bad_body = format!("{{\"data\":[{bad}]}}");
        assert!(matches!(
            run(port(&bad_body).list_order_events("ord1")),
            Err(ManufacturingError::Unavailable(_))
        ));
    }

    #[test]
    fn get_order_rejects_foreign_detail_and_surfaces_denied_detail() {
        let foreign = format!("{{\"data\":{}}}", order_row("ord2"));
        assert!(matches!(
            run(port(&foreign).get_order("ord1")),
            Err(ManufacturingError::Unavailable(_))
        ));
        let denied = routed_port(Some((403, "no".to_owned())), None);
        assert_eq!(
            run(denied.get_order("ord1")).expect_err("403 order detail"),
            ManufacturingError::Forbidden
        );
        assert_eq!(denied.transport.get_calls().len(), 1);
    }

    #[test]
    fn order_reads_deny_when_context_lacks_read() {
        let denied = format!(
            "{{\"data\":{},\"context\":{{\"permissions\":[\"records.write\"],\"role\":\"planner\"}}}}",
            order_row("ord1")
        );
        let stale = port(&denied);
        assert_eq!(
            run(stale.get_order("ord1")).expect_err("200 without read must deny"),
            ManufacturingError::Forbidden
        );
        assert!(!run(stale.access()).expect("denied stamp").read);
        let (allowed, _) = order_detail_bodies();
        let blind_events = "{\"data\":[{\"id\":\"evt1\",\"order_id\":\"ord1\",\"version\":1,\"action\":\"release\",\"actor_id\":\"usr1\",\"reason\":\"started\",\"status\":\"planned\",\"created_at\":10}],\"context\":{\"permissions\":[\"records.write\"],\"role\":\"planner\"}}".to_owned();
        let blind = detail_port((200, allowed), (200, blind_events));
        assert_eq!(
            run(blind.order_detail("ord1")).expect_err("narrowed detail must deny"),
            ManufacturingError::Forbidden
        );
        assert!(!run(blind.access()).expect("narrowed stamp").read);
    }

    struct DetailRouted {
        order: (u16, String),
        events: (u16, String),
        calls: std::sync::Mutex<Vec<String>>,
    }

    impl DetailRouted {
        fn get_calls(&self) -> Vec<String> {
            self.calls.lock().expect("calls").clone()
        }
    }

    impl Transport for DetailRouted {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("calls").push(url.to_owned());
            let (status, body) = if url.ends_with("/events") {
                &self.events
            } else {
                &self.order
            };
            Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unexpected post".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unexpected patch".to_owned())
        }
    }

    fn detail_port(
        order: (u16, String),
        events: (u16, String),
    ) -> HttpManufacturingPort<DetailRouted> {
        HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            DetailRouted {
                order,
                events,
                calls: std::sync::Mutex::new(Vec::new()),
            },
        )
    }

    fn order_detail_bodies() -> (String, String) {
        let order = format!(
            "{{\"data\":{},\"context\":{{\"permissions\":[\"records.read\"],\"role\":\"planner\"}}}}",
            order_row("ord1")
        );
        let events = "{\"data\":[{\"id\":\"evt1\",\"order_id\":\"ord1\",\"version\":1,\"action\":\"release\",\"actor_id\":\"usr1\",\"reason\":\"started\",\"status\":\"planned\",\"created_at\":10}]}".to_owned();
        (order, events)
    }

    #[test]
    fn order_detail_parses_order_and_events() {
        let (order, events) = order_detail_bodies();
        let got = run(detail_port((200, order), (200, events)).order_detail("ord1"))
            .expect("order detail");
        assert_eq!(got.order.id, "ord1");
        assert_eq!(got.order.specification_name, "Widget A");
        assert_eq!(got.order.status, "planned");
        assert_eq!(got.events.len(), 1);
        assert_eq!(got.events[0].id, "evt1");
        assert_eq!(got.events[0].action, "release");
        assert!(got.access.read);
    }

    #[test]
    fn order_detail_rejects_foreign_order_events_and_malformed_rows() {
        let (_, events) = order_detail_bodies();
        let foreign_order = format!("{{\"data\":{}}}", order_row("ord2"));
        assert!(matches!(
            run(detail_port((200, foreign_order), (200, events.clone())).order_detail("ord1")),
            Err(ManufacturingError::Unavailable(_))
        ));
        let (order, _) = order_detail_bodies();
        let foreign_events = events.replace("\"ord1\"", "\"ord2\"");
        assert!(matches!(
            run(detail_port((200, order.clone()), (200, foreign_events)).order_detail("ord1")),
            Err(ManufacturingError::Unavailable(_))
        ));
        let malformed = format!(
            "{{\"data\":{}}}",
            order_row("ord1").replace("\"planned\"", "\"bogus\"")
        );
        assert!(matches!(
            run(detail_port((200, malformed), (200, events.clone())).order_detail("ord1")),
            Err(ManufacturingError::Unavailable(_))
        ));
        let duplicate_events = "{\"data\":[{\"id\":\"evt1\",\"order_id\":\"ord1\",\"version\":1,\"action\":\"release\",\"actor_id\":\"usr1\",\"reason\":\"started\",\"status\":\"planned\",\"created_at\":10},{\"id\":\"evt1\",\"order_id\":\"ord1\",\"version\":2,\"action\":\"reserve\",\"actor_id\":\"usr1\",\"reason\":\"started\",\"status\":\"reserved\",\"created_at\":11}]}".to_owned();
        assert!(matches!(
            run(detail_port((200, order), (200, duplicate_events)).order_detail("ord1")),
            Err(ManufacturingError::Unavailable(_))
        ));
    }

    #[test]
    fn order_detail_rejects_malformed_event_fields() {
        let (order, _) = order_detail_bodies();
        let event = |id: &str,
                     version: i64,
                     action: &str,
                     actor: &str,
                     reason: &str,
                     status: &str,
                     created: i64| {
            format!(
                r#"{{"data":[{{"id":"{id}","order_id":"ord1","version":{version},"action":"{action}","actor_id":"{actor}","reason":"{reason}","status":"{status}","created_at":{created}}}]}}"#
            )
        };
        let long_reason = "x".repeat(3001);
        let bad_bodies = [
            event("evt1", 1, "release", "usr1", "started", "bogus", 10),
            event("evt1", 1, "explode", "usr1", "started", "planned", 10),
            event("evt1", 0, "release", "usr1", "started", "planned", 10),
            event("evt1", 1, "release", "", "started", "planned", 10),
            event("evt1", 1, "release", "usr1", "no", "planned", 10),
            event("evt1", 1, "release", "usr1", &long_reason, "planned", 10),
            event("evt1", 1, "release", "usr1", "started", "planned", -1),
            event("", 1, "release", "usr1", "started", "planned", 10),
            event(r"evt\u0001", 1, "release", "usr1", "started", "planned", 10),
        ];
        for body in bad_bodies {
            assert!(matches!(
                run(detail_port((200, order.clone()), (200, body)).order_detail("ord1")),
                Err(ManufacturingError::Unavailable(_))
            ));
        }
        let duplicate_version = "{\"data\":[{\"id\":\"evt1\",\"order_id\":\"ord1\",\"version\":1,\"action\":\"release\",\"actor_id\":\"usr1\",\"reason\":\"started\",\"status\":\"planned\",\"created_at\":10},{\"id\":\"evt2\",\"order_id\":\"ord1\",\"version\":1,\"action\":\"reserve\",\"actor_id\":\"usr1\",\"reason\":\"started\",\"status\":\"reserved\",\"created_at\":11}]}".to_owned();
        assert!(matches!(
            run(detail_port((200, order.clone()), (200, duplicate_version)).order_detail("ord1")),
            Err(ManufacturingError::Unavailable(_))
        ));
        let oversized_rows: Vec<String> = (1..=1001)
            .map(|version| {
                format!(
                    r#"{{"id":"evt{version}","order_id":"ord1","version":{version},"action":"reserve","actor_id":"usr1","reason":"started","status":"reserved","created_at":10}}"#
                )
            })
            .collect();
        let oversized = format!("{{\"data\":[{}]}}", oversized_rows.join(","));
        assert!(matches!(
            run(detail_port((200, order), (200, oversized)).order_detail("ord1")),
            Err(ManufacturingError::Unavailable(_))
        ));
    }

    #[test]
    fn order_reads_reject_unbounded_ids_without_transport() {
        let (order, events) = order_detail_bodies();
        let bad_ids: Vec<String> =
            vec![" ".to_owned(), "ord\u{1}".to_owned(), "x".repeat(201)];
        for bad in &bad_ids {
            let p = detail_port((200, order.clone()), (200, events.clone()));
            assert!(matches!(
                run(p.get_order(bad)),
                Err(ManufacturingError::Invalid(_))
            ));
            assert!(matches!(
                run(p.list_order_events(bad)),
                Err(ManufacturingError::Invalid(_))
            ));
            assert!(matches!(
                run(p.order_detail(bad)),
                Err(ManufacturingError::Invalid(_))
            ));
            assert!(p.transport.get_calls().is_empty());
        }
    }

    #[test]
    fn order_detail_surfaces_denied_and_absent_without_fallback() {
        let (order, events) = order_detail_bodies();
        let denied_order = detail_port((403, "no".to_owned()), (200, events.clone()));
        assert_eq!(
            run(denied_order.order_detail("ord1")).expect_err("403 work order detail"),
            ManufacturingError::Forbidden
        );
        assert_eq!(denied_order.transport.get_calls().len(), 1);
        let denied_events = detail_port((200, order.clone()), (403, "no".to_owned()));
        assert_eq!(
            run(denied_events.order_detail("ord1")).expect_err("403 work order events"),
            ManufacturingError::Forbidden
        );
        assert_eq!(denied_events.transport.get_calls().len(), 2);
        let absent = detail_port((404, "gone".to_owned()), (200, events));
        assert_eq!(
            run(absent.order_detail("ord1")).expect_err("404 work order detail"),
            ManufacturingError::NotFound
        );
        assert_eq!(absent.transport.get_calls().len(), 1);
        let blank = detail_port((200, order), (200, "{\"data\":[]}".to_owned()));
        assert!(matches!(
            run(blank.order_detail("")),
            Err(ManufacturingError::Invalid(_))
        ));
        assert_eq!(blank.transport.get_calls().len(), 0);
        let broad_order = format!(
            "{{\"data\":{},\"context\":{{\"permissions\":[\"records.read\",\"records.write\",\"records.review\"],\"role\":\"planner\"}}}}",
            order_row("ord1")
        );
        let narrow_events = "{\"data\":[{\"id\":\"evt1\",\"order_id\":\"ord1\",\"version\":1,\"action\":\"release\",\"actor_id\":\"usr1\",\"reason\":\"started\",\"status\":\"planned\",\"created_at\":10}],\"context\":{\"permissions\":[\"records.read\"],\"role\":\"planner\"}}".to_owned();
        let divergent = detail_port((200, broad_order), (200, narrow_events));
        let got = run(divergent.order_detail("ord1")).expect("divergent work order detail");
        let narrowed = Access {
            read: true,
            write: false,
            review: false,
            role: Some("planner".to_owned()),
        };
        assert_eq!(got.access, narrowed);
        assert_eq!(run(divergent.access()).expect("divergent stamp"), narrowed);
        let (narrow_order, _) = order_detail_bodies();
        let broad_events = "{\"data\":[{\"id\":\"evt1\",\"order_id\":\"ord1\",\"version\":1,\"action\":\"release\",\"actor_id\":\"usr1\",\"reason\":\"started\",\"status\":\"planned\",\"created_at\":10}],\"context\":{\"permissions\":[\"records.read\",\"records.write\",\"records.review\"],\"role\":\"reviewer\"}}".to_owned();
        let role_divergent = detail_port((200, narrow_order), (200, broad_events));
        let got = run(role_divergent.order_detail("ord1"))
            .expect("role divergent work order detail");
        let roleless = Access {
            read: true,
            write: false,
            review: false,
            role: None,
        };
        assert_eq!(got.access, roleless);
        assert_eq!(
            run(role_divergent.access()).expect("role divergent stamp"),
            roleless
        );
    }

    #[test]
    fn order_detail_default_port_is_unavailable() {
        struct Bare;
        impl ManufacturingPort for Bare {
            fn list_specs<'a>(&'a self) -> Fut<'a, SpecPage> {
                Box::pin(async { Ok(SpecPage { items: Vec::new(), access: Access::none() }) })
            }

            fn get_spec<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Spec>> {
                Box::pin(async { Ok(None) })
            }

            fn list_scenarios<'a>(&'a self) -> Fut<'a, ScenarioPage> {
                Box::pin(async { Ok(ScenarioPage { items: Vec::new(), access: Access::none() }) })
            }

            fn get_scenario<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Scenario>> {
                Box::pin(async { Ok(None) })
            }
        }
        assert!(matches!(
            run(Bare.order_detail("ord1")),
            Err(ManufacturingError::Invalid(_))
        ));
    }

    #[test]
    fn spec_detail_rejects_foreign_parent_and_surfaces_denied_detail() {
        let line = "[{\"id\":\"ln1\",\"specification_id\":\"spec2\",\"product_id\":\"mat1\",\"quantity_milli\":2000,\"substitution_group\":null,\"ordinal\":0}]";
        let foreign_parent = detail_body(line, "[]");
        assert_eq!(
            run(port(&foreign_parent).spec_detail("spec2"))
                .expect_err("foreign specification parent"),
            ManufacturingError::Unavailable("specification id mismatch".to_owned())
        );
        let denied = routed_port(Some((403, "no".to_owned())), None);
        assert_eq!(
            run(denied.spec_detail("spec1")).expect_err("403 specification detail"),
            ManufacturingError::Forbidden
        );
        assert_eq!(denied.transport.get_calls().len(), 1);
    }

    #[test]
    fn scenario_detail_surfaces_denied_without_fallback() {
        let denied = routed_port(Some((403, "no".to_owned())), None);
        assert_eq!(
            run(denied.scenario_detail("scn1"))
                .expect_err("403 planning scenario detail"),
            ManufacturingError::Forbidden
        );
        assert_eq!(denied.transport.get_calls().len(), 1);
    }

    #[test]
    fn get_spec_scenario_and_recommendation_reject_foreign_and_surface_denied_detail() {
        let line = "[{\"id\":\"ln1\",\"specification_id\":\"spec1\",\"product_id\":\"mat1\",\"quantity_milli\":2000,\"substitution_group\":null,\"ordinal\":0}]";
        let foreign_spec = detail_body(line, "[]");
        assert!(matches!(
            run(port(&foreign_spec).get_spec("spec2")),
            Err(ManufacturingError::Unavailable(_))
        ));
        assert_eq!(
            run(port(&scenario_detail_body("[]")).get_scenario("gone")).expect("absent scenario"),
            None
        );
        let denied_spec = routed_port(Some((403, "no".to_owned())), None);
        assert_eq!(
            run(denied_spec.get_spec("spec1")).expect_err("403 specification"),
            ManufacturingError::Forbidden
        );
        assert_eq!(denied_spec.transport.get_calls().len(), 1);
        let denied_scenario = routed_port(Some((403, "no".to_owned())), None);
        assert_eq!(
            run(denied_scenario.get_scenario("scn1")).expect_err("403 planning scenario"),
            ManufacturingError::Forbidden
        );
        assert_eq!(denied_scenario.transport.get_calls().len(), 1);
        let rec_body = planning_workspace_body(&format!("[{}]", recommendation_row("rec1")), "[]", "[]");
        let got = run(port(&rec_body).get_recommendation("rec1"))
            .expect("recommendation")
            .expect("rec1 present");
        assert_eq!(got.id, "rec1");
        assert_eq!(got.scenario_id, "scn1");
        assert_eq!(got.scenario_version, 2);
        assert_eq!(got.recommended_quantity_milli, 25000);
        assert_eq!(got.required_minutes, 440);
        assert_eq!(got.feasible_date, "2026-09-01");
        assert_eq!(got.state, "pending");
        assert_eq!(got.version, 1);
        assert_eq!(
            run(port(&rec_body).get_recommendation("gone")).expect("absent recommendation"),
            None
        );
        let dup_rec = planning_workspace_body(&format!("[{0},{0}]", recommendation_row("rec1")), "[]", "[]");
        assert_eq!(
            run(port(&dup_rec).get_recommendation("rec1")).expect_err("duplicate recommendation"),
            ManufacturingError::Unavailable("duplicate recommendation record".to_owned())
        );
        let denied_rec = routed_port(Some((403, "no".to_owned())), None);
        assert_eq!(
            run(denied_rec.get_recommendation("rec1")).expect_err("403 recommendation"),
            ManufacturingError::Forbidden
        );
        assert_eq!(denied_rec.transport.get_calls().len(), 1);
        let missing_rec = routed_port(Some((404, "missing".to_owned())), None);
        assert_eq!(
            run(missing_rec.get_recommendation("rec1")).expect("404 workspace"),
            None
        );
        assert_eq!(missing_rec.transport.get_calls().len(), 1);
    }

    #[test]
    fn get_resource_parses_workspace_and_surfaces_denied_and_mismatched_rows() {
        let calendar = "[{\"resource_id\":\"res1\",\"work_date\":\"2026-09-01\",\"available_minutes\":240,\"reason\":\"public holiday\",\"version\":3,\"updated_by\":\"u1\",\"updated_at\":5}]";
        let body = planning_workspace_body(
            "[]",
            &format!("[{},{}]", resource_row("res1"), resource_row("res2")),
            calendar,
        );
        let got = run(port(&body).get_resource("res1"))
            .expect("resource")
            .expect("res1 present");
        assert_eq!(got.id, "res1");
        assert_eq!(got.branch_id, "br1");
        assert_eq!(got.code, "LINE-1");
        assert_eq!(got.name, "Assembly line");
        assert_eq!(got.daily_minutes, 480);
        assert_eq!(got.work_weekdays, vec![1, 2, 3, 4, 5]);
        assert_eq!(got.status, "active");
        assert_eq!(got.version, 2);
        assert_eq!(
            run(port(&body).get_resource("gone")).expect("absent resource"),
            None
        );
        assert_eq!(
            run(port(&body).get_resource("")).expect_err("empty resource id"),
            ManufacturingError::Invalid("planning resource id is required".to_owned())
        );
        let dup = planning_workspace_body("[]", &format!("[{0},{0}]", resource_row("res1")), "[]");
        assert_eq!(
            run(port(&dup).get_resource("res1")).expect_err("duplicate resource"),
            ManufacturingError::Unavailable("duplicate planning resource record".to_owned())
        );
        let orphan = planning_workspace_body(
            "[]",
            &format!("[{}]", resource_row("res1")),
            &calendar.replace("res1", "ghost"),
        );
        assert_eq!(
            run(port(&orphan).get_resource("res1")).expect_err("orphan calendar"),
            ManufacturingError::Unavailable("planning calendar resource mismatch".to_owned())
        );
        let denied = routed_port(Some((403, "no".to_owned())), None);
        assert_eq!(
            run(denied.get_resource("res1")).expect_err("403 resource"),
            ManufacturingError::Forbidden
        );
        let calls = denied.transport.get_calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].ends_with("/planning/workspace"));
        let missing = routed_port(Some((404, "missing".to_owned())), None);
        assert_eq!(
            run(missing.get_resource("res1")).expect("404 workspace"),
            None
        );
        assert_eq!(missing.transport.get_calls().len(), 1);
    }

    #[test]
    fn review_recommendation_pins_scoped_reply() {
        let pin_error = ManufacturingError::Unavailable(
            "recommendation command result does not match the submitted change".to_owned(),
        );
        let approved =
            r#"{"data":{"id":"rec1","status":"approved","version":2,"orderId":"ord9"},"context":{}}"#;
        let done = run(
            port(approved).review_recommendation("rec1", "approve", 1, "looks sound", "key-review-2001"),
        )
        .expect("scoped approve");
        assert_eq!(done.id, "rec1");
        assert_eq!(done.status, "approved");
        assert_eq!(done.version, 2);
        assert_eq!(done.order_id.as_deref(), Some("ord9"));
        let rejected =
            r#"{"data":{"id":"rec1","status":"rejected","version":2,"orderId":null},"context":{}}"#;
        let done = run(
            port(rejected).review_recommendation("rec1", "reject", 1, "not feasible", "key-review-2002"),
        )
        .expect("scoped reject");
        assert_eq!(done.status, "rejected");
        assert_eq!(done.order_id, None);
        let foreign =
            r#"{"data":{"id":"rec2","status":"approved","version":2,"orderId":"ord9"},"context":{}}"#;
        assert_eq!(
            run(port(foreign).review_recommendation(
                "rec1",
                "approve",
                1,
                "looks sound",
                "key-review-2003",
            ))
            .expect_err("foreign recommendation reply"),
            pin_error
        );
        let stale =
            r#"{"data":{"id":"rec1","status":"approved","version":1,"orderId":"ord9"},"context":{}}"#;
        assert_eq!(
            run(port(stale).review_recommendation(
                "rec1",
                "approve",
                1,
                "looks sound",
                "key-review-2004",
            ))
            .expect_err("stale recommendation reply"),
            pin_error
        );
        assert_eq!(
            run(port(rejected).review_recommendation(
                "rec1",
                "approve",
                1,
                "looks sound",
                "key-review-2005",
            ))
            .expect_err("approve reply with rejected status"),
            pin_error
        );
        let no_order =
            r#"{"data":{"id":"rec1","status":"approved","version":2,"orderId":null},"context":{}}"#;
        assert!(matches!(
            run(port(no_order).review_recommendation(
                "rec1",
                "approve",
                1,
                "looks sound",
                "key-review-2006",
            )),
            Err(ManufacturingError::Unavailable(_))
        ));
    }

    #[test]
    fn create_spec_pins_key_derived_reply() {
        let pin_error = ManufacturingError::Unavailable(
            "specification command result does not match the submitted change".to_owned(),
        );
        let input = CreateSpec {
            name: "Widget".to_owned(),
            mode: "make".to_owned(),
            output_product_id: "prod-1".to_owned(),
            batch_quantity: "10".to_owned(),
            expected_yield_bps: 9000,
            lines: Vec::new(),
            operations: Vec::new(),
        };
        let good =
            r#"{"data":{"id":"mfg-spec-key-create-1","status":"draft","version":1},"context":{}}"#;
        let done = run(port(good).create_spec(&input, "key-create-1")).expect("key-derived create");
        assert_eq!(done.id, "mfg-spec-key-create-1");
        assert_eq!(done.status, "draft");
        assert_eq!(done.version, 1);
        for body in [
            r#"{"data":{"id":"mfg-spec-other-key","status":"draft","version":1},"context":{}}"#,
            r#"{"data":{"id":"mfg-spec-key-create-1","status":"approved","version":1},"context":{}}"#,
            r#"{"data":{"id":"mfg-spec-key-create-1","status":"draft","version":2},"context":{}}"#,
        ] {
            assert_eq!(
                run(port(body).create_spec(&input, "key-create-1"))
                    .expect_err("create reply that does not match the submitted change"),
                pin_error
            );
        }
    }

    #[test]
    fn review_spec_pins_scoped_reply() {
        let pin_error = ManufacturingError::Unavailable(
            "specification command result does not match the submitted change".to_owned(),
        );
        for (action, status) in [
            ("approve", "approved"),
            ("reject", "rejected"),
            ("retire", "retired"),
        ] {
            let body = format!(
                r#"{{"data":{{"id":"spec1","status":"{status}","version":2}},"context":{{}}}}"#
            );
            let done = run(port(&body).review_spec(
                "spec1",
                action,
                1,
                "looks sound",
                "key-review-3001",
            ))
            .expect("scoped review");
            assert_eq!(done.id, "spec1");
            assert_eq!(done.status, status);
            assert_eq!(done.version, 2);
            let other = if status == "approved" { "rejected" } else { "approved" };
            let wrong_status = format!(
                r#"{{"data":{{"id":"spec1","status":"{other}","version":2}},"context":{{}}}}"#
            );
            assert_eq!(
                run(port(&wrong_status).review_spec(
                    "spec1",
                    action,
                    1,
                    "looks sound",
                    "key-review-3002",
                ))
                .expect_err("review reply with wrong status"),
                pin_error
            );
        }
        let foreign = r#"{"data":{"id":"spec2","status":"approved","version":2},"context":{}}"#;
        assert_eq!(
            run(port(foreign).review_spec("spec1", "approve", 1, "looks sound", "key-review-3003"))
                .expect_err("foreign specification reply"),
            pin_error
        );
        let stale = r#"{"data":{"id":"spec1","status":"approved","version":1},"context":{}}"#;
        assert_eq!(
            run(port(stale).review_spec("spec1", "approve", 1, "looks sound", "key-review-3004"))
                .expect_err("stale specification reply"),
            pin_error
        );
    }

    #[test]
    fn cancel_scenario_pins_scoped_reply() {
        let pin_error = ManufacturingError::Unavailable(
            "planning command result does not match the submitted change".to_owned(),
        );
        let cancelled =
            r#"{"data":{"id":"plan1","status":"cancelled","version":2},"context":{}}"#;
        let done = run(port(cancelled).cancel_scenario(
            "plan1",
            1,
            "no longer needed",
            "key-cancel-4001",
        ))
        .expect("scoped cancel");
        assert_eq!(done.id, "plan1");
        assert_eq!(done.status, "cancelled");
        assert_eq!(done.version, 2);
        let foreign =
            r#"{"data":{"id":"plan2","status":"cancelled","version":2},"context":{}}"#;
        assert_eq!(
            run(port(foreign).cancel_scenario("plan1", 1, "no longer needed", "key-cancel-4002"))
                .expect_err("foreign scenario reply"),
            pin_error
        );
        let stale = r#"{"data":{"id":"plan1","status":"cancelled","version":1},"context":{}}"#;
        assert_eq!(
            run(port(stale).cancel_scenario("plan1", 1, "no longer needed", "key-cancel-4003"))
                .expect_err("stale scenario reply"),
            pin_error
        );
        let calculated =
            r#"{"data":{"id":"plan1","status":"calculated","version":2},"context":{}}"#;
        assert_eq!(
            run(port(calculated).cancel_scenario(
                "plan1",
                1,
                "no longer needed",
                "key-cancel-4004",
            ))
            .expect_err("cancel reply with calculated status"),
            pin_error
        );
    }

    #[test]
    fn calculate_scenario_pins_scoped_reply() {
        let pin_error = ManufacturingError::Unavailable(
            "planning command result does not match the submitted change".to_owned(),
        );
        let input = CalculateScenario {
            warehouse_id: "wh1".to_owned(),
            specification_id: "spec1".to_owned(),
            specification_version: 2,
            demand_quantity: "10".to_owned(),
            due_date: "2026-01-01".to_owned(),
            start_date: None,
            capacity_minutes: 480,
            comparison_scenario_id: None,
        };
        let body = r#"{"data":{"id":"plan-key-calc-5001","recommendationId":"plan-recommendation-key-calc-5001","status":"calculated","version":1,"feasibleDate":"2026-01-02","requiredMinutes":60,"shortages":[]},"context":{}}"#;
        let done = run(port(body).calculate_scenario(&input, "key-calc-5001")).expect("scoped calculate");
        assert_eq!(done.id, "plan-key-calc-5001");
        assert_eq!(done.recommendation_id, "plan-recommendation-key-calc-5001");
        assert_eq!(done.status, "calculated");
        assert_eq!(done.version, 1);
        let foreign = r#"{"data":{"id":"plan-key-calc-9999","recommendationId":"plan-recommendation-key-calc-5001","status":"calculated","version":1,"feasibleDate":"2026-01-02","requiredMinutes":60,"shortages":[]},"context":{}}"#;
        assert_eq!(
            run(port(foreign).calculate_scenario(&input, "key-calc-5001"))
                .expect_err("foreign calculate reply"),
            pin_error
        );
        let foreign_rec = r#"{"data":{"id":"plan-key-calc-5001","recommendationId":"plan-recommendation-key-calc-9999","status":"calculated","version":1,"feasibleDate":"2026-01-02","requiredMinutes":60,"shortages":[]},"context":{}}"#;
        assert_eq!(
            run(port(foreign_rec).calculate_scenario(&input, "key-calc-5001"))
                .expect_err("foreign recommendation in calculate reply"),
            pin_error
        );
        let stale = r#"{"data":{"id":"plan-key-calc-5001","recommendationId":"plan-recommendation-key-calc-5001","status":"calculated","version":2,"feasibleDate":"2026-01-02","requiredMinutes":60,"shortages":[]},"context":{}}"#;
        assert_eq!(
            run(port(stale).calculate_scenario(&input, "key-calc-5001"))
                .expect_err("stale calculate reply"),
            pin_error
        );
    }

    #[test]
    fn calculate_with_comparison_parses_persisted_delta() {
        let base_input = CalculateScenario {
            warehouse_id: "wh1".to_owned(),
            specification_id: "spec1".to_owned(),
            specification_version: 2,
            demand_quantity: "10".to_owned(),
            due_date: "2026-01-01".to_owned(),
            start_date: None,
            capacity_minutes: 480,
            comparison_scenario_id: Some("scn0".to_owned()),
        };
        let reply = r#"{"data":{"id":"plan-key-calc-6001","recommendationId":"plan-recommendation-key-calc-6001","status":"calculated","version":1,"feasibleDate":"2026-01-02","requiredMinutes":90,"shortages":[],"context":{"comparisonScenarioId":"scn0","comparison":{"scenarioId":"scn0","sourceVersion":2,"shortageDeltaMilli":-1500,"requiredMinutesDelta":30,"feasibleDate":"2026-08-20","currentFeasibleDate":"2026-08-25"}}},"context":{}}"#;
        let transport = Scripted::new(vec![Ok(TransportResponse {
            status: 200,
            body: reply.to_owned(),
        })]);
        let client = HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            transport,
        );
        let done = run(client.calculate_scenario(&base_input, "key-calc-6001"))
            .expect("calculate with comparison");
        let comparison = done.comparison.expect("persisted comparison");
        assert_eq!(comparison.scenario_id, "scn0");
        assert_eq!(comparison.source_version, 2);
        assert_eq!(comparison.shortage_delta_milli, -1500);
        assert_eq!(comparison.required_minutes_delta, 30);
        assert_eq!(comparison.feasible_date, "2026-08-20");
        assert_eq!(comparison.current_feasible_date, "2026-08-25");
    }

    #[test]
    fn calculate_without_comparison_omits_id_and_blank_id_fails() {
        let reply = r#"{"data":{"id":"plan-key-calc-6002","recommendationId":"plan-recommendation-key-calc-6002","status":"calculated","version":1,"feasibleDate":"2026-01-02","requiredMinutes":60,"shortages":[]},"context":{}}"#;
        let transport = Scripted::new(vec![Ok(TransportResponse {
            status: 200,
            body: reply.to_owned(),
        })]);
        let client = HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            transport,
        );
        let input = CalculateScenario {
            warehouse_id: "wh1".to_owned(),
            specification_id: "spec1".to_owned(),
            specification_version: 2,
            demand_quantity: "10".to_owned(),
            due_date: "2026-01-01".to_owned(),
            start_date: None,
            capacity_minutes: 480,
            comparison_scenario_id: None,
        };
        let done = run(client.calculate_scenario(&input, "key-calc-6002"))
            .expect("calculate without comparison");
        assert_eq!(done.comparison, None);
        let blank = CalculateScenario {
            comparison_scenario_id: Some("  ".to_owned()),
            ..input.clone()
        };
        assert!(matches!(
            run(client.calculate_scenario(&blank, "key-calc-6003")),
            Err(ManufacturingError::Invalid(_))
        ));
    }

    #[test]
    fn calculate_comparison_must_match_requested_exactly() {
        let input = |comparison_scenario_id: Option<String>| CalculateScenario {
            warehouse_id: "wh1".to_owned(),
            specification_id: "spec1".to_owned(),
            specification_version: 2,
            demand_quantity: "10".to_owned(),
            due_date: "2026-01-01".to_owned(),
            start_date: None,
            capacity_minutes: 480,
            comparison_scenario_id,
        };
        let reply = |key: &str, context: &str| {
            format!(
                r#"{{"data":{{"id":"plan-{key}","recommendationId":"plan-recommendation-{key}","status":"calculated","version":1,"feasibleDate":"2026-01-02","requiredMinutes":90,"shortages":[],"context":{context}}},"context":{{}}}}"#
            )
        };
        let comparison = |id: &str| {
            format!(
                r#"{{"scenarioId":"{id}","sourceVersion":2,"shortageDeltaMilli":0,"requiredMinutesDelta":0,"feasibleDate":"2026-08-20","currentFeasibleDate":"2026-08-25"}}"#
            )
        };
        let scn0 = comparison("scn0");
        let missing = reply("key-calc-7001", "{}");
        assert!(matches!(
            run(port(&missing).calculate_scenario(
                &input(Some("scn0".to_owned())),
                "key-calc-7001"
            )),
            Err(ManufacturingError::Unavailable(_))
        ));
        let unrequested = reply(
            "key-calc-7002",
            &format!(r#"{{"comparisonScenarioId":"scn0","comparison":{scn0}}}"#),
        );
        assert!(matches!(
            run(port(&unrequested).calculate_scenario(&input(None), "key-calc-7002")),
            Err(ManufacturingError::Unavailable(_))
        ));
        let scn9 = comparison("scn9");
        let mismatched = reply(
            "key-calc-7003",
            &format!(r#"{{"comparisonScenarioId":"scn9","comparison":{scn9}}}"#),
        );
        assert!(matches!(
            run(port(&mismatched).calculate_scenario(
                &input(Some("scn0".to_owned())),
                "key-calc-7003"
            )),
            Err(ManufacturingError::Unavailable(_))
        ));
        let legacy_only = reply("key-calc-7004", &format!(r#"{{"comparison":{scn0}}}"#));
        assert!(matches!(
            run(port(&legacy_only).calculate_scenario(
                &input(Some("scn0".to_owned())),
                "key-calc-7004"
            )),
            Err(ManufacturingError::Unavailable(_))
        ));
    }

    #[test]
    fn scenario_detail_parses_persisted_comparison_and_rejects_mismatch() {
        let row = |context: &str| {
            format!(
                "{{\"data\":{{\"scenarios\":[{{\"id\":\"scn1\",\"specification_id\":\"spec1\",\"specification_version\":3,\"demand_quantity_milli\":25000,\"due_date\":\"2026-09-01\",\"capacity_minutes\":480,\"status\":\"calculated\",\"version\":2,\"shortages\":[],\"context\":{context}}}]}}}}"
            )
        };
        let good = row(r#"{"comparisonScenarioId":"scn0","comparison":{"scenarioId":"scn0","sourceVersion":4,"shortageDeltaMilli":500,"requiredMinutesDelta":-20,"feasibleDate":"2026-08-20","currentFeasibleDate":"2026-08-22"}}"#);
        let got = run(port(&good).scenario_detail("scn1")).expect("detail with comparison");
        let comparison = got.comparison.expect("persisted comparison");
        assert_eq!(comparison.scenario_id, "scn0");
        assert_eq!(comparison.source_version, 4);
        assert_eq!(comparison.shortage_delta_milli, 500);
        assert_eq!(comparison.required_minutes_delta, -20);
        let plain = row("{}");
        assert_eq!(
            run(port(&plain).scenario_detail("scn1"))
                .expect("detail without comparison")
                .comparison,
            None
        );
        let mismatch = row(r#"{"comparisonScenarioId":"scn9","comparison":{"scenarioId":"scn0","sourceVersion":4,"shortageDeltaMilli":500,"requiredMinutesDelta":-20,"feasibleDate":"2026-08-20","currentFeasibleDate":"2026-08-22"}}"#);
        assert!(matches!(
            run(port(&mismatch).scenario_detail("scn1")),
            Err(ManufacturingError::Unavailable(_))
        ));
        let orphan = row(r#"{"comparisonScenarioId":"scn0"}"#);
        assert!(matches!(
            run(port(&orphan).scenario_detail("scn1")),
            Err(ManufacturingError::Unavailable(_))
        ));
        let legacy = row(r#"{"comparison":{"scenarioId":"scn0","sourceVersion":4,"shortageDeltaMilli":500,"requiredMinutesDelta":-20,"feasibleDate":"2026-08-20","currentFeasibleDate":"2026-08-22"}}"#);
        let got = run(port(&legacy).scenario_detail("scn1")).expect("detail with legacy comparison");
        let comparison = got.comparison.expect("legacy comparison");
        assert_eq!(comparison.scenario_id, "scn0");
        assert_eq!(comparison.source_version, 4);
        assert_eq!(comparison.shortage_delta_milli, 500);
        assert_eq!(comparison.required_minutes_delta, -20);
        assert_eq!(comparison.feasible_date, "2026-08-20");
        assert_eq!(comparison.current_feasible_date, "2026-08-22");
        let legacy_id_version = row(r#"{"comparison":{"scenarioId":"scn0","sourceVersion":4}}"#);
        assert!(matches!(
            run(port(&legacy_id_version).scenario_detail("scn1")),
            Err(ManufacturingError::Unavailable(_))
        ));
        let legacy_bad_version = row(r#"{"comparison":{"scenarioId":"scn0","sourceVersion":0,"shortageDeltaMilli":500,"requiredMinutesDelta":-20,"feasibleDate":"2026-08-20","currentFeasibleDate":"2026-08-22"}}"#);
        assert!(matches!(
            run(port(&legacy_bad_version).scenario_detail("scn1")),
            Err(ManufacturingError::Unavailable(_))
        ));
    }

    #[test]
    fn failed_reply_keeps_scope_stamp_and_replay_reuses_key() {
        let ok = |status: u16, body: &str| {
            Ok(TransportResponse {
                status,
                body: body.to_owned(),
            })
        };
        let transport = Scripted::new(vec![
            ok(
                200,
                r#"{"data":{"specifications":[]},"context":{"permissions":["records.write"],"role":"planner"}}"#,
            ),
            ok(
                409,
                r#"{"error":{"message":"specification spec1 changed"},"context":{"permissions":["records.review"],"role":"reviewer"}}"#,
            ),
            Err("connection refused".to_owned()),
            ok(
                200,
                r#"{"data":{"id":"spec1","status":"approved","version":4},"context":{"permissions":["records.write"],"role":"planner"}}"#,
            ),
        ]);
        let seeded = HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            transport,
        )
        .with_context(
            Context::new("co1", "as1", 7, 3, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context"),
        )
        .with_context_user("user-1");
        let fresh = HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            Scripted::new(vec![Ok(TransportResponse {
                status: 403,
                body: r#"{"error":{"code":"FORBIDDEN","message":"no read access"}}"#
                    .to_owned(),
            })]),
        )
        .with_context(
            Context::new("co2", "as2", 1, 1, Some("east".to_owned()), None).expect("context"),
        )
        .with_context_user("user-2");
        let stamp = Access {
            read: false,
            write: true,
            review: false,
            role: Some("planner".to_owned()),
        };
        assert!(run(seeded.list_specs()).expect("seed page").access.can_write());
        assert_eq!(run(fresh.access()).expect("fresh stamp"), Access::none());
        assert_eq!(run(seeded.access()).expect("seeded stamp"), stamp);
        assert!(matches!(
            run(seeded.review_spec("spec1", "approve", 3, "looks good", "key-review-5001"))
                .expect_err("conflicted review"),
            ManufacturingError::Conflict(_)
        ));
        assert_eq!(run(seeded.access()).expect("stamp after conflict"), stamp);
        assert_eq!(
            run(seeded.review_spec("spec1", "approve", 3, "looks good", "key-review-5001"))
                .expect_err("down review"),
            ManufacturingError::Unavailable("connection refused".to_owned())
        );
        assert_eq!(run(seeded.access()).expect("stamp after outage"), stamp);
        let done = run(seeded.review_spec("spec1", "approve", 3, "looks good", "key-review-5001"))
            .expect("replayed review");
        assert_eq!(done.id, "spec1");
        assert_eq!(done.status, "approved");
        assert_eq!(done.version, 4);
        let calls = seeded.transport.calls();
        assert_eq!(calls.len(), 4);
        assert_eq!(calls[1], calls[2]);
        assert_eq!(calls[2], calls[3]);
        assert_eq!(values(&calls[1].1, "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(values(&calls[1].1, "x-erpx-context-user"), vec!["user-1"]);
        assert_eq!(values(&calls[1].1, "idempotency-key"), vec!["key-review-5001"]);
        assert_eq!(run(fresh.access()).expect("fresh stamp late"), Access::none());
        assert_eq!(fresh.transport.calls().len(), 1);
    }

    fn scoped_port(
        replies: Vec<Result<TransportResponse, String>>,
    ) -> HttpManufacturingPort<Scripted> {
        HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            Scripted::new(replies),
        )
        .with_context(
            Context::new(
                "co1",
                "as1",
                7,
                3,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("scoped context"),
        )
        .with_context_user("user-1")
    }

    fn stamp_body(permissions: &[&str], company_id: &str, user_id: &str) -> String {
        serde_json::json!({
            "data": [],
            "context": {
                "userId": user_id,
                "holdingId": "ho-1",
                "companyId": company_id,
                "branchId": "br1",
                "departmentId": "dept1",
                "branchSlug": "main",
                "departmentSlug": "ops",
                "assignmentId": "as1",
                "assignmentVersion": 3,
                "revision": 7,
                "role": "planner",
                "assignmentScopeKind": "department",
                "modules": ["manufacturing"],
                "permissions": permissions,
                "expiresAt": 1893456000000_i64,
            },
        })
        .to_string()
    }

    fn ok_reply(body: String) -> Result<TransportResponse, String> {
        Ok(TransportResponse { status: 200, body })
    }

    #[test]
    fn cold_access_primes_from_orders_list_without_record_fetch() {
        let stamp = Access {
            read: true,
            write: true,
            review: false,
            role: Some("planner".to_owned()),
        };
        let port = scoped_port(vec![ok_reply(stamp_body(
            &["records.read", "records.write"],
            "co1",
            "user-1",
        ))]);
        assert_eq!(run(port.access()).expect("cold stamp"), stamp);
        let calls = port.transport.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].0,
            "https://acme.example.test/api/v1/holdings/acme/production/orders"
        );
        assert_eq!(values(&calls[0].1, "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(values(&calls[0].1, "x-erpx-context-assignment"), vec!["as1"]);
        assert_eq!(values(&calls[0].1, "x-erpx-context-revision"), vec!["7"]);
        assert_eq!(
            values(&calls[0].1, "x-erpx-context-assignment-version"),
            vec!["3"]
        );
        assert_eq!(values(&calls[0].1, "x-erpx-context-user"), vec!["user-1"]);
        assert_eq!(values(&calls[0].1, "x-erpx-workspace-branch"), vec!["main"]);
        assert_eq!(
            values(&calls[0].1, "x-erpx-workspace-department"),
            vec!["ops"]
        );
        assert_eq!(run(port.access()).expect("warm stamp"), stamp);
        assert_eq!(port.transport.calls().len(), 1);
    }

    #[test]
    fn cold_access_write_only_stamp_denies_read_and_stays_cached() {
        let port = scoped_port(vec![ok_reply(stamp_body(
            &["records.write"],
            "co1",
            "user-1",
        ))]);
        let seen = run(port.access()).expect("write only stamp");
        assert!(!seen.read && seen.can_write() && !seen.can_review());
        assert_eq!(run(port.access()).expect("cached write only stamp"), seen);
        assert_eq!(port.transport.calls().len(), 1);
    }

    #[test]
    fn cold_access_forbidden_denial_is_cached_without_granting_read() {
        let port = scoped_port(vec![Ok(TransportResponse {
            status: 403,
            body: r#"{"error":{"code":"MANUFACTURING_SCOPE_REQUIRED","message":"Choose the current authorized Company workspace."}}"#
                .to_owned(),
        })]);
        assert_eq!(run(port.access()).expect("denied stamp"), Access::none());
        assert_eq!(
            run(port.access()).expect("cached denied stamp"),
            Access::none()
        );
        assert_eq!(port.transport.calls().len(), 1);
    }

    #[test]
    fn cold_access_stale_company_stamp_is_rejected_and_retry_reprimes() {
        let port = scoped_port(vec![
            ok_reply(stamp_body(&["records.read"], "co2", "user-1")),
            ok_reply(stamp_body(&["records.read"], "co1", "user-1")),
        ]);
        assert!(matches!(
            run(port.access()).expect_err("stale stamp"),
            ManufacturingError::Unavailable(_)
        ));
        assert!(run(port.access()).expect("reprimed stamp").read);
        assert_eq!(port.transport.calls().len(), 2);
    }

    #[test]
    fn cold_access_foreign_user_stamp_is_rejected_and_retry_reprimes() {
        let port = scoped_port(vec![
            ok_reply(stamp_body(&["records.read"], "co1", "user-2")),
            ok_reply(stamp_body(&["records.read"], "co1", "user-1")),
        ]);
        assert!(matches!(
            run(port.access()).expect_err("foreign user stamp"),
            ManufacturingError::Unavailable(_)
        ));
        assert!(run(port.access()).expect("reprimed stamp").read);
        assert_eq!(port.transport.calls().len(), 2);
    }

    #[test]
    fn cold_access_foreign_branch_stamp_is_rejected_and_retry_reprimes() {
        let foreign = serde_json::json!({
            "data": [],
            "context": {
                "userId": "user-1",
                "holdingId": "ho-1",
                "companyId": "co1",
                "branchId": "br1",
                "departmentId": "dept1",
                "branchSlug": "east",
                "departmentSlug": "ops",
                "assignmentId": "as1",
                "assignmentVersion": 3,
                "revision": 7,
                "role": "planner",
                "assignmentScopeKind": "department",
                "modules": ["manufacturing"],
                "permissions": ["records.read"],
                "expiresAt": 1893456000000_i64,
            },
        })
        .to_string();
        let port = scoped_port(vec![
            ok_reply(foreign),
            ok_reply(stamp_body(&["records.read"], "co1", "user-1")),
        ]);
        assert!(matches!(
            run(port.access()).expect_err("foreign branch stamp"),
            ManufacturingError::Unavailable(_)
        ));
        assert!(run(port.access()).expect("reprimed stamp").read);
        assert_eq!(port.transport.calls().len(), 2);
    }

    #[test]
    fn cold_access_unauthorized_stays_unprimed_and_retry_reprimes() {
        let port = scoped_port(vec![
            Ok(TransportResponse {
                status: 401,
                body: r#"{"error":{"code":"UNAUTHORIZED","message":"sign in"}}"#
                    .to_owned(),
            }),
            ok_reply(stamp_body(&["records.read"], "co1", "user-1")),
        ]);
        assert_eq!(
            run(port.access()).expect_err("down prime"),
            ManufacturingError::Unauthorized
        );
        assert!(run(port.access()).expect("retry prime").read);
        assert_eq!(port.transport.calls().len(), 2);
    }

    #[test]
    fn cold_access_outage_stays_unprimed_and_retry_reprimes() {
        let port = scoped_port(vec![
            Err("connection refused".to_owned()),
            ok_reply(stamp_body(&["records.read"], "co1", "user-1")),
        ]);
        assert_eq!(
            run(port.access()).expect_err("down prime"),
            ManufacturingError::Unavailable("connection refused".to_owned())
        );
        assert!(run(port.access()).expect("retry prime").read);
        assert_eq!(port.transport.calls().len(), 2);
    }

    #[test]
    fn cold_access_stamp_less_reply_stays_unprimed_and_retry_reprimes() {
        let port = scoped_port(vec![
            ok_reply(r#"{"data":{"specifications":[]},"context":{}}"#.to_owned()),
            ok_reply(stamp_body(&["records.read"], "co1", "user-1")),
        ]);
        assert!(matches!(
            run(port.access()).expect_err("stamp less prime"),
            ManufacturingError::Unavailable(_)
        ));
        assert!(run(port.access()).expect("retry prime").read);
        assert_eq!(port.transport.calls().len(), 2);
    }

    #[test]
    fn access_stamp_resets_when_context_changes() {
        let second = serde_json::json!({
            "data": {"specifications": []},
            "context": {
                "userId": "user-1",
                "holdingId": "ho-1",
                "companyId": "co2",
                "branchId": "br2",
                "departmentId": null,
                "branchSlug": "east",
                "departmentSlug": null,
                "assignmentId": "as2",
                "assignmentVersion": 1,
                "revision": 1,
                "role": "viewer",
                "assignmentScopeKind": "branch",
                "modules": ["manufacturing"],
                "permissions": ["records.read"],
                "expiresAt": 1893456000000_i64,
            },
        })
        .to_string();
        let port = scoped_port(vec![
            ok_reply(stamp_body(
                &["records.read", "records.write"],
                "co1",
                "user-1",
            )),
            ok_reply(second),
        ]);
        let first = run(port.access()).expect("co1 stamp");
        assert!(first.read && first.can_write());
        let port = port.with_context(
            Context::new("co2", "as2", 1, 1, Some("east".to_owned()), None)
                .expect("co2 context"),
        );
        let seen = run(port.access()).expect("co2 stamp");
        assert!(seen.read && !seen.can_write());
        let calls = port.transport.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(values(&calls[1].1, "x-erpx-context-company"), vec!["co2"]);
    }

    #[test]
    fn access_stamp_resets_when_user_changes() {
        let port = scoped_port(vec![
            ok_reply(stamp_body(&["records.read"], "co1", "user-1")),
            ok_reply(stamp_body(&["records.read"], "co1", "user-2")),
        ]);
        assert!(run(port.access()).expect("user1 stamp").read);
        let port = port.with_context_user("user-2");
        assert!(run(port.access()).expect("user2 stamp").read);
        let calls = port.transport.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(values(&calls[1].1, "x-erpx-context-user"), vec!["user-2"]);
    }

    fn role_port(
        replies: Vec<Result<TransportResponse, String>>,
    ) -> HttpManufacturingPort<Scripted> {
        HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            vec![
                ("x-erpx-context-company".to_owned(), "co-old".to_owned()),
                ("x-erpx-requested-company".to_owned(), "co-old".to_owned()),
            ],
            Scripted::new(replies),
        )
        .with_context(
            Context::new("co-old", "as-old", 1, 1, None, None).expect("stale context"),
        )
    }

    fn role_reply(status: u16, body: &str) -> Result<TransportResponse, String> {
        Ok(TransportResponse {
            status,
            body: body.to_owned(),
        })
    }

    #[test]
    fn work_role_choices_scoped_to_requested_company() {
        let body = r#"{"data":{"valid":true,"revision":7,"assignmentVersion":2,"assignmentId":"a1","companyId":"co1","userId":"u1","options":[{"id":"a1","version":2,"role":"manufacturing_manager","companyId":"co1","branchId":null,"modules":["manufacturing"],"scopeKind":"holding","scopeNodeId":null,"label":"Plant manager","validUntil":9999999999999,"branchSlug":null,"departmentSlug":null,"href":"/holdings/acme/home"},{"id":"a9","version":1,"role":"purchaser","companyId":"co2","branchId":null,"modules":[],"scopeKind":"holding","scopeNodeId":null,"label":"Foreign role","validUntil":9999999999999,"branchSlug":null,"departmentSlug":null,"href":"/holdings/acme/home"},{"id":"a2","version":1,"role":"operator","companyId":"co1","branchId":null,"modules":[],"scopeKind":"branch","scopeNodeId":null,"label":" ","validUntil":9999999999999,"branchSlug":"main","departmentSlug":null,"href":"https://evil.example/home"}]}}"#;
        let port = role_port(vec![role_reply(200, body)]);
        let choices = run(port.work_role_choices("co1")).expect("choices");
        assert_eq!(choices.company_id, "co1");
        assert_eq!(choices.revision, 7);
        assert_eq!(choices.selected_id.as_deref(), Some("a1"));
        assert_eq!(choices.selected_version, Some(2));
        assert!(choices.valid);
        let good = WorkRoleOption {
            assignment_id: "a1".to_owned(),
            assignment_version: 2,
            label: "Plant manager".to_owned(),
            role: "manufacturing_manager".to_owned(),
            href: "/holdings/acme/home".to_owned(),
        };
        assert_eq!(work_role_visible(&choices, "co1"), vec![good]);
        assert!(work_role_visible(&choices, "co-old").is_empty());
        assert!(work_role_visible(&choices, "co2").is_empty());
        assert!(work_role_pick_valid(&choices, "co1", "a1", 2, 7));
        assert!(!work_role_pick_valid(&choices, "co1", "a1", 1, 7));
        assert!(!work_role_pick_valid(&choices, "co1", "a1", 2, 6));
        assert!(!work_role_pick_valid(&choices, "co1", "a9", 1, 7));
        assert_eq!(
            work_role_selected_href(&choices, "co1"),
            Some("/holdings/acme/home".to_owned())
        );
        let revoked = WorkRoleChoices {
            valid: false,
            ..choices.clone()
        };
        assert_eq!(work_role_selected_href(&revoked, "co1"), None);
        let ready = Ok(choices);
        assert!(!work_role_none_visible(Some(&ready), "co1"));
        assert!(work_role_none_visible(Some(&ready), "co-other"));
        let calls = port.transport.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/api/v1/holdings/acme/assignments/active"));
        assert_eq!(values(&calls[0].1, "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(
            values(&calls[0].1, "x-erpx-requested-company"),
            vec!["co1"]
        );
        assert_eq!(
            values(&calls[0].1, "x-erpx-context-assignment"),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn work_role_choices_error_mapping_matches_chooser() {
        let signed_out = role_port(vec![role_reply(
            401,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"sign in"}}"#,
        )]);
        let out = run(signed_out.work_role_choices("co1"));
        assert_eq!(out, Err(ManufacturingError::Unauthorized));
        assert!(!work_role_none_visible(Some(&out), "co1"));
        let denied = role_port(vec![role_reply(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"no role"}}"#,
        )]);
        let denied_out = run(denied.work_role_choices("co1"));
        assert_eq!(denied_out, Err(ManufacturingError::Forbidden));
        assert!(work_role_none_visible(Some(&denied_out), "co1"));
        let missing = role_port(vec![role_reply(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"missing"}}"#,
        )]);
        let missing_out = run(missing.work_role_choices("co1"));
        assert_eq!(missing_out, Err(ManufacturingError::NotFound));
        assert!(work_role_none_visible(Some(&missing_out), "co1"));
        let foreign = role_port(vec![role_reply(
            200,
            r#"{"data":{"valid":true,"revision":1,"assignmentVersion":null,"assignmentId":null,"companyId":"co2","userId":"u1","options":[]}}"#,
        )]);
        assert!(matches!(
            run(foreign.work_role_choices("co1")).expect_err("foreign company"),
            ManufacturingError::Unavailable(_)
        ));
        let malformed = role_port(vec![role_reply(
            200,
            r#"{"data":{"valid":true,"revision":1,"assignmentVersion":null,"assignmentId":null,"companyId":"co1","userId":"u1","options":[{"id":"a1","version":1,"role":"operator","label":"Operator"}]}}"#,
        )]);
        assert!(matches!(
            run(malformed.work_role_choices("co1")).expect_err("malformed option"),
            ManufacturingError::Unavailable(_)
        ));
        let blank = role_port(vec![role_reply(200, "{}")]);
        assert!(matches!(
            run(blank.work_role_choices("")).expect_err("blank company"),
            ManufacturingError::Invalid(_)
        ));
        assert!(blank.transport.calls().is_empty());
    }

    #[test]
    fn work_role_choices_reject_incoherent_selection_duplicates_and_unscoped_options() {
        let option = r#"{"id":"a1","version":2,"role":"operator","companyId":"co1","label":"Operator","href":"/holdings/acme/home"}"#;
        for body in [
            format!(r#"{{"data":{{"valid":true,"revision":7,"assignmentVersion":1,"assignmentId":"a9","companyId":"co1","options":[{option}]}}}}"#),
            format!(r#"{{"data":{{"valid":false,"revision":7,"assignmentVersion":2,"assignmentId":"a1","companyId":"co1","options":[{option}]}}}}"#),
            format!(r#"{{"data":{{"valid":true,"revision":7,"assignmentVersion":2,"assignmentId":"a1","companyId":"co1","options":[{option},{option}]}}}}"#),
            r#"{"data":{"valid":true,"revision":7,"assignmentVersion":1,"assignmentId":"a1","companyId":"co1","options":[{"id":"a1","version":1,"role":"operator","label":"Operator","href":"/holdings/acme/home"}]}}"#.to_string(),
            format!(r#"{{"data":{{"valid":true,"revision":-1,"assignmentVersion":2,"assignmentId":"a1","companyId":"co1","options":[{option}]}}}}"#),
        ] {
            let port = role_port(vec![role_reply(200, &body)]);
            assert!(matches!(
                run(port.work_role_choices("co1")).expect_err("incoherent choices"),
                ManufacturingError::Unavailable(_)
            ));
        }
        let unselected = role_port(vec![role_reply(
            200,
            format!(r#"{{"data":{{"valid":false,"revision":7,"assignmentVersion":null,"assignmentId":null,"companyId":"co1","options":[{option}]}}}}"#).as_str(),
        )]);
        let choices = run(unselected.work_role_choices("co1")).expect("unselected choices");
        assert_eq!(choices.selected_id, None);
        assert_eq!(choices.selected_version, None);
        for body in [
            r#"{"data":{"assignmentId":"a1","revision":8,"href":"https://evil.example/home","companyId":"co1"}}"#,
            r#"{"data":{"assignmentId":"a1","revision":-1,"href":"/holdings/acme/home","companyId":"co1"}}"#,
            r#"{"data":{"assignmentId":"","revision":8,"href":"/holdings/acme/home","companyId":"co1"}}"#,
        ] {
            let port = role_port(vec![role_reply(200, body)]);
            assert!(matches!(
                run(port.select_work_role("co1", "a1", 2, 7)).expect_err("incoherent selection"),
                ManufacturingError::Unavailable(_)
            ));
        }
    }

    #[test]
    fn product_entry_reads_switcher_choices_and_directs_sole_manufacturing_workspace() {
        let href = "https://acme.example.test/launch?companyId=c1&app=manufacturing";
        let body = r#"{"data":{"user":{"id":"u1","name":"User","email":"u@example.test"},"workspaces":[{"key":"https://finance.example.test/launch","kind":"work","productId":"finance","companyId":"c9","target":"/holdings/acme/finance","scope":{"kind":"holding","holdingSlug":"acme"}},{"key":"__HREF__","kind":"work","productId":"manufacturing","companyId":"c1","target":"/holdings/acme/production","scope":{"kind":"holding","holdingSlug":"acme"}},{"key":"https://admin.example.test/launch","kind":"admin","productId":"admin","companyId":"c1","target":"/admin","scope":{"kind":"holding","holdingSlug":"acme"}}],"workspace":null,"roles":[],"revision":0,"provider":null}}"#
            .replace("__HREF__", href);
        let entry_port = HttpManufacturingPort::new(
            "https://acme.example.test",
            "",
            Vec::new(),
            Scripted::new(vec![role_reply(200, &body)]),
        );
        let choices = run(entry_port.product_entry_choices()).expect("entry choices");
        assert_eq!(
            choices,
            vec![ProductEntryChoice {
                product_id: "manufacturing".to_owned(),
                href: href.to_owned(),
                holding_slug: "acme".to_owned(),
            }]
        );
        let calls = entry_port.transport.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/api/v1/account/switcher-context"));
        let holding = ProductEntryHolding {
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example.test".to_owned(),
        };
        assert_eq!(
            direct_product_entry_href("manufacturing", &choices, Some(&holding)),
            Some(href.to_owned())
        );
        assert_eq!(
            direct_product_entry_href("manufacturing", &choices, None),
            Some(href.to_owned())
        );
        let cross = ProductEntryHolding {
            holding_slug: "northstar".to_owned(),
            origin: "https://northstar.example.test".to_owned(),
        };
        assert_eq!(
            direct_product_entry_href("manufacturing", &choices, Some(&cross)),
            None
        );
        assert_eq!(direct_product_entry_href("apps", &choices, None), None);
        let mut two = choices.clone();
        two.push(choices[0].clone());
        assert_eq!(direct_product_entry_href("manufacturing", &two, None), None);
        assert_eq!(direct_product_entry_href("manufacturing", &[], None), None);
    }

    #[test]
    fn product_entry_direct_rejects_unsafe_hrefs_and_maps_session_errors() {
        let base = ProductEntryChoice {
            product_id: "manufacturing".to_owned(),
            href: "/holdings/acme/production".to_owned(),
            holding_slug: "acme".to_owned(),
        };
        assert_eq!(
            direct_product_entry_href("manufacturing", std::slice::from_ref(&base), None),
            Some(base.href.clone())
        );
        for href in [
            "javascript:alert(1)",
            "http://manufacturing.example/sso",
            "//evil.example/sso",
            "https://user:secret@manufacturing.example/sso",
            "/",
            "",
            "/holdings/acme/production\nset-cookie: forged",
        ] {
            let choice = ProductEntryChoice {
                href: href.to_owned(),
                ..base.clone()
            };
            assert_eq!(
                direct_product_entry_href("manufacturing", std::slice::from_ref(&choice), None),
                None,
                "{href:?}"
            );
        }
        let wrong_product = ProductEntryChoice {
            product_id: "sales".to_owned(),
            ..base.clone()
        };
        assert_eq!(
            direct_product_entry_href("manufacturing", std::slice::from_ref(&wrong_product), None),
            None
        );
        let bad_slug = ProductEntryChoice {
            holding_slug: "Acme".to_owned(),
            ..base.clone()
        };
        assert_eq!(
            direct_product_entry_href("manufacturing", std::slice::from_ref(&bad_slug), None),
            None
        );
        let signed_out = HttpManufacturingPort::new(
            "https://acme.example.test",
            "",
            Vec::new(),
            Scripted::new(vec![role_reply(
                401,
                r#"{"error":{"code":"UNAUTHENTICATED","message":"sign in"}}"#,
            )]),
        );
        assert_eq!(
            run(signed_out.product_entry_choices()),
            Err(ManufacturingError::Unauthorized)
        );
        let malformed = HttpManufacturingPort::new(
            "https://acme.example.test",
            "",
            Vec::new(),
            Scripted::new(vec![role_reply(
                200,
                r#"{"data":{"workspaces":[{"kind":"work","productId":"manufacturing","scope":{"kind":"holding","holdingSlug":"acme"}}]}}"#,
            )]),
        );
        assert!(matches!(
            run(malformed.product_entry_choices()).expect_err("malformed row"),
            ManufacturingError::Unavailable(_)
        ));
        let empty = HttpManufacturingPort::new(
            "https://acme.example.test",
            "",
            Vec::new(),
            Scripted::new(vec![role_reply(200, r#"{"data":{"workspaces":[]}}"#)]),
        );
        assert_eq!(run(empty.product_entry_choices()).expect("empty"), Vec::new());
    }

    #[test]
    fn select_work_role_posts_versioned_pick_and_maps_stale_conflict() {
        let ok = role_port(vec![role_reply(
            200,
            r#"{"data":{"assignmentId":"a1","revision":8,"href":"/holdings/acme/home","companyId":"co1","userId":"u1","appliesToWorkspace":true}}"#,
        )]);
        let selected = run(ok.select_work_role("co1", "a1", 2, 7)).expect("selected");
        assert_eq!(
            selected,
            WorkRoleSelected {
                assignment_id: "a1".to_owned(),
                revision: 8,
                href: "/holdings/acme/home".to_owned(),
                company_id: "co1".to_owned(),
            }
        );
        let calls = ok.transport.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/api/v1/holdings/acme/assignments/active"));
        assert_eq!(
            serde_json::from_str::<Value>(&calls[0].2).expect("body"),
            serde_json::json!({"assignmentId":"a1","assignmentVersion":2,"revision":7})
        );
        assert_eq!(values(&calls[0].1, "content-type"), vec!["application/json"]);
        assert_eq!(
            values(&calls[0].1, "origin"),
            vec!["https://acme.example.test"]
        );
        assert_eq!(values(&calls[0].1, "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(
            values(&calls[0].1, "x-erpx-requested-company"),
            vec!["co1"]
        );
        assert_eq!(values(&calls[0].1, "idempotency-key"), Vec::<&str>::new());
        let stale = role_port(vec![role_reply(
            409,
            r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"changed"}}"#,
        )]);
        assert!(matches!(
            run(stale.select_work_role("co1", "a1", 2, 7)).expect_err("stale pick"),
            ManufacturingError::Conflict(_)
        ));
        let foreign = role_port(vec![role_reply(
            200,
            r#"{"data":{"assignmentId":"a1","revision":8,"href":"/holdings/acme/home","companyId":"co2","userId":"u1","appliesToWorkspace":true}}"#,
        )]);
        assert!(matches!(
            run(foreign.select_work_role("co1", "a1", 2, 7)).expect_err("foreign select"),
            ManufacturingError::Unavailable(_)
        ));
        for (company, assignment, version, revision) in [
            ("", "a1", 2, 7),
            ("co1", "", 2, 7),
            ("co1", "a1", 0, 7),
            ("co1", "a1", 2, -1),
        ] {
            let invalid = role_port(Vec::new());
            assert!(matches!(
                run(invalid.select_work_role(company, assignment, version, revision))
                    .expect_err("invalid pick"),
                ManufacturingError::Invalid(_)
            ));
            assert!(invalid.transport.calls().is_empty());
        }
    }

    #[test]
    fn work_role_calls_strip_stale_workspace_selectors() {
        let port = HttpManufacturingPort::new(
            "https://acme.example.test",
            "acme",
            vec![
                ("authorization".to_owned(), "Bearer kept".to_owned()),
                (
                    "X-ERPX-WORKSPACE-BRANCH".to_owned(),
                    "stale-branch".to_owned(),
                ),
                (
                    "X-ERPX-WORKSPACE-DEPARTMENT".to_owned(),
                    "stale-dept".to_owned(),
                ),
                (
                    "x-erpx-requested-company".to_owned(),
                    "co-old".to_owned(),
                ),
            ],
            Scripted::new(vec![
                role_reply(
                    200,
                    r#"{"data":{"valid":false,"revision":7,"assignmentVersion":null,"assignmentId":null,"companyId":"co1","userId":"u1","options":[]}}"#,
                ),
                role_reply(
                    200,
                    r#"{"data":{"assignmentId":"a1","revision":8,"href":"/holdings/acme/home","companyId":"co1","userId":"u1","appliesToWorkspace":true}}"#,
                ),
            ]),
        )
        .with_context(
            Context::new(
                "co-old",
                "as-old",
                1,
                1,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("stale context"),
        );
        run(port.work_role_choices("co1")).expect("choices");
        run(port.select_work_role("co1", "a1", 2, 7)).expect("selected");
        let calls = port.transport.calls();
        assert_eq!(calls.len(), 2);
        for call in &calls {
            assert!(call.0.ends_with("/api/v1/holdings/acme/assignments/active"));
            assert_eq!(
                values(&call.1, "x-erpx-workspace-branch"),
                Vec::<&str>::new()
            );
            assert_eq!(
                values(&call.1, "x-erpx-workspace-department"),
                Vec::<&str>::new()
            );
            assert_eq!(values(&call.1, "authorization"), vec!["Bearer kept"]);
            assert_eq!(values(&call.1, "x-erpx-context-company"), vec!["co1"]);
            assert_eq!(values(&call.1, "x-erpx-requested-company"), vec!["co1"]);
            assert_eq!(
                values(&call.1, "x-erpx-context-assignment"),
                Vec::<&str>::new()
            );
        }
        assert_eq!(
            serde_json::from_str::<Value>(&calls[1].2).expect("body"),
            serde_json::json!({"assignmentId":"a1","assignmentVersion":2,"revision":7})
        );
    }
}
