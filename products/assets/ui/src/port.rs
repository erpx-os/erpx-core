use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::legal_wire::{scoped_headers, valid_command_scope};
use erpx_client::wire::{data_envelope, error_code, error_message, escape, valid_command_key};
use erpx_client::{Context, ContextIdentity, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub cost_minor: i64,
    pub currency: String,
    pub condition: String,
    pub state: String,
    pub placement: String,
    pub custodian: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Work {
    pub id: String,
    pub title: String,
    pub asset_code: String,
    pub asset_name: String,
    pub priority: String,
    pub state: String,
    pub owner: String,
    pub scheduled_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPage {
    pub items: Vec<Asset>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AssetQuery {
    pub term: String,
    pub category: String,
    pub status: String,
    pub unit: String,
}

fn asset_query_part(value: &str) -> Result<Option<String>, AssetsError> {
    let trimmed = value.trim();
    if trimmed.chars().count() > 200 {
        return Err(AssetsError::Invalid(
            "Register filters must be 200 characters or fewer.".into(),
        ));
    }
    Ok(if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    })
}

impl AssetQuery {
    pub fn suffix(&self) -> Result<String, AssetsError> {
        let mut parts: Vec<String> = Vec::new();
        if let Some(term) = asset_query_part(&self.term)? {
            parts.push(format!("search={}", escape(&term)));
        }
        if let Some(category) = asset_query_part(&self.category)? {
            parts.push(format!("category={}", escape(&category)));
        }
        if let Some(status) = asset_query_part(&self.status)? {
            parts.push(format!("status={}", escape(&status)));
        }
        if let Some(unit) = asset_query_part(&self.unit)? {
            parts.push(format!("unit={}", escape(&unit)));
        }
        if parts.is_empty() {
            Ok("/assets".to_owned())
        } else {
            Ok(format!("/assets?{}", parts.join("&")))
        }
    }
}

pub fn asset_matches_query(asset: &Asset, query: &AssetQuery) -> bool {
    let want = query.term.trim().to_lowercase();
    let found = want.is_empty()
        || [
            asset.code.as_str(),
            asset.name.as_str(),
            asset.state.as_str(),
        ]
        .iter()
        .any(|text| text.to_lowercase().contains(&want));
    found
        && (query.category.trim().is_empty() || asset.category.trim() == query.category.trim())
        && (query.status.trim().is_empty() || asset.state.trim() == query.status.trim())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkPage {
    pub items: Vec<Work>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonOption {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinanceOption {
    pub id: String,
    pub asset_number: String,
    pub name: String,
    pub currency: String,
    pub cost_minor: i64,
    pub version: i64,
    pub status: String,
    pub activation_journal_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeOption {
    pub id: String,
    pub kind: String,
    pub display_name: String,
    pub branch_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetWorkspaceView {
    pub items: Vec<Asset>,
    pub can_create: bool,
    pub can_link_finance: bool,
    pub nodes: Vec<NodeOption>,
    pub finance_options: Vec<FinanceOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetEvent {
    pub id: String,
    pub asset_id: String,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub condition: String,
    pub lifecycle_status: String,
    pub placement: Option<String>,
    pub custodian_id: Option<String>,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaintenanceReference {
    pub id: String,
    pub title: String,
    pub status: String,
    pub priority: String,
    pub owner_id: String,
    pub scheduled_at: Option<i64>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedFinance {
    pub id: String,
    pub asset_number: String,
    pub name: Option<String>,
    pub status: String,
    pub currency: String,
    pub cost_minor: i64,
    pub accumulated_depreciation_minor: Option<i64>,
    pub version: i64,
    pub activation_journal_id: Option<String>,
    pub has_posted_disposal: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetDetailView {
    pub asset: Asset,
    pub version: i64,
    pub custodian_id: String,
    pub can_create: bool,
    pub register_settle_existing: Option<bool>,
    pub can_review: bool,
    pub can_link_finance: bool,
    pub finance_asset_id: String,
    pub finance_asset_version: Option<i64>,
    pub finance_options: Vec<FinanceOption>,
    pub people: Vec<PersonOption>,
    pub actor_id: String,
    pub retire_requester: String,
    pub history: Vec<AssetEvent>,
    pub maintenance: Vec<MaintenanceReference>,
    pub linked_finance: Option<LinkedFinance>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaceRequest {
    pub expected_version: i64,
    pub placement: String,
    pub custodian_id: String,
    pub reason: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaceOutcome {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetireRequest {
    pub expected_version: i64,
    pub reason: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetireOutcome {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionRequest {
    pub expected_version: i64,
    pub condition: String,
    pub reason: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionOutcome {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkFinanceRequest {
    pub expected_version: i64,
    pub finance_asset_id: String,
    pub finance_asset_version: i64,
    pub reason: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkFinanceOutcome {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateRequest {
    pub branch_id: String,
    pub department_id: Option<String>,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub cost: String,
    pub acquired_date: String,
    pub warranty_end: Option<String>,
    pub finance_asset_id: Option<String>,
    pub finance_asset_version: Option<i64>,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateOutcome {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub cost: String,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkDetail {
    pub id: String,
    pub title: String,
    pub asset_id: String,
    pub asset_code: String,
    pub asset_name: String,
    pub priority: String,
    pub state: String,
    pub owner: String,
    pub owner_id: String,
    pub scheduled_at: Option<i64>,
    pub downtime_started_at: Option<i64>,
    pub downtime_ended_at: Option<i64>,
    pub version: i64,
    pub owner_eligible: bool,
    pub can_review: bool,
    pub blocked_reason: String,
    pub completion_evidence: String,
    pub resulting_condition: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkEvent {
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkAssetOption {
    pub id: String,
    pub code: String,
    pub name: String,
    pub version: i64,
    pub condition: String,
    pub lifecycle_status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkWorkspaceView {
    pub can_create: bool,
    pub people: Vec<PersonOption>,
    pub assets: Vec<WorkAssetOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpareStockOption {
    pub warehouse_id: String,
    pub warehouse_name: String,
    pub product_id: String,
    pub sku: String,
    pub product_name: String,
    pub unit: String,
    pub tracking_mode: String,
    pub available_milli: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpareLotOption {
    pub lot_id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub lot_code: String,
    pub serial_number: String,
    pub quantity_milli: i64,
    pub version: i64,
    pub expiry_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Consumption {
    pub id: String,
    pub product_name: String,
    pub quantity_milli: i64,
    pub value_minor: i64,
    pub currency: String,
    pub journal_status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsumptionJournal {
    pub consumption_id: String,
    pub journal_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkJournalView {
    pub can_read_finance: bool,
    pub journals: Vec<ConsumptionJournal>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkDetailView {
    pub work: WorkDetail,
    pub can_create: bool,
    pub maintenance_settle_existing: Option<bool>,
    pub people: Vec<PersonOption>,
    pub assets: Vec<WorkAssetOption>,
    pub actor_id: String,
    pub history: Vec<WorkEvent>,
    pub stock: Vec<SpareStockOption>,
    pub lots: Vec<SpareLotOption>,
    pub consumptions: Vec<Consumption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LotAllocation {
    pub lot_id: String,
    pub quantity_milli: i64,
    pub balance_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssuePartRequest {
    pub expected_version: i64,
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
    pub entry_date: String,
    pub allocations: Vec<LotAllocation>,
    pub reason: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkChangeRequest {
    pub expected_version: i64,
    pub reason: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduleRequest {
    pub expected_version: i64,
    pub owner_id: String,
    pub scheduled_at: i64,
    pub reason: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompleteRequest {
    pub expected_version: i64,
    pub resulting_condition: String,
    pub evidence: String,
    pub reason: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateWorkRequest {
    pub asset_id: String,
    pub asset_version: i64,
    pub title: String,
    pub priority: String,
    pub owner_id: String,
    pub scheduled_at: Option<i64>,
    pub reason: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkOutcome {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DowntimeEvidence {
    pub id: String,
    pub version: String,
    pub status: String,
    pub title: String,
    pub asset_code: String,
    pub asset_name: String,
    pub started_at: i64,
    pub ended_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DowntimeQuery {
    pub from_ms: i64,
    pub to_ms: i64,
    pub text: String,
    pub limit: i32,
    pub cursor_ended_at: Option<i64>,
    pub cursor_id: Option<String>,
    pub record_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DowntimePage {
    pub items: Vec<DowntimeEvidence>,
    pub has_next: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub id: String,
    pub title: String,
    pub asset_id: String,
    pub asset_code: String,
    pub asset_name: String,
    pub priority: String,
    pub owner: String,
    pub owner_id: String,
    pub interval_days: i64,
    pub time_zone: String,
    pub first_due_local: String,
    pub next_due_local: String,
    pub next_due_at: i64,
    pub lead_days: i64,
    pub state: String,
    pub version: i64,
    pub created_by: String,
    pub edited_by: String,
    pub owner_eligible: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanPage {
    pub items: Vec<Plan>,
}

pub const LIST_PAGE_SIZE: usize = 25;

pub fn page_items<T: Clone>(items: &[T], offset: usize) -> Vec<T> {
    if offset >= items.len() {
        return Vec::new();
    }
    items[offset..]
        .iter()
        .take(LIST_PAGE_SIZE)
        .cloned()
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanEvent {
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Occurrence {
    pub id: String,
    pub work_order_id: String,
    pub due_local: String,
    pub due_at: i64,
    pub status: String,
    pub work_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanDetailView {
    pub plan: Plan,
    pub can_write: bool,
    pub can_review: bool,
    pub asset_version: Option<i64>,
    pub people: Vec<PersonOption>,
    pub actor_id: String,
    pub history: Vec<PlanEvent>,
    pub occurrences: Vec<Occurrence>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatePlanRequest {
    pub asset_id: String,
    pub asset_version: i64,
    pub title: String,
    pub priority: String,
    pub owner_id: String,
    pub interval_days: i64,
    pub first_due_at: i64,
    pub time_zone: String,
    pub lead_days: i64,
    pub reason: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevisePlanRequest {
    pub expected_version: i64,
    pub asset_id: String,
    pub asset_version: i64,
    pub title: String,
    pub priority: String,
    pub owner_id: String,
    pub interval_days: i64,
    pub first_due_at: i64,
    pub time_zone: String,
    pub lead_days: i64,
    pub reason: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanChangeRequest {
    pub expected_version: i64,
    pub reason: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanOutcome {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub work_order_id: Option<String>,
    pub next_due_at: Option<i64>,
    pub next_due_local: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialAsset {
    pub id: String,
    pub asset_number: String,
    pub name: String,
    pub status: String,
    pub version: i64,
    pub currency: String,
    pub cost_minor: i64,
    pub book_value_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialDetail {
    pub id: String,
    pub asset_number: String,
    pub name: String,
    pub status: String,
    pub version: i64,
    pub currency: String,
    pub cost_minor: i64,
    pub book_value_minor: i64,
    pub chart_id: String,
    pub account_id: String,
    pub depreciation_account_id: Option<String>,
    pub depreciation_expense_account_id: Option<String>,
    pub residual_minor: i64,
    pub useful_life_months: i64,
    pub in_service_date: String,
    pub accumulated_depreciation_minor: i64,
    pub activation_journal_id: Option<String>,
    pub can_edit: bool,
    pub can_cancel: bool,
    pub can_recognize: bool,
    pub can_prepare_disposal: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialDisposal {
    pub id: String,
    pub asset_id: String,
    pub status: String,
    pub version: i64,
    pub asset_version: i64,
    pub entry_date: String,
    pub proceeds_minor: i64,
    pub journal_id: Option<String>,
    pub period_id: Option<String>,
    pub proceeds_account_id: Option<String>,
    pub evidence_ref: Option<String>,
    pub created_by: Option<String>,
    pub decided_by: Option<String>,
    pub can_post: bool,
    pub can_cancel: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialEvent {
    pub id: String,
    pub action: String,
    pub asset_version: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialDepreciation {
    pub id: String,
    pub month: String,
    pub entry_date: String,
    pub amount_minor: i64,
    pub journal_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialLink {
    pub id: String,
    pub code: String,
    pub name: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChartOption {
    pub id: String,
    pub name: String,
    pub base_currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountOption {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: Option<String>,
    pub control_kind: Option<String>,
    pub status: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodOption {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RateOption {
    pub id: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub confirmed_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DimensionOption {
    pub id: String,
    pub code: String,
    pub name: String,
    pub required: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DimensionValueOption {
    pub dimension_id: String,
    pub code: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialPrerequisites {
    pub available: bool,
    pub context_key: Option<String>,
    pub unavailable_reason: Option<String>,
    pub can_create_chart: bool,
    pub can_create_account: bool,
    pub can_create_period: bool,
    pub can_confirm_rate: bool,
    pub charts: Vec<ChartOption>,
    pub accounts: Vec<AccountOption>,
    pub periods: Vec<PeriodOption>,
    pub rates: Vec<RateOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialPage {
    pub available: bool,
    pub context_key: Option<String>,
    pub unavailable_reason: Option<String>,
    pub can_create: bool,
    pub can_read_physical_register: bool,
    pub can_register_physical: bool,
    pub items: Vec<FinancialAsset>,
    pub accounts: Vec<AccountOption>,
    pub periods: Vec<PeriodOption>,
    pub dimensions: Vec<DimensionOption>,
    pub dimension_values: Vec<DimensionValueOption>,
    pub prerequisites: FinancialPrerequisites,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialDetailView {
    pub detail: FinancialDetail,
    pub context_key: Option<String>,
    pub can_register_physical: bool,
    pub disposals: Vec<FinancialDisposal>,
    pub events: Vec<FinancialEvent>,
    pub depreciations: Vec<FinancialDepreciation>,
    pub physical_links: Vec<FinancialLink>,
    pub accounts: Vec<AccountOption>,
    pub periods: Vec<PeriodOption>,
    pub dimensions: Vec<DimensionOption>,
    pub dimension_values: Vec<DimensionValueOption>,
    pub prerequisites: FinancialPrerequisites,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialCreateRequest {
    pub asset_number: String,
    pub name: String,
    pub account_id: String,
    pub depreciation_account_id: Option<String>,
    pub depreciation_expense_account_id: Option<String>,
    pub currency: String,
    pub cost: String,
    pub residual: String,
    pub useful_life_months: i64,
    pub in_service_date: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialEditRequest {
    pub asset_number: String,
    pub name: String,
    pub account_id: String,
    pub depreciation_account_id: Option<String>,
    pub depreciation_expense_account_id: Option<String>,
    pub currency: String,
    pub cost: String,
    pub residual: String,
    pub useful_life_months: i64,
    pub in_service_date: String,
    pub expected_version: i64,
    pub reason: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialDecisionRequest {
    pub expected_version: i64,
    pub reason: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialRecognizeRequest {
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
    pub offset_account_id: String,
    pub evidence_ref: String,
    pub dimensions: std::collections::BTreeMap<String, String>,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialDisposalRequest {
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
    pub proceeds: String,
    pub proceeds_account_id: Option<String>,
    pub gain_account_id: String,
    pub loss_account_id: String,
    pub evidence_ref: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialDecideRequest {
    pub asset_id: String,
    pub asset_version: i64,
    pub expected_version: i64,
    pub reason: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialChartRequest {
    pub context_key: String,
    pub name: String,
    pub base_currency: String,
    pub accounting_basis: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialAccountRequest {
    pub context_key: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: Option<String>,
    pub control_kind: String,
    pub is_control: bool,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialPeriodRequest {
    pub context_key: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialRateRequest {
    pub context_key: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub note: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialAssetOutcome {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub cost: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialCancelOutcome {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub cancelled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialRecognizeOutcome {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialDepreciateRequest {
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
    pub dimensions: std::collections::BTreeMap<String, String>,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialDepreciateOutcome {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: String,
    pub amount: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialPrepareOutcome {
    pub id: String,
    pub asset_id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialDecideOutcome {
    pub id: String,
    pub asset_id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: Option<String>,
    pub asset_version: i64,
    pub secondary_journal_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialChartOutcome {
    pub id: String,
    pub name: String,
    pub base_currency: String,
    pub accounting_basis: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialAccountOutcome {
    pub id: String,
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
pub struct FinancialPeriodOutcome {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialRateOutcome {
    pub id: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub confirmed_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocPurpose {
    pub key: &'static str,
    pub label: &'static str,
    pub desc: &'static str,
}

pub const ASSET_DOCS: &[DocPurpose] = &[
    DocPurpose { key: "nameplate_photo", label: "Asset / nameplate photo", desc: "Attach a clear asset, serial, or nameplate photo." },
    DocPurpose { key: "acquisition_document", label: "Acquisition document", desc: "Attach purchasing and capitalization support for this asset." },
    DocPurpose { key: "acceptance", label: "Acceptance", desc: "Attach the signed acceptance or commissioning record." },
    DocPurpose { key: "handover", label: "Handover", desc: "Attach the custodian handover or return record." },
    DocPurpose { key: "warranty", label: "Warranty", desc: "Attach current warranty coverage and supplier terms." },
    DocPurpose { key: "manual", label: "Manual", desc: "Attach the manufacturer or operating manual." },
    DocPurpose { key: "condition_photo", label: "Condition photo", desc: "Attach the current condition, handover, or damage photos." },
    DocPurpose { key: "disposal_document", label: "Disposal document", desc: "Attach the approved disposal or destruction record." },
    DocPurpose { key: "data_wipe", label: "Data-wipe evidence", desc: "Attach restricted proof that the asset data was securely erased." },
];

pub const WORK_DOCS: &[DocPurpose] = &[
    DocPurpose { key: "fault_photo", label: "Fault / before photo", desc: "Attach the observed fault, safety issue, or before-work condition." },
    DocPurpose { key: "vendor_quote", label: "Vendor quote", desc: "Attach an external repair estimate or parts quotation." },
    DocPurpose { key: "service_report", label: "Service report", desc: "Attach the technician report or completed service record." },
    DocPurpose { key: "checklist", label: "Checklist", desc: "Attach the inspection, safety, or preventive-maintenance checklist." },
    DocPurpose { key: "agreement", label: "Service agreement", desc: "Attach the applicable vendor or maintenance agreement." },
    DocPurpose { key: "sla", label: "Service-level agreement", desc: "Attach the controlled SLA or response commitment." },
    DocPurpose { key: "warranty", label: "Warranty", desc: "Attach the asset or repair warranty terms." },
    DocPurpose { key: "completion_photo", label: "After-work photo", desc: "Attach the repaired condition or completed-work photos." },
];

pub const DOC_MAX: i64 = 10 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocLink {
    pub id: String,
    pub source_id: Option<String>,
    pub filename: String,
    pub media: String,
    pub bytes: Option<i64>,
    pub source_state: Option<String>,
    pub link_state: String,
    pub caption: Option<String>,
    pub preview: bool,
    pub created_at: i64,
    pub expires_at: i64,
    pub bound_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocSet {
    pub id: String,
    pub target_type: String,
    pub target_id: String,
    pub component_ref: Option<String>,
    pub purpose: String,
    pub version: i64,
    pub required: i64,
    pub max_files: i64,
    pub state: String,
    pub links: Vec<DocLink>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocQuery {
    pub target_type: String,
    pub target_id: String,
    pub purpose: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocCreate {
    pub target_type: String,
    pub target_id: String,
    pub purpose: String,
    pub version: i64,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocReserve {
    pub set_id: String,
    pub filename: String,
    pub media: String,
    pub bytes: i64,
    pub caption: Option<String>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocUpload {
    pub set_id: String,
    pub intent_id: String,
    pub link_id: String,
    pub url: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocBind {
    pub set_id: String,
    pub version: i64,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocBindOutcome {
    pub set_id: String,
    pub version: i64,
    pub links: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocStatus {
    pub link_id: String,
    pub set_id: String,
    pub source_id: Option<String>,
    pub source_state: Option<String>,
    pub link_state: String,
    pub scan_error: Option<String>,
    pub preview: bool,
    pub bound_at: Option<i64>,
    pub withdrawn_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocWithdraw {
    pub link_id: String,
    pub reason: String,
    pub key: String,
}

pub trait BytesTransport: Send + Sync {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<TransportResponse, String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssetsError {
    Unauthorized,
    Forbidden,
    NotFound,
    Conflict(String),
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for AssetsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AssetsError::Unauthorized => write!(f, "unauthorized"),
            AssetsError::Forbidden => write!(f, "forbidden"),
            AssetsError::NotFound => write!(f, "not found"),
            AssetsError::Conflict(message) => write!(f, "conflict: {message}"),
            AssetsError::Unavailable(message) => write!(f, "unavailable: {message}"),
            AssetsError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for AssetsError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, AssetsError>> + Send + 'a>>;

pub trait AssetsPort: Send + Sync {
    fn scope_stamp(&self) -> String {
        String::new()
    }

    fn list_assets<'a>(&'a self) -> Fut<'a, AssetPage>;

    fn list_assets_filtered<'a>(&'a self, query: &'a AssetQuery) -> Fut<'a, AssetPage> {
        Box::pin(async move {
            query.suffix()?;
            let page = self.list_assets().await?;
            Ok(AssetPage {
                items: page
                    .items
                    .into_iter()
                    .filter(|asset| asset_matches_query(asset, query))
                    .collect(),
            })
        })
    }

    fn list_assets_page<'a>(&'a self, offset: usize) -> Fut<'a, AssetPage> {
        Box::pin(async move {
            let page = self.list_assets().await?;
            Ok(AssetPage {
                items: page_items(&page.items, offset),
            })
        })
    }

    fn get_asset<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Asset>>;
    fn list_work<'a>(&'a self) -> Fut<'a, WorkPage>;

    fn list_work_page<'a>(&'a self, offset: usize) -> Fut<'a, WorkPage> {
        Box::pin(async move {
            let page = self.list_work().await?;
            Ok(WorkPage {
                items: page_items(&page.items, offset),
            })
        })
    }
    fn get_work<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Work>>;

    fn get_asset_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<AssetDetailView>> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Asset detail read is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn support_issue_path<'a>(&'a self, _id: &'a str, _version: i64) -> Fut<'a, Option<String>> {
        Box::pin(async move { Ok(None) })
    }

    fn place_asset<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a PlaceRequest,
    ) -> Fut<'a, PlaceOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Custody assignment is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn request_retirement<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a RetireRequest,
    ) -> Fut<'a, RetireOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Retirement requests are unavailable in this view.".to_owned(),
            ))
        })
    }

    fn approve_retirement<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a RetireRequest,
    ) -> Fut<'a, RetireOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Retirement approval is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn record_condition<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a ConditionRequest,
    ) -> Fut<'a, ConditionOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Condition recording is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn link_finance<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a LinkFinanceRequest,
    ) -> Fut<'a, LinkFinanceOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Finance linking is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn get_workspace<'a>(&'a self) -> Fut<'a, AssetWorkspaceView> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Asset workspace read is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn create_asset<'a>(&'a self, _request: &'a CreateRequest) -> Fut<'a, CreateOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Asset registration is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn get_work_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<WorkDetailView>> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Work detail read is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn get_work_journals<'a>(&'a self, _id: &'a str) -> Fut<'a, WorkJournalView> {
        Box::pin(async move {
            Ok(WorkJournalView {
                can_read_finance: false,
                journals: Vec::new(),
            })
        })
    }

    fn get_work_workspace<'a>(&'a self) -> Fut<'a, WorkWorkspaceView> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Work workspace read is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn create_work<'a>(&'a self, _request: &'a CreateWorkRequest) -> Fut<'a, WorkOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Opening work is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn schedule_work<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a ScheduleRequest,
    ) -> Fut<'a, WorkOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Scheduling work is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn start_work<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a WorkChangeRequest,
    ) -> Fut<'a, WorkOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Starting work is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn block_work<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a WorkChangeRequest,
    ) -> Fut<'a, WorkOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Blocking work is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn resume_work<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a WorkChangeRequest,
    ) -> Fut<'a, WorkOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Resuming work is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn complete_work<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a CompleteRequest,
    ) -> Fut<'a, WorkOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Completing work is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn cancel_work<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a WorkChangeRequest,
    ) -> Fut<'a, WorkOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Cancelling work is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn issue_part<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a IssuePartRequest,
    ) -> Fut<'a, WorkOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Issuing spare parts is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn list_downtime<'a>(&'a self, _query: &'a DowntimeQuery) -> Fut<'a, DowntimePage> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Downtime evidence is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn list_plans<'a>(&'a self) -> Fut<'a, PlanPage> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Preventive plans are unavailable in this view.".to_owned(),
            ))
        })
    }

    fn list_plans_page<'a>(&'a self, offset: usize) -> Fut<'a, PlanPage> {
        Box::pin(async move {
            let page = self.list_plans().await?;
            Ok(PlanPage {
                items: page_items(&page.items, offset),
            })
        })
    }

    fn get_plan_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<PlanDetailView>> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Preventive plan detail is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn create_plan<'a>(&'a self, _request: &'a CreatePlanRequest) -> Fut<'a, PlanOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Creating preventive plans is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn revise_plan<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a RevisePlanRequest,
    ) -> Fut<'a, PlanOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Revising preventive plans is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn activate_plan<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a PlanChangeRequest,
    ) -> Fut<'a, PlanOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Activating preventive plans is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn generate_plan<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a PlanChangeRequest,
    ) -> Fut<'a, PlanOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Generating preventive work is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn pause_plan<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a PlanChangeRequest,
    ) -> Fut<'a, PlanOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Pausing preventive plans is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn cancel_plan<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a PlanChangeRequest,
    ) -> Fut<'a, PlanOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Cancelling preventive plans is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn list_financial<'a>(&'a self) -> Fut<'a, FinancialPage> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Financial assets are unavailable in this view.".to_owned(),
            ))
        })
    }

    fn get_financial_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<FinancialDetailView>> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Financial asset detail is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn create_financial<'a>(
        &'a self,
        _request: &'a FinancialCreateRequest,
    ) -> Fut<'a, FinancialAssetOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Preparing financial assets is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn edit_financial<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a FinancialEditRequest,
    ) -> Fut<'a, FinancialAssetOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Editing financial assets is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn cancel_financial<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a FinancialDecisionRequest,
    ) -> Fut<'a, FinancialCancelOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Cancelling financial assets is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn recognize_financial<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a FinancialRecognizeRequest,
    ) -> Fut<'a, FinancialRecognizeOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Recognising financial assets is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn depreciate_financial<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a FinancialDepreciateRequest,
    ) -> Fut<'a, FinancialDepreciateOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Posting depreciation is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn prepare_financial_disposal<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a FinancialDisposalRequest,
    ) -> Fut<'a, FinancialPrepareOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Preparing disposals is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn decide_financial_disposal<'a>(
        &'a self,
        _id: &'a str,
        _post: bool,
        _request: &'a FinancialDecideRequest,
    ) -> Fut<'a, FinancialDecideOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Deciding disposals is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn create_financial_chart<'a>(
        &'a self,
        _request: &'a FinancialChartRequest,
    ) -> Fut<'a, FinancialChartOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Creating charts is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn create_financial_account<'a>(
        &'a self,
        _request: &'a FinancialAccountRequest,
    ) -> Fut<'a, FinancialAccountOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Creating accounts is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn create_financial_period<'a>(
        &'a self,
        _request: &'a FinancialPeriodRequest,
    ) -> Fut<'a, FinancialPeriodOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Creating periods is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn confirm_financial_rate<'a>(
        &'a self,
        _request: &'a FinancialRateRequest,
    ) -> Fut<'a, FinancialRateOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Confirming rates is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn docs_upload_ok(&self) -> bool {
        false
    }

    fn doc_content_url(&self, _link_id: &str) -> Option<String> {
        None
    }

    fn list_docs<'a>(&'a self, _query: &'a DocQuery) -> Fut<'a, Option<Vec<DocSet>>> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Record documents are unavailable in this view.".to_owned(),
            ))
        })
    }

    fn create_doc_set<'a>(&'a self, _request: &'a DocCreate) -> Fut<'a, DocSet> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Creating a document set is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn reserve_doc<'a>(&'a self, _request: &'a DocReserve) -> Fut<'a, DocUpload> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Reserving an upload is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn upload_doc<'a>(
        &'a self,
        _request: &'a DocUpload,
        _media: &'a str,
        _bytes: &'a [u8],
    ) -> Fut<'a, String> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "File uploads are unavailable in this view.".to_owned(),
            ))
        })
    }

    fn bind_docs<'a>(&'a self, _request: &'a DocBind) -> Fut<'a, DocBindOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Binding documents is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn doc_status<'a>(&'a self, _link_id: &'a str) -> Fut<'a, DocStatus> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Document status is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn withdraw_doc<'a>(&'a self, _request: &'a DocWithdraw) -> Fut<'a, DocStatus> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Withdrawing a document is unavailable in this view.".to_owned(),
            ))
        })
    }
}

const CTX_HEADERS: [&str; 9] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
];

pub struct HttpAssetsPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    context_user: Option<String>,
    transport: T,
    upload_transport: Option<std::sync::Arc<dyn BytesTransport>>,
}

impl<T: Transport> HttpAssetsPort<T> {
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
            upload_transport: None,
        }
    }

    pub fn with_upload_transport(
        mut self,
        transport: std::sync::Arc<dyn BytesTransport>,
    ) -> Self {
        self.upload_transport = Some(transport);
        self
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn with_context_user(mut self, user_id: impl Into<String>) -> Self {
        let user_id = user_id.into();
        if !user_id.is_empty()
            && user_id.len() <= 256
            && user_id.chars().all(|ch| (' '..='~').contains(&ch))
        {
            self.context_user = Some(user_id);
        } else {
            self.context_user = None;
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
            !name.eq_ignore_ascii_case("x-erpx-context-user")
                && !CTX_HEADERS[6..]
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(name))
        });
        if let Some(user_id) = &self.context_user {
            out.push(("x-erpx-context-user".to_owned(), user_id.clone()));
        }
        if let Some(context) = &self.context {
            if let Some(module) = context.module() {
                out.push((CTX_HEADERS[6].to_owned(), module.to_owned()));
            }
            if let Some(destination) = context.destination() {
                out.push((CTX_HEADERS[7].to_owned(), destination.to_owned()));
            }
            if let Some(proof) = context.proof() {
                out.push((CTX_HEADERS[8].to_owned(), proof.to_owned()));
            }
        }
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

    fn send(&self, suffix: &str) -> Result<TransportResponse, FetchError> {
        if self.slug.is_empty() {
            return Err(FetchError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(FetchError::Transport)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, AssetsError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn post(
        &self,
        suffix: &str,
        idempotency_key: &str,
        body: &str,
    ) -> Result<TransportResponse, AssetsError> {
        if self.slug.is_empty() {
            return Err(AssetsError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("idempotency-key")
                && !name.eq_ignore_ascii_case("content-type")
        });
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), idempotency_key.to_owned()));
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(|message| AssetsError::Unavailable(message))?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(command_error(reply.status, &reply.body))
    }

    fn financial_post(
        &self,
        suffix: &str,
        idempotency_key: &str,
        body: &str,
    ) -> Result<TransportResponse, AssetsError> {
        if self.slug.is_empty() {
            return Err(AssetsError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("idempotency-key")
                && !name.eq_ignore_ascii_case("content-type")
        });
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), idempotency_key.to_owned()));
        if !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("origin"))
            && let Some(origin) = self.origin_header()
        {
            headers.push(("origin".to_owned(), origin));
        }
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(|message| AssetsError::Unavailable(message))?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(command_error(reply.status, &reply.body))
    }

    fn doc_post(
        &self,
        suffix: &str,
        idempotency_key: &str,
        body: &str,
    ) -> Result<TransportResponse, AssetsError> {
        self.financial_post(suffix, idempotency_key, body)
    }

    fn doc_upload_url(&self, set_id: &str, upload: &DocUpload) -> Result<String, AssetsError> {
        let expected = format!(
            "/api/v1/holdings/{}/attachment-sets/{}/uploads/{}/content",
            escape(&self.slug),
            escape(set_id),
            escape(&upload.intent_id)
        );
        if upload.url == expected {
            return Ok(format!("{}{expected}", self.base));
        }
        if upload
            .url
            .strip_prefix(self.base.as_str())
            .is_some_and(|path| path == expected)
        {
            return Ok(upload.url.clone());
        }
        Err(AssetsError::Unavailable(
            "malformed document upload row".into(),
        ))
    }

    fn doc_put(
        &self,
        url: &str,
        media: &str,
        body: &[u8],
    ) -> Result<TransportResponse, AssetsError> {
        let transport = self.upload_transport.as_ref().ok_or_else(|| {
            AssetsError::Unavailable(
                "Document uploads are not available in this workspace.".into(),
            )
        })?;
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
        headers.push(("content-type".to_owned(), media.to_owned()));
        let reply = transport
            .put_bytes(url, &headers, body)
            .map_err(|message| AssetsError::Unavailable(message))?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(command_error(reply.status, &reply.body))
    }

    fn origin_header(&self) -> Option<String> {
        self.headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("host"))
            .map(|(_, value)| value.trim())
            .filter(|value| {
                !value.is_empty()
                    && !value
                        .bytes()
                        .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@') || byte <= b' ')
            })
            .map(|value| format!("https://{value}"))
    }

    fn fin_company_ok(&self, data: &Value) -> bool {
        match req_text(data, "companyId", "financial command") {
            Ok(company) if !company.is_empty() => match &self.context {
                Some(context) => company == context.company(),
                None => true,
            },
            _ => false,
        }
    }

    fn fin_read_company_ok(&self, workspace: &Value, prerequisites: &Value) -> bool {
        self.fin_company_ok(workspace)
            && self.fin_company_ok(prerequisites)
            && req_text(workspace, "companyId", "financial workspace").ok()
                == req_text(prerequisites, "companyId", "financial workspace").ok()
    }

    #[allow(clippy::too_many_arguments)]
    fn fin_asset_fields(
        asset_number: &str,
        name: &str,
        account_id: &str,
        depreciation_account_id: &Option<String>,
        depreciation_expense_account_id: &Option<String>,
        currency: &str,
        cost: &str,
        residual: &str,
        useful_life_months: i64,
        in_service_date: &str,
    ) -> Result<String, AssetsError> {
        let asset_number = asset_number.trim();
        if !(1..=64).contains(&asset_number.chars().count()) {
            return Err(AssetsError::Invalid(
                "Enter an asset number between 1 and 64 characters.".into(),
            ));
        }
        let name = name.trim();
        if !(1..=200).contains(&name.chars().count()) {
            return Err(AssetsError::Invalid(
                "Enter a name between 1 and 200 characters.".into(),
            ));
        }
        if account_id.trim().is_empty() {
            return Err(AssetsError::Invalid("Choose an account.".into()));
        }
        let opt_id = |value: &Option<String>| -> Result<Option<String>, AssetsError> {
            match value {
                None => Ok(None),
                Some(id) if id.trim().is_empty() => {
                    Err(AssetsError::Invalid("Choose a valid account.".into()))
                }
                Some(id) => Ok(Some(id.trim().to_owned())),
            }
        };
        let depreciation = opt_id(depreciation_account_id)?;
        let depreciation_expense = opt_id(depreciation_expense_account_id)?;
        let currency = currency.trim();
        if currency.chars().count() != 3 {
            return Err(AssetsError::Invalid(
                "Enter a three-letter currency code.".into(),
            ));
        }
        let cost = cost.trim();
        let residual = residual.trim();
        if !valid_money(cost) || !valid_money(residual) {
            return Err(AssetsError::Invalid("Enter decimal money amounts.".into()));
        }
        let cost_minor = decimal_minor_exact(cost).ok_or_else(|| {
            AssetsError::Invalid(
                "Enter cost and residual with at most two decimal places.".into(),
            )
        })?;
        let residual_minor = decimal_minor_exact(residual).ok_or_else(|| {
            AssetsError::Invalid(
                "Enter cost and residual with at most two decimal places.".into(),
            )
        })?;
        if cost_minor < 0 || residual_minor < 0 {
            return Err(AssetsError::Invalid(
                "Enter cost and residual of zero or more.".into(),
            ));
        }
        if residual_minor > cost_minor {
            return Err(AssetsError::Invalid(
                "Enter a residual no greater than the cost.".into(),
            ));
        }
        if !(1..=1200).contains(&useful_life_months) {
            return Err(AssetsError::Invalid(
                "Enter a useful life between 1 and 1200 months.".into(),
            ));
        }
        let in_service_date = in_service_date.trim();
        if !valid_date(in_service_date) {
            return Err(AssetsError::Invalid(
                "Enter a valid in-service date.".into(),
            ));
        }
        let mut body = format!(
            "\"assetNumber\":{},\"name\":{},\"accountId\":{}",
            quoted(asset_number),
            quoted(name),
            quoted(account_id.trim()),
        );
        if let Some(id) = depreciation {
            body.push_str(&format!(",\"depreciationAccountId\":{}", quoted(&id)));
        }
        if let Some(id) = depreciation_expense {
            body.push_str(&format!(
                ",\"depreciationExpenseAccountId\":{}",
                quoted(&id)
            ));
        }
        body.push_str(&format!(
            ",\"currency\":{},\"cost\":{},\"residual\":{},\"usefulLifeMonths\":{},\"inServiceDate\":{}",
            quoted(&currency.to_uppercase()),
            quoted(cost),
            quoted(residual),
            useful_life_months,
            quoted(in_service_date),
        ));
        Ok(body)
    }

    fn fin_asset_outcome(
        data: &Value,
        want_id: &str,
        want_version: i64,
        want_cost: &str,
    ) -> Result<FinancialAssetOutcome, AssetsError> {
        let outcome = FinancialAssetOutcome {
            id: req_text(data, "id", "financial asset command")?,
            status: req_text(data, "status", "financial asset command")?,
            version: req_minor(data, "version", "financial asset command")?,
            cost: req_text(data, "cost", "financial asset command")?,
        };
        let cost_ok = decimal_minor_exact(want_cost.trim())
            .zip(decimal_minor_exact(&outcome.cost))
            .is_some_and(|(want, got)| want == got);
        if outcome.id != want_id
            || outcome.status != "draft"
            || outcome.version != want_version
            || !cost_ok
        {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        Ok(outcome)
    }

    fn fin_reason_ok(reason: &str) -> Result<String, AssetsError> {
        let reason = reason.trim();
        if !(3..=2000).contains(&reason.chars().count()) {
            return Err(AssetsError::Invalid(
                "Enter a reason between 3 and 2000 characters.".into(),
            ));
        }
        Ok(reason.to_owned())
    }

    fn fin_key_ok(key: &str) -> Result<(), AssetsError> {
        if !valid_command_key(key) {
            return Err(AssetsError::Invalid(
                "Use a valid command key for this action.".into(),
            ));
        }
        Ok(())
    }

    fn fin_version_ok(expected_version: i64) -> Result<(), AssetsError> {
        if expected_version < 1 {
            return Err(AssetsError::Invalid(
                "Refresh to load the current asset version.".into(),
            ));
        }
        Ok(())
    }

    fn create_financial_post(
        &self,
        request: &FinancialCreateRequest,
    ) -> Result<FinancialAssetOutcome, AssetsError> {
        Self::fin_key_ok(&request.idempotency_key)?;
        let fields = Self::fin_asset_fields(
            &request.asset_number,
            &request.name,
            &request.account_id,
            &request.depreciation_account_id,
            &request.depreciation_expense_account_id,
            &request.currency,
            &request.cost,
            &request.residual,
            request.useful_life_months,
            &request.in_service_date,
        )?;
        let body = format!("{{{fields}}}");
        let reply =
            self.financial_post("/assets/financial-assets", &request.idempotency_key, &body)?;
        let data = data_of(&reply.body)?;
        if !self.fin_company_ok(&data) {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        let want_id = format!("asset-{}", request.idempotency_key);
        Self::fin_asset_outcome(&data, &want_id, 1, &request.cost)
    }

    fn edit_financial_post(
        &self,
        id: &str,
        request: &FinancialEditRequest,
    ) -> Result<FinancialAssetOutcome, AssetsError> {
        if id.is_empty() {
            return Err(AssetsError::Invalid(
                "financial asset id is required".into(),
            ));
        }
        Self::fin_version_ok(request.expected_version)?;
        let reason = Self::fin_reason_ok(&request.reason)?;
        Self::fin_key_ok(&request.idempotency_key)?;
        let fields = Self::fin_asset_fields(
            &request.asset_number,
            &request.name,
            &request.account_id,
            &request.depreciation_account_id,
            &request.depreciation_expense_account_id,
            &request.currency,
            &request.cost,
            &request.residual,
            request.useful_life_months,
            &request.in_service_date,
        )?;
        let body = format!(
            "{{{fields},\"expectedVersion\":{},\"reason\":{}}}",
            request.expected_version,
            quoted(&reason),
        );
        let suffix = format!("/assets/financial-assets/{}/edit", escape(id));
        let reply = self.financial_post(&suffix, &request.idempotency_key, &body)?;
        let data = data_of(&reply.body)?;
        if !self.fin_company_ok(&data) {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        let next = request.expected_version.checked_add(1).ok_or_else(|| {
            AssetsError::Unavailable("financial asset command receipt mismatch".into())
        })?;
        Self::fin_asset_outcome(&data, id, next, &request.cost)
    }

    fn cancel_financial_post(
        &self,
        id: &str,
        request: &FinancialDecisionRequest,
    ) -> Result<FinancialCancelOutcome, AssetsError> {
        if id.is_empty() {
            return Err(AssetsError::Invalid(
                "financial asset id is required".into(),
            ));
        }
        Self::fin_version_ok(request.expected_version)?;
        let reason = Self::fin_reason_ok(&request.reason)?;
        Self::fin_key_ok(&request.idempotency_key)?;
        let body = format!(
            "{{\"expectedVersion\":{},\"reason\":{}}}",
            request.expected_version,
            quoted(&reason),
        );
        let suffix = format!("/assets/financial-assets/{}/cancel", escape(id));
        let reply = self.financial_post(&suffix, &request.idempotency_key, &body)?;
        let data = data_of(&reply.body)?;
        if !self.fin_company_ok(&data) {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        let outcome = FinancialCancelOutcome {
            id: req_text(&data, "id", "financial asset command")?,
            status: req_text(&data, "status", "financial asset command")?,
            version: req_minor(&data, "version", "financial asset command")?,
            cancelled: data
                .get("cancelled")
                .and_then(Value::as_bool)
                .ok_or_else(|| malformed("financial asset command"))?,
        };
        let next = request.expected_version.checked_add(1).ok_or_else(|| {
            AssetsError::Unavailable("financial asset command receipt mismatch".into())
        })?;
        if outcome.id != id
            || outcome.status != "retired"
            || outcome.version != next
            || !outcome.cancelled
        {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        Ok(outcome)
    }

    fn recognize_financial_post(
        &self,
        id: &str,
        request: &FinancialRecognizeRequest,
    ) -> Result<FinancialRecognizeOutcome, AssetsError> {
        if id.is_empty() {
            return Err(AssetsError::Invalid(
                "financial asset id is required".into(),
            ));
        }
        Self::fin_version_ok(request.expected_version)?;
        if request.period_id.trim().is_empty() {
            return Err(AssetsError::Invalid("Choose an open period.".into()));
        }
        let entry_date = request.entry_date.trim();
        if !valid_date(entry_date) {
            return Err(AssetsError::Invalid("Enter a valid entry date.".into()));
        }
        if request.offset_account_id.trim().is_empty() {
            return Err(AssetsError::Invalid("Choose an offset account.".into()));
        }
        let evidence = Self::fin_reason_ok(&request.evidence_ref)?;
        for (key, value) in &request.dimensions {
            if key.chars().count() > 80 || value.chars().count() > 160 {
                return Err(AssetsError::Invalid(
                    "Dimension values are too long.".into(),
                ));
            }
        }
        Self::fin_key_ok(&request.idempotency_key)?;
        let mut body = serde_json::json!({
            "expectedVersion": request.expected_version,
            "periodId": request.period_id.trim(),
            "entryDate": entry_date,
            "offsetAccountId": request.offset_account_id.trim(),
            "evidenceRef": evidence,
        });
        if !request.dimensions.is_empty() {
            body["dimensions"] = serde_json::to_value(&request.dimensions)
                .map_err(|_| AssetsError::Invalid("Dimension values are invalid.".into()))?;
        }
        let body = body.to_string();
        let suffix = format!("/assets/financial-assets/{}/recognize", escape(id));
        let reply = self.financial_post(&suffix, &request.idempotency_key, &body)?;
        let data = data_of(&reply.body)?;
        if !self.fin_company_ok(&data) {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        let outcome = FinancialRecognizeOutcome {
            id: req_text(&data, "id", "financial asset command")?,
            status: req_text(&data, "status", "financial asset command")?,
            version: req_minor(&data, "version", "financial asset command")?,
            journal_id: req_text(&data, "journalId", "financial asset command")?,
        };
        let next = request.expected_version.checked_add(1).ok_or_else(|| {
            AssetsError::Unavailable("financial asset command receipt mismatch".into())
        })?;
        if outcome.id != id
            || outcome.status != "in_service"
            || outcome.version != next
            || outcome.journal_id.is_empty()
        {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        Ok(outcome)
    }

    fn depreciate_financial_post(
        &self,
        id: &str,
        request: &FinancialDepreciateRequest,
    ) -> Result<FinancialDepreciateOutcome, AssetsError> {
        if id.is_empty() {
            return Err(AssetsError::Invalid(
                "financial asset id is required".into(),
            ));
        }
        Self::fin_version_ok(request.expected_version)?;
        if request.period_id.trim().is_empty() {
            return Err(AssetsError::Invalid("Choose an open period.".into()));
        }
        let entry_date = request.entry_date.trim();
        if !valid_date(entry_date) {
            return Err(AssetsError::Invalid("Enter a valid entry date.".into()));
        }
        for (key, value) in &request.dimensions {
            if key.chars().count() > 80 || value.chars().count() > 160 {
                return Err(AssetsError::Invalid(
                    "Dimension values are too long.".into(),
                ));
            }
        }
        Self::fin_key_ok(&request.idempotency_key)?;
        let mut body = serde_json::json!({
            "expectedVersion": request.expected_version,
            "periodId": request.period_id.trim(),
            "entryDate": entry_date,
        });
        if !request.dimensions.is_empty() {
            body["dimensions"] = serde_json::to_value(&request.dimensions)
                .map_err(|_| AssetsError::Invalid("Dimension values are invalid.".into()))?;
        }
        let body = body.to_string();
        let suffix = format!("/finance/assets/{}/depreciate", escape(id));
        let reply = self.financial_post(&suffix, &request.idempotency_key, &body)?;
        let data = data_of(&reply.body)?;
        if !self.fin_company_ok(&data) {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        let outcome = FinancialDepreciateOutcome {
            id: req_text(&data, "id", "financial asset command")?,
            status: req_text(&data, "status", "financial asset command")?,
            version: req_minor(&data, "version", "financial asset command")?,
            journal_id: req_text(&data, "journalId", "financial asset command")?,
            amount: req_text(&data, "amount", "financial asset command")?,
        };
        let next = request.expected_version.checked_add(1).ok_or_else(|| {
            AssetsError::Unavailable("financial asset command receipt mismatch".into())
        })?;
        if outcome.id != id
            || outcome.status != "posted"
            || outcome.version != next
            || outcome.journal_id.is_empty()
            || decimal_minor_exact(&outcome.amount).is_none_or(|minor| minor <= 0)
        {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        Ok(outcome)
    }

    fn prepare_financial_disposal_post(
        &self,
        id: &str,
        request: &FinancialDisposalRequest,
    ) -> Result<FinancialPrepareOutcome, AssetsError> {
        if id.is_empty() {
            return Err(AssetsError::Invalid(
                "financial asset id is required".into(),
            ));
        }
        Self::fin_version_ok(request.expected_version)?;
        if request.period_id.trim().is_empty() {
            return Err(AssetsError::Invalid("Choose an open period.".into()));
        }
        let entry_date = request.entry_date.trim();
        if !valid_date(entry_date) {
            return Err(AssetsError::Invalid("Enter a valid entry date.".into()));
        }
        let proceeds = request.proceeds.trim();
        if !valid_money(proceeds) {
            return Err(AssetsError::Invalid("Enter decimal money amounts.".into()));
        }
        let proceeds_minor = decimal_minor_exact(proceeds).ok_or_else(|| {
            AssetsError::Invalid("Enter proceeds with at most two decimal places.".into())
        })?;
        if proceeds_minor < 0 {
            return Err(AssetsError::Invalid(
                "Enter disposal proceeds of zero or more.".into(),
            ));
        }
        let proceeds_account = match &request.proceeds_account_id {
            None => None,
            Some(value) if value.trim().is_empty() => {
                return Err(AssetsError::Invalid("Choose a valid account.".into()));
            }
            Some(value) => Some(value.trim().to_owned()),
        };
        if proceeds_minor > 0 && proceeds_account.is_none() {
            return Err(AssetsError::Invalid(
                "Choose a proceeds account for positive proceeds.".into(),
            ));
        }
        if request.gain_account_id.trim().is_empty() {
            return Err(AssetsError::Invalid("Choose a gain account.".into()));
        }
        if request.loss_account_id.trim().is_empty() {
            return Err(AssetsError::Invalid("Choose a loss account.".into()));
        }
        let evidence = Self::fin_reason_ok(&request.evidence_ref)?;
        Self::fin_key_ok(&request.idempotency_key)?;
        let mut body = serde_json::json!({
            "expectedVersion": request.expected_version,
            "periodId": request.period_id.trim(),
            "entryDate": entry_date,
            "proceeds": proceeds,
            "gainAccountId": request.gain_account_id.trim(),
            "lossAccountId": request.loss_account_id.trim(),
            "evidenceRef": evidence,
        });
        if let Some(account) = proceeds_account {
            body["proceedsAccountId"] = serde_json::Value::String(account);
        }
        let body = body.to_string();
        let suffix = format!("/assets/financial-assets/{}/disposals", escape(id));
        let reply = self.financial_post(&suffix, &request.idempotency_key, &body)?;
        let data = data_of(&reply.body)?;
        if !self.fin_company_ok(&data) {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        let outcome = FinancialPrepareOutcome {
            id: req_text(&data, "id", "financial asset command")?,
            asset_id: req_text(&data, "assetId", "financial asset command")?,
            status: req_text(&data, "status", "financial asset command")?,
            version: req_minor(&data, "version", "financial asset command")?,
        };
        let want_id = format!("asset-disposal-{}", request.idempotency_key);
        if outcome.id != want_id
            || outcome.asset_id != id
            || outcome.status != "draft"
            || outcome.version != 1
        {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        Ok(outcome)
    }

    fn decide_financial_disposal_post(
        &self,
        id: &str,
        post: bool,
        request: &FinancialDecideRequest,
    ) -> Result<FinancialDecideOutcome, AssetsError> {
        if id.is_empty() {
            return Err(AssetsError::Invalid("disposal id is required".into()));
        }
        if request.asset_id.trim().is_empty() || request.asset_version < 1 {
            return Err(AssetsError::Invalid(
                "Refresh to load the current disposal.".into(),
            ));
        }
        Self::fin_version_ok(request.expected_version)?;
        let reason = Self::fin_reason_ok(&request.reason)?;
        Self::fin_key_ok(&request.idempotency_key)?;
        let body = format!(
            "{{\"expectedVersion\":{},\"reason\":{}}}",
            request.expected_version,
            quoted(&reason),
        );
        let verb = if post { "post" } else { "cancel" };
        let suffix = format!("/assets/financial-assets/disposals/{}/{verb}", escape(id));
        let reply = self.financial_post(&suffix, &request.idempotency_key, &body)?;
        let data = data_of(&reply.body)?;
        if !self.fin_company_ok(&data) {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        let journal_id = match (post, data.get("journalId")) {
            (true, Some(Value::String(value))) => {
                if value.is_empty() {
                    return Err(malformed("financial asset command"));
                }
                Some(value.clone())
            }
            (false, Some(Value::Null)) => None,
            _ => return Err(malformed("financial asset command")),
        };
        let secondary_raw = data
            .get("secondaryJournalIds")
            .and_then(Value::as_array)
            .ok_or_else(|| malformed("financial asset command"))?;
        let mut secondary = Vec::with_capacity(secondary_raw.len());
        for item in secondary_raw {
            match item.as_str() {
                Some(value) if !value.is_empty() => secondary.push(value.to_owned()),
                _ => return Err(malformed("financial asset command")),
            }
        }
        let outcome = FinancialDecideOutcome {
            id: req_text(&data, "id", "financial asset command")?,
            asset_id: req_text(&data, "assetId", "financial asset command")?,
            status: req_text(&data, "status", "financial asset command")?,
            version: req_minor(&data, "version", "financial asset command")?,
            journal_id,
            asset_version: req_minor(&data, "assetVersion", "financial asset command")?,
            secondary_journal_ids: secondary,
        };
        let next = request.expected_version.checked_add(1).ok_or_else(|| {
            AssetsError::Unavailable("financial asset command receipt mismatch".into())
        })?;
        let want_asset_version = request
            .asset_version
            .checked_add(i64::from(post))
            .ok_or_else(|| {
                AssetsError::Unavailable("financial asset command receipt mismatch".into())
            })?;
        let want_status = if post { "posted" } else { "cancelled" };
        if outcome.id != id
            || outcome.asset_id != request.asset_id.trim()
            || outcome.status != want_status
            || outcome.version != next
            || outcome.asset_version != want_asset_version
        {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        Ok(outcome)
    }

    fn fin_setup_context_ok(context_key: &str) -> Result<(), AssetsError> {
        if !valid_context_key(context_key.trim()) {
            return Err(AssetsError::Invalid(
                "Review current posting references, then try again.".into(),
            ));
        }
        Ok(())
    }

    fn create_financial_chart_post(
        &self,
        request: &FinancialChartRequest,
    ) -> Result<FinancialChartOutcome, AssetsError> {
        Self::fin_setup_context_ok(&request.context_key)?;
        Self::fin_key_ok(&request.idempotency_key)?;
        let name = request.name.trim();
        if !(1..=160).contains(&name.chars().count()) {
            return Err(AssetsError::Invalid(
                "Enter a chart name between 1 and 160 characters.".into(),
            ));
        }
        let base = request.base_currency.trim();
        if base.chars().count() != 3 {
            return Err(AssetsError::Invalid(
                "Enter a three-letter currency code.".into(),
            ));
        }
        let basis = request.accounting_basis.trim();
        if basis.chars().count() > 40 {
            return Err(AssetsError::Invalid(
                "Enter an accounting basis of at most 40 characters.".into(),
            ));
        }
        let body = serde_json::json!({
            "expectedVersion": 0,
            "contextKey": request.context_key.trim(),
            "input": {
                "name": name,
                "baseCurrency": base.to_uppercase(),
                "accountingBasis": basis,
            },
        })
        .to_string();
        let reply = self.financial_post(
            "/assets/financial-assets/charts",
            &request.idempotency_key,
            &body,
        )?;
        let data = data_of(&reply.body)?;
        if !self.fin_company_ok(&data) {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        let outcome = FinancialChartOutcome {
            id: req_text(&data, "id", "financial command")?,
            name: req_text(&data, "name", "financial command")?,
            base_currency: req_text(&data, "baseCurrency", "financial command")?,
            accounting_basis: req_text(&data, "accountingBasis", "financial command")?,
            version: req_minor(&data, "version", "financial command")?,
        };
        let want_id = format!("chart-{}", request.idempotency_key);
        if outcome.id != want_id
            || outcome.version != 1
            || outcome.name != name
            || outcome.base_currency != base.to_uppercase()
            || outcome.accounting_basis != basis
        {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        Ok(outcome)
    }

    fn create_financial_account_post(
        &self,
        request: &FinancialAccountRequest,
    ) -> Result<FinancialAccountOutcome, AssetsError> {
        Self::fin_setup_context_ok(&request.context_key)?;
        Self::fin_key_ok(&request.idempotency_key)?;
        if request.chart_id.trim().is_empty() {
            return Err(AssetsError::Invalid("Choose a chart.".into()));
        }
        let code = request.code.trim();
        if !(1..=40).contains(&code.chars().count()) {
            return Err(AssetsError::Invalid(
                "Enter an account code between 1 and 40 characters.".into(),
            ));
        }
        let name = request.name.trim();
        if !(1..=160).contains(&name.chars().count()) {
            return Err(AssetsError::Invalid(
                "Enter an account name between 1 and 160 characters.".into(),
            ));
        }
        if !matches!(
            request.category.as_str(),
            "asset"
                | "liability"
                | "equity"
                | "revenue"
                | "expense"
                | "other_income"
                | "other_expense"
        ) {
            return Err(AssetsError::Invalid("Choose an account category.".into()));
        }
        let currency = match &request.currency {
            None => None,
            Some(value) if value.trim().is_empty() => None,
            Some(value) if value.trim().chars().count() == 3 => Some(value.trim().to_uppercase()),
            Some(_) => {
                return Err(AssetsError::Invalid(
                    "Enter a three-letter currency code.".into(),
                ));
            }
        };
        let control = request.control_kind.trim();
        let control = if control.is_empty() { "none" } else { control };
        if !matches!(control, "none" | "receivable" | "payable" | "bank") {
            return Err(AssetsError::Invalid("Choose a control role.".into()));
        }
        let mut input = serde_json::json!({
            "chartId": request.chart_id.trim(),
            "code": code,
            "name": name,
            "category": request.category,
            "controlKind": control,
            "isControl": request.is_control,
        });
        if let Some(value) = &currency {
            input["currency"] = serde_json::Value::String(value.clone());
        }
        let body = serde_json::json!({
            "expectedVersion": 0,
            "contextKey": request.context_key.trim(),
            "input": input,
        })
        .to_string();
        let reply = self.financial_post(
            "/assets/financial-assets/accounts",
            &request.idempotency_key,
            &body,
        )?;
        let data = data_of(&reply.body)?;
        if !self.fin_company_ok(&data) {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        let outcome = FinancialAccountOutcome {
            id: req_text(&data, "id", "financial command")?,
            chart_id: req_text(&data, "chartId", "financial command")?,
            code: req_text(&data, "code", "financial command")?,
            name: req_text(&data, "name", "financial command")?,
            category: req_text(&data, "category", "financial command")?,
            currency: req_text(&data, "currency", "financial command")?,
            is_control: data
                .get("isControl")
                .and_then(Value::as_bool)
                .ok_or_else(|| malformed("financial command"))?,
            control_kind: req_text(&data, "controlKind", "financial command")?,
            version: req_minor(&data, "version", "financial command")?,
        };
        let want_id = format!("acct-{}", request.idempotency_key);
        let want_control = request.is_control || control != "none";
        let currency_ok = match &currency {
            Some(value) => outcome.currency == *value,
            None => !outcome.currency.is_empty(),
        };
        if outcome.id != want_id
            || outcome.version != 1
            || outcome.chart_id != request.chart_id.trim()
            || outcome.code != code
            || outcome.name != name
            || outcome.category != request.category
            || !currency_ok
            || outcome.control_kind != control
            || outcome.is_control != want_control
        {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        Ok(outcome)
    }

    fn create_financial_period_post(
        &self,
        request: &FinancialPeriodRequest,
    ) -> Result<FinancialPeriodOutcome, AssetsError> {
        Self::fin_setup_context_ok(&request.context_key)?;
        Self::fin_key_ok(&request.idempotency_key)?;
        let name = request.name.trim();
        if !(1..=100).contains(&name.chars().count()) {
            return Err(AssetsError::Invalid(
                "Enter a period name between 1 and 100 characters.".into(),
            ));
        }
        let start = request.start_date.trim();
        let end = request.end_date.trim();
        if !valid_date(start) || !valid_date(end) {
            return Err(AssetsError::Invalid("Enter valid period dates.".into()));
        }
        if end < start {
            return Err(AssetsError::Invalid(
                "Period end must be on or after its start.".into(),
            ));
        }
        let body = serde_json::json!({
            "expectedVersion": 0,
            "contextKey": request.context_key.trim(),
            "input": {"name": name, "startDate": start, "endDate": end},
        })
        .to_string();
        let reply = self.financial_post(
            "/assets/financial-assets/periods",
            &request.idempotency_key,
            &body,
        )?;
        let data = data_of(&reply.body)?;
        if !self.fin_company_ok(&data) {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        let outcome = FinancialPeriodOutcome {
            id: req_text(&data, "id", "financial command")?,
            name: req_text(&data, "name", "financial command")?,
            start_date: req_text(&data, "startDate", "financial command")?,
            end_date: req_text(&data, "endDate", "financial command")?,
            state: req_text(&data, "state", "financial command")?,
            version: req_minor(&data, "version", "financial command")?,
        };
        let want_id = format!("period-{}", request.idempotency_key);
        if outcome.id != want_id
            || outcome.version != 0
            || outcome.state != "open"
            || outcome.name != name
            || outcome.start_date != start
            || outcome.end_date != end
        {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        Ok(outcome)
    }

    fn confirm_financial_rate_post(
        &self,
        request: &FinancialRateRequest,
    ) -> Result<FinancialRateOutcome, AssetsError> {
        Self::fin_setup_context_ok(&request.context_key)?;
        Self::fin_key_ok(&request.idempotency_key)?;
        let currency = request.currency.trim().to_uppercase();
        if currency.chars().count() != 3
            || !currency.bytes().all(|byte| byte.is_ascii_uppercase())
            || currency == "USD"
        {
            return Err(AssetsError::Invalid(
                "Enter a non-USD three-letter currency code.".into(),
            ));
        }
        let effective = request.effective_date.trim();
        if !valid_date(effective) {
            return Err(AssetsError::Invalid("Enter a valid effective date.".into()));
        }
        let quote = request.currency_per_usd.trim();
        if !valid_rate_quote(quote) {
            return Err(AssetsError::Invalid(
                "Enter a positive decimal rate.".into(),
            ));
        }
        let note = request.note.trim();
        if note.chars().count() > 500 {
            return Err(AssetsError::Invalid(
                "Enter a note of at most 500 characters.".into(),
            ));
        }
        let body = serde_json::json!({
            "expectedVersion": 0,
            "contextKey": request.context_key.trim(),
            "input": {
                "currency": currency,
                "effectiveDate": effective,
                "currencyPerUsd": quote,
                "note": note,
            },
        })
        .to_string();
        let reply = self.financial_post(
            "/assets/financial-assets/rates",
            &request.idempotency_key,
            &body,
        )?;
        let data = data_of(&reply.body)?;
        if !self.fin_company_ok(&data) {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        let outcome = FinancialRateOutcome {
            id: req_text(&data, "id", "financial command")?,
            currency: req_text(&data, "currency", "financial command")?,
            effective_date: req_text(&data, "effectiveDate", "financial command")?,
            currency_per_usd: req_text(&data, "currencyPerUsd", "financial command")?,
            confirmed_at: req_minor(&data, "confirmedAt", "financial command")?,
        };
        if outcome.id.is_empty()
            || outcome.currency != currency
            || outcome.effective_date != effective
            || outcome.currency_per_usd != quote
        {
            return Err(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            ));
        }
        Ok(outcome)
    }

    fn retire_post(
        &self,
        id: &str,
        action: &str,
        request: &RetireRequest,
    ) -> Result<RetireOutcome, AssetsError> {
        if id.is_empty() {
            return Err(AssetsError::Invalid("asset id is required".into()));
        }
        if request.expected_version < 1 {
            return Err(AssetsError::Invalid(
                "Refresh to load the current asset version.".into(),
            ));
        }
        if request.reason.trim().chars().count() < 3 || request.reason.trim().chars().count() > 2000
        {
            return Err(AssetsError::Invalid(
                "Enter a reason between 3 and 2000 characters.".into(),
            ));
        }
        if !valid_command_key(&request.idempotency_key) {
            return Err(AssetsError::Invalid(
                "Use a valid command key for this action.".into(),
            ));
        }
        let body = format!(
            "{{\"id\":{},\"action\":{},\"expectedVersion\":{},\"reason\":{}}}",
            quoted(id),
            quoted(action),
            request.expected_version,
            quoted(request.reason.trim()),
        );
        let reply = self.post("/assets", &request.idempotency_key, &body)?;
        let data = data_of(&reply.body)?;
        let outcome = RetireOutcome {
            id: req_text(&data, "id", "asset command")?,
            version: req_minor(&data, "version", "asset command")?,
            status: req_text(&data, "status", "asset command")?,
        };
        let expected_status = if action == "retire-approve" {
            "retired"
        } else {
            "retirement_pending"
        };
        if outcome.id != id
            || request.expected_version.checked_add(1) != Some(outcome.version)
            || outcome.status != expected_status
        {
            return Err(AssetsError::Unavailable(
                "asset command receipt mismatch".into(),
            ));
        }
        Ok(outcome)
    }

    fn condition_post(
        &self,
        id: &str,
        request: &ConditionRequest,
    ) -> Result<ConditionOutcome, AssetsError> {
        if id.is_empty() {
            return Err(AssetsError::Invalid("asset id is required".into()));
        }
        if request.expected_version < 1 {
            return Err(AssetsError::Invalid(
                "Refresh to load the current asset version.".into(),
            ));
        }
        if !matches!(request.condition.as_str(), "good" | "degraded" | "unsafe") {
            return Err(AssetsError::Invalid("Choose a condition.".into()));
        }
        if request.reason.trim().chars().count() < 3 || request.reason.trim().chars().count() > 2000
        {
            return Err(AssetsError::Invalid(
                "Enter a reason between 3 and 2000 characters.".into(),
            ));
        }
        if !valid_command_key(&request.idempotency_key) {
            return Err(AssetsError::Invalid(
                "Use a valid command key for this action.".into(),
            ));
        }
        let body = format!(
            "{{\"id\":{},\"action\":\"condition\",\"expectedVersion\":{},\"condition\":{},\"reason\":{}}}",
            quoted(id),
            request.expected_version,
            quoted(&request.condition),
            quoted(request.reason.trim()),
        );
        let reply = self.post("/assets", &request.idempotency_key, &body)?;
        let data = data_of(&reply.body)?;
        let outcome = ConditionOutcome {
            id: req_text(&data, "id", "asset command")?,
            version: req_minor(&data, "version", "asset command")?,
            status: req_text(&data, "status", "asset command")?,
        };
        if outcome.id != id
            || request.expected_version.checked_add(1) != Some(outcome.version)
            || !matches!(
                outcome.status.as_str(),
                "registered" | "in_service" | "maintenance" | "retirement_pending"
            )
        {
            return Err(AssetsError::Unavailable(
                "asset command receipt mismatch".into(),
            ));
        }
        Ok(outcome)
    }

    fn link_post(
        &self,
        id: &str,
        request: &LinkFinanceRequest,
    ) -> Result<LinkFinanceOutcome, AssetsError> {
        if id.is_empty() {
            return Err(AssetsError::Invalid("asset id is required".into()));
        }
        if request.expected_version < 1 {
            return Err(AssetsError::Invalid(
                "Refresh to load the current asset version.".into(),
            ));
        }
        if request.finance_asset_id.trim().is_empty() || request.finance_asset_version < 1 {
            return Err(AssetsError::Invalid("Choose a Finance asset.".into()));
        }
        if request.reason.trim().chars().count() < 3 || request.reason.trim().chars().count() > 2000
        {
            return Err(AssetsError::Invalid(
                "Enter a reason between 3 and 2000 characters.".into(),
            ));
        }
        if !valid_command_key(&request.idempotency_key) {
            return Err(AssetsError::Invalid(
                "Use a valid command key for this action.".into(),
            ));
        }
        let body = format!(
            "{{\"id\":{},\"action\":\"link-finance\",\"expectedVersion\":{},\"financeAssetId\":{},\"financeAssetVersion\":{},\"reason\":{}}}",
            quoted(id),
            request.expected_version,
            quoted(request.finance_asset_id.trim()),
            request.finance_asset_version,
            quoted(request.reason.trim()),
        );
        let reply = self.post("/assets", &request.idempotency_key, &body)?;
        let data = data_of(&reply.body)?;
        let outcome = LinkFinanceOutcome {
            id: req_text(&data, "id", "asset command")?,
            version: req_minor(&data, "version", "asset command")?,
            status: req_text(&data, "status", "asset command")?,
        };
        if outcome.id != id
            || request.expected_version.checked_add(1) != Some(outcome.version)
            || !matches!(
                outcome.status.as_str(),
                "registered" | "in_service" | "maintenance" | "retirement_pending"
            )
        {
            return Err(AssetsError::Unavailable(
                "asset command receipt mismatch".into(),
            ));
        }
        Ok(outcome)
    }

    fn work_post(
        &self,
        id: &str,
        action: &str,
        expected_status: &str,
        expected_version: i64,
        reason: &str,
        idempotency_key: &str,
        extra: &str,
    ) -> Result<WorkOutcome, AssetsError> {
        if id.is_empty() {
            return Err(AssetsError::Invalid("work id is required".into()));
        }
        if expected_version < 1 {
            return Err(AssetsError::Invalid(
                "Refresh to load the current work version.".into(),
            ));
        }
        if reason.trim().chars().count() < 3 || reason.trim().chars().count() > 2000 {
            return Err(AssetsError::Invalid(
                "Enter a reason between 3 and 2000 characters.".into(),
            ));
        }
        if !valid_command_key(idempotency_key) {
            return Err(AssetsError::Invalid(
                "Use a valid command key for this action.".into(),
            ));
        }
        let body = format!(
            "{{\"id\":{},\"action\":{},\"expectedVersion\":{},\"reason\":{}{}}}",
            quoted(id),
            quoted(action),
            expected_version,
            quoted(reason.trim()),
            extra,
        );
        let reply = self.post("/maintenance", idempotency_key, &body)?;
        let data = data_of(&reply.body)?;
        let outcome = WorkOutcome {
            id: req_text(&data, "id", "work command")?,
            version: req_minor(&data, "version", "work command")?,
            status: req_text(&data, "status", "work command")?,
        };
        let blocked_reason = field_text(&data, "blocked_reason", "work command")?;
        let revocation_ok = action != "resume" || blocked_reason.trim().is_empty();
        if outcome.id != id
            || expected_version.checked_add(1) != Some(outcome.version)
            || outcome.status != expected_status
            || !revocation_ok
        {
            return Err(AssetsError::Unavailable(
                "work command receipt mismatch".into(),
            ));
        }
        Ok(outcome)
    }

    fn plan_save_fields(
        asset_id: &str,
        asset_version: i64,
        title: &str,
        priority: &str,
        owner_id: &str,
        interval_days: i64,
        first_due_at: i64,
        time_zone: &str,
        lead_days: i64,
        reason: &str,
        idempotency_key: &str,
    ) -> Result<String, AssetsError> {
        if asset_id.trim().is_empty() || asset_version < 1 {
            return Err(AssetsError::Invalid("Choose an asset.".into()));
        }
        if !(3..=160).contains(&title.trim().chars().count()) {
            return Err(AssetsError::Invalid(
                "Enter a title between 3 and 160 characters.".into(),
            ));
        }
        if !matches!(priority, "normal" | "high" | "critical") {
            return Err(AssetsError::Invalid("Choose a priority.".into()));
        }
        if owner_id.trim().is_empty() {
            return Err(AssetsError::Invalid("Choose an owner.".into()));
        }
        if !(1..=3650).contains(&interval_days) {
            return Err(AssetsError::Invalid(
                "Enter a repeat interval between 1 and 3650 days.".into(),
            ));
        }
        if first_due_at < 1 {
            return Err(AssetsError::Invalid("Enter a valid first due time.".into()));
        }
        if !(1..=80).contains(&time_zone.trim().chars().count()) {
            return Err(AssetsError::Invalid("Enter a plan time zone.".into()));
        }
        if !(0..=60).contains(&lead_days) {
            return Err(AssetsError::Invalid(
                "Enter a planning window between 0 and 60 days.".into(),
            ));
        }
        if reason.trim().chars().count() < 3 || reason.trim().chars().count() > 2000 {
            return Err(AssetsError::Invalid(
                "Enter a reason between 3 and 2000 characters.".into(),
            ));
        }
        if !valid_command_key(idempotency_key) {
            return Err(AssetsError::Invalid(
                "Use a valid command key for this action.".into(),
            ));
        }
        Ok(format!(
            "\"assetId\":{},\"assetVersion\":{},\"title\":{},\"priority\":{},\"ownerId\":{},\"intervalDays\":{},\"firstDueAt\":{},\"timeZone\":{},\"leadDays\":{},\"reason\":{}",
            quoted(asset_id.trim()),
            asset_version,
            quoted(title.trim()),
            quoted(priority.trim()),
            quoted(owner_id.trim()),
            interval_days,
            first_due_at,
            quoted(time_zone.trim()),
            lead_days,
            quoted(reason.trim()),
        ))
    }

    fn plan_outcome_of(data: &Value) -> Result<PlanOutcome, AssetsError> {
        let work_order_id = match data.get("workOrderId") {
            None | Some(Value::Null) => None,
            Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
            _ => return Err(malformed("plan command")),
        };
        let next_due_at = match data.get("nextDueAt") {
            None | Some(Value::Null) => None,
            Some(value) => Some(value.as_i64().ok_or_else(|| malformed("plan command"))?),
        };
        let next_due_local = match data.get("nextDueLocal") {
            None | Some(Value::Null) => None,
            Some(Value::String(value)) => Some(value.clone()),
            _ => return Err(malformed("plan command")),
        };
        Ok(PlanOutcome {
            id: req_text(data, "id", "plan command")?,
            version: req_minor(data, "version", "plan command")?,
            status: req_text(data, "status", "plan command")?,
            work_order_id,
            next_due_at,
            next_due_local,
        })
    }

    fn plan_action_post(
        &self,
        id: &str,
        action: &str,
        expected_status: &str,
        request: &PlanChangeRequest,
    ) -> Result<PlanOutcome, AssetsError> {
        if id.is_empty() {
            return Err(AssetsError::Invalid("plan id is required".into()));
        }
        if request.expected_version < 1 {
            return Err(AssetsError::Invalid(
                "Refresh to load the current plan version.".into(),
            ));
        }
        if request.reason.trim().chars().count() < 3 || request.reason.trim().chars().count() > 2000
        {
            return Err(AssetsError::Invalid(
                "Enter a reason between 3 and 2000 characters.".into(),
            ));
        }
        if !valid_command_key(&request.idempotency_key) {
            return Err(AssetsError::Invalid(
                "Use a valid command key for this action.".into(),
            ));
        }
        let body = format!(
            "{{\"id\":{},\"action\":{},\"expectedVersion\":{},\"reason\":{}}}",
            quoted(id),
            quoted(action),
            request.expected_version,
            quoted(request.reason.trim()),
        );
        let reply = self.post("/maintenance/plans", &request.idempotency_key, &body)?;
        let data = data_of(&reply.body)?;
        let outcome = Self::plan_outcome_of(&data)?;
        let expected_work_id = format!("maintenance-{}:work", request.idempotency_key);
        if outcome.id != id
            || request.expected_version.checked_add(1) != Some(outcome.version)
            || outcome.status != expected_status
            || (action == "generate"
                && (outcome.work_order_id.as_deref() != Some(expected_work_id.as_str())
                    || outcome.next_due_at.is_none()
                    || !outcome
                        .next_due_local
                        .as_deref()
                        .is_some_and(|value| !value.is_empty())))
        {
            return Err(AssetsError::Unavailable(
                "plan command receipt mismatch".into(),
            ));
        }
        Ok(outcome)
    }

    async fn asset_items(&self, base: &str) -> Result<Vec<Asset>, AssetsError> {
        let mut items: Vec<Asset> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut cursor: Option<String> = None;
        for _ in 0..ASSET_PAGE_LIMIT {
            let suffix = match &cursor {
                Some(value) => format!(
                    "{}{}cursor={}",
                    base,
                    if base.contains('?') { "&" } else { "?" },
                    escape(value)
                ),
                None => base.to_owned(),
            };
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let page = rows_of(&data, "asset")?
                .iter()
                .map(asset_of)
                .collect::<Result<Vec<Asset>, AssetsError>>()?;
            for asset in page {
                if !items.iter().any(|existing| existing.id == asset.id) {
                    items.push(asset);
                }
            }
            let next = match data.get("nextCursor") {
                None | Some(Value::Null) => None,
                Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
                _ => return Err(malformed("asset page")),
            };
            let has_more = match data.get("hasMore") {
                None | Some(Value::Null) => None,
                Some(Value::Bool(value)) => Some(*value),
                _ => return Err(malformed("asset page")),
            };
            if has_more == Some(true) && next.is_none() {
                return Err(malformed("asset page"));
            }
            match next {
                None => return Ok(items),
                Some(value) => {
                    if !seen.insert(value.clone()) {
                        return Err(AssetsError::Unavailable(
                            "asset list pagination cycle".into(),
                        ));
                    }
                    cursor = Some(value);
                }
            }
        }
        Err(AssetsError::Unavailable(
            "asset list pagination limit".into(),
        ))
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, AssetsError> {
        match self.send(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(FetchError::Http {
                status: 404,
                code: Some(code),
                ..
            }) if not_found_codes.contains(&code.as_str()) => Ok(None),
            Err(FetchError::Http {
                status: 404,
                message,
                ..
            }) => Err(AssetsError::Unavailable(message)),
            Err(error) => Err(error.into_error()),
        }
    }
}

enum FetchError {
    Transport(String),
    Http {
        status: u16,
        code: Option<String>,
        message: String,
    },
    Invalid(String),
}

impl FetchError {
    fn into_error(self) -> AssetsError {
        match self {
            FetchError::Transport(message) => AssetsError::Unavailable(message),
            FetchError::Invalid(message) => AssetsError::Invalid(message),
            FetchError::Http {
                status,
                code,
                message,
            } => match status {
                401 => AssetsError::Unauthorized,
                403 => AssetsError::Forbidden,
                404 if matches!(
                    code.as_deref(),
                    Some(
                        "ASSET_NOT_FOUND"
                            | "MAINTENANCE_WORK_NOT_FOUND"
                            | "MAINTENANCE_PLAN_NOT_FOUND"
                    )
                ) =>
                {
                    AssetsError::NotFound
                }
                404 => AssetsError::Unavailable(message),
                409 => AssetsError::Conflict(message),
                400 | 422 => AssetsError::Invalid(message),
                _ => AssetsError::Unavailable(message),
            },
        }
    }
}

fn command_error(status: u16, body: &str) -> AssetsError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 => AssetsError::Unauthorized,
        403 => AssetsError::Forbidden,
        404 => AssetsError::NotFound,
        409 => AssetsError::Conflict(message),
        400 | 422 => AssetsError::Invalid(message),
        _ => AssetsError::Unavailable(message),
    }
}

fn malformed(kind: &str) -> AssetsError {
    AssetsError::Unavailable(format!("malformed {kind} row"))
}

fn req_text(row: &Value, key: &str, kind: &str) -> Result<String, AssetsError> {
    row.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| malformed(kind))
}

fn opt_text(row: &Value, key: &str, kind: &str) -> Result<String, AssetsError> {
    match row.get(key) {
        Some(Value::Null) => Ok(String::new()),
        Some(Value::String(value)) => Ok(value.clone()),
        _ => Err(malformed(kind)),
    }
}

fn req_minor(row: &Value, key: &str, kind: &str) -> Result<i64, AssetsError> {
    row.get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| malformed(kind))
}

fn opt_minor(row: &Value, key: &str, kind: &str) -> Result<Option<i64>, AssetsError> {
    match row.get(key) {
        Some(Value::Null) => Ok(None),
        Some(value) => value.as_i64().map(Some).ok_or_else(|| malformed(kind)),
        None => Err(malformed(kind)),
    }
}

fn asset_of(row: &Value) -> Result<Asset, AssetsError> {
    let id = req_text(row, "id", "asset")?;
    let code = req_text(row, "code", "asset")?;
    let currency = req_text(row, "currency", "asset")?;
    let condition = req_text(row, "condition", "asset")?;
    let state = req_text(row, "lifecycle_status", "asset")?;
    let cost_minor = req_minor(row, "cost_minor", "asset")?;
    if id.is_empty()
        || code.trim().is_empty()
        || currency.trim().is_empty()
        || condition.trim().is_empty()
        || state.trim().is_empty()
        || cost_minor < 0
    {
        return Err(malformed("asset"));
    }
    Ok(Asset {
        id,
        code,
        name: req_text(row, "name", "asset")?,
        category: req_text(row, "category", "asset")?,
        cost_minor,
        currency,
        condition,
        state,
        placement: opt_text(row, "placement", "asset")?,
        custodian: opt_text(row, "custodian_name", "asset")?,
    })
}

fn person_of(row: &Value) -> Result<PersonOption, AssetsError> {
    Ok(PersonOption {
        id: req_text(row, "id", "person")?,
        name: req_text(row, "name", "person")?,
    })
}

fn finance_journal_of(row: &Value, kind: &str) -> Result<Option<String>, AssetsError> {
    match row.get("activation_journal_id") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(malformed(kind)),
    }
}

fn journal_missing(journal: &Option<String>) -> bool {
    journal.as_deref().is_none_or(|value| value.trim().is_empty())
}

fn finance_of(row: &Value) -> Result<FinanceOption, AssetsError> {
    let id = req_text(row, "id", "finance asset")?;
    let version = req_minor(row, "version", "finance asset")?;
    let asset_number = req_text(row, "asset_number", "finance asset")?;
    let currency = req_text(row, "currency", "finance asset")?;
    let cost_minor = req_minor(row, "cost_minor", "finance asset")?;
    let status = req_text(row, "status", "finance asset")?;
    let activation_journal_id = finance_journal_of(row, "finance asset")?;
    if id.is_empty()
        || version < 1
        || asset_number.trim().is_empty()
        || currency.trim().is_empty()
        || status.trim().is_empty()
        || cost_minor < 0
    {
        return Err(malformed("finance asset"));
    }
    Ok(FinanceOption {
        id,
        asset_number,
        name: opt_text(row, "name", "finance asset")?,
        currency,
        cost_minor,
        version,
        status,
        activation_journal_id,
    })
}

fn asset_event_of(row: &Value) -> Result<AssetEvent, AssetsError> {
    let id = req_text(row, "id", "asset event")?;
    let version = req_minor(row, "version", "asset event")?;
    let created_at = req_minor(row, "created_at", "asset event")?;
    if id.is_empty() || version < 1 || created_at < 0 {
        return Err(malformed("asset event"));
    }
    Ok(AssetEvent {
        id,
        asset_id: req_text(row, "asset_id", "asset event")?,
        version,
        action: req_text(row, "action", "asset event")?,
        actor_id: req_text(row, "actor_id", "asset event")?,
        reason: req_text(row, "reason", "asset event")?,
        condition: req_text(row, "condition", "asset event")?,
        lifecycle_status: req_text(row, "lifecycle_status", "asset event")?,
        placement: opt_reason(row, "placement", "asset event")?,
        custodian_id: opt_reason(row, "custodian_id", "asset event")?,
        created_at,
    })
}

fn maintenance_reference_of(row: &Value) -> Result<MaintenanceReference, AssetsError> {
    let id = req_text(row, "id", "maintenance reference")?;
    let version = req_minor(row, "version", "maintenance reference")?;
    if id.is_empty() || version < 1 {
        return Err(malformed("maintenance reference"));
    }
    Ok(MaintenanceReference {
        id,
        title: req_text(row, "title", "maintenance reference")?,
        status: req_text(row, "status", "maintenance reference")?,
        priority: req_text(row, "priority", "maintenance reference")?,
        owner_id: req_text(row, "owner_id", "maintenance reference")?,
        scheduled_at: opt_minor(row, "scheduled_at", "maintenance reference")?,
        version,
    })
}

fn linked_finance_of(row: &Value) -> Result<LinkedFinance, AssetsError> {
    let id = req_text(row, "id", "finance asset")?;
    let version = req_minor(row, "version", "finance asset")?;
    let asset_number = req_text(row, "asset_number", "finance asset")?;
    let status = req_text(row, "status", "finance asset")?;
    let currency = req_text(row, "currency", "finance asset")?;
    let cost_minor = req_minor(row, "cost_minor", "finance asset")?;
    let accumulated_depreciation_minor =
        opt_minor(row, "accumulated_depreciation_minor", "finance asset")?;
    let activation_journal_id = finance_journal_of(row, "finance asset")?;
    let has_posted_disposal = bool_of(row, "has_posted_disposal", "finance asset")?;
    if id.is_empty()
        || version < 1
        || asset_number.trim().is_empty()
        || status.trim().is_empty()
        || currency.trim().is_empty()
        || cost_minor < 0
        || accumulated_depreciation_minor.is_some_and(|value| value < 0)
        || (status == "in_service" && journal_missing(&activation_journal_id))
        || (has_posted_disposal && status != "retired")
    {
        return Err(malformed("finance asset"));
    }
    Ok(LinkedFinance {
        id,
        asset_number,
        name: opt_reason(row, "name", "finance asset")?,
        status,
        currency,
        cost_minor,
        accumulated_depreciation_minor,
        version,
        activation_journal_id,
        has_posted_disposal,
    })
}

fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn node_of(row: &Value) -> Result<NodeOption, AssetsError> {
    let id = req_text(row, "id", "node")?;
    if id.is_empty() {
        return Err(malformed("node"));
    }
    let branch_id = match row.get("branch_id") {
        Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        Some(Value::String(_)) => None,
        _ => return Err(malformed("node")),
    };
    Ok(NodeOption {
        id,
        kind: req_text(row, "kind", "node")?,
        display_name: req_text(row, "display_name", "node")?,
        branch_id,
    })
}

pub(crate) fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if !value.is_ascii()
        || bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes
            .iter()
            .enumerate()
            .any(|(index, byte)| index != 4 && index != 7 && !byte.is_ascii_digit())
    {
        return false;
    }
    let Ok(year) = value[0..4].parse::<i32>() else {
        return false;
    };
    let Ok(month) = value[5..7].parse::<u32>() else {
        return false;
    };
    let Ok(day) = value[8..10].parse::<u32>() else {
        return false;
    };
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

pub(crate) fn valid_money(value: &str) -> bool {
    let digits = value.strip_prefix('-').unwrap_or(value);
    if digits.is_empty() {
        return false;
    }
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (digits, None),
    };
    if whole.is_empty() || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    match fraction {
        None => true,
        Some(fraction) => {
            (1..=6).contains(&fraction.chars().count())
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        }
    }
}

pub(crate) fn valid_rate_quote(value: &str) -> bool {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    (1..=20).contains(&whole.chars().count())
        && !whole.is_empty()
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && match fraction {
            None => true,
            Some(fraction) => {
                (1..=18).contains(&fraction.chars().count())
                    && fraction.bytes().all(|byte| byte.is_ascii_digit())
            }
        }
}

pub(crate) fn valid_context_key(value: &str) -> bool {
    valid_command_scope(value)
}

pub(crate) fn decimal_minor_exact(value: &str) -> Option<i64> {
    if !valid_money(value) {
        return None;
    }
    let (negative, digits) = match value.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, value),
    };
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (digits, ""),
    };
    let mut frac2 = String::with_capacity(2);
    for (index, ch) in fraction.chars().enumerate() {
        if index < 2 {
            frac2.push(ch);
        } else if ch != '0' {
            return None;
        }
    }
    while frac2.len() < 2 {
        frac2.push('0');
    }
    let whole_minor: i128 = whole.parse().ok()?;
    let frac_minor: i128 = frac2.parse().ok()?;
    let minor = whole_minor.checked_mul(100)?.checked_add(frac_minor)?;
    let signed = if negative { -minor } else { minor };
    if !(-9_007_199_254_740_991..=9_007_199_254_740_991).contains(&signed) {
        return None;
    }
    i64::try_from(signed).ok()
}

fn context_key_of(row: &Value, kind: &str) -> Result<Option<String>, AssetsError> {
    match row.get("contextKey") {
        Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if valid_context_key(value) => Ok(Some(value.clone())),
        _ => Err(malformed(kind)),
    }
}

pub(crate) fn decimal_cost_ok(value: &str) -> bool {
    decimal_minor_exact(value).is_some_and(|minor| minor >= 0)
}

fn work_of(row: &Value) -> Result<Work, AssetsError> {
    let id = req_text(row, "id", "work")?;
    if id.is_empty() {
        return Err(malformed("work"));
    }
    Ok(Work {
        id,
        title: req_text(row, "title", "work")?,
        asset_code: req_text(row, "asset_code", "work")?,
        asset_name: req_text(row, "asset_name", "work")?,
        priority: req_text(row, "priority", "work")?,
        state: req_text(row, "status", "work")?,
        owner: opt_text(row, "owner_name", "work")?,
        scheduled_at: opt_minor(row, "scheduled_at", "work")?,
    })
}

fn flag_of(row: &Value, key: &str, kind: &str) -> Result<bool, AssetsError> {
    match req_minor(row, key, kind)? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(malformed(kind)),
    }
}

fn field_text(row: &Value, key: &str, kind: &str) -> Result<String, AssetsError> {
    match row.get(key) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(value)) => Ok(value.clone()),
        Some(_) => Err(malformed(kind)),
    }
}

fn field_minor(row: &Value, key: &str, kind: &str) -> Result<Option<i64>, AssetsError> {
    match row.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value.as_i64().map(Some).ok_or_else(|| malformed(kind)),
    }
}

fn work_detail_of(row: &Value) -> Result<WorkDetail, AssetsError> {
    let id = req_text(row, "id", "work")?;
    if id.is_empty() {
        return Err(malformed("work"));
    }
    let version = req_minor(row, "version", "work")?;
    if version < 1 {
        return Err(malformed("work"));
    }
    Ok(WorkDetail {
        id,
        title: req_text(row, "title", "work")?,
        asset_id: req_text(row, "asset_id", "work")?,
        asset_code: req_text(row, "asset_code", "work")?,
        asset_name: req_text(row, "asset_name", "work")?,
        priority: req_text(row, "priority", "work")?,
        state: req_text(row, "status", "work")?,
        owner: opt_text(row, "owner_name", "work")?,
        owner_id: req_text(row, "owner_id", "work")?,
        scheduled_at: opt_minor(row, "scheduled_at", "work")?,
        downtime_started_at: field_minor(row, "downtime_started_at", "work")?,
        downtime_ended_at: field_minor(row, "downtime_ended_at", "work")?,
        version,
        owner_eligible: flag_of(row, "owner_eligible", "work")?,
        can_review: flag_of(row, "can_review", "work")?,
        blocked_reason: field_text(row, "blocked_reason", "work")?,
        completion_evidence: field_text(row, "completion_evidence", "work")?,
        resulting_condition: field_text(row, "resulting_condition", "work")?,
    })
}

fn work_asset_of(row: &Value) -> Result<WorkAssetOption, AssetsError> {
    let id = req_text(row, "id", "work asset")?;
    let version = req_minor(row, "version", "work asset")?;
    if id.is_empty() || version < 1 {
        return Err(malformed("work asset"));
    }
    Ok(WorkAssetOption {
        id,
        code: req_text(row, "code", "work asset")?,
        name: req_text(row, "name", "work asset")?,
        version,
        condition: field_text(row, "condition", "work asset")?,
        lifecycle_status: field_text(row, "lifecycle_status", "work asset")?,
    })
}

fn spare_stock_of(row: &Value) -> Result<SpareStockOption, AssetsError> {
    let warehouse_id = req_text(row, "warehouse_id", "spare stock")?;
    let product_id = req_text(row, "product_id", "spare stock")?;
    let tracking_mode = req_text(row, "tracking_mode", "spare stock")?;
    let available_milli = req_minor(row, "available_milli", "spare stock")?;
    if warehouse_id.is_empty()
        || product_id.is_empty()
        || tracking_mode.is_empty()
        || available_milli < 0
    {
        return Err(malformed("spare stock"));
    }
    Ok(SpareStockOption {
        warehouse_id,
        warehouse_name: req_text(row, "warehouse_name", "spare stock")?,
        product_id,
        sku: req_text(row, "sku", "spare stock")?,
        product_name: req_text(row, "product_name", "spare stock")?,
        unit: req_text(row, "unit", "spare stock")?,
        tracking_mode,
        available_milli,
    })
}

fn spare_lot_of(row: &Value) -> Result<SpareLotOption, AssetsError> {
    let lot_id = req_text(row, "lot_id", "spare lot")?;
    let warehouse_id = req_text(row, "warehouse_id", "spare lot")?;
    let product_id = req_text(row, "product_id", "spare lot")?;
    let quantity_milli = req_minor(row, "quantity_milli", "spare lot")?;
    let version = req_minor(row, "version", "spare lot")?;
    if lot_id.is_empty()
        || warehouse_id.is_empty()
        || product_id.is_empty()
        || quantity_milli < 0
        || version < 1
    {
        return Err(malformed("spare lot"));
    }
    let expiry_date = match row.get("expiry_date") {
        Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        _ => return Err(malformed("spare lot")),
    };
    Ok(SpareLotOption {
        lot_id,
        warehouse_id,
        product_id,
        lot_code: opt_text(row, "lot_code", "spare lot")?,
        serial_number: opt_text(row, "serial_number", "spare lot")?,
        quantity_milli,
        version,
        expiry_date,
    })
}

fn consumption_journal_of(row: &Value) -> Result<ConsumptionJournal, AssetsError> {
    let consumption_id = req_text(row, "id", "consumption")?;
    let journal_id = req_text(row, "journal_id", "consumption")?;
    if consumption_id.trim().is_empty() || journal_id.trim().is_empty() {
        return Err(malformed("consumption"));
    }
    Ok(ConsumptionJournal {
        consumption_id,
        journal_id,
    })
}

fn modules_of(body: &str) -> Result<Vec<String>, AssetsError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| AssetsError::Unavailable(error.to_string()))?;
    match root
        .get("context")
        .and_then(|context| context.get("modules"))
    {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => {
            let mut out = Vec::new();
            for item in items {
                match item {
                    Value::String(value) => out.push(value.clone()),
                    _ => return Err(malformed("asset")),
                }
            }
            Ok(out)
        }
        Some(_) => Err(malformed("asset")),
    }
}

fn permissions_of(body: &str) -> Result<Vec<String>, AssetsError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| AssetsError::Unavailable(error.to_string()))?;
    match root
        .get("context")
        .and_then(|context| context.get("permissions"))
    {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => {
            let mut out = Vec::new();
            for item in items {
                match item {
                    Value::String(value) => out.push(value.clone()),
                    _ => return Err(malformed("work")),
                }
            }
            Ok(out)
        }
        Some(_) => Err(malformed("work")),
    }
}

fn work_journal_view_of(body: &str, id: &str) -> Result<WorkJournalView, AssetsError> {
    let data = data_of(body)?;
    let work = row_of(&data, "work", "work")?;
    if work.get("id").and_then(Value::as_str) != Some(id) {
        return Err(AssetsError::Unavailable("work id mismatch".into()));
    }
    let rows = data
        .get("consumptions")
        .and_then(Value::as_array)
        .ok_or_else(|| AssetsError::Unavailable("missing consumption list".into()))?;
    let journals = rows
        .iter()
        .map(consumption_journal_of)
        .collect::<Result<Vec<ConsumptionJournal>, AssetsError>>()?;
    let permissions = permissions_of(body)?;
    Ok(WorkJournalView {
        can_read_finance: permissions.iter().any(|permission| permission == "finance.read"),
        journals,
    })
}

fn consumption_of(row: &Value) -> Result<Consumption, AssetsError> {
    let id = req_text(row, "id", "consumption")?;
    if id.is_empty() {
        return Err(malformed("consumption"));
    }
    Ok(Consumption {
        id,
        product_name: req_text(row, "product_name", "consumption")?,
        quantity_milli: req_minor(row, "quantity_milli", "consumption")?,
        value_minor: req_minor(row, "value_minor", "consumption")?,
        currency: req_text(row, "currency", "consumption")?,
        journal_status: req_text(row, "journal_status", "consumption")?,
    })
}

pub(crate) fn doc_media(name: &str, ty: Option<&str>) -> Option<&'static str> {
    let given = ty.map(|value| value.trim().to_lowercase());
    if let Some(value) = &given {
        match value.as_str() {
            "image/jpeg" | "image/png" | "image/webp" | "image/heic" | "image/heif"
            | "application/pdf" => {
                return Some(match value.as_str() {
                    "image/jpeg" => "image/jpeg",
                    "image/png" => "image/png",
                    "image/webp" => "image/webp",
                    "image/heic" => "image/heic",
                    "image/heif" => "image/heif",
                    _ => "application/pdf",
                });
            }
            _ => {}
        }
    }
    let lower = name.to_lowercase();
    let ext = lower.rfind('.').map(|index| &lower[index..])?;
    Some(match ext {
        ".jpeg" | ".jpg" => "image/jpeg",
        ".png" => "image/png",
        ".webp" => "image/webp",
        ".heic" => "image/heic",
        ".heif" => "image/heif",
        ".pdf" => "application/pdf",
        _ => return None,
    })
}

pub(crate) fn doc_file_error(name: &str, ty: Option<&str>, size: i64) -> Option<&'static str> {
    if name.trim().is_empty() || name.chars().count() > 200 {
        return Some("Choose a file with a name up to 200 characters.");
    }
    if size < 1 {
        return Some("The selected file is empty.");
    }
    if size > DOC_MAX {
        return Some("Each file must be 10 MB or smaller.");
    }
    if doc_media(name, ty).is_none() {
        return Some("Attach a JPEG, PNG, WebP, HEIC, HEIF, or PDF file.");
    }
    None
}

fn doc_num(row: &Value, key: &str) -> Result<i64, AssetsError> {
    req_minor(row, key, "document set")
}

fn doc_opt_num(row: &Value, key: &str) -> Result<Option<i64>, AssetsError> {
    opt_minor(row, key, "document set")
}

fn doc_bool(row: &Value, key: &str, kind: &str) -> Result<bool, AssetsError> {
    row.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| malformed(kind))
}

fn doc_link_of(row: &Value) -> Result<DocLink, AssetsError> {
    let id = req_text(row, "id", "document link")?;
    let link_state = req_text(row, "linkState", "document link")?;
    let source_state = opt_reason(row, "sourceState", "document link")?;
    let media = req_text(row, "mediaType", "document link")?;
    let created_at = doc_num(row, "createdAt")?;
    let expires_at = doc_num(row, "expiresAt")?;
    let block = || malformed("document link");
    if id.is_empty()
        || !matches!(link_state.as_str(), "draft" | "bound" | "withdrawn" | "expired")
        || source_state.as_deref().is_some_and(|value| {
            !matches!(
                value,
                "legacy_unscanned"
                    | "quarantined"
                    | "scanning"
                    | "available"
                    | "scan_error"
                    | "malware_rejected"
                    | "destroyed"
            )
        })
        || media.is_empty()
        || created_at < 0
        || expires_at < 0
    {
        return Err(block());
    }
    Ok(DocLink {
        id,
        source_id: opt_reason(row, "sourceId", "document link")?,
        filename: req_text(row, "filename", "document link")?,
        media,
        bytes: doc_opt_num(row, "bytes")?,
        source_state,
        link_state,
        caption: opt_reason(row, "caption", "document link")?,
        preview: doc_bool(row, "previewAvailable", "document link")?,
        created_at,
        expires_at,
        bound_at: doc_opt_num(row, "boundAt")?,
    })
}

fn doc_set_of(row: &Value) -> Result<DocSet, AssetsError> {
    let id = req_text(row, "id", "document set")?;
    let state = req_text(row, "state", "document set")?;
    let version = doc_num(row, "expectedTargetVersion")?;
    let required = doc_num(row, "requiredCount")?;
    let max_files = doc_num(row, "maxFiles")?;
    let policy = doc_num(row, "policyVersion")?;
    if id.is_empty()
        || !matches!(state.as_str(), "draft" | "bound")
        || version < 1
        || required < 0
        || max_files < 1
        || max_files > 100
        || policy < 1
    {
        return Err(malformed("document set"));
    }
    let links = row
        .get("links")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed("document set"))?
        .iter()
        .map(doc_link_of)
        .collect::<Result<Vec<DocLink>, AssetsError>>()?;
    let mut seen: Vec<&str> = Vec::new();
    if links
        .iter()
        .any(|link| seen.contains(&link.id.as_str()) || {
            seen.push(link.id.as_str());
            false
        })
    {
        return Err(malformed("document link"));
    }
    Ok(DocSet {
        id,
        target_type: req_text(row, "targetType", "document set")?,
        target_id: req_text(row, "targetId", "document set")?,
        component_ref: opt_reason(row, "componentRef", "document set")?,
        purpose: req_text(row, "purposeKey", "document set")?,
        version,
        required,
        max_files,
        state,
        links,
    })
}

fn doc_status_of(row: &Value, link_id: &str) -> Result<DocStatus, AssetsError> {
    let found = req_text(row, "linkId", "document status")?;
    let link_state = req_text(row, "linkState", "document status")?;
    let source_state = opt_reason(row, "sourceState", "document status")?;
    if found != link_id
        || !matches!(link_state.as_str(), "draft" | "bound" | "withdrawn" | "expired")
        || source_state.as_deref().is_some_and(|value| {
            !matches!(
                value,
                "legacy_unscanned"
                    | "quarantined"
                    | "scanning"
                    | "available"
                    | "scan_error"
                    | "malware_rejected"
                    | "destroyed"
            )
        })
    {
        return Err(malformed("document status"));
    }
    let scan_error = row
        .get("scan")
        .and_then(|scan| scan.get("lastError"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|value| !value.is_empty());
    Ok(DocStatus {
        link_id: found,
        set_id: req_text(row, "setId", "document status")?,
        source_id: opt_reason(row, "sourceId", "document status")?,
        source_state,
        link_state,
        scan_error,
        preview: doc_bool(row, "previewAvailable", "document status")?,
        bound_at: doc_opt_num(row, "boundAt")?,
        withdrawn_at: doc_opt_num(row, "withdrawnAt")?,
    })
}

fn downtime_of(row: &Value) -> Result<DowntimeEvidence, AssetsError> {
    let id = req_text(row, "id", "downtime")?;
    let version = req_text(row, "version", "downtime")?;
    let status = req_text(row, "status", "downtime")?;
    let started_at: i64 = req_text(row, "downtime_started_at", "downtime")?
        .parse()
        .map_err(|_| malformed("downtime"))?;
    let ended_at: i64 = req_text(row, "downtime_ended_at", "downtime")?
        .parse()
        .map_err(|_| malformed("downtime"))?;
    if id.is_empty()
        || version.is_empty()
        || !matches!(status.as_str(), "completed" | "cancelled")
        || ended_at <= started_at
    {
        return Err(malformed("downtime"));
    }
    Ok(DowntimeEvidence {
        id,
        version,
        status,
        title: req_text(row, "title", "downtime")?,
        asset_code: req_text(row, "asset_code", "downtime")?,
        asset_name: req_text(row, "asset_name", "downtime")?,
        started_at,
        ended_at,
    })
}

fn work_event_of(row: &Value) -> Result<WorkEvent, AssetsError> {
    let version = req_minor(row, "version", "work")?;
    if version < 1 {
        return Err(malformed("work"));
    }
    Ok(WorkEvent {
        action: req_text(row, "action", "work")?,
        actor_id: req_text(row, "actor_id", "work")?,
        reason: req_text(row, "reason", "work")?,
        status: req_text(row, "status", "work")?,
        version,
    })
}

fn plan_of(row: &Value) -> Result<Plan, AssetsError> {
    let id = req_text(row, "id", "plan")?;
    let version = req_minor(row, "version", "plan")?;
    let asset_id = req_text(row, "asset_id", "plan")?;
    let priority = req_text(row, "priority", "plan")?;
    let owner_id = req_text(row, "owner_id", "plan")?;
    let interval_days = req_minor(row, "interval_days", "plan")?;
    let lead_days = req_minor(row, "lead_days", "plan")?;
    let state = req_text(row, "status", "plan")?;
    let created_by = req_text(row, "created_by", "plan")?;
    let edited_by = req_text(row, "edited_by", "plan")?;
    if id.is_empty()
        || version < 1
        || asset_id.is_empty()
        || !matches!(priority.as_str(), "normal" | "high" | "critical")
        || owner_id.is_empty()
        || interval_days < 1
        || lead_days < 0
        || !matches!(state.as_str(), "draft" | "active" | "paused" | "cancelled")
        || created_by.is_empty()
        || edited_by.is_empty()
    {
        return Err(malformed("plan"));
    }
    Ok(Plan {
        id,
        title: req_text(row, "title", "plan")?,
        asset_id,
        asset_code: req_text(row, "asset_code", "plan")?,
        asset_name: req_text(row, "asset_name", "plan")?,
        priority,
        owner: opt_text(row, "owner_name", "plan")?,
        owner_id,
        interval_days,
        time_zone: req_text(row, "time_zone", "plan")?,
        first_due_local: req_text(row, "first_due_local", "plan")?,
        next_due_local: req_text(row, "next_due_local", "plan")?,
        next_due_at: req_minor(row, "next_due_at", "plan")?,
        lead_days,
        state,
        version,
        created_by,
        edited_by,
        owner_eligible: flag_of(row, "owner_eligible", "plan")?,
    })
}

fn plan_event_of(row: &Value) -> Result<PlanEvent, AssetsError> {
    let version = req_minor(row, "version", "plan")?;
    if version < 1 {
        return Err(malformed("plan"));
    }
    Ok(PlanEvent {
        action: req_text(row, "action", "plan")?,
        actor_id: req_text(row, "actor_id", "plan")?,
        reason: req_text(row, "reason", "plan")?,
        version,
    })
}

fn occurrence_of(row: &Value) -> Result<Occurrence, AssetsError> {
    let id = req_text(row, "id", "occurrence")?;
    let work_version = req_minor(row, "work_version", "occurrence")?;
    if id.is_empty() || work_version < 1 {
        return Err(malformed("occurrence"));
    }
    Ok(Occurrence {
        id,
        work_order_id: req_text(row, "work_order_id", "occurrence")?,
        due_local: req_text(row, "due_local", "occurrence")?,
        due_at: req_minor(row, "due_at", "occurrence")?,
        status: req_text(row, "status", "occurrence")?,
        work_version,
    })
}

fn bool_of(row: &Value, key: &str, kind: &str) -> Result<bool, AssetsError> {
    row.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| malformed(kind))
}

fn purchase_settle_existing(
    data: &Value,
    capability: &str,
    kind: &str,
) -> Result<Option<bool>, AssetsError> {
    let Some(purchases) = data.get("purchases") else {
        return Ok(None);
    };
    let Some(rows) = purchases.as_object() else {
        return Err(malformed(kind));
    };
    for row in rows.values() {
        let Some(row) = row.as_object() else {
            return Err(malformed(kind));
        };
        if row.len() != 4 {
            return Err(malformed(kind));
        }
        for key in ["newWork", "settleExisting", "history"] {
            if !row.get(key).is_some_and(Value::is_boolean) {
                return Err(malformed(kind));
            }
        }
        if !row
            .get("revision")
            .and_then(Value::as_str)
            .is_some_and(|revision| !revision.is_empty())
        {
            return Err(malformed(kind));
        }
    }
    Ok(Some(
        rows.get(capability)
            .and_then(|row| row.get("settleExisting"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
    ))
}

fn opt_reason(row: &Value, key: &str, kind: &str) -> Result<Option<String>, AssetsError> {
    match row.get(key) {
        Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        _ => Err(malformed(kind)),
    }
}

fn opt_field(row: &Value, key: &str, kind: &str) -> Result<Option<String>, AssetsError> {
    match row.get(key) {
        None => Err(malformed(kind)),
        Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(malformed(kind)),
    }
}

fn opt_field_maybe(row: &Value, key: &str, kind: &str) -> Result<Option<String>, AssetsError> {
    match row.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(malformed(kind)),
    }
}

fn fin_rows<'a>(data: &'a Value, key: &str, kind: &str) -> Result<&'a Vec<Value>, AssetsError> {
    data.get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| AssetsError::Unavailable(format!("missing {kind} list")))
}

fn financial_asset_of(row: &Value) -> Result<FinancialAsset, AssetsError> {
    let id = req_text(row, "id", "financial asset")?;
    let version = req_minor(row, "version", "financial asset")?;
    let asset_number = req_text(row, "assetNumber", "financial asset")?;
    let status = req_text(row, "status", "financial asset")?;
    let currency = req_text(row, "currency", "financial asset")?;
    let cost_minor = req_minor(row, "costMinor", "financial asset")?;
    let book_value_minor = req_minor(row, "bookValueMinor", "financial asset")?;
    if id.is_empty()
        || version < 1
        || asset_number.trim().is_empty()
        || status.trim().is_empty()
        || currency.trim().is_empty()
        || cost_minor < 0
        || book_value_minor < 0
    {
        return Err(malformed("financial asset"));
    }
    Ok(FinancialAsset {
        id,
        asset_number,
        name: opt_text(row, "name", "financial asset")?,
        status,
        version,
        currency,
        cost_minor,
        book_value_minor,
    })
}

fn financial_detail_of(row: &Value) -> Result<FinancialDetail, AssetsError> {
    let id = req_text(row, "id", "financial asset")?;
    let version = req_minor(row, "version", "financial asset")?;
    let asset_number = req_text(row, "assetNumber", "financial asset")?;
    let status = req_text(row, "status", "financial asset")?;
    let currency = req_text(row, "currency", "financial asset")?;
    let cost_minor = req_minor(row, "costMinor", "financial asset")?;
    let book_value_minor = req_minor(row, "bookValueMinor", "financial asset")?;
    let chart_id = req_text(row, "chartId", "financial asset")?;
    let account_id = req_text(row, "accountId", "financial asset")?;
    let residual_minor = req_minor(row, "residualMinor", "financial asset")?;
    let useful_life_months = req_minor(row, "usefulLifeMonths", "financial asset")?;
    let in_service_date = req_text(row, "inServiceDate", "financial asset")?;
    let accumulated_depreciation_minor =
        req_minor(row, "accumulatedDepreciationMinor", "financial asset")?;
    let activation_journal_id = opt_field(row, "activationJournalId", "financial asset")?;
    if id.is_empty()
        || version < 1
        || asset_number.trim().is_empty()
        || status.trim().is_empty()
        || currency.trim().is_empty()
        || chart_id.trim().is_empty()
        || account_id.trim().is_empty()
        || in_service_date.trim().is_empty()
        || cost_minor < 0
        || book_value_minor < 0
        || residual_minor < 0
        || residual_minor > cost_minor
        || accumulated_depreciation_minor < 0
        || !(1..=1200).contains(&useful_life_months)
        || activation_journal_id
            .as_deref()
            .is_some_and(|value| value.trim().is_empty())
    {
        return Err(malformed("financial asset"));
    }
    Ok(FinancialDetail {
        id,
        asset_number,
        name: opt_text(row, "name", "financial asset")?,
        status,
        version,
        currency,
        cost_minor,
        book_value_minor,
        chart_id,
        account_id,
        depreciation_account_id: opt_field(row, "depreciationAccountId", "financial asset")?,
        depreciation_expense_account_id: opt_field(
            row,
            "depreciationExpenseAccountId",
            "financial asset",
        )?,
        residual_minor,
        useful_life_months,
        in_service_date,
        accumulated_depreciation_minor,
        activation_journal_id,
        can_edit: bool_of(row, "canEdit", "financial asset")?,
        can_cancel: bool_of(row, "canCancel", "financial asset")?,
        can_recognize: bool_of(row, "canRecognize", "financial asset")?,
        can_prepare_disposal: bool_of(row, "canPrepareDisposal", "financial asset")?,
    })
}

fn disposal_of(row: &Value) -> Result<FinancialDisposal, AssetsError> {
    let id = req_text(row, "id", "disposal")?;
    let asset_id = req_text(row, "assetId", "disposal")?;
    let status = req_text(row, "status", "disposal")?;
    let version = req_minor(row, "version", "disposal")?;
    let asset_version = req_minor(row, "assetVersion", "disposal")?;
    let entry_date = req_text(row, "entryDate", "disposal")?;
    let proceeds_minor = req_minor(row, "proceedsMinor", "disposal")?;
    let journal_id = opt_field(row, "journalId", "disposal")?;
    let period_id = opt_field_maybe(row, "periodId", "disposal")?;
    let proceeds_account_id = opt_field_maybe(row, "proceedsAccountId", "disposal")?;
    let evidence_ref = opt_field_maybe(row, "evidenceRef", "disposal")?;
    let created_by = opt_field_maybe(row, "createdBy", "disposal")?;
    let decided_by = opt_field_maybe(row, "decidedBy", "disposal")?;
    let evidence_len = evidence_ref
        .as_deref()
        .map(|value| value.trim().chars().count());
    if id.is_empty()
        || asset_id.trim().is_empty()
        || status.trim().is_empty()
        || entry_date.trim().is_empty()
        || version < 1
        || asset_version < 1
        || proceeds_minor < 0
        || (status == "posted" && journal_missing(&journal_id))
        || journal_id.as_deref().is_some_and(|value| value.trim().is_empty())
        || period_id.as_deref().is_some_and(|value| value.trim().is_empty())
        || proceeds_account_id
            .as_deref()
            .is_some_and(|value| value.trim().is_empty())
        || evidence_len.is_some_and(|len| !(3..=2000).contains(&len))
        || created_by.as_deref().is_some_and(|value| value.trim().is_empty())
        || decided_by.as_deref().is_some_and(|value| value.trim().is_empty())
        || (row.get("proceedsAccountId").is_some()
            && proceeds_minor > 0
            && proceeds_account_id.is_none())
    {
        return Err(malformed("disposal"));
    }
    Ok(FinancialDisposal {
        id,
        asset_id,
        status,
        version,
        asset_version,
        entry_date,
        proceeds_minor,
        journal_id,
        period_id,
        proceeds_account_id,
        evidence_ref,
        created_by,
        decided_by,
        can_post: bool_of(row, "canPost", "disposal")?,
        can_cancel: bool_of(row, "canCancel", "disposal")?,
    })
}

fn financial_event_of(row: &Value) -> Result<FinancialEvent, AssetsError> {
    let id = req_text(row, "id", "financial event")?;
    let action = req_text(row, "action", "financial event")?;
    let asset_version = req_minor(row, "assetVersion", "financial event")?;
    let created_at = req_minor(row, "createdAt", "financial event")?;
    if id.is_empty()
        || action.trim().is_empty()
        || asset_version < 1
        || created_at < 0
    {
        return Err(malformed("financial event"));
    }
    Ok(FinancialEvent {
        id,
        action,
        asset_version,
        created_at,
    })
}

fn depreciation_of(row: &Value) -> Result<FinancialDepreciation, AssetsError> {
    let id = req_text(row, "id", "depreciation")?;
    let month = req_text(row, "month", "depreciation")?;
    let entry_date = req_text(row, "entryDate", "depreciation")?;
    let amount_minor = req_minor(row, "amountMinor", "depreciation")?;
    let journal_id = req_text(row, "journalId", "depreciation")?;
    if id.is_empty()
        || month.trim().is_empty()
        || entry_date.trim().is_empty()
        || journal_id.trim().is_empty()
        || amount_minor < 0
    {
        return Err(malformed("depreciation"));
    }
    Ok(FinancialDepreciation {
        id,
        month,
        entry_date,
        amount_minor,
        journal_id,
    })
}

fn financial_link_of(row: &Value) -> Result<FinancialLink, AssetsError> {
    let id = req_text(row, "id", "physical link")?;
    let code = req_text(row, "code", "physical link")?;
    let status = req_text(row, "status", "physical link")?;
    let version = req_minor(row, "version", "physical link")?;
    if id.is_empty()
        || code.trim().is_empty()
        || status.trim().is_empty()
        || version < 1
    {
        return Err(malformed("physical link"));
    }
    Ok(FinancialLink {
        id,
        code,
        name: opt_text(row, "name", "physical link")?,
        status,
        version,
    })
}

fn chart_of(row: &Value) -> Result<ChartOption, AssetsError> {
    Ok(ChartOption {
        id: req_text(row, "id", "chart")?,
        name: req_text(row, "name", "chart")?,
        base_currency: req_text(row, "baseCurrency", "chart")?,
    })
}

fn account_of(row: &Value) -> Result<AccountOption, AssetsError> {
    Ok(AccountOption {
        id: req_text(row, "id", "account")?,
        chart_id: req_text(row, "chartId", "account")?,
        code: req_text(row, "code", "account")?,
        name: opt_text(row, "name", "account")?,
        category: req_text(row, "category", "account")?,
        currency: opt_field(row, "currency", "account")?,
        control_kind: opt_field_maybe(row, "controlKind", "account")?,
        status: opt_field_maybe(row, "status", "account")?,
    })
}

fn period_of(row: &Value, with_version: bool) -> Result<PeriodOption, AssetsError> {
    Ok(PeriodOption {
        id: req_text(row, "id", "period")?,
        name: req_text(row, "name", "period")?,
        start_date: req_text(row, "startDate", "period")?,
        end_date: req_text(row, "endDate", "period")?,
        state: req_text(row, "state", "period")?,
        version: if with_version {
            Some(req_minor(row, "version", "period")?)
        } else {
            None
        },
    })
}

fn rate_of(row: &Value) -> Result<RateOption, AssetsError> {
    Ok(RateOption {
        id: req_text(row, "id", "rate")?,
        currency: req_text(row, "currency", "rate")?,
        effective_date: req_text(row, "effectiveDate", "rate")?,
        currency_per_usd: req_text(row, "currencyPerUsd", "rate")?,
        confirmed_at: req_minor(row, "confirmedAt", "rate")?,
    })
}

fn dimension_of(row: &Value) -> Result<DimensionOption, AssetsError> {
    Ok(DimensionOption {
        id: req_text(row, "id", "dimension")?,
        code: req_text(row, "code", "dimension")?,
        name: req_text(row, "name", "dimension")?,
        required: bool_of(row, "required", "dimension")?,
    })
}

fn dimension_value_of(row: &Value) -> Result<DimensionValueOption, AssetsError> {
    Ok(DimensionValueOption {
        dimension_id: req_text(row, "dimensionId", "dimension value")?,
        code: req_text(row, "code", "dimension value")?,
        name: req_text(row, "name", "dimension value")?,
    })
}

fn prerequisites_of(data: &Value) -> Result<FinancialPrerequisites, AssetsError> {
    Ok(FinancialPrerequisites {
        available: bool_of(data, "available", "prerequisites")?,
        context_key: context_key_of(data, "prerequisites")?,
        unavailable_reason: opt_reason(data, "unavailableReason", "prerequisites")?,
        can_create_chart: bool_of(data, "canCreateChart", "prerequisites")?,
        can_create_account: bool_of(data, "canCreateAccount", "prerequisites")?,
        can_create_period: bool_of(data, "canCreatePeriod", "prerequisites")?,
        can_confirm_rate: bool_of(data, "canConfirmRate", "prerequisites")?,
        charts: fin_rows(data, "charts", "chart")?
            .iter()
            .map(chart_of)
            .collect::<Result<Vec<ChartOption>, AssetsError>>()?,
        accounts: fin_rows(data, "accounts", "account")?
            .iter()
            .map(account_of)
            .collect::<Result<Vec<AccountOption>, AssetsError>>()?,
        periods: fin_rows(data, "periods", "period")?
            .iter()
            .map(|row| period_of(row, true))
            .collect::<Result<Vec<PeriodOption>, AssetsError>>()?,
        rates: fin_rows(data, "rates", "rate")?
            .iter()
            .map(rate_of)
            .collect::<Result<Vec<RateOption>, AssetsError>>()?,
    })
}

fn financial_page_of(
    workspace: &Value,
    prerequisites: &Value,
) -> Result<FinancialPage, AssetsError> {
    Ok(FinancialPage {
        available: bool_of(workspace, "available", "financial workspace")?,
        context_key: context_key_of(workspace, "financial workspace")?,
        unavailable_reason: opt_reason(workspace, "unavailableReason", "financial workspace")?,
        can_create: bool_of(workspace, "canCreate", "financial workspace")?,
        can_read_physical_register: bool_of(
            workspace,
            "canReadPhysicalRegister",
            "financial workspace",
        )?,
        can_register_physical: bool_of(workspace, "canRegisterPhysical", "financial workspace")?,
        items: fin_rows(workspace, "assets", "financial asset")?
            .iter()
            .map(financial_asset_of)
            .collect::<Result<Vec<FinancialAsset>, AssetsError>>()?,
        accounts: fin_rows(workspace, "accounts", "account")?
            .iter()
            .map(account_of)
            .collect::<Result<Vec<AccountOption>, AssetsError>>()?,
        periods: fin_rows(workspace, "periods", "period")?
            .iter()
            .map(|row| period_of(row, false))
            .collect::<Result<Vec<PeriodOption>, AssetsError>>()?,
        dimensions: fin_rows(workspace, "dimensions", "dimension")?
            .iter()
            .map(dimension_of)
            .collect::<Result<Vec<DimensionOption>, AssetsError>>()?,
        dimension_values: fin_rows(workspace, "dimensionValues", "dimension value")?
            .iter()
            .map(dimension_value_of)
            .collect::<Result<Vec<DimensionValueOption>, AssetsError>>()?,
        prerequisites: prerequisites_of(prerequisites)?,
    })
}

fn financial_detail_view_of(
    workspace: &Value,
    prerequisites: &Value,
) -> Result<FinancialDetailView, AssetsError> {
    let detail = row_of(workspace, "detail", "financial detail")?;
    let asset = financial_detail_of(row_of(detail, "asset", "financial detail")?)?;
    let disposals = fin_rows(detail, "disposals", "disposal")?
        .iter()
        .map(disposal_of)
        .collect::<Result<Vec<FinancialDisposal>, AssetsError>>()?;
    if disposals.iter().any(|disposal| disposal.asset_id != asset.id) {
        return Err(AssetsError::Unavailable(
            "financial disposal asset mismatch".into(),
        ));
    }
    let physical_links = fin_rows(detail, "physicalLinks", "physical link")?
        .iter()
        .map(financial_link_of)
        .collect::<Result<Vec<FinancialLink>, AssetsError>>()?;
    let can_read_physical_register =
        bool_of(workspace, "canReadPhysicalRegister", "financial workspace")?;
    if !can_read_physical_register && !physical_links.is_empty() {
        return Err(AssetsError::Unavailable(
            "financial physical link register mismatch".into(),
        ));
    }
    Ok(FinancialDetailView {
        detail: asset,
        context_key: context_key_of(workspace, "financial workspace")?,
        can_register_physical: match workspace.get("canRegisterPhysical") {
            None => false,
            Some(Value::Bool(value)) => *value,
            Some(_) => return Err(malformed("financial workspace")),
        },
        disposals,
        events: fin_rows(detail, "events", "financial event")?
            .iter()
            .map(financial_event_of)
            .collect::<Result<Vec<FinancialEvent>, AssetsError>>()?,
        depreciations: fin_rows(detail, "depreciations", "depreciation")?
            .iter()
            .map(depreciation_of)
            .collect::<Result<Vec<FinancialDepreciation>, AssetsError>>()?,
        physical_links,
        accounts: fin_rows(workspace, "accounts", "account")?
            .iter()
            .map(account_of)
            .collect::<Result<Vec<AccountOption>, AssetsError>>()?,
        periods: fin_rows(workspace, "periods", "period")?
            .iter()
            .map(|row| period_of(row, false))
            .collect::<Result<Vec<PeriodOption>, AssetsError>>()?,
        dimensions: fin_rows(workspace, "dimensions", "dimension")?
            .iter()
            .map(dimension_of)
            .collect::<Result<Vec<DimensionOption>, AssetsError>>()?,
        dimension_values: fin_rows(workspace, "dimensionValues", "dimension value")?
            .iter()
            .map(dimension_value_of)
            .collect::<Result<Vec<DimensionValueOption>, AssetsError>>()?,
        prerequisites: prerequisites_of(prerequisites)?,
    })
}

fn actor_of(body: &str) -> Result<String, AssetsError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| AssetsError::Unavailable(error.to_string()))?;
    match root
        .get("context")
        .and_then(|context| context.get("userId"))
    {
        Some(Value::String(value)) => Ok(value.clone()),
        Some(Value::Null) | None => Ok(String::new()),
        Some(_) => Err(malformed("work")),
    }
}

fn data_of(body: &str) -> Result<Value, AssetsError> {
    data_envelope(body).map_err(AssetsError::Unavailable)
}

fn rows_of<'a>(data: &'a Value, kind: &str) -> Result<&'a Vec<Value>, AssetsError> {
    data.get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| AssetsError::Unavailable(format!("missing {kind} list")))
}

fn row_of<'a>(data: &'a Value, key: &str, kind: &str) -> Result<&'a Value, AssetsError> {
    data.get(key)
        .filter(|value| value.is_object())
        .ok_or_else(|| AssetsError::Unavailable(format!("missing {kind}")))
}

const ASSET_PAGE_LIMIT: usize = 1_000;

impl<T: Transport + Send + Sync> AssetsPort for HttpAssetsPort<T> {
    fn scope_stamp(&self) -> String {
        ContextIdentity::stamp_with_selector(
            &format!(
                "{}:{};{}",
                self.slug.len(),
                self.slug,
                ContextIdentity::stamp_with_user(&self.context, self.context_user.as_deref())
            ),
            &self.send_headers(),
        )
    }

    fn list_assets<'a>(&'a self) -> Fut<'a, AssetPage> {
        Box::pin(async move {
            Ok(AssetPage {
                items: self.asset_items("/assets").await?,
            })
        })
    }

    fn list_assets_filtered<'a>(&'a self, query: &'a AssetQuery) -> Fut<'a, AssetPage> {
        Box::pin(async move {
            let base = query.suffix()?;
            let items = self.asset_items(&base).await?;
            Ok(AssetPage {
                items: items
                    .into_iter()
                    .filter(|asset| asset_matches_query(asset, query))
                    .collect(),
            })
        })
    }
    fn get_asset<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Asset>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AssetsError::Invalid("asset id is required".into()));
            }
            let suffix = format!("/assets?id={}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["ASSET_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let asset = asset_of(row_of(&data, "asset", "asset")?)?;
            if asset.id != id {
                return Err(AssetsError::Unavailable("asset id mismatch".into()));
            }
            Ok(Some(asset))
        })
    }

    fn get_asset_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<AssetDetailView>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AssetsError::Invalid("asset id is required".into()));
            }
            let suffix = format!("/assets?id={}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["ASSET_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let asset_row = row_of(&data, "asset", "asset")?;
            let asset = asset_of(asset_row)?;
            if asset.id != id {
                return Err(AssetsError::Unavailable("asset id mismatch".into()));
            }
            let version = req_minor(asset_row, "version", "asset")?;
            if version < 1 {
                return Err(malformed("asset"));
            }
            let can_create = data
                .get("canCreate")
                .and_then(Value::as_bool)
                .ok_or_else(|| malformed("asset"))?;
            let register_settle_existing =
                purchase_settle_existing(&data, "assets.register", "asset")?;
            let can_review = asset_row
                .get("can_review")
                .and_then(Value::as_bool)
                .ok_or_else(|| malformed("asset"))?;
            let can_link_finance = data
                .get("canLinkFinance")
                .and_then(Value::as_bool)
                .ok_or_else(|| malformed("asset"))?;
            let finance_asset_id = opt_text(asset_row, "finance_asset_id", "asset")?;
            let finance_asset_version = opt_minor(asset_row, "finance_asset_version", "asset")?;
            if finance_asset_version.is_some_and(|value| value < 1) {
                return Err(malformed("asset"));
            }
            let people = data
                .get("people")
                .and_then(Value::as_array)
                .ok_or_else(|| AssetsError::Unavailable("missing people list".into()))?
                .iter()
                .map(person_of)
                .collect::<Result<Vec<PersonOption>, AssetsError>>()?;
            let finance_options = data
                .get("financeAssets")
                .and_then(Value::as_array)
                .ok_or_else(|| AssetsError::Unavailable("missing finance asset list".into()))?
                .iter()
                .map(finance_of)
                .collect::<Result<Vec<FinanceOption>, AssetsError>>()?;
            let actor_id = match data.get("actorId") {
                Some(Value::String(value)) => value.clone(),
                Some(Value::Null) | None => String::new(),
                Some(_) => return Err(malformed("asset")),
            };
            let history = data
                .get("history")
                .and_then(Value::as_array)
                .ok_or_else(|| AssetsError::Unavailable("missing asset history list".into()))?
                .iter()
                .map(asset_event_of)
                .collect::<Result<Vec<AssetEvent>, AssetsError>>()?;
            if history.iter().any(|event| event.asset_id != id) {
                return Err(AssetsError::Unavailable(
                    "asset history asset mismatch".into(),
                ));
            }
            let maintenance = data
                .get("maintenance")
                .and_then(Value::as_array)
                .ok_or_else(|| AssetsError::Unavailable("missing maintenance list".into()))?
                .iter()
                .map(maintenance_reference_of)
                .collect::<Result<Vec<MaintenanceReference>, AssetsError>>()?;
            let linked_finance = match data.get("finance") {
                Some(Value::Null) => None,
                Some(row) => Some(linked_finance_of(row)?),
                None => {
                    return Err(AssetsError::Unavailable("missing finance asset".into()));
                }
            };
            if let Some(finance) = &linked_finance {
                if finance.id != finance_asset_id {
                    return Err(AssetsError::Unavailable(
                        "linked finance asset mismatch".into(),
                    ));
                }
            }
            let retire_requester = history
                .iter()
                .rev()
                .find(|event| event.action == "retire-request")
                .map(|event| event.actor_id.clone())
                .unwrap_or_default();
            Ok(Some(AssetDetailView {
                custodian_id: opt_text(asset_row, "custodian_id", "asset")?,
                people,
                can_create,
                register_settle_existing,
                can_review,
                can_link_finance,
                finance_asset_id,
                finance_asset_version,
                finance_options,
                version,
                actor_id,
                retire_requester,
                history,
                maintenance,
                linked_finance,
                asset,
            }))
        })
    }

    fn support_issue_path<'a>(&'a self, id: &'a str, version: i64) -> Fut<'a, Option<String>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AssetsError::Invalid("asset id is required".into()));
            }
            if version < 1 {
                return Err(AssetsError::Invalid("asset version is required".into()));
            }
            let suffix = format!("/assets?id={}", escape(id));
            let reply = match self.get_opt(&suffix, &["ASSET_NOT_FOUND"]) {
                Err(AssetsError::Forbidden) => return Ok(None),
                result => result?,
            };
            let Some(reply) = reply else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let asset_row = row_of(&data, "asset", "asset")?;
            if req_text(asset_row, "id", "asset")? != id {
                return Err(AssetsError::Unavailable("asset id mismatch".into()));
            }
            let modules = modules_of(&reply.body)?;
            if !modules.iter().any(|module| module == "support") {
                return Ok(None);
            }
            Ok(Some(format!(
                "/support?sourceKind=asset&sourceId={}&sourceVersion={}&new=1",
                escape(id),
                version
            )))
        })
    }

    fn place_asset<'a>(&'a self, id: &'a str, request: &'a PlaceRequest) -> Fut<'a, PlaceOutcome> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AssetsError::Invalid("asset id is required".into()));
            }
            if request.expected_version < 1 {
                return Err(AssetsError::Invalid(
                    "Refresh to load the current asset version.".into(),
                ));
            }
            if request.custodian_id.trim().is_empty() {
                return Err(AssetsError::Invalid("Choose a custodian.".into()));
            }
            if request.placement.trim().chars().count() < 2
                || request.placement.trim().chars().count() > 200
            {
                return Err(AssetsError::Invalid(
                    "Enter a placement between 2 and 200 characters.".into(),
                ));
            }
            if request.reason.trim().chars().count() < 3
                || request.reason.trim().chars().count() > 2000
            {
                return Err(AssetsError::Invalid(
                    "Enter a reason between 3 and 2000 characters.".into(),
                ));
            }
            if !valid_command_key(&request.idempotency_key) {
                return Err(AssetsError::Invalid(
                    "Use a valid command key for this action.".into(),
                ));
            }
            let body = format!(
                "{{\"id\":{},\"action\":\"place\",\"expectedVersion\":{},\"placement\":{},\"custodianId\":{},\"reason\":{}}}",
                quoted(id),
                request.expected_version,
                quoted(request.placement.trim()),
                quoted(request.custodian_id.trim()),
                quoted(request.reason.trim()),
            );
            let reply = self.post("/assets", &request.idempotency_key, &body)?;
            let data = data_of(&reply.body)?;
            let outcome = PlaceOutcome {
                id: req_text(&data, "id", "asset command")?,
                version: req_minor(&data, "version", "asset command")?,
                status: req_text(&data, "status", "asset command")?,
            };
            if outcome.id != id
                || request.expected_version.checked_add(1) != Some(outcome.version)
                || outcome.status != "in_service"
            {
                return Err(AssetsError::Unavailable(
                    "asset command receipt mismatch".into(),
                ));
            }
            Ok(outcome)
        })
    }

    fn request_retirement<'a>(
        &'a self,
        id: &'a str,
        request: &'a RetireRequest,
    ) -> Fut<'a, RetireOutcome> {
        Box::pin(async move { self.retire_post(id, "retire-request", request) })
    }

    fn approve_retirement<'a>(
        &'a self,
        id: &'a str,
        request: &'a RetireRequest,
    ) -> Fut<'a, RetireOutcome> {
        Box::pin(async move { self.retire_post(id, "retire-approve", request) })
    }

    fn record_condition<'a>(
        &'a self,
        id: &'a str,
        request: &'a ConditionRequest,
    ) -> Fut<'a, ConditionOutcome> {
        Box::pin(async move { self.condition_post(id, request) })
    }

    fn link_finance<'a>(
        &'a self,
        id: &'a str,
        request: &'a LinkFinanceRequest,
    ) -> Fut<'a, LinkFinanceOutcome> {
        Box::pin(async move { self.link_post(id, request) })
    }

    fn get_workspace<'a>(&'a self) -> Fut<'a, AssetWorkspaceView> {
        Box::pin(async move {
            let reply = self.get("/assets")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "asset")?
                .iter()
                .map(asset_of)
                .collect::<Result<Vec<Asset>, AssetsError>>()?;
            let can_create = data
                .get("canCreate")
                .and_then(Value::as_bool)
                .ok_or_else(|| malformed("asset"))?;
            let can_link_finance = data
                .get("canLinkFinance")
                .and_then(Value::as_bool)
                .ok_or_else(|| malformed("asset"))?;
            let nodes = data
                .get("nodes")
                .and_then(Value::as_array)
                .ok_or_else(|| AssetsError::Unavailable("missing nodes list".into()))?
                .iter()
                .map(node_of)
                .collect::<Result<Vec<NodeOption>, AssetsError>>()?;
            let finance_options = data
                .get("financeAssets")
                .and_then(Value::as_array)
                .ok_or_else(|| AssetsError::Unavailable("missing finance asset list".into()))?
                .iter()
                .map(finance_of)
                .collect::<Result<Vec<FinanceOption>, AssetsError>>()?;
            Ok(AssetWorkspaceView {
                items,
                can_create,
                can_link_finance,
                nodes,
                finance_options,
            })
        })
    }

    fn create_asset<'a>(&'a self, request: &'a CreateRequest) -> Fut<'a, CreateOutcome> {
        Box::pin(async move {
            if request.branch_id.trim().is_empty() {
                return Err(AssetsError::Invalid("Choose a branch.".into()));
            }
            if let Some(department_id) = &request.department_id {
                if department_id.trim().is_empty() {
                    return Err(AssetsError::Invalid(
                        "Choose a department, or leave it empty.".into(),
                    ));
                }
            }
            if !(1..=80).contains(&request.code.trim().chars().count()) {
                return Err(AssetsError::Invalid(
                    "Enter an asset code of at most 80 characters.".into(),
                ));
            }
            if !(2..=160).contains(&request.name.trim().chars().count()) {
                return Err(AssetsError::Invalid(
                    "Enter an asset name between 2 and 160 characters.".into(),
                ));
            }
            if !(2..=80).contains(&request.category.trim().chars().count()) {
                return Err(AssetsError::Invalid(
                    "Enter an asset category between 2 and 80 characters.".into(),
                ));
            }
            if request.currency.trim().chars().count() != 3 {
                return Err(AssetsError::Invalid(
                    "Use a three-letter ISO currency.".into(),
                ));
            }
            if !decimal_cost_ok(request.cost.trim()) {
                return Err(AssetsError::Invalid(
                    "Enter a valid acquisition cost.".into(),
                ));
            }
            if !valid_date(request.acquired_date.trim()) {
                return Err(AssetsError::Invalid(
                    "Enter a real date in YYYY-MM-DD form.".into(),
                ));
            }
            if let Some(warranty_end) = &request.warranty_end {
                if !valid_date(warranty_end.trim()) {
                    return Err(AssetsError::Invalid(
                        "Enter a real date in YYYY-MM-DD form.".into(),
                    ));
                }
            }
            match (&request.finance_asset_id, request.finance_asset_version) {
                (None, None) => {}
                (Some(finance_id), Some(version))
                    if !finance_id.trim().is_empty() && version >= 1 => {}
                _ => {
                    return Err(AssetsError::Invalid("Choose a Finance asset.".into()));
                }
            }
            if !valid_command_key(&request.idempotency_key) {
                return Err(AssetsError::Invalid(
                    "Use a valid command key for this action.".into(),
                ));
            }
            let department = match &request.department_id {
                Some(value) => quoted(value.trim()),
                None => "null".to_owned(),
            };
            let warranty = match &request.warranty_end {
                Some(value) => quoted(value.trim()),
                None => "null".to_owned(),
            };
            let finance = match (&request.finance_asset_id, request.finance_asset_version) {
                (Some(finance_id), Some(version)) => format!(
                    ",\"financeAssetId\":{},\"financeAssetVersion\":{}",
                    quoted(finance_id.trim()),
                    version
                ),
                _ => String::new(),
            };
            let body = format!(
                "{{\"branchId\":{},\"departmentId\":{},\"code\":{},\"name\":{},\"category\":{},\"currency\":{},\"cost\":{},\"acquiredDate\":{},\"warrantyEnd\":{}{}}}",
                quoted(request.branch_id.trim()),
                department,
                quoted(request.code.trim()),
                quoted(request.name.trim()),
                quoted(request.category.trim()),
                quoted(request.currency.trim()),
                quoted(request.cost.trim()),
                quoted(request.acquired_date.trim()),
                warranty,
                finance,
            );
            let reply = self.post("/assets", &request.idempotency_key, &body)?;
            let data = data_of(&reply.body)?;
            let outcome = CreateOutcome {
                id: req_text(&data, "id", "asset command")?,
                version: req_minor(&data, "version", "asset command")?,
                status: req_text(&data, "status", "asset command")?,
                cost: req_text(&data, "cost", "asset command")?,
                currency: req_text(&data, "currency", "asset command")?,
            };
            let expected_id = format!("asset-{}", request.idempotency_key);
            let cost_ok = decimal_minor_exact(request.cost.trim())
                .zip(decimal_minor_exact(&outcome.cost))
                .is_some_and(|(want, got)| want == got);
            let currency_ok = !outcome.currency.trim().is_empty()
                && outcome
                    .currency
                    .trim()
                    .eq_ignore_ascii_case(request.currency.trim());
            if outcome.id != expected_id
                || outcome.version != 1
                || outcome.status != "registered"
                || !cost_ok
                || !currency_ok
            {
                return Err(AssetsError::Unavailable(
                    "asset command receipt mismatch".into(),
                ));
            }
            Ok(outcome)
        })
    }

    fn list_work<'a>(&'a self) -> Fut<'a, WorkPage> {
        Box::pin(async move {
            let mut items: Vec<Work> = Vec::new();
            let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
            let mut cursor: Option<String> = None;
            for _ in 0..ASSET_PAGE_LIMIT {
                let suffix = match &cursor {
                    Some(value) => format!("/maintenance?cursor={}", escape(value)),
                    None => "/maintenance".to_owned(),
                };
                let reply = self.get(&suffix)?;
                let data = data_of(&reply.body)?;
                let page = rows_of(&data, "work")?
                    .iter()
                    .map(work_of)
                    .collect::<Result<Vec<Work>, AssetsError>>()?;
                for work in page {
                    if !items.iter().any(|existing| existing.id == work.id) {
                        items.push(work);
                    }
                }
                let next = match data.get("nextCursor") {
                    None | Some(Value::Null) => None,
                    Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
                    _ => return Err(malformed("work page")),
                };
                let has_more = match data.get("hasMore") {
                    None | Some(Value::Null) => None,
                    Some(Value::Bool(value)) => Some(*value),
                    _ => return Err(malformed("work page")),
                };
                if has_more == Some(true) && next.is_none() {
                    return Err(malformed("work page"));
                }
                match next {
                    None => return Ok(WorkPage { items }),
                    Some(value) => {
                        if !seen.insert(value.clone()) {
                            return Err(AssetsError::Unavailable(
                                "work list pagination cycle".into(),
                            ));
                        }
                        cursor = Some(value);
                    }
                }
            }
            Err(AssetsError::Unavailable(
                "work list pagination limit".into(),
            ))
        })
    }

    fn get_work<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Work>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AssetsError::Invalid("work id is required".into()));
            }
            let suffix = format!("/maintenance?id={}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["MAINTENANCE_WORK_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let work = work_of(row_of(&data, "work", "work")?)?;
            if work.id != id {
                return Err(AssetsError::Unavailable("work id mismatch".into()));
            }
            Ok(Some(work))
        })
    }

    fn get_work_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<WorkDetailView>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AssetsError::Invalid("work id is required".into()));
            }
            let suffix = format!("/maintenance?id={}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["MAINTENANCE_WORK_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let work = work_detail_of(row_of(&data, "work", "work")?)?;
            if work.id != id {
                return Err(AssetsError::Unavailable("work id mismatch".into()));
            }
            let can_create = data
                .get("canCreate")
                .and_then(Value::as_bool)
                .ok_or_else(|| malformed("work"))?;
            let maintenance_settle_existing =
                purchase_settle_existing(&data, "assets.maintenance", "work")?;
            let people = data
                .get("people")
                .and_then(Value::as_array)
                .ok_or_else(|| AssetsError::Unavailable("missing people list".into()))?
                .iter()
                .map(person_of)
                .collect::<Result<Vec<PersonOption>, AssetsError>>()?;
            let assets = data
                .get("assets")
                .and_then(Value::as_array)
                .ok_or_else(|| AssetsError::Unavailable("missing asset list".into()))?
                .iter()
                .map(work_asset_of)
                .collect::<Result<Vec<WorkAssetOption>, AssetsError>>()?;
            let history = data
                .get("history")
                .and_then(Value::as_array)
                .ok_or_else(|| AssetsError::Unavailable("missing history list".into()))?
                .iter()
                .map(work_event_of)
                .collect::<Result<Vec<WorkEvent>, AssetsError>>()?;
            if history.windows(2).any(|pair| pair[1].version <= pair[0].version) {
                return Err(AssetsError::Unavailable(
                    "work history version order mismatch".into(),
                ));
            }
            let spares = data
                .get("spares")
                .filter(|value| value.is_object())
                .ok_or_else(|| AssetsError::Unavailable("missing spares".into()))?;
            let stock_rows = spares
                .get("stock")
                .and_then(Value::as_array)
                .ok_or_else(|| AssetsError::Unavailable("missing spare stock list".into()))?;
            let stock = stock_rows
                .iter()
                .map(spare_stock_of)
                .collect::<Result<Vec<SpareStockOption>, AssetsError>>()?;
            let lot_rows = spares
                .get("lots")
                .and_then(Value::as_array)
                .ok_or_else(|| AssetsError::Unavailable("missing spare lot list".into()))?;
            let lots = lot_rows
                .iter()
                .map(spare_lot_of)
                .collect::<Result<Vec<SpareLotOption>, AssetsError>>()?;
            let consumptions = data
                .get("consumptions")
                .and_then(Value::as_array)
                .ok_or_else(|| AssetsError::Unavailable("missing consumption list".into()))?
                .iter()
                .map(consumption_of)
                .collect::<Result<Vec<Consumption>, AssetsError>>()?;
            Ok(Some(WorkDetailView {
                work,
                can_create,
                maintenance_settle_existing,
                people,
                assets,
                actor_id: actor_of(&reply.body)?,
                history,
                stock,
                lots,
                consumptions,
            }))
        })
    }

    fn get_work_journals<'a>(&'a self, id: &'a str) -> Fut<'a, WorkJournalView> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AssetsError::Invalid("work id is required".into()));
            }
            let suffix = format!("/maintenance?id={}", escape(id));
            let reply = match self.get_opt(&suffix, &["MAINTENANCE_WORK_NOT_FOUND"]) {
                Err(AssetsError::Forbidden) => {
                    return Ok(WorkJournalView {
                        can_read_finance: false,
                        journals: Vec::new(),
                    });
                }
                result => result?,
            };
            let Some(reply) = reply else {
                return Ok(WorkJournalView {
                    can_read_finance: false,
                    journals: Vec::new(),
                });
            };
            work_journal_view_of(&reply.body, id)
        })
    }

    fn get_work_workspace<'a>(&'a self) -> Fut<'a, WorkWorkspaceView> {
        Box::pin(async move {
            let reply = self.get("/maintenance")?;
            let data = data_of(&reply.body)?;
            let can_create = data
                .get("canCreate")
                .and_then(Value::as_bool)
                .ok_or_else(|| malformed("work"))?;
            let people = data
                .get("people")
                .and_then(Value::as_array)
                .ok_or_else(|| AssetsError::Unavailable("missing people list".into()))?
                .iter()
                .map(person_of)
                .collect::<Result<Vec<PersonOption>, AssetsError>>()?;
            let assets = data
                .get("assets")
                .and_then(Value::as_array)
                .ok_or_else(|| AssetsError::Unavailable("missing asset list".into()))?
                .iter()
                .map(work_asset_of)
                .collect::<Result<Vec<WorkAssetOption>, AssetsError>>()?;
            Ok(WorkWorkspaceView {
                can_create,
                people,
                assets,
            })
        })
    }

    fn create_work<'a>(&'a self, request: &'a CreateWorkRequest) -> Fut<'a, WorkOutcome> {
        Box::pin(async move {
            if request.asset_id.trim().is_empty() || request.asset_version < 1 {
                return Err(AssetsError::Invalid("Choose an asset.".into()));
            }
            if !(3..=160).contains(&request.title.trim().chars().count()) {
                return Err(AssetsError::Invalid(
                    "Enter a title between 3 and 160 characters.".into(),
                ));
            }
            if !matches!(request.priority.as_str(), "normal" | "high" | "critical") {
                return Err(AssetsError::Invalid("Choose a priority.".into()));
            }
            if request.owner_id.trim().is_empty() {
                return Err(AssetsError::Invalid("Choose an owner.".into()));
            }
            if request.scheduled_at.is_some_and(|value| value < 1) {
                return Err(AssetsError::Invalid("Enter a valid scheduled time.".into()));
            }
            if request.reason.trim().chars().count() < 3
                || request.reason.trim().chars().count() > 2000
            {
                return Err(AssetsError::Invalid(
                    "Enter a reason between 3 and 2000 characters.".into(),
                ));
            }
            if !valid_command_key(&request.idempotency_key) {
                return Err(AssetsError::Invalid(
                    "Use a valid command key for this action.".into(),
                ));
            }
            let scheduled = match request.scheduled_at {
                Some(value) => format!(",\"scheduledAt\":{value}"),
                None => String::new(),
            };
            let body = format!(
                "{{\"assetId\":{},\"assetVersion\":{},\"title\":{},\"priority\":{},\"ownerId\":{},\"reason\":{}{}}}",
                quoted(request.asset_id.trim()),
                request.asset_version,
                quoted(request.title.trim()),
                quoted(request.priority.trim()),
                quoted(request.owner_id.trim()),
                quoted(request.reason.trim()),
                scheduled,
            );
            let reply = self.post("/maintenance", &request.idempotency_key, &body)?;
            let data = data_of(&reply.body)?;
            let outcome = WorkOutcome {
                id: req_text(&data, "id", "work command")?,
                version: req_minor(&data, "version", "work command")?,
                status: req_text(&data, "status", "work command")?,
            };
            let expected_id = format!("maintenance-{}", request.idempotency_key);
            let expected_status = if request.scheduled_at.is_some() {
                "scheduled"
            } else {
                "open"
            };
            if outcome.id != expected_id
                || outcome.version != 1
                || outcome.status != expected_status
            {
                return Err(AssetsError::Unavailable(
                    "work command receipt mismatch".into(),
                ));
            }
            Ok(outcome)
        })
    }

    fn schedule_work<'a>(
        &'a self,
        id: &'a str,
        request: &'a ScheduleRequest,
    ) -> Fut<'a, WorkOutcome> {
        Box::pin(async move {
            if request.owner_id.trim().is_empty() {
                return Err(AssetsError::Invalid("Choose an owner.".into()));
            }
            if request.scheduled_at < 1 {
                return Err(AssetsError::Invalid("Enter a valid scheduled time.".into()));
            }
            let extra = format!(
                ",\"ownerId\":{},\"scheduledAt\":{}",
                quoted(request.owner_id.trim()),
                request.scheduled_at,
            );
            Ok(self.work_post(
                id,
                "schedule",
                "scheduled",
                request.expected_version,
                &request.reason,
                &request.idempotency_key,
                &extra,
            )?)
        })
    }

    fn start_work<'a>(
        &'a self,
        id: &'a str,
        request: &'a WorkChangeRequest,
    ) -> Fut<'a, WorkOutcome> {
        Box::pin(async move {
            Ok(self.work_post(
                id,
                "start",
                "in_progress",
                request.expected_version,
                &request.reason,
                &request.idempotency_key,
                "",
            )?)
        })
    }

    fn block_work<'a>(
        &'a self,
        id: &'a str,
        request: &'a WorkChangeRequest,
    ) -> Fut<'a, WorkOutcome> {
        Box::pin(async move {
            Ok(self.work_post(
                id,
                "block",
                "blocked",
                request.expected_version,
                &request.reason,
                &request.idempotency_key,
                "",
            )?)
        })
    }

    fn resume_work<'a>(
        &'a self,
        id: &'a str,
        request: &'a WorkChangeRequest,
    ) -> Fut<'a, WorkOutcome> {
        Box::pin(async move {
            Ok(self.work_post(
                id,
                "resume",
                "in_progress",
                request.expected_version,
                &request.reason,
                &request.idempotency_key,
                "",
            )?)
        })
    }

    fn complete_work<'a>(
        &'a self,
        id: &'a str,
        request: &'a CompleteRequest,
    ) -> Fut<'a, WorkOutcome> {
        Box::pin(async move {
            if !matches!(
                request.resulting_condition.as_str(),
                "good" | "degraded" | "unsafe"
            ) {
                return Err(AssetsError::Invalid("Choose a resulting condition.".into()));
            }
            if request.evidence.trim().chars().count() < 3
                || request.evidence.trim().chars().count() > 4000
            {
                return Err(AssetsError::Invalid(
                    "Enter completion evidence between 3 and 4000 characters.".into(),
                ));
            }
            let extra = format!(
                ",\"resultingCondition\":{},\"evidence\":{}",
                quoted(request.resulting_condition.trim()),
                quoted(request.evidence.trim()),
            );
            Ok(self.work_post(
                id,
                "complete",
                "completed",
                request.expected_version,
                &request.reason,
                &request.idempotency_key,
                &extra,
            )?)
        })
    }

    fn cancel_work<'a>(
        &'a self,
        id: &'a str,
        request: &'a WorkChangeRequest,
    ) -> Fut<'a, WorkOutcome> {
        Box::pin(async move {
            Ok(self.work_post(
                id,
                "cancel",
                "cancelled",
                request.expected_version,
                &request.reason,
                &request.idempotency_key,
                "",
            )?)
        })
    }

    fn issue_part<'a>(
        &'a self,
        id: &'a str,
        request: &'a IssuePartRequest,
    ) -> Fut<'a, WorkOutcome> {
        Box::pin(async move {
            const MAX_QUANTITY: i64 = 9_007_199_254_740_991;
            if request.warehouse_id.trim().is_empty() {
                return Err(AssetsError::Invalid("Choose a warehouse.".into()));
            }
            if request.product_id.trim().is_empty() {
                return Err(AssetsError::Invalid("Choose a spare part.".into()));
            }
            if !(1..=MAX_QUANTITY).contains(&request.quantity_milli) {
                return Err(AssetsError::Invalid(
                    "Enter a quantity greater than zero.".into(),
                ));
            }
            if !valid_date(request.entry_date.trim()) {
                return Err(AssetsError::Invalid(
                    "Enter a real date in YYYY-MM-DD form.".into(),
                ));
            }
            if request.allocations.len() > 200 {
                return Err(AssetsError::Invalid("Allocate at most 200 lots.".into()));
            }
            for allocation in &request.allocations {
                if allocation.lot_id.trim().is_empty() {
                    return Err(AssetsError::Invalid("Choose a source lot.".into()));
                }
                if !(1..=MAX_QUANTITY).contains(&allocation.quantity_milli) {
                    return Err(AssetsError::Invalid(
                        "Enter a lot quantity greater than zero.".into(),
                    ));
                }
                if allocation.balance_version < 1 {
                    return Err(AssetsError::Invalid(
                        "Refresh to load the current lot balance.".into(),
                    ));
                }
            }
            let allocations = request
                .allocations
                .iter()
                .map(|allocation| {
                    format!(
                        "{{\"lotId\":{},\"quantityMilli\":{},\"balanceVersion\":{}}}",
                        quoted(allocation.lot_id.trim()),
                        allocation.quantity_milli,
                        allocation.balance_version,
                    )
                })
                .collect::<Vec<String>>()
                .join(",");
            let extra = format!(
                ",\"warehouseId\":{},\"productId\":{},\"quantityMilli\":{},\"entryDate\":{},\"allocations\":[{}]",
                quoted(request.warehouse_id.trim()),
                quoted(request.product_id.trim()),
                request.quantity_milli,
                quoted(request.entry_date.trim()),
                allocations,
            );
            Ok(self.work_post(
                id,
                "issue-part",
                "in_progress",
                request.expected_version,
                &request.reason,
                &request.idempotency_key,
                &extra,
            )?)
        })
    }

    fn list_downtime<'a>(&'a self, query: &'a DowntimeQuery) -> Fut<'a, DowntimePage> {
        Box::pin(async move {
            if query.from_ms >= query.to_ms {
                return Err(AssetsError::Invalid(
                    "Choose a downtime window that ends after it starts.".into(),
                ));
            }
            if query.text.chars().count() > 200 {
                return Err(AssetsError::Invalid(
                    "Search text must be 200 characters or fewer.".into(),
                ));
            }
            if !(1..=50).contains(&query.limit) {
                return Err(AssetsError::Invalid(
                    "Choose a page size between 1 and 50.".into(),
                ));
            }
            let cursor_id = match (&query.cursor_ended_at, &query.cursor_id) {
                (None, None) => None,
                (Some(ended_at), Some(id)) => {
                    if id.is_empty() || id.chars().count() > 200 {
                        return Err(AssetsError::Invalid(
                            "Refresh the downtime evidence, then try again.".into(),
                        ));
                    }
                    Some((*ended_at, id.clone()))
                }
                _ => {
                    return Err(AssetsError::Invalid(
                        "Refresh the downtime evidence, then try again.".into(),
                    ));
                }
            };
            let record_id = match &query.record_id {
                None => None,
                Some(id) => {
                    let trimmed = id.trim();
                    if trimmed.is_empty() || trimmed.chars().count() > 200 {
                        return Err(AssetsError::Invalid("Choose a valid work order.".into()));
                    }
                    Some(trimmed.to_owned())
                }
            };
            let mut suffix = format!(
                "/maintenance/downtime-evidence?from={}&to={}&query={}&limit={}",
                query.from_ms,
                query.to_ms,
                escape(query.text.trim()),
                query.limit,
            );
            if let Some((ended_at, id)) = &cursor_id {
                suffix.push_str(&format!(
                    "&cursorEndedAt={}&cursorId={}",
                    ended_at,
                    escape(id)
                ));
            }
            if let Some(record_id) = &record_id {
                suffix.push_str(&format!("&recordId={}", escape(record_id)));
            }
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let rows = data
                .as_array()
                .ok_or_else(|| AssetsError::Unavailable("missing downtime list".into()))?;
            let mut items = rows
                .iter()
                .map(downtime_of)
                .collect::<Result<Vec<DowntimeEvidence>, AssetsError>>()?;
            if items
                .windows(2)
                .any(|pair| (pair[0].ended_at, &pair[0].id) <= (pair[1].ended_at, &pair[1].id))
            {
                return Err(malformed("downtime"));
            }
            if let Some(record_id) = &record_id
                && (items.len() > 1 || items.iter().any(|item| item.id != *record_id))
            {
                return Err(malformed("downtime"));
            }
            let cap = usize::try_from(query.limit).unwrap_or(usize::MAX);
            if items.len() > cap.saturating_add(1) {
                return Err(malformed("downtime"));
            }
            let has_next = items.len() > cap;
            items.truncate(cap);
            Ok(DowntimePage { items, has_next })
        })
    }

    fn list_plans<'a>(&'a self) -> Fut<'a, PlanPage> {
        Box::pin(async move {
            let reply = self.get("/maintenance/plans")?;
            let data = data_of(&reply.body)?;
            let rows = data
                .as_array()
                .ok_or_else(|| AssetsError::Unavailable("missing plan list".into()))?;
            if rows.len() > 300 {
                return Err(malformed("plan"));
            }
            let items = rows
                .iter()
                .map(plan_of)
                .collect::<Result<Vec<Plan>, AssetsError>>()?;
            Ok(PlanPage { items })
        })
    }

    fn get_plan_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<PlanDetailView>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AssetsError::Invalid("plan id is required".into()));
            }
            let suffix = format!("/maintenance/plans?id={}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["MAINTENANCE_PLAN_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let plan = plan_of(row_of(&data, "plan", "plan")?)?;
            if plan.id != id {
                return Err(AssetsError::Unavailable("plan id mismatch".into()));
            }
            let can_write = data
                .get("canWrite")
                .and_then(Value::as_bool)
                .ok_or_else(|| malformed("plan"))?;
            let can_review = data
                .get("canReview")
                .and_then(Value::as_bool)
                .ok_or_else(|| malformed("plan"))?;
            let asset_version = opt_minor(&data, "assetVersion", "plan")?;
            if asset_version.is_some_and(|value| value < 1) {
                return Err(malformed("plan"));
            }
            let people = data
                .get("people")
                .and_then(Value::as_array)
                .ok_or_else(|| AssetsError::Unavailable("missing people list".into()))?
                .iter()
                .map(person_of)
                .collect::<Result<Vec<PersonOption>, AssetsError>>()?;
            let history = data
                .get("history")
                .and_then(Value::as_array)
                .ok_or_else(|| AssetsError::Unavailable("missing history list".into()))?
                .iter()
                .map(plan_event_of)
                .collect::<Result<Vec<PlanEvent>, AssetsError>>()?;
            let occurrences = data
                .get("occurrences")
                .and_then(Value::as_array)
                .ok_or_else(|| AssetsError::Unavailable("missing occurrence list".into()))?
                .iter()
                .map(occurrence_of)
                .collect::<Result<Vec<Occurrence>, AssetsError>>()?;
            if history.len() > 500 || occurrences.len() > 500 {
                return Err(malformed("plan"));
            }
            let actor_id = match data.get("actorId") {
                Some(Value::String(value)) => value.clone(),
                Some(Value::Null) | None => String::new(),
                Some(_) => return Err(malformed("plan")),
            };
            Ok(Some(PlanDetailView {
                plan,
                can_write,
                can_review,
                asset_version,
                people,
                actor_id,
                history,
                occurrences,
            }))
        })
    }

    fn create_plan<'a>(&'a self, request: &'a CreatePlanRequest) -> Fut<'a, PlanOutcome> {
        Box::pin(async move {
            let fields = Self::plan_save_fields(
                &request.asset_id,
                request.asset_version,
                &request.title,
                &request.priority,
                &request.owner_id,
                request.interval_days,
                request.first_due_at,
                &request.time_zone,
                request.lead_days,
                &request.reason,
                &request.idempotency_key,
            )?;
            let body = format!("{{{fields}}}");
            let reply = self.post("/maintenance/plans", &request.idempotency_key, &body)?;
            let data = data_of(&reply.body)?;
            let outcome = Self::plan_outcome_of(&data)?;
            let expected_id = format!("maintenance-plan-{}", request.idempotency_key);
            if outcome.id != expected_id || outcome.version != 1 || outcome.status != "draft" {
                return Err(AssetsError::Unavailable(
                    "plan command receipt mismatch".into(),
                ));
            }
            Ok(outcome)
        })
    }

    fn revise_plan<'a>(
        &'a self,
        id: &'a str,
        request: &'a RevisePlanRequest,
    ) -> Fut<'a, PlanOutcome> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AssetsError::Invalid("plan id is required".into()));
            }
            if request.expected_version < 1 {
                return Err(AssetsError::Invalid(
                    "Refresh to load the current plan version.".into(),
                ));
            }
            let fields = Self::plan_save_fields(
                &request.asset_id,
                request.asset_version,
                &request.title,
                &request.priority,
                &request.owner_id,
                request.interval_days,
                request.first_due_at,
                &request.time_zone,
                request.lead_days,
                &request.reason,
                &request.idempotency_key,
            )?;
            let body = format!(
                "{{\"id\":{},\"expectedVersion\":{},{}}}",
                quoted(id),
                request.expected_version,
                fields,
            );
            let reply = self.post("/maintenance/plans", &request.idempotency_key, &body)?;
            let data = data_of(&reply.body)?;
            let outcome = Self::plan_outcome_of(&data)?;
            if outcome.id != id
                || request.expected_version.checked_add(1) != Some(outcome.version)
                || !matches!(outcome.status.as_str(), "draft" | "paused")
            {
                return Err(AssetsError::Unavailable(
                    "plan command receipt mismatch".into(),
                ));
            }
            Ok(outcome)
        })
    }

    fn activate_plan<'a>(
        &'a self,
        id: &'a str,
        request: &'a PlanChangeRequest,
    ) -> Fut<'a, PlanOutcome> {
        Box::pin(async move { self.plan_action_post(id, "activate", "active", request) })
    }

    fn generate_plan<'a>(
        &'a self,
        id: &'a str,
        request: &'a PlanChangeRequest,
    ) -> Fut<'a, PlanOutcome> {
        Box::pin(async move { self.plan_action_post(id, "generate", "active", request) })
    }

    fn pause_plan<'a>(
        &'a self,
        id: &'a str,
        request: &'a PlanChangeRequest,
    ) -> Fut<'a, PlanOutcome> {
        Box::pin(async move { self.plan_action_post(id, "pause", "paused", request) })
    }

    fn cancel_plan<'a>(
        &'a self,
        id: &'a str,
        request: &'a PlanChangeRequest,
    ) -> Fut<'a, PlanOutcome> {
        Box::pin(async move { self.plan_action_post(id, "cancel", "cancelled", request) })
    }

    fn list_financial<'a>(&'a self) -> Fut<'a, FinancialPage> {
        Box::pin(async move {
            let reply = self.get("/assets/financial-assets")?;
            let data = data_of(&reply.body)?;
            let workspace = row_of(&data, "workspace", "financial workspace")?;
            let prerequisites = row_of(&data, "prerequisites", "prerequisites")?;
            if !self.fin_read_company_ok(workspace, prerequisites) {
                return Err(AssetsError::Unavailable(
                    "financial workspace company mismatch".into(),
                ));
            }
            financial_page_of(workspace, prerequisites)
        })
    }

    fn get_financial_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<FinancialDetailView>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AssetsError::Invalid(
                    "financial asset id is required".into(),
                ));
            }
            let suffix = format!("/assets/financial-assets/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["ASSET_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let workspace = row_of(&data, "workspace", "financial workspace")?;
            let prerequisites = row_of(&data, "prerequisites", "prerequisites")?;
            if !self.fin_read_company_ok(workspace, prerequisites) {
                return Err(AssetsError::Unavailable(
                    "financial workspace company mismatch".into(),
                ));
            }
            let view = financial_detail_view_of(workspace, prerequisites)?;
            if view.detail.id != id {
                return Err(AssetsError::Unavailable(
                    "financial asset id mismatch".into(),
                ));
            }
            Ok(Some(view))
        })
    }

    fn create_financial<'a>(
        &'a self,
        request: &'a FinancialCreateRequest,
    ) -> Fut<'a, FinancialAssetOutcome> {
        Box::pin(async move { self.create_financial_post(request) })
    }

    fn edit_financial<'a>(
        &'a self,
        id: &'a str,
        request: &'a FinancialEditRequest,
    ) -> Fut<'a, FinancialAssetOutcome> {
        Box::pin(async move { self.edit_financial_post(id, request) })
    }

    fn cancel_financial<'a>(
        &'a self,
        id: &'a str,
        request: &'a FinancialDecisionRequest,
    ) -> Fut<'a, FinancialCancelOutcome> {
        Box::pin(async move { self.cancel_financial_post(id, request) })
    }

    fn recognize_financial<'a>(
        &'a self,
        id: &'a str,
        request: &'a FinancialRecognizeRequest,
    ) -> Fut<'a, FinancialRecognizeOutcome> {
        Box::pin(async move { self.recognize_financial_post(id, request) })
    }

    fn depreciate_financial<'a>(
        &'a self,
        id: &'a str,
        request: &'a FinancialDepreciateRequest,
    ) -> Fut<'a, FinancialDepreciateOutcome> {
        Box::pin(async move { self.depreciate_financial_post(id, request) })
    }

    fn prepare_financial_disposal<'a>(
        &'a self,
        id: &'a str,
        request: &'a FinancialDisposalRequest,
    ) -> Fut<'a, FinancialPrepareOutcome> {
        Box::pin(async move { self.prepare_financial_disposal_post(id, request) })
    }

    fn decide_financial_disposal<'a>(
        &'a self,
        id: &'a str,
        post: bool,
        request: &'a FinancialDecideRequest,
    ) -> Fut<'a, FinancialDecideOutcome> {
        Box::pin(async move { self.decide_financial_disposal_post(id, post, request) })
    }

    fn create_financial_chart<'a>(
        &'a self,
        request: &'a FinancialChartRequest,
    ) -> Fut<'a, FinancialChartOutcome> {
        Box::pin(async move { self.create_financial_chart_post(request) })
    }

    fn create_financial_account<'a>(
        &'a self,
        request: &'a FinancialAccountRequest,
    ) -> Fut<'a, FinancialAccountOutcome> {
        Box::pin(async move { self.create_financial_account_post(request) })
    }

    fn create_financial_period<'a>(
        &'a self,
        request: &'a FinancialPeriodRequest,
    ) -> Fut<'a, FinancialPeriodOutcome> {
        Box::pin(async move { self.create_financial_period_post(request) })
    }

    fn confirm_financial_rate<'a>(
        &'a self,
        request: &'a FinancialRateRequest,
    ) -> Fut<'a, FinancialRateOutcome> {
        Box::pin(async move { self.confirm_financial_rate_post(request) })
    }

    fn docs_upload_ok(&self) -> bool {
        self.upload_transport.is_some()
    }

    fn doc_content_url(&self, link_id: &str) -> Option<String> {
        let link_id = link_id.trim();
        if self.slug.is_empty()
            || link_id.is_empty()
            || link_id.encode_utf16().count() > 200
            || link_id.chars().any(char::is_control)
        {
            return None;
        }
        Some(format!(
            "{}/api/v1/holdings/{}/attachment-links/{}/content?variant=original",
            self.base,
            escape(&self.slug),
            escape(link_id)
        ))
    }

    fn list_docs<'a>(&'a self, query: &'a DocQuery) -> Fut<'a, Option<Vec<DocSet>>> {
        Box::pin(async move {
            if query.target_type.trim().is_empty()
                || query.target_id.trim().is_empty()
                || query.purpose.trim().is_empty()
            {
                return Err(AssetsError::Invalid("document target is required".into()));
            }
            let suffix = format!(
                "/attachment-sets?targetType={}&targetId={}&purposeKey={}&componentKind=record",
                escape(&query.target_type),
                escape(&query.target_id),
                escape(&query.purpose)
            );
            let Some(reply) = self.get_opt(&suffix, &["ATTACHMENTS_DISABLED"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let rows = data
                .as_array()
                .ok_or_else(|| AssetsError::Unavailable("missing document sets".into()))?;
            let mut sets = rows
                .iter()
                .map(doc_set_of)
                .collect::<Result<Vec<DocSet>, AssetsError>>()?;
            for set in &sets {
                if set.target_type != query.target_type
                    || set.target_id != query.target_id
                    || set.purpose != query.purpose
                {
                    return Err(AssetsError::Unavailable("document set mismatch".into()));
                }
            }
            sets.sort_by(|a, b| b.version.cmp(&a.version));
            Ok(Some(sets))
        })
    }

    fn create_doc_set<'a>(&'a self, request: &'a DocCreate) -> Fut<'a, DocSet> {
        Box::pin(async move {
            if request.target_id.trim().is_empty()
                || request.purpose.trim().is_empty()
                || request.version < 1
            {
                return Err(AssetsError::Invalid(
                    "Refresh to load the current record version.".into(),
                ));
            }
            if !valid_command_key(&request.key) {
                return Err(AssetsError::Invalid(
                    "Retry the submitted document set first, or refresh the record to start again."
                        .into(),
                ));
            }
            let body = format!(
                "{{\"targetType\":{},\"targetId\":{},\"componentKind\":\"record\",\"purposeKey\":{},\"expectedTargetVersion\":{}}}",
                quoted(&request.target_type),
                quoted(&request.target_id),
                quoted(&request.purpose),
                request.version
            );
            let reply = self.doc_post("/attachment-sets", &request.key, &body)?;
            let data = data_of(&reply.body)?;
            let set = doc_set_of(&data)?;
            if set.target_type != request.target_type
                || set.target_id != request.target_id
                || set.purpose != request.purpose
                || set.version != request.version
            {
                return Err(AssetsError::Unavailable("document set mismatch".into()));
            }
            Ok(set)
        })
    }

    fn reserve_doc<'a>(&'a self, request: &'a DocReserve) -> Fut<'a, DocUpload> {
        Box::pin(async move {
            if request.set_id.trim().is_empty() {
                return Err(AssetsError::Invalid("document set is required".into()));
            }
            if let Some(message) =
                doc_file_error(&request.filename, Some(&request.media), request.bytes)
            {
                return Err(AssetsError::Invalid(message.to_owned()));
            }
            if doc_media(&request.filename, Some(&request.media))
                != Some(request.media.trim())
            {
                return Err(AssetsError::Invalid(
                    "Attach a JPEG, PNG, WebP, HEIC, HEIF, or PDF file.".into(),
                ));
            }
            if request
                .caption
                .as_deref()
                .is_some_and(|value| value.chars().count() > 500)
            {
                return Err(AssetsError::Invalid(
                    "Caption must be 500 characters or fewer.".into(),
                ));
            }
            if !valid_command_key(&request.key) {
                return Err(AssetsError::Invalid(
                    "Retry the submitted upload first, or refresh the record to start again."
                        .into(),
                ));
            }
            let caption = match &request.caption {
                Some(value) if !value.trim().is_empty() => {
                    format!(",\"caption\":{}", quoted(value.trim()))
                }
                _ => String::new(),
            };
            let body = format!(
                "{{\"filename\":{},\"mediaType\":{},\"bytes\":{}{}}}",
                quoted(&request.filename),
                quoted(request.media.trim()),
                request.bytes,
                caption
            );
            let suffix = format!("/attachment-sets/{}/files", escape(&request.set_id));
            let reply = self.doc_post(&suffix, &request.key, &body)?;
            let data = data_of(&reply.body)?;
            let intent_id = req_text(&data, "uploadIntentId", "document upload")?;
            let link_id = req_text(&data, "attachmentLinkId", "document upload")?;
            let url = req_text(&data, "uploadUrl", "document upload")?;
            if intent_id.is_empty() || link_id.is_empty() || url.is_empty() {
                return Err(malformed("document upload"));
            }
            Ok(DocUpload {
                set_id: request.set_id.clone(),
                intent_id,
                link_id,
                url,
                expires_at: doc_opt_num(&data, "expiresAt")?.unwrap_or(0),
            })
        })
    }

    fn upload_doc<'a>(
        &'a self,
        request: &'a DocUpload,
        media: &'a str,
        bytes: &'a [u8],
    ) -> Fut<'a, String> {
        Box::pin(async move {
            let url = self.doc_upload_url(&request.set_id, request).map_err(|_| {
                AssetsError::Invalid(
                    "Retry the submitted upload first, or refresh the record to start again."
                        .into(),
                )
            })?;
            let reply = self.doc_put(&url, media.trim(), bytes)?;
            let data = data_of(&reply.body)?;
            let link_id = req_text(&data, "attachmentLinkId", "document upload")?;
            let status = req_text(&data, "status", "document upload")?;
            if link_id != request.link_id || status != "scan_pending" {
                return Err(malformed("document upload"));
            }
            Ok(link_id)
        })
    }

    fn bind_docs<'a>(&'a self, request: &'a DocBind) -> Fut<'a, DocBindOutcome> {
        Box::pin(async move {
            if request.set_id.trim().is_empty() || request.version < 1 {
                return Err(AssetsError::Invalid(
                    "Refresh to load the current record version.".into(),
                ));
            }
            if !valid_command_key(&request.key) {
                return Err(AssetsError::Invalid(
                    "Retry the submitted binding first, or refresh the record to start again."
                        .into(),
                ));
            }
            let body = format!("{{\"expectedTargetVersion\":{}}}", request.version);
            let suffix = format!("/attachment-sets/{}/bind", escape(&request.set_id));
            let reply = self.doc_post(&suffix, &request.key, &body)?;
            let data = data_of(&reply.body)?;
            let set_id = req_text(&data, "setId", "document bind")?;
            let version = req_minor(&data, "version", "document bind")?;
            let manifest = data
                .get("manifest")
                .and_then(Value::as_array)
                .ok_or_else(|| malformed("document bind"))?;
            if set_id != request.set_id || version < 1 || manifest.is_empty() {
                return Err(malformed("document bind"));
            }
            let mut links = Vec::new();
            for row in manifest {
                let link_id = req_text(row, "linkId", "document bind")?;
                if link_id.is_empty() {
                    return Err(malformed("document bind"));
                }
                links.push(link_id);
            }
            Ok(DocBindOutcome {
                set_id,
                version,
                links,
            })
        })
    }

    fn doc_status<'a>(&'a self, link_id: &'a str) -> Fut<'a, DocStatus> {
        Box::pin(async move {
            if link_id.trim().is_empty() {
                return Err(AssetsError::Invalid("document link is required".into()));
            }
            let suffix = format!("/attachment-links/{}/status", escape(link_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            doc_status_of(&data, link_id)
        })
    }

    fn withdraw_doc<'a>(&'a self, request: &'a DocWithdraw) -> Fut<'a, DocStatus> {
        Box::pin(async move {
            if request.link_id.trim().is_empty() {
                return Err(AssetsError::Invalid("document link is required".into()));
            }
            let reason = request.reason.trim();
            if !(3..=2000).contains(&reason.chars().count()) {
                return Err(AssetsError::Invalid(
                    "Enter a reason between 3 and 2000 characters.".into(),
                ));
            }
            if !valid_command_key(&request.key) {
                return Err(AssetsError::Invalid(
                    "Retry the submitted withdrawal first, or choose the file again.".into(),
                ));
            }
            let body = format!("{{\"reason\":{}}}", quoted(reason));
            let suffix = format!(
                "/attachment-links/{}/withdraw",
                escape(&request.link_id)
            );
            let reply = self.doc_post(&suffix, &request.key, &body)?;
            let data = data_of(&reply.body)?;
            let status = doc_status_of(&data, &request.link_id)?;
            if status.link_state != "withdrawn" || status.withdrawn_at.is_none() {
                return Err(AssetsError::Unavailable(
                    "document withdrawal receipt mismatch".into(),
                ));
            }
            Ok(status)
        })
    }
}

#[cfg(test)]
mod downtime_tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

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

    #[derive(Clone)]
    struct Fake {
        status: u16,
        body: String,
        calls: Arc<Mutex<Vec<String>>>,
    }

    impl Fake {
        fn new(status: u16, body: &str) -> Self {
            Self {
                status,
                body: body.to_owned(),
                calls: Arc::new(Mutex::new(Vec::new())),
            }
        }

        fn urls(&self) -> Vec<String> {
            self.calls.lock().expect("calls lock").clone()
        }
    }

    impl Transport for Fake {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("calls lock").push(url.to_owned());
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("post is not used by downtime reads".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by downtime reads".to_owned())
        }
    }

    struct HeadRec {
        seen: Arc<Mutex<Vec<Vec<(String, String)>>>>,
    }

    impl Transport for HeadRec {
        fn get(
            &self,
            _url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.seen.lock().expect("seen lock").push(headers.to_vec());
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }

        fn post(
            &self,
            _url: &str,
            headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.seen.lock().expect("seen lock").push(headers.to_vec());
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used".to_owned())
        }
    }

    fn head_count(headers: &[(String, String)], name: &str) -> usize {
        headers
            .iter()
            .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .count()
    }

    fn head<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn http_context_user_stamp_reaches_post_and_headers_once() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let context = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None)
            .expect("context")
            .with_module("assets")
            .with_destination("assets")
            .with_proof("proof-1");
        let port = HttpAssetsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ],
            HeadRec { seen: seen.clone() },
        )
        .with_context(context)
        .with_context_user("u-1");
        port.post("/assets", "idem-1", "{}").expect("post");
        let sent = seen.lock().expect("seen lock");
        assert_eq!(sent.len(), 1);
        assert_eq!(head_count(&sent[0], "x-erpx-context-user"), 1);
        assert_eq!(head(&sent[0], "x-erpx-context-user"), Some("u-1"));
        assert_eq!(head(&sent[0], "x-erpx-context-company"), Some("co1"));
        assert_eq!(head(&sent[0], "x-erpx-context-module"), Some("assets"));
        assert_eq!(head(&sent[0], "x-erpx-context-proof"), Some("proof-1"));
        drop(sent);
        let port = HttpAssetsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            HeadRec {
                seen: Arc::new(Mutex::new(Vec::new())),
            },
        )
        .with_context(Context::new("co1", "asg1", 7, 3, None, None).expect("context"))
        .with_context_user("u-1");
        let sent = port.send_headers();
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 1);
        assert_eq!(head(&sent, "x-erpx-context-user"), Some("u-1"));
        let port = HttpAssetsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-context-company".to_owned(), "stale-co".to_owned()),
                ("x-erpx-workspace-branch".to_owned(), "stale-branch".to_owned()),
                (
                    "x-erpx-workspace-department".to_owned(),
                    "stale-department".to_owned(),
                ),
                ("x-erpx-context-module".to_owned(), "stale-module".to_owned()),
                (
                    "x-erpx-context-destination".to_owned(),
                    "stale-destination".to_owned(),
                ),
                ("x-erpx-context-proof".to_owned(), "stale-proof".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
                ("X-Erpx-Context-User".to_owned(), "stale-user-2".to_owned()),
            ],
            HeadRec {
                seen: Arc::new(Mutex::new(Vec::new())),
            },
        )
        .with_context(Context::new("co1", "asg1", 7, 3, None, None).expect("context"))
        .with_context_user("");
        let sent = port.send_headers();
        assert_eq!(head(&sent, "x-erpx-context-company"), Some("co1"));
        assert_eq!(head(&sent, "x-erpx-workspace-branch"), None);
        assert_eq!(head(&sent, "x-erpx-workspace-department"), None);
        assert_eq!(head(&sent, "x-erpx-context-module"), None);
        assert_eq!(head(&sent, "x-erpx-context-destination"), None);
        assert_eq!(head(&sent, "x-erpx-context-proof"), None);
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 0);
        assert_eq!(head(&sent, "x-erpx-context-user"), None);
    }

    #[test]
    fn http_context_user_stamp_reaches_assets_get_and_post_once() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let context = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None)
            .expect("context")
            .with_module("assets")
            .with_destination("assets")
            .with_proof("proof-1");
        let port = HttpAssetsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ],
            HeadRec { seen: seen.clone() },
        )
        .with_context(context)
        .with_context_user("u-1");
        port.get("/assets").expect("get");
        port.post("/assets", "idem-2", "{}").expect("post");
        let sent = seen.lock().expect("seen lock");
        assert_eq!(sent.len(), 2);
        for headers in sent.iter() {
            assert_eq!(head_count(headers, "x-erpx-context-user"), 1);
            assert_eq!(head(headers, "x-erpx-context-user"), Some("u-1"));
            assert_eq!(head(headers, "x-erpx-context-company"), Some("co1"));
            assert_eq!(head(headers, "x-erpx-context-module"), Some("assets"));
            assert_eq!(head(headers, "x-erpx-context-destination"), Some("assets"));
            assert_eq!(head(headers, "x-erpx-context-proof"), Some("proof-1"));
        }
    }

    #[test]
    fn http_stale_idempotency_and_content_type_stripped_from_assets_post_and_financial_post() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let port = HttpAssetsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                ("idempotency-key".to_owned(), "stale-key-0001".to_owned()),
                ("IDEMPOTENCY-KEY".to_owned(), "stale-key-0002".to_owned()),
                ("Content-Type".to_owned(), "text/plain".to_owned()),
            ],
            HeadRec {
                seen: seen.clone(),
            },
        );
        port.post(
            "/assets",
            "assets-place-0123456789abcdef0123456789abcdef",
            "{}",
        )
        .expect("post");
        port.financial_post(
            "/assets/financial-assets",
            "assets-financial-0123456789abcdef0123456789abcdef",
            "{}",
        )
        .expect("financial post");
        let sent = seen.lock().expect("seen lock");
        assert_eq!(sent.len(), 2);
        assert_eq!(head_count(&sent[0], "idempotency-key"), 1);
        assert_eq!(
            head(&sent[0], "idempotency-key"),
            Some("assets-place-0123456789abcdef0123456789abcdef")
        );
        assert_eq!(head_count(&sent[0], "content-type"), 1);
        assert_eq!(head(&sent[0], "content-type"), Some("application/json"));
        assert_eq!(head_count(&sent[1], "idempotency-key"), 1);
        assert_eq!(
            head(&sent[1], "idempotency-key"),
            Some("assets-financial-0123456789abcdef0123456789abcdef")
        );
        assert_eq!(head_count(&sent[1], "content-type"), 1);
        assert_eq!(head(&sent[1], "content-type"), Some("application/json"));
    }

    #[test]
    fn http_stale_context_record_stripped_from_assets_get_and_post() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let context = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None)
            .expect("context")
            .with_module("assets")
            .with_destination("assets")
            .with_proof("proof-1");
        let port = HttpAssetsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                ("authorization".to_owned(), "Bearer token".to_owned()),
                (
                    "x-erpx-context-record".to_owned(),
                    "stale-record".to_owned(),
                ),
                (
                    "X-Erpx-Context-Record".to_owned(),
                    "stale-record-2".to_owned(),
                ),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
                ("x-erpx-context-company".to_owned(), "stale-co".to_owned()),
            ],
            HeadRec { seen: seen.clone() },
        )
        .with_context(context)
        .with_context_user("u-1");
        port.get("/assets").expect("get");
        port.post("/assets", "idem-record", "{}").expect("post");
        let sent = seen.lock().expect("seen lock");
        assert_eq!(sent.len(), 2);
        for headers in sent.iter() {
            assert_eq!(head_count(headers, "x-erpx-context-record"), 0);
            assert_eq!(head(headers, "x-erpx-context-record"), None);
            assert_eq!(head_count(headers, "x-erpx-context-user"), 1);
            assert_eq!(head(headers, "x-erpx-context-user"), Some("u-1"));
            assert_eq!(head(headers, "x-erpx-context-company"), Some("co1"));
            assert_eq!(head(headers, "x-erpx-context-module"), Some("assets"));
            assert_eq!(head(headers, "authorization"), Some("Bearer token"));
        }
        drop(sent);
        let port = HttpAssetsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                (
                    "x-erpx-context-record".to_owned(),
                    "stale-record".to_owned(),
                ),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ],
            HeadRec {
                seen: Arc::new(Mutex::new(Vec::new())),
            },
        );
        let sent = port.send_headers();
        assert_eq!(head_count(&sent, "x-erpx-context-record"), 0);
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 0);
        assert_eq!(head(&sent, "x-erpx-context-company"), None);
    }

    #[test]
    fn http_context_user_rejected_second_stamp_clears_prior_actor() {
        let port = HttpAssetsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                ("authorization".to_owned(), "Bearer token".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ],
            HeadRec {
                seen: Arc::new(Mutex::new(Vec::new())),
            },
        )
        .with_context(Context::new("co1", "asg1", 7, 3, None, None).expect("context"))
        .with_context_user("u-1");
        let sent = port.send_headers();
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 1);
        assert_eq!(head(&sent, "x-erpx-context-user"), Some("u-1"));
        let port = port.with_context_user("");
        let sent = port.send_headers();
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 0);
        assert_eq!(head(&sent, "x-erpx-context-user"), None);
        assert_eq!(head(&sent, "x-erpx-context-company"), Some("co1"));
        assert_eq!(head(&sent, "authorization"), Some("Bearer token"));
        let port = port.with_context_user("u-2");
        let sent = port.send_headers();
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 1);
        assert_eq!(head(&sent, "x-erpx-context-user"), Some("u-2"));
        let port = port.with_context_user("bäd");
        let sent = port.send_headers();
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 0);
        assert_eq!(head(&sent, "x-erpx-context-user"), None);
        assert_eq!(head(&sent, "x-erpx-context-company"), Some("co1"));
        assert_eq!(head(&sent, "authorization"), Some("Bearer token"));
        let port = port.with_context_user("u-3");
        let sent = port.send_headers();
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 1);
        assert_eq!(head(&sent, "x-erpx-context-user"), Some("u-3"));
        let port = port.with_context_user("a".repeat(257));
        let sent = port.send_headers();
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 0);
        assert_eq!(head(&sent, "x-erpx-context-user"), None);
        assert_eq!(head(&sent, "x-erpx-context-company"), Some("co1"));
        assert_eq!(head(&sent, "authorization"), Some("Bearer token"));
    }

    #[test]
    fn scope_stamp_tracks_slug_company_assignment_branch_actor_and_proof() {
        fn build(
            slug: &str,
            company: &str,
            assignment: &str,
            branch: Option<String>,
            user: Option<&str>,
            proof: bool,
        ) -> HttpAssetsPort<HeadRec> {
            let mut context =
                Context::new(company, assignment, 7, 3, branch, None).expect("context");
            if proof {
                context = context.with_proof("proof-1");
            }
            let port = HttpAssetsPort::new(
                "http://127.0.0.1:4100",
                slug,
                Vec::new(),
                HeadRec {
                    seen: Arc::new(Mutex::new(Vec::new())),
                },
            )
            .with_context(context);
            match user {
                Some(user) => port.with_context_user(user),
                None => port,
            }
        }
        let base = build(
            "acme",
            "co1",
            "asg1",
            Some("bkk".to_owned()),
            Some("u-1"),
            false,
        );
        assert_eq!(
            base.scope_stamp(),
            build(
                "acme",
                "co1",
                "asg1",
                Some("bkk".to_owned()),
                Some("u-1"),
                false,
            )
            .scope_stamp()
        );
        for variant in [
            build(
                "northstar",
                "co1",
                "asg1",
                Some("bkk".to_owned()),
                Some("u-1"),
                false,
            ),
            build(
                "acme",
                "co2",
                "asg1",
                Some("bkk".to_owned()),
                Some("u-1"),
                false,
            ),
            build(
                "acme",
                "co1",
                "asg2",
                Some("bkk".to_owned()),
                Some("u-1"),
                false,
            ),
            build("acme", "co1", "asg1", None, Some("u-1"), false),
            build(
                "acme",
                "co1",
                "asg1",
                Some("bkk".to_owned()),
                Some("u-2"),
                false,
            ),
            build(
                "acme",
                "co1",
                "asg1",
                Some("bkk".to_owned()),
                None,
                false,
            ),
            build(
                "acme",
                "co1",
                "asg1",
                Some("bkk".to_owned()),
                Some("u-1"),
                true,
            ),
        ] {
            assert_ne!(base.scope_stamp(), variant.scope_stamp());
        }
        let plain = HttpAssetsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            HeadRec {
                seen: Arc::new(Mutex::new(Vec::new())),
            },
        );
        assert_eq!(plain.scope_stamp(), "8:4:acme;||0|");
        assert_ne!(plain.scope_stamp(), base.scope_stamp());
    }

    #[test]
    fn plain_requested_company_changes_scope_stamp() {
        fn plain(selector: Option<&str>) -> HttpAssetsPort<HeadRec> {
            let mut headers =
                vec![("authorization".to_owned(), "Bearer secret-token".to_owned())];
            if let Some(value) = selector {
                headers.push(("x-erpx-requested-company".to_owned(), value.to_owned()));
            }
            HttpAssetsPort::new(
                "http://127.0.0.1:4100",
                "acme",
                headers,
                HeadRec {
                    seen: Arc::new(Mutex::new(Vec::new())),
                },
            )
        }
        let missing = plain(None).scope_stamp();
        let first = plain(Some("co-a")).scope_stamp();
        let second = plain(Some("co-b")).scope_stamp();
        assert_eq!(missing, "8:4:acme;||0|");
        assert_eq!(first, "8:4:acme;||1|4:co-a;");
        assert_eq!(second, "8:4:acme;||1|4:co-b;");
        assert_ne!(missing, first);
        assert_ne!(first, second);
        assert_eq!(plain(Some("")).scope_stamp(), "8:4:acme;||1|0:;");
        assert_ne!(missing, plain(Some("")).scope_stamp());
        assert_ne!(missing, plain(Some("0|")).scope_stamp());
        assert_ne!(first, plain(Some("4:co-a;")).scope_stamp());
        assert!(!first.contains("secret-token"));
        let crafted = HttpAssetsPort::new(
            "http://127.0.0.1:4100",
            "8:4:acme;||0|",
            Vec::new(),
            HeadRec {
                seen: Arc::new(Mutex::new(Vec::new())),
            },
        );
        assert_ne!(missing, crafted.scope_stamp());
    }

    #[test]
    fn scope_stamp_guard_discards_pending_success_and_error_replies() {
        let old = port(Fake::new(
            500,
            "{\"error\":{\"code\":\"INTERNAL\",\"message\":\"co1-only asset detail\"}}",
        ));
        let started = old.scope_stamp();
        let reply = run(old.list_assets());
        assert_eq!(
            reply.unwrap_err().to_string(),
            "unavailable: co1-only asset detail"
        );
        let switched = port(Fake::new(
            200,
            "{\"data\":{\"items\":[],\"nextCursor\":null,\"hasMore\":false}}",
        ))
        .with_context_user("u-2");
        assert_ne!(started, switched.scope_stamp());
        let guarded = started == switched.scope_stamp();
        assert!(!guarded);
        let current = run(switched.list_assets()).expect("current scope read");
        assert!(current.items.is_empty());
    }

    fn port(fake: Fake) -> HttpAssetsPort<Fake> {
        let context =
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context");
        HttpAssetsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            fake,
        )
        .with_context(context)
    }

    fn query() -> DowntimeQuery {
        DowntimeQuery {
            from_ms: 1000,
            to_ms: 2000,
            text: "Bearing seal".to_owned(),
            limit: 2,
            cursor_ended_at: Some(9000),
            cursor_id: Some("w9".to_owned()),
            record_id: None,
        }
    }

    fn row(id: &str, started: i64, ended: i64) -> String {
        format!(
            "{{\"id\":\"{id}\",\"version\":\"3\",\"status\":\"completed\",\"title\":\"Fix {id}\",\"asset_code\":\"AST-1\",\"asset_name\":\"Pump\",\"downtime_started_at\":\"{started}\",\"downtime_ended_at\":\"{ended}\"}}"
        )
    }

    #[test]
    fn downtime_request_shape_and_probe_trim() {
        let body = format!(
            "{{\"data\":[{},{} ,{}],\"context\":{{}}}}",
            row("w3", 1000, 9000),
            row("w2", 2000, 8000),
            row("w1", 3000, 7000)
        );
        let fake = Fake::new(200, &body);
        let calls = fake.calls.clone();
        let page = run(port(fake).list_downtime(&query())).expect("downtime page");
        assert_eq!(page.items.len(), 2);
        assert!(page.has_next);
        assert_eq!(page.items[0].id, "w3");
        assert_eq!(page.items[0].started_at, 1000);
        assert_eq!(page.items[0].ended_at, 9000);
        let urls = calls.lock().expect("calls lock").clone();
        assert_eq!(
            urls,
            vec![
                "http://127.0.0.1:4100/api/v1/holdings/acme/maintenance/downtime-evidence?from=1000&to=2000&query=Bearing%20seal&limit=2&cursorEndedAt=9000&cursorId=w9"
                    .to_owned()
            ]
        );
    }

    #[test]
    fn downtime_validation_rejects_before_send() {
        let mut bad_limit = query();
        bad_limit.limit = 0;
        let mut big_limit = query();
        big_limit.limit = 51;
        let mut bad_window = query();
        bad_window.to_ms = bad_window.from_ms;
        let mut long_text = query();
        long_text.text = "x".repeat(201);
        let mut half_cursor = query();
        half_cursor.cursor_id = None;
        for request in [bad_limit, big_limit, bad_window, long_text, half_cursor] {
            let fake = Fake::new(200, r#"{"data":[],"context":{}}"#);
            let err = run(port(fake.clone()).list_downtime(&request))
                .expect_err("invalid downtime query");
            assert!(matches!(err, AssetsError::Invalid(_)));
            assert!(fake.urls().is_empty());
        }
    }

    #[test]
    fn downtime_forbidden_maps_to_forbidden() {
        let fake = Fake::new(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
        );
        let err = run(port(fake).list_downtime(&query())).expect_err("denied downtime");
        assert_eq!(err, AssetsError::Forbidden);
    }

    #[test]
    fn downtime_record_id_reads_single_row() {
        let body = format!("{{\"data\":[{}],\"context\":{{}}}}", row("w7", 1000, 5000));
        let fake = Fake::new(200, &body);
        let calls = fake.calls.clone();
        let mut request = query();
        request.record_id = Some("w7".to_owned());
        request.cursor_ended_at = None;
        request.cursor_id = None;
        let page = run(port(fake).list_downtime(&request)).expect("single downtime");
        assert_eq!(page.items.len(), 1);
        assert!(!page.has_next);
        let urls = calls.lock().expect("calls lock").clone();
        assert!(urls[0].ends_with("&recordId=w7"));
    }

    #[test]
    fn downtime_record_id_mismatch_and_blank_fail_closed() {
        let body = format!("{{\"data\":[{}],\"context\":{{}}}}", row("w7", 1000, 5000));
        let mut request = query();
        request.record_id = Some("w9".to_owned());
        request.cursor_ended_at = None;
        request.cursor_id = None;
        let err = run(port(Fake::new(200, &body)).list_downtime(&request))
            .expect_err("mismatched downtime record");
        assert!(matches!(err, AssetsError::Unavailable(_)));
        let mut blank = query();
        blank.record_id = Some("   ".to_owned());
        blank.cursor_ended_at = None;
        blank.cursor_id = None;
        let fake = Fake::new(200, r#"{"data":[],"context":{}}"#);
        let err = run(port(fake.clone()).list_downtime(&blank)).expect_err("blank record id");
        assert!(matches!(err, AssetsError::Invalid(_)));
        assert!(fake.urls().is_empty());
    }

    #[test]
    fn downtime_unordered_or_duplicate_page_fails_closed() {
        let cases = [
            format!(
                "{{\"data\":[{},{}],\"context\":{{}}}}",
                row("w1", 1000, 7000),
                row("w2", 1000, 8000)
            ),
            format!(
                "{{\"data\":[{},{}],\"context\":{{}}}}",
                row("w2", 1000, 9000),
                row("w9", 1000, 9000)
            ),
            format!(
                "{{\"data\":[{},{}],\"context\":{{}}}}",
                row("w9", 1000, 9000),
                row("w9", 1000, 9000)
            ),
            format!(
                "{{\"data\":[{},{},{}],\"context\":{{}}}}",
                row("w3", 1000, 9000),
                row("w2", 1000, 8000),
                row("w4", 1000, 8500)
            ),
        ];
        for body in cases {
            let err = run(port(Fake::new(200, &body)).list_downtime(&query()))
                .expect_err("unordered or duplicate downtime page");
            assert!(matches!(err, AssetsError::Unavailable(_)));
        }
        let body = format!(
            "{{\"data\":[{},{}],\"context\":{{}}}}",
            row("w9", 1000, 9000),
            row("w2", 1000, 9000)
        );
        let page = run(port(Fake::new(200, &body)).list_downtime(&query()))
            .expect("tie broken by descending id");
        assert_eq!(page.items.len(), 2);
        assert!(!page.has_next);
    }

    #[test]
    fn downtime_malformed_status_fails_closed() {
        let body = r#"{"data":[{"id":"w1","version":"1","status":"open","title":"Fix","asset_code":"A","asset_name":"Pump","downtime_started_at":"1000","downtime_ended_at":"2000"}],"context":{}}"#;
        let fake = Fake::new(200, body);
        let err = run(port(fake).list_downtime(&query())).expect_err("malformed downtime");
        assert!(matches!(err, AssetsError::Unavailable(_)));
    }

    #[test]
    fn work_detail_parses_blocked_history_for_reason_display() {
        let body = r#"{"data":{"work":{"id":"w1","title":"Fix pump","asset_id":"ast1","asset_code":"AST-1","asset_name":"Pump","priority":"high","status":"blocked","owner_id":"u2","scheduled_at":null,"blocked_reason":"Waiting on seal","version":3,"owner_name":"Sam","owner_eligible":1,"can_review":0},"canCreate":true,"people":[],"assets":[],"history":[{"action":"start","actor_id":"u2","reason":"Started","status":"in_progress","version":2},{"action":"block","actor_id":"u2","reason":"Waiting on seal","status":"blocked","version":3}],"spares":{"stock":[],"lots":[]},"consumptions":[]},"context":{"userId":"u2"}}"#;
        let fake = Fake::new(200, body);
        let calls = fake.calls.clone();
        let detail = run(port(fake).get_work_detail("w1"))
            .expect("work detail")
            .expect("work present");
        assert_eq!(detail.work.id, "w1");
        assert_eq!(detail.work.state, "blocked");
        assert_eq!(detail.history.len(), 2);
        assert_eq!(detail.history[1].action, "block");
        assert_eq!(detail.history[1].reason, "Waiting on seal");
        assert_eq!(detail.actor_id, "u2");
        assert!(detail.work.owner_eligible);
        assert!(!detail.work.can_review);
        let urls = calls.lock().expect("calls lock").clone();
        assert_eq!(
            urls,
            vec![
                "http://127.0.0.1:4100/api/v1/holdings/acme/maintenance?id=w1".to_owned()
            ]
        );
    }

    #[test]
    fn work_detail_rejects_unordered_or_duplicate_history_versions() {
        let shuffled = r#"{"data":{"work":{"id":"w1","title":"Fix pump","asset_id":"ast1","asset_code":"AST-1","asset_name":"Pump","priority":"high","status":"blocked","owner_id":"u2","scheduled_at":null,"blocked_reason":"Waiting on seal","version":3,"owner_name":"Sam","owner_eligible":1,"can_review":0},"canCreate":true,"people":[],"assets":[],"history":[{"action":"block","actor_id":"u2","reason":"Waiting on seal","status":"blocked","version":3},{"action":"start","actor_id":"u2","reason":"Started","status":"in_progress","version":2}],"spares":{"stock":[],"lots":[]},"consumptions":[]},"context":{"userId":"u2"}}"#;
        let err = run(port(Fake::new(200, shuffled)).get_work_detail("w1"))
            .expect_err("shuffled history");
        assert!(matches!(err, AssetsError::Unavailable(_)));
        let duplicate = r#"{"data":{"work":{"id":"w1","title":"Fix pump","asset_id":"ast1","asset_code":"AST-1","asset_name":"Pump","priority":"high","status":"blocked","owner_id":"u2","scheduled_at":null,"blocked_reason":"Waiting on seal","version":3,"owner_name":"Sam","owner_eligible":1,"can_review":0},"canCreate":true,"people":[],"assets":[],"history":[{"action":"start","actor_id":"u2","reason":"Started","status":"in_progress","version":2},{"action":"block","actor_id":"u2","reason":"Waiting on seal","status":"blocked","version":2}],"spares":{"stock":[],"lots":[]},"consumptions":[]},"context":{"userId":"u2"}}"#;
        let err = run(port(Fake::new(200, duplicate)).get_work_detail("w1"))
            .expect_err("duplicate history version");
        assert!(matches!(err, AssetsError::Unavailable(_)));
    }

    #[test]
    fn work_detail_completed_flags_parse() {
        let body = r#"{"data":{"work":{"id":"w1","title":"Fix pump","asset_id":"ast1","asset_code":"AST-1","asset_name":"Pump","priority":"high","status":"completed","owner_id":"u2","scheduled_at":1700000000000,"version":4,"owner_name":null,"owner_eligible":0,"can_review":1},"canCreate":false,"people":[],"assets":[],"history":[],"spares":{"stock":[],"lots":[]},"consumptions":[]},"context":{"userId":"u9"}}"#;
        let detail = run(port(Fake::new(200, body)).get_work_detail("w1"))
            .expect("work detail")
            .expect("work present");
        assert_eq!(detail.work.state, "completed");
        assert_eq!(detail.work.scheduled_at, Some(1700000000000));
        assert_eq!(detail.work.owner, "");
        assert!(!detail.work.owner_eligible);
        assert!(detail.work.can_review);
        assert!(!detail.can_create);
    }

    #[test]
    fn work_detail_completed_outcome_and_linked_asset_parse() {
        let body = r#"{"data":{"work":{"id":"w1","title":"Fix pump","asset_id":"ast1","asset_code":"AST-1","asset_name":"Pump","priority":"high","status":"completed","owner_id":"u2","scheduled_at":1700000000000,"blocked_reason":null,"completion_evidence":"Replaced seal and pressure tested","resulting_condition":"degraded","version":5,"owner_name":"Sam","owner_eligible":1,"can_review":0},"canCreate":true,"people":[],"assets":[{"id":"ast1","code":"AST-1","name":"Pump","version":7,"condition":"degraded","lifecycle_status":"in_service"}],"history":[],"spares":{"stock":[],"lots":[]},"consumptions":[]},"context":{"userId":"u2"}}"#;
        let detail = run(port(Fake::new(200, body)).get_work_detail("w1"))
            .expect("work detail")
            .expect("work present");
        assert_eq!(detail.work.resulting_condition, "degraded");
        assert_eq!(detail.work.completion_evidence, "Replaced seal and pressure tested");
        assert_eq!(detail.work.blocked_reason, "");
        assert_eq!(detail.assets.len(), 1);
        assert_eq!(detail.assets[0].condition, "degraded");
        assert_eq!(detail.assets[0].lifecycle_status, "in_service");
    }

    #[test]
    fn work_detail_downtime_window_parses_and_fails_closed() {
        let body = r#"{"data":{"work":{"id":"w1","title":"Fix pump","asset_id":"ast1","asset_code":"AST-1","asset_name":"Pump","priority":"high","status":"completed","owner_id":"u2","scheduled_at":1735689600000,"downtime_started_at":1735689600000,"downtime_ended_at":1735776000000,"version":5,"owner_name":"Sam","owner_eligible":1,"can_review":0},"canCreate":true,"people":[],"assets":[],"history":[],"spares":{"stock":[],"lots":[]},"consumptions":[]},"context":{"userId":"u2"}}"#;
        let detail = run(port(Fake::new(200, body)).get_work_detail("w1"))
            .expect("work detail")
            .expect("work present");
        assert_eq!(detail.work.downtime_started_at, Some(1_735_689_600_000));
        assert_eq!(detail.work.downtime_ended_at, Some(1_735_776_000_000));
        let open_body = r#"{"data":{"work":{"id":"w1","title":"Fix pump","asset_id":"ast1","asset_code":"AST-1","asset_name":"Pump","priority":"high","status":"open","owner_id":"u2","scheduled_at":null,"version":1,"owner_name":"Sam","owner_eligible":1,"can_review":0},"canCreate":true,"people":[],"assets":[],"history":[],"spares":{"stock":[],"lots":[]},"consumptions":[]},"context":{"userId":"u2"}}"#;
        let open = run(port(Fake::new(200, open_body)).get_work_detail("w1"))
            .expect("work detail")
            .expect("work present");
        assert_eq!(open.work.downtime_started_at, None);
        assert_eq!(open.work.downtime_ended_at, None);
        let bad_body = r#"{"data":{"work":{"id":"w1","title":"Fix pump","asset_id":"ast1","asset_code":"AST-1","asset_name":"Pump","priority":"high","status":"in_progress","owner_id":"u2","scheduled_at":null,"downtime_started_at":"soon","downtime_ended_at":null,"version":2,"owner_name":"Sam","owner_eligible":1,"can_review":0},"canCreate":true,"people":[],"assets":[],"history":[],"spares":{"stock":[],"lots":[]},"consumptions":[]},"context":{"userId":"u2"}}"#;
        let err = run(port(Fake::new(200, bad_body)).get_work_detail("w1"))
            .expect_err("malformed downtime");
        assert!(matches!(err, AssetsError::Unavailable(_)));
    }

    #[test]
    fn asset_detail_mismatch_and_denied_fail_closed() {
        let body = r#"{"data":{"asset":{"id":"ast9","code":"AST-9","name":"Other","category":"pump","cost_minor":100,"currency":"THB","condition":"good","lifecycle_status":"in_service","placement":"Bangkok","custodian_name":"Sam"}},"context":{}}"#;
        let err = run(port(Fake::new(200, body)).get_asset_detail("ast1"))
            .expect_err("mismatched asset detail");
        assert_eq!(err, AssetsError::Unavailable("asset id mismatch".to_owned()));
        let denied = run(port(Fake::new(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#,
        ))
        .get_asset_detail("ast1"))
        .expect_err("denied asset detail");
        assert_eq!(denied, AssetsError::Forbidden);
    }

    #[test]
    fn financial_detail_disposal_mismatch_and_denied_fail_closed() {
        let body = r#"{"data":{"workspace":{"companyId":"co1","available":true,"contextKey":null,"canCreate":true,"canReadPhysicalRegister":true,"canRegisterPhysical":false,"assets":[],"detail":{"asset":{"id":"fa1","assetNumber":"FA-1","name":"Pump","status":"draft","version":2,"currency":"THB","costMinor":186400,"bookValueMinor":186400,"chartId":"ch1","accountId":"acc1","depreciationAccountId":null,"depreciationExpenseAccountId":null,"residualMinor":0,"usefulLifeMonths":60,"inServiceDate":"2026-01-15","accumulatedDepreciationMinor":0,"activationJournalId":null,"canEdit":false,"canCancel":true,"canRecognize":true,"canPrepareDisposal":false},"disposals":[{"id":"d1","assetId":"fa9","status":"draft","version":1,"assetVersion":2,"entryDate":"2026-02-01","proceedsMinor":50000,"journalId":null,"canPost":true,"canCancel":false}],"events":[],"depreciations":[],"physicalLinks":[]},"accounts":[],"periods":[],"dimensions":[],"dimensionValues":[],"unavailableReason":null},"prerequisites":{"companyId":"co1","available":true,"contextKey":null,"canCreateChart":false,"canCreateAccount":true,"canCreatePeriod":false,"canConfirmRate":false,"charts":[],"accounts":[],"periods":[],"rates":[],"unavailableReason":null}},"context":{}}"#;
        let err = run(port(Fake::new(200, body)).get_financial_detail("fa1"))
            .expect_err("mismatched financial disposal");
        assert_eq!(
            err,
            AssetsError::Unavailable("financial disposal asset mismatch".to_owned())
        );
        let denied = run(port(Fake::new(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#,
        ))
        .get_financial_detail("fa1"))
        .expect_err("denied financial detail");
        assert_eq!(denied, AssetsError::Forbidden);
    }

    #[test]
    fn financial_detail_matching_disposal_reads() {
        let body = r#"{"data":{"workspace":{"companyId":"co1","available":true,"contextKey":null,"canCreate":true,"canReadPhysicalRegister":true,"canRegisterPhysical":false,"assets":[],"detail":{"asset":{"id":"fa1","assetNumber":"FA-1","name":"Pump","status":"draft","version":2,"currency":"THB","costMinor":186400,"bookValueMinor":186400,"chartId":"ch1","accountId":"acc1","depreciationAccountId":null,"depreciationExpenseAccountId":null,"residualMinor":0,"usefulLifeMonths":60,"inServiceDate":"2026-01-15","accumulatedDepreciationMinor":0,"activationJournalId":null,"canEdit":false,"canCancel":true,"canRecognize":true,"canPrepareDisposal":false},"disposals":[{"id":"d1","assetId":"fa1","status":"draft","version":1,"assetVersion":2,"entryDate":"2026-02-01","proceedsMinor":50000,"journalId":null,"canPost":true,"canCancel":false}],"events":[],"depreciations":[],"physicalLinks":[]},"accounts":[],"periods":[],"dimensions":[],"dimensionValues":[],"unavailableReason":null},"prerequisites":{"companyId":"co1","available":true,"contextKey":null,"canCreateChart":false,"canCreateAccount":true,"canCreatePeriod":false,"canConfirmRate":false,"charts":[],"accounts":[],"periods":[],"rates":[],"unavailableReason":null}},"context":{}}"#;
        let view = run(port(Fake::new(200, body)).get_financial_detail("fa1"))
            .expect("matching financial detail")
            .expect("financial detail present");
        assert_eq!(view.detail.id, "fa1");
        assert_eq!(view.disposals.len(), 1);
        assert_eq!(view.disposals[0].id, "d1");
        assert_eq!(view.disposals[0].asset_id, "fa1");
        assert_eq!(view.disposals[0].status, "draft");
        assert_eq!(view.disposals[0].version, 1);
        assert_eq!(view.disposals[0].asset_version, 2);
        assert_eq!(view.disposals[0].entry_date, "2026-02-01");
        assert_eq!(view.disposals[0].proceeds_minor, 50000);
        assert_eq!(view.disposals[0].journal_id, None);
        assert!(view.disposals[0].can_post);
        assert!(!view.disposals[0].can_cancel);
    }

    #[test]
    fn financial_disposal_reads_record_evidence() {
        let row: Value = serde_json::from_str(
            r#"{"id":"d1","assetId":"fa1","status":"draft","version":1,"assetVersion":2,"entryDate":"2026-02-01","proceedsMinor":50000,"journalId":null,"periodId":"p1","proceedsAccountId":"bank-1","evidenceRef":"Scrap certificate 7","createdBy":"u-prep","decidedBy":null,"canPost":true,"canCancel":true}"#,
        )
        .expect("disposal row");
        let disposal = disposal_of(&row).expect("disposal with record evidence");
        assert_eq!(disposal.period_id.as_deref(), Some("p1"));
        assert_eq!(disposal.proceeds_account_id.as_deref(), Some("bank-1"));
        assert_eq!(disposal.evidence_ref.as_deref(), Some("Scrap certificate 7"));
        assert_eq!(disposal.created_by.as_deref(), Some("u-prep"));
        assert_eq!(disposal.decided_by, None);
        let legacy: Value = serde_json::from_str(
            r#"{"id":"d1","assetId":"fa1","status":"draft","version":1,"assetVersion":2,"entryDate":"2026-02-01","proceedsMinor":50000,"journalId":null,"canPost":true,"canCancel":true}"#,
        )
        .expect("legacy disposal row");
        let legacy = disposal_of(&legacy).expect("legacy disposal without record keys");
        assert_eq!(legacy.period_id, None);
        assert_eq!(legacy.proceeds_account_id, None);
        assert_eq!(legacy.evidence_ref, None);
        assert_eq!(legacy.created_by, None);
        assert_eq!(legacy.decided_by, None);
    }

    #[test]
    fn financial_disposal_record_evidence_rejects_inconsistent() {
        let base = r#"{"id":"d1","assetId":"fa1","status":"draft","version":1,"assetVersion":2,"entryDate":"2026-02-01","proceedsMinor":50000,"journalId":null,"periodId":"p1","proceedsAccountId":"bank-1","evidenceRef":"Scrap certificate 7","createdBy":"u-prep","decidedBy":null,"canPost":true,"canCancel":true}"#;
        let malformed_row = AssetsError::Unavailable("malformed disposal row".to_owned());
        let variants = [
            base.replace(r#""periodId":"p1""#, r#""periodId":" ""#),
            base.replace(r#""proceedsAccountId":"bank-1""#, r#""proceedsAccountId":" ""#),
            base.replace(r#""proceedsAccountId":"bank-1""#, r#""proceedsAccountId":null"#),
            base.replace("Scrap certificate 7", "ab"),
            base.replace("Scrap certificate 7", &"x".repeat(2001)),
            base.replace(r#""createdBy":"u-prep""#, r#""createdBy":" ""#),
            base.replace(r#""decidedBy":null"#, r#""decidedBy":" ""#),
        ];
        for variant in &variants {
            assert_ne!(variant.as_str(), base);
            let row: Value = serde_json::from_str(variant).expect("variant row");
            assert_eq!(disposal_of(&row), Err(malformed_row.clone()), "row: {variant}");
        }
    }

    #[test]
    fn financial_detail_denied_fails_closed() {
        let denied = run(port(Fake::new(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#,
        ))
        .get_financial_detail("fa1"))
        .expect_err("denied financial detail");
        assert_eq!(denied, AssetsError::Forbidden);
    }

    #[test]
    fn financial_reads_reject_foreign_or_missing_company() {
        let body = r#"{"data":{"workspace":{"companyId":"co1","available":true,"contextKey":null,"canCreate":true,"canReadPhysicalRegister":true,"canRegisterPhysical":false,"assets":[],"detail":{"asset":{"id":"fa1","assetNumber":"FA-1","name":"Pump","status":"draft","version":2,"currency":"THB","costMinor":186400,"bookValueMinor":186400,"chartId":"ch1","accountId":"acc1","depreciationAccountId":null,"depreciationExpenseAccountId":null,"residualMinor":0,"usefulLifeMonths":60,"inServiceDate":"2026-01-15","accumulatedDepreciationMinor":0,"activationJournalId":null,"canEdit":false,"canCancel":true,"canRecognize":true,"canPrepareDisposal":false},"disposals":[],"events":[],"depreciations":[],"physicalLinks":[]},"accounts":[],"periods":[],"dimensions":[],"dimensionValues":[],"unavailableReason":null},"prerequisites":{"companyId":"co1","available":true,"contextKey":null,"canCreateChart":false,"canCreateAccount":true,"canCreatePeriod":false,"canConfirmRate":false,"charts":[],"accounts":[],"periods":[],"rates":[],"unavailableReason":null}},"context":{}}"#;
        let mismatch =
            AssetsError::Unavailable("financial workspace company mismatch".to_owned());
        let foreign_workspace =
            body.replace(r#""workspace":{"companyId":"co1""#, r#""workspace":{"companyId":"co2""#);
        let foreign_prerequisites = body.replace(
            r#""prerequisites":{"companyId":"co1""#,
            r#""prerequisites":{"companyId":"co2""#,
        );
        let missing_workspace =
            body.replace(r#""workspace":{"companyId":"co1","#, r#""workspace":{"#);
        for variant in [&foreign_workspace, &foreign_prerequisites, &missing_workspace] {
            assert_ne!(variant.as_str(), body);
            let list_err = run(port(Fake::new(200, variant)).list_financial())
                .expect_err("foreign company financial list");
            assert_eq!(list_err, mismatch);
            let detail_err = run(port(Fake::new(200, variant)).get_financial_detail("fa1"))
                .expect_err("foreign company financial detail");
            assert_eq!(detail_err, mismatch);
        }
        let page = run(port(Fake::new(200, body)).list_financial()).expect("matching company list");
        assert!(page.available);
        let view = run(port(Fake::new(200, body)).get_financial_detail("fa1"))
            .expect("matching company detail")
            .expect("financial detail present");
        assert_eq!(view.detail.id, "fa1");
    }
}

#[cfg(test)]
mod doc_tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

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

    #[derive(Clone, Default)]
    struct Rec {
        calls: Arc<Mutex<Vec<(String, String, String)>>>,
        puts: Arc<Mutex<Vec<(String, Vec<u8>)>>>,
        status: u16,
        body: String,
        put_status: u16,
        put_body: String,
    }

    impl Rec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                status,
                body: body.to_owned(),
                put_status: 200,
                put_body: r#"{"data":{"uploadIntentId":"up1","attachmentLinkId":"link1","sourceId":"src1","state":"quarantined","status":"scan_pending"},"context":{}}"#.to_owned(),
                ..Default::default()
            }
        }

        fn calls(&self) -> Vec<(String, String, String)> {
            self.calls.lock().expect("calls lock").clone()
        }
    }

    impl Transport for Rec {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls
                .lock()
                .expect("calls lock")
                .push(("GET".to_owned(), url.to_owned(), String::new()));
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            url: &str,
            _headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls
                .lock()
                .expect("calls lock")
                .push(("POST".to_owned(), url.to_owned(), body.to_owned()));
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by document calls".to_owned())
        }
    }

    impl BytesTransport for Rec {
        fn put_bytes(
            &self,
            url: &str,
            _headers: &[(String, String)],
            body: &[u8],
        ) -> Result<TransportResponse, String> {
            self.puts
                .lock()
                .expect("puts lock")
                .push((url.to_owned(), body.to_vec()));
            Ok(TransportResponse {
                status: self.put_status,
                body: self.put_body.clone(),
            })
        }
    }

    fn port(rec: Rec) -> HttpAssetsPort<Rec> {
        let context =
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context");
        HttpAssetsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            rec,
        )
        .with_context(context)
    }

    fn port_up(rec: Rec) -> HttpAssetsPort<Rec> {
        port(rec.clone()).with_upload_transport(Arc::new(rec))
    }

    fn query() -> DocQuery {
        DocQuery {
            target_type: "asset".to_owned(),
            target_id: "ast1".to_owned(),
            purpose: "manual".to_owned(),
        }
    }

    fn link_row(id: &str, state: &str, source: &str) -> String {
        format!(
            "{{\"id\":\"{id}\",\"sourceId\":\"src-{id}\",\"filename\":\"manual.pdf\",\"mediaType\":\"application/pdf\",\"bytes\":1200,\"sourceState\":\"{source}\",\"linkState\":\"{state}\",\"caption\":null,\"previewAvailable\":true,\"createdAt\":10,\"expiresAt\":20,\"boundAt\":null}}"
        )
    }

    fn set_row(id: &str, version: i64, state: &str, links: &str) -> String {
        format!(
            "{{\"companyId\":\"co1\",\"id\":\"{id}\",\"targetType\":\"asset\",\"targetId\":\"ast1\",\"componentKind\":\"record\",\"componentRef\":null,\"purposeKey\":\"manual\",\"expectedTargetVersion\":{version},\"policyVersion\":1,\"classification\":\"internal\",\"requiredCount\":0,\"maxFiles\":10,\"state\":\"{state}\",\"createdAt\":1,\"updatedAt\":2,\"sanitizationAttested\":null,\"links\":[{links}]}}"
        )
    }

    #[test]
    fn doc_media_and_file_errors() {
        assert_eq!(doc_media("a.JPG", None), Some("image/jpeg"));
        assert_eq!(doc_media("a.pdf", Some("application/pdf")), Some("application/pdf"));
        assert_eq!(doc_media("a.txt", Some("text/plain")), None);
        assert_eq!(doc_media("noext", Some("image/png")), Some("image/png"));
        assert!(doc_file_error("a.pdf", Some("application/pdf"), 0).is_some());
        assert!(doc_file_error("a.pdf", Some("application/pdf"), DOC_MAX + 1).is_some());
        assert!(doc_file_error("a.exe", None, 10).is_some());
        assert!(doc_file_error("a.pdf", Some("application/pdf"), 10).is_none());
    }

    #[test]
    fn list_docs_parses_and_sorts_newest_first() {
        let body = format!(
            "{{\"data\":[{},{}],\"context\":{{}}}}",
            set_row("set-old", 2, "bound", &link_row("l0", "bound", "available")),
            set_row("set-new", 3, "draft", &link_row("l1", "draft", "available"))
        );
        let rec = Rec::new(200, &body);
        let calls = rec.clone();
        let sets = run(port(rec).list_docs(&query()))
            .expect("list docs")
            .expect("docs enabled");
        assert_eq!(sets.len(), 2);
        assert_eq!(sets[0].id, "set-new");
        assert_eq!(sets[0].links[0].id, "l1");
        assert!(sets[0].links[0].preview);
        assert_eq!(
            calls.calls()[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/attachment-sets?targetType=asset&targetId=ast1&purposeKey=manual&componentKind=record"
        );
    }

    #[test]
    fn list_docs_disabled_is_none_and_mismatch_fails_closed() {
        let disabled = r#"{"error":{"code":"ATTACHMENTS_DISABLED","message":"off"}}"#;
        assert_eq!(
            run(port(Rec::new(404, disabled)).list_docs(&query())).expect("list docs"),
            None
        );
        let body = format!(
            "{{\"data\":[{}],\"context\":{{}}}}",
            set_row("set-x", 3, "draft", "")
        )
        .replace("\"purposeKey\":\"manual\"", "\"purposeKey\":\"warranty\"");
        let err = run(port(Rec::new(200, &body)).list_docs(&query())).expect_err("mismatch");
        assert!(matches!(err, AssetsError::Unavailable(_)));
    }

    #[test]
    fn reserve_rejects_before_send() {
        let rec = Rec::new(200, "{}");
        let bad = DocReserve {
            set_id: "set1".to_owned(),
            filename: "evil.exe".to_owned(),
            media: "application/octet-stream".to_owned(),
            bytes: 10,
            caption: None,
            key: "assets-doc-test-0001".to_owned(),
        };
        let err = run(port(rec.clone()).reserve_doc(&bad)).expect_err("bad media");
        assert!(matches!(err, AssetsError::Invalid(_)));
        let long_caption = DocReserve {
            caption: Some("x".repeat(501)),
            ..bad.clone()
        };
        let err = run(port(rec.clone()).reserve_doc(&long_caption)).expect_err("caption");
        assert!(matches!(err, AssetsError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn reserve_and_upload_round_trip() {
        let body = r#"{"data":{"uploadIntentId":"up1","attachmentLinkId":"link1","uploadUrl":"http://127.0.0.1:4100/api/v1/holdings/acme/attachment-sets/set1/uploads/up1/content","expiresAt":99},"context":{}}"#;
        let rec = Rec::new(201, body);
        let up = port_up(rec.clone());
        assert!(up.docs_upload_ok());
        let upload = run(up.reserve_doc(&DocReserve {
            set_id: "set1".to_owned(),
            filename: "manual.pdf".to_owned(),
            media: "application/pdf".to_owned(),
            bytes: 3,
            caption: Some("Manual".to_owned()),
            key: "assets-doc-test-0002".to_owned(),
        }))
        .expect("reserve");
        assert_eq!(upload.intent_id, "up1");
        assert_eq!(upload.set_id, "set1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].2.contains("\"caption\":\"Manual\""));
        let done = run(up.upload_doc(&upload, "application/pdf", b"abc")).expect("upload");
        assert_eq!(done, "link1");
        let puts = rec.puts.lock().expect("puts lock").clone();
        assert_eq!(puts.len(), 1);
        assert_eq!(
            puts[0].0,
            "http://127.0.0.1:4100/api/v1/holdings/acme/attachment-sets/set1/uploads/up1/content"
        );
        assert_eq!(puts[0].1, b"abc");
    }

    #[test]
    fn upload_rejects_foreign_url_before_put() {
        let rec = Rec::new(200, "{}");
        let up = port_up(rec.clone());
        let upload = DocUpload {
            set_id: "set1".to_owned(),
            intent_id: "up1".to_owned(),
            link_id: "link1".to_owned(),
            url: "https://evil.example.test/steal".to_owned(),
            expires_at: 0,
        };
        let err = run(up.upload_doc(&upload, "application/pdf", b"abc")).expect_err("foreign url");
        assert!(matches!(err, AssetsError::Invalid(_)));
        assert!(rec.puts.lock().expect("puts lock").is_empty());
    }

    #[test]
    fn bind_and_withdraw_parse_and_validate() {
        let bind_body = r#"{"data":{"setId":"set1","version":4,"manifest":[{"linkId":"link1","sourceId":"s1","purposeKey":"manual","checksumSha256":"x","mediaType":"application/pdf","bytes":3}]},"context":{}}"#;
        let rec = Rec::new(201, bind_body);
        let done = run(port(rec.clone()).bind_docs(&DocBind {
            set_id: "set1".to_owned(),
            version: 3,
            key: "assets-doc-test-0003".to_owned(),
        }))
        .expect("bind");
        assert_eq!(done.version, 4);
        assert_eq!(done.links, vec!["link1".to_owned()]);
        let status_body = r#"{"data":{"companyId":"co1","linkId":"link1","setId":"set1","creatorId":"u1","targetType":"asset","targetId":"ast1","componentKind":"record","purposeKey":"manual","expectedTargetVersion":3,"sourceId":"src1","sourceState":"available","linkState":"withdrawn","previewAvailable":false,"expiresAt":20,"boundAt":null,"withdrawnAt":30,"scan":{"attempts":1,"lastResult":"passed","lastError":null,"signature":null,"definitionUpdatedAt":null,"scannedAt":5}},"context":{}}"#;
        let rec2 = Rec::new(200, status_body);
        let quiet = Rec::new(200, status_body);
        let err = run(port(quiet).withdraw_doc(&DocWithdraw {
            link_id: "link1".to_owned(),
            reason: "ab".to_owned(),
            key: "assets-doc-test-0004".to_owned(),
        }))
        .expect_err("short reason");
        assert!(matches!(err, AssetsError::Invalid(_)));
        let status = run(port(rec2).withdraw_doc(&DocWithdraw {
            link_id: "link1".to_owned(),
            reason: "Wrong manual version".to_owned(),
            key: "assets-doc-test-0004".to_owned(),
        }))
        .expect("withdraw");
        assert_eq!(status.link_state, "withdrawn");
        assert_eq!(status.withdrawn_at, Some(30));
        assert!(rec.calls().len() == 1);
    }

    #[test]
    fn nameplate_bind_settle_existing_actor_re_reads_and_outsider_denied() {
        fn detail_body(settle: bool) -> String {
            format!(
                "{{\"data\":{{\"asset\":{{\"id\":\"ast1\",\"code\":\"AST-1\",\"name\":\"Pump\",\"category\":\"machinery\",\"currency\":\"THB\",\"cost_minor\":186400,\"condition\":\"good\",\"lifecycle_status\":\"in_service\",\"placement\":\"Bangkok bay 1\",\"custodian_id\":\"u1\",\"custodian_name\":\"Nok\",\"version\":3,\"can_review\":true,\"finance_asset_id\":null,\"finance_asset_version\":null}},\"canCreate\":true,\"canLinkFinance\":false,\"people\":[],\"financeAssets\":[],\"actorId\":\"u9\",\"history\":[],\"maintenance\":[],\"finance\":null,\"purchases\":{{\"assets.register\":{{\"newWork\":false,\"settleExisting\":{settle},\"history\":false,\"revision\":\"r1\"}}}}}},\"context\":{{}}}}"
            )
        }
        fn np_link(link_state: &str, bound_at: &str) -> String {
            format!(
                "{{\"id\":\"link-photo\",\"sourceId\":\"src-photo\",\"filename\":\"nameplate.jpg\",\"mediaType\":\"image/jpeg\",\"bytes\":2400,\"sourceState\":\"available\",\"linkState\":\"{link_state}\",\"caption\":null,\"previewAvailable\":true,\"createdAt\":10,\"expiresAt\":20,\"boundAt\":{bound_at}}}"
            )
        }
        fn np_set(state: &str, link_state: &str, bound_at: &str) -> String {
            format!(
                "{{\"data\":[{{\"companyId\":\"co1\",\"id\":\"set-np\",\"targetType\":\"asset\",\"targetId\":\"ast1\",\"componentKind\":\"record\",\"componentRef\":null,\"purposeKey\":\"nameplate_photo\",\"expectedTargetVersion\":3,\"policyVersion\":1,\"classification\":\"internal\",\"requiredCount\":1,\"maxFiles\":10,\"state\":\"{state}\",\"createdAt\":1,\"updatedAt\":2,\"sanitizationAttested\":null,\"links\":[{}]}}],\"context\":{{}}}}",
                np_link(link_state, bound_at)
            )
        }
        let np_query = DocQuery {
            target_type: "asset".to_owned(),
            target_id: "ast1".to_owned(),
            purpose: "nameplate_photo".to_owned(),
        };
        let authorized = run(
            port(Rec::new(200, &detail_body(true))).get_asset_detail("ast1"),
        )
        .expect("authorized detail")
        .expect("detail present");
        assert_eq!(authorized.register_settle_existing, Some(true));
        assert_eq!(authorized.version, 3);
        let draft_rec = Rec::new(200, &np_set("draft", "draft", "null"));
        let draft_calls = draft_rec.clone();
        let draft = run(port(draft_rec).list_docs(&np_query))
            .expect("draft docs")
            .expect("docs enabled");
        assert_eq!(draft.len(), 1);
        assert_eq!(draft[0].purpose, "nameplate_photo");
        assert_eq!(draft[0].state, "draft");
        assert_eq!(draft[0].links[0].filename, "nameplate.jpg");
        assert_eq!(draft[0].links[0].media, "image/jpeg");
        assert_eq!(draft[0].links[0].link_state, "draft");
        assert!(draft_calls.calls()[0]
            .1
            .contains("purposeKey=nameplate_photo"));
        let bind_body = r#"{"data":{"setId":"set-np","version":4,"manifest":[{"linkId":"link-photo","sourceId":"src-photo","purposeKey":"nameplate_photo","checksumSha256":"x","mediaType":"image/jpeg","bytes":2400}]},"context":{}}"#;
        let bind_rec = Rec::new(201, bind_body);
        let bind_calls = bind_rec.clone();
        let bound = run(port(bind_rec).bind_docs(&DocBind {
            set_id: "set-np".to_owned(),
            version: authorized.version,
            key: "assets-doc-test-0011".to_owned(),
        }))
        .expect("bind nameplate");
        assert_eq!(bound.set_id, "set-np");
        assert_eq!(bound.version, 4);
        assert_eq!(bound.links, vec!["link-photo".to_owned()]);
        let bind_call = &bind_calls.calls()[0];
        assert_eq!(bind_call.0, "POST");
        assert!(bind_call
            .1
            .ends_with("/attachment-sets/set-np/bind"));
        assert_eq!(bind_call.2, "{\"expectedTargetVersion\":3}");
        let reread = run(port(Rec::new(200, &np_set("bound", "bound", "30"))).list_docs(&np_query))
            .expect("bound docs")
            .expect("docs enabled");
        assert_eq!(reread[0].state, "bound");
        assert_eq!(reread[0].links[0].id, "link-photo");
        assert_eq!(reread[0].links[0].link_state, "bound");
        assert_eq!(reread[0].links[0].bound_at, Some(30));
        let outsider = run(
            port(Rec::new(200, &detail_body(false))).get_asset_detail("ast1"),
        )
        .expect("outsider detail")
        .expect("detail present");
        assert_eq!(outsider.register_settle_existing, Some(false));
        let denied = run(port(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
        ))
        .bind_docs(&DocBind {
            set_id: "set-np".to_owned(),
            version: outsider.version,
            key: "assets-doc-test-0012".to_owned(),
        }))
        .expect_err("outsider bind must fail");
        assert_eq!(denied, AssetsError::Forbidden);
    }

    #[test]
    fn case_p05_exit_next_map_assets_withdraw_unwithdrawn_ack_is_unknown() {
        let request = DocWithdraw {
            link_id: "link1".to_owned(),
            reason: "Wrong manual version".to_owned(),
            key: "assets-doc-test-0005".to_owned(),
        };
        let mismatch =
            AssetsError::Unavailable("document withdrawal receipt mismatch".into());
        for body in [
            r#"{"data":{"linkId":"link1","setId":"set1","sourceId":"src1","sourceState":"available","linkState":"bound","previewAvailable":false,"boundAt":25,"withdrawnAt":null},"context":{}}"#,
            r#"{"data":{"linkId":"link1","setId":"set1","sourceId":"src1","sourceState":"available","linkState":"withdrawn","previewAvailable":false,"boundAt":null,"withdrawnAt":null},"context":{}}"#,
        ] {
            let err = run(port(Rec::new(200, body)).withdraw_doc(&request))
                .expect_err("unwithdrawn acknowledgement");
            assert_eq!(err, mismatch);
        }
        let foreign = r#"{"data":{"linkId":"link2","setId":"set1","sourceId":"src1","sourceState":"available","linkState":"withdrawn","previewAvailable":false,"boundAt":null,"withdrawnAt":30},"context":{}}"#;
        let err = run(port(Rec::new(200, foreign)).withdraw_doc(&request))
            .expect_err("foreign link acknowledgement");
        assert_eq!(err, malformed("document status"));
    }
}

#[cfg(test)]
mod work_journal_tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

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

    #[derive(Clone, Default)]
    struct Rec {
        calls: Arc<Mutex<Vec<String>>>,
        status: u16,
        body: String,
    }

    impl Rec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                status,
                body: body.to_owned(),
                ..Default::default()
            }
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("calls lock").clone()
        }
    }

    impl Transport for Rec {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("calls lock").push(url.to_owned());
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("post is not used by journal reads".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by journal reads".to_owned())
        }
    }

    fn port(rec: Rec) -> HttpAssetsPort<Rec> {
        HttpAssetsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            rec,
        )
    }

    fn body(permissions: &str, consumptions: &str) -> String {
        format!(
            "{{\"data\":{{\"work\":{{\"id\":\"w1\"}},\"consumptions\":[{consumptions}]}},\"context\":{{\"userId\":\"u2\",\"permissions\":{permissions}}}}}"
        )
    }

    #[test]
    fn work_journals_allow_finance_read_and_deny_other_permissions() {
        let rows =
            "{\"id\":\"c1\",\"journal_id\":\"j1\"},{\"id\":\"c2\",\"journal_id\":\"j2\"}";
        let rec = Rec::new(200, &body("[\"assets.read\",\"finance.read\"]", rows));
        let view = run(port(rec.clone()).get_work_journals("w1")).expect("read");
        assert!(view.can_read_finance);
        assert_eq!(view.journals.len(), 2);
        assert_eq!(view.journals[0].consumption_id, "c1");
        assert_eq!(view.journals[0].journal_id, "j1");
        assert_eq!(view.journals[1].journal_id, "j2");
        assert_eq!(rec.calls(), vec!["http://127.0.0.1:4100/api/v1/holdings/acme/maintenance?id=w1".to_owned()]);
        let denied = run(port(Rec::new(200, &body("[\"assets.read\"]", rows)))
            .get_work_journals("w1"))
        .expect("read");
        assert!(!denied.can_read_finance);
        assert_eq!(denied.journals.len(), 2);
        let quiet = run(
            port(Rec::new(
                200,
                "{\"data\":{\"work\":{\"id\":\"w1\"},\"consumptions\":[]},\"context\":{\"userId\":\"u2\"}}",
            ))
            .get_work_journals("w1"),
        )
        .expect("read");
        assert!(!quiet.can_read_finance);
        assert!(quiet.journals.is_empty());
    }

    #[test]
    fn work_journals_fail_closed_on_malformed_rows_and_permissions() {
        let missing = run(
            port(Rec::new(200, &body("[]", "{\"id\":\"c1\"}"))).get_work_journals("w1"),
        )
        .expect_err("missing journal id");
        assert!(matches!(missing, AssetsError::Unavailable(_)));
        let blank = run(
            port(Rec::new(200, &body("[]", "{\"id\":\"c1\",\"journal_id\":\"  \"}")))
                .get_work_journals("w1"),
        )
        .expect_err("blank journal id");
        assert!(matches!(blank, AssetsError::Unavailable(_)));
        let typed = run(
            port(Rec::new(200, &body("\"finance.read\"", "[]"))).get_work_journals("w1"),
        )
        .expect_err("permissions must be a list");
        assert!(matches!(typed, AssetsError::Unavailable(_)));
        let entry = run(port(Rec::new(200, &body("[1]", "[]"))).get_work_journals("w1"))
            .expect_err("permission entries must be text");
        assert!(matches!(entry, AssetsError::Unavailable(_)));
        let wrong = run(
            port(Rec::new(
                200,
                "{\"data\":{\"work\":{\"id\":\"w9\"},\"consumptions\":[]},\"context\":{}}",
            ))
            .get_work_journals("w1"),
        )
        .expect_err("work id mismatch");
        assert_eq!(
            wrong,
            AssetsError::Unavailable("work id mismatch".to_owned())
        );
        let rec = Rec::new(200, &body("[]", "[]"));
        let empty = run(port(rec.clone()).get_work_journals("")).expect_err("empty id");
        assert!(matches!(empty, AssetsError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn work_journals_forbidden_falls_back_empty() {
        let denied = run(port(Rec::new(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#,
        ))
        .get_work_journals("w1"))
        .expect("denied journals fall back");
        assert!(!denied.can_read_finance);
        assert!(denied.journals.is_empty());
    }

    #[test]
    fn work_journals_not_found_is_empty_and_generic_404_fails_closed() {
        let missing = run(port(Rec::new(
            404,
            r#"{"error":{"code":"MAINTENANCE_WORK_NOT_FOUND","message":"Maintenance work order not found in this scope."}}"#,
        ))
        .get_work_journals("w9"))
        .expect("missing work reads empty");
        assert!(!missing.can_read_finance);
        assert!(missing.journals.is_empty());
        let generic = run(
            port(Rec::new(404, r#"{"error":{"code":"GENERIC_404","message":"Not here."}}"#))
                .get_work_journals("w9"),
        )
        .expect_err("generic 404 must fail closed");
        assert!(matches!(generic, AssetsError::Unavailable(_)));
    }
}

#[cfg(test)]
mod support_issue_tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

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

    #[derive(Clone, Default)]
    struct Rec {
        calls: Arc<Mutex<Vec<String>>>,
        status: u16,
        body: String,
    }

    impl Rec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                status,
                body: body.to_owned(),
                ..Default::default()
            }
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("calls lock").clone()
        }
    }

    impl Transport for Rec {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("calls lock").push(url.to_owned());
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("post is not used by support reads".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by support reads".to_owned())
        }
    }

    fn port(rec: Rec) -> HttpAssetsPort<Rec> {
        HttpAssetsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            rec,
        )
    }

    fn body(id: &str, modules: &str) -> String {
        format!(
            "{{\"data\":{{\"asset\":{{\"id\":\"{id}\",\"version\":3}}}},\"context\":{{\"modules\":{modules}}}}}"
        )
    }

    #[test]
    fn support_issue_allows_support_module_and_encodes_id() {
        let rec = Rec::new(200, &body("ast 1&x", "[\"assets\",\"support\"]"));
        let path = run(port(rec.clone()).support_issue_path("ast 1&x", 3))
            .expect("support path")
            .expect("support module allows");
        assert_eq!(
            path,
            "/support?sourceKind=asset&sourceId=ast%201%26x&sourceVersion=3&new=1"
        );
        assert_eq!(
            rec.calls(),
            vec![
                "http://127.0.0.1:4100/api/v1/holdings/acme/assets?id=ast%201%26x".to_owned()
            ]
        );
    }

    #[test]
    fn support_issue_denies_without_support_module() {
        let denied = run(
            port(Rec::new(200, &body("ast1", "[\"assets\",\"maintenance\"]")))
                .support_issue_path("ast1", 3),
        )
        .expect("denied read");
        assert_eq!(denied, None);
        let quiet = run(
            port(Rec::new(
                200,
                "{\"data\":{\"asset\":{\"id\":\"ast1\",\"version\":3}},\"context\":{}}",
            ))
            .support_issue_path("ast1", 3),
        )
        .expect("quiet read");
        assert_eq!(quiet, None);
    }

    #[test]
    fn support_issue_fails_closed_on_malformed_context_and_mismatch() {
        let typed = run(
            port(Rec::new(200, &body("ast1", "\"support\""))).support_issue_path("ast1", 3),
        )
        .expect_err("modules must be a list");
        assert!(matches!(typed, AssetsError::Unavailable(_)));
        let entry = run(port(Rec::new(200, &body("ast1", "[1]"))).support_issue_path("ast1", 3))
            .expect_err("module entries must be text");
        assert!(matches!(entry, AssetsError::Unavailable(_)));
        let wrong = run(
            port(Rec::new(200, &body("ast9", "[\"support\"]"))).support_issue_path("ast1", 3),
        )
        .expect_err("asset id mismatch");
        assert_eq!(
            wrong,
            AssetsError::Unavailable("asset id mismatch".to_owned())
        );
        let rec = Rec::new(200, &body("ast1", "[\"support\"]"));
        let empty = run(port(rec.clone()).support_issue_path("", 3)).expect_err("empty id");
        assert!(matches!(empty, AssetsError::Invalid(_)));
        let stale = run(port(rec.clone()).support_issue_path("ast1", 0))
            .expect_err("version required");
        assert!(matches!(stale, AssetsError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn support_issue_forbidden_reads_none() {
        let denied = run(port(Rec::new(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#,
        ))
        .support_issue_path("ast1", 3))
        .expect("denied support read");
        assert_eq!(denied, None);
    }

    #[test]
    fn support_issue_not_found_is_none() {
        let missing = run(port(Rec::new(
            404,
            r#"{"error":{"code":"ASSET_NOT_FOUND","message":"Asset not found in this scope."}}"#,
        ))
        .support_issue_path("ast9", 1))
        .expect("missing asset reads none");
        assert_eq!(missing, None);
    }
}

#[cfg(test)]
mod asset_filter_tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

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

    #[derive(Clone)]
    struct Fake {
        body: String,
        calls: Arc<Mutex<Vec<String>>>,
    }

    impl Fake {
        fn new(body: &str) -> Self {
            Self {
                body: body.to_owned(),
                calls: Arc::new(Mutex::new(Vec::new())),
            }
        }

        fn urls(&self) -> Vec<String> {
            self.calls.lock().expect("calls lock").clone()
        }
    }

    impl Transport for Fake {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("calls lock").push(url.to_owned());
            Ok(TransportResponse {
                status: 200,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("post is not used by asset filters".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by asset filters".to_owned())
        }
    }

    fn port(fake: Fake) -> HttpAssetsPort<Fake> {
        HttpAssetsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            fake,
        )
    }

    fn row(id: &str, name: &str, category: &str, state: &str) -> String {
        format!(
            "{{\"id\":\"{id}\",\"code\":\"{id}\",\"name\":\"{name}\",\"category\":\"{category}\",\"currency\":\"THB\",\"cost_minor\":100,\"condition\":\"good\",\"lifecycle_status\":\"{state}\",\"placement\":\"Bay 1\",\"custodian_name\":\"Nok\"}}"
        )
    }

    fn page_body(rows: &[String]) -> String {
        format!(
            "{{\"data\":{{\"items\":[{}],\"canCreate\":false}},\"context\":{{}}}}",
            rows.join(",")
        )
    }

    fn asset(id: &str, name: &str, category: &str, state: &str) -> Asset {
        Asset {
            id: id.to_owned(),
            code: id.to_owned(),
            name: name.to_owned(),
            category: category.to_owned(),
            cost_minor: 100,
            currency: "THB".to_owned(),
            condition: "good".to_owned(),
            state: state.to_owned(),
            placement: "Bay 1".to_owned(),
            custodian: "Nok".to_owned(),
        }
    }

    #[test]
    fn asset_query_suffix_validates_and_builds_server_filters() {
        let query = AssetQuery {
            term: "  pump & valve=1  ".to_owned(),
            category: "machinery".to_owned(),
            status: "in_service".to_owned(),
            unit: "bay 1".to_owned(),
        };
        assert_eq!(
            query.suffix().expect("suffix"),
            "/assets?search=pump%20%26%20valve%3D1&category=machinery&status=in_service&unit=bay%201"
        );
        assert_eq!(
            AssetQuery::default().suffix().expect("bare suffix"),
            "/assets"
        );
        let blanks = AssetQuery {
            term: "   ".to_owned(),
            category: String::new(),
            status: String::new(),
            unit: "  ".to_owned(),
        };
        assert_eq!(blanks.suffix().expect("blank suffix"), "/assets");
    }

    #[test]
    fn asset_query_suffix_rejects_overlong_part() {
        let query = AssetQuery {
            term: "x".repeat(201),
            ..AssetQuery::default()
        };
        let err = query.suffix().expect_err("overlong term must fail");
        assert!(matches!(err, AssetsError::Invalid(_)));
        let query = AssetQuery {
            category: "x".repeat(201),
            ..AssetQuery::default()
        };
        let err = query.suffix().expect_err("overlong category must fail");
        assert!(matches!(err, AssetsError::Invalid(_)));
        let query = AssetQuery {
            status: "x".repeat(201),
            ..AssetQuery::default()
        };
        let err = query.suffix().expect_err("overlong status must fail");
        assert!(matches!(err, AssetsError::Invalid(_)));
        let query = AssetQuery {
            unit: "x".repeat(201),
            ..AssetQuery::default()
        };
        let err = query.suffix().expect_err("overlong unit must fail");
        assert!(matches!(err, AssetsError::Invalid(_)));
        let exact = AssetQuery {
            term: "x".repeat(200),
            ..AssetQuery::default()
        };
        assert_eq!(
            exact.suffix().expect("exact suffix"),
            format!("/assets?search={}", "x".repeat(200))
        );
    }

    #[test]
    fn http_list_assets_filtered_sends_server_filters_and_filters_rows() {
        let body = page_body(&[
            row("ast1", "Pump", "machinery", "in_service"),
            row("ast2", "Chair", "office", "in_service"),
            row("ast3", "Valve pump", "machinery", "retired"),
        ]);
        let fake = Fake::new(&body);
        let query = AssetQuery {
            term: "pump".to_owned(),
            category: "machinery".to_owned(),
            status: "in_service".to_owned(),
            unit: "bay-1".to_owned(),
        };
        let page = run(port(fake.clone()).list_assets_filtered(&query)).expect("filtered page");
        assert_eq!(
            fake.urls(),
            vec!["http://127.0.0.1:4100/api/v1/holdings/acme/assets?search=pump&category=machinery&status=in_service&unit=bay-1".to_owned()]
        );
        assert_eq!(
            page.items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<&str>>(),
            vec!["ast1"]
        );
    }

    #[test]
    fn http_list_assets_filtered_returns_empty_when_nothing_matches() {
        let body = page_body(&[row("ast1", "Pump", "machinery", "in_service")]);
        let fake = Fake::new(&body);
        let query = AssetQuery {
            term: "zzz".to_owned(),
            ..AssetQuery::default()
        };
        let page = run(port(fake.clone()).list_assets_filtered(&query)).expect("filtered page");
        assert!(page.items.is_empty());
        assert_eq!(
            fake.urls(),
            vec!["http://127.0.0.1:4100/api/v1/holdings/acme/assets?search=zzz".to_owned()]
        );
    }

    #[test]
    fn http_list_assets_filtered_rejects_overlong_without_request() {
        let fake = Fake::new(&page_body(&[]));
        let query = AssetQuery {
            term: "x".repeat(201),
            ..AssetQuery::default()
        };
        let err = run(port(fake.clone()).list_assets_filtered(&query))
            .expect_err("overlong term must fail");
        assert!(matches!(err, AssetsError::Invalid(_)));
        assert!(fake.urls().is_empty());
    }

    #[test]
    fn http_list_assets_filtered_keeps_server_descendant_match() {
        let body = page_body(&[row("ast1", "Pump", "machinery", "in_service")]);
        let fake = Fake::new(&body);
        let query = AssetQuery {
            term: "pump".to_owned(),
            category: "machinery".to_owned(),
            status: "in_service".to_owned(),
            unit: "branch-9".to_owned(),
        };
        let page = run(port(fake.clone()).list_assets_filtered(&query)).expect("filtered page");
        assert_eq!(
            page.items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<&str>>(),
            vec!["ast1"]
        );
        assert_eq!(
            fake.urls(),
            vec!["http://127.0.0.1:4100/api/v1/holdings/acme/assets?search=pump&category=machinery&status=in_service&unit=branch-9".to_owned()]
        );
    }

    #[test]
    fn http_list_assets_filtered_drops_custodian_only_term_match() {
        let body = page_body(&[row("ast1", "Pump", "machinery", "in_service")]);
        let fake = Fake::new(&body);
        let query = AssetQuery {
            term: "nok".to_owned(),
            category: String::new(),
            status: String::new(),
            unit: "branch-9".to_owned(),
        };
        let page = run(port(fake.clone()).list_assets_filtered(&query)).expect("filtered page");
        assert!(page.items.is_empty());
        assert_eq!(
            fake.urls(),
            vec!["http://127.0.0.1:4100/api/v1/holdings/acme/assets?search=nok&unit=branch-9".to_owned()]
        );
    }

    #[test]
    fn http_list_assets_filtered_drops_placement_only_term_match() {
        let body = page_body(&[row("ast1", "Pump", "machinery", "in_service")]);
        let fake = Fake::new(&body);
        let query = AssetQuery {
            term: "bay".to_owned(),
            category: String::new(),
            status: String::new(),
            unit: "branch-9".to_owned(),
        };
        let page = run(port(fake.clone()).list_assets_filtered(&query)).expect("filtered page");
        assert!(page.items.is_empty());
        assert_eq!(
            fake.urls(),
            vec!["http://127.0.0.1:4100/api/v1/holdings/acme/assets?search=bay&unit=branch-9".to_owned()]
        );
    }

    #[derive(Clone)]
    struct PagedFake {
        first: String,
        rest: String,
        calls: Arc<Mutex<Vec<String>>>,
    }

    impl PagedFake {
        fn new(first: &str, rest: &str) -> Self {
            Self {
                first: first.to_owned(),
                rest: rest.to_owned(),
                calls: Arc::new(Mutex::new(Vec::new())),
            }
        }

        fn urls(&self) -> Vec<String> {
            self.calls.lock().expect("calls lock").clone()
        }
    }

    impl Transport for PagedFake {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("calls lock").push(url.to_owned());
            let body = if url.contains("cursor=") {
                &self.rest
            } else {
                &self.first
            };
            Ok(TransportResponse {
                status: 200,
                body: body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("post is not used by asset filters".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by asset filters".to_owned())
        }
    }

    fn paged_port(fake: PagedFake) -> HttpAssetsPort<PagedFake> {
        HttpAssetsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            fake,
        )
    }

    fn paged_body(rows: &[String], next: Option<&str>, has_more: bool) -> String {
        let next = next.map_or_else(|| "null".to_owned(), |value| format!("\"{value}\""));
        format!(
            "{{\"data\":{{\"items\":[{}],\"canCreate\":false,\"nextCursor\":{},\"hasMore\":{}}},\"context\":{{}}}}",
            rows.join(","),
            next,
            has_more
        )
    }

    #[test]
    fn http_list_assets_filtered_reaches_match_on_later_page() {
        let first = paged_body(
            &[row("ast1", "Desk", "office", "registered")],
            Some("c2"),
            true,
        );
        let rest = paged_body(
            &[
                row("ast1", "Desk", "office", "registered"),
                row("ast2", "Pump", "machinery", "in_service"),
                row("ast3", "Valve pump", "machinery", "retired"),
            ],
            None,
            false,
        );
        let fake = PagedFake::new(&first, &rest);
        let query = AssetQuery {
            term: "pump".to_owned(),
            category: "machinery".to_owned(),
            status: "in_service".to_owned(),
            unit: String::new(),
        };
        let page = run(paged_port(fake.clone()).list_assets_filtered(&query))
            .expect("filtered page");
        assert_eq!(
            page.items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<&str>>(),
            vec!["ast2"]
        );
        assert_eq!(
            fake.urls(),
            vec![
                "http://127.0.0.1:4100/api/v1/holdings/acme/assets?search=pump&category=machinery&status=in_service".to_owned(),
                "http://127.0.0.1:4100/api/v1/holdings/acme/assets?search=pump&category=machinery&status=in_service&cursor=c2".to_owned(),
            ]
        );
        let all = run(paged_port(PagedFake::new(&first, &rest)).list_assets())
            .expect("full page");
        assert_eq!(
            all.items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<&str>>(),
            vec!["ast1", "ast2", "ast3"]
        );
    }

    #[test]
    fn http_list_assets_rejects_cyclic_next_cursor() {
        let body = paged_body(
            &[row("ast1", "Pump", "machinery", "in_service")],
            Some("c1"),
            true,
        );
        let fake = Fake::new(&body);
        let err = run(port(fake.clone()).list_assets()).expect_err("cycle must fail");
        assert_eq!(
            err,
            AssetsError::Unavailable("asset list pagination cycle".to_owned())
        );
        assert_eq!(
            fake.urls(),
            vec![
                "http://127.0.0.1:4100/api/v1/holdings/acme/assets".to_owned(),
                "http://127.0.0.1:4100/api/v1/holdings/acme/assets?cursor=c1".to_owned(),
            ]
        );
    }

    #[test]
    fn http_list_assets_rejects_has_more_without_cursor() {
        let body = paged_body(
            &[row("ast1", "Pump", "machinery", "in_service")],
            None,
            true,
        );
        let fake = Fake::new(&body);
        let err = run(port(fake.clone()).list_assets()).expect_err("cursorless page must fail");
        assert!(matches!(err, AssetsError::Unavailable(_)));
        assert_eq!(fake.urls().len(), 1);
    }

    fn work_row(id: &str) -> String {
        format!(
            "{{\"id\":\"{id}\",\"title\":\"Inspection\",\"asset_code\":\"AST-1\",\"asset_name\":\"Pump\",\"priority\":\"normal\",\"status\":\"open\",\"owner_name\":\"Owner\",\"scheduled_at\":null}}"
        )
    }

    fn work_paged_body(rows: &[String], next: Option<&str>, has_more: bool) -> String {
        let next = next.map_or_else(|| "null".to_owned(), |value| format!("\"{value}\""));
        format!(
            "{{\"data\":{{\"items\":[{}],\"canCreate\":false,\"nextCursor\":{},\"hasMore\":{}}},\"context\":{{}}}}",
            rows.join(","),
            next,
            has_more
        )
    }

    #[test]
    fn http_list_work_follows_cursor_and_dedups() {
        let first = work_paged_body(&[work_row("work-1")], Some("c2"), true);
        let rest = work_paged_body(
            &[work_row("work-1"), work_row("work-2")],
            None,
            false,
        );
        let fake = PagedFake::new(&first, &rest);
        let page = run(paged_port(fake.clone()).list_work()).expect("work page");
        assert_eq!(
            page.items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<&str>>(),
            vec!["work-1", "work-2"]
        );
        assert_eq!(
            fake.urls(),
            vec![
                "http://127.0.0.1:4100/api/v1/holdings/acme/maintenance".to_owned(),
                "http://127.0.0.1:4100/api/v1/holdings/acme/maintenance?cursor=c2".to_owned(),
            ]
        );
    }

    #[test]
    fn http_list_work_rejects_cyclic_next_cursor() {
        let body = work_paged_body(&[work_row("work-1")], Some("c1"), true);
        let fake = Fake::new(&body);
        let err = run(port(fake.clone()).list_work()).expect_err("cycle must fail");
        assert_eq!(
            err,
            AssetsError::Unavailable("work list pagination cycle".to_owned())
        );
        assert_eq!(fake.urls().len(), 2);
    }

    #[test]
    fn http_list_work_rejects_has_more_without_cursor() {
        let body = work_paged_body(&[work_row("work-1")], None, true);
        let fake = Fake::new(&body);
        let err = run(port(fake.clone()).list_work()).expect_err("cursorless page must fail");
        assert!(matches!(err, AssetsError::Unavailable(_)));
        assert_eq!(fake.urls().len(), 1);
    }

    #[test]
    fn asset_matches_query_searches_fields_and_requires_exact_category_status() {
        let item = asset("ast1", "Water Pump", "machinery", "in_service");
        let by_term = AssetQuery {
            term: "PUMP".to_owned(),
            ..AssetQuery::default()
        };
        assert!(asset_matches_query(&item, &by_term));
        let wrong_category = AssetQuery {
            category: "office".to_owned(),
            ..AssetQuery::default()
        };
        assert!(!asset_matches_query(&item, &wrong_category));
        let wrong_status = AssetQuery {
            status: "retired".to_owned(),
            ..AssetQuery::default()
        };
        assert!(!asset_matches_query(&item, &wrong_status));
        assert!(asset_matches_query(&item, &AssetQuery::default()));
        let by_unit = AssetQuery {
            unit: "bay-1".to_owned(),
            ..AssetQuery::default()
        };
        assert!(asset_matches_query(&item, &by_unit));
        let long = AssetQuery {
            term: "x".repeat(201),
            ..AssetQuery::default()
        };
        assert!(!asset_matches_query(&item, &long));
        let padded = AssetQuery {
            category: "  machinery  ".to_owned(),
            status: "  in_service  ".to_owned(),
            ..AssetQuery::default()
        };
        assert!(asset_matches_query(&item, &padded));
        let by_code = AssetQuery {
            term: "AST1".to_owned(),
            ..AssetQuery::default()
        };
        assert!(asset_matches_query(&item, &by_code));
        let by_state = AssetQuery {
            term: "service".to_owned(),
            ..AssetQuery::default()
        };
        assert!(asset_matches_query(&item, &by_state));
        let by_category_text = AssetQuery {
            term: "machinery".to_owned(),
            ..AssetQuery::default()
        };
        assert!(!asset_matches_query(&item, &by_category_text));
        let by_condition = AssetQuery {
            term: "good".to_owned(),
            ..AssetQuery::default()
        };
        assert!(!asset_matches_query(&item, &by_condition));
        let by_placement = AssetQuery {
            term: "bay".to_owned(),
            ..AssetQuery::default()
        };
        assert!(!asset_matches_query(&item, &by_placement));
        let by_custodian = AssetQuery {
            term: "nok".to_owned(),
            ..AssetQuery::default()
        };
        assert!(!asset_matches_query(&item, &by_custodian));
        let descendant_unit = AssetQuery {
            term: "pump".to_owned(),
            unit: "branch-9".to_owned(),
            ..AssetQuery::default()
        };
        assert!(asset_matches_query(&item, &descendant_unit));
    }

    struct Stub {
        items: Vec<Asset>,
    }

    impl AssetsPort for Stub {
        fn list_assets<'a>(&'a self) -> Fut<'a, AssetPage> {
            Box::pin(async move {
                Ok(AssetPage {
                    items: self.items.clone(),
                })
            })
        }

        fn get_asset<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Asset>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_work<'a>(&'a self) -> Fut<'a, WorkPage> {
            Box::pin(async move { Ok(WorkPage { items: Vec::new() }) })
        }

        fn get_work<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Work>> {
            Box::pin(async move { Ok(None) })
        }
    }

    #[test]
    fn default_filtered_list_reaches_matches_past_first_page() {
        let items = (0..30)
            .map(|index| {
                let name = if index == 29 { "Pump" } else { "Desk" };
                asset(&format!("ast{index}"), name, "office", "registered")
            })
            .collect::<Vec<Asset>>();
        let page = run(Stub { items }.list_assets_filtered(&AssetQuery {
            term: "pump".to_owned(),
            ..AssetQuery::default()
        }))
        .expect("filtered page");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "ast29");
        let first = page_items(&page.items, 0);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].id, "ast29");
    }
}

#[cfg(test)]
mod financial_detail_view_tests {
    use super::*;

    fn workspace(can_register_physical: Option<bool>) -> Value {
        let mut value = serde_json::json!({
            "contextKey": null,
            "canReadPhysicalRegister": true,
            "detail": {
                "asset": {
                    "id": "fa1",
                    "version": 1,
                    "assetNumber": "FA-1",
                    "name": "Pump",
                    "status": "in_service",
                    "currency": "THB",
                    "costMinor": 1000,
                    "bookValueMinor": 1000,
                    "chartId": "ch1",
                    "accountId": "acc1",
                    "depreciationAccountId": null,
                    "depreciationExpenseAccountId": null,
                    "residualMinor": 0,
                    "usefulLifeMonths": 60,
                    "inServiceDate": "2026-01-15",
                    "accumulatedDepreciationMinor": 0,
                    "activationJournalId": null,
                    "canEdit": false,
                    "canCancel": false,
                    "canRecognize": false,
                    "canPrepareDisposal": false
                },
                "disposals": [],
                "events": [],
                "depreciations": [],
                "physicalLinks": []
            },
            "accounts": [],
            "periods": [],
            "dimensions": [],
            "dimensionValues": []
        });
        if let Some(flag) = can_register_physical {
            value["canRegisterPhysical"] = Value::Bool(flag);
        }
        value
    }

    fn prerequisites() -> Value {
        serde_json::from_str(
            r#"{"available":true,"contextKey":null,"unavailableReason":null,"canCreateChart":false,"canCreateAccount":false,"canCreatePeriod":false,"canConfirmRate":false,"charts":[],"accounts":[],"periods":[],"rates":[]}"#,
        )
        .expect("prerequisites")
    }

    #[test]
    fn financial_detail_view_carries_trusted_can_register_physical() {
        let allowed = workspace(Some(true));
        assert!(
            financial_detail_view_of(&allowed, &prerequisites())
                .expect("allowed detail")
                .can_register_physical
        );
        let denied = workspace(Some(false));
        assert!(
            !financial_detail_view_of(&denied, &prerequisites())
                .expect("denied detail")
                .can_register_physical
        );
        let absent = workspace(None);
        assert!(
            !financial_detail_view_of(&absent, &prerequisites())
                .expect("absent detail")
                .can_register_physical
        );
    }

    #[test]
    fn financial_detail_view_pins_physical_links_to_register_read_flag() {
        let link = r#"{"id":"ast1","code":"AST-1","name":"Pump","status":"in_service","version":4}"#;
        let linked = |read_flag: &str| -> Value {
            let raw = workspace(Some(false))
                .to_string()
                .replace(
                    "\"canReadPhysicalRegister\":true",
                    &format!("\"canReadPhysicalRegister\":{read_flag}"),
                )
                .replace("\"physicalLinks\":[]", &format!("\"physicalLinks\":[{link}]"));
            serde_json::from_str(&raw).expect("linked workspace")
        };
        let err = financial_detail_view_of(&linked("false"), &prerequisites())
            .expect_err("denied register read with links");
        assert_eq!(
            err,
            AssetsError::Unavailable("financial physical link register mismatch".to_owned())
        );
        let allowed = financial_detail_view_of(&linked("true"), &prerequisites())
            .expect("allowed register read with links");
        assert_eq!(allowed.physical_links.len(), 1);
        assert_eq!(allowed.physical_links[0].code, "AST-1");
        let denied_empty = workspace(Some(false))
            .to_string()
            .replace(
                "\"canReadPhysicalRegister\":true",
                "\"canReadPhysicalRegister\":false",
            );
        let denied_empty: Value = serde_json::from_str(&denied_empty).expect("denied workspace");
        assert!(
            financial_detail_view_of(&denied_empty, &prerequisites())
                .expect("denied register read without links")
                .physical_links
                .is_empty()
        );
    }
}

#[cfg(test)]
mod plan_contract_tests {
    use super::*;
    use std::task::{Context as TaskContext, Poll, Waker};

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

    struct Rec {
        body: String,
    }

    impl Transport for Rec {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: self.body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by plan commands".to_owned())
        }
    }

    fn port(body: &str) -> HttpAssetsPort<Rec> {
        let context =
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context");
        HttpAssetsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            Rec {
                body: body.to_owned(),
            },
        )
        .with_context(context)
    }

    fn plan_row() -> Value {
        serde_json::from_str(
            r#"{"id":"plan1","company_id":"co1","branch_id":"b1","department_id":null,"asset_id":"ast1","title":"Weekly inspection","priority":"high","owner_id":"u2","interval_days":7,"time_zone":"Asia/Bangkok","first_due_local":"2026-01-05T09:00","next_due_local":"2026-01-05T09:00","next_due_at":1767229200000,"lead_days":7,"status":"draft","version":2,"created_by":"u9","edited_by":"u9","approved_by":null,"approved_at":null,"created_at":1767229200000,"updated_at":1767229200000,"asset_code":"AST-1","asset_name":"Pump","owner_name":"Sam","owner_eligible":1}"#,
        )
        .expect("plan row")
    }

    fn variant(row: &Value, key: &str, value: Value) -> Value {
        let mut row = row.clone();
        row.as_object_mut()
            .expect("plan object")
            .insert(key.to_owned(), value);
        row
    }

    #[test]
    fn plan_row_accepts_valid_contract_row() {
        let plan = plan_of(&plan_row()).expect("valid plan row");
        assert_eq!(plan.id, "plan1");
        assert_eq!(plan.priority, "high");
        assert_eq!(plan.state, "draft");
        assert_eq!(plan.interval_days, 7);
        assert_eq!(plan.lead_days, 7);
    }

    #[test]
    fn plan_row_rejects_values_outside_owner_contract() {
        let valid = plan_row();
        let malformed = AssetsError::Unavailable("malformed plan row".to_owned());
        for row in [
            variant(&valid, "priority", Value::String("urgent".to_owned())),
            variant(&valid, "status", Value::String("archived".to_owned())),
            variant(&valid, "interval_days", serde_json::json!(0)),
            variant(&valid, "lead_days", serde_json::json!(-1)),
            variant(&valid, "asset_id", Value::String(String::new())),
            variant(&valid, "owner_id", Value::String(String::new())),
            variant(&valid, "created_by", Value::String(String::new())),
            variant(&valid, "edited_by", Value::String(String::new())),
        ] {
            assert_eq!(plan_of(&row).expect_err("contract violation"), malformed);
        }
    }

    #[test]
    fn list_plans_parses_array_and_rejects_over_contract_bound() {
        let valid = port(&format!(
            r#"{{"data":[{}],"context":{{}}}}"#,
            serde_json::to_string(&plan_row()).expect("plan row json")
        ));
        let page = run(valid.list_plans()).expect("plan list");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "plan1");
        let rows: Vec<Value> = (0..301).map(|_| plan_row()).collect();
        let over = port(&format!(
            r#"{{"data":{},"context":{{}}}}"#,
            serde_json::to_string(&Value::Array(rows)).expect("plan list json")
        ));
        assert_eq!(
            run(over.list_plans()).expect_err("over-bound plan list"),
            malformed("plan")
        );
    }

    #[test]
    fn generate_receipt_requires_generated_work_fields() {
        let request = PlanChangeRequest {
            expected_version: 2,
            reason: "Reviewed plan".to_owned(),
            idempotency_key: "assets-test-key-0001".to_owned(),
        };
        let bare = port(
            r#"{"data":{"id":"plan1","version":3,"status":"active"},"context":{}}"#,
        );
        assert_eq!(
            run(bare.generate_plan("plan1", &request)).expect_err("bare generate receipt"),
            AssetsError::Unavailable("plan command receipt mismatch".to_owned())
        );
        let full = port(
            r#"{"data":{"id":"plan1","version":3,"status":"active","workOrderId":"maintenance-assets-test-key-0001:work","nextDueAt":1767836400000,"nextDueLocal":"2026-01-12T09:00"},"context":{}}"#,
        );
        let outcome = run(full.generate_plan("plan1", &request)).expect("full generate receipt");
        assert_eq!(
            outcome.work_order_id.as_deref(),
            Some("maintenance-assets-test-key-0001:work")
        );
        assert_eq!(outcome.next_due_at, Some(1_767_836_400_000));
    }
}

#[cfg(test)]
mod doc_content_url_tests {
    use super::*;

    struct Null;

    impl Transport for Null {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used".to_owned())
        }
    }

    #[test]
    fn doc_content_url_binds_api_base_and_rejects_unusable_link_ids() {
        let port = HttpAssetsPort::new("http://127.0.0.1:4100/", "acme", vec![], Null);
        assert_eq!(
            port.doc_content_url(" link-1 "),
            Some(
                "http://127.0.0.1:4100/api/v1/holdings/acme/attachment-links/link-1/content?variant=original"
                    .to_owned()
            )
        );
        assert_eq!(port.doc_content_url("  "), None);
        assert_eq!(port.doc_content_url("a\u{1}b"), None);
        assert_eq!(port.doc_content_url(&"a".repeat(201)), None);
        let unscoped = HttpAssetsPort::new("http://127.0.0.1:4100", "", vec![], Null);
        assert_eq!(unscoped.doc_content_url("link-1"), None);
    }
}

#[cfg(test)]
mod financial_period_tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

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

    #[derive(Clone)]
    struct Rec {
        body: String,
        posts: Arc<Mutex<usize>>,
    }

    impl Transport for Rec {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            *self.posts.lock().expect("posts lock") += 1;
            Ok(TransportResponse {
                status: 200,
                body: self.body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by period commands".to_owned())
        }
    }

    fn port(body: &str) -> (HttpAssetsPort<Rec>, Arc<Mutex<usize>>) {
        let posts = Arc::new(Mutex::new(0));
        let context =
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context");
        let port = HttpAssetsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            Rec {
                body: body.to_owned(),
                posts: posts.clone(),
            },
        )
        .with_context(context);
        (port, posts)
    }

    fn request(start: &str, end: &str) -> FinancialPeriodRequest {
        FinancialPeriodRequest {
            context_key: "a".repeat(64),
            name: "2026-02".to_owned(),
            start_date: start.to_owned(),
            end_date: end.to_owned(),
            idempotency_key: "assets-test-key-0001".to_owned(),
        }
    }

    fn receipt(start: &str, end: &str) -> String {
        format!(
            r#"{{"data":{{"id":"period-assets-test-key-0001","companyId":"co1","name":"2026-02","startDate":"{start}","endDate":"{end}","state":"open","version":0}},"context":{{}}}}"#
        )
    }

    #[test]
    fn backwards_period_is_rejected_before_any_post() {
        let (port, posts) = port(&receipt("2026-02-01", "2026-01-01"));
        let error = run(port.create_financial_period(&request("2026-02-01", "2026-01-01")))
            .expect_err("backwards period");
        assert_eq!(
            error,
            AssetsError::Invalid("Period end must be on or after its start.".to_owned())
        );
        assert_eq!(*posts.lock().expect("posts lock"), 0);
    }

    #[test]
    fn forward_and_single_day_periods_post_and_read_back() {
        for (start, end) in [("2026-01-01", "2026-01-31"), ("2026-01-01", "2026-01-01")] {
            let (port, posts) = port(&receipt(start, end));
            let outcome = run(port.create_financial_period(&request(start, end)))
                .expect("period receipt");
            assert_eq!(outcome.id, "period-assets-test-key-0001");
            assert_eq!(outcome.start_date, start);
            assert_eq!(outcome.end_date, end);
            assert_eq!(outcome.state, "open");
            assert_eq!(outcome.version, 0);
            assert_eq!(*posts.lock().expect("posts lock"), 1);
        }
    }
}
