use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use erpx_client::wire::{error_code, error_message, escape, public_headers};
use erpx_client::{Context, ContextIdentity, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: String,
    pub issue: String,
    pub site: String,
    pub status: String,
    pub technician: String,
    pub scheduled_at: Option<i64>,
    pub version: i64,
    pub exception_reason: String,
    pub can_work: bool,
    pub can_release_billing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exception {
    pub id: String,
    pub title: String,
    pub issue: String,
    pub status: String,
    pub priority: String,
    pub area: String,
    pub source_id: String,
    pub version: i64,
    pub resolved_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobPage {
    pub items: Vec<Job>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExceptionPage {
    pub items: Vec<Exception>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkItem {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub responsible_queue: String,
    pub relationships: Vec<String>,
    pub next_action: Option<String>,
    pub due_at: Option<i64>,
    pub blocker: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkPage {
    pub items: Vec<WorkItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reservation {
    pub id: String,
    pub order_id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
    pub consumed_milli: i64,
    pub released_milli: i64,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueAllocation {
    pub lot_id: String,
    pub quantity_milli: i64,
    pub balance_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub reservation_id: String,
    pub consumption_id: String,
    pub journal_id: String,
    pub quantity_milli: i64,
    pub cost_minor: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct JobDetail {
    pub job: Job,
    pub can_use_parts: bool,
    pub can_edit_visit_files: bool,
    pub parts: Vec<Value>,
    pub consumptions: Vec<Value>,
    pub history: Vec<Value>,
    pub stock: Vec<Value>,
    pub lots: Vec<Value>,
    pub billing: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartRow {
    pub sku: String,
    pub quantity_milli: i64,
    pub consumed_milli: i64,
    pub released_milli: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Consumption {
    pub product_name: String,
    pub quantity_milli: i64,
    pub currency: String,
    pub value_minor: i64,
    pub journal_status: String,
    pub journal_href: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Billing {
    pub currency: String,
    pub amount_minor: i64,
    pub status: String,
    pub invoice_href: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingReleaseReceipt {
    pub job: Job,
    pub invoice_href: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEntry {
    pub version: i64,
    pub action: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DispatchRoster {
    pub people: Vec<Person>,
    pub can_write: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    pub id: String,
    pub name: String,
    pub area: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OpenContext {
    pub policies: Vec<Policy>,
    pub people: Vec<Person>,
    pub can_write: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispatchAction {
    Schedule,
    Dispatch,
    Start,
}

impl DispatchAction {
    pub fn wire(self) -> &'static str {
        match self {
            DispatchAction::Schedule => "schedule",
            DispatchAction::Dispatch => "dispatch",
            DispatchAction::Start => "start",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DispatchAction::Schedule => "Schedule visit",
            DispatchAction::Dispatch => "Dispatch technician",
            DispatchAction::Start => "Start visit",
        }
    }

    pub fn allows(self, status: &str) -> bool {
        match self {
            DispatchAction::Schedule => matches!(status, "open" | "scheduled"),
            DispatchAction::Dispatch => status == "scheduled",
            DispatchAction::Start => status == "dispatched",
        }
    }

    pub fn needs_schedule(self) -> bool {
        matches!(self, DispatchAction::Schedule)
    }

    pub fn status(self) -> &'static str {
        match self {
            DispatchAction::Schedule => "scheduled",
            DispatchAction::Dispatch => "dispatched",
            DispatchAction::Start => "in_visit",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExceptionDetail {
    pub exception: Exception,
    pub owner_id: Option<String>,
    pub policy_id: Option<String>,
    pub actor_id: Option<String>,
    pub can_write: bool,
    pub can_review: bool,
    pub history: Vec<Value>,
    pub source: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Support {
    pub id: String,
    pub title: String,
    pub issue: String,
    pub status: String,
    pub source_kind: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SupportDetail {
    pub support: Support,
    pub managed_in_field_service: bool,
    pub history: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relation {
    pub id: String,
    pub source_type: String,
    pub source_id: String,
    pub target_type: String,
    pub target_id: String,
    pub relation: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub id: String,
    pub title: String,
    pub status: String,
    pub source_id: String,
    pub source_title: String,
    pub source_href: String,
    pub owner_id: String,
    pub owner_name: Option<String>,
    pub owner_eligible: bool,
    pub due_at: i64,
    pub version: i64,
    pub completion_evidence: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CollabPage {
    pub relations: Vec<Relation>,
    pub cards: Vec<Card>,
    pub people: Vec<Person>,
    pub can_write: bool,
    pub can_review: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollabReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboxItem {
    pub id: String,
    pub event_id: String,
    pub delivered_at: i64,
    pub read_at: Option<i64>,
    pub archived_at: Option<i64>,
    pub source_type: String,
    pub source_id: String,
    pub source_version: i64,
    pub category: String,
    pub preview: String,
    pub href: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboxPage {
    pub items: Vec<InboxItem>,
    pub can_write: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboxReceipt {
    pub id: String,
    pub read_at: Option<i64>,
    pub archived_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleOption {
    pub assignment_id: String,
    pub assignment_version: i64,
    pub role: String,
    pub label: String,
    pub href: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleChoices {
    pub company_id: String,
    pub user_id: String,
    pub revision: i64,
    pub selected_id: Option<String>,
    pub selected_version: Option<i64>,
    pub options: Vec<WorkRoleOption>,
}

fn work_role_href_ok(value: &str) -> bool {
    !value.is_empty()
        && value.starts_with('/')
        && !value.starts_with("//")
        && value
            .chars()
            .all(|ch| ch != ' ' && !ch.is_control() && ch != '\\')
}

pub fn work_role_selected_href(choices: &WorkRoleChoices, company_id: &str) -> Option<String> {
    if choices.company_id != company_id {
        return None;
    }
    let selected_id = choices.selected_id.as_deref()?;
    let selected_version = choices.selected_version?;
    choices
        .options
        .iter()
        .find(|option| {
            option.assignment_id == selected_id
                && option.assignment_version == selected_version
                && work_role_href_ok(&option.href)
        })
        .map(|option| option.href.clone())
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
        } else {
            return None;
        }
        return Some(href.clone());
    }
    let head = href.split(['/', '?', '#']).next().unwrap_or_default();
    if head.contains(':') || expected_origin.is_some() || head.is_empty() {
        return None;
    }
    Some(href.clone())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InboxAct {
    MarkRead,
    MarkUnread,
    Archive,
    Restore,
}

impl InboxAct {
    pub fn patch(self) -> (Option<bool>, Option<bool>) {
        match self {
            InboxAct::MarkRead => (Some(true), None),
            InboxAct::MarkUnread => (Some(false), None),
            InboxAct::Archive => (None, Some(true)),
            InboxAct::Restore => (None, Some(false)),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            InboxAct::MarkRead => "Mark read",
            InboxAct::MarkUnread => "Mark unread",
            InboxAct::Archive => "Archive",
            InboxAct::Restore => "Restore",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomerCurrency {
    pub code: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomerReference {
    pub id: String,
    pub code: String,
    pub name: String,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomerPreparation {
    pub company_id: String,
    pub available: bool,
    pub context_key: Option<String>,
    pub can_create: bool,
    pub currencies: Vec<CustomerCurrency>,
    pub customers: Vec<CustomerReference>,
    pub unavailable_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomerConfirmation {
    pub command_id: String,
    pub company_id: String,
    pub id: String,
    pub status: String,
    pub code: String,
    pub name: String,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartsChart {
    pub id: String,
    pub name: String,
    pub base_currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartsAccount {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub control_kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartsMapping {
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

impl PartsMapping {
    pub fn account_ids(&self) -> [&str; 9] {
        [
            &self.receivable_account_id,
            &self.payable_account_id,
            &self.revenue_account_id,
            &self.inventory_account_id,
            &self.clearing_account_id,
            &self.cogs_account_id,
            &self.input_tax_account_id,
            &self.output_tax_account_id,
            &self.cash_account_id,
        ]
    }

    pub fn set_account(&mut self, index: usize, id: &str) {
        match index {
            0 => self.receivable_account_id = id.to_owned(),
            1 => self.payable_account_id = id.to_owned(),
            2 => self.revenue_account_id = id.to_owned(),
            3 => self.inventory_account_id = id.to_owned(),
            4 => self.clearing_account_id = id.to_owned(),
            5 => self.cogs_account_id = id.to_owned(),
            6 => self.input_tax_account_id = id.to_owned(),
            7 => self.output_tax_account_id = id.to_owned(),
            8 => self.cash_account_id = id.to_owned(),
            _ => {}
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesIdentity {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovedDefaults {
    pub id: String,
    pub version: i64,
    pub chart_id: String,
    pub currency: String,
    pub receivable_account_id: String,
    pub revenue_account_id: String,
    pub tax_account_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartsSetup {
    pub company_id: String,
    pub available: bool,
    pub schema_available: bool,
    pub configured: Option<bool>,
    pub source_ready: bool,
    pub version: Option<i64>,
    pub can_configure: bool,
    pub can_confirm_existing: bool,
    pub context_key: Option<String>,
    pub configuration: Option<PartsMapping>,
    pub charts: Vec<PartsChart>,
    pub accounts: Vec<PartsAccount>,
    pub expected_sales_defaults: Option<SalesIdentity>,
    pub approved_sales_defaults: Option<ApprovedDefaults>,
    pub unavailable_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartsReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrereqPeriod {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrereqRate {
    pub id: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub confirmed_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartsPrerequisites {
    pub company_id: String,
    pub available: bool,
    pub configured: Option<bool>,
    pub context_key: Option<String>,
    pub can_create_chart: bool,
    pub can_create_account: bool,
    pub can_create_period: bool,
    pub can_confirm_rate: bool,
    pub charts: Vec<PartsChart>,
    pub accounts: Vec<PartsAccount>,
    pub periods: Vec<PrereqPeriod>,
    pub rates: Vec<PrereqRate>,
    pub unavailable_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrereqChartReceipt {
    pub id: String,
    pub name: String,
    pub base_currency: String,
    pub accounting_basis: String,
    pub company_id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrereqAccountReceipt {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub parent_id: Option<String>,
    pub currency: String,
    pub is_control: bool,
    pub control_kind: String,
    pub company_id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrereqPeriodReceipt {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub company_id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrereqRateReceipt {
    pub id: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub confirmed_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agreement {
    pub id: String,
    pub title: String,
    pub status: String,
    pub version: i64,
    pub customer_id: String,
    pub customer_name: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub asset_id: Option<String>,
    pub asset_code: Option<String>,
    pub start_date: String,
    pub end_date: String,
    pub currency: String,
    pub visit_rate_minor: i64,
    pub warranty_discount_bps: i64,
    pub can_review: bool,
    pub can_activate: bool,
    pub can_reject: bool,
    pub can_retire: bool,
    pub can_request: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgreementNode {
    pub id: String,
    pub kind: String,
    pub display_name: String,
    pub branch_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgreementAsset {
    pub id: String,
    pub code: String,
    pub name: String,
    pub version: i64,
    pub branch_id: String,
    pub department_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgreementWorkspace {
    pub workspace_key: String,
    pub can_create_agreement: bool,
    pub can_use_asset_references: bool,
    pub scope_branch_id: Option<String>,
    pub scope_department_id: Option<String>,
    pub agreements: Vec<Agreement>,
    pub customers: Vec<CustomerReference>,
    pub nodes: Vec<AgreementNode>,
    pub assets: Vec<AgreementAsset>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgreementReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestReceipt {
    pub id: String,
    pub ticket_id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketReference {
    pub id: String,
    pub title: String,
    pub version: i64,
    pub customer_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderCreateSource {
    pub can_create_order: bool,
    pub can_use_asset_references: bool,
    pub tickets: Vec<TicketReference>,
    pub agreements: Vec<Agreement>,
    pub assets: Vec<AgreementAsset>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderCreateReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutiveMetric {
    Open,
    Billing,
    Completion,
}

impl ExecutiveMetric {
    pub const ALL: [ExecutiveMetric; 3] = [
        ExecutiveMetric::Open,
        ExecutiveMetric::Billing,
        ExecutiveMetric::Completion,
    ];

    pub fn wire(self) -> &'static str {
        match self {
            ExecutiveMetric::Open => "open-service-orders",
            ExecutiveMetric::Billing => "service-billing-releases",
            ExecutiveMetric::Completion => "field-visit-completion",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ExecutiveMetric::Open => "Open service orders",
            ExecutiveMetric::Billing => "Service billing releases",
            ExecutiveMetric::Completion => "Field visit completion",
        }
    }

    pub fn breakdowns(self) -> Vec<ExecutiveBreakdown> {
        match self {
            ExecutiveMetric::Open => vec![
                ExecutiveBreakdown::Default,
                ExecutiveBreakdown::Status,
                ExecutiveBreakdown::Branch,
                ExecutiveBreakdown::Department,
            ],
            ExecutiveMetric::Billing => vec![
                ExecutiveBreakdown::Default,
                ExecutiveBreakdown::Month,
                ExecutiveBreakdown::Branch,
                ExecutiveBreakdown::Department,
            ],
            ExecutiveMetric::Completion => ExecutiveBreakdown::ALL.to_vec(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExecutiveBreakdown {
    #[default]
    Default,
    Status,
    Branch,
    Department,
    Month,
    Technician,
}

impl ExecutiveBreakdown {
    pub const ALL: [ExecutiveBreakdown; 6] = [
        ExecutiveBreakdown::Default,
        ExecutiveBreakdown::Status,
        ExecutiveBreakdown::Branch,
        ExecutiveBreakdown::Department,
        ExecutiveBreakdown::Month,
        ExecutiveBreakdown::Technician,
    ];

    pub fn wire(self) -> &'static str {
        match self {
            ExecutiveBreakdown::Default => "default",
            ExecutiveBreakdown::Status => "status",
            ExecutiveBreakdown::Branch => "branch",
            ExecutiveBreakdown::Department => "department",
            ExecutiveBreakdown::Month => "month",
            ExecutiveBreakdown::Technician => "technician",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ExecutiveBreakdown::Default => "Summary",
            ExecutiveBreakdown::Status => "By status",
            ExecutiveBreakdown::Branch => "By branch",
            ExecutiveBreakdown::Department => "By department",
            ExecutiveBreakdown::Month => "By month",
            ExecutiveBreakdown::Technician => "By technician",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveQuery {
    pub access_only: bool,
    pub metric: ExecutiveMetric,
    pub breakdown: ExecutiveBreakdown,
    pub from_at: i64,
    pub to_at: i64,
    pub search: String,
    pub before: Option<(i64, String)>,
    pub evidence_limit: Option<usize>,
}

impl ExecutiveQuery {
    pub fn probe() -> Self {
        Self {
            access_only: true,
            metric: ExecutiveMetric::Open,
            breakdown: ExecutiveBreakdown::Default,
            from_at: 0,
            to_at: 0,
            search: String::new(),
            before: None,
            evidence_limit: None,
        }
    }

    pub fn validate(&self) -> Result<(), ServiceError> {
        let day = |value: i64| {
            (-62_135_596_800_000..=253_402_214_400_000).contains(&value)
                && value.rem_euclid(86_400_000) == 0
        };
        let breakdown_ok = self.metric.breakdowns().contains(&self.breakdown);
        let cursor_ok = match &self.before {
            None => true,
            Some((at, id)) => {
                at.unsigned_abs() <= 9_007_199_254_740_991
                    && !id.is_empty()
                    && id.chars().count() <= 200
            }
        };
        let invalid = (self.access_only
            && (self.evidence_limit.is_some()
                || self.before.is_some()
                || !self.search.is_empty()))
            || !day(self.from_at)
            || !day(self.to_at)
            || self.to_at < self.from_at
            || !breakdown_ok
            || self.search.chars().count() > 200
            || !cursor_ok
            || self.evidence_limit.is_some_and(|limit| !(1..=100).contains(&limit))
            || (self.metric != ExecutiveMetric::Completion
                && (self.evidence_limit.is_some()
                    || self.before.is_some()
                    || !self.search.is_empty()));
        if invalid {
            return Err(ServiceError::Invalid(
                "Use a registered Field report and date interval.".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveRow {
    pub label: String,
    pub value: Option<String>,
    pub numerator: Option<String>,
    pub denominator: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveSource {
    pub label: String,
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveEvidenceRow {
    pub id: String,
    pub status: String,
    pub scheduled_at: Option<i64>,
    pub visit_completed_at: Option<i64>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExecutiveReport {
    Probe(bool),
    Aggregate {
        rows: Vec<ExecutiveRow>,
        sources: Vec<ExecutiveSource>,
    },
    Evidence(Vec<ExecutiveEvidenceRow>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveEvidenceQuery {
    pub from: String,
    pub to: String,
    pub currency: String,
    pub search: String,
    pub cursor: Option<String>,
    pub limit: usize,
}

impl ExecutiveEvidenceQuery {
    pub fn validate(&self) -> Result<(), ServiceError> {
        let invalid = || {
            ServiceError::Invalid("Review the Field evidence request.".into())
        };
        let from = evidence_day_number(&self.from).ok_or_else(invalid)?;
        let to = evidence_day_number(&self.to).ok_or_else(invalid)?;
        let currency_ok = self.currency.len() == 3
            && self
                .currency
                .bytes()
                .all(|b| b.is_ascii_uppercase());
        let search_ok = self.search.trim().encode_utf16().count() <= 100;
        let cursor_ok = self.cursor.as_ref().is_none_or(|cursor| {
            !cursor.trim().is_empty()
                && cursor.chars().count() <= 2000
                && !cursor.chars().any(char::is_control)
        });
        let limit_ok = (1..=50).contains(&self.limit);
        if to < from || to - from > 366 || !currency_ok || !search_ok || !cursor_ok || !limit_ok {
            return Err(invalid());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveEvidenceItem {
    pub id: String,
    pub label: String,
    pub summary: String,
    pub status: String,
    pub version: i64,
    pub href: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveEvidenceSearch {
    pub items: Vec<ExecutiveEvidenceItem>,
    pub has_more: bool,
    pub next_cursor: Option<String>,
    pub query_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveEvidenceRecord {
    pub id: String,
    pub status: String,
    pub scheduled_at: i64,
    pub visit_completed_at: Option<i64>,
    pub version: i64,
    pub href: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveEvidenceOpen {
    pub record: ExecutiveEvidenceRecord,
    pub query_hash: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgreementReviewAction {
    Activate,
    Reject,
    Retire,
}

impl AgreementReviewAction {
    pub fn wire(self) -> &'static str {
        match self {
            AgreementReviewAction::Activate => "activate",
            AgreementReviewAction::Reject => "reject",
            AgreementReviewAction::Retire => "retire",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AgreementReviewAction::Activate => "Activate",
            AgreementReviewAction::Reject => "Reject",
            AgreementReviewAction::Retire => "Retire",
        }
    }

    pub fn receipt_status(self) -> &'static str {
        match self {
            AgreementReviewAction::Activate => "active",
            AgreementReviewAction::Reject => "rejected",
            AgreementReviewAction::Retire => "retired",
        }
    }

    pub fn expected_status(self) -> &'static str {
        match self {
            AgreementReviewAction::Activate | AgreementReviewAction::Reject => "draft",
            AgreementReviewAction::Retire => "active",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialCountBranch {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialCountWarehouse {
    pub id: String,
    pub name: String,
    pub branch_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialCountProduct {
    pub id: String,
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub tracking_mode: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialCountLot {
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub manufactured_date: Option<String>,
    pub expiry_date: Option<String>,
    pub counted_quantity: String,
    pub unit_cost: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialCountDecision {
    pub action: String,
    pub reason: Option<String>,
    pub actor_name: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialCountRecord {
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
    pub lots: Vec<InitialCountLot>,
    pub journal_id: Option<String>,
    pub can_submit: bool,
    pub can_approve: bool,
    pub can_post: bool,
    pub can_reject: bool,
    pub can_cancel: bool,
    pub decisions: Vec<InitialCountDecision>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialCountReadiness {
    pub schema_available: bool,
    pub posting_configured: bool,
    pub variance_account_available: bool,
    pub posting_period_available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialCountSelection {
    pub warehouse_id: Option<String>,
    pub product_id: Option<String>,
    pub count_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialCountWorkspace {
    pub company_id: String,
    pub available: bool,
    pub currency: Option<String>,
    pub document_currency: Option<String>,
    pub context_key: Option<String>,
    pub unavailable_reason: Option<String>,
    pub can_prepare: bool,
    pub can_create_warehouse: bool,
    pub can_create_product: bool,
    pub selection: InitialCountSelection,
    pub readiness: InitialCountReadiness,
    pub branches: Vec<InitialCountBranch>,
    pub warehouses: Vec<InitialCountWarehouse>,
    pub products: Vec<InitialCountProduct>,
    pub record: Option<InitialCountRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialCountFlowPerson {
    pub user_id: String,
    pub name: String,
    pub team_id: Option<String>,
    pub team_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialCountFlowStep {
    pub key: String,
    pub action: String,
    pub role: String,
    pub allowed_roles: Vec<String>,
    pub team_name: String,
    pub primary: Option<InitialCountFlowPerson>,
    pub candidates: Vec<InitialCountFlowPerson>,
    pub status: String,
    pub blocker: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialCountFlowHistory {
    pub action: String,
    pub actor_name: String,
    pub at: i64,
    pub reason: String,
    pub step: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialCountFlow {
    pub record_id: String,
    pub record_version: i64,
    pub version: i64,
    pub defaults_revision: i64,
    pub state: String,
    pub steps: Vec<InitialCountFlowStep>,
    pub current: Option<InitialCountFlowStep>,
    pub next: Option<InitialCountFlowStep>,
    pub can_act: bool,
    pub can_manage: bool,
    pub blocker: Option<String>,
    pub history: Vec<InitialCountFlowHistory>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialCountReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialCountAssignReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockMasterReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialCountAllocation {
    pub lot_id: Option<String>,
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub manufactured_date: Option<String>,
    pub expiry_date: Option<String>,
    pub counted_quantity: String,
    pub unit_cost: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InitialCountAction {
    Submit,
    Approve,
    Post,
    Reject,
    Cancel,
}

impl InitialCountAction {
    pub const ALL: [InitialCountAction; 5] = [
        InitialCountAction::Submit,
        InitialCountAction::Approve,
        InitialCountAction::Post,
        InitialCountAction::Reject,
        InitialCountAction::Cancel,
    ];

    pub fn wire(self) -> &'static str {
        match self {
            InitialCountAction::Submit => "submit",
            InitialCountAction::Approve => "approve",
            InitialCountAction::Post => "post",
            InitialCountAction::Reject => "reject",
            InitialCountAction::Cancel => "cancel",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            InitialCountAction::Submit => "Submit for independent review",
            InitialCountAction::Approve => "Approve count",
            InitialCountAction::Post => "Review Debit/Credit and post",
            InitialCountAction::Reject => "Reject for correction",
            InitialCountAction::Cancel => "Cancel unposted count",
        }
    }

    pub fn receipt_status(self) -> &'static str {
        match self {
            InitialCountAction::Submit => "submitted",
            InitialCountAction::Approve => "approved",
            InitialCountAction::Post => "posted",
            InitialCountAction::Reject => "rejected",
            InitialCountAction::Cancel => "cancelled",
        }
    }

    pub fn allowed_on(self, record: &InitialCountRecord) -> bool {
        match self {
            InitialCountAction::Submit => record.can_submit,
            InitialCountAction::Approve => record.can_approve,
            InitialCountAction::Post => record.can_post,
            InitialCountAction::Reject => record.can_reject,
            InitialCountAction::Cancel => record.can_cancel,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardAct {
    Complete,
    Reassign,
    Cancel,
}

impl CardAct {
    pub const ALL: [CardAct; 3] = [CardAct::Complete, CardAct::Reassign, CardAct::Cancel];

    pub fn wire(self) -> &'static str {
        match self {
            CardAct::Complete => "complete",
            CardAct::Reassign => "reassign",
            CardAct::Cancel => "cancel",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CardAct::Complete => "Complete",
            CardAct::Reassign => "Reassign",
            CardAct::Cancel => "Cancel",
        }
    }

    pub fn receipt_status(self) -> &'static str {
        match self {
            CardAct::Complete => "completed",
            CardAct::Reassign => "open",
            CardAct::Cancel => "cancelled",
        }
    }

    pub fn needs_owner(self) -> bool {
        matches!(self, CardAct::Reassign)
    }

    pub fn needs_evidence(self) -> bool {
        matches!(self, CardAct::Complete)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExceptionAction {
    Acknowledge,
    Start,
    Resolve,
    Approve,
    Reject,
    Close,
    Reopen,
    Assign,
    Prioritize,
    Escalate,
    Cancel,
}

impl ExceptionAction {
    pub const ALL: [ExceptionAction; 11] = [
        ExceptionAction::Acknowledge,
        ExceptionAction::Start,
        ExceptionAction::Resolve,
        ExceptionAction::Approve,
        ExceptionAction::Reject,
        ExceptionAction::Close,
        ExceptionAction::Reopen,
        ExceptionAction::Assign,
        ExceptionAction::Prioritize,
        ExceptionAction::Escalate,
        ExceptionAction::Cancel,
    ];

    pub fn wire(self) -> &'static str {
        match self {
            ExceptionAction::Acknowledge => "acknowledge",
            ExceptionAction::Start => "start",
            ExceptionAction::Resolve => "resolve",
            ExceptionAction::Approve => "approve",
            ExceptionAction::Reject => "reject",
            ExceptionAction::Close => "close",
            ExceptionAction::Reopen => "reopen",
            ExceptionAction::Assign => "assign",
            ExceptionAction::Prioritize => "prioritize",
            ExceptionAction::Escalate => "escalate",
            ExceptionAction::Cancel => "cancel",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ExceptionAction::Acknowledge => "Acknowledge",
            ExceptionAction::Start => "Start work",
            ExceptionAction::Resolve => "Resolve",
            ExceptionAction::Approve => "Approve resolution",
            ExceptionAction::Reject => "Reject resolution",
            ExceptionAction::Close => "Close",
            ExceptionAction::Reopen => "Reopen",
            ExceptionAction::Assign => "Assign owner",
            ExceptionAction::Prioritize => "Set priority",
            ExceptionAction::Escalate => "Escalate",
            ExceptionAction::Cancel => "Cancel",
        }
    }

    pub fn manages(self) -> bool {
        matches!(
            self,
            ExceptionAction::Assign
                | ExceptionAction::Prioritize
                | ExceptionAction::Reject
                | ExceptionAction::Approve
                | ExceptionAction::Reopen
                | ExceptionAction::Cancel
        )
    }

    pub fn allows(self, status: &str) -> bool {
        match self {
            ExceptionAction::Acknowledge => status == "open",
            ExceptionAction::Start => matches!(status, "acknowledged" | "escalated"),
            ExceptionAction::Resolve => matches!(status, "in_progress" | "escalated"),
            ExceptionAction::Approve | ExceptionAction::Reject => status == "awaiting_review",
            ExceptionAction::Close => status == "resolved",
            ExceptionAction::Reopen => status == "closed",
            ExceptionAction::Assign | ExceptionAction::Cancel => {
                matches!(
                    status,
                    "open" | "acknowledged" | "in_progress" | "escalated" | "awaiting_review"
                )
            }
            ExceptionAction::Prioritize => {
                matches!(
                    status,
                    "open" | "acknowledged" | "in_progress" | "escalated"
                )
            }
            ExceptionAction::Escalate => {
                matches!(status, "open" | "acknowledged" | "in_progress")
            }
        }
    }

    pub fn result_matches(self, status: &str) -> bool {
        match self {
            ExceptionAction::Acknowledge => status == "acknowledged",
            ExceptionAction::Start | ExceptionAction::Reject | ExceptionAction::Reopen => {
                status == "in_progress"
            }
            ExceptionAction::Resolve => status == "awaiting_review",
            ExceptionAction::Approve => status == "resolved",
            ExceptionAction::Close => status == "closed",
            ExceptionAction::Escalate => status == "escalated",
            ExceptionAction::Cancel => status == "cancelled",
            ExceptionAction::Assign => matches!(
                status,
                "open" | "acknowledged" | "in_progress" | "escalated" | "awaiting_review"
            ),
            ExceptionAction::Prioritize => {
                matches!(status, "open" | "acknowledged" | "in_progress" | "escalated")
            }
        }
    }

    pub fn needs_owner(self) -> bool {
        matches!(self, ExceptionAction::Assign | ExceptionAction::Escalate)
    }

    pub fn needs_resolution(self) -> bool {
        matches!(self, ExceptionAction::Resolve)
    }

    pub fn needs_priority(self) -> bool {
        matches!(self, ExceptionAction::Prioritize)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisitPurpose {
    SitePhoto,
    TechnicianReport,
    SignedJobSheet,
    ExceptionEvidence,
}

impl VisitPurpose {
    pub const ALL: [VisitPurpose; 4] = [
        VisitPurpose::SitePhoto,
        VisitPurpose::TechnicianReport,
        VisitPurpose::SignedJobSheet,
        VisitPurpose::ExceptionEvidence,
    ];

    pub fn wire(self) -> &'static str {
        match self {
            VisitPurpose::SitePhoto => "site_photo",
            VisitPurpose::TechnicianReport => "technician_report",
            VisitPurpose::SignedJobSheet => "signed_job_sheet",
            VisitPurpose::ExceptionEvidence => "exception_evidence",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            VisitPurpose::SitePhoto => "Site photo",
            VisitPurpose::TechnicianReport => "Technician report",
            VisitPurpose::SignedJobSheet => "Signed job sheet",
            VisitPurpose::ExceptionEvidence => "Exception evidence",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            VisitPurpose::SitePhoto => {
                "Attach arrival, site-condition, or completed-work photos."
            }
            VisitPurpose::TechnicianReport => {
                "Attach the technician's service report or checklist."
            }
            VisitPurpose::SignedJobSheet => {
                "Attach the customer-confirmed or signed job sheet."
            }
            VisitPurpose::ExceptionEvidence => {
                "Attach evidence supporting an access, safety, scope, or service exception."
            }
        }
    }

    pub fn allows_pdf(self) -> bool {
        !matches!(self, VisitPurpose::SitePhoto)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisitLink {
    pub id: String,
    pub source_id: Option<String>,
    pub filename: String,
    pub media_type: String,
    pub bytes: Option<i64>,
    pub source_state: Option<String>,
    pub link_state: String,
    pub caption: Option<String>,
    pub preview_available: bool,
    pub created_at: i64,
    pub expires_at: i64,
    pub bound_at: Option<i64>,
}

impl VisitLink {
    pub fn active(&self) -> bool {
        !matches!(self.link_state.as_str(), "withdrawn" | "expired")
    }

    pub fn ready(&self) -> bool {
        self.active() && self.source_state.as_deref() == Some("available")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisitSet {
    pub id: String,
    pub target_id: String,
    pub purpose_key: String,
    pub expected_target_version: i64,
    pub required_count: i64,
    pub max_files: i64,
    pub state: String,
    pub links: Vec<VisitLink>,
}

impl VisitSet {
    pub fn active_links(&self) -> Vec<&VisitLink> {
        self.links.iter().filter(|link| link.active()).collect()
    }

    pub fn bindable(&self) -> bool {
        if self.state != "draft" {
            return false;
        }
        let active = self.active_links();
        !active.is_empty()
            && active.len() as i64 >= self.required_count
            && active.iter().all(|link| link.ready())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisitFilesPage {
    pub available: bool,
    pub items: Vec<VisitSet>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisitReservation {
    pub upload_intent_id: String,
    pub attachment_link_id: String,
    pub upload_url: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisitUpload {
    pub upload_intent_id: String,
    pub attachment_link_id: String,
    pub source_id: String,
    pub state: String,
}

pub const VISIT_UPLOAD_MAX_BYTES: i64 = 10 * 1024 * 1024;

#[derive(Clone, PartialEq, Eq)]
pub struct UploadFile {
    pub name: String,
    pub media_type: String,
    pub bytes: std::sync::Arc<Vec<u8>>,
}

impl UploadFile {
    pub fn new(name: String, media_type: String, bytes: Vec<u8>) -> Option<Self> {
        let file = Self {
            name,
            media_type,
            bytes: std::sync::Arc::new(bytes),
        };
        visit_file_shape_ok(&file).then_some(file)
    }
}

impl fmt::Debug for UploadFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UploadFile")
            .field("name", &self.name)
            .field("media_type", &self.media_type)
            .field("bytes_len", &self.bytes.len())
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct BinaryResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl fmt::Debug for BinaryResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BinaryResponse")
            .field("status", &self.status)
            .field("headers_len", &self.headers.len())
            .field("body_len", &self.body.len())
            .finish()
    }
}

pub trait BytesTransport: Send + Sync {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<TransportResponse, String>;

    fn get_bytes(
        &self,
        _url: &str,
        _headers: &[(String, String)],
    ) -> Result<BinaryResponse, String> {
        Err("Visit download refused.".to_owned())
    }

    fn save_bytes(&self, _name: &str, _body: &[u8]) -> Result<(), String> {
        Err("Visit download refused.".to_owned())
    }

    fn download_available(&self) -> bool {
        false
    }
}

fn visit_file_shape_ok(file: &UploadFile) -> bool {
    let name = file.name.trim();
    !name.is_empty()
        && name.chars().count() <= 255
        && !name.chars().any(char::is_control)
        && (1..=VISIT_UPLOAD_MAX_BYTES as usize).contains(&file.bytes.len())
}

pub fn visit_media_type(name: &str, content_type: Option<&str>) -> Option<String> {
    const MEDIA: [&str; 6] = [
        "application/pdf",
        "image/jpeg",
        "image/png",
        "image/webp",
        "image/heic",
        "image/heif",
    ];
    if let Some(content_type) = content_type {
        let lowered = content_type.trim().to_lowercase();
        if MEDIA.contains(&lowered.as_str()) {
            return Some(lowered);
        }
    }
    let lowered = name.to_lowercase();
    let media = if lowered.ends_with(".pdf") {
        "application/pdf"
    } else if lowered.ends_with(".jpg") || lowered.ends_with(".jpeg") {
        "image/jpeg"
    } else if lowered.ends_with(".png") {
        "image/png"
    } else if lowered.ends_with(".webp") {
        "image/webp"
    } else if lowered.ends_with(".heic") {
        "image/heic"
    } else if lowered.ends_with(".heif") {
        "image/heif"
    } else {
        return None;
    };
    Some(media.to_owned())
}

pub fn visit_file_ok(purpose: VisitPurpose, file: &UploadFile) -> bool {
    if !visit_file_shape_ok(file) {
        return false;
    }
    match file.media_type.as_str() {
        "image/jpeg" | "image/png" | "image/webp" | "image/heic" | "image/heif" => true,
        "application/pdf" => purpose.allows_pdf(),
        _ => false,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServiceError {
    Unauthorized,
    Forbidden,
    NotFound,
    Conflict(String, Option<String>),
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ServiceError::Unauthorized => write!(f, "unauthorized"),
            ServiceError::Forbidden => write!(f, "forbidden"),
            ServiceError::NotFound => write!(f, "not found"),
            ServiceError::Conflict(message, _) => write!(f, "conflict: {message}"),
            ServiceError::Unavailable(message) => write!(f, "unavailable: {message}"),
            ServiceError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for ServiceError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ServiceError>> + Send + 'a>>;

#[cfg(not(target_arch = "wasm32"))]
pub type VisitFilesFuture<'a> = Fut<'a, VisitFilesPage>;
#[cfg(target_arch = "wasm32")]
pub type VisitFilesFuture<'a> = Pin<Box<dyn Future<Output = Result<VisitFilesPage, ServiceError>> + 'a>>;

pub trait ServicePort: Send + Sync {
    fn scope_stamp(&self) -> String {
        String::new()
    }

    fn list_jobs<'a>(&'a self) -> Fut<'a, JobPage>;
    fn get_job<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Job>>;
    fn list_exceptions<'a>(&'a self) -> Fut<'a, ExceptionPage>;
    fn get_exception<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Exception>>;

    fn get_job_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<JobDetail>>;

    #[allow(clippy::too_many_arguments)]
    fn reserve_part<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _warehouse_id: &'a str,
        _product_id: &'a str,
        _quantity_milli: i64,
        _expires_at: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, Reservation> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Parts reservation is not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn issue_part<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reservation_id: &'a str,
        _quantity_milli: i64,
        _entry_date: Option<&'a str>,
        _allocations: &'a [IssueAllocation],
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, IssueReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Issuing a spare part is not available from this client.".to_owned(),
            ))
        })
    }

    fn dispatch_roster<'a>(&'a self) -> Fut<'a, DispatchRoster>;

    #[allow(clippy::too_many_arguments)]
    fn visit_action<'a>(
        &'a self,
        _id: &'a str,
        _action: DispatchAction,
        _expected_version: i64,
        _technician_id: Option<&'a str>,
        _scheduled_at: Option<i64>,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, Job> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Dispatch is not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn complete_visit<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _labor_minutes: i64,
        _evidence: &'a str,
        _customer_confirmation: &'a str,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, Job> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Visit completion is not available from this client.".to_owned(),
            ))
        })
    }

    fn resume_visit<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, Job> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Visit resume is not available from this client.".to_owned(),
            ))
        })
    }

    fn report_visit_exception<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, Job> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Visit exception reporting is not available from this client.".to_owned(),
            ))
        })
    }

    fn release_billing<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, BillingReleaseReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Billing release is not available from this client.".to_owned(),
            ))
        })
    }

    fn cancel_visit<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, Job> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Cancelling a service order is not available from this client.".to_owned(),
            ))
        })
    }

    fn get_exception_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ExceptionDetail>>;

    fn get_support<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SupportDetail>>;

    #[allow(clippy::too_many_arguments)]
    fn exception_action<'a>(
        &'a self,
        _id: &'a str,
        _action: ExceptionAction,
        _expected_version: i64,
        _owner_id: Option<&'a str>,
        _resolution: Option<&'a str>,
        _priority: Option<&'a str>,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, Exception> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Exception actions are not available from this client.".to_owned(),
            ))
        })
    }

    fn open_context<'a>(&'a self) -> Fut<'a, OpenContext>;

    #[allow(clippy::too_many_arguments)]
    fn open_exception<'a>(
        &'a self,
        _job_id: &'a str,
        _source_version: i64,
        _policy_id: &'a str,
        _policy_version: i64,
        _title: &'a str,
        _issue: &'a str,
        _priority: &'a str,
        _owner_id: &'a str,
        _key: &'a str,
    ) -> Fut<'a, Exception> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Opening an exception is not available from this client.".to_owned(),
            ))
        })
    }

    fn list_collaboration<'a>(&'a self) -> Fut<'a, CollabPage>;

    fn list_inbox<'a>(&'a self) -> Fut<'a, InboxPage> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Inbox is not available from this client.".to_owned(),
            ))
        })
    }

    fn list_work<'a>(&'a self) -> Fut<'a, WorkPage> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Work queue is not available from this client.".to_owned(),
            ))
        })
    }

    fn set_inbox_state<'a>(
        &'a self,
        _id: &'a str,
        _read: Option<bool>,
        _archived: Option<bool>,
        _key: &'a str,
    ) -> Fut<'a, InboxReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Inbox state changes are not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_relation<'a>(
        &'a self,
        _source_type: &'a str,
        _source_id: &'a str,
        _target_type: &'a str,
        _target_id: &'a str,
        _relation: &'a str,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, CollabReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Linking records is not available from this client.".to_owned(),
            ))
        })
    }

    fn remove_relation<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, CollabReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Removing a link is not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_card<'a>(
        &'a self,
        _source_id: &'a str,
        _title: &'a str,
        _owner_id: &'a str,
        _due_at: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, CollabReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Creating an action card is not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn change_card<'a>(
        &'a self,
        _id: &'a str,
        _action: CardAct,
        _expected_version: i64,
        _owner_id: Option<&'a str>,
        _due_at: Option<i64>,
        _evidence: Option<&'a str>,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, CollabReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Action card changes are not available from this client.".to_owned(),
            ))
        })
    }

    fn get_customer_preparation<'a>(&'a self) -> Fut<'a, CustomerPreparation> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Customer preparation is not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_customer<'a>(
        &'a self,
        _expected_version: i64,
        _context_key: &'a str,
        _code: &'a str,
        _name: &'a str,
        _currency: &'a str,
        _tax_registration: Option<&'a str>,
        _payment_terms_days: i64,
        _credit_limit: &'a str,
        _key: &'a str,
    ) -> Fut<'a, CustomerConfirmation> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Customer preparation is not available from this client.".to_owned(),
            ))
        })
    }

    fn get_parts_setup<'a>(&'a self) -> Fut<'a, PartsSetup> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Parts setup is not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn configure_parts_setup<'a>(
        &'a self,
        _expected_version: i64,
        _context_key: &'a str,
        _mapping: &'a PartsMapping,
        _reason: &'a str,
        _expected_sales_defaults: Option<&'a SalesIdentity>,
        _key: &'a str,
    ) -> Fut<'a, PartsReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Parts setup is not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn confirm_parts_setup<'a>(
        &'a self,
        _expected_version: i64,
        _context_key: &'a str,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, PartsReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Parts setup is not available from this client.".to_owned(),
            ))
        })
    }

    fn get_parts_prerequisites<'a>(&'a self) -> Fut<'a, PartsPrerequisites> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Parts prerequisites are not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_parts_chart<'a>(
        &'a self,
        _context_key: &'a str,
        _name: &'a str,
        _base_currency: &'a str,
        _accounting_basis: Option<&'a str>,
        _key: &'a str,
    ) -> Fut<'a, PrereqChartReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Parts prerequisites are not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_parts_account<'a>(
        &'a self,
        _context_key: &'a str,
        _chart_id: &'a str,
        _code: &'a str,
        _name: &'a str,
        _category: &'a str,
        _parent_id: Option<&'a str>,
        _currency: Option<&'a str>,
        _is_control: bool,
        _control_kind: Option<&'a str>,
        _key: &'a str,
    ) -> Fut<'a, PrereqAccountReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Parts prerequisites are not available from this client.".to_owned(),
            ))
        })
    }

    fn create_parts_period<'a>(
        &'a self,
        _context_key: &'a str,
        _name: &'a str,
        _start_date: &'a str,
        _end_date: &'a str,
        _key: &'a str,
    ) -> Fut<'a, PrereqPeriodReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Parts prerequisites are not available from this client.".to_owned(),
            ))
        })
    }

    fn confirm_parts_rate<'a>(
        &'a self,
        _context_key: &'a str,
        _currency: &'a str,
        _effective_date: &'a str,
        _currency_per_usd: &'a str,
        _note: Option<&'a str>,
        _key: &'a str,
    ) -> Fut<'a, PrereqRateReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Parts prerequisites are not available from this client.".to_owned(),
            ))
        })
    }

    fn get_initial_count<'a>(
        &'a self,
        _warehouse_id: Option<&'a str>,
        _product_id: Option<&'a str>,
        _count_date: Option<&'a str>,
    ) -> Fut<'a, InitialCountWorkspace> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Initial physical stock count is not available from this client.".to_owned(),
            ))
        })
    }

    fn get_initial_count_record<'a>(
        &'a self,
        _id: &'a str,
    ) -> Fut<'a, InitialCountWorkspace> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Initial physical stock count is not available from this client.".to_owned(),
            ))
        })
    }

    fn get_initial_count_flow<'a>(&'a self, _id: &'a str) -> Fut<'a, InitialCountFlow> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Initial physical stock count is not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_initial_count<'a>(
        &'a self,
        _expected_version: i64,
        _context_key: &'a str,
        _warehouse_id: &'a str,
        _product_id: &'a str,
        _count_date: &'a str,
        _reason: &'a str,
        _counted_quantity: &'a str,
        _unit_cost: Option<&'a str>,
        _allocations: &'a [InitialCountAllocation],
        _key: &'a str,
    ) -> Fut<'a, InitialCountReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Initial physical stock count is not available from this client.".to_owned(),
            ))
        })
    }

    fn initial_count_action<'a>(
        &'a self,
        _id: &'a str,
        _action: InitialCountAction,
        _expected_version: i64,
        _reason: Option<&'a str>,
        _attachment_set_ids: &'a [String],
        _key: &'a str,
    ) -> Fut<'a, InitialCountReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Initial physical stock count is not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn assign_initial_count<'a>(
        &'a self,
        _id: &'a str,
        _step_key: &'a str,
        _user_id: &'a str,
        _expected_version: i64,
        _record_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, InitialCountAssignReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Initial physical stock count is not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn update_initial_count<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _warehouse_id: &'a str,
        _product_id: &'a str,
        _count_date: &'a str,
        _reason: &'a str,
        _counted_quantity: &'a str,
        _unit_cost: Option<&'a str>,
        _allocations: &'a [InitialCountAllocation],
        _key: &'a str,
    ) -> Fut<'a, InitialCountReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Initial physical stock count is not available from this client.".to_owned(),
            ))
        })
    }

    fn create_stock_warehouse<'a>(
        &'a self,
        _code: &'a str,
        _name: &'a str,
        _branch_id: &'a str,
        _key: &'a str,
    ) -> Fut<'a, StockMasterReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Stock warehouse creation is not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_stock_product<'a>(
        &'a self,
        _sku: &'a str,
        _name: &'a str,
        _unit: &'a str,
        _tracking_mode: &'a str,
        _price: &'a str,
        _tax_bps: i64,
        _key: &'a str,
    ) -> Fut<'a, StockMasterReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Stock product creation is not available from this client.".to_owned(),
            ))
        })
    }

    fn get_agreement_workspace<'a>(&'a self) -> Fut<'a, AgreementWorkspace> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Service agreements are not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_agreement<'a>(
        &'a self,
        _branch_id: &'a str,
        _department_id: Option<&'a str>,
        _customer_id: &'a str,
        _asset_id: Option<&'a str>,
        _title: &'a str,
        _start_date: &'a str,
        _end_date: &'a str,
        _currency: &'a str,
        _visit_rate_minor: i64,
        _warranty_discount_bps: i64,
        _key: &'a str,
    ) -> Fut<'a, AgreementReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Service agreements are not available from this client.".to_owned(),
            ))
        })
    }

    fn agreement_review<'a>(
        &'a self,
        _id: &'a str,
        _action: AgreementReviewAction,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, AgreementReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Service agreements are not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_request<'a>(
        &'a self,
        _agreement_id: &'a str,
        _agreement_version: i64,
        _title: &'a str,
        _issue: &'a str,
        _site: &'a str,
        _technician_id: &'a str,
        _scheduled_at: Option<i64>,
        _key: &'a str,
    ) -> Fut<'a, RequestReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Service requests are not available from this client.".to_owned(),
            ))
        })
    }

    fn order_create_source<'a>(&'a self) -> Fut<'a, OrderCreateSource> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Service orders are not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_order<'a>(
        &'a self,
        _ticket_id: &'a str,
        _ticket_version: i64,
        _customer_id: &'a str,
        _agreement_id: &'a str,
        _agreement_version: i64,
        _asset_id: Option<&'a str>,
        _issue: &'a str,
        _site: &'a str,
        _technician_id: &'a str,
        _scheduled_at: Option<i64>,
        _key: &'a str,
    ) -> Fut<'a, OrderCreateReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Service orders are not available from this client.".to_owned(),
            ))
        })
    }

    fn executive_report<'a>(&'a self, _query: &'a ExecutiveQuery) -> Fut<'a, ExecutiveReport> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Field reports are not available from this client.".to_owned(),
            ))
        })
    }

    fn executive_evidence_search<'a>(
        &'a self,
        _query: &'a ExecutiveEvidenceQuery,
        _key: &'a str,
    ) -> Fut<'a, ExecutiveEvidenceSearch> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Field evidence is not available from this client.".to_owned(),
            ))
        })
    }

    fn executive_evidence_open<'a>(
        &'a self,
        _query: &'a ExecutiveEvidenceQuery,
        _record_id: &'a str,
        _key: &'a str,
    ) -> Fut<'a, ExecutiveEvidenceOpen> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Field evidence is not available from this client.".to_owned(),
            ))
        })
    }

    fn list_visit_files<'a>(
        &'a self,
        _job_id: &'a str,
        _purpose: VisitPurpose,
        _expected_version: i64,
    ) -> VisitFilesFuture<'a> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Visit files are not available from this client.".to_owned(),
            ))
        })
    }

    fn visit_files_upload_available<'a>(&'a self) -> Fut<'a, bool> {
        Box::pin(async move { Ok(false) })
    }

    fn visit_file_href(&self, _link_id: &str, _preview: bool) -> Option<String> {
        None
    }

    fn visit_download_available(&self) -> bool {
        false
    }

    fn download_visit_file<'a>(
        &'a self,
        _link: &'a VisitLink,
        _href: &'a str,
    ) -> Pin<Box<dyn Future<Output = bool> + 'a>> {
        Box::pin(async { false })
    }

    #[allow(clippy::too_many_arguments)]
    fn add_visit_file<'a>(
        &'a self,
        _job_id: &'a str,
        _purpose: VisitPurpose,
        _expected_version: i64,
        _file: &'a UploadFile,
        _caption: Option<&'a str>,
        _key: &'a str,
    ) -> VisitFilesFuture<'a> {
        Box::pin(async move {
            Err(ServiceError::Invalid(
                "Adding visit files is not available in this workspace.".into(),
            ))
        })
    }

    fn bind_visit_files<'a>(
        &'a self,
        _job_id: &'a str,
        _purpose: VisitPurpose,
        _expected_version: i64,
        _set_id: &'a str,
        _key: &'a str,
    ) -> VisitFilesFuture<'a> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Visit files are not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn withdraw_visit_file<'a>(
        &'a self,
        _job_id: &'a str,
        _purpose: VisitPurpose,
        _expected_version: i64,
        _link_id: &'a str,
        _reason: &'a str,
        _key: &'a str,
    ) -> VisitFilesFuture<'a> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Visit files are not available from this client.".to_owned(),
            ))
        })
    }

    fn get_work_role_choices<'a>(&'a self, _company_id: &'a str) -> Fut<'a, WorkRoleChoices> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Work role choices are not available from this client.".to_owned(),
            ))
        })
    }

    fn product_entry_choices<'a>(&'a self) -> Fut<'a, Vec<ProductEntryChoice>> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Product entry read is not available from this client.".to_owned(),
            ))
        })
    }
}

const CTX_HEADERS: [&str; 13] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
    "x-erpx-context-user",
    "x-erpx-context-role",
    "x-erpx-context-roles",
    "x-erpx-requested-company",
];

pub struct HttpServicePort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    context_user: Option<String>,
    transport: T,
    #[allow(dead_code)]
    documents: Option<Arc<dyn BytesTransport>>,
}

impl<T: Transport> HttpServicePort<T> {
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
            documents: None,
        }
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

    pub fn with_document_transport(mut self, transport: Arc<dyn BytesTransport>) -> Self {
        self.documents = Some(transport);
        self
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out = public_headers(&self.headers, &CTX_HEADERS);
        if let Some(context) = &self.context {
            out.push((CTX_HEADERS[0].to_owned(), context.company().to_owned()));
            out.push((CTX_HEADERS[1].to_owned(), context.assignment().to_owned()));
            out.push((CTX_HEADERS[2].to_owned(), context.revision().to_string()));
            out.push((
                CTX_HEADERS[3].to_owned(),
                context.assignment_version().to_string(),
            ));
            if let Some(branch) = context.branch() {
                out.push((CTX_HEADERS[4].to_owned(), branch.to_owned()));
            }
            if let Some(department) = context.department() {
                out.push((CTX_HEADERS[5].to_owned(), department.to_owned()));
            }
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
        if let Some(user_id) = &self.context_user {
            out.push((CTX_HEADERS[9].to_owned(), user_id.clone()));
        }
        out
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/field-service{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn root_url(&self, suffix: &str) -> String {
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

    fn get(&self, suffix: &str) -> Result<TransportResponse, ServiceError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, ServiceError> {
        match self.send(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(FetchError::Http {
                status: 404,
                code: Some(code),
                ..
            }) if not_found_codes.contains(&code.as_str()) => Ok(None),
            Err(error) => Err(error.into_error()),
        }
    }

    fn get_root_company(
        &self,
        suffix: &str,
        company_id: &str,
    ) -> Result<TransportResponse, ServiceError> {
        if self.slug.is_empty() {
            return Err(ServiceError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("x-erpx-requested-company")
                && !name.eq_ignore_ascii_case(CTX_HEADERS[4])
                && !name.eq_ignore_ascii_case(CTX_HEADERS[5])
        });
        headers.push((
            "x-erpx-requested-company".to_owned(),
            company_id.to_owned(),
        ));
        let reply = self
            .transport
            .get(&self.root_url(suffix), &headers)
            .map_err(|e| FetchError::Transport(e).into_error())?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(FetchError::Http {
            status: reply.status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {}", reply.status)),
        }
        .into_error())
    }

    fn check_record(&self, id: &str, missing: &str) -> Result<(), ServiceError> {
        if id.is_empty() {
            return Err(ServiceError::Invalid(missing.into()));
        }
        if self.slug.is_empty() {
            return Err(ServiceError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }

    fn post(&self, suffix: &str, body: &str, key: &str) -> Result<TransportResponse, ServiceError> {
        let url = self.url(suffix);
        self.post_to(&url, body, key)
    }

    fn post_root(
        &self,
        suffix: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, ServiceError> {
        let url = self.root_url(suffix);
        self.post_to(&url, body, key)
    }

    fn post_to(
        &self,
        url: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, ServiceError> {
        if self.slug.is_empty() {
            return Err(ServiceError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("idempotency-key")
        });
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(url, &headers, body)
            .map_err(|e| FetchError::Transport(e).into_error())?;
        if !(200..300).contains(&reply.status) {
            return Err(FetchError::Http {
                status: reply.status,
                code: error_code(&reply.body),
                message: error_message(&reply.body)
                    .unwrap_or_else(|| format!("http {}", reply.status)),
            }
            .into_error());
        }
        data_of(&reply.body)?;
        Ok(reply)
    }

    fn visit_check(
        &self,
        job_id: &str,
        expected_version: i64,
        key: &str,
        adding: bool,
    ) -> Result<String, ServiceError> {
        self.check_record(job_id, "job id is required")?;
        if !(1..=9_007_199_254_740_991).contains(&expected_version) {
            return Err(ServiceError::Invalid(
                if adding {
                    "Refresh the job before adding visit files."
                } else {
                    "Refresh the job before changing visit files."
                }
                .into(),
            ));
        }
        let key = key.trim();
        if key.is_empty() {
            return Err(ServiceError::Invalid("Idempotency key is required.".into()));
        }
        Ok(key.to_owned())
    }

    fn visit_can_upload(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        let bound = self.documents.is_some();
        #[cfg(target_arch = "wasm32")]
        let bound = erpx_client::Browser::field_service_origin_matches(&self.slug, &self.base);
        bound && self.context.is_some() && self.context_user.is_some()
    }

    #[cfg(target_arch = "wasm32")]
    async fn visit_request(
        &self,
        request: erpx_client::http::VisitRequest<'_>,
        command: Option<(&str, &str)>,
    ) -> Result<TransportResponse, FetchError> {
        let (Some(context), Some(actor)) = (&self.context, self.context_user.as_deref()) else {
            return Err(FetchError::Invalid("Select a current workspace for visit files.".into()));
        };
        let reply = erpx_client::Browser
            .visit_request(&self.slug, &self.base, context, actor, request, command)
            .await
            .map_err(FetchError::Transport)?;
        if !(200..300).contains(&reply.status) {
            return Err(FetchError::Http {
                status: reply.status,
                code: error_code(&reply.body),
                message: error_message(&reply.body)
                    .unwrap_or_else(|| format!("http {}", reply.status)),
            });
        }
        Ok(reply)
    }

    async fn visit_files_now(
        &self,
        job_id: &str,
        purpose: VisitPurpose,
    ) -> Result<VisitFilesPage, ServiceError> {
        self.check_record(job_id, "job id is required")?;
        #[cfg(not(target_arch = "wasm32"))]
        let result = self.send(&format!(
            "/attachment-sets?targetType=field_service_visit&targetId={}&purposeKey={}&componentKind=record",
            escape(job_id.trim()),
            escape(purpose.wire()),
        ));
        #[cfg(target_arch = "wasm32")]
        let result = self.visit_request(
            erpx_client::http::VisitRequest::List { job: job_id.trim(), purpose: purpose.wire() },
            None,
        ).await;
        let reply = match result {
            Ok(reply) => reply,
            Err(FetchError::Http {
                status: 404,
                code: Some(code),
                ..
            }) if code == "ATTACHMENTS_DISABLED" => {
                return Ok(VisitFilesPage {
                    available: false,
                    items: Vec::new(),
                });
            }
            Err(error) => return Err(error.into_error()),
        };
        visit_page_of(&reply.body, job_id.trim(), purpose.wire())
    }

    async fn visit_create_set_now(
        &self,
        job_id: &str,
        purpose: VisitPurpose,
        expected_version: i64,
        key: &str,
    ) -> Result<VisitSet, ServiceError> {
        let body = serde_json::json!({
            "targetType": "field_service_visit",
            "targetId": job_id.trim(),
            "componentKind": "record",
            "purposeKey": purpose.wire(),
            "expectedTargetVersion": expected_version,
        });
        #[cfg(not(target_arch = "wasm32"))]
        let reply = {
            self.post("/attachment-sets", &body.to_string(), key)?
        };
        #[cfg(target_arch = "wasm32")]
        let reply = self.visit_request(
            erpx_client::http::VisitRequest::Create,
            Some((key, &body.to_string())),
        ).await.map_err(FetchError::into_error)?;
        let data = data_of(&reply.body)?;
        let set = visit_set_of(&data, job_id.trim(), purpose.wire())
            .ok_or_else(visit_malformed)?;
        if set.state != "draft" || set.expected_target_version != expected_version {
            return Err(visit_malformed());
        }
        Ok(set)
    }

    async fn visit_reserve_now(
        &self,
        set_id: &str,
        file: &UploadFile,
        caption: Option<&str>,
        key: &str,
    ) -> Result<VisitReservation, ServiceError> {
        let mut body = serde_json::json!({
            "filename": file.name.trim(),
            "mediaType": file.media_type,
            "bytes": file.bytes.len() as i64,
        });
        if let Some(caption) = caption {
            body["caption"] = Value::String(caption.to_owned());
        }
        #[cfg(not(target_arch = "wasm32"))]
        let reply = {
            let suffix = format!("/attachment-sets/{}/files", escape(set_id));
            self.post(&suffix, &body.to_string(), key)?
        };
        #[cfg(target_arch = "wasm32")]
        let reply = self.visit_request(
            erpx_client::http::VisitRequest::Reserve(set_id),
            Some((key, &body.to_string())),
        ).await.map_err(FetchError::into_error)?;
        visit_reservation_of(&data_of(&reply.body)?)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn visit_upload_url_for(
        &self,
        reservation: &VisitReservation,
    ) -> Result<String, ServiceError> {
        let expected = format!(
            "/api/v1/holdings/{}/field-service/uploads/{}/content",
            escape(&self.slug),
            escape(&reservation.upload_intent_id),
        );
        if reservation.upload_url == expected {
            return Ok(format!("{}{expected}", self.base));
        }
        if reservation
            .upload_url
            .strip_prefix(self.base.as_str())
            .is_some_and(|path| path == expected)
        {
            return Ok(reservation.upload_url.clone());
        }
        Err(visit_malformed())
    }

    async fn visit_upload_now(
        &self,
        reservation: &VisitReservation,
        file: &UploadFile,
    ) -> Result<VisitUpload, ServiceError> {
        #[cfg(not(target_arch = "wasm32"))]
        let reply = {
            let transport = self.documents.as_ref().ok_or_else(|| {
                ServiceError::Invalid(
                    "Adding visit files is not available in this workspace.".into(),
                )
            })?;
            let url = self.visit_upload_url_for(reservation)?;
            let mut headers = self.send_headers();
            headers.retain(|(name, _)| {
                !name.eq_ignore_ascii_case("content-type")
                    && !name.eq_ignore_ascii_case("content-length")
                    && !name.eq_ignore_ascii_case("idempotency-key")
            });
            headers.push(("content-type".to_owned(), file.media_type.clone()));
            headers.push((
                "content-length".to_owned(),
                file.bytes.len().to_string(),
            ));
            transport
                .put_bytes(&url, &headers, &file.bytes)
                .map_err(|message| FetchError::Transport(message).into_error())?
        };
        #[cfg(target_arch = "wasm32")]
        let reply = self.visit_request(
            erpx_client::http::VisitRequest::Upload {
                intent: &reservation.upload_intent_id,
                grant: &reservation.upload_url,
                media: &file.media_type,
                bytes: file.bytes.as_slice(),
            },
            None,
        ).await.map_err(FetchError::into_error)?;
        if reply.status != 202 {
            return Err(FetchError::Http {
                status: reply.status,
                code: error_code(&reply.body),
                message: error_message(&reply.body)
                    .unwrap_or_else(|| format!("http {}", reply.status)),
            }
            .into_error());
        }
        visit_upload_of(&data_of(&reply.body)?, reservation)
    }

    async fn visit_add_now(
        &self,
        job_id: &str,
        purpose: VisitPurpose,
        expected_version: i64,
        file: &UploadFile,
        caption: Option<&str>,
        key: &str,
    ) -> Result<VisitFilesPage, ServiceError> {
        let key = self.visit_check(job_id, expected_version, key, true)?;
        if !visit_file_ok(purpose, file) {
            return Err(ServiceError::Invalid(
                if purpose.allows_pdf() {
                    "Attach a JPEG, PNG, WebP, HEIC, HEIF, or PDF file between 1 byte and 10 MB."
                } else {
                    "Attach a JPEG, PNG, WebP, HEIC, or HEIF image between 1 byte and 10 MB."
                }
                .into(),
            ));
        }
        let caption = caption.map(str::trim).filter(|value| !value.is_empty());
        if caption.is_some_and(|value| value.chars().count() > 1000) {
            return Err(ServiceError::Invalid(
                "Check the filename and caption.".into(),
            ));
        }
        let (Some(context), Some(user)) = (&self.context, &self.context_user) else {
            return Err(ServiceError::Invalid("Select a current workspace before adding visit files.".into()));
        };
        if !self.visit_can_upload() {
            return Err(ServiceError::Invalid(
                "Adding visit files is not available in this workspace.".into(),
            ));
        }
        let job_id = job_id.trim();
        let page = self.visit_files_now(job_id, purpose).await?;
        if !page.available {
            return Err(ServiceError::Unavailable(
                "Visit files are not available in this workspace.".into(),
            ));
        }
        let set_id = match page
            .items
            .iter()
            .find(|set| set.state == "draft" && set.expected_target_version == expected_version)
        {
            Some(set) => set.id.clone(),
            None => {
                let version = expected_version.to_string();
                let create_key = erpx_client::wire::command_key(
                    "service-visit-file-create",
                    &[job_id, purpose.wire(), version.as_str(), key.as_str()],
                );
                self.visit_create_set_now(job_id, purpose, expected_version, &create_key).await?
                    .id
            }
        };
        let len = file.bytes.len().to_string();
        let reserve_key = erpx_client::wire::command_key(
            "service-visit-file-reserve",
            &[
                set_id.as_str(),
                file.name.trim(),
                file.media_type.as_str(),
                len.as_str(),
                caption.unwrap_or_default(),
                key.as_str(),
            ],
        );
        let reservation = self.visit_reserve_now(set_id.as_str(), file, caption, &reserve_key).await?;
        if !erpx_client::http::attachment_intent_matches(
            context.company(),
            user,
            &reserve_key,
            &reservation.upload_intent_id,
            &reservation.attachment_link_id,
        ) {
            return Err(ServiceError::Unavailable(
                "The visit file reservation could not be verified. Refresh the job.".into(),
            ));
        }
        let uploaded = after_write(
            self.visit_upload_now(&reservation, file).await,
            ServiceError::Unavailable(
                "Saved, but the visit files could not be re-read. Refresh the job.".into(),
            ),
        )?;
        let page = after_write(
            self.visit_files_now(job_id, purpose).await,
            ServiceError::Unavailable(
                "Saved, but the visit files could not be re-read. Refresh the job.".into(),
            ),
        )?;
        let appeared = page.items.iter().any(|set| {
            set.id == set_id
                && set.expected_target_version == expected_version
                && set.links.iter().any(|link| {
                    link.id == reservation.attachment_link_id
                        && link.source_id.as_deref() == Some(uploaded.source_id.as_str())
                })
        });
        if !appeared {
            return Err(ServiceError::Unavailable(
                "The uploaded file did not appear after saving. Refresh the visit files."
                    .into(),
            ));
        }
        Ok(page)
    }

    async fn visit_bind_now(
        &self,
        job_id: &str,
        purpose: VisitPurpose,
        expected_version: i64,
        set_id: &str,
        key: &str,
    ) -> Result<VisitFilesPage, ServiceError> {
        let key = self.visit_check(job_id, expected_version, key, false)?;
        if !visit_id_ok(set_id) {
            return Err(ServiceError::Invalid("visit file set is required".into()));
        }
        let job_id = job_id.trim();
        let page = self.visit_files_now(job_id, purpose).await?;
        if !page.available {
            return Err(ServiceError::Unavailable(
                "Visit files are not available in this workspace.".into(),
            ));
        }
        let set = page
            .items
            .iter()
            .find(|item| item.id == set_id)
            .ok_or_else(|| {
                ServiceError::Unavailable(
                    "The visit file set is no longer available.".into(),
                )
            })?;
        if !set.bindable() || set.expected_target_version != expected_version {
            return Err(ServiceError::Invalid(
                "Wait for every selected file to pass its security scan.".into(),
            ));
        }
        let link_ids: Vec<String> = set
            .active_links()
            .iter()
            .map(|link| link.id.clone())
            .collect();
        let body = serde_json::json!({ "expectedTargetVersion": expected_version });
        #[cfg(not(target_arch = "wasm32"))]
        let reply = {
            let suffix = format!("/attachment-sets/{}/bind", escape(set_id.trim()));
            self.post_root(&suffix, &body.to_string(), &key)?
        };
        #[cfg(target_arch = "wasm32")]
        let reply = self.visit_request(
            erpx_client::http::VisitRequest::Bind(set_id.trim()),
            Some((&key, &body.to_string())),
        ).await.map_err(FetchError::into_error)?;
        visit_bind_manifest_ok(
            &data_of(&reply.body)?,
            set_id.trim(),
            purpose.wire(),
            expected_version,
            &link_ids,
        )?;
        let page = after_write(
            self.visit_files_now(job_id, purpose).await,
            ServiceError::Unavailable(
                "Saved, but the visit files could not be re-read. Refresh the job.".into(),
            ),
        )?;
        let bound = page.items.iter().any(|item| {
            item.id == set_id.trim()
                && item.state == "bound"
                && !item.links.is_empty()
                && item.links.iter().all(|link| link.ready())
        });
        if !bound {
            return Err(ServiceError::Unavailable(
                "The bound visit files did not appear after saving. Refresh the visit files."
                    .into(),
            ));
        }
        Ok(page)
    }

    async fn visit_withdraw_now(
        &self,
        job_id: &str,
        purpose: VisitPurpose,
        expected_version: i64,
        link_id: &str,
        reason: &str,
        key: &str,
    ) -> Result<VisitFilesPage, ServiceError> {
        let key = self.visit_check(job_id, expected_version, key, false)?;
        if !visit_id_ok(link_id) {
            return Err(ServiceError::Invalid("visit file is required".into()));
        }
        let reason = reason.trim();
        if !(3..=3000).contains(&reason.chars().count()) {
            return Err(ServiceError::Invalid(
                "Give a reason between 3 and 3000 characters.".into(),
            ));
        }
        let job_id = job_id.trim();
        let body = serde_json::json!({ "reason": reason });
        #[cfg(not(target_arch = "wasm32"))]
        let reply = {
            let suffix = format!("/attachment-links/{}/withdraw", escape(link_id.trim()));
            self.post_root(&suffix, &body.to_string(), &key)?
        };
        #[cfg(target_arch = "wasm32")]
        let reply = self.visit_request(
            erpx_client::http::VisitRequest::Withdraw(link_id.trim()),
            Some((&key, &body.to_string())),
        ).await.map_err(FetchError::into_error)?;
        let data = data_of(&reply.body)?;
        if req_text(&data, "linkId").as_deref() != Some(link_id.trim())
            || req_text(&data, "linkState").as_deref() != Some("withdrawn")
        {
            return Err(visit_malformed());
        }
        let page = after_write(
            self.visit_files_now(job_id, purpose).await,
            ServiceError::Unavailable(
                "Saved, but the visit files could not be re-read. Refresh the job.".into(),
            ),
        )?;
        if !page.available {
            return Err(ServiceError::Unavailable(
                "Saved, but the visit files could not be re-read. Refresh the job.".into(),
            ));
        }
        let cleared = page.items.iter().all(|set| {
            set.links
                .iter()
                .filter(|link| link.id == link_id.trim())
                .all(|link| !link.active())
        });
        if !cleared {
            return Err(ServiceError::Unavailable(
                "Saved, but the visit files could not be re-read. Refresh the job.".into(),
            ));
        }
        Ok(page)
    }

    fn job_detail_now(&self, id: &str) -> Result<Option<JobDetail>, ServiceError> {
        self.check_record(id, "job id is required")?;
        let suffix = format!("/orders/{}/detail", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["FIELD_SERVICE_ORDER_NOT_FOUND"])? else {
            return Ok(None);
        };
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| ServiceError::Unavailable(error.to_string()))?;
        if !agreement_readback_context_ok(
            &root,
            self.context.as_ref().map(|context| context.company()),
        ) {
            return Err(ServiceError::Unavailable("malformed job detail".into()));
        }
        let data = data_of(&reply.body)?;
        Ok(Some(job_detail_of(&data, id, finance_read_of(&reply.body))?))
    }

    fn work_role_choices_now(&self, company_id: &str) -> Result<WorkRoleChoices, ServiceError> {
        let company_id = company_id.trim();
        if company_id.is_empty() || company_id.len() > 256 {
            return Err(ServiceError::Invalid("company id is required".into()));
        }
        let reply = self.get_root_company("/assignments/active", company_id)?;
        let data = data_of(&reply.body)?;
        work_role_choices_of(&data, company_id, self.context_user.as_deref())
    }

    fn product_entry_choices_now(&self) -> Result<Vec<ProductEntryChoice>, ServiceError> {
        let url = format!("{}/api/v1/account/switcher-context", self.base);
        let reply = self
            .transport
            .get(&url, &self.send_headers())
            .map_err(|e| FetchError::Transport(e).into_error())?;
        if !(200..300).contains(&reply.status) {
            return Err(FetchError::Http {
                status: reply.status,
                code: error_code(&reply.body),
                message: error_message(&reply.body)
                    .unwrap_or_else(|| format!("http {}", reply.status)),
            }
            .into_error());
        }
        let data = data_of(&reply.body)?;
        product_entry_choices_of(&data, self.context_user.as_deref())
    }

    fn saved_job(&self, id: &str, version: i64, status: &str) -> Result<Job, ServiceError> {
        let saved = || {
            ServiceError::Unavailable(
                "Saved, but the updated job could not be re-read. Refresh the jobs list.".into(),
            )
        };
        match self.job_detail_now(id) {
            Ok(Some(detail))
                if detail.job.id == id
                    && detail.job.version == version
                    && detail.job.status == status =>
            {
                Ok(detail.job)
            }
            Ok(_) => Err(saved()),
            Err(ServiceError::Unauthorized) => Err(ServiceError::Unauthorized),
            Err(_) => Err(saved()),
        }
    }

    fn saved_billing(
        &self,
        id: &str,
        version: i64,
        key: &str,
        reason: &str,
    ) -> Result<BillingReleaseReceipt, ServiceError> {
        let saved = || {
            ServiceError::Unavailable(
                "Saved, but the updated job could not be re-read. Refresh the jobs list.".into(),
            )
        };
        match self.job_detail_now(id) {
            Ok(Some(detail))
                if detail.job.id == id
                    && detail.job.version == version
                    && detail.job.status == "billed"
                    && billing_release_detail_ok(
                        &detail,
                        id,
                        version,
                        key,
                        reason,
                        self.context_user.as_deref(),
                    ) =>
            {
                let invoice_href = detail
                    .billing
                    .as_ref()
                    .and_then(billing_of)
                    .and_then(|billing| billing.invoice_href);
                Ok(BillingReleaseReceipt {
                    job: detail.job,
                    invoice_href,
                })
            }
            Ok(_) => Err(saved()),
            Err(ServiceError::Unauthorized) => Err(ServiceError::Unauthorized),
            Err(_) => Err(saved()),
        }
    }

    fn saved_visit_recovery(
        &self,
        id: &str,
        version: i64,
        action: &str,
        status: &str,
        reason: &str,
    ) -> Result<Job, ServiceError> {
        let saved = || {
            ServiceError::Unavailable(
                "Saved, but the updated job could not be re-read. Refresh the jobs list.".into(),
            )
        };
        match self.job_detail_now(id) {
            Ok(Some(detail))
                if detail.job.id == id
                    && detail.job.version == version
                    && detail.job.status == status
                    && visit_recovery_event_ok(
                        &detail.history,
                        version,
                        action,
                        status,
                        reason.trim(),
                        self.context_user.as_deref(),
                        &detail.job.technician,
                        detail.job.scheduled_at,
                    ) =>
            {
                Ok(detail.job)
            }
            Ok(_) => Err(saved()),
            Err(ServiceError::Unauthorized) => Err(ServiceError::Unauthorized),
            Err(_) => Err(saved()),
        }
    }

    fn reservation_now(
        &self,
        id: &str,
        reservation_id: &str,
    ) -> Result<Option<Reservation>, ServiceError> {
        self.check_record(id, "job id is required")?;
        if reservation_id.is_empty() {
            return Err(ServiceError::Invalid("reservation id is required".into()));
        }
        let suffix = format!(
            "/{}/parts-reservations/{}",
            escape(id),
            escape(reservation_id)
        );
        let Some(reply) = self.get_opt(&suffix, &["NOT_FOUND"])? else {
            return Ok(None);
        };
        let row: Value = serde_json::from_str(&reply.body)
            .map_err(|error| ServiceError::Unavailable(error.to_string()))?;
        Ok(Some(
            reservation_of(&row)
                .ok_or_else(|| ServiceError::Unavailable("malformed reservation".into()))?,
        ))
    }

    fn issue_now(
        &self,
        id: &str,
        key: &str,
        want: &IssueWant,
    ) -> Result<Option<IssueReceipt>, ServiceError> {
        self.check_record(id, "job id is required")?;
        let suffix = format!("/{}/issues/{}", escape(id), escape(key));
        let Some(reply) = self.get_opt(&suffix, &["NOT_FOUND"])? else {
            return Ok(None);
        };
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| ServiceError::Unavailable(error.to_string()))?;
        issue_readback_of(
            &root,
            key,
            want,
            self.context.as_ref().map(|context| context.company()),
        )
        .map(Some)
    }

    fn exception_detail_now(&self, id: &str) -> Result<Option<ExceptionDetail>, ServiceError> {
        self.check_record(id, "exception id is required")?;
        let suffix = format!("/operations/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["OPERATIONS_EXCEPTION_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let raw = data
            .get("row")
            .filter(|value| value.is_object())
            .ok_or_else(|| ServiceError::Unavailable("missing row".into()))?;
        array_of(&data, "history")?;
        let source = match data.get("source") {
            Some(value @ Value::Object(_)) => value.clone(),
            _ => return Err(ServiceError::Unavailable("missing source".into())),
        };
        bool_of(&data, "canWrite")?;
        bool_of(&data, "canReview")?;
        let can_write = data
            .get("canWrite")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let can_review = data
            .get("canReview")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let exception = exception_of(raw)
            .ok_or_else(|| ServiceError::Unavailable("malformed exception".into()))?;
        if exception.id != id {
            return Err(ServiceError::Unavailable("exception id mismatch".into()));
        }
        let owner_id = req_text(raw, "owner_id")
            .filter(|value| !value.is_empty())
            .ok_or_else(|| ServiceError::Unavailable("malformed exception".into()))?;
        let policy_id = req_text(raw, "policy_id")
            .filter(|value| !value.is_empty())
            .ok_or_else(|| ServiceError::Unavailable("malformed exception".into()))?;
        let actor_id = data
            .get("actorId")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .or_else(|| self.actor_id_now());
        Ok(Some(ExceptionDetail {
            exception,
            owner_id: Some(owner_id),
            policy_id: Some(policy_id),
            actor_id,
            can_write,
            can_review,
            history: rows_of(&data, "history")?,
            source,
        }))
    }

    fn support_now(&self, id: &str) -> Result<Option<SupportDetail>, ServiceError> {
        self.check_record(id, "support ticket id is required")?;
        if id == "."
            || id == ".."
            || id.len() > 256
            || id.bytes().any(|byte| byte < 0x20 || byte == 0x7f)
        {
            return Err(ServiceError::Invalid("support ticket id is invalid".into()));
        }
        let suffix = format!("/support/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["SUPPORT_TICKET_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        Ok(Some(support_detail_of(
            &data,
            id,
            self.context.as_ref().map(|context| context.company()),
        )?))
    }

    fn work_now(&self) -> Result<WorkPage, ServiceError> {
        let reply = self.get("/work")?;
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| ServiceError::Unavailable(error.to_string()))?;
        let rows = root.get("data").and_then(Value::as_array).ok_or_else(|| {
            ServiceError::Unavailable("missing work in Service response".into())
        })?;
        let items = rows
            .iter()
            .map(|row| {
                work_item_of(row)
                    .ok_or_else(|| ServiceError::Unavailable("malformed work row".into()))
            })
            .collect::<Result<Vec<WorkItem>, ServiceError>>()?;
        Ok(WorkPage { items })
    }

    fn actor_id_now(&self) -> Option<String> {
        let reply = self.get("/operations").ok()?;
        let data = data_of(&reply.body).ok()?;
        data.get("actorId")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    }

    fn open_context_now(&self) -> Result<OpenContext, ServiceError> {
        let reply = self.get("/operations")?;
        let data = data_of(&reply.body)?;
        let policy_rows = data
            .get("policies")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                ServiceError::Unavailable("missing policies in Service response".into())
            })?;
        let people_rows = data
            .get("people")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                ServiceError::Unavailable("missing people in Service response".into())
            })?;
        let can_write = data
            .get("canWrite")
            .and_then(Value::as_bool)
            .ok_or_else(|| {
                ServiceError::Unavailable("missing canWrite in Service response".into())
            })?;
        let mut policies = Vec::new();
        for row in policy_rows {
            let status = req_text(row, "status")
                .ok_or_else(|| ServiceError::Unavailable("malformed policy row".into()))?;
            if status == "published" {
                policies.push(
                    policy_of(row)
                        .ok_or_else(|| ServiceError::Unavailable("malformed policy row".into()))?,
                );
            }
        }
        let people = people_rows
            .iter()
            .map(|row| {
                person_of(row)
                    .ok_or_else(|| ServiceError::Unavailable("malformed person row".into()))
            })
            .collect::<Result<Vec<Person>, ServiceError>>()?;
        Ok(OpenContext {
            policies,
            people,
            can_write,
        })
    }

    fn collaboration_now(&self) -> Result<CollabPage, ServiceError> {
        let reply = self.get("/collaboration")?;
        let data = data_of(&reply.body)?;
        collab_page_of(
            &data,
            self.context.as_ref().map(|context| context.company()),
        )
    }

    fn executive_report_now(
        &self,
        query: &ExecutiveQuery,
    ) -> Result<ExecutiveReport, ServiceError> {
        query.validate()?;
        let suffix = format!("/executive?{}", executive_query_string(query));
        let reply = self.get(&suffix)?;
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| ServiceError::Unavailable(error.to_string()))?;
        executive_report_of(&root, query)
    }

    fn executive_evidence_search_now(
        &self,
        query: &ExecutiveEvidenceQuery,
        key: &str,
    ) -> Result<ExecutiveEvidenceSearch, ServiceError> {
        let key = evidence_key(key)?;
        let body = executive_evidence_body(query, None)?;
        let reply = self.post("/executive-evidence/search", &body, key)?;
        let data = data_of(&reply.body)?;
        executive_evidence_search_of(&data, query.limit)
    }

    fn executive_evidence_open_now(
        &self,
        query: &ExecutiveEvidenceQuery,
        record_id: &str,
        key: &str,
    ) -> Result<ExecutiveEvidenceOpen, ServiceError> {
        let key = evidence_key(key)?;
        let body = executive_evidence_body(query, Some(record_id))?;
        let reply = self.post("/executive-evidence/open", &body, key)?;
        let data = data_of(&reply.body)?;
        executive_evidence_open_of(&data, record_id.trim())
    }

    fn inbox_now(&self) -> Result<InboxPage, ServiceError> {
        let reply = self.get("/inbox-candidates?all=true&search=&limit=100")?;
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| ServiceError::Unavailable(error.to_string()))?;
        inbox_page_of(
            &root,
            self.context.as_ref().map(|context| context.company()),
        )
    }

    fn customer_preparation_now(&self) -> Result<CustomerPreparation, ServiceError> {
        let reply = self.get("/customer-preparation")?;
        let data = data_of(&reply.body)?;
        customer_preparation_of(
            &data,
            self.context.as_ref().map(|context| context.company()),
        )
    }

    fn parts_setup_now(&self) -> Result<PartsSetup, ServiceError> {
        let reply = self.get("/parts-setup")?;
        let data = data_of(&reply.body)?;
        parts_setup_of(
            &data,
            self.context.as_ref().map(|context| context.company()),
        )
    }

    fn parts_prerequisites_now(&self) -> Result<PartsPrerequisites, ServiceError> {
        let reply = self.get("/parts-setup/prerequisites")?;
        let data = data_of(&reply.body)?;
        parts_prerequisites_of(
            &data,
            self.context.as_ref().map(|context| context.company()),
        )
    }

    fn agreement_workspace_now(&self) -> Result<AgreementWorkspace, ServiceError> {
        let reply = self.get("/workspace")?;
        let data = data_of(&reply.body)?;
        let workspace = agreement_workspace_of(&data)?;
        if !agreement_workspace_context_ok(&reply.body, self.context.as_ref(), &workspace) {
            return Err(ServiceError::Unavailable("malformed agreement workspace".into()));
        }
        Ok(workspace)
    }

    fn agreement_create_readback_now(
        &self,
        key: &str,
        want: &AgreementCreateWant,
    ) -> Result<Option<AgreementReceipt>, ServiceError> {
        let suffix = format!("/agreements/creates/{}", escape(key));
        let Some(reply) = self.get_opt(&suffix, &["NOT_FOUND"])? else {
            return Ok(None);
        };
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| ServiceError::Unavailable(error.to_string()))?;
        agreement_create_readback_of(
            &root,
            key,
            want,
            self.context.as_ref().map(|context| context.company()),
        )
        .map(Some)
    }

    fn agreement_review_readback_now(
        &self,
        key: &str,
        id: &str,
        action: AgreementReviewAction,
        expected_version: i64,
        reason: &str,
    ) -> Result<Option<AgreementReceipt>, ServiceError> {
        let suffix = format!("/agreements/reviews/{}", escape(key));
        let Some(reply) = self.get_opt(&suffix, &["NOT_FOUND"])? else {
            return Ok(None);
        };
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| ServiceError::Unavailable(error.to_string()))?;
        agreement_review_readback_of(
            &root,
            id,
            action,
            expected_version,
            reason,
            self.context.as_ref().map(|context| context.company()),
        )
        .map(Some)
    }

    fn request_readback_now(
        &self,
        key: &str,
        want: &RequestCreateWant,
    ) -> Result<Option<RequestReceipt>, ServiceError> {
        let suffix = format!("/requests/{}", escape(key));
        let Some(reply) = self.get_opt(&suffix, &["NOT_FOUND"])? else {
            return Ok(None);
        };
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| ServiceError::Unavailable(error.to_string()))?;
        request_readback_of(
            &root,
            key,
            want,
            self.context.as_ref().map(|context| context.company()),
        )
        .map(Some)
    }

    fn order_create_source_now(&self) -> Result<OrderCreateSource, ServiceError> {
        let reply = self.get("/workspace")?;
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| ServiceError::Unavailable(error.to_string()))?;
        if !agreement_readback_context_ok(
            &root,
            self.context.as_ref().map(|context| context.company()),
        ) {
            return Err(ServiceError::Unavailable(
                "malformed service order source".into(),
            ));
        }
        let data = data_of(&reply.body)?;
        order_create_source_of(&data)
    }

    fn order_create_readback_now(
        &self,
        key: &str,
        want: &OrderCreateWant,
    ) -> Result<Option<OrderCreateReceipt>, ServiceError> {
        let suffix = format!("/orders/{}", escape(key));
        let Some(reply) = self.get_opt(&suffix, &["NOT_FOUND"])? else {
            return Ok(None);
        };
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| ServiceError::Unavailable(error.to_string()))?;
        order_readback_of(
            &root,
            key,
            want,
            self.context.as_ref().map(|context| context.company()),
            self.context_user.as_deref(),
        )
        .map(Some)
    }

    fn complete_visit_readback_now(
        &self,
        key: &str,
        want: &CompleteWant,
    ) -> Result<Option<()>, ServiceError> {
        let suffix = format!("/visits/{}", escape(key));
        let Some(reply) = self.get_opt(&suffix, &["NOT_FOUND"])? else {
            return Ok(None);
        };
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| ServiceError::Unavailable(error.to_string()))?;
        complete_visit_readback_of(
            &root,
            want,
            self.context.as_ref().map(|context| context.company()),
            self.context_user.as_deref(),
        )
        .map(Some)
    }

    fn initial_count_now(
        &self,
        warehouse_id: Option<&str>,
        product_id: Option<&str>,
        count_date: Option<&str>,
    ) -> Result<InitialCountWorkspace, ServiceError> {
        let mut parts: Vec<String> = Vec::new();
        for (key, value) in [
            ("warehouseId", warehouse_id),
            ("productId", product_id),
            ("countDate", count_date),
        ] {
            if let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) {
                parts.push(format!("{key}={}", escape(value)));
            }
        }
        let suffix = if parts.is_empty() {
            "/initial-physical-stock".to_owned()
        } else {
            format!("/initial-physical-stock?{}", parts.join("&"))
        };
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        initial_count_workspace_of(
            &data,
            self.context.as_ref().map(|context| context.company()),
        )
    }

    fn initial_count_record_now(&self, id: &str) -> Result<InitialCountWorkspace, ServiceError> {
        self.check_record(id, "initial count id is required")?;
        if id == "." || id == ".." || id.len() > 200 || id.bytes().any(|b| b < 0x20 || b == 0x7f)
        {
            return Err(ServiceError::Invalid("initial count id is invalid".into()));
        }
        let suffix = format!("/initial-physical-stock/{}", escape(id));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        let workspace = initial_count_workspace_of(
            &data,
            self.context.as_ref().map(|context| context.company()),
        )?;
        if workspace.available {
            match &workspace.record {
                Some(record) if record.id == id => {}
                _ => {
                    return Err(ServiceError::Unavailable(
                        "malformed initial physical stock count".into(),
                    ));
                }
            }
        }
        Ok(workspace)
    }

    fn initial_count_flow_now(&self, id: &str) -> Result<InitialCountFlow, ServiceError> {
        self.check_record(id, "initial count id is required")?;
        if id == "." || id == ".." || id.len() > 200 || id.bytes().any(|b| b < 0x20 || b == 0x7f)
        {
            return Err(ServiceError::Invalid("initial count id is invalid".into()));
        }
        let suffix = format!("/initial-physical-stock/{}/flow", escape(id));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        initial_count_flow_of(&data, id)
    }
}

fn text4000(reason: &str) -> Option<String> {
    let trimmed = reason.trim();
    if (3..=4000).contains(&trimmed.chars().count()) {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn text_len(value: &str, lo: usize, hi: usize) -> Option<String> {
    let trimmed = value.trim();
    if (lo..=hi).contains(&trimmed.chars().count()) {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn person_id_ok(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.encode_utf16().count() > 180 {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

#[allow(clippy::too_many_arguments)]
fn exception_body(
    action: ExceptionAction,
    expected_version: i64,
    owner_id: Option<&str>,
    resolution: Option<&str>,
    priority: Option<&str>,
    reason: &str,
) -> Result<String, ServiceError> {
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the exception before continuing.".into(),
        ));
    }
    let Some(reason) = text4000(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    let mut body = serde_json::json!({
        "action": action.wire(),
        "expectedVersion": expected_version,
        "reason": reason,
    });
    if action.needs_owner() {
        let Some(person) = owner_id.and_then(person_id_ok) else {
            return Err(ServiceError::Invalid("Choose a person.".into()));
        };
        let field = if action == ExceptionAction::Assign {
            "ownerId"
        } else {
            "escalationOwnerId"
        };
        body[field] = Value::String(person);
    }
    if action.needs_resolution() {
        let Some(text) = resolution.and_then(text4000) else {
            return Err(ServiceError::Invalid(
                "Describe the resolution in at least 3 characters.".into(),
            ));
        };
        body["resolution"] = Value::String(text);
    }
    if action.needs_priority() {
        let chosen = priority.map(str::trim).unwrap_or_default();
        if !matches!(chosen, "normal" | "high" | "critical") {
            return Err(ServiceError::Invalid("Choose a priority.".into()));
        }
        body["priority"] = Value::String(chosen.to_owned());
    }
    Ok(body.to_string())
}

#[allow(clippy::too_many_arguments)]
fn open_body(
    job_id: &str,
    source_version: i64,
    policy_id: &str,
    policy_version: i64,
    title: &str,
    issue: &str,
    priority: &str,
    owner_id: &str,
) -> Result<String, ServiceError> {
    if job_id.is_empty() {
        return Err(ServiceError::Invalid("job id is required".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&source_version) {
        return Err(ServiceError::Invalid(
            "Refresh the job before continuing.".into(),
        ));
    }
    let Some(policy_id) = person_id_ok(policy_id) else {
        return Err(ServiceError::Invalid("Choose a queue policy.".into()));
    };
    if !(1..=9_007_199_254_740_991).contains(&policy_version) {
        return Err(ServiceError::Invalid(
            "Refresh the queue policy before continuing.".into(),
        ));
    }
    let Some(title) = text_len(title, 3, 160) else {
        return Err(ServiceError::Invalid(
            "Give the exception a title of at least 3 characters.".into(),
        ));
    };
    let Some(issue) = text4000(issue) else {
        return Err(ServiceError::Invalid(
            "Describe the issue in at least 3 characters.".into(),
        ));
    };
    let priority = priority.trim();
    if !matches!(priority, "normal" | "high" | "critical") {
        return Err(ServiceError::Invalid("Choose a priority.".into()));
    }
    let Some(owner_id) = person_id_ok(owner_id) else {
        return Err(ServiceError::Invalid("Choose a person.".into()));
    };
    Ok(serde_json::json!({
        "entity": "exception",
        "source": {"kind": "field_service_order", "id": job_id, "version": source_version},
        "policyId": policy_id,
        "policyVersion": policy_version,
        "title": title,
        "issue": issue,
        "priority": priority,
        "ownerId": owner_id,
    })
    .to_string())
}

const FIELD_SOURCE: &str = "field_service_order";
const SUPPORT_SOURCE: &str = "support_ticket";

#[allow(clippy::too_many_arguments)]
fn relation_create_body(
    source_type: &str,
    source_id: &str,
    target_type: &str,
    target_id: &str,
    relation: &str,
    reason: &str,
) -> Result<String, ServiceError> {
    let source_type = source_type.trim();
    let target_type = target_type.trim();
    if !matches!(source_type, FIELD_SOURCE | SUPPORT_SOURCE)
        || !matches!(target_type, FIELD_SOURCE | SUPPORT_SOURCE)
        || !(source_type == FIELD_SOURCE || target_type == FIELD_SOURCE)
    {
        return Err(ServiceError::Invalid(
            "Relations must include a Field Service order.".into(),
        ));
    }
    let source_id = source_id.trim();
    let target_id = target_id.trim();
    if source_id.is_empty() || target_id.is_empty() {
        return Err(ServiceError::Invalid("Choose both records to link.".into()));
    }
    if source_type == target_type && source_id == target_id {
        return Err(ServiceError::Invalid("Choose two different records.".into()));
    }
    let relation = relation.trim();
    if !matches!(relation, "related" | "blocks" | "depends_on" | "duplicates") {
        return Err(ServiceError::Invalid("Choose how the records relate.".into()));
    }
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    Ok(serde_json::json!({
        "entity": "relation",
        "sourceType": source_type,
        "sourceId": source_id,
        "targetType": target_type,
        "targetId": target_id,
        "relation": relation,
        "reason": reason,
    })
    .to_string())
}

fn relation_remove_body(
    id: &str,
    expected_version: i64,
    reason: &str,
) -> Result<String, ServiceError> {
    if id.is_empty() {
        return Err(ServiceError::Invalid("relation id is required".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the relation before continuing.".into(),
        ));
    }
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    Ok(serde_json::json!({
        "entity": "relation",
        "id": id,
        "action": "remove",
        "expectedVersion": expected_version,
        "reason": reason,
    })
    .to_string())
}

#[allow(clippy::too_many_arguments)]
fn card_create_body(
    source_id: &str,
    title: &str,
    owner_id: &str,
    due_at: i64,
    reason: &str,
) -> Result<String, ServiceError> {
    let source_id = source_id.trim();
    if source_id.is_empty() {
        return Err(ServiceError::Invalid("Choose a service order.".into()));
    }
    let Some(title) = text_len(title, 3, 160) else {
        return Err(ServiceError::Invalid(
            "Give the action a title of at least 3 characters.".into(),
        ));
    };
    let Some(owner_id) = person_id_ok(owner_id) else {
        return Err(ServiceError::Invalid("Choose an owner.".into()));
    };
    if !(1..=9_007_199_254_740_991).contains(&due_at) {
        return Err(ServiceError::Invalid("Choose a due time.".into()));
    }
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    Ok(serde_json::json!({
        "sourceType": FIELD_SOURCE,
        "sourceId": source_id,
        "title": title,
        "ownerId": owner_id,
        "dueAt": due_at,
        "reason": reason,
    })
    .to_string())
}

#[allow(clippy::too_many_arguments)]
fn card_change_body(
    id: &str,
    action: CardAct,
    expected_version: i64,
    owner_id: Option<&str>,
    due_at: Option<i64>,
    evidence: Option<&str>,
    reason: &str,
) -> Result<String, ServiceError> {
    if id.is_empty() {
        return Err(ServiceError::Invalid("action card id is required".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the action card before continuing.".into(),
        ));
    }
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    let mut body = serde_json::json!({
        "id": id,
        "action": action.wire(),
        "expectedVersion": expected_version,
        "reason": reason,
    });
    if action.needs_evidence() {
        let Some(text) = evidence.and_then(text4000) else {
            return Err(ServiceError::Invalid(
                "Describe the completion evidence in at least 3 characters.".into(),
            ));
        };
        body["evidence"] = Value::String(text);
    }
    if action.needs_owner() {
        let Some(person) = owner_id.and_then(person_id_ok) else {
            return Err(ServiceError::Invalid("Choose a new owner.".into()));
        };
        let due = due_at.filter(|v| *v >= 1);
        let Some(due) = due.filter(|v| *v <= 9_007_199_254_740_991) else {
            return Err(ServiceError::Invalid("Choose a new due time.".into()));
        };
        body["ownerId"] = Value::String(person);
        body["dueAt"] = Value::from(due);
    }
    Ok(body.to_string())
}

fn scalar_row(row: &Value) -> bool {
    row.as_object().is_some_and(|object| {
        object.values().all(|value| {
            matches!(
                value,
                Value::Null | Value::String(_) | Value::Bool(_) | Value::Number(_)
            )
        })
    })
}

fn href_part(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn relation_of(row: &Value) -> Option<Relation> {
    if !scalar_row(row) {
        return None;
    }
    let id = req_text(row, "id")?;
    let source_type = req_text(row, "source_type")?;
    let target_type = req_text(row, "target_type")?;
    let source_id = req_text(row, "source_id")?;
    let target_id = req_text(row, "target_id")?;
    let relation = req_text(row, "relation")?;
    let status = req_text(row, "status")?;
    let version = req_int(row, "version")?;
    if id.is_empty()
        || source_id.is_empty()
        || target_id.is_empty()
        || !matches!(source_type.as_str(), FIELD_SOURCE | SUPPORT_SOURCE)
        || !matches!(target_type.as_str(), FIELD_SOURCE | SUPPORT_SOURCE)
        || !(source_type == FIELD_SOURCE || target_type == FIELD_SOURCE)
        || !matches!(relation.as_str(), "related" | "blocks" | "depends_on" | "duplicates")
        || status != "active"
        || !(1..=9_007_199_254_740_991).contains(&version)
    {
        return None;
    }
    Some(Relation {
        id,
        source_type,
        source_id,
        target_type,
        target_id,
        relation,
        status,
        version,
    })
}

fn card_of(row: &Value) -> Option<Card> {
    if !scalar_row(row) {
        return None;
    }
    let id = req_text(row, "id")?;
    let source_type = req_text(row, "source_type")?;
    let source_id = req_text(row, "source_id")?;
    let source_title = req_text(row, "source_title")?;
    let source_href = req_text(row, "source_href")?;
    let title = req_text(row, "title")?;
    let status = req_text(row, "status")?;
    let owner_id = req_text(row, "owner_id")?;
    let owner_eligible = req_int(row, "owner_eligible")?;
    let due_at = req_int(row, "due_at")?;
    let version = req_int(row, "version")?;
    if id.is_empty()
        || source_type != FIELD_SOURCE
        || source_id.is_empty()
        || source_href != format!("/field-service/{}", href_part(&source_id))
        || title.is_empty()
        || !matches!(status.as_str(), "open" | "completed" | "cancelled")
        || owner_id.is_empty()
        || !matches!(owner_eligible, 0 | 1)
        || !(1..=9_007_199_254_740_991).contains(&due_at)
        || !(1..=9_007_199_254_740_991).contains(&version)
    {
        return None;
    }
    let owner_name = match row.get("owner_name") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.clone()),
        Some(_) => return None,
    };
    let completion_evidence = match row.get("completion_evidence") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        Some(Value::String(_)) => return None,
        Some(_) => return None,
    };
    if status == "completed" && completion_evidence.is_none() {
        return None;
    }
    Some(Card {
        id,
        title,
        status,
        source_id,
        source_title,
        source_href,
        owner_id,
        owner_name,
        owner_eligible: owner_eligible == 1,
        due_at,
        version,
        completion_evidence,
    })
}

fn duplicate_id<'a>(ids: impl Iterator<Item = &'a str>) -> bool {
    let mut seen: Vec<&str> = Vec::new();
    for id in ids {
        if seen.contains(&id) {
            return true;
        }
        seen.push(id);
    }
    false
}

fn collab_page_of(data: &Value, company: Option<&str>) -> Result<CollabPage, ServiceError> {
    let malformed = || ServiceError::Unavailable("malformed collaboration workspace".into());
    let text_list = |key: &str| -> Option<Vec<String>> {
        let items = data.get(key)?.as_array()?;
        let mut out = Vec::new();
        for item in items {
            out.push(item.as_str()?.to_owned());
        }
        Some(out)
    };
    if text_list("sourceTypes") != Some(vec![FIELD_SOURCE.to_owned(), SUPPORT_SOURCE.to_owned()])
        || text_list("cardSourceTypes") != Some(vec![FIELD_SOURCE.to_owned()])
        || data.get("fieldOnlyRelations").and_then(Value::as_bool) != Some(true)
    {
        return Err(malformed());
    }
    bool_of(data, "canWrite")?;
    bool_of(data, "canReview")?;
    let can_write = data
        .get("canWrite")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let can_review = data
        .get("canReview")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut row_company: Option<String> = None;
    for key in ["relations", "cards"] {
        let Some(rows) = data.get(key).and_then(Value::as_array) else {
            continue;
        };
        for row in rows {
            let found = req_text(row, "company_id")
                .filter(|value| !value.is_empty())
                .ok_or_else(malformed)?;
            if company.is_some_and(|expected| expected != found.as_str())
                || row_company.as_deref().is_some_and(|known| known != found.as_str())
            {
                return Err(malformed());
            }
            row_company = Some(found);
        }
    }
    let relations = data
        .get("relations")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?
        .iter()
        .map(|row| relation_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<Relation>, ServiceError>>()?;
    let cards = data
        .get("cards")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?
        .iter()
        .map(|row| card_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<Card>, ServiceError>>()?;
    let people = data
        .get("people")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?
        .iter()
        .map(|row| person_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<Person>, ServiceError>>()?;
    if duplicate_id(relations.iter().map(|row| row.id.as_str()))
        || duplicate_id(cards.iter().map(|row| row.id.as_str()))
        || duplicate_id(people.iter().map(|row| row.id.as_str()))
    {
        return Err(malformed());
    }
    Ok(CollabPage {
        relations,
        cards,
        people,
        can_write,
        can_review,
    })
}

fn inbox_href_of(source_type: &str, source_id: &str) -> Option<String> {
    let part = href_part(source_id);
    match source_type {
        "field_service_order" => Some(format!("/field-service/{part}")),
        "operational_exception" => Some(format!("/operations/{part}")),
        "collaboration_action" => Some("/collaboration".to_owned()),
        "support_ticket" => Some(format!("/field-service/support/{part}")),
        "stock_count" => Some(format!(
            "/services/field-service/settings/initial-stock/{part}"
        )),
        "invoice" => Some(format!("/finance/invoices/{part}")),
        "journal" => Some(format!("/finance/journals/{part}")),
        _ => None,
    }
}

fn inbox_stamp_of(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(Value::Number(number)) => number
            .as_i64()
            .filter(|value| (0..=9_007_199_254_740_991).contains(value))
            .map(Some),
        _ => None,
    }
}

fn inbox_item_of(row: &Value, company_id: &str) -> Option<InboxItem> {
    if row.as_object().map(|object| object.len()) != Some(13) {
        return None;
    }
    let id = req_text(row, "id")?;
    let event_id = req_text(row, "event_id")?;
    let row_company = req_text(row, "company_id")?;
    let user_id = req_text(row, "user_id")?;
    let delivered_at = req_int(row, "delivered_at")
        .filter(|value| (0..=9_007_199_254_740_991).contains(value))?;
    let read_at = inbox_stamp_of(row, "read_at")?;
    let archived_at = inbox_stamp_of(row, "archived_at")?;
    let source_type = req_text(row, "source_type")?;
    let source_id = req_text(row, "source_id")?;
    let source_version = req_int(row, "source_version")
        .filter(|value| (1..=9_007_199_254_740_991).contains(value))?;
    let category = req_text(row, "category")?;
    let preview = req_text(row, "preview")?;
    let href = inbox_href_of(&source_type, &source_id)?;
    if id.is_empty()
        || id.len() > 512
        || event_id.len() > 1024
        || row_company != company_id
        || row_company.len() > 200
        || user_id.is_empty()
        || user_id.len() > 200
        || source_id.is_empty()
        || source_id.len() > 512
        || preview.len() > 65_536
        || !matches!(
            category.as_str(),
            "work" | "calendar" | "mention" | "notice" | "system"
        )
    {
        return None;
    }
    let item = row.get("native_field_item")?;
    if item.as_object().map(|object| object.len()) != Some(11) {
        return None;
    }
    let stamp_matches = |key: &str, want: &Option<i64>| match (want, item.get(key)) {
        (None, Some(Value::Null)) => true,
        (Some(value), Some(Value::Number(number))) => number.as_i64() == Some(*value),
        _ => false,
    };
    if req_text(item, "id")? != id
        || req_text(item, "eventId")? != event_id
        || req_text(item, "category")? != category
        || req_text(item, "message")? != preview
        || req_text(item, "href")? != href
        || req_int(item, "createdAt")? != delivered_at
        || !stamp_matches("readAt", &read_at)
        || !stamp_matches("archivedAt", &archived_at)
        || req_text(item, "sourceType")? != source_type
        || req_text(item, "sourceId")? != source_id
    {
        return None;
    }
    let source_ok = if source_type == "field_service_order" {
        match item.get("source") {
            Some(source @ Value::Object(_)) => {
                source.as_object().map(|object| object.len()) == Some(4)
                    && req_text(source, "kind").as_deref() == Some("field_service_order")
                    && req_text(source, "id").as_deref() == Some(source_id.as_str())
                    && req_text(source, "href").as_deref() == Some(href.as_str())
                    && req_text(source, "label").as_deref() == Some("Field service order")
            }
            _ => false,
        }
    } else {
        matches!(item.get("source"), Some(Value::Null))
    };
    if !source_ok {
        return None;
    }
    Some(InboxItem {
        id,
        event_id,
        delivered_at,
        read_at,
        archived_at,
        source_type,
        source_id,
        source_version,
        category,
        preview,
        href,
    })
}

fn inbox_page_of(root: &Value, company: Option<&str>) -> Result<InboxPage, ServiceError> {
    let malformed = || ServiceError::Unavailable("malformed inbox".into());
    if root.as_object().map(|object| object.len()) != Some(2) {
        return Err(malformed());
    }
    let context = root
        .get("context")
        .filter(|value| value.is_object())
        .ok_or_else(malformed)?;
    let context_company = req_text(context, "companyId")
        .filter(|value| !value.is_empty() && value.len() <= 200)
        .ok_or_else(malformed)?;
    if company.is_some_and(|known| known != context_company)
        || req_text(context, "userId")
            .filter(|value| !value.is_empty() && value.len() <= 200)
            .is_none()
    {
        return Err(malformed());
    }
    let permission_rows = context
        .get("permissions")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut can_write = false;
    for permission in permission_rows {
        let permission = permission.as_str().ok_or_else(malformed)?;
        if matches!(
            permission,
            "records.read" | "support.read" | "inventory.read" | "finance.read"
        ) {
            can_write = true;
        }
    }
    let rows = root
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut items = Vec::new();
    for row in rows {
        let item = inbox_item_of(row, &context_company).ok_or_else(malformed)?;
        if items.iter().any(|seen: &InboxItem| seen.id == item.id) {
            return Err(malformed());
        }
        items.push(item);
    }
    Ok(InboxPage { items, can_write })
}

fn inbox_state_body(read: Option<bool>, archived: Option<bool>) -> Result<String, ServiceError> {
    if read.is_none() && archived.is_none() {
        return Err(ServiceError::Invalid(
            "Choose a read or archive state.".into(),
        ));
    }
    let mut body = serde_json::Map::new();
    if let Some(value) = read {
        body.insert("read".to_owned(), Value::Bool(value));
    }
    if let Some(value) = archived {
        body.insert("archived".to_owned(), Value::Bool(value));
    }
    Ok(Value::Object(body).to_string())
}

fn inbox_stamp_planned(want: Option<bool>, before: Option<i64>, got: Option<i64>) -> bool {
    match want {
        None => got == before,
        Some(true) => got.is_some(),
        Some(false) => got.is_none(),
    }
}

fn inbox_receipt_of(
    body: &str,
    id: &str,
    read: Option<bool>,
    archived: Option<bool>,
    before_read_at: Option<i64>,
    before_archived_at: Option<i64>,
) -> Result<InboxReceipt, ServiceError> {
    let data = data_of(body)?;
    let receipt = || {
        ServiceError::Unavailable(
            "Saved, but the inbox receipt could not be verified. Refresh the inbox.".into(),
        )
    };
    if data.as_object().map(|object| object.len()) != Some(3) {
        return Err(receipt());
    }
    let receipt_id = req_text(&data, "id")
        .filter(|value| !value.is_empty())
        .ok_or_else(receipt)?;
    let read_at = inbox_stamp_of(&data, "readAt").ok_or_else(receipt)?;
    let archived_at = inbox_stamp_of(&data, "archivedAt").ok_or_else(receipt)?;
    if receipt_id != id
        || !inbox_stamp_planned(read, before_read_at, read_at)
        || !inbox_stamp_planned(archived, before_archived_at, archived_at)
    {
        return Err(receipt());
    }
    Ok(InboxReceipt {
        id: receipt_id,
        read_at,
        archived_at,
    })
}

fn receipt_of(
    body: &str,
    expected_id: &str,
    expected_version: i64,
    expected_status: &str,
) -> Result<CollabReceipt, ServiceError> {
    let data = data_of(body)?;
    let receipt = || {
        ServiceError::Unavailable(
            "Saved, but the collaboration receipt could not be verified. Refresh the list."
                .into(),
        )
    };
    if data.as_object().map(|object| object.len()) != Some(3) {
        return Err(receipt());
    }
    let id = req_text(&data, "id").filter(|value| !value.is_empty()).ok_or_else(receipt)?;
    let version = req_int(&data, "version").ok_or_else(receipt)?;
    let status = req_text(&data, "status").ok_or_else(receipt)?;
    if id != expected_id || version != expected_version || status != expected_status {
        return Err(receipt());
    }
    Ok(CollabReceipt {
        id,
        version,
        status,
    })
}

pub(crate) fn credit_minor_of(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    let (negative, digits) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed),
    };
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (digits, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || digits.contains('.') && fraction.is_empty()
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > 2 && !fraction[2..].bytes().all(|byte| byte == b'0')
    {
        return None;
    }
    let mut units: i128 = 0;
    for byte in whole.bytes() {
        units = units.checked_mul(10)?.checked_add(i128::from(byte - b'0'))?;
    }
    units = units.checked_mul(100)?;
    let mut scale = 10_i128;
    for byte in fraction.bytes().take(2) {
        units = units.checked_add(i128::from(byte - b'0') * scale)?;
        scale /= 10;
    }
    let value = if negative { -units } else { units };
    if !(-9_007_199_254_740_991..=9_007_199_254_740_991).contains(&value) {
        return None;
    }
    i64::try_from(value).ok()
}

struct CustomerWant {
    code: String,
    name: String,
    currency: String,
    tax: Option<String>,
    terms: i64,
    credit: String,
    minor: i64,
}

fn customer_fields(
    context_key: &str,
    code: &str,
    name: &str,
    currency: &str,
    tax_registration: Option<&str>,
    payment_terms_days: i64,
    credit_limit: &str,
) -> Result<(String, CustomerWant), ServiceError> {
    let invalid = |message: &str| ServiceError::Invalid(message.to_owned());
    let context_key = context_key.trim();
    if context_key.len() != 64
        || !context_key
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(invalid("Review the current customer references before submitting."));
    }
    let code = code.trim();
    if !(1..=64).contains(&code.encode_utf16().count()) {
        return Err(invalid("Enter a customer code of 1 to 64 characters."));
    }
    let name = name.trim();
    if !(1..=200).contains(&name.encode_utf16().count()) {
        return Err(invalid("Enter a customer name of 1 to 200 characters."));
    }
    let currency = currency.trim().to_uppercase();
    if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(invalid("Choose a currency."));
    }
    let tax_registration = tax_registration
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if tax_registration.is_some_and(|value| value.encode_utf16().count() > 100) {
        return Err(invalid("Tax registration must be at most 100 characters."));
    }
    if !(0..=365).contains(&payment_terms_days) {
        return Err(invalid("Enter payment terms of 0 to 365 days."));
    }
    let credit_limit = credit_limit.trim();
    let Some(credit_minor) = credit_minor_of(credit_limit) else {
        return Err(invalid("Enter a credit limit amount."));
    };
    Ok((
        context_key.to_owned(),
        CustomerWant {
            code: code.to_owned(),
            name: name.to_owned(),
            currency,
            tax: tax_registration.map(str::to_owned),
            terms: payment_terms_days,
            credit: credit_limit.to_owned(),
            minor: credit_minor,
        },
    ))
}

#[allow(clippy::too_many_arguments)]
fn customer_body(
    expected_version: i64,
    context_key: &str,
    code: &str,
    name: &str,
    currency: &str,
    tax_registration: Option<&str>,
    payment_terms_days: i64,
    credit_limit: &str,
) -> Result<(String, CustomerWant), ServiceError> {
    if expected_version != 0 {
        return Err(ServiceError::Invalid(
            "Refresh the customer references before continuing.".into(),
        ));
    }
    let (context_key, want) = customer_fields(
        context_key,
        code,
        name,
        currency,
        tax_registration,
        payment_terms_days,
        credit_limit,
    )?;
    let mut input = serde_json::json!({
        "kind": "customer",
        "code": want.code,
        "name": want.name,
        "currency": want.currency,
        "paymentTermsDays": want.terms,
        "creditLimit": want.credit,
    });
    if let Some(tax) = &want.tax {
        input["taxRegistration"] = Value::String(tax.clone());
    }
    let body = serde_json::json!({
        "expectedVersion": 0,
        "contextKey": context_key,
        "input": input,
    })
    .to_string();
    Ok((body, want))
}

fn customer_receipt_err() -> ServiceError {
    ServiceError::Unavailable(
        "Saved, but the customer receipt could not be verified. Refresh customer preparation."
            .into(),
    )
}

fn customer_result_id(data: &Value, want: &CustomerWant) -> Result<String, ServiceError> {
    let err = customer_receipt_err;
    let id = req_text(data, "id")
        .filter(|value| value.starts_with("party-") && value.len() > 6)
        .ok_or_else(err)?;
    let tax = match data.get("taxRegistration") {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Null) | None => None,
        _ => return Err(err()),
    };
    if req_text(data, "kind").as_deref() != Some("customer")
        || req_text(data, "code").as_deref() != Some(want.code.as_str())
        || req_text(data, "name").as_deref() != Some(want.name.as_str())
        || req_text(data, "currency").as_deref() != Some(want.currency.as_str())
        || tax.as_ref() != want.tax.as_ref()
        || req_int(data, "paymentTermsDays") != Some(want.terms)
        || req_text(data, "creditLimit").as_deref() != Some(want.credit.as_str())
        || req_int(data, "creditLimitMinor") != Some(want.minor)
    {
        return Err(err());
    }
    Ok(id)
}

#[allow(clippy::too_many_arguments)]
fn customer_confirmation_of(
    data: &Value,
    key: &str,
    company: Option<&str>,
    id: &str,
    code: &str,
    name: &str,
    currency: &str,
) -> Result<CustomerConfirmation, ServiceError> {
    let err = customer_receipt_err;
    let company_id = req_text(data, "companyId")
        .filter(|value| !value.is_empty())
        .ok_or_else(err)?;
    if company.is_some_and(|known| known != company_id)
        || req_text(data, "commandId").as_deref() != Some(key)
        || req_text(data, "id").as_deref() != Some(id)
        || req_text(data, "kind").as_deref() != Some("customer")
        || req_text(data, "code").as_deref() != Some(code)
        || req_text(data, "name").as_deref() != Some(name)
        || req_text(data, "currency").as_deref() != Some(currency)
    {
        return Err(err());
    }
    let status = req_text(data, "status")
        .filter(|value| matches!(value.as_str(), "active" | "blocked"))
        .ok_or_else(err)?;
    Ok(CustomerConfirmation {
        command_id: key.to_owned(),
        company_id,
        id: id.to_owned(),
        status,
        code: code.to_owned(),
        name: name.to_owned(),
        currency: currency.to_owned(),
    })
}

struct AgreementCreateWant {
    start_date: String,
    currency: String,
    visit_rate_minor: i64,
}

fn agreement_id_ok(value: &str, message: &str) -> Result<String, ServiceError> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.encode_utf16().count() > 400 {
        Err(ServiceError::Invalid(message.to_owned()))
    } else {
        Ok(trimmed.to_owned())
    }
}

#[allow(clippy::too_many_arguments)]
fn agreement_create_body(
    branch_id: &str,
    department_id: Option<&str>,
    customer_id: &str,
    asset_id: Option<&str>,
    title: &str,
    start_date: &str,
    end_date: &str,
    currency: &str,
    visit_rate_minor: i64,
    warranty_discount_bps: i64,
) -> Result<(String, AgreementCreateWant), ServiceError> {
    let invalid = |message: &str| ServiceError::Invalid(message.to_owned());
    let branch_id = agreement_id_ok(branch_id, "Choose a branch.")?;
    let department_id = match department_id {
        Some(value) if !value.trim().is_empty() => {
            Some(agreement_id_ok(value, "Choose a department.")?)
        }
        _ => None,
    };
    let customer_id = agreement_id_ok(customer_id, "Choose a customer.")?;
    let asset_id = match asset_id {
        Some(value) if !value.trim().is_empty() => {
            Some(agreement_id_ok(value, "Choose an asset.")?)
        }
        _ => None,
    };
    let title = title.trim();
    if !(3..=160).contains(&title.encode_utf16().count()) {
        return Err(invalid("Enter an agreement title of 3 to 160 characters."));
    }
    let start_date = start_date.trim();
    let end_date = end_date.trim();
    if !count_date_ok(start_date) || !count_date_ok(end_date) || end_date < start_date {
        return Err(invalid("Choose valid agreement dates with the end on or after the start."));
    }
    let currency = currency.trim().to_uppercase();
    if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(invalid("Choose a currency."));
    }
    if !(0..=9_007_199_254_740_991).contains(&visit_rate_minor) {
        return Err(invalid("Enter a visit rate of zero or more."));
    }
    if !(0..=10_000).contains(&warranty_discount_bps) {
        return Err(invalid("Enter a warranty discount between 0 and 100 percent."));
    }
    let body = serde_json::json!({
        "entity": "agreement",
        "branchId": branch_id,
        "departmentId": department_id,
        "customerId": customer_id,
        "assetId": asset_id,
        "title": title,
        "startDate": start_date,
        "endDate": end_date,
        "currency": currency,
        "visitRateMinor": visit_rate_minor,
        "warrantyDiscountBps": warranty_discount_bps,
    })
    .to_string();
    Ok((
        body,
        AgreementCreateWant {
            start_date: start_date.to_owned(),
            currency,
            visit_rate_minor,
        },
    ))
}

fn agreement_review_body(
    id: &str,
    action: AgreementReviewAction,
    expected_version: i64,
    reason: &str,
) -> Result<(String, String), ServiceError> {
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the agreement before continuing.".into(),
        ));
    }
    let Some(reason) = text4000(reason).filter(|value| value.chars().count() <= 3000) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    let id = agreement_id_ok(id, "Refresh the agreement before continuing.")?;
    let body = serde_json::json!({
        "entity": "agreement",
        "id": id,
        "action": action.wire(),
        "expectedVersion": expected_version,
        "reason": reason,
    })
    .to_string();
    Ok((body, reason))
}

fn agreement_receipt_err() -> ServiceError {
    ServiceError::Unavailable(
        "Saved, but the agreement receipt could not be verified. Refresh the agreements list."
            .into(),
    )
}

fn agreement_post_receipt(
    data: &Value,
    expected_id: &str,
    expected_status: &str,
    expected_version: i64,
) -> Result<AgreementReceipt, ServiceError> {
    let err = agreement_receipt_err;
    if data.as_object().map(|object| object.len()) != Some(3) {
        return Err(err());
    }
    let id = req_text(data, "id").filter(|value| !value.is_empty()).ok_or_else(err)?;
    let status = req_text(data, "status").ok_or_else(err)?;
    let version = req_int(data, "version").ok_or_else(err)?;
    if id != expected_id || status != expected_status || version != expected_version {
        return Err(err());
    }
    Ok(AgreementReceipt { id, status, version })
}

fn agreement_readback_context_ok(root: &Value, company: Option<&str>) -> bool {
    let Some(context) = root.get("context").filter(|value| value.is_object()) else {
        return false;
    };
    company.is_none_or(|expected| req_text(context, "companyId").as_deref() == Some(expected))
}

fn agreement_receipt_block(row: &Value) -> Option<(String, String, i64)> {
    if row.as_object().map(|object| object.len()) != Some(3) {
        return None;
    }
    Some((
        req_text(row, "id").filter(|value| !value.is_empty())?,
        req_text(row, "status").filter(|value| !value.is_empty())?,
        req_int(row, "version")?,
    ))
}

fn agreement_create_readback_of(
    root: &Value,
    key: &str,
    want: &AgreementCreateWant,
    company: Option<&str>,
) -> Result<AgreementReceipt, ServiceError> {
    let err = agreement_receipt_err;
    if !agreement_readback_context_ok(root, company) {
        return Err(err());
    }
    let receipt_row = root
        .get("receipt")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let agreement_row = root
        .get("agreement")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let event = root
        .get("event")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let money = root
        .get("money")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let expected_id = format!("service-agreement-{key}");
    let (receipt_id, receipt_status, receipt_version) =
        agreement_receipt_block(receipt_row).ok_or_else(err)?;
    let agreement_block = agreement_receipt_block(agreement_row).ok_or_else(err)?;
    if receipt_id != expected_id
        || receipt_status != "draft"
        || receipt_version != 1
        || agreement_block != (receipt_id.clone(), receipt_status.clone(), receipt_version)
        || req_int(event, "version") != Some(1)
        || req_text(event, "action").as_deref() != Some("create")
        || req_text(event, "status").as_deref() != Some("draft")
        || req_text(event, "reason").as_deref()
            != Some("Agreement drafted for independent review")
        || req_text(event, "actorId").is_none_or(|value| value.is_empty())
        || req_text(money, "transactionDate").as_deref() != Some(want.start_date.as_str())
        || req_text(money, "currency").as_deref() != Some(want.currency.as_str())
        || req_int(money, "currencyScale") != Some(2)
        || req_text(money, "amountUnits").as_deref()
            != Some(want.visit_rate_minor.to_string().as_str())
    {
        return Err(err());
    }
    Ok(AgreementReceipt {
        id: receipt_id,
        status: receipt_status,
        version: receipt_version,
    })
}

fn agreement_review_readback_of(
    root: &Value,
    id: &str,
    action: AgreementReviewAction,
    expected_version: i64,
    reason: &str,
    company: Option<&str>,
) -> Result<AgreementReceipt, ServiceError> {
    let err = agreement_receipt_err;
    if !agreement_readback_context_ok(root, company) {
        return Err(err());
    }
    let receipt_row = root
        .get("receipt")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let agreement_row = root
        .get("agreement")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let event = root
        .get("event")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let receipt_block = agreement_receipt_block(receipt_row).ok_or_else(err)?;
    let agreement_block = agreement_receipt_block(agreement_row).ok_or_else(err)?;
    let expected = (
        id.to_owned(),
        action.receipt_status().to_owned(),
        expected_version + 1,
    );
    if receipt_block != expected
        || agreement_block != expected
        || req_int(event, "version") != Some(expected_version + 1)
        || req_text(event, "action").as_deref() != Some(action.wire())
        || req_text(event, "status").as_deref() != Some(action.receipt_status())
        || req_text(event, "reason").as_deref() != Some(reason)
        || req_text(event, "actorId").is_none_or(|value| value.is_empty())
    {
        return Err(err());
    }
    Ok(AgreementReceipt {
        id: receipt_block.0,
        status: receipt_block.1,
        version: receipt_block.2,
    })
}

struct RequestCreateWant {
    agreement_id: String,
    agreement_version: i64,
    issue: String,
    site: String,
    technician_id: String,
    scheduled_at: Option<i64>,
    status: &'static str,
}

#[allow(clippy::too_many_arguments)]
fn request_create_body(
    agreement_id: &str,
    agreement_version: i64,
    title: &str,
    issue: &str,
    site: &str,
    technician_id: &str,
    scheduled_at: Option<i64>,
) -> Result<(String, RequestCreateWant), ServiceError> {
    let invalid = |message: &str| ServiceError::Invalid(message.to_owned());
    let agreement_id = agreement_id_ok(agreement_id, "Choose an agreement.")?;
    if !(1..=9_007_199_254_740_991).contains(&agreement_version) {
        return Err(invalid("Refresh the agreement before requesting service."));
    }
    let title = title.trim();
    if !(3..=160).contains(&title.chars().count()) {
        return Err(invalid("Enter a request title of 3 to 160 characters."));
    }
    let issue = issue.trim();
    if !(3..=3000).contains(&issue.chars().count()) {
        return Err(invalid("Describe the issue in 3 to 3000 characters."));
    }
    let site = site.trim();
    if !(3..=300).contains(&site.chars().count()) {
        return Err(invalid("Enter the service site in 3 to 300 characters."));
    }
    let technician_id = agreement_id_ok(technician_id, "Choose a technician.")?;
    if scheduled_at.is_some_and(|value| !(1..=9_007_199_254_740_991).contains(&value)) {
        return Err(invalid("Choose a valid scheduled time."));
    }
    let mut body = serde_json::json!({
        "entity": "request",
        "agreementId": agreement_id,
        "agreementVersion": agreement_version,
        "title": title,
        "issue": issue,
        "site": site,
        "technicianId": technician_id,
    });
    if let Some(value) = scheduled_at {
        body["scheduledAt"] = Value::from(value);
    }
    let want = RequestCreateWant {
        agreement_id,
        agreement_version,
        issue: issue.to_owned(),
        site: site.to_owned(),
        technician_id,
        scheduled_at,
        status: if scheduled_at.is_some() {
            "scheduled"
        } else {
            "open"
        },
    };
    Ok((body.to_string(), want))
}

fn request_receipt_err() -> ServiceError {
    ServiceError::Unavailable(
        "Saved, but the service request receipt could not be verified. Refresh the jobs list."
            .into(),
    )
}

fn request_post_receipt(
    data: &Value,
    expected_id: &str,
    expected_ticket_id: &str,
    expected_status: &str,
) -> Result<RequestReceipt, ServiceError> {
    let err = request_receipt_err;
    if data.as_object().map(|object| object.len()) != Some(4) {
        return Err(err());
    }
    let id = req_text(data, "id").filter(|value| !value.is_empty()).ok_or_else(err)?;
    let ticket_id = req_text(data, "ticketId")
        .filter(|value| !value.is_empty())
        .ok_or_else(err)?;
    let status = req_text(data, "status").ok_or_else(err)?;
    let version = req_int(data, "version").ok_or_else(err)?;
    if id != expected_id
        || ticket_id != expected_ticket_id
        || status != expected_status
        || version != 1
    {
        return Err(err());
    }
    Ok(RequestReceipt {
        id,
        ticket_id,
        status,
        version,
    })
}

fn request_readback_of(
    root: &Value,
    key: &str,
    want: &RequestCreateWant,
    company: Option<&str>,
) -> Result<RequestReceipt, ServiceError> {
    let err = request_receipt_err;
    if !agreement_readback_context_ok(root, company) {
        return Err(err());
    }
    let receipt_row = root
        .get("receipt")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let order = root
        .get("order")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let ticket = root
        .get("ticket")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let event = root
        .get("event")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let expected = (
        format!("service-order-{key}"),
        format!("ticket-{key}"),
        want.status.to_owned(),
        1,
    );
    let receipt = request_post_receipt(receipt_row, &expected.0, &expected.1, &expected.2)?;
    if order.as_object().map(|object| object.len()) != Some(7)
        || req_text(order, "id").as_deref() != Some(expected.0.as_str())
        || req_text(order, "ticketId").as_deref() != Some(expected.1.as_str())
        || req_text(order, "agreementId").as_deref() != Some(want.agreement_id.as_str())
        || req_int(order, "agreementVersion") != Some(want.agreement_version)
        || req_text(order, "customerId").is_none_or(|value| value.is_empty())
        || req_text(order, "status").as_deref() != Some(want.status)
        || req_int(order, "version") != Some(1)
        || ticket.as_object().map(|object| object.len()) != Some(3)
        || req_text(ticket, "id").as_deref() != Some(expected.1.as_str())
        || req_text(ticket, "status").is_none_or(|value| value.is_empty())
        || req_int(ticket, "version") != Some(1)
        || req_int(event, "version") != Some(1)
        || req_text(event, "status").as_deref() != Some(want.status)
        || req_text(event, "issue").as_deref() != Some(want.issue.as_str())
        || req_text(event, "site").as_deref() != Some(want.site.as_str())
        || req_text(event, "technicianId").as_deref() != Some(want.technician_id.as_str())
        || opt_int(event, "scheduledAt") != Some(want.scheduled_at)
        || req_text(event, "actorId").is_none_or(|value| value.is_empty())
    {
        return Err(err());
    }
    Ok(receipt)
}

struct OrderCreateWant {
    ticket_id: String,
    ticket_version: i64,
    customer_id: String,
    agreement_id: String,
    agreement_version: i64,
    asset_id: Option<String>,
    issue: String,
    site: String,
    technician_id: String,
    scheduled_at: Option<i64>,
    status: &'static str,
}

fn ticket_reference_of(row: &Value) -> Option<TicketReference> {
    let id = req_text(row, "id")?;
    let customer_id = req_text(row, "customer_id")?;
    let branch_id = req_text(row, "branch_id")?;
    let version = req_int(row, "version")?;
    if id.is_empty() || customer_id.is_empty() || branch_id.is_empty() || version < 1 {
        return None;
    }
    Some(TicketReference {
        id,
        title: req_text(row, "title")?,
        version,
        customer_id,
        branch_id,
        department_id: agreement_opt_id(row, "department_id")?,
    })
}

fn order_create_source_of(data: &Value) -> Result<OrderCreateSource, ServiceError> {
    let malformed = || ServiceError::Unavailable("malformed service order source".into());
    let rows = |key: &str| -> Result<Vec<Value>, ServiceError> {
        data.get(key)
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(|| ServiceError::Unavailable(format!("missing {key}")))
    };
    bool_of(data, "canCreateOrder")?;
    bool_of(data, "canUseAssetReferences")?;
    let tickets = rows("tickets")?
        .iter()
        .map(|row| ticket_reference_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<TicketReference>, ServiceError>>()?;
    let agreements = rows("agreements")?
        .iter()
        .map(|row| agreement_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<Agreement>, ServiceError>>()?;
    let mut assets = Vec::new();
    for row in rows("assets")? {
        assets.push(AgreementAsset {
            id: req_text(&row, "id").ok_or_else(malformed)?,
            code: req_text(&row, "code").ok_or_else(malformed)?,
            name: req_text(&row, "name").ok_or_else(malformed)?,
            version: req_int(&row, "version").ok_or_else(malformed)?,
            branch_id: req_text(&row, "branch_id").ok_or_else(malformed)?,
            department_id: agreement_opt_id(&row, "department_id").ok_or_else(malformed)?,
        });
    }
    Ok(OrderCreateSource {
        can_create_order: data
            .get("canCreateOrder")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        can_use_asset_references: data
            .get("canUseAssetReferences")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        tickets,
        agreements,
        assets,
    })
}

#[allow(clippy::too_many_arguments)]
fn order_create_body(
    ticket_id: &str,
    ticket_version: i64,
    customer_id: &str,
    agreement_id: &str,
    agreement_version: i64,
    asset_id: Option<&str>,
    issue: &str,
    site: &str,
    technician_id: &str,
    scheduled_at: Option<i64>,
) -> Result<(String, OrderCreateWant), ServiceError> {
    let invalid = |message: &str| ServiceError::Invalid(message.to_owned());
    let ticket_id = agreement_id_ok(ticket_id, "Choose a support case.")?;
    if !(1..=9_007_199_254_740_991).contains(&ticket_version) {
        return Err(invalid("Refresh the support case before creating the order."));
    }
    let customer_id = agreement_id_ok(customer_id, "Refresh the support case before creating the order.")?;
    let agreement_id = agreement_id_ok(agreement_id, "Choose an active agreement.")?;
    if !(1..=9_007_199_254_740_991).contains(&agreement_version) {
        return Err(invalid("Refresh the agreement before creating the order."));
    }
    let asset_id = match asset_id {
        Some(value) if !value.trim().is_empty() => {
            Some(agreement_id_ok(value, "Choose an asset or leave it unlinked.")?)
        }
        _ => None,
    };
    let issue = issue.trim();
    if !(3..=3000).contains(&issue.chars().count()) {
        return Err(invalid("Describe the issue in 3 to 3000 characters."));
    }
    let site = site.trim();
    if !(3..=300).contains(&site.chars().count()) {
        return Err(invalid("Enter the service site in 3 to 300 characters."));
    }
    let technician_id = agreement_id_ok(technician_id, "Choose a technician.")?;
    if scheduled_at.is_some_and(|value| !(1..=9_007_199_254_740_991).contains(&value)) {
        return Err(invalid("Choose a valid scheduled time."));
    }
    let mut body = serde_json::json!({
        "ticketId": ticket_id,
        "ticketVersion": ticket_version,
        "agreementId": agreement_id,
        "agreementVersion": agreement_version,
        "issue": issue,
        "site": site,
        "technicianId": technician_id,
    });
    if let Some(value) = &asset_id {
        body["assetId"] = Value::from(value.as_str());
    }
    if let Some(value) = scheduled_at {
        body["scheduledAt"] = Value::from(value);
    }
    let want = OrderCreateWant {
        ticket_id,
        ticket_version,
        customer_id,
        agreement_id,
        agreement_version,
        asset_id,
        issue: issue.to_owned(),
        site: site.to_owned(),
        technician_id,
        scheduled_at,
        status: if scheduled_at.is_some() {
            "scheduled"
        } else {
            "open"
        },
    };
    Ok((body.to_string(), want))
}

fn order_receipt_err() -> ServiceError {
    ServiceError::Unavailable(
        "Saved, but the service order receipt could not be verified. Refresh the jobs list."
            .into(),
    )
}

fn order_post_receipt(
    data: &Value,
    expected_id: &str,
    expected_status: &str,
) -> Result<OrderCreateReceipt, ServiceError> {
    let err = order_receipt_err;
    if data.as_object().map(|object| object.len()) != Some(3) {
        return Err(err());
    }
    let id = req_text(data, "id").filter(|value| !value.is_empty()).ok_or_else(err)?;
    let status = req_text(data, "status").ok_or_else(err)?;
    let version = req_int(data, "version").ok_or_else(err)?;
    if id != expected_id || status != expected_status || version != 1 {
        return Err(err());
    }
    Ok(OrderCreateReceipt {
        id,
        status,
        version,
    })
}

fn order_readback_of(
    root: &Value,
    key: &str,
    want: &OrderCreateWant,
    company: Option<&str>,
    user: Option<&str>,
) -> Result<OrderCreateReceipt, ServiceError> {
    let err = order_receipt_err;
    if !agreement_readback_context_ok(root, company) {
        return Err(err());
    }
    let receipt_row = root
        .get("receipt")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let order = root
        .get("order")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let ticket = root
        .get("ticket")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let event = root
        .get("event")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let expected_id = format!("service-order-{key}");
    let receipt = order_post_receipt(receipt_row, &expected_id, want.status)?;
    if order.as_object().map(|object| object.len()) != Some(9)
        || req_text(order, "id").as_deref() != Some(expected_id.as_str())
        || req_text(order, "ticketId").as_deref() != Some(want.ticket_id.as_str())
        || req_int(order, "ticketVersion") != Some(want.ticket_version)
        || req_text(order, "agreementId").as_deref() != Some(want.agreement_id.as_str())
        || req_int(order, "agreementVersion") != Some(want.agreement_version)
        || req_text(order, "customerId").as_deref() != Some(want.customer_id.as_str())
        || agreement_opt_id(order, "assetId") != Some(want.asset_id.clone())
        || req_text(order, "status").is_none_or(|value| value.is_empty())
        || req_int(order, "version").is_none_or(|value| value < 1)
        || ticket.as_object().map(|object| object.len()) != Some(3)
        || req_text(ticket, "id").as_deref() != Some(want.ticket_id.as_str())
        || req_text(ticket, "status").is_none_or(|value| value.is_empty())
        || req_int(ticket, "version").is_none_or(|value| value < want.ticket_version)
        || req_int(event, "version") != Some(1)
        || req_text(event, "status").as_deref() != Some(want.status)
        || req_text(event, "issue").as_deref() != Some(want.issue.as_str())
        || req_text(event, "site").as_deref() != Some(want.site.as_str())
        || req_text(event, "technicianId").as_deref() != Some(want.technician_id.as_str())
        || opt_int(event, "scheduledAt") != Some(want.scheduled_at)
        || req_text(event, "actorId").is_none_or(|value| value.is_empty())
        || user.is_some_and(|expected| req_text(event, "actorId").as_deref() != Some(expected))
    {
        return Err(err());
    }
    Ok(receipt)
}

fn agreement_opt_id(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(Value::String(value)) if !value.is_empty() => Some(Some(value.clone())),
        _ => None,
    }
}

fn agreement_of(row: &Value) -> Option<Agreement> {
    let id = req_text(row, "id")?;
    let title = req_text(row, "title")?;
    let status = req_text(row, "status")?;
    if id.is_empty() || title.is_empty() || !matches!(status.as_str(), "draft" | "active" | "rejected" | "retired") {
        return None;
    }
    Some(Agreement {
        id,
        title,
        status,
        version: req_int(row, "version")?,
        customer_id: req_text(row, "customer_id")?,
        customer_name: req_text(row, "customer_name")?,
        branch_id: req_text(row, "branch_id")?,
        department_id: agreement_opt_id(row, "department_id")?,
        asset_id: agreement_opt_id(row, "asset_id")?,
        asset_code: agreement_opt_id(row, "asset_code")?,
        start_date: req_text(row, "start_date")?,
        end_date: req_text(row, "end_date")?,
        currency: req_text(row, "currency")?,
        visit_rate_minor: req_int(row, "visit_rate_minor")?,
        warranty_discount_bps: req_int(row, "warranty_discount_bps")?,
        can_review: flag_of(row, "can_review")?,
        can_activate: flag_of(row, "can_activate")?,
        can_reject: flag_of(row, "can_reject")?,
        can_retire: flag_of(row, "can_retire")?,
        can_request: flag_of(row, "can_request")?,
    })
}

fn agreement_workspace_of(data: &Value) -> Result<AgreementWorkspace, ServiceError> {
    let malformed = || ServiceError::Unavailable("malformed agreement workspace".into());
    let rows = |key: &str| -> Result<Vec<Value>, ServiceError> {
        data.get(key)
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(|| ServiceError::Unavailable(format!("missing {key}")))
    };
    bool_of(data, "canCreateAgreement")?;
    bool_of(data, "canUseAssetReferences")?;
    let workspace_key = req_text(data, "workspaceKey")
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?;
    let scope = data
        .get("referenceScope")
        .filter(|value| value.is_object())
        .ok_or_else(malformed)?;
    let agreements = rows("agreements")?
        .iter()
        .map(|row| agreement_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<Agreement>, ServiceError>>()?;
    let mut customers = Vec::new();
    for row in rows("customers")? {
        customers.push(CustomerReference {
            id: req_text(&row, "id").ok_or_else(malformed)?,
            code: req_text(&row, "code").unwrap_or_default(),
            name: req_text(&row, "name").ok_or_else(malformed)?,
            currency: req_text(&row, "currency").ok_or_else(malformed)?,
        });
    }
    let mut nodes = Vec::new();
    for row in rows("nodes")? {
        let kind = req_text(&row, "kind").ok_or_else(malformed)?;
        if !matches!(kind.as_str(), "branch" | "headquarters" | "department") {
            return Err(malformed());
        }
        nodes.push(AgreementNode {
            id: req_text(&row, "id").ok_or_else(malformed)?,
            kind,
            display_name: req_text(&row, "display_name").ok_or_else(malformed)?,
            branch_id: req_text(&row, "branch_id").unwrap_or_default(),
        });
    }
    let mut assets = Vec::new();
    for row in rows("assets")? {
        assets.push(AgreementAsset {
            id: req_text(&row, "id").ok_or_else(malformed)?,
            code: req_text(&row, "code").ok_or_else(malformed)?,
            name: req_text(&row, "name").ok_or_else(malformed)?,
            version: req_int(&row, "version").ok_or_else(malformed)?,
            branch_id: req_text(&row, "branch_id").ok_or_else(malformed)?,
            department_id: agreement_opt_id(&row, "department_id").ok_or_else(malformed)?,
        });
    }
    Ok(AgreementWorkspace {
        workspace_key,
        can_create_agreement: data
            .get("canCreateAgreement")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        can_use_asset_references: data
            .get("canUseAssetReferences")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        scope_branch_id: agreement_opt_id(scope, "branchId").ok_or_else(malformed)?,
        scope_department_id: agreement_opt_id(scope, "departmentId").ok_or_else(malformed)?,
        agreements,
        customers,
        nodes,
        assets,
    })
}

fn agreement_workspace_context_ok(
    body: &str,
    context: Option<&Context>,
    workspace: &AgreementWorkspace,
) -> bool {
    let Ok(root) = serde_json::from_str::<Value>(body) else {
        return false;
    };
    let Some(envelope) = root.get("context").filter(|value| value.is_object()) else {
        return false;
    };
    let Some(current) = context else {
        return false;
    };
    const KEYS: [&str; 15] = [
        "userId",
        "holdingId",
        "companyId",
        "branchId",
        "departmentId",
        "branchSlug",
        "departmentSlug",
        "assignmentId",
        "assignmentVersion",
        "revision",
        "role",
        "assignmentScopeKind",
        "modules",
        "permissions",
        "expiresAt",
    ];
    let Some(object) = envelope.as_object() else {
        return false;
    };
    if object.len() != KEYS.len() || !KEYS.iter().all(|key| object.contains_key(*key)) {
        return false;
    }
    let nonempty = |key: &str| {
        req_text(envelope, key).is_some_and(|value| !value.is_empty())
    };
    if !nonempty("userId")
        || !nonempty("holdingId")
        || !nonempty("companyId")
        || !nonempty("assignmentId")
        || !nonempty("role")
        || !matches!(
            req_text(envelope, "assignmentScopeKind").as_deref(),
            Some("holding" | "branch" | "department")
        )
    {
        return false;
    }
    for key in ["branchId", "departmentId", "branchSlug", "departmentSlug"] {
        if agreement_opt_id(envelope, key).is_none() {
            return false;
        }
    }
    if req_int(envelope, "expiresAt")
        .is_none_or(|value| !(1..=9_007_199_254_740_991).contains(&value))
    {
        return false;
    }
    for key in ["modules", "permissions"] {
        let valid = envelope
            .get(key)
            .and_then(Value::as_array)
            .is_some_and(|rows| {
                rows.iter()
                    .all(|row| row.as_str().is_some_and(|value| !value.is_empty()))
            });
        if !valid {
            return false;
        }
    }
    req_text(envelope, "companyId").as_deref() == Some(current.company())
        && req_text(envelope, "assignmentId").as_deref() == Some(current.assignment())
        && envelope
            .get("revision")
            .and_then(Value::as_u64)
            .is_some_and(|value| value == current.revision())
        && envelope
            .get("assignmentVersion")
            .and_then(Value::as_u64)
            .is_some_and(|value| value == current.assignment_version())
        && agreement_opt_id(envelope, "branchSlug")
            == Some(current.branch().map(str::to_owned))
        && agreement_opt_id(envelope, "departmentSlug")
            == Some(current.department().map(str::to_owned))
        && agreement_opt_id(envelope, "branchId")
            == Some(workspace.scope_branch_id.clone())
        && agreement_opt_id(envelope, "departmentId")
            == Some(workspace.scope_department_id.clone())
}

fn parts_context_key(value: &str) -> Result<String, ServiceError> {
    let trimmed = value.trim();
    if trimmed.len() == 64
        && trimmed
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        Ok(trimmed.to_owned())
    } else {
        Err(ServiceError::Invalid(
            "Review the current parts references before submitting.".into(),
        ))
    }
}

fn parts_reason(value: &str) -> Result<String, ServiceError> {
    let trimmed = value.trim();
    if (3..=1000).contains(&trimmed.encode_utf16().count()) {
        Ok(trimmed.to_owned())
    } else {
        Err(ServiceError::Invalid(
            "Enter a reason of 3 to 1000 characters.".into(),
        ))
    }
}

fn parts_id(value: &str) -> Result<String, ServiceError> {
    let trimmed = value.trim();
    if (1..=180).contains(&trimmed.encode_utf16().count()) {
        Ok(trimmed.to_owned())
    } else {
        Err(ServiceError::Invalid("Choose every parts account.".into()))
    }
}

fn parts_receipt_err() -> ServiceError {
    ServiceError::Unavailable(
        "Saved, but the parts setup receipt could not be verified. Refresh parts setup.".into(),
    )
}

#[allow(clippy::too_many_arguments)]
fn parts_configure_body(
    expected_version: i64,
    context_key: &str,
    mapping: &PartsMapping,
    reason: &str,
    expected_sales_defaults: Option<&SalesIdentity>,
) -> Result<(String, PartsMapping), ServiceError> {
    if expected_version != 0 {
        return Err(ServiceError::Invalid(
            "Refresh the parts setup before continuing.".into(),
        ));
    }
    let context_key = parts_context_key(context_key)?;
    let reason = parts_reason(reason)?;
    let currency = mapping.currency.trim().to_uppercase();
    if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(ServiceError::Invalid(
            "Enter a document currency of 3 letters.".into(),
        ));
    }
    let normalized = PartsMapping {
        chart_id: parts_id(&mapping.chart_id)?,
        currency,
        receivable_account_id: parts_id(&mapping.receivable_account_id)?,
        payable_account_id: parts_id(&mapping.payable_account_id)?,
        revenue_account_id: parts_id(&mapping.revenue_account_id)?,
        inventory_account_id: parts_id(&mapping.inventory_account_id)?,
        clearing_account_id: parts_id(&mapping.clearing_account_id)?,
        cogs_account_id: parts_id(&mapping.cogs_account_id)?,
        input_tax_account_id: parts_id(&mapping.input_tax_account_id)?,
        output_tax_account_id: parts_id(&mapping.output_tax_account_id)?,
        cash_account_id: parts_id(&mapping.cash_account_id)?,
    };
    let sales = match expected_sales_defaults {
        Some(identity) => {
            if !(1..=180).contains(&identity.id.encode_utf16().count())
                || !(1..=9_007_199_254_740_991).contains(&identity.version)
            {
                return Err(ServiceError::Invalid(
                    "Review the approved Sales defaults before submitting.".into(),
                ));
            }
            serde_json::json!({"id": identity.id, "version": identity.version})
        }
        None => Value::Null,
    };
    let body = serde_json::json!({
        "expectedVersion": 0,
        "contextKey": context_key,
        "chartId": normalized.chart_id,
        "currency": normalized.currency,
        "reason": reason,
        "receivableAccountId": normalized.receivable_account_id,
        "payableAccountId": normalized.payable_account_id,
        "revenueAccountId": normalized.revenue_account_id,
        "inventoryAccountId": normalized.inventory_account_id,
        "clearingAccountId": normalized.clearing_account_id,
        "cogsAccountId": normalized.cogs_account_id,
        "inputTaxAccountId": normalized.input_tax_account_id,
        "outputTaxAccountId": normalized.output_tax_account_id,
        "cashAccountId": normalized.cash_account_id,
        "expectedSalesDefaults": sales,
    })
    .to_string();
    Ok((body, normalized))
}

fn parts_confirm_body(
    expected_version: i64,
    context_key: &str,
    reason: &str,
) -> Result<String, ServiceError> {
    if expected_version != 0 {
        return Err(ServiceError::Invalid(
            "Refresh the parts setup before continuing.".into(),
        ));
    }
    Ok(serde_json::json!({
        "expectedVersion": 0,
        "contextKey": parts_context_key(context_key)?,
        "reason": parts_reason(reason)?,
    })
    .to_string())
}

fn parts_receipt_of(data: &Value, want_status: &str) -> Result<PartsReceipt, ServiceError> {
    let err = parts_receipt_err;
    let Some(object) = data.as_object() else {
        return Err(err());
    };
    if object.len() != 3
        || !object.contains_key("id")
        || !object.contains_key("status")
        || !object.contains_key("version")
    {
        return Err(err());
    }
    let id = req_text(data, "id").filter(|value| !value.is_empty()).ok_or_else(err)?;
    if req_text(data, "status").as_deref() != Some(want_status)
        || req_int(data, "version") != Some(1)
    {
        return Err(err());
    }
    Ok(PartsReceipt {
        id,
        status: want_status.to_owned(),
        version: 1,
    })
}

fn prereq_receipt_err() -> ServiceError {
    ServiceError::Unavailable(
        "Saved, but the parts prerequisite receipt could not be verified. Refresh parts setup."
            .into(),
    )
}

fn prereq_currency_upper(value: &str, message: &str) -> Result<String, ServiceError> {
    if value.encode_utf16().count() != 3 {
        return Err(ServiceError::Invalid(message.to_owned()));
    }
    let upper = value.to_uppercase();
    if upper.len() != 3 || !upper.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(ServiceError::Invalid(message.to_owned()));
    }
    Ok(upper)
}

fn prereq_rate_ok(value: &str) -> bool {
    if value.is_empty() || value.len() > 39 {
        return false;
    }
    let mut parts = value.split('.');
    let whole = parts.next().unwrap_or_default();
    let fraction = parts.next();
    if parts.next().is_some()
        || whole.is_empty()
        || whole.len() > 20
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
    {
        return false;
    }
    if fraction.is_some_and(|frac| {
        frac.is_empty() || frac.len() > 18 || !frac.bytes().all(|byte| byte.is_ascii_digit())
    }) {
        return false;
    }
    value.bytes().any(|byte| (b'1'..=b'9').contains(&byte))
}

fn prereq_rate_equal(left: &str, right: &str) -> bool {
    let trim = |value: &str| -> String {
        if value.contains('.') {
            value
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_owned()
        } else {
            value.to_owned()
        }
    };
    trim(left) == trim(right)
}

fn prereq_chart_body(
    context_key: &str,
    name: &str,
    base_currency: &str,
    accounting_basis: Option<&str>,
) -> Result<(String, String, String, String), ServiceError> {
    let context_key = parts_context_key(context_key)?;
    let name = count_text(name, 1, 160, "Enter a chart name of 1 to 160 characters.")?;
    let base_currency = prereq_currency_upper(
        base_currency,
        "Enter a chart currency of 3 letters.",
    )?;
    let basis = match accounting_basis {
        Some(value) if !value.trim().is_empty() => {
            count_text(value, 1, 40, "Enter an accounting basis of 1 to 40 characters.")?
        }
        _ => "IFRS".to_owned(),
    };
    let mut input = serde_json::json!({
        "name": name,
        "baseCurrency": base_currency,
    });
    if accounting_basis.is_some_and(|value| !value.trim().is_empty()) {
        input["accountingBasis"] = Value::String(basis.clone());
    }
    let body = serde_json::json!({
        "expectedVersion": 0,
        "contextKey": context_key,
        "input": input,
    })
    .to_string();
    Ok((body, name, base_currency, basis))
}

#[allow(clippy::too_many_arguments)]
fn prereq_account_body(
    context_key: &str,
    chart_id: &str,
    code: &str,
    name: &str,
    category: &str,
    parent_id: Option<&str>,
    currency: Option<&str>,
    is_control: bool,
    control_kind: Option<&str>,
) -> Result<
    (
        String,
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        bool,
        String,
    ),
    ServiceError,
> {
    let context_key = parts_context_key(context_key)?;
    let chart_id = count_text(
        chart_id,
        1,
        2 * 1024 * 1024,
        "Choose a chart for the account.",
    )?;
    let code = count_text(code, 1, 40, "Enter an account code of 1 to 40 characters.")?;
    let name = count_text(name, 1, 160, "Enter an account name of 1 to 160 characters.")?;
    let category = category.trim();
    if !matches!(
        category,
        "asset" | "liability" | "equity" | "revenue" | "expense" | "other_income" | "other_expense"
    ) {
        return Err(ServiceError::Invalid(
            "Choose a valid account category.".into(),
        ));
    }
    let parent_id = match parent_id {
        Some(value) if !value.trim().is_empty() => {
            Some(count_text(
                value,
                1,
                128,
                "Enter a parent account of 1 to 128 characters.",
            )?)
        }
        _ => None,
    };
    let currency = match currency {
        Some(value) if !value.trim().is_empty() => Some(prereq_currency_upper(
            value,
            "Enter an account currency of 3 letters.",
        )?),
        _ => None,
    };
    let control_kind = match control_kind {
        Some(value) if !value.trim().is_empty() => {
            let picked = value.trim();
            if !matches!(picked, "none" | "receivable" | "payable" | "bank") {
                return Err(ServiceError::Invalid(
                    "Choose a valid control kind.".into(),
                ));
            }
            picked.to_owned()
        }
        _ => "none".to_owned(),
    };
    let mut input = serde_json::json!({
        "chartId": chart_id,
        "code": code,
        "name": name,
        "category": category,
        "isControl": is_control,
        "controlKind": control_kind,
    });
    if let Some(parent) = &parent_id {
        input["parentId"] = Value::String(parent.clone());
    }
    if let Some(money) = &currency {
        input["currency"] = Value::String(money.clone());
    }
    let body = serde_json::json!({
        "expectedVersion": 0,
        "contextKey": context_key,
        "input": input,
    })
    .to_string();
    Ok((
        body,
        chart_id,
        code,
        name,
        category.to_owned(),
        parent_id,
        currency,
        is_control,
        control_kind,
    ))
}

fn prereq_period_body(
    context_key: &str,
    name: &str,
    start_date: &str,
    end_date: &str,
) -> Result<(String, String, String, String), ServiceError> {
    let context_key = parts_context_key(context_key)?;
    let name = count_text(name, 1, 100, "Enter a period name of 1 to 100 characters.")?;
    if !count_date_ok(start_date) || !count_date_ok(end_date) {
        return Err(ServiceError::Invalid(
            "Enter valid period dates.".into(),
        ));
    }
    if end_date < start_date {
        return Err(ServiceError::Invalid(
            "Period end must be on or after its start.".into(),
        ));
    }
    let body = serde_json::json!({
        "expectedVersion": 0,
        "contextKey": context_key,
        "input": {
            "name": name,
            "startDate": start_date,
            "endDate": end_date,
        },
    })
    .to_string();
    Ok((
        body,
        name,
        start_date.to_owned(),
        end_date.to_owned(),
    ))
}

fn prereq_rate_body(
    context_key: &str,
    currency: &str,
    effective_date: &str,
    currency_per_usd: &str,
    note: Option<&str>,
) -> Result<(String, String, String, String), ServiceError> {
    let context_key = parts_context_key(context_key)?;
    if currency.len() != 3
        || currency == "USD"
        || !currency.bytes().all(|byte| byte.is_ascii_uppercase())
    {
        return Err(ServiceError::Invalid(
            "Enter a currency of 3 uppercase letters other than USD.".into(),
        ));
    }
    if !count_date_ok(effective_date) {
        return Err(ServiceError::Invalid(
            "Enter a valid effective date.".into(),
        ));
    }
    if !prereq_rate_ok(currency_per_usd) {
        return Err(ServiceError::Invalid(
            "Enter a positive exchange rate.".into(),
        ));
    }
    let mut input = serde_json::json!({
        "currency": currency,
        "effectiveDate": effective_date,
        "currencyPerUsd": currency_per_usd,
    });
    if let Some(value) = note {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            if trimmed.chars().count() > 500 {
                return Err(ServiceError::Invalid(
                    "Enter a note of at most 500 characters.".into(),
                ));
            }
            input["note"] = Value::String(trimmed.to_owned());
        }
    }
    let body = serde_json::json!({
        "expectedVersion": 0,
        "contextKey": context_key,
        "input": input,
    })
    .to_string();
    Ok((
        body,
        currency.to_owned(),
        effective_date.to_owned(),
        currency_per_usd.to_owned(),
    ))
}

fn prereq_keys_ok(data: &Value, required: &[&str], optional: &[&str]) -> bool {
    let Some(object) = data.as_object() else {
        return false;
    };
    required.iter().all(|key| object.contains_key(*key))
        && object
            .keys()
            .all(|key| required.contains(&key.as_str()) || optional.contains(&key.as_str()))
}

fn prereq_chart_receipt(
    data: &Value,
    company: Option<&str>,
) -> Result<PrereqChartReceipt, ServiceError> {
    let err = prereq_receipt_err;
    if !prereq_keys_ok(
        data,
        &["id", "name", "baseCurrency", "accountingBasis", "companyId", "version"],
        &[],
    ) {
        return Err(err());
    }
    let text = |key: &str| -> Result<String, ServiceError> {
        req_text(data, key).filter(|v| !v.is_empty()).ok_or_else(err)
    };
    let id = text("id")?;
    let company_id = text("companyId")?;
    if !id.starts_with("chart-") || req_int(data, "version") != Some(1) {
        return Err(err());
    }
    if company.is_some_and(|known| known != company_id) {
        return Err(err());
    }
    Ok(PrereqChartReceipt {
        id,
        name: text("name")?,
        base_currency: text("baseCurrency")?,
        accounting_basis: text("accountingBasis")?,
        company_id,
        version: 1,
    })
}

fn prereq_account_receipt(
    data: &Value,
    company: Option<&str>,
) -> Result<PrereqAccountReceipt, ServiceError> {
    let err = prereq_receipt_err;
    if !prereq_keys_ok(
        data,
        &[
            "id", "chartId", "code", "name", "category", "currency", "isControl", "controlKind",
            "companyId", "version",
        ],
        &["parentId"],
    ) {
        return Err(err());
    }
    let text = |key: &str| -> Result<String, ServiceError> {
        req_text(data, key).filter(|v| !v.is_empty()).ok_or_else(err)
    };
    let id = text("id")?;
    let company_id = text("companyId")?;
    let parent_id = match data.get("parentId") {
        None => None,
        Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        _ => return Err(err()),
    };
    let is_control = data
        .get("isControl")
        .and_then(Value::as_bool)
        .ok_or_else(err)?;
    if !id.starts_with("acct-") || req_int(data, "version") != Some(1) {
        return Err(err());
    }
    if company.is_some_and(|known| known != company_id) {
        return Err(err());
    }
    Ok(PrereqAccountReceipt {
        id,
        chart_id: text("chartId")?,
        code: text("code")?,
        name: text("name")?,
        category: text("category")?,
        parent_id,
        currency: text("currency")?,
        is_control,
        control_kind: text("controlKind")?,
        company_id,
        version: 1,
    })
}

fn prereq_period_receipt(
    data: &Value,
    company: Option<&str>,
) -> Result<PrereqPeriodReceipt, ServiceError> {
    let err = prereq_receipt_err;
    if !prereq_keys_ok(
        data,
        &["id", "name", "startDate", "endDate", "state", "companyId", "version"],
        &[],
    ) {
        return Err(err());
    }
    let text = |key: &str| -> Result<String, ServiceError> {
        req_text(data, key).filter(|v| !v.is_empty()).ok_or_else(err)
    };
    let id = text("id")?;
    let company_id = text("companyId")?;
    if !id.starts_with("period-")
        || text("state")? != "open"
        || req_int(data, "version") != Some(0)
    {
        return Err(err());
    }
    if company.is_some_and(|known| known != company_id) {
        return Err(err());
    }
    Ok(PrereqPeriodReceipt {
        id,
        name: text("name")?,
        start_date: text("startDate")?,
        end_date: text("endDate")?,
        state: "open".to_owned(),
        company_id,
        version: 0,
    })
}

fn prereq_rate_receipt(data: &Value) -> Result<PrereqRateReceipt, ServiceError> {
    let err = prereq_receipt_err;
    if !prereq_keys_ok(
        data,
        &["id", "currency", "effectiveDate", "currencyPerUsd", "confirmedAt"],
        &[],
    ) {
        return Err(err());
    }
    let text = |key: &str| -> Result<String, ServiceError> {
        req_text(data, key).filter(|v| !v.is_empty()).ok_or_else(err)
    };
    let id = text("id")?;
    let confirmed_at = req_int(data, "confirmedAt").filter(|v| *v >= 0).ok_or_else(err)?;
    if !id.starts_with("fx-") {
        return Err(err());
    }
    Ok(PrereqRateReceipt {
        id,
        currency: text("currency")?,
        effective_date: text("effectiveDate")?,
        currency_per_usd: text("currencyPerUsd")?,
        confirmed_at,
    })
}

fn parts_prerequisites_of(
    data: &Value,
    company: Option<&str>,
) -> Result<PartsPrerequisites, ServiceError> {
    let err = || ServiceError::Unavailable("malformed parts prerequisites".into());
    let text = |row: &Value, key: &str| -> Result<String, ServiceError> {
        req_text(row, key).filter(|v| !v.is_empty()).ok_or_else(err)
    };
    let flag = |key: &str| -> Result<bool, ServiceError> {
        data.get(key).and_then(Value::as_bool).ok_or_else(err)
    };
    let company_id = text(data, "companyId")?;
    if company.is_some_and(|known| known != company_id) {
        return Err(err());
    }
    let available = flag("available")?;
    let can_create_chart = flag("canCreateChart")?;
    let can_create_account = flag("canCreateAccount")?;
    let can_create_period = flag("canCreatePeriod")?;
    let can_confirm_rate = flag("canConfirmRate")?;
    let configured = match data.get("configured") {
        Some(Value::Null) => None,
        Some(Value::Bool(value)) => Some(*value),
        _ => return Err(err()),
    };
    let context_key = match data.get("contextKey") {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Null) => None,
        _ => return Err(err()),
    };
    let unavailable_reason = match data.get("unavailableReason") {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Null) => None,
        _ => return Err(err()),
    };
    if !matches!(
        unavailable_reason.as_deref(),
        None | Some("authority-required" | "purchase-required" | "history-requires-review")
    ) {
        return Err(err());
    }
    let context_real = context_key.as_deref().is_some_and(|value| {
        value.len() == 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    });
    let mut charts = Vec::new();
    for row in data
        .get("charts")
        .and_then(Value::as_array)
        .ok_or_else(err)?
    {
        charts.push(PartsChart {
            id: text(row, "id")?,
            name: text(row, "name")?,
            base_currency: text(row, "baseCurrency")?,
        });
    }
    let mut accounts = Vec::new();
    for row in data
        .get("accounts")
        .and_then(Value::as_array)
        .ok_or_else(err)?
    {
        accounts.push(PartsAccount {
            id: text(row, "id")?,
            chart_id: text(row, "chartId")?,
            code: text(row, "code")?,
            name: text(row, "name")?,
            category: text(row, "category")?,
            currency: text(row, "currency")?,
            control_kind: text(row, "controlKind")?,
        });
    }
    let mut periods = Vec::new();
    for row in data
        .get("periods")
        .and_then(Value::as_array)
        .ok_or_else(err)?
    {
        periods.push(PrereqPeriod {
            id: text(row, "id")?,
            name: text(row, "name")?,
            start_date: text(row, "startDate")?,
            end_date: text(row, "endDate")?,
            state: text(row, "state")?,
            version: req_int(row, "version").filter(|v| *v >= 0).ok_or_else(err)?,
        });
    }
    let mut rates = Vec::new();
    for row in data.get("rates").and_then(Value::as_array).ok_or_else(err)? {
        rates.push(PrereqRate {
            id: text(row, "id")?,
            currency: text(row, "currency")?,
            effective_date: text(row, "effectiveDate")?,
            currency_per_usd: text(row, "currencyPerUsd")?,
            confirmed_at: req_int(row, "confirmedAt")
                .filter(|v| *v >= 0)
                .ok_or_else(err)?,
        });
    }
    let shaped = if !available {
        configured.is_none()
            && context_key.is_none()
            && !can_create_chart
            && !can_create_account
            && !can_create_period
            && !can_confirm_rate
            && charts.is_empty()
            && accounts.is_empty()
            && periods.is_empty()
            && rates.is_empty()
    } else {
        configured.is_some() && context_real
    };
    if !shaped {
        return Err(err());
    }
    Ok(PartsPrerequisites {
        company_id,
        available,
        configured,
        context_key,
        can_create_chart,
        can_create_account,
        can_create_period,
        can_confirm_rate,
        charts,
        accounts,
        periods,
        rates,
        unavailable_reason,
    })
}

pub(crate) fn count_date_ok(value: &str) -> bool {
    let b = value.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    if !b
        .iter()
        .enumerate()
        .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    {
        return false;
    }
    let Ok(year) = value[..4].parse::<u32>() else {
        return false;
    };
    let Ok(month) = value[5..7].parse::<u32>() else {
        return false;
    };
    let Ok(day) = value[8..].parse::<u32>() else {
        return false;
    };
    let max = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => return false,
    };
    day > 0 && day <= max
}

pub(crate) fn count_decimal_ok(value: &str, scale: usize) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 16 {
        return false;
    }
    let mut parts = trimmed.split('.');
    let whole = parts.next().unwrap_or_default();
    let frac = parts.next();
    if parts.next().is_some()
        || whole.is_empty()
        || whole.len() > 12
        || !whole.bytes().all(|c| c.is_ascii_digit())
    {
        return false;
    }
    match frac {
        None => true,
        Some(frac) => {
            !frac.is_empty()
                && frac.len() <= scale
                && frac.bytes().all(|c| c.is_ascii_digit())
        }
    }
}

fn count_receipt_err() -> ServiceError {
    ServiceError::Unavailable(
        "Saved, but the initial count receipt could not be verified. Refresh the count."
            .into(),
    )
}

fn count_text(value: &str, lo: usize, hi: usize, message: &str) -> Result<String, ServiceError> {
    let trimmed = value.trim();
    if (lo..=hi).contains(&trimmed.chars().count()) {
        Ok(trimmed.to_owned())
    } else {
        Err(ServiceError::Invalid(message.to_owned()))
    }
}

fn count_decimal(value: &str, scale: usize, message: &str) -> Result<String, ServiceError> {
    let trimmed = value.trim();
    if count_decimal_ok(trimmed, scale) {
        Ok(trimmed.to_owned())
    } else {
        Err(ServiceError::Invalid(message.to_owned()))
    }
}

fn initial_count_allocation_rows(
    allocations: &[InitialCountAllocation],
) -> Result<Vec<Value>, ServiceError> {
    if allocations.len() > 500 {
        return Err(ServiceError::Invalid("Too many counted lots.".into()));
    }
    let mut encoded: Vec<Value> = Vec::new();
    for allocation in allocations {
        if allocation.lot_id.is_some() {
            return Err(ServiceError::Invalid(
                "Choose a current lot or serial from this warehouse.".into(),
            ));
        }
        let quantity = count_decimal(
            &allocation.counted_quantity,
            3,
            "Enter the actual counted quantity for every lot.",
        )?;
        let mut row = serde_json::json!({"countedQuantity": quantity});
        if let Some(value) = &allocation.lot_code {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                if trimmed.chars().count() > 100 {
                    return Err(ServiceError::Invalid(
                        "Lot code must be at most 100 characters.".into(),
                    ));
                }
                row["lotCode"] = Value::String(trimmed.to_owned());
            }
        }
        if let Some(value) = &allocation.serial_number {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                if trimmed.chars().count() > 160 {
                    return Err(ServiceError::Invalid(
                        "Serial number must be at most 160 characters.".into(),
                    ));
                }
                row["serialNumber"] = Value::String(trimmed.to_owned());
            }
        }
        for (field, value) in [
            ("manufacturedDate", &allocation.manufactured_date),
            ("expiryDate", &allocation.expiry_date),
        ] {
            if let Some(value) = value.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
                if !count_date_ok(value) {
                    return Err(ServiceError::Invalid(format!(
                        "Enter a valid {field}."
                    )));
                }
                row[field] = Value::String(value.to_owned());
            }
        }
        if let Some(value) = &allocation.unit_cost {
            row["unitCost"] = Value::String(count_decimal(
                value,
                2,
                "Enter the verified unit cost for every lot.",
            )?);
        }
        encoded.push(row);
    }
    Ok(encoded)
}

#[allow(clippy::too_many_arguments)]
fn initial_count_create_body(
    expected_version: i64,
    context_key: &str,
    warehouse_id: &str,
    product_id: &str,
    count_date: &str,
    reason: &str,
    counted_quantity: &str,
    unit_cost: Option<&str>,
    allocations: &[InitialCountAllocation],
) -> Result<(String, String, String, String, String), ServiceError> {
    if expected_version != 0 {
        return Err(ServiceError::Invalid(
            "Refresh the initial count sources before continuing.".into(),
        ));
    }
    let context_key = parts_context_key(context_key)?;
    let warehouse_id = count_text(warehouse_id, 1, 400, "Choose an actual warehouse.")?;
    let product_id = count_text(product_id, 1, 400, "Choose an actual stock item.")?;
    let count_date = count_date.trim();
    if !count_date_ok(count_date) {
        return Err(ServiceError::Invalid("Choose a valid count date.".into()));
    }
    let reason = count_text(
        reason,
        5,
        2000,
        "Enter count evidence and a reason of 5 to 2000 characters.",
    )?;
    let counted_quantity = count_decimal(
        counted_quantity,
        3,
        "Enter the actual counted quantity.",
    )?;
    let unit_cost = match unit_cost {
        Some(value) => Some(count_decimal(
            value,
            2,
            "Enter the verified unit cost.",
        )?),
        None => None,
    };
    let encoded = initial_count_allocation_rows(allocations)?;
    let mut line = serde_json::json!({
        "productId": product_id,
        "countedQuantity": counted_quantity,
        "allocations": encoded,
    });
    if let Some(cost) = &unit_cost {
        line["unitCost"] = Value::String(cost.clone());
    }
    let body = serde_json::json!({
        "expectedVersion": 0,
        "contextKey": context_key,
        "input": {
            "warehouseId": warehouse_id,
            "countDate": count_date,
            "reason": reason,
            "lines": [line],
        },
    })
    .to_string();
    Ok((
        body,
        warehouse_id,
        product_id,
        count_date.to_owned(),
        reason,
    ))
}

fn initial_count_action_body(
    action: InitialCountAction,
    expected_version: i64,
    reason: Option<&str>,
    attachment_set_ids: &[String],
) -> Result<String, ServiceError> {
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the initial count before continuing.".into(),
        ));
    }
    if attachment_set_ids.len() > 10
        || attachment_set_ids
            .iter()
            .any(|id| id.trim().is_empty() || id.trim().chars().count() > 400)
    {
        return Err(ServiceError::Invalid(
            "Attach at most 10 evidence sets to this count.".into(),
        ));
    }
    if attachment_set_ids.iter().enumerate().any(|(index, id)| {
        attachment_set_ids[..index]
            .iter()
            .any(|seen| seen.trim() == id.trim())
    }) {
        return Err(ServiceError::Invalid(
            "Attach each evidence set only once.".into(),
        ));
    }
    let mut body = serde_json::json!({
        "expectedVersion": expected_version,
        "attachmentSetIds": attachment_set_ids
            .iter()
            .map(|id| id.trim().to_owned())
            .collect::<Vec<String>>(),
    });
    if action == InitialCountAction::Submit {
        if reason.is_some_and(|value| !value.trim().is_empty()) {
            return Err(ServiceError::Invalid(
                "Submit this count with its attached evidence instead of a reason.".into(),
            ));
        }
    } else {
        if !attachment_set_ids.is_empty() {
            return Err(ServiceError::Invalid(
                "This step takes a reviewed reason instead of attachments.".into(),
            ));
        }
        let Some(reason) = reason else {
            return Err(ServiceError::Invalid(
                "Enter a reviewed reason of 3 to 2000 characters.".into(),
            ));
        };
        body["reason"] = Value::String(count_text(
            reason,
            3,
            2000,
            "Enter a reviewed reason of 3 to 2000 characters.",
        )?);
    }
    Ok(body.to_string())
}

#[allow(clippy::too_many_arguments)]
fn initial_count_assign_body(
    step_key: &str,
    user_id: &str,
    expected_version: i64,
    record_version: i64,
    reason: &str,
) -> Result<String, ServiceError> {
    if !(0..=9_007_199_254_740_991).contains(&expected_version)
        || !(1..=9_007_199_254_740_991).contains(&record_version)
    {
        return Err(ServiceError::Invalid(
            "Refresh the initial count flow before continuing.".into(),
        ));
    }
    let step_key = count_text(step_key, 1, 100, "Choose a count step.")?;
    let user_id = count_text(user_id, 1, 180, "Choose the responsible person.")?;
    let reason = count_text(
        reason,
        3,
        2000,
        "Enter an assignment reason of 3 to 2000 characters.",
    )?;
    Ok(serde_json::json!({
        "stepKey": step_key,
        "userId": user_id,
        "expectedVersion": expected_version,
        "recordVersion": record_version,
        "reason": reason,
        "saveDefault": false,
    })
    .to_string())
}

fn initial_count_create_receipt(
    data: &Value,
    key: &str,
) -> Result<InitialCountReceipt, ServiceError> {
    let err = count_receipt_err;
    let Some(object) = data.as_object() else {
        return Err(err());
    };
    if object.len() != 3
        || !object.contains_key("id")
        || !object.contains_key("status")
        || !object.contains_key("version")
    {
        return Err(err());
    }
    let want_id = format!("count-{key}");
    if req_text(data, "id").as_deref() != Some(want_id.as_str())
        || req_text(data, "status").as_deref() != Some("draft")
        || req_int(data, "version") != Some(1)
    {
        return Err(err());
    }
    Ok(InitialCountReceipt {
        id: want_id,
        status: "draft".to_owned(),
        version: 1,
        journal_id: None,
    })
}

fn initial_count_action_receipt(
    data: &Value,
    id: &str,
    action: InitialCountAction,
    expected_version: i64,
) -> Result<InitialCountReceipt, ServiceError> {
    let err = count_receipt_err;
    let Some(object) = data.as_object() else {
        return Err(err());
    };
    if object.len() != 4
        || !object.contains_key("id")
        || !object.contains_key("status")
        || !object.contains_key("version")
        || !object.contains_key("journalId")
    {
        return Err(err());
    }
    let journal_id = match data.get("journalId") {
        Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        _ => return Err(err()),
    };
    if req_text(data, "id").as_deref() != Some(id)
        || req_text(data, "status").as_deref() != Some(action.receipt_status())
        || req_int(data, "version") != Some(expected_version + 1)
    {
        return Err(err());
    }
    Ok(InitialCountReceipt {
        id: id.to_owned(),
        status: action.receipt_status().to_owned(),
        version: expected_version + 1,
        journal_id,
    })
}

fn initial_count_assign_receipt(
    data: &Value,
    id: &str,
    expected_version: i64,
    expected_record_version: i64,
) -> Result<InitialCountAssignReceipt, ServiceError> {
    let _ = expected_record_version;
    let err = count_receipt_err;
    let Some(object) = data.as_object() else {
        return Err(err());
    };
    if object.len() != 2 || !object.contains_key("id") || !object.contains_key("version") {
        return Err(err());
    }
    let want_version = if expected_version == 0 {
        2
    } else {
        expected_version + 1
    };
    if req_text(data, "id").as_deref() != Some(id)
        || req_int(data, "version") != Some(want_version)
    {
        return Err(err());
    }
    Ok(InitialCountAssignReceipt {
        id: id.to_owned(),
        version: want_version,
    })
}

#[allow(clippy::too_many_arguments)]
fn initial_count_update_body(
    expected_version: i64,
    warehouse_id: &str,
    product_id: &str,
    count_date: &str,
    reason: &str,
    counted_quantity: &str,
    unit_cost: Option<&str>,
    allocations: &[InitialCountAllocation],
) -> Result<(String, String, String, String, String), ServiceError> {
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the initial count before continuing.".into(),
        ));
    }
    let warehouse_id = count_text(warehouse_id, 1, 400, "Choose an actual warehouse.")?;
    let product_id = count_text(product_id, 1, 400, "Choose an actual stock item.")?;
    let count_date = count_date.trim();
    if !count_date_ok(count_date) {
        return Err(ServiceError::Invalid("Choose a valid count date.".into()));
    }
    let reason = count_text(
        reason,
        5,
        2000,
        "Enter count evidence and a reason of 5 to 2000 characters.",
    )?;
    let counted_quantity = count_decimal(
        counted_quantity,
        3,
        "Enter the actual counted quantity.",
    )?;
    let unit_cost = match unit_cost {
        Some(value) => Some(count_decimal(
            value,
            2,
            "Enter the verified unit cost.",
        )?),
        None => None,
    };
    let encoded = initial_count_allocation_rows(allocations)?;
    let mut line = serde_json::json!({
        "productId": product_id,
        "countedQuantity": counted_quantity,
        "allocations": encoded,
    });
    if let Some(cost) = &unit_cost {
        line["unitCost"] = Value::String(cost.clone());
    }
    let body = serde_json::json!({
        "warehouseId": warehouse_id,
        "countDate": count_date,
        "reason": reason,
        "expectedVersion": expected_version,
        "lines": [line],
    })
    .to_string();
    Ok((body, warehouse_id, product_id, count_date.to_owned(), reason))
}

fn initial_count_update_receipt(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<InitialCountReceipt, ServiceError> {
    let err = count_receipt_err;
    let Some(object) = data.as_object() else {
        return Err(err());
    };
    if object.len() != 3
        || !object.contains_key("id")
        || !object.contains_key("status")
        || !object.contains_key("version")
    {
        return Err(err());
    }
    if req_text(data, "id").as_deref() != Some(id)
        || req_text(data, "status").as_deref() != Some("draft")
        || req_int(data, "version") != Some(expected_version + 1)
    {
        return Err(err());
    }
    Ok(InitialCountReceipt {
        id: id.to_owned(),
        status: "draft".to_owned(),
        version: expected_version + 1,
        journal_id: None,
    })
}

fn stock_text(value: &str, lo: usize, hi: usize, message: &str) -> Result<String, ServiceError> {
    let trimmed = value.trim();
    if (lo..=hi).contains(&trimmed.encode_utf16().count()) {
        Ok(trimmed.to_owned())
    } else {
        Err(ServiceError::Invalid(message.to_owned()))
    }
}

fn stock_receipt_err() -> ServiceError {
    ServiceError::Unavailable(
        "Saved, but the stock master receipt could not be verified. Refresh the count."
            .into(),
    )
}

fn stock_warehouse_body(
    code: &str,
    name: &str,
    branch_id: &str,
) -> Result<(String, String, String, String), ServiceError> {
    let code = stock_text(code, 2, 40, "Enter a warehouse code of 2 to 40 characters.")?;
    let name = stock_text(name, 2, 160, "Enter a warehouse name of 2 to 160 characters.")?;
    let branch_id = stock_text(branch_id, 1, 2 * 1024 * 1024, "Choose a branch for the warehouse.")?;
    let body = serde_json::json!({
        "code": code,
        "name": name,
        "branchId": branch_id,
    })
    .to_string();
    Ok((body, code, name, branch_id))
}

#[allow(clippy::too_many_arguments)]
fn stock_product_body(
    sku: &str,
    name: &str,
    unit: &str,
    tracking_mode: &str,
    price: &str,
    tax_bps: i64,
) -> Result<(String, String, String, String, String), ServiceError> {
    let sku = stock_text(sku, 2, 40, "Enter a stock item code of 2 to 40 characters.")?;
    let name = stock_text(name, 2, 160, "Enter a stock item name of 2 to 160 characters.")?;
    let unit = if unit.trim().is_empty() {
        "each".to_owned()
    } else {
        stock_text(unit, 1, 30, "Enter a unit of 1 to 30 characters.")?
    };
    let tracking_mode = tracking_mode.trim();
    if !matches!(tracking_mode, "none" | "lot" | "serial") {
        return Err(ServiceError::Invalid(
            "Choose how this stock item is tracked.".into(),
        ));
    }
    let price = count_decimal(price, 2, "Enter the verified stock price.")?;
    if !(0..=10_000).contains(&tax_bps) {
        return Err(ServiceError::Invalid(
            "Enter tax of 0 to 10000 basis points.".into(),
        ));
    }
    let body = serde_json::json!({
        "sku": sku,
        "name": name,
        "unit": unit,
        "trackingMode": tracking_mode,
        "price": price,
        "taxBps": tax_bps,
    })
    .to_string();
    Ok((body, sku, name, unit, tracking_mode.to_owned()))
}

fn stock_master_receipt(
    data: &Value,
    kind: &str,
    key: &str,
) -> Result<StockMasterReceipt, ServiceError> {
    let err = stock_receipt_err;
    let Some(object) = data.as_object() else {
        return Err(err());
    };
    if object.len() != 2 || !object.contains_key("id") || !object.contains_key("version") {
        return Err(err());
    }
    let want_id = format!("{kind}-{key}");
    if req_text(data, "id").as_deref() != Some(want_id.as_str())
        || req_int(data, "version") != Some(1)
    {
        return Err(err());
    }
    Ok(StockMasterReceipt {
        id: want_id,
        version: 1,
    })
}

fn count_nullable_text(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(Value::String(value)) if !value.is_empty() => Some(Some(value.clone())),
        _ => None,
    }
}

fn initial_count_record_of(row: &Value) -> Option<InitialCountRecord> {
    if req_text(row, "sourceKind").as_deref()
        != Some("service-initial-physical-stock-count")
    {
        return None;
    }
    let text = |key: &str| -> Option<String> {
        req_text(row, key).filter(|value| !value.is_empty())
    };
    let flag = |key: &str| -> Option<bool> { row.get(key).and_then(Value::as_bool) };
    let version = req_int(row, "version")?;
    if !(1..=9_007_199_254_740_991).contains(&version) {
        return None;
    }
    let lot_rows = row.get("lots")?.as_array()?;
    let mut lots = Vec::new();
    for lot in lot_rows {
        lots.push(InitialCountLot {
            lot_code: count_nullable_text(lot, "lotCode")?,
            serial_number: count_nullable_text(lot, "serialNumber")?,
            manufactured_date: count_nullable_text(lot, "manufacturedDate")?,
            expiry_date: count_nullable_text(lot, "expiryDate")?,
            counted_quantity: req_text(lot, "countedQuantity")
                .filter(|value| !value.is_empty())?,
            unit_cost: count_nullable_text(lot, "unitCost")?,
        });
    }
    let decision_rows = row.get("decisions")?.as_array()?;
    let mut decisions = Vec::new();
    for decision in decision_rows {
        decisions.push(InitialCountDecision {
            action: req_text(decision, "action").filter(|value| !value.is_empty())?,
            reason: count_nullable_text(decision, "reason")?,
            actor_name: req_text(decision, "actorName")
                .filter(|value| !value.is_empty())?,
            created_at: req_int(decision, "createdAt")?,
        });
    }
    Some(InitialCountRecord {
        id: text("id")?,
        number: text("number")?,
        status: text("status")?,
        version,
        count_date: text("countDate")?,
        reason: text("reason")?,
        warehouse_id: text("warehouseId")?,
        warehouse_name: text("warehouseName")?,
        product_id: text("productId")?,
        sku: text("sku")?,
        product_name: text("productName")?,
        unit: text("unit")?,
        tracking_mode: text("trackingMode")?,
        counted_quantity: text("countedQuantity")?,
        counted_value: text("countedValue")?,
        unit_cost: count_nullable_text(row, "unitCost")?,
        lots,
        journal_id: count_nullable_text(row, "journalId")?,
        can_submit: flag("canSubmit")?,
        can_approve: flag("canApprove")?,
        can_post: flag("canPost")?,
        can_reject: flag("canReject")?,
        can_cancel: flag("canCancel")?,
        decisions,
    })
}

fn initial_count_workspace_of(
    data: &Value,
    company: Option<&str>,
) -> Result<InitialCountWorkspace, ServiceError> {
    let err = || ServiceError::Unavailable("malformed initial physical stock count".into());
    let text = |key: &str| -> Result<String, ServiceError> {
        req_text(data, key).filter(|v| !v.is_empty()).ok_or_else(err)
    };
    let flag = |key: &str| -> Result<bool, ServiceError> {
        data.get(key).and_then(Value::as_bool).ok_or_else(err)
    };
    let company_id = text("companyId")?;
    if company.is_some_and(|known| known != company_id) {
        return Err(err());
    }
    let available = flag("available")?;
    let can_prepare = flag("canPrepare")?;
    let can_create_warehouse = flag("canCreateWarehouse")?;
    let can_create_product = flag("canCreateProduct")?;
    let currency = count_nullable_text(data, "currency").ok_or_else(err)?;
    let document_currency = count_nullable_text(data, "documentCurrency").ok_or_else(err)?;
    let context_key = count_nullable_text(data, "contextKey").ok_or_else(err)?;
    if let Some(key) = &context_key {
        if key.len() != 64
            || !key.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(err());
        }
    }
    let unavailable_reason = count_nullable_text(data, "unavailableReason").ok_or_else(err)?;
    if !matches!(
        unavailable_reason.as_deref(),
        None | Some(
            "purchase-required"
                | "stock-authority-required"
                | "service-posting-required"
                | "selection-required"
                | "selection-unavailable"
                | "variance-account-required"
                | "period-required"
                | "prior-stock-history"
                | "schema-required"
        )
    ) {
        return Err(err());
    }
    let selection_row = data.get("selection").filter(|v| v.is_object()).ok_or_else(err)?;
    let selection = InitialCountSelection {
        warehouse_id: count_nullable_text(selection_row, "warehouseId").ok_or_else(err)?,
        product_id: count_nullable_text(selection_row, "productId").ok_or_else(err)?,
        count_date: count_nullable_text(selection_row, "countDate").ok_or_else(err)?,
    };
    let readiness_row = data.get("readiness").filter(|v| v.is_object()).ok_or_else(err)?;
    let readiness_flag = |key: &str| -> Result<bool, ServiceError> {
        readiness_row.get(key).and_then(Value::as_bool).ok_or_else(err)
    };
    let readiness = InitialCountReadiness {
        schema_available: readiness_flag("schemaAvailable")?,
        posting_configured: readiness_flag("postingConfigured")?,
        variance_account_available: readiness_flag("varianceAccountAvailable")?,
        posting_period_available: readiness_flag("postingPeriodAvailable")?,
    };
    let branch_rows = data.get("branches").and_then(Value::as_array).ok_or_else(err)?;
    let mut branches = Vec::new();
    for row in branch_rows {
        branches.push(InitialCountBranch {
            id: req_text(row, "id").filter(|v| !v.is_empty()).ok_or_else(err)?,
            name: req_text(row, "name").filter(|v| !v.is_empty()).ok_or_else(err)?,
        });
    }
    let warehouse_rows = data
        .get("warehouses")
        .and_then(Value::as_array)
        .ok_or_else(err)?;
    let mut warehouses = Vec::new();
    for row in warehouse_rows {
        warehouses.push(InitialCountWarehouse {
            id: req_text(row, "id").filter(|v| !v.is_empty()).ok_or_else(err)?,
            name: req_text(row, "name").filter(|v| !v.is_empty()).ok_or_else(err)?,
            branch_id: req_text(row, "branchId").filter(|v| !v.is_empty()).ok_or_else(err)?,
        });
    }
    let product_rows = data.get("products").and_then(Value::as_array).ok_or_else(err)?;
    let mut products = Vec::new();
    for row in product_rows {
        products.push(InitialCountProduct {
            id: req_text(row, "id").filter(|v| !v.is_empty()).ok_or_else(err)?,
            sku: req_text(row, "sku").filter(|v| !v.is_empty()).ok_or_else(err)?,
            name: req_text(row, "name").filter(|v| !v.is_empty()).ok_or_else(err)?,
            unit: req_text(row, "unit").filter(|v| !v.is_empty()).ok_or_else(err)?,
            tracking_mode: req_text(row, "trackingMode")
                .filter(|v| !v.is_empty())
                .ok_or_else(err)?,
        });
    }
    let record = match data.get("record") {
        Some(Value::Null) => None,
        Some(row @ Value::Object(_)) => Some(initial_count_record_of(row).ok_or_else(err)?),
        _ => return Err(err()),
    };
    let shaped = if !available {
        context_key.is_none()
            && record.is_none()
            && currency.is_none()
            && !can_prepare
            && !can_create_warehouse
            && !can_create_product
            && branches.is_empty()
            && warehouses.is_empty()
            && products.is_empty()
    } else if record.is_none() {
        !can_prepare
            || context_key.is_some()
                && selection.warehouse_id.as_deref().is_some_and(|v| !v.is_empty())
                && selection.product_id.as_deref().is_some_and(|v| !v.is_empty())
                && selection.count_date.as_deref().is_some_and(|v| !v.is_empty())
    } else {
        true
    };
    if !shaped {
        return Err(err());
    }
    Ok(InitialCountWorkspace {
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
        branches,
        warehouses,
        products,
        record,
    })
}

fn count_flow_person_of(row: &Value) -> Option<InitialCountFlowPerson> {
    Some(InitialCountFlowPerson {
        user_id: req_text(row, "userId").filter(|v| !v.is_empty())?,
        name: req_text(row, "name").filter(|v| !v.is_empty())?,
        team_id: count_nullable_text(row, "teamId")?,
        team_name: req_text(row, "teamName")?,
    })
}

fn count_flow_step_of(row: &Value) -> Option<InitialCountFlowStep> {
    let roles = row.get("allowedRoles")?.as_array()?;
    let mut allowed_roles = Vec::new();
    for role in roles {
        allowed_roles.push(role.as_str().filter(|v| !v.is_empty())?.to_owned());
    }
    let candidate_rows = row.get("candidates")?.as_array()?;
    let mut candidates = Vec::new();
    for person in candidate_rows {
        candidates.push(count_flow_person_of(person)?);
    }
    let primary = match row.get("primary") {
        Some(Value::Null) => None,
        Some(person @ Value::Object(_)) => Some(count_flow_person_of(person)?),
        _ => return None,
    };
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "current" | "upcoming" | "recorded") {
        return None;
    }
    Some(InitialCountFlowStep {
        key: req_text(row, "key").filter(|v| !v.is_empty())?,
        action: req_text(row, "action").filter(|v| !v.is_empty())?,
        role: req_text(row, "role").filter(|v| !v.is_empty())?,
        allowed_roles,
        team_name: req_text(row, "teamName")?,
        primary,
        candidates,
        status,
        blocker: count_nullable_text(row, "blocker")?,
    })
}

fn initial_count_flow_of(data: &Value, id: &str) -> Result<InitialCountFlow, ServiceError> {
    let err = || ServiceError::Unavailable("malformed initial count flow".into());
    let int = |key: &str| -> Result<i64, ServiceError> { req_int(data, key).ok_or_else(err) };
    if req_text(data, "kind").as_deref() != Some("stock_count")
        || req_text(data, "recordId").as_deref() != Some(id)
        || req_text(data, "state").filter(|v| v.is_empty()).is_some()
    {
        return Err(err());
    }
    let record_version = int("recordVersion")?;
    let version = int("version")?;
    let defaults_revision = int("defaultsRevision")?;
    if record_version < 1 || version < 0 || defaults_revision < 0 {
        return Err(err());
    }
    let step_rows = data.get("steps").and_then(Value::as_array).ok_or_else(err)?;
    let mut steps = Vec::new();
    for row in step_rows {
        steps.push(count_flow_step_of(row).ok_or_else(err)?);
    }
    let step_or_none = |key: &str| -> Result<Option<InitialCountFlowStep>, ServiceError> {
        match data.get(key) {
            Some(Value::Null) => Ok(None),
            Some(row @ Value::Object(_)) => Ok(Some(count_flow_step_of(row).ok_or_else(err)?)),
            _ => Err(err()),
        }
    };
    let history_rows = data.get("history").and_then(Value::as_array).ok_or_else(err)?;
    let mut history = Vec::new();
    for row in history_rows {
        history.push(InitialCountFlowHistory {
            action: req_text(row, "action").filter(|v| !v.is_empty()).ok_or_else(err)?,
            actor_name: req_text(row, "actorName")
                .filter(|v| !v.is_empty())
                .ok_or_else(err)?,
            at: req_int(row, "at").ok_or_else(err)?,
            reason: req_text(row, "reason").ok_or_else(err)?,
            step: req_text(row, "step").ok_or_else(err)?,
        });
    }
    Ok(InitialCountFlow {
        record_id: id.to_owned(),
        record_version,
        version,
        defaults_revision,
        state: req_text(data, "state").ok_or_else(err)?,
        steps,
        current: step_or_none("current")?,
        next: step_or_none("next")?,
        can_act: data.get("canAct").and_then(Value::as_bool).ok_or_else(err)?,
        can_manage: data.get("canManage").and_then(Value::as_bool).ok_or_else(err)?,
        blocker: count_nullable_text(data, "blocker").ok_or_else(err)?,
        history,
    })
}

fn customer_preparation_of(
    data: &Value,
    company: Option<&str>,
) -> Result<CustomerPreparation, ServiceError> {
    let err = || ServiceError::Unavailable("malformed customer preparation".into());
    let company_id = req_text(data, "companyId")
        .filter(|value| !value.is_empty())
        .ok_or_else(err)?;
    if company.is_some_and(|known| known != company_id) {
        return Err(err());
    }
    let available = data
        .get("available")
        .and_then(Value::as_bool)
        .ok_or_else(err)?;
    let can_create = data
        .get("canCreate")
        .and_then(Value::as_bool)
        .ok_or_else(err)?;
    let currency_rows = data
        .get("currencies")
        .and_then(Value::as_array)
        .ok_or_else(err)?;
    let customer_rows = data
        .get("customers")
        .and_then(Value::as_array)
        .ok_or_else(err)?;
    let mut currencies = Vec::new();
    for row in currency_rows {
        let code = req_text(row, "code").ok_or_else(err)?;
        let name = req_text(row, "name").ok_or_else(err)?;
        if code.len() != 3
            || !code.bytes().all(|byte| byte.is_ascii_uppercase())
            || name.is_empty()
        {
            return Err(err());
        }
        currencies.push(CustomerCurrency { code, name });
    }
    let mut customers = Vec::new();
    for row in customer_rows {
        let id = req_text(row, "id").filter(|value| !value.is_empty()).ok_or_else(err)?;
        let code = req_text(row, "code")
            .filter(|value| !value.is_empty())
            .ok_or_else(err)?;
        let name = req_text(row, "name")
            .filter(|value| !value.is_empty())
            .ok_or_else(err)?;
        let currency = req_text(row, "currency")
            .filter(|value| !value.is_empty())
            .ok_or_else(err)?;
        customers.push(CustomerReference {
            id,
            code,
            name,
            currency,
        });
    }
    let context_key = match data.get("contextKey") {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Null) => None,
        _ => return Err(err()),
    };
    let unavailable_reason = match data.get("unavailableReason") {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Null) => None,
        _ => return Err(err()),
    };
    let shaped = if available {
        unavailable_reason.is_none()
            && context_key.as_deref().is_some_and(|value| {
                value.len() == 64
                    && value
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            })
    } else {
        context_key.is_none()
            && !can_create
            && currencies.is_empty()
            && customers.is_empty()
            && matches!(
                unavailable_reason.as_deref(),
                Some("authority-required" | "purchase-required")
            )
    };
    if !shaped {
        return Err(err());
    }
    Ok(CustomerPreparation {
        company_id,
        available,
        context_key,
        can_create,
        currencies,
        customers,
        unavailable_reason,
    })
}

fn parts_setup_of(data: &Value, company: Option<&str>) -> Result<PartsSetup, ServiceError> {
    let err = || ServiceError::Unavailable("malformed parts setup".into());
    let text = |row: &Value, key: &str| -> Result<String, ServiceError> {
        req_text(row, key).filter(|v| !v.is_empty()).ok_or_else(err)
    };
    let flag = |key: &str| -> Result<bool, ServiceError> {
        data.get(key).and_then(Value::as_bool).ok_or_else(err)
    };
    let company_id = text(data, "companyId")?;
    if company.is_some_and(|known| known != company_id) {
        return Err(err());
    }
    let available = flag("available")?;
    let schema_available = flag("schemaAvailable")?;
    let source_ready = flag("sourceReady")?;
    let can_configure = flag("canConfigure")?;
    let can_confirm_existing = flag("canConfirmExisting")?;
    let configured = match data.get("configured") {
        Some(Value::Null) => None,
        Some(Value::Bool(value)) => Some(*value),
        _ => return Err(err()),
    };
    let version = match data.get("version") {
        Some(Value::Null) => None,
        Some(Value::Number(number)) => Some(number.as_i64().ok_or_else(err)?),
        _ => return Err(err()),
    };
    let context_key = match data.get("contextKey") {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Null) => None,
        _ => return Err(err()),
    };
    let unavailable_reason = match data.get("unavailableReason") {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Null) => None,
        _ => return Err(err()),
    };
    if !matches!(
        unavailable_reason.as_deref(),
        None | Some(
            "authority-required"
                | "purchase-required"
                | "schema-required"
                | "history-requires-review"
                | "invalid-existing-mapping"
                | "sales-defaults-required"
        )
    ) {
        return Err(err());
    }
    let context_ok = context_key.as_deref().is_none_or(|value| {
        value.len() == 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    });
    let context_real = context_key.as_deref().is_some_and(|value| {
        value.len() == 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    });
    if !context_ok {
        return Err(err());
    }
    let chart_rows = data.get("charts").and_then(Value::as_array).ok_or_else(err)?;
    let mut charts = Vec::new();
    for row in chart_rows {
        charts.push(PartsChart {
            id: text(row, "id")?,
            name: text(row, "name")?,
            base_currency: text(row, "baseCurrency")?,
        });
    }
    let account_rows = data
        .get("accounts")
        .and_then(Value::as_array)
        .ok_or_else(err)?;
    let mut accounts = Vec::new();
    for row in account_rows {
        accounts.push(PartsAccount {
            id: text(row, "id")?,
            chart_id: text(row, "chartId")?,
            code: text(row, "code")?,
            name: text(row, "name")?,
            category: text(row, "category")?,
            currency: text(row, "currency")?,
            control_kind: text(row, "controlKind")?,
        });
    }
    let configuration = match data.get("configuration") {
        Some(Value::Null) => None,
        Some(row @ Value::Object(_)) => Some(PartsMapping {
            chart_id: text(row, "chartId")?,
            currency: text(row, "currency")?,
            receivable_account_id: text(row, "receivableAccountId")?,
            payable_account_id: text(row, "payableAccountId")?,
            revenue_account_id: text(row, "revenueAccountId")?,
            inventory_account_id: text(row, "inventoryAccountId")?,
            clearing_account_id: text(row, "clearingAccountId")?,
            cogs_account_id: text(row, "cogsAccountId")?,
            input_tax_account_id: text(row, "inputTaxAccountId")?,
            output_tax_account_id: text(row, "outputTaxAccountId")?,
            cash_account_id: text(row, "cashAccountId")?,
        }),
        _ => return Err(err()),
    };
    let sales_row = |key: &str| -> Result<Option<Value>, ServiceError> {
        match data.get(key) {
            Some(Value::Null) => Ok(None),
            Some(value @ Value::Object(_)) => Ok(Some(value.clone())),
            _ => Err(err()),
        }
    };
    let expected_row = sales_row("expectedSalesDefaults")?;
    let approved_row = sales_row("approvedSalesDefaults")?;
    let (expected_sales_defaults, approved_sales_defaults) = match (&expected_row, &approved_row) {
        (None, None) => (None, None),
        (Some(expected), Some(approved)) => {
            let identity = SalesIdentity {
                id: text(expected, "id")?,
                version: req_int(expected, "version").filter(|v| *v >= 1).ok_or_else(err)?,
            };
            let tax_account_id = match approved.get("taxAccountId") {
                Some(Value::Null) => None,
                Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
                _ => return Err(err()),
            };
            let approved = ApprovedDefaults {
                id: text(approved, "id")?,
                version: req_int(approved, "version").filter(|v| *v >= 1).ok_or_else(err)?,
                chart_id: text(approved, "chartId")?,
                currency: text(approved, "currency")?,
                receivable_account_id: text(approved, "receivableAccountId")?,
                revenue_account_id: text(approved, "revenueAccountId")?,
                tax_account_id,
            };
            if approved.id != identity.id || approved.version != identity.version {
                return Err(err());
            }
            (Some(identity), Some(approved))
        }
        _ => return Err(err()),
    };
    let shaped = if !available {
        configured.is_none()
            && version.is_none()
            && context_key.is_none()
            && configuration.is_none()
            && !can_configure
            && !can_confirm_existing
            && !source_ready
            && charts.is_empty()
            && accounts.is_empty()
            && expected_sales_defaults.is_none()
    } else {
        (configured == Some(false) && version == Some(0) && configuration.is_none()
            || configured == Some(true)
                && matches!(version, Some(0) | Some(1))
                && configuration.is_some())
            && (!source_ready
                || schema_available && configured == Some(true) && version == Some(1))
            && (!can_configure
                || schema_available && configured == Some(false) && context_real)
            && (!can_confirm_existing
                || schema_available
                    && configured == Some(true)
                    && !source_ready
                    && context_real)
    };
    if !shaped {
        return Err(err());
    }
    Ok(PartsSetup {
        company_id,
        available,
        schema_available,
        configured,
        source_ready,
        version,
        can_configure,
        can_confirm_existing,
        context_key,
        configuration,
        charts,
        accounts,
        expected_sales_defaults,
        approved_sales_defaults,
        unavailable_reason,
    })
}

fn policy_of(row: &Value) -> Option<Policy> {
    let id = req_text(row, "id")?;
    let name = req_text(row, "name")?;
    if id.trim().is_empty() || name.trim().is_empty() {
        return None;
    }
    let version = req_int(row, "version")?;
    if !(1..=9_007_199_254_740_991).contains(&version) {
        return None;
    }
    let kinds = match row.get("source_kinds_json") {
        Some(Value::String(text)) => serde_json::from_str::<Vec<String>>(text).ok()?,
        Some(Value::Array(items)) => {
            let mut out = Vec::new();
            for item in items {
                out.push(item.as_str()?.to_owned());
            }
            out
        }
        _ => return None,
    };
    if !kinds.iter().any(|kind| kind == "field_service_order") {
        return None;
    }
    Some(Policy {
        id,
        name,
        area: req_text(row, "area").unwrap_or_default(),
        version,
    })
}

fn reason_ok(reason: &str) -> Option<String> {
    let trimmed = reason.trim();
    if (3..=3000).contains(&trimmed.chars().count()) {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn visit_body(
    id: &str,
    action: DispatchAction,
    expected_version: i64,
    technician_id: Option<&str>,
    scheduled_at: Option<i64>,
    reason: &str,
) -> Result<String, ServiceError> {
    if id.is_empty() {
        return Err(ServiceError::Invalid("job id is required".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the job before continuing.".into(),
        ));
    }
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    let mut body = serde_json::json!({
        "id": id,
        "action": action.wire(),
        "expectedVersion": expected_version,
        "reason": reason,
    });
    if action.needs_schedule() {
        let Some(technician) = technician_id.map(str::trim).filter(|v| !v.is_empty()) else {
            return Err(ServiceError::Invalid("Choose a technician.".into()));
        };
        let Some(at) = scheduled_at.filter(|v| *v >= 1) else {
            return Err(ServiceError::Invalid("Choose a scheduled time.".into()));
        };
        body["technicianId"] = Value::String(technician.to_owned());
        body["scheduledAt"] = Value::from(at);
    }
    Ok(body.to_string())
}

#[allow(clippy::too_many_arguments)]
fn complete_body(
    id: &str,
    expected_version: i64,
    labor_minutes: i64,
    evidence: &str,
    customer_confirmation: &str,
    reason: &str,
) -> Result<String, ServiceError> {
    if id.is_empty() {
        return Err(ServiceError::Invalid("job id is required".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the job before continuing.".into(),
        ));
    }
    if !(0..=9_007_199_254_740_991).contains(&labor_minutes) {
        return Err(ServiceError::Invalid(
            "Enter labor minutes as a whole number of 0 or more.".into(),
        ));
    }
    let Some(evidence) = text4000(evidence) else {
        return Err(ServiceError::Invalid(
            "Describe the evidence captured in at least 3 characters.".into(),
        ));
    };
    let Some(customer_confirmation) = text4000(customer_confirmation) else {
        return Err(ServiceError::Invalid(
            "Record who confirmed the visit in at least 3 characters.".into(),
        ));
    };
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    Ok(serde_json::json!({
        "id": id,
        "action": "complete",
        "expectedVersion": expected_version,
        "laborMinutes": labor_minutes,
        "evidence": evidence,
        "customerConfirmation": customer_confirmation,
        "reason": reason,
    })
    .to_string())
}

fn resume_body(id: &str, expected_version: i64, reason: &str) -> Result<String, ServiceError> {
    if id.is_empty() {
        return Err(ServiceError::Invalid("job id is required".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the job before continuing.".into(),
        ));
    }
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    Ok(serde_json::json!({
        "id": id,
        "action": "resume",
        "expectedVersion": expected_version,
        "reason": reason,
    })
    .to_string())
}

fn billing_release_body(
    id: &str,
    expected_version: i64,
    reason: &str,
) -> Result<String, ServiceError> {
    if id.is_empty() {
        return Err(ServiceError::Invalid("job id is required".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the job before continuing.".into(),
        ));
    }
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    Ok(serde_json::json!({
        "id": id,
        "action": "release-billing",
        "expectedVersion": expected_version,
        "reason": reason,
    })
    .to_string())
}

fn billing_release_detail_ok(
    detail: &JobDetail,
    id: &str,
    version: i64,
    key: &str,
    reason: &str,
    user: Option<&str>,
) -> bool {
    let Some(billing) = detail.billing.as_ref() else {
        return false;
    };
    let release_id = format!("field-billing-{key}");
    let expected_invoice_id = format!("field-invoice-{key}");
    if req_text(billing, "id").as_deref() != Some(release_id.as_str())
        || req_text(billing, "order_id").as_deref() != Some(id)
        || req_text(billing, "status").as_deref() != Some("released")
        || req_int(billing, "source_order_version") != Some(version)
        || req_text(billing, "reason").as_deref() != Some(reason)
        || req_text(billing, "released_by").is_none_or(|value| value.is_empty())
        || user.is_some_and(|expected| {
            req_text(billing, "released_by").as_deref() != Some(expected)
        })
    {
        return false;
    }
    if let Some(invoice_id) = req_text(billing, "invoice_id") {
        if invoice_id != expected_invoice_id {
            return false;
        }
    }
    let mut release_events = 0;
    let mut labor_ok = false;
    for row in &detail.history {
        if req_int(row, "version") == Some(version)
            && req_text(row, "action").as_deref() == Some("release-billing")
        {
            release_events += 1;
            if req_text(row, "status").as_deref() != Some("billed")
                || req_text(row, "reason").as_deref() != Some(reason)
                || req_text(row, "actor_id").is_none_or(|value| value.is_empty())
                || user.is_some_and(|expected| {
                    req_text(row, "actor_id").as_deref() != Some(expected)
                })
                || req_text(row, "technician_id").as_deref()
                    != Some(detail.job.technician.as_str())
                || opt_int(row, "scheduled_at") != Some(detail.job.scheduled_at)
            {
                return false;
            }
        }
        if req_int(row, "version") == Some(version - 1)
            && req_text(row, "action").as_deref() == Some("complete")
        {
            let details = req_text(row, "details_json")
                .and_then(|text| serde_json::from_str::<Value>(&text).ok());
            labor_ok = details
                .as_ref()
                .and_then(|details| req_int(details, "laborMinutes"))
                .is_some_and(|minutes| minutes >= 0)
                && details
                    .as_ref()
                    .and_then(|details| req_text(details, "evidence"))
                    .is_some_and(|value| !value.is_empty())
                && details
                    .as_ref()
                    .and_then(|details| req_text(details, "customerConfirmation"))
                    .is_some_and(|value| !value.is_empty());
        }
    }
    release_events == 1 && labor_ok
}

fn cancel_body(id: &str, expected_version: i64, reason: &str) -> Result<String, ServiceError> {
    if id.is_empty() {
        return Err(ServiceError::Invalid("job id is required".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the job before continuing.".into(),
        ));
    }
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    Ok(serde_json::json!({
        "id": id,
        "action": "cancel",
        "expectedVersion": expected_version,
        "reason": reason,
    })
    .to_string())
}

#[allow(clippy::too_many_arguments)]
fn reserve_body(
    id: &str,
    expected_version: i64,
    warehouse_id: &str,
    product_id: &str,
    quantity_milli: i64,
    expires_at: i64,
    reason: &str,
) -> Result<String, ServiceError> {
    if id.is_empty() {
        return Err(ServiceError::Invalid("job id is required".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the job before continuing.".into(),
        ));
    }
    let warehouse_id = warehouse_id.trim();
    if warehouse_id.is_empty() {
        return Err(ServiceError::Invalid("Choose a spare and warehouse.".into()));
    }
    let product_id = product_id.trim();
    if product_id.is_empty() {
        return Err(ServiceError::Invalid("Choose a spare and warehouse.".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&quantity_milli) {
        return Err(ServiceError::Invalid(
            "Enter a quantity greater than zero.".into(),
        ));
    }
    if expires_at < 1 {
        return Err(ServiceError::Invalid(
            "Choose a reservation expiry in the future.".into(),
        ));
    }
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    Ok(serde_json::json!({
        "id": id,
        "action": "reserve-part",
        "expectedVersion": expected_version,
        "warehouseId": warehouse_id,
        "productId": product_id,
        "quantityMilli": quantity_milli,
        "expiresAt": expires_at,
        "reason": reason,
    })
    .to_string())
}

fn issue_body(
    id: &str,
    expected_version: i64,
    reservation_id: &str,
    quantity_milli: i64,
    entry_date: Option<&str>,
    allocations: &[IssueAllocation],
    reason: &str,
) -> Result<String, ServiceError> {
    if id.is_empty() {
        return Err(ServiceError::Invalid("job id is required".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the job before continuing.".into(),
        ));
    }
    let reservation_id = reservation_id.trim();
    if reservation_id.is_empty() {
        return Err(ServiceError::Invalid("Choose a reserved spare part.".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&quantity_milli) {
        return Err(ServiceError::Invalid(
            "Enter a quantity greater than zero.".into(),
        ));
    }
    let entry_date = match entry_date {
        Some(value) => {
            let value = value.trim();
            if !count_date_ok(value) {
                return Err(ServiceError::Invalid(
                    "Choose the date this spare part was used.".into(),
                ));
            }
            Some(value)
        }
        None => None,
    };
    if allocations.len() > 200 {
        return Err(ServiceError::Invalid(
            "Allocate fewer lots or serials.".into(),
        ));
    }
    let mut lots = Vec::with_capacity(allocations.len());
    for allocation in allocations {
        let lot_id = allocation.lot_id.trim();
        if lot_id.is_empty()
            || !(1..=9_007_199_254_740_991).contains(&allocation.quantity_milli)
            || !(1..=9_007_199_254_740_991).contains(&allocation.balance_version)
            || lots.iter().any(|held: &String| held == lot_id)
        {
            return Err(ServiceError::Invalid(
                "Allocate each lot or serial once with a positive quantity.".into(),
            ));
        }
        lots.push(lot_id.to_owned());
    }
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    let allocations: Vec<Value> = allocations
        .iter()
        .map(|allocation| {
            serde_json::json!({
                "lotId": allocation.lot_id.trim(),
                "quantityMilli": allocation.quantity_milli,
                "balanceVersion": allocation.balance_version,
            })
        })
        .collect();
    let mut body = serde_json::json!({
        "id": id,
        "action": "issue-part",
        "expectedVersion": expected_version,
        "reservationId": reservation_id,
        "quantityMilli": quantity_milli,
        "allocations": allocations,
        "reason": reason,
    });
    if let Some(entry_date) = entry_date {
        body["entryDate"] = Value::String(entry_date.to_owned());
    }
    Ok(body.to_string())
}

fn job_receipt_err() -> ServiceError {
    ServiceError::Unavailable(
        "Saved, but the job receipt could not be verified. Refresh the jobs list.".into(),
    )
}

fn check_job_receipt(
    body: &str,
    id: &str,
    status: &str,
    version: i64,
) -> Result<(), ServiceError> {
    let data = data_of(body)?;
    if data.as_object().map(|object| object.len()) != Some(3)
        || req_text(&data, "id").as_deref() != Some(id)
        || req_text(&data, "status").as_deref() != Some(status)
        || req_int(&data, "version") != Some(version)
    {
        return Err(job_receipt_err());
    }
    Ok(())
}

struct CompleteWant {
    id: String,
    expected_version: i64,
    labor_minutes: i64,
    evidence: String,
    customer_confirmation: String,
    reason: String,
}

fn complete_receipt_err() -> ServiceError {
    ServiceError::Unavailable(
        "Saved, but the visit completion receipt could not be verified. Refresh the job."
            .into(),
    )
}

fn complete_visit_readback_of(
    root: &Value,
    want: &CompleteWant,
    company: Option<&str>,
    user: Option<&str>,
) -> Result<(), ServiceError> {
    let err = complete_receipt_err;
    if !agreement_readback_context_ok(root, company) {
        return Err(err());
    }
    let receipt_row = root
        .get("receipt")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let order_row = root
        .get("order")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let event = root
        .get("event")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let receipt = agreement_receipt_block(receipt_row).ok_or_else(err)?;
    let order = agreement_receipt_block(order_row).ok_or_else(err)?;
    let expected_version = want.expected_version + 1;
    if receipt != (want.id.clone(), "completed".to_owned(), expected_version)
        || order.0 != want.id
        || order.2 < expected_version
        || req_int(event, "version") != Some(expected_version)
        || req_text(event, "action").as_deref() != Some("complete")
        || req_text(event, "status").as_deref() != Some("completed")
        || req_text(event, "reason").as_deref() != Some(want.reason.as_str())
        || req_text(event, "actorId").is_none_or(|value| value.is_empty())
        || user.is_some_and(|expected| req_text(event, "actorId").as_deref() != Some(expected))
        || req_text(event, "technicianId").is_none_or(|value| value.is_empty())
        || !opt_int(event, "scheduledAt").is_some_and(|value| value.is_some_and(|at| at >= 1))
        || req_int(event, "laborMinutes") != Some(want.labor_minutes)
        || req_text(event, "evidence").as_deref() != Some(want.evidence.as_str())
        || req_text(event, "customerConfirmation").as_deref()
            != Some(want.customer_confirmation.as_str())
    {
        return Err(err());
    }
    Ok(())
}

fn visit_recovery_event_ok(
    history: &[Value],
    version: i64,
    action: &str,
    status: &str,
    reason: &str,
    actor: Option<&str>,
    technician_id: &str,
    scheduled_at: Option<i64>,
) -> bool {
    let mut found = 0;
    for row in history {
        if req_text(row, "action").as_deref() != Some(action)
            || req_int(row, "version") != Some(version)
        {
            continue;
        }
        found += 1;
        let stored_actor = req_text(row, "actor_id").filter(|v| !v.is_empty());
        if stored_actor.is_none()
            || actor.is_some_and(|want| stored_actor.as_deref() != Some(want))
            || req_text(row, "status").as_deref() != Some(status)
            || req_text(row, "reason").as_deref() != Some(reason)
            || req_text(row, "technician_id").as_deref() != Some(technician_id)
            || opt_int(row, "scheduled_at") != Some(scheduled_at)
        {
            return false;
        }
    }
    found == 1
}

fn issue_receipt_err() -> ServiceError {
    ServiceError::Unavailable(
        "Saved, but the spare-part issue receipt could not be verified. Refresh the job."
            .into(),
    )
}

struct IssueWant {
    id: String,
    expected_version: i64,
    reservation_id: String,
    quantity_milli: i64,
    reason: String,
}

fn issue_readback_of(
    root: &Value,
    key: &str,
    want: &IssueWant,
    company: Option<&str>,
) -> Result<IssueReceipt, ServiceError> {
    let err = issue_receipt_err;
    if !agreement_readback_context_ok(root, company) {
        return Err(err());
    }
    let receipt_row = root
        .get("receipt")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let order_row = root
        .get("order")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let event = root
        .get("event")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let reservation_row = root
        .get("reservation")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let stock = root
        .get("stock")
        .filter(|value| value.is_object())
        .ok_or_else(err)?;
    let receipt = agreement_receipt_block(receipt_row).ok_or_else(err)?;
    let order = agreement_receipt_block(order_row).ok_or_else(err)?;
    let reservation = reservation_of(reservation_row).ok_or_else(err)?;
    let expected_version = want.expected_version + 1;
    let consumption_id = format!("operational-part-{key}");
    let journal_id = req_text(event, "journalId").filter(|value| !value.is_empty());
    let cost_minor = req_int(event, "costMinor");
    if receipt != (want.id.clone(), "in_visit".to_owned(), expected_version)
        || order.0 != want.id
        || order.2 < expected_version
        || req_int(event, "version") != Some(expected_version)
        || req_text(event, "status").as_deref() != Some("in_visit")
        || req_text(event, "reason").as_deref() != Some(want.reason.as_str())
        || req_text(event, "actorId").is_none_or(|value| value.is_empty())
        || req_text(event, "reservationId").as_deref() != Some(want.reservation_id.as_str())
        || req_text(event, "consumptionId").as_deref() != Some(consumption_id.as_str())
        || journal_id.is_none()
        || req_int(event, "quantityMilli") != Some(want.quantity_milli)
        || !cost_minor.is_some_and(|value| value >= 1)
        || reservation.id != want.reservation_id
        || reservation.order_id != want.id
        || reservation.consumed_milli < want.quantity_milli
        || req_text(stock, "warehouseId").as_deref() != Some(reservation.warehouse_id.as_str())
        || req_text(stock, "productId").as_deref() != Some(reservation.product_id.as_str())
        || !req_int(stock, "quantityMilli").is_some_and(|value| value >= 0)
        || !req_int(stock, "version").is_some_and(|value| value >= 1)
    {
        return Err(err());
    }
    Ok(IssueReceipt {
        id: receipt.0,
        status: receipt.1,
        version: receipt.2,
        reservation_id: reservation.id,
        consumption_id,
        journal_id: journal_id.unwrap_or_default(),
        quantity_milli: want.quantity_milli,
        cost_minor: cost_minor.unwrap_or_default(),
    })
}

fn reservation_of(row: &Value) -> Option<Reservation> {
    let object = row.as_object()?;
    if object.len() != 8 {
        return None;
    }
    for key in [
        "id",
        "orderId",
        "warehouseId",
        "productId",
        "quantityMilli",
        "consumedMilli",
        "releasedMilli",
        "expiresAt",
    ] {
        if !object.contains_key(key) {
            return None;
        }
    }
    let id = req_text(row, "id")?;
    let order_id = req_text(row, "orderId")?;
    let warehouse_id = req_text(row, "warehouseId")?;
    let product_id = req_text(row, "productId")?;
    if id.is_empty() || order_id.is_empty() || warehouse_id.is_empty() || product_id.is_empty() {
        return None;
    }
    let quantity_milli = req_int(row, "quantityMilli")?;
    let consumed_milli = req_int(row, "consumedMilli")?;
    let released_milli = req_int(row, "releasedMilli")?;
    let expires_at = req_int(row, "expiresAt")?;
    if quantity_milli < 1
        || consumed_milli < 0
        || released_milli < 0
        || consumed_milli.checked_add(released_milli)? > quantity_milli
    {
        return None;
    }
    Some(Reservation {
        id,
        order_id,
        warehouse_id,
        product_id,
        quantity_milli,
        consumed_milli,
        released_milli,
        expires_at,
    })
}

#[allow(dead_code)]
struct StockRow {
    warehouse_id: String,
    warehouse_name: String,
    product_id: String,
    sku: String,
    product_name: String,
    unit: String,
    tracking_mode: String,
    available_milli: i64,
}

fn stock_of(row: &Value) -> Option<StockRow> {
    let object = row.as_object()?;
    if object.len() != 8 {
        return None;
    }
    for key in [
        "warehouse_id",
        "warehouse_name",
        "product_id",
        "sku",
        "product_name",
        "unit",
        "tracking_mode",
        "available_milli",
    ] {
        if !object.contains_key(key) {
            return None;
        }
    }
    let warehouse_id = req_text(row, "warehouse_id")?;
    let warehouse_name = req_text(row, "warehouse_name")?;
    let product_id = req_text(row, "product_id")?;
    let sku = req_text(row, "sku")?;
    let product_name = req_text(row, "product_name")?;
    let unit = req_text(row, "unit")?;
    let tracking_mode = req_text(row, "tracking_mode")?;
    if warehouse_id.is_empty() || product_id.is_empty() || tracking_mode.is_empty() {
        return None;
    }
    let available_milli = req_int(row, "available_milli")?;
    if available_milli < 0 {
        return None;
    }
    Some(StockRow {
        warehouse_id,
        warehouse_name,
        product_id,
        sku,
        product_name,
        unit,
        tracking_mode,
        available_milli,
    })
}

fn visit_exception_body(
    id: &str,
    expected_version: i64,
    reason: &str,
) -> Result<String, ServiceError> {
    if id.is_empty() {
        return Err(ServiceError::Invalid("job id is required".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the job before continuing.".into(),
        ));
    }
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    Ok(serde_json::json!({
        "id": id,
        "action": "exception",
        "expectedVersion": expected_version,
        "reason": reason,
    })
    .to_string())
}

fn rows_of(parent: &Value, key: &str) -> Result<Vec<Value>, ServiceError> {
    parent
        .get(key)
        .and_then(Value::as_array)
        .map(Clone::clone)
        .ok_or_else(|| ServiceError::Unavailable(format!("missing {key}")))
}

fn person_of(row: &Value) -> Option<Person> {
    let id = req_text(row, "id")?;
    let name = req_text(row, "name")?;
    if id.is_empty() {
        return None;
    }
    Some(Person { id, name })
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
    fn into_error(self) -> ServiceError {
        match self {
            FetchError::Transport(message) => ServiceError::Unavailable(message),
            FetchError::Invalid(message) => ServiceError::Invalid(message),
            FetchError::Http {
                status,
                code,
                message,
            } => match status {
                401 => ServiceError::Unauthorized,
                403 if matches!(
                    code.as_deref(),
                    Some("FIELD_SERVICE_CONFIGURATION_SCOPE_CHANGED" | "PACKAGE_REQUIRED")
                ) =>
                {
                    ServiceError::Unavailable(message)
                }
                403 => ServiceError::Forbidden,
                404 => ServiceError::NotFound,
                409 => ServiceError::Conflict(message, code),
                400 | 422 => ServiceError::Invalid(message),
                _ => ServiceError::Unavailable(message),
            },
        }
    }
}

fn req_text(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn req_int(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
}

fn opt_text(row: &Value, key: &str) -> Option<String> {
    match row.get(key) {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Null) => Some(String::new()),
        _ => None,
    }
}

fn opt_int(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(Value::Number(number)) => number.as_i64().map(Some),
        _ => None,
    }
}

fn flag_of(row: &Value, key: &str) -> Option<bool> {
    match row.get(key) {
        Some(Value::Bool(value)) => Some(*value),
        Some(Value::Number(number)) => number.as_i64().and_then(|value| match value {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }),
        Some(Value::Null) | None => Some(false),
        _ => None,
    }
}

fn job_of(row: &Value) -> Option<Job> {
    let id = req_text(row, "id")?;
    let issue = req_text(row, "issue")?;
    if id.is_empty() || issue.is_empty() {
        return None;
    }
    Some(Job {
        id,
        issue,
        site: req_text(row, "site")?,
        status: req_text(row, "status")?,
        technician: req_text(row, "technician_id")?,
        scheduled_at: opt_int(row, "scheduled_at")?,
        version: req_int(row, "version")?,
        exception_reason: opt_text(row, "exception_reason")?,
        can_work: flag_of(row, "can_work")?,
        can_release_billing: flag_of(row, "can_release_billing")?,
    })
}

fn exception_of(row: &Value) -> Option<Exception> {
    let id = req_text(row, "id")?;
    let title = req_text(row, "title")?;
    if id.is_empty() || title.is_empty() {
        return None;
    }
    Some(Exception {
        id,
        title,
        issue: req_text(row, "issue")?,
        status: req_text(row, "status")?,
        priority: req_text(row, "priority")?,
        area: req_text(row, "area")?,
        source_id: req_text(row, "source_id")?,
        version: req_int(row, "version")?,
        resolved_by: match row.get("resolved_by") {
            Some(Value::Null) | None => None,
            Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
            Some(Value::String(_)) => None,
            _ => return None,
        },
    })
}

fn work_item_of(row: &Value) -> Option<WorkItem> {
    let id = req_text(row, "id")?;
    let queue = req_text(row, "queue")?;
    if id.is_empty() || !matches!(queue.as_str(), "todo" | "waiting" | "completed") {
        return None;
    }
    let relationships = row.get("relationships")?.as_array()?;
    let mut rels = Vec::with_capacity(relationships.len());
    for rel in relationships {
        rels.push(rel.as_str()?.to_owned());
    }
    let next_action = match row.get("nextAction") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => return None,
    };
    let blocker = match row.get("blocker") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => return None,
    };
    let due_at = match row.get("dueAt") {
        None => None,
        _ => opt_int(row, "dueAt")?,
    };
    Some(WorkItem {
        id,
        kind: req_text(row, "type")?,
        title: req_text(row, "title")?,
        detail: req_text(row, "detail")?,
        href: req_text(row, "href")?,
        status: req_text(row, "status")?,
        updated_at: req_int(row, "updatedAt")?,
        queue,
        can_act: row.get("canAct").and_then(Value::as_bool)?,
        responsible_queue: req_text(row, "responsibleQueue")?,
        relationships: rels,
        next_action,
        due_at,
        blocker,
    })
}

fn support_detail_of(
    data: &Value,
    id: &str,
    company: Option<&str>,
) -> Result<SupportDetail, ServiceError> {
    let malformed = || ServiceError::Unavailable("malformed support case".into());
    let raw = data
        .get("row")
        .filter(|value| value.is_object())
        .ok_or_else(malformed)?;
    array_of(data, "history")?;
    for key in ["canWork", "canManage", "canReport", "canConfirm"] {
        bool_of(data, key)?;
        if data.get(key).and_then(Value::as_bool) != Some(false) {
            return Err(malformed());
        }
    }
    let managed = data
        .get("managedInFieldService")
        .and_then(Value::as_bool)
        .ok_or_else(malformed)?;
    let row_id = req_text(raw, "id").ok_or_else(malformed)?;
    if row_id != id {
        return Err(ServiceError::Unavailable("support id mismatch".into()));
    }
    let row_company = req_text(raw, "company_id")
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?;
    if company.is_some_and(|expected| expected != row_company) {
        return Err(ServiceError::Unavailable("support company mismatch".into()));
    }
    let source_kind = req_text(raw, "source_kind").ok_or_else(malformed)?;
    if !matches!(
        source_kind.as_str(),
        "field_service" | "sales_order" | "general" | "pos_sale" | "pms_record" | "asset"
    ) {
        return Err(malformed());
    }
    if managed != (source_kind == "field_service") {
        return Err(malformed());
    }
    let version = req_int(raw, "version").ok_or_else(malformed)?;
    if !(1..=9_007_199_254_740_991).contains(&version) {
        return Err(malformed());
    }
    Ok(SupportDetail {
        support: Support {
            id: row_id,
            title: req_text(raw, "title").ok_or_else(malformed)?,
            issue: req_text(raw, "issue").ok_or_else(malformed)?,
            status: req_text(raw, "status").ok_or_else(malformed)?,
            source_kind,
            version,
        },
        managed_in_field_service: managed,
        history: rows_of(data, "history")?,
    })
}

fn work_role_choices_of(
    data: &Value,
    company_id: &str,
    user_id: Option<&str>,
) -> Result<WorkRoleChoices, ServiceError> {
    let malformed = || ServiceError::Unavailable("malformed work role choices".into());
    let company = req_text(data, "companyId")
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?;
    if company != company_id {
        return Err(ServiceError::Unavailable(
            "work role company mismatch".into(),
        ));
    }
    let user = req_text(data, "userId")
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?;
    if user_id.is_some_and(|expected| expected != user) {
        return Err(ServiceError::Unavailable("work role user mismatch".into()));
    }
    let revision = req_int(data, "revision")
        .filter(|value| (0..=9_007_199_254_740_991).contains(value))
        .ok_or_else(malformed)?;
    let valid = data
        .get("valid")
        .and_then(Value::as_bool)
        .ok_or_else(malformed)?;
    let rows = data
        .get("options")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if rows.len() > 1000 {
        return Err(malformed());
    }
    let mut options = Vec::with_capacity(rows.len());
    for row in rows {
        let id = req_text(row, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?;
        let version = req_int(row, "version")
            .filter(|value| (1..=9_007_199_254_740_991).contains(value))
            .ok_or_else(malformed)?;
        let role = req_text(row, "role")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?;
        let label = req_text(row, "label")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?;
        let href = req_text(row, "href")
            .filter(|value| work_role_href_ok(value))
            .ok_or_else(malformed)?;
        if req_text(row, "companyId").as_deref() != Some(company_id)
            || options.iter().any(|option: &WorkRoleOption| option.assignment_id == id)
        {
            return Err(malformed());
        }
        options.push(WorkRoleOption {
            assignment_id: id,
            assignment_version: version,
            role,
            label,
            href,
        });
    }
    let (selected_id, selected_version) = if valid {
        let id = req_text(data, "assignmentId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?;
        let version = req_int(data, "assignmentVersion")
            .filter(|value| (1..=9_007_199_254_740_991).contains(value))
            .ok_or_else(malformed)?;
        if !options.iter().any(|option| {
            option.assignment_id == id && option.assignment_version == version
        }) {
            return Err(ServiceError::Unavailable(
                "work role selection mismatch".into(),
            ));
        }
        (Some(id), Some(version))
    } else {
        if data.get("assignmentId").is_some_and(|value| !value.is_null())
            || data
                .get("assignmentVersion")
                .is_some_and(|value| !value.is_null())
        {
            return Err(malformed());
        }
        (None, None)
    };
    Ok(WorkRoleChoices {
        company_id: company,
        user_id: user,
        revision,
        selected_id,
        selected_version,
        options,
    })
}

fn product_entry_choices_of(
    data: &Value,
    user_id: Option<&str>,
) -> Result<Vec<ProductEntryChoice>, ServiceError> {
    let malformed = || ServiceError::Unavailable("malformed product entry choices".into());
    if user_id.is_some_and(|expected| {
        data.get("user")
            .and_then(|user| user.get("id"))
            .and_then(Value::as_str)
            != Some(expected)
    }) {
        return Err(ServiceError::Unavailable(
            "product entry user mismatch".into(),
        ));
    }
    let rows = data
        .get("workspaces")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if rows.len() > 1000 {
        return Err(malformed());
    }
    let mut choices = Vec::new();
    for row in rows {
        let product_id = req_text(row, "productId").ok_or_else(malformed)?;
        if product_id != "service" {
            continue;
        }
        choices.push(ProductEntryChoice {
            product_id,
            href: req_text(row, "key").ok_or_else(malformed)?,
            holding_slug: row
                .get("scope")
                .and_then(|scope| scope.get("holdingSlug"))
                .and_then(Value::as_str)
                .ok_or_else(malformed)?
                .to_owned(),
        });
    }
    Ok(choices)
}

fn after_write<T>(result: Result<T, ServiceError>, saved: ServiceError) -> Result<T, ServiceError> {
    match result {
        Ok(value) => Ok(value),
        Err(error) => {
            let known = matches!(&error, ServiceError::Unavailable(message) if message.starts_with("Saved,"));
            if matches!(error, ServiceError::Unauthorized) || known {
                Err(error)
            } else {
                Err(saved)
            }
        }
    }
}

fn data_of(body: &str) -> Result<Value, ServiceError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| ServiceError::Unavailable(error.to_string()))?;
    match root.get("data") {
        Some(value) if value.is_object() => Ok(value.clone()),
        Some(_) => Err(ServiceError::Unavailable("data is not an object".into())),
        None => Err(ServiceError::Unavailable("missing data envelope".into())),
    }
}

fn array_of(parent: &Value, key: &str) -> Result<(), ServiceError> {
    match parent.get(key) {
        Some(Value::Array(_)) => Ok(()),
        _ => Err(ServiceError::Unavailable(format!("missing {key}"))),
    }
}

fn bool_of(parent: &Value, key: &str) -> Result<(), ServiceError> {
    match parent.get(key) {
        Some(Value::Bool(_)) => Ok(()),
        _ => Err(ServiceError::Unavailable(format!("missing {key}"))),
    }
}

fn visit_malformed() -> ServiceError {
    ServiceError::Unavailable("malformed visit file response".into())
}

fn visit_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value != "."
        && value != ".."
        && !value.contains('/')
        && !value.contains('\\')
        && !value.chars().any(char::is_control)
}

fn visit_nullable_text(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(Value::String(value)) => Some(Some(value.clone())),
        _ => None,
    }
}

fn visit_link_of(row: &Value) -> Option<VisitLink> {
    const SOURCES: [&str; 7] = [
        "legacy_unscanned",
        "quarantined",
        "scanning",
        "available",
        "scan_error",
        "malware_rejected",
        "destroyed",
    ];
    let id = req_text(row, "id").filter(|value| visit_id_ok(value))?;
    let filename = req_text(row, "filename")?;
    if filename.is_empty() || filename.chars().count() > 255 {
        return None;
    }
    let media_type = req_text(row, "mediaType")?;
    if media_type.is_empty() || media_type.chars().count() > 100 {
        return None;
    }
    let bytes = match row.get("bytes") {
        Some(Value::Null) => None,
        Some(Value::Number(value)) => Some(value.as_i64()?),
        _ => return None,
    };
    if bytes.is_some_and(|value| !(1..=VISIT_UPLOAD_MAX_BYTES).contains(&value)) {
        return None;
    }
    let source_state = visit_nullable_text(row, "sourceState")?;
    if source_state
        .as_deref()
        .is_some_and(|state| !SOURCES.contains(&state))
    {
        return None;
    }
    let link_state = req_text(row, "linkState")?;
    if !["draft", "bound", "withdrawn", "expired"].contains(&link_state.as_str()) {
        return None;
    }
    let caption = visit_nullable_text(row, "caption")?;
    if caption
        .as_deref()
        .is_some_and(|value| value.chars().count() > 1000)
    {
        return None;
    }
    let source_id = visit_nullable_text(row, "sourceId")?;
    if source_id
        .as_ref()
        .is_some_and(|value| !visit_id_ok(value))
    {
        return None;
    }
    let bound_at = match row.get("boundAt") {
        Some(Value::Null) => None,
        Some(Value::Number(value)) => Some(value.as_i64()?),
        _ => return None,
    };
    Some(VisitLink {
        id,
        source_id,
        filename,
        media_type,
        bytes,
        source_state,
        link_state,
        caption,
        preview_available: row.get("previewAvailable")?.as_bool()?,
        created_at: req_int(row, "createdAt").filter(|value| *value >= 0)?,
        expires_at: req_int(row, "expiresAt").filter(|value| *value >= 1)?,
        bound_at,
    })
}

fn visit_set_of(row: &Value, target_id: &str, purpose_wire: &str) -> Option<VisitSet> {
    if req_text(row, "targetType").as_deref() != Some("field_service_visit")
        || req_text(row, "targetId").as_deref() != Some(target_id)
        || req_text(row, "componentKind").as_deref() != Some("record")
        || req_text(row, "purposeKey").as_deref() != Some(purpose_wire)
    {
        return None;
    }
    let state = req_text(row, "state")?;
    if !["draft", "bound", "withdrawn", "expired"].contains(&state.as_str()) {
        return None;
    }
    let required_count = req_int(row, "requiredCount")?;
    let max_files = req_int(row, "maxFiles")?;
    if required_count < 0 || !(1..=100).contains(&max_files) || required_count > max_files {
        return None;
    }
    let rows = row.get("links")?.as_array()?;
    if rows.len() > 100 {
        return None;
    }
    let mut links = Vec::with_capacity(rows.len());
    let mut seen = std::collections::BTreeSet::new();
    for link_row in rows {
        let link = visit_link_of(link_row)?;
        if !seen.insert(link.id.clone()) {
            return None;
        }
        links.push(link);
    }
    Some(VisitSet {
        id: req_text(row, "id").filter(|value| visit_id_ok(value))?,
        target_id: target_id.to_owned(),
        purpose_key: purpose_wire.to_owned(),
        expected_target_version: req_int(row, "expectedTargetVersion")
            .filter(|value| (1..=9_007_199_254_740_991).contains(value))?,
        required_count,
        max_files,
        state,
        links,
    })
}

fn visit_page_of(body: &str, target_id: &str, purpose_wire: &str) -> Result<VisitFilesPage, ServiceError> {
    let root: Value =
        serde_json::from_str(body).map_err(|_| visit_malformed())?;
    let rows = root
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(visit_malformed)?;
    if rows.len() > 100 {
        return Err(visit_malformed());
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let set = visit_set_of(row, target_id, purpose_wire).ok_or_else(visit_malformed)?;
        if !seen.insert(set.id.clone()) {
            return Err(visit_malformed());
        }
        items.push(set);
    }
    Ok(VisitFilesPage {
        available: true,
        items,
    })
}

fn visit_reservation_of(data: &Value) -> Result<VisitReservation, ServiceError> {
    let upload_url = req_text(data, "uploadUrl").ok_or_else(visit_malformed)?;
    if upload_url.is_empty() || upload_url.len() > 2048 {
        return Err(visit_malformed());
    }
    Ok(VisitReservation {
        upload_intent_id: req_text(data, "uploadIntentId")
            .filter(|value| visit_id_ok(value))
            .ok_or_else(visit_malformed)?,
        attachment_link_id: req_text(data, "attachmentLinkId")
            .filter(|value| visit_id_ok(value))
            .ok_or_else(visit_malformed)?,
        upload_url,
        expires_at: req_int(data, "expiresAt")
            .filter(|value| (1..=9_007_199_254_740_991).contains(value))
            .ok_or_else(visit_malformed)?,
    })
}

fn visit_upload_of(data: &Value, reservation: &VisitReservation) -> Result<VisitUpload, ServiceError> {
    const SOURCES: [&str; 7] = [
        "legacy_unscanned",
        "quarantined",
        "scanning",
        "available",
        "scan_error",
        "malware_rejected",
        "destroyed",
    ];
    let state = req_text(data, "state").ok_or_else(visit_malformed)?;
    if !SOURCES.contains(&state.as_str())
        || req_text(data, "status").as_deref() != Some("scan_pending")
    {
        return Err(visit_malformed());
    }
    let upload = VisitUpload {
        upload_intent_id: req_text(data, "uploadIntentId").ok_or_else(visit_malformed)?,
        attachment_link_id: req_text(data, "attachmentLinkId").ok_or_else(visit_malformed)?,
        source_id: req_text(data, "sourceId")
            .filter(|value| visit_id_ok(value))
            .ok_or_else(visit_malformed)?,
        state,
    };
    if upload.upload_intent_id != reservation.upload_intent_id
        || upload.attachment_link_id != reservation.attachment_link_id
    {
        return Err(visit_malformed());
    }
    Ok(upload)
}

fn visit_bind_manifest_ok(
    data: &Value,
    set_id: &str,
    purpose_wire: &str,
    expected_version: i64,
    link_ids: &[String],
) -> Result<(), ServiceError> {
    if req_text(data, "setId").as_deref() != Some(set_id)
        || req_int(data, "version") != Some(expected_version + 1)
    {
        return Err(visit_malformed());
    }
    let rows = data
        .get("manifest")
        .and_then(Value::as_array)
        .ok_or_else(visit_malformed)?;
    if rows.len() != link_ids.len() || rows.is_empty() || rows.len() > 100 {
        return Err(visit_malformed());
    }
    let mut seen = std::collections::BTreeSet::new();
    for row in rows {
        let link_id = req_text(row, "linkId")
            .filter(|value| visit_id_ok(value))
            .ok_or_else(visit_malformed)?;
        if !link_ids.iter().any(|known| known == &link_id) || !seen.insert(link_id) {
            return Err(visit_malformed());
        }
        let checksum = req_text(row, "checksumSha256").ok_or_else(visit_malformed)?;
        if checksum.len() != 64
            || !checksum
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            || req_text(row, "sourceId")
                .filter(|value| visit_id_ok(value))
                .is_none()
            || req_text(row, "purposeKey").as_deref() != Some(purpose_wire)
            || req_text(row, "mediaType")
                .filter(|value| !value.is_empty() && value.chars().count() <= 100)
                .is_none()
            || req_int(row, "bytes")
                .filter(|value| (1..=VISIT_UPLOAD_MAX_BYTES).contains(value))
                .is_none()
        {
            return Err(visit_malformed());
        }
    }
    Ok(())
}

fn amount_ok(value: i64) -> bool {
    (0..=9_007_199_254_740_991).contains(&value)
}

fn link_href(row: &Value, key: &str, prefix: &str) -> Option<Option<String>> {
    match visit_nullable_text(row, key)? {
        None => Some(None),
        Some(id) if visit_id_ok(&id) => Some(Some(format!("{prefix}{}", href_part(&id)))),
        Some(_) => None,
    }
}

pub fn part_row_of(row: &Value) -> Option<PartRow> {
    let sku = req_text(row, "sku")?;
    let quantity_milli = req_int(row, "quantity_milli")?;
    let consumed_milli = req_int(row, "consumed_milli")?;
    let released_milli = req_int(row, "released_milli")?;
    if sku.is_empty()
        || sku.len() > 256
        || quantity_milli < 1
        || !amount_ok(quantity_milli)
        || !amount_ok(consumed_milli)
        || !amount_ok(released_milli)
        || consumed_milli.checked_add(released_milli)? > quantity_milli
    {
        return None;
    }
    Some(PartRow {
        sku,
        quantity_milli,
        consumed_milli,
        released_milli,
    })
}

pub fn consumption_of(row: &Value) -> Option<Consumption> {
    let product_name = req_text(row, "product_name")?;
    let quantity_milli = req_int(row, "quantity_milli")?;
    let currency = req_text(row, "currency")?;
    let value_minor = req_int(row, "value_minor")?;
    let journal_status = req_text(row, "journal_status")?;
    if product_name.is_empty()
        || product_name.len() > 2000
        || quantity_milli < 1
        || !amount_ok(quantity_milli)
        || currency.is_empty()
        || currency.len() > 16
        || !amount_ok(value_minor)
        || journal_status.is_empty()
        || journal_status.len() > 200
    {
        return None;
    }
    Some(Consumption {
        product_name,
        quantity_milli,
        currency,
        value_minor,
        journal_status,
        journal_href: link_href(row, "journal_id", "/finance/journals/")?,
    })
}

pub fn billing_of(row: &Value) -> Option<Billing> {
    let currency = req_text(row, "currency")?;
    let amount_minor = req_int(row, "amount_minor")?;
    let status = req_text(row, "status")?;
    if currency.is_empty()
        || currency.len() > 16
        || !amount_ok(amount_minor)
        || status.is_empty()
        || status.len() > 200
    {
        return None;
    }
    Some(Billing {
        currency,
        amount_minor,
        status,
        invoice_href: link_href(row, "invoice_id", "/finance/invoices/")?,
    })
}

pub fn history_entry_of(row: &Value) -> Option<HistoryEntry> {
    let version = req_int(row, "version")?;
    let action = req_text(row, "action")?;
    let reason = req_text(row, "reason")?;
    if version < 1 || !amount_ok(version) || action.is_empty() || action.len() > 200 {
        return None;
    }
    Some(HistoryEntry {
        version,
        action,
        reason,
    })
}

fn finance_read_of(body: &str) -> bool {
    let Ok(root) = serde_json::from_str::<Value>(body) else {
        return false;
    };
    root.get("context")
        .and_then(|context| context.get("permissions"))
        .and_then(Value::as_array)
        .is_some_and(|permissions| {
            permissions
                .iter()
                .any(|permission| permission.as_str() == Some("finance.read"))
        })
}

fn job_detail_of(data: &Value, id: &str, can_read_finance: bool) -> Result<JobDetail, ServiceError> {
    let raw = data
        .get("order")
        .filter(|value| value.is_object())
        .ok_or_else(|| ServiceError::Unavailable("missing order".into()))?;
    let spares = data
        .get("spares")
        .filter(|value| value.is_object())
        .ok_or_else(|| ServiceError::Unavailable("missing spares".into()))?;
    array_of(spares, "stock")?;
    array_of(spares, "lots")?;
    for key in ["parts", "consumptions", "history"] {
        array_of(data, key)?;
    }
    let billing = match data.get("billing") {
        Some(Value::Null) => None,
        Some(value @ Value::Object(_)) => Some(value.clone()),
        _ => return Err(ServiceError::Unavailable("missing billing".into())),
    };
    bool_of(data, "canEditVisitFiles")?;
    let can_edit_visit_files = data
        .get("canEditVisitFiles")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let can_use_parts = flag_of(data, "canUseParts")
        .ok_or_else(|| ServiceError::Unavailable("malformed canUseParts".into()))?;
    let job = job_of(raw).ok_or_else(|| ServiceError::Unavailable("malformed job".into()))?;
    if job.id != id {
        return Err(ServiceError::Unavailable("job id mismatch".into()));
    }
    let stock = rows_of(spares, "stock")?;
    if stock.iter().any(|row| stock_of(row).is_none()) {
        return Err(ServiceError::Unavailable("malformed stock row".into()));
    }
    let text_ok = |row: &Value, key: &str| req_text(row, key).is_some_and(|v| !v.is_empty());
    let int_ok = |row: &Value, key: &str, min: i64| {
        req_int(row, key).is_some_and(|v| v >= min)
    };
    let null_or_string = |row: &Value, key: &str| {
        matches!(row.get(key), Some(Value::Null) | Some(Value::String(_)))
    };
    let parts = rows_of(data, "parts")?;
    if parts.iter().any(|row| {
        !text_ok(row, "id")
            || !text_ok(row, "warehouse_id")
            || !text_ok(row, "product_id")
            || req_text(row, "sku").is_none()
            || !int_ok(row, "quantity_milli", 1)
            || !int_ok(row, "consumed_milli", 0)
            || !int_ok(row, "released_milli", 0)
            || match (
                req_int(row, "consumed_milli"),
                req_int(row, "released_milli"),
                req_int(row, "quantity_milli"),
            ) {
                (Some(c), Some(r), Some(q)) => c.checked_add(r).is_none_or(|s| s > q),
                _ => true,
            }
    }) {
        return Err(ServiceError::Unavailable("malformed part row".into()));
    }
    let mut consumptions = rows_of(data, "consumptions")?;
    if consumptions.iter().any(|row| {
        !text_ok(row, "id")
            || req_text(row, "product_name").is_none()
            || !int_ok(row, "quantity_milli", 1)
            || !text_ok(row, "currency")
            || !int_ok(row, "value_minor", 0)
            || !text_ok(row, "journal_status")
            || !text_ok(row, "journal_id")
    }) {
        return Err(ServiceError::Unavailable(
            "malformed consumption row".into(),
        ));
    }
    let history = rows_of(data, "history")?;
    if history.iter().any(|row| {
        !text_ok(row, "id")
            || !int_ok(row, "version", 1)
            || !text_ok(row, "action")
            || req_text(row, "reason").is_none()
    }) {
        return Err(ServiceError::Unavailable("malformed history row".into()));
    }
    let lots = rows_of(spares, "lots")?;
    if lots.iter().any(|row| {
        !text_ok(row, "lot_id")
            || !text_ok(row, "warehouse_id")
            || !text_ok(row, "product_id")
            || !null_or_string(row, "lot_code")
            || !null_or_string(row, "serial_number")
            || !int_ok(row, "quantity_milli", 1)
            || !int_ok(row, "version", 1)
            || !null_or_string(row, "expiry_date")
    }) {
        return Err(ServiceError::Unavailable("malformed lot row".into()));
    }
    if let Some(row) = &billing {
        if !text_ok(row, "id")
            || !text_ok(row, "currency")
            || !int_ok(row, "amount_minor", 0)
            || !text_ok(row, "status")
            || !(matches!(row.get("invoice_id"), Some(Value::Null))
                || text_ok(row, "invoice_id"))
        {
            return Err(ServiceError::Unavailable("malformed billing".into()));
        }
    }
    let mut billing = billing;
    if !can_read_finance {
        for row in &mut consumptions {
            if let Some(object) = row.as_object_mut() {
                object.remove("journal_id");
            }
        }
        if let Some(object) = billing.as_mut().and_then(Value::as_object_mut) {
            object.remove("invoice_id");
        }
    }
    Ok(JobDetail {
        job,
        can_use_parts,
        can_edit_visit_files,
        parts,
        consumptions,
        history,
        stock,
        lots,
        billing,
    })
}

fn executive_query_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn executive_query_string(query: &ExecutiveQuery) -> String {
    let mut parts: Vec<String> = Vec::new();
    if query.access_only {
        parts.push("accessOnly=true".to_owned());
    }
    parts.push(format!("metric={}", query.metric.wire()));
    if query.breakdown != ExecutiveBreakdown::Default {
        parts.push(format!("breakdown={}", query.breakdown.wire()));
    }
    parts.push(format!("fromAt={}", query.from_at));
    parts.push(format!("toAt={}", query.to_at));
    if !query.search.is_empty() {
        parts.push(format!("query={}", executive_query_escape(&query.search)));
    }
    if let Some((at, id)) = &query.before {
        parts.push(format!("beforeAt={at}"));
        parts.push(format!("beforeId={}", executive_query_escape(id)));
    }
    if let Some(limit) = query.evidence_limit {
        parts.push(format!("evidenceLimit={limit}"));
    }
    parts.join("&")
}

fn executive_row_of(row: &Value, metric: ExecutiveMetric) -> Option<ExecutiveRow> {
    let object = row.as_object()?;
    let known = ["label", "value", "numerator", "denominator"];
    if object.len() > known.len() || object.keys().any(|key| !known.contains(&key.as_str())) {
        return None;
    }
    let label = req_text(row, "label")?;
    if label.is_empty() {
        return None;
    }
    let text_field = |key: &str| -> Option<Option<String>> {
        match row.get(key) {
            None => Some(None),
            Some(Value::String(value)) => Some(Some(value.clone())),
            _ => None,
        }
    };
    let value = text_field("value")?;
    let numerator = text_field("numerator")?;
    let denominator = text_field("denominator")?;
    let shape_ok = if metric == ExecutiveMetric::Completion {
        value.is_none() && numerator.is_some() && denominator.is_some()
    } else {
        value.is_some() && numerator.is_none() && denominator.is_none()
    };
    if !shape_ok {
        return None;
    }
    Some(ExecutiveRow {
        label,
        value,
        numerator,
        denominator,
    })
}

fn executive_source_of(row: &Value) -> Option<ExecutiveSource> {
    let object = row.as_object()?;
    let known = ["label", "id", "facts", "owner_kind", "owner_id", "owner_args"];
    if object.len() != known.len() || object.keys().any(|key| !known.contains(&key.as_str())) {
        return None;
    }
    let label = req_text(row, "label")?;
    let id = req_text(row, "id")?;
    if label.is_empty() || id.is_empty() || req_text(row, "owner_id")? != id {
        return None;
    }
    if req_text(row, "owner_kind")? != "field_service" || !row["owner_args"].is_null() {
        return None;
    }
    let facts = row.get("facts")?.as_object()?;
    let fact_keys = ["id", "status", "version", "created_at", "updated_at"];
    if facts.len() != fact_keys.len()
        || facts.keys().any(|key| !fact_keys.contains(&key.as_str()))
    {
        return None;
    }
    let facts = &row["facts"];
    if req_text(facts, "id")? != id {
        return None;
    }
    let status = req_text(facts, "status")?;
    if status.is_empty() || req_int(facts, "created_at").is_none() || req_int(facts, "updated_at").is_none() {
        return None;
    }
    Some(ExecutiveSource {
        label,
        id,
        status,
        version: req_int(facts, "version")?,
    })
}

fn executive_evidence_of(row: &Value) -> Option<ExecutiveEvidenceRow> {
    let object = row.as_object()?;
    let known = ["id", "status", "scheduled_at", "visit_completed_at", "version"];
    if object.len() != known.len() || object.keys().any(|key| !known.contains(&key.as_str())) {
        return None;
    }
    let id = req_text(row, "id")?;
    let status = req_text(row, "status")?;
    if id.is_empty() || status.is_empty() {
        return None;
    }
    Some(ExecutiveEvidenceRow {
        id,
        status,
        scheduled_at: opt_int(row, "scheduled_at")?,
        visit_completed_at: opt_int(row, "visit_completed_at")?,
        version: req_int(row, "version")?,
    })
}

fn executive_report_of(root: &Value, query: &ExecutiveQuery) -> Result<ExecutiveReport, ServiceError> {
    let malformed = || ServiceError::Unavailable("malformed Field report".into());
    let top = root.as_object().ok_or_else(malformed)?;
    if top.len() != 2
        || !top.get("context").is_some_and(Value::is_object)
        || !top.get("data").is_some_and(Value::is_object)
    {
        return Err(malformed());
    }
    let data = &root["data"];
    let object = data.as_object().ok_or_else(malformed)?;
    let keys: Vec<&str> = object.keys().map(String::as_str).collect();
    let expected: &[&str] = if query.access_only {
        &["available"]
    } else if query.evidence_limit.is_some() {
        &["evidence"]
    } else {
        &["raw", "sources"]
    };
    if keys.len() != expected.len() || expected.iter().any(|key| !keys.contains(key)) {
        return Err(malformed());
    }
    if query.access_only {
        let available = data
            .get("available")
            .and_then(Value::as_bool)
            .ok_or_else(malformed)?;
        return Ok(ExecutiveReport::Probe(available));
    }
    if query.evidence_limit.is_some() {
        let rows = data
            .get("evidence")
            .and_then(Value::as_array)
            .ok_or_else(malformed)?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            out.push(executive_evidence_of(row).ok_or_else(malformed)?);
        }
        return Ok(ExecutiveReport::Evidence(out));
    }
    let raw = data
        .get("raw")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let sources = data
        .get("sources")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut metric_rows = Vec::with_capacity(raw.len());
    for row in raw {
        metric_rows.push(executive_row_of(row, query.metric).ok_or_else(malformed)?);
    }
    let mut metric_sources = Vec::with_capacity(sources.len());
    for row in sources {
        metric_sources.push(executive_source_of(row).ok_or_else(malformed)?);
    }
    Ok(ExecutiveReport::Aggregate {
        rows: metric_rows,
        sources: metric_sources,
    })
}

fn evidence_day_number(value: &str) -> Option<i64> {
    if !count_date_ok(value) {
        return None;
    }
    let year = value[..4].parse::<i64>().ok()?;
    let month = value[5..7].parse::<i64>().ok()?;
    let day = value[8..].parse::<i64>().ok()?;
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

fn evidence_key(key: &str) -> Result<&str, ServiceError> {
    let key = key.trim();
    if key.is_empty() {
        return Err(ServiceError::Invalid(
            "Idempotency key is required.".into(),
        ));
    }
    Ok(key)
}

fn executive_evidence_body(
    query: &ExecutiveEvidenceQuery,
    record_id: Option<&str>,
) -> Result<String, ServiceError> {
    query.validate()?;
    let cleaned = record_id.map(str::trim);
    if record_id.is_some()
        && cleaned.is_none_or(|id| {
            id.is_empty() || id.chars().count() > 200 || id.chars().any(char::is_control)
        })
    {
        return Err(ServiceError::Invalid(
            "Review the Field evidence request.".into(),
        ));
    }
    let mut body = serde_json::json!({
        "metric": "field-visit-completion",
        "filters": {
            "from": query.from,
            "to": query.to,
            "currency": query.currency,
        },
        "query": query.search.trim(),
        "limit": query.limit,
        "recordId": cleaned,
    });
    if record_id.is_none() {
        if let Some(cursor) = &query.cursor {
            body["cursor"] = Value::String(cursor.clone());
        }
    }
    Ok(body.to_string())
}

fn evidence_href(id: &str) -> String {
    let encoded: String = id
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'~'
            | b'!'
            | b'\''
            | b'('
            | b')'
            | b'*' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("/field-service/{encoded}")
}

fn evidence_malformed() -> ServiceError {
    ServiceError::Unavailable("malformed Field evidence response".into())
}

fn evidence_hash(data: &Value) -> Option<String> {
    let hash = req_text(data, "queryHash")?;
    if hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(hash)
    } else {
        None
    }
}

fn evidence_head_ok(data: &Value, keys: &[&str]) -> bool {
    let Some(object) = data.as_object() else {
        return false;
    };
    object.len() == keys.len()
        && keys.iter().all(|key| object.contains_key(*key))
        && req_text(data, "provider").as_deref() == Some("field-service-orders")
        && req_text(data, "metric").as_deref() == Some("field-visit-completion")
        && data["fields"]
            == serde_json::json!(["scheduled_at", "visit_completed_at", "status", "version"])
}

fn evidence_version_ok(version: i64) -> bool {
    (1..=9_007_199_254_740_991).contains(&version)
}

fn executive_evidence_item_of(row: &Value) -> Option<ExecutiveEvidenceItem> {
    let object = row.as_object()?;
    let known = ["id", "label", "summary", "status", "version", "href"];
    if object.len() != known.len() || object.keys().any(|key| !known.contains(&key.as_str())) {
        return None;
    }
    let id = req_text(row, "id")?;
    let label = req_text(row, "label")?;
    let summary = req_text(row, "summary")?;
    let status = req_text(row, "status")?;
    let href = req_text(row, "href")?;
    let version = req_int(row, "version")?;
    if id.is_empty()
        || label.is_empty()
        || summary.is_empty()
        || status.is_empty()
        || !evidence_version_ok(version)
        || href != evidence_href(&id)
    {
        return None;
    }
    Some(ExecutiveEvidenceItem {
        id,
        label,
        summary,
        status,
        version,
        href,
    })
}

fn executive_evidence_search_of(
    data: &Value,
    limit: usize,
) -> Result<ExecutiveEvidenceSearch, ServiceError> {
    let malformed = evidence_malformed;
    if !evidence_head_ok(
        data,
        &[
            "provider",
            "metric",
            "fields",
            "items",
            "hasMore",
            "nextCursor",
            "queryHash",
        ],
    ) {
        return Err(malformed());
    }
    let rows = data
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let has_more = data
        .get("hasMore")
        .and_then(Value::as_bool)
        .ok_or_else(malformed)?;
    let next_cursor = match data.get("nextCursor") {
        Some(Value::Null) if !has_more => None,
        Some(Value::String(cursor))
            if has_more && !cursor.is_empty() && cursor.chars().count() <= 2000 =>
        {
            Some(cursor.clone())
        }
        _ => return Err(malformed()),
    };
    if rows.len() > limit || (has_more && rows.len() != limit) {
        return Err(malformed());
    }
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(executive_evidence_item_of(row).ok_or_else(malformed)?);
    }
    Ok(ExecutiveEvidenceSearch {
        items,
        has_more,
        next_cursor,
        query_hash: evidence_hash(data).ok_or_else(malformed)?,
    })
}

fn executive_evidence_open_of(
    data: &Value,
    record_id: &str,
) -> Result<ExecutiveEvidenceOpen, ServiceError> {
    let malformed = evidence_malformed;
    if !evidence_head_ok(
        data,
        &["provider", "metric", "fields", "record", "queryHash"],
    ) {
        return Err(malformed());
    }
    let row = &data["record"];
    let object = row.as_object().ok_or_else(malformed)?;
    let known = [
        "id",
        "scheduled_at",
        "visit_completed_at",
        "status",
        "version",
        "href",
    ];
    if object.len() != known.len() || object.keys().any(|key| !known.contains(&key.as_str())) {
        return Err(malformed());
    }
    let id = req_text(row, "id").ok_or_else(malformed)?;
    let status = req_text(row, "status").ok_or_else(malformed)?;
    let href = req_text(row, "href").ok_or_else(malformed)?;
    let version = req_int(row, "version").ok_or_else(malformed)?;
    if id != record_id
        || status.is_empty()
        || !evidence_version_ok(version)
        || href != evidence_href(&id)
    {
        return Err(malformed());
    }
    Ok(ExecutiveEvidenceOpen {
        record: ExecutiveEvidenceRecord {
            id,
            status,
            scheduled_at: req_int(row, "scheduled_at").ok_or_else(malformed)?,
            visit_completed_at: opt_int(row, "visit_completed_at").ok_or_else(malformed)?,
            version,
            href,
        },
        query_hash: evidence_hash(data).ok_or_else(malformed)?,
    })
}

impl<T: Transport + Send + Sync> ServicePort for HttpServicePort<T> {
    fn scope_stamp(&self) -> String {
        let base = if self.context.is_none() && self.context_user.is_none() {
            self.slug.clone()
        } else {
            format!(
                "{}\u{1f}{}",
                self.slug,
                ContextIdentity::stamp_with_user(&self.context, self.context_user.as_deref())
            )
        };
        ContextIdentity::stamp_with_selector(&base, &self.send_headers())
    }

    fn list_jobs<'a>(&'a self) -> Fut<'a, JobPage> {
        Box::pin(async move {
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            let rows = data
                .get("orders")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    ServiceError::Unavailable("missing orders in Service response".into())
                })?;
            let items = rows
                .iter()
                .map(|row| {
                    job_of(row).ok_or_else(|| ServiceError::Unavailable("malformed job row".into()))
                })
                .collect::<Result<Vec<Job>, ServiceError>>()?;
            Ok(JobPage { items })
        })
    }

    fn get_job<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Job>> {
        Box::pin(async move { Ok(self.job_detail_now(id)?.map(|detail| detail.job)) })
    }

    fn get_job_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<JobDetail>> {
        Box::pin(async move { self.job_detail_now(id) })
    }

    fn dispatch_roster<'a>(&'a self) -> Fut<'a, DispatchRoster> {
        Box::pin(async move {
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            let rows = data
                .get("people")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    ServiceError::Unavailable("missing people in Service response".into())
                })?;
            let can_write = data
                .get("canWrite")
                .and_then(Value::as_bool)
                .ok_or_else(|| {
                    ServiceError::Unavailable("missing canWrite in Service response".into())
                })?;
            let people = rows
                .iter()
                .map(|row| {
                    person_of(row)
                        .ok_or_else(|| ServiceError::Unavailable("malformed person row".into()))
                })
                .collect::<Result<Vec<Person>, ServiceError>>()?;
            Ok(DispatchRoster { people, can_write })
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn visit_action<'a>(
        &'a self,
        id: &'a str,
        action: DispatchAction,
        expected_version: i64,
        technician_id: Option<&'a str>,
        scheduled_at: Option<i64>,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, Job> {
        Box::pin(async move {
            self.check_record(id, "job id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = visit_body(
                id,
                action,
                expected_version,
                technician_id,
                scheduled_at,
                reason,
            )?;
            let reply = self.post("", &body, key.trim())?;
            check_job_receipt(&reply.body, id, action.status(), expected_version + 1)?;
            self.saved_job(id, expected_version + 1, action.status())
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn complete_visit<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        labor_minutes: i64,
        evidence: &'a str,
        customer_confirmation: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, Job> {
        Box::pin(async move {
            self.check_record(id, "job id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = complete_body(
                id,
                expected_version,
                labor_minutes,
                evidence,
                customer_confirmation,
                reason,
            )?;
            let want = CompleteWant {
                id: id.to_owned(),
                expected_version,
                labor_minutes,
                evidence: text4000(evidence).ok_or_else(|| {
                    ServiceError::Invalid(
                        "Describe the evidence captured in at least 3 characters.".into(),
                    )
                })?,
                customer_confirmation: text4000(customer_confirmation).ok_or_else(|| {
                    ServiceError::Invalid(
                        "Record who confirmed the visit in at least 3 characters.".into(),
                    )
                })?,
                reason: reason_ok(reason).ok_or_else(|| {
                    ServiceError::Invalid("Give a reason of at least 3 characters.".into())
                })?,
            };
            let trimmed_key = key.trim();
            let reply = self.post("", &body, trimmed_key)?;
            check_job_receipt(&reply.body, id, "completed", expected_version + 1)?;
            let saved_err = || {
                ServiceError::Unavailable(
                    "Saved, but the updated job could not be re-read. Refresh the jobs list."
                        .into(),
                )
            };
            match after_write(
                self.complete_visit_readback_now(trimmed_key, &want),
                saved_err(),
            )? {
                Some(()) => {}
                None => return Err(saved_err()),
            }
            self.saved_job(id, expected_version + 1, "completed")
        })
    }

    fn resume_visit<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, Job> {
        Box::pin(async move {
            self.check_record(id, "job id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = resume_body(id, expected_version, reason)?;
            let reply = self.post("", &body, key.trim())?;
            check_job_receipt(&reply.body, id, "in_visit", expected_version + 1)?;
            self.saved_visit_recovery(id, expected_version + 1, "resume", "in_visit", reason)
        })
    }

    fn report_visit_exception<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, Job> {
        Box::pin(async move {
            self.check_record(id, "job id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = visit_exception_body(id, expected_version, reason)?;
            let reply = self.post("", &body, key.trim())?;
            check_job_receipt(&reply.body, id, "exception", expected_version + 1)?;
            self.saved_visit_recovery(id, expected_version + 1, "exception", "exception", reason)
        })
    }

    fn release_billing<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, BillingReleaseReceipt> {
        Box::pin(async move {
            self.check_record(id, "job id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = billing_release_body(id, expected_version, reason)?;
            let reply = self.post("", &body, key.trim())?;
            check_job_receipt(&reply.body, id, "billed", expected_version + 1)?;
            self.saved_billing(id, expected_version + 1, key.trim(), reason.trim())
        })
    }

    fn cancel_visit<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, Job> {
        Box::pin(async move {
            self.check_record(id, "job id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = cancel_body(id, expected_version, reason)?;
            let reply = self.post("", &body, key.trim())?;
            check_job_receipt(&reply.body, id, "cancelled", expected_version + 1)?;
            self.saved_visit_recovery(id, expected_version + 1, "cancel", "cancelled", reason)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn reserve_part<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        warehouse_id: &'a str,
        product_id: &'a str,
        quantity_milli: i64,
        expires_at: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, Reservation> {
        Box::pin(async move {
            self.check_record(id, "job id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = reserve_body(
                id,
                expected_version,
                warehouse_id,
                product_id,
                quantity_milli,
                expires_at,
                reason,
            )?;
            let trimmed_key = key.trim();
            let reply = self.post("", &body, trimmed_key)?;
            let data = data_of(&reply.body)?;
            let receipt_err = || {
                ServiceError::Unavailable(
                    "Saved, but the reservation receipt could not be verified. Refresh the job."
                        .into(),
                )
            };
            if data.as_object().map(|object| object.len()) != Some(3)
                || req_text(&data, "id").as_deref() != Some(id)
                || req_text(&data, "status")
                    .filter(|status| !status.is_empty())
                    .is_none()
                || req_int(&data, "version") != Some(expected_version + 1)
            {
                return Err(receipt_err());
            }
            let reservation_id = format!("field-part-{trimmed_key}");
            let saved_err = || {
                ServiceError::Unavailable(
                    "Saved, but the updated job could not be re-read. Refresh the jobs list."
                        .into(),
                )
            };
            let reservation = match after_write(self.reservation_now(id, &reservation_id), saved_err())? {
                Some(found)
                    if found.id == reservation_id
                        && found.order_id == id
                        && found.warehouse_id == warehouse_id.trim()
                        && found.product_id == product_id.trim()
                        && found.quantity_milli == quantity_milli
                        && found.expires_at == expires_at =>
                {
                    found
                }
                _ => return Err(saved_err()),
            };
            match after_write(self.job_detail_now(id), saved_err())? {
                Some(detail)
                    if detail.job.version == expected_version + 1
                        && matches!(detail.job.status.as_str(), "open" | "scheduled") =>
                {
                    Ok(reservation)
                }
                _ => Err(saved_err()),
            }
        })
    }

    fn issue_part<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reservation_id: &'a str,
        quantity_milli: i64,
        entry_date: Option<&'a str>,
        allocations: &'a [IssueAllocation],
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, IssueReceipt> {
        Box::pin(async move {
            self.check_record(id, "job id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = issue_body(
                id,
                expected_version,
                reservation_id,
                quantity_milli,
                entry_date,
                allocations,
                reason,
            )?;
            let trimmed_key = key.trim();
            let reply = self.post("", &body, trimmed_key)?;
            let data = data_of(&reply.body)?;
            if data.as_object().map(|object| object.len()) != Some(3)
                || req_text(&data, "id").as_deref() != Some(id)
                || req_text(&data, "status").as_deref() != Some("in_visit")
                || req_int(&data, "version") != Some(expected_version + 1)
            {
                return Err(issue_receipt_err());
            }
            let want = IssueWant {
                id: id.to_owned(),
                expected_version,
                reservation_id: reservation_id.trim().to_owned(),
                quantity_milli,
                reason: reason.trim().to_owned(),
            };
            let saved_err = || {
                ServiceError::Unavailable(
                    "Saved, but the updated job could not be re-read. Refresh the jobs list."
                        .into(),
                )
            };
            match after_write(self.issue_now(id, trimmed_key, &want), saved_err())? {
                Some(receipt) => Ok(receipt),
                None => Err(saved_err()),
            }
        })
    }

    fn list_exceptions<'a>(&'a self) -> Fut<'a, ExceptionPage> {
        Box::pin(async move {
            let reply = self.get("/operations")?;
            let data = data_of(&reply.body)?;
            let rows = data
                .get("exceptions")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    ServiceError::Unavailable("missing exceptions in Service response".into())
                })?;
            let items = rows
                .iter()
                .map(|row| {
                    exception_of(row)
                        .ok_or_else(|| ServiceError::Unavailable("malformed exception row".into()))
                })
                .collect::<Result<Vec<Exception>, ServiceError>>()?;
            Ok(ExceptionPage { items })
        })
    }

    fn get_exception<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Exception>> {
        Box::pin(async move {
            Ok(self
                .exception_detail_now(id)?
                .map(|detail| detail.exception))
        })
    }

    fn get_exception_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ExceptionDetail>> {
        Box::pin(async move { self.exception_detail_now(id) })
    }

    fn get_support<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SupportDetail>> {
        Box::pin(async move { self.support_now(id) })
    }

    #[allow(clippy::too_many_arguments)]
    fn exception_action<'a>(
        &'a self,
        id: &'a str,
        action: ExceptionAction,
        expected_version: i64,
        owner_id: Option<&'a str>,
        resolution: Option<&'a str>,
        priority: Option<&'a str>,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, Exception> {
        Box::pin(async move {
            self.check_record(id, "exception id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = exception_body(
                action,
                expected_version,
                owner_id,
                resolution,
                priority,
                reason,
            )?;
            let reply = self.post(&format!("/operations/{}", escape(id)), &body, key.trim())?;
            if action == ExceptionAction::Acknowledge {
                check_job_receipt(&reply.body, id, "acknowledged", expected_version + 1)
                    .map_err(|_| {
                        ServiceError::Unavailable(
                            "Saved, but the exception receipt could not be verified. Refresh the exceptions list."
                                .into(),
                        )
                    })?;
            }
            if action == ExceptionAction::Reopen {
                check_job_receipt(&reply.body, id, "in_progress", expected_version + 1)
                    .map_err(|_| {
                        ServiceError::Unavailable(
                            "Saved, but the exception receipt could not be verified. Refresh the exceptions list."
                                .into(),
                        )
                    })?;
            }
            let saved_err = || {
                ServiceError::Unavailable(
                    "Saved, but the updated exception could not be re-read. Refresh the exceptions list."
                        .into(),
                )
            };
            match after_write(self.exception_detail_now(id), saved_err())? {
                Some(detail)
                    if detail.exception.id == id
                        && detail.exception.version == expected_version + 1
                        && action.result_matches(&detail.exception.status) =>
                {
                    Ok(detail.exception)
                }
                _ => Err(saved_err()),
            }
        })
    }

    fn open_context<'a>(&'a self) -> Fut<'a, OpenContext> {
        Box::pin(async move { self.open_context_now() })
    }

    #[allow(clippy::too_many_arguments)]
    fn open_exception<'a>(
        &'a self,
        job_id: &'a str,
        source_version: i64,
        policy_id: &'a str,
        policy_version: i64,
        title: &'a str,
        issue: &'a str,
        priority: &'a str,
        owner_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, Exception> {
        Box::pin(async move {
            self.check_record(job_id, "job id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = open_body(
                job_id,
                source_version,
                policy_id,
                policy_version,
                title,
                issue,
                priority,
                owner_id,
            )?;
            let trimmed_key = key.trim();
            let reply = self.post("/operations", &body, trimmed_key)?;
            let data = data_of(&reply.body)?;
            let receipt_err = || {
                ServiceError::Unavailable(
                    "Saved, but the exception receipt could not be verified. Refresh the exceptions list."
                        .into(),
                )
            };
            let expected_id = format!("operations-exception-{trimmed_key}");
            let new_id = req_text(&data, "id")
                .filter(|value| !value.is_empty())
                .ok_or_else(|| receipt_err())?;
            if new_id != expected_id
                || req_text(&data, "status").as_deref() != Some("open")
                || req_int(&data, "version") != Some(1)
            {
                return Err(receipt_err());
            }
            match after_write(
                self.exception_detail_now(&new_id),
                ServiceError::Unavailable(
                    "Saved, but the updated exception could not be re-read. Refresh the exceptions list."
                        .into(),
                ),
            )? {
                Some(detail)
                    if detail.exception.id == expected_id
                        && detail.exception.source_id == job_id
                        && detail.exception.title == title.trim()
                        && detail.exception.issue == issue.trim()
                        && detail.exception.priority == priority.trim()
                        && detail.exception.status == "open"
                        && detail.exception.version == 1
                        && detail.owner_id.as_deref() == Some(owner_id.trim())
                        && detail.policy_id.as_deref() == Some(policy_id.trim()) =>
                {
                    Ok(detail.exception)
                }
                _ => Err(ServiceError::Unavailable(
                    "Saved, but the updated exception could not be re-read. Refresh the exceptions list."
                        .into(),
                )),
            }
        })
    }

    fn list_collaboration<'a>(&'a self) -> Fut<'a, CollabPage> {
        Box::pin(async move { self.collaboration_now() })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_relation<'a>(
        &'a self,
        source_type: &'a str,
        source_id: &'a str,
        target_type: &'a str,
        target_id: &'a str,
        relation: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, CollabReceipt> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = relation_create_body(
                source_type,
                source_id,
                target_type,
                target_id,
                relation,
                reason,
            )?;
            let trimmed_key = key.trim();
            let reply = self.post("/collaboration", &body, trimmed_key)?;
            let receipt = receipt_of(
                &reply.body,
                &format!("record-relation-{trimmed_key}"),
                1,
                "active",
            )?;
            let page = after_write(
                self.collaboration_now(),
                ServiceError::Unavailable(
                    "Saved, but the updated collaboration list could not be re-read. Refresh the list."
                        .into(),
                ),
            )?;
            if page.relations.iter().any(|row| row.id == receipt.id) {
                Ok(receipt)
            } else {
                Err(ServiceError::Unavailable(
                    "Saved, but the updated collaboration list could not be re-read. Refresh the list."
                        .into(),
                ))
            }
        })
    }

    fn remove_relation<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, CollabReceipt> {
        Box::pin(async move {
            self.check_record(id, "relation id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = relation_remove_body(id, expected_version, reason)?;
            let reply = self.post("/collaboration", &body, key.trim())?;
            let receipt = receipt_of(&reply.body, id, expected_version + 1, "removed")?;
            let page = after_write(
                self.collaboration_now(),
                ServiceError::Unavailable(
                    "Saved, but the updated collaboration list could not be re-read. Refresh the list."
                        .into(),
                ),
            )?;
            if !page.relations.iter().any(|row| row.id == id) {
                Ok(receipt)
            } else {
                Err(ServiceError::Unavailable(
                    "Saved, but the updated collaboration list could not be re-read. Refresh the list."
                        .into(),
                ))
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_card<'a>(
        &'a self,
        source_id: &'a str,
        title: &'a str,
        owner_id: &'a str,
        due_at: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, CollabReceipt> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = card_create_body(source_id, title, owner_id, due_at, reason)?;
            let trimmed_key = key.trim();
            let reply = self.post("/collaboration", &body, trimmed_key)?;
            let receipt =
                receipt_of(&reply.body, &format!("action-card-{trimmed_key}"), 1, "open")?;
            let page = after_write(
                self.collaboration_now(),
                ServiceError::Unavailable(
                    "Saved, but the updated collaboration list could not be re-read. Refresh the list."
                        .into(),
                ),
            )?;
            if page
                .cards
                .iter()
                .any(|card| card.id == receipt.id && card.status == "open" && card.version == 1)
            {
                Ok(receipt)
            } else {
                Err(ServiceError::Unavailable(
                    "Saved, but the updated collaboration list could not be re-read. Refresh the list."
                        .into(),
                ))
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn change_card<'a>(
        &'a self,
        id: &'a str,
        action: CardAct,
        expected_version: i64,
        owner_id: Option<&'a str>,
        due_at: Option<i64>,
        evidence: Option<&'a str>,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, CollabReceipt> {
        Box::pin(async move {
            self.check_record(id, "action card id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = card_change_body(
                id,
                action,
                expected_version,
                owner_id,
                due_at,
                evidence,
                reason,
            )?;
            let reply = self.post("/collaboration", &body, key.trim())?;
            let receipt = receipt_of(
                &reply.body,
                id,
                expected_version + 1,
                action.receipt_status(),
            )?;
            let page = after_write(
                self.collaboration_now(),
                ServiceError::Unavailable(
                    "Saved, but the updated collaboration list could not be re-read. Refresh the list."
                        .into(),
                ),
            )?;
            if page.cards.iter().any(|card| {
                card.id == id
                    && card.version == expected_version + 1
                    && card.status == action.receipt_status()
            }) {
                Ok(receipt)
            } else {
                Err(ServiceError::Unavailable(
                    "Saved, but the updated collaboration list could not be re-read. Refresh the list."
                        .into(),
                ))
            }
        })
    }

    fn list_inbox<'a>(&'a self) -> Fut<'a, InboxPage> {
        Box::pin(async move { self.inbox_now() })
    }

    fn list_work<'a>(&'a self) -> Fut<'a, WorkPage> {
        Box::pin(async move { self.work_now() })
    }

    fn set_inbox_state<'a>(
        &'a self,
        id: &'a str,
        read: Option<bool>,
        archived: Option<bool>,
        key: &'a str,
    ) -> Fut<'a, InboxReceipt> {
        Box::pin(async move {
            self.check_record(id, "inbox delivery id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = inbox_state_body(read, archived)?;
            let page = self.inbox_now()?;
            let Some(before) = page.items.iter().find(|item| item.id == id) else {
                return Err(ServiceError::NotFound);
            };
            let before_read_at = before.read_at;
            let before_archived_at = before.archived_at;
            let suffix = format!("/inbox/{}/state", escape(id));
            let reply = self.post(&suffix, &body, key.trim())?;
            let receipt = inbox_receipt_of(
                &reply.body,
                id,
                read,
                archived,
                before_read_at,
                before_archived_at,
            )?;
            let after = after_write(
                self.inbox_now(),
                ServiceError::Unavailable(
                    "Saved, but the updated inbox could not be re-read. Refresh the inbox.".into(),
                ),
            )?;
            let verified = if receipt.archived_at.is_some() {
                after.items.iter().all(|item| item.id != receipt.id)
            } else {
                after.items.iter().any(|item| {
                    item.id == receipt.id
                        && item.read_at == receipt.read_at
                        && item.archived_at == receipt.archived_at
                })
            };
            if verified {
                Ok(receipt)
            } else {
                Err(ServiceError::Unavailable(
                    "Saved, but the updated inbox could not be re-read. Refresh the inbox.".into(),
                ))
            }
        })
    }

    fn get_customer_preparation<'a>(&'a self) -> Fut<'a, CustomerPreparation> {
        Box::pin(async move { self.customer_preparation_now() })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_customer<'a>(
        &'a self,
        expected_version: i64,
        context_key: &'a str,
        code: &'a str,
        name: &'a str,
        currency: &'a str,
        tax_registration: Option<&'a str>,
        payment_terms_days: i64,
        credit_limit: &'a str,
        key: &'a str,
    ) -> Fut<'a, CustomerConfirmation> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let (body, want) = customer_body(
                expected_version,
                context_key,
                code,
                name,
                currency,
                tax_registration,
                payment_terms_days,
                credit_limit,
            )?;
            let trimmed_key = key.trim();
            let reply = self.post("/customer-preparation", &body, trimmed_key)?;
            let data = data_of(&reply.body)?;
            let id = customer_result_id(&data, &want)?;
            let confirmed = after_write(
                self.post("/customer-preparation/confirmations", &body, trimmed_key),
                customer_receipt_err(),
            )?;
            let data = data_of(&confirmed.body)?;
            customer_confirmation_of(
                &data,
                trimmed_key,
                self.context.as_ref().map(|context| context.company()),
                &id,
                &want.code,
                &want.name,
                &want.currency,
            )
        })
    }

    fn get_parts_setup<'a>(&'a self) -> Fut<'a, PartsSetup> {
        Box::pin(async move { self.parts_setup_now() })
    }

    #[allow(clippy::too_many_arguments)]
    fn configure_parts_setup<'a>(
        &'a self,
        expected_version: i64,
        context_key: &'a str,
        mapping: &'a PartsMapping,
        reason: &'a str,
        expected_sales_defaults: Option<&'a SalesIdentity>,
        key: &'a str,
    ) -> Fut<'a, PartsReceipt> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let (body, normalized) = parts_configure_body(
                expected_version,
                context_key,
                mapping,
                reason,
                expected_sales_defaults,
            )?;
            let reply = self.post("/parts-setup", &body, key.trim())?;
            let data = data_of(&reply.body)?;
            let receipt = parts_receipt_of(&data, "configured")?;
            let saved = after_write(self.parts_setup_now(), parts_receipt_err())?;
            if receipt.id != saved.company_id
                || saved.configured != Some(true)
                || !saved.source_ready
                || saved.configuration.as_ref() != Some(&normalized)
            {
                return Err(parts_receipt_err());
            }
            Ok(receipt)
        })
    }

    fn confirm_parts_setup<'a>(
        &'a self,
        expected_version: i64,
        context_key: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, PartsReceipt> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = parts_confirm_body(expected_version, context_key, reason)?;
            let reply = self.post("/parts-setup/existing", &body, key.trim())?;
            let data = data_of(&reply.body)?;
            let receipt = parts_receipt_of(&data, "confirmed-existing")?;
            let saved = after_write(self.parts_setup_now(), parts_receipt_err())?;
            if receipt.id != saved.company_id
                || saved.configured != Some(true)
                || !saved.source_ready
                || saved.configuration.is_none()
            {
                return Err(parts_receipt_err());
            }
            Ok(receipt)
        })
    }

    fn get_parts_prerequisites<'a>(&'a self) -> Fut<'a, PartsPrerequisites> {
        Box::pin(async move { self.parts_prerequisites_now() })
    }

    fn create_parts_chart<'a>(
        &'a self,
        context_key: &'a str,
        name: &'a str,
        base_currency: &'a str,
        accounting_basis: Option<&'a str>,
        key: &'a str,
    ) -> Fut<'a, PrereqChartReceipt> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let (body, want_name, want_currency, want_basis) =
                prereq_chart_body(context_key, name, base_currency, accounting_basis)?;
            let reply = self.post("/parts-setup/charts", &body, key.trim())?;
            let data = data_of(&reply.body)?;
            let receipt = prereq_chart_receipt(
                &data,
                self.context.as_ref().map(|context| context.company()),
            )?;
            if receipt.name != want_name
                || receipt.base_currency != want_currency
                || receipt.accounting_basis != want_basis
            {
                return Err(prereq_receipt_err());
            }
            let saved = after_write(self.parts_prerequisites_now(), prereq_receipt_err())?;
            if saved.charts.iter().any(|row| {
                row.id == receipt.id
                    && row.name == receipt.name
                    && row.base_currency == receipt.base_currency
            }) {
                Ok(receipt)
            } else {
                Err(prereq_receipt_err())
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_parts_account<'a>(
        &'a self,
        context_key: &'a str,
        chart_id: &'a str,
        code: &'a str,
        name: &'a str,
        category: &'a str,
        parent_id: Option<&'a str>,
        currency: Option<&'a str>,
        is_control: bool,
        control_kind: Option<&'a str>,
        key: &'a str,
    ) -> Fut<'a, PrereqAccountReceipt> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let (
                body,
                want_chart,
                want_code,
                want_name,
                want_category,
                want_parent,
                want_currency,
                want_control_flag,
                want_kind,
            ) = prereq_account_body(
                context_key,
                chart_id,
                code,
                name,
                category,
                parent_id,
                currency,
                is_control,
                control_kind,
            )?;
            let reply = self.post("/parts-setup/accounts", &body, key.trim())?;
            let data = data_of(&reply.body)?;
            let receipt = prereq_account_receipt(
                &data,
                self.context.as_ref().map(|context| context.company()),
            )?;
            if receipt.chart_id != want_chart
                || receipt.code != want_code
                || receipt.name != want_name
                || receipt.category != want_category
                || receipt.parent_id != want_parent
                || receipt.is_control != want_control_flag
                || receipt.control_kind != want_kind
            {
                return Err(prereq_receipt_err());
            }
            let saved = after_write(self.parts_prerequisites_now(), prereq_receipt_err())?;
            let resolved_currency = match &want_currency {
                Some(value) => value.clone(),
                None => saved
                    .charts
                    .iter()
                    .find(|row| row.id == want_chart)
                    .map(|row| row.base_currency.clone())
                    .ok_or_else(prereq_receipt_err)?,
            };
            if receipt.currency != resolved_currency {
                return Err(prereq_receipt_err());
            }
            if saved.accounts.iter().any(|row| {
                row.id == receipt.id
                    && row.chart_id == receipt.chart_id
                    && row.code == receipt.code
                    && row.name == receipt.name
                    && row.category == receipt.category
                    && row.currency == receipt.currency
                    && row.control_kind == receipt.control_kind
            }) {
                Ok(receipt)
            } else {
                Err(prereq_receipt_err())
            }
        })
    }

    fn create_parts_period<'a>(
        &'a self,
        context_key: &'a str,
        name: &'a str,
        start_date: &'a str,
        end_date: &'a str,
        key: &'a str,
    ) -> Fut<'a, PrereqPeriodReceipt> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let (body, want_name, want_start, want_end) =
                prereq_period_body(context_key, name, start_date, end_date)?;
            let reply = self.post("/parts-setup/periods", &body, key.trim())?;
            let data = data_of(&reply.body)?;
            let receipt = prereq_period_receipt(
                &data,
                self.context.as_ref().map(|context| context.company()),
            )?;
            if receipt.name != want_name
                || receipt.start_date != want_start
                || receipt.end_date != want_end
            {
                return Err(prereq_receipt_err());
            }
            let saved = after_write(self.parts_prerequisites_now(), prereq_receipt_err())?;
            if saved.periods.iter().any(|row| {
                row.id == receipt.id
                    && row.name == receipt.name
                    && row.start_date == receipt.start_date
                    && row.end_date == receipt.end_date
                    && row.state == receipt.state
            }) {
                Ok(receipt)
            } else {
                Err(prereq_receipt_err())
            }
        })
    }

    fn confirm_parts_rate<'a>(
        &'a self,
        context_key: &'a str,
        currency: &'a str,
        effective_date: &'a str,
        currency_per_usd: &'a str,
        note: Option<&'a str>,
        key: &'a str,
    ) -> Fut<'a, PrereqRateReceipt> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let (body, want_currency, want_date, want_rate) =
                prereq_rate_body(context_key, currency, effective_date, currency_per_usd, note)?;
            let reply = self.post("/parts-setup/rates", &body, key.trim())?;
            let data = data_of(&reply.body)?;
            let receipt = prereq_rate_receipt(&data)?;
            if receipt.currency != want_currency
                || receipt.effective_date != want_date
                || !prereq_rate_equal(&receipt.currency_per_usd, &want_rate)
            {
                return Err(prereq_receipt_err());
            }
            let saved = after_write(self.parts_prerequisites_now(), prereq_receipt_err())?;
            if saved.rates.iter().any(|row| {
                row.id == receipt.id
                    && row.currency == receipt.currency
                    && row.effective_date == receipt.effective_date
                    && prereq_rate_equal(&row.currency_per_usd, &receipt.currency_per_usd)
            }) {
                Ok(receipt)
            } else {
                Err(prereq_receipt_err())
            }
        })
    }

    fn get_initial_count<'a>(
        &'a self,
        warehouse_id: Option<&'a str>,
        product_id: Option<&'a str>,
        count_date: Option<&'a str>,
    ) -> Fut<'a, InitialCountWorkspace> {
        Box::pin(async move { self.initial_count_now(warehouse_id, product_id, count_date) })
    }

    fn get_initial_count_record<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, InitialCountWorkspace> {
        Box::pin(async move { self.initial_count_record_now(id) })
    }

    fn get_initial_count_flow<'a>(&'a self, id: &'a str) -> Fut<'a, InitialCountFlow> {
        Box::pin(async move { self.initial_count_flow_now(id) })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_initial_count<'a>(
        &'a self,
        expected_version: i64,
        context_key: &'a str,
        warehouse_id: &'a str,
        product_id: &'a str,
        count_date: &'a str,
        reason: &'a str,
        counted_quantity: &'a str,
        unit_cost: Option<&'a str>,
        allocations: &'a [InitialCountAllocation],
        key: &'a str,
    ) -> Fut<'a, InitialCountReceipt> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let (body, warehouse, product, date, reason) = initial_count_create_body(
                expected_version,
                context_key,
                warehouse_id,
                product_id,
                count_date,
                reason,
                counted_quantity,
                unit_cost,
                allocations,
            )?;
            let trimmed_key = key.trim();
            let reply = self.post("/initial-physical-stock", &body, trimmed_key)?;
            let data = data_of(&reply.body)?;
            let receipt = initial_count_create_receipt(&data, trimmed_key)?;
            let saved = after_write(self.initial_count_record_now(&receipt.id), count_receipt_err())?;
            match saved.record {
                Some(record)
                    if record.id == receipt.id
                        && record.status == "draft"
                        && record.version == 1
                        && record.warehouse_id == warehouse
                        && record.product_id == product
                        && record.count_date == date
                        && record.reason == reason =>
                {
                    Ok(receipt)
                }
                _ => Err(count_receipt_err()),
            }
        })
    }

    fn initial_count_action<'a>(
        &'a self,
        id: &'a str,
        action: InitialCountAction,
        expected_version: i64,
        reason: Option<&'a str>,
        attachment_set_ids: &'a [String],
        key: &'a str,
    ) -> Fut<'a, InitialCountReceipt> {
        Box::pin(async move {
            self.check_record(id, "initial count id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body =
                initial_count_action_body(action, expected_version, reason, attachment_set_ids)?;
            let suffix = format!(
                "/initial-physical-stock/{}/{}",
                escape(id),
                action.wire()
            );
            let reply = self.post(&suffix, &body, key.trim())?;
            let data = data_of(&reply.body)?;
            let receipt =
                initial_count_action_receipt(&data, id, action, expected_version)?;
            let saved = after_write(self.initial_count_record_now(id), count_receipt_err())?;
            match saved.record {
                Some(record)
                    if record.id == id
                        && record.status == receipt.status
                        && record.version == receipt.version
                        && record.journal_id == receipt.journal_id =>
                {
                    Ok(receipt)
                }
                _ => Err(count_receipt_err()),
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn assign_initial_count<'a>(
        &'a self,
        id: &'a str,
        step_key: &'a str,
        user_id: &'a str,
        expected_version: i64,
        record_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, InitialCountAssignReceipt> {
        Box::pin(async move {
            self.check_record(id, "initial count id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = initial_count_assign_body(
                step_key,
                user_id,
                expected_version,
                record_version,
                reason,
            )?;
            let suffix = format!("/initial-physical-stock/{}/flow", escape(id));
            let reply = self.post(&suffix, &body, key.trim())?;
            let data = data_of(&reply.body)?;
            let receipt =
                initial_count_assign_receipt(&data, id, expected_version, record_version)?;
            let saved = after_write(self.initial_count_flow_now(id), count_receipt_err())?;
            let want_key = step_key.trim();
            let want_user = user_id.trim();
            let step = saved.steps.iter().find(|step| step.key == want_key);
            let primary = step.and_then(|step| step.primary.as_ref());
            let want_reason = match primary {
                Some(person) => format!("{} → {}", reason.trim(), person.name),
                None => String::new(),
            };
            let event_ok = saved.history.iter().any(|row| {
                row.action == "assign" && row.step == want_key && row.reason == want_reason
            });
            if saved.record_id == id
                && saved.version == receipt.version
                && saved.record_version == record_version
                && matches!(primary, Some(person) if person.user_id == want_user)
                && event_ok
            {
                Ok(receipt)
            } else {
                Err(count_receipt_err())
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn update_initial_count<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        warehouse_id: &'a str,
        product_id: &'a str,
        count_date: &'a str,
        reason: &'a str,
        counted_quantity: &'a str,
        unit_cost: Option<&'a str>,
        allocations: &'a [InitialCountAllocation],
        key: &'a str,
    ) -> Fut<'a, InitialCountReceipt> {
        Box::pin(async move {
            self.check_record(id, "initial count id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let (body, warehouse, product, date, reason) = initial_count_update_body(
                expected_version,
                warehouse_id,
                product_id,
                count_date,
                reason,
                counted_quantity,
                unit_cost,
                allocations,
            )?;
            let suffix = format!("/initial-physical-stock/{}/update", escape(id));
            let reply = self.post(&suffix, &body, key.trim())?;
            let data = data_of(&reply.body)?;
            let receipt = initial_count_update_receipt(&data, id, expected_version)?;
            let saved = after_write(self.initial_count_record_now(id), count_receipt_err())?;
            match saved.record {
                Some(record)
                    if record.id == receipt.id
                        && record.status == "draft"
                        && record.version == receipt.version
                        && record.warehouse_id == warehouse
                        && record.product_id == product
                        && record.count_date == date
                        && record.reason == reason =>
                {
                    Ok(receipt)
                }
                _ => Err(count_receipt_err()),
            }
        })
    }

    fn create_stock_warehouse<'a>(
        &'a self,
        code: &'a str,
        name: &'a str,
        branch_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, StockMasterReceipt> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let (body, _code, name, branch_id) = stock_warehouse_body(code, name, branch_id)?;
            let trimmed_key = key.trim();
            let reply = self.post("/parts-setup/masters/warehouses", &body, trimmed_key)?;
            let data = data_of(&reply.body)?;
            let receipt = stock_master_receipt(&data, "warehouses", trimmed_key)?;
            let saved = after_write(self.initial_count_now(None, None, None), stock_receipt_err())?;
            if saved.warehouses.iter().any(|row| {
                row.id == receipt.id && row.name == name && row.branch_id == branch_id
            }) {
                Ok(receipt)
            } else {
                Err(stock_receipt_err())
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_stock_product<'a>(
        &'a self,
        sku: &'a str,
        name: &'a str,
        unit: &'a str,
        tracking_mode: &'a str,
        price: &'a str,
        tax_bps: i64,
        key: &'a str,
    ) -> Fut<'a, StockMasterReceipt> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let (body, sku, name, unit, tracking_mode) =
                stock_product_body(sku, name, unit, tracking_mode, price, tax_bps)?;
            let trimmed_key = key.trim();
            let reply = self.post("/parts-setup/masters/products", &body, trimmed_key)?;
            let data = data_of(&reply.body)?;
            let receipt = stock_master_receipt(&data, "products", trimmed_key)?;
            let saved = after_write(self.initial_count_now(None, None, None), stock_receipt_err())?;
            if saved.products.iter().any(|row| {
                row.id == receipt.id
                    && row.sku == sku
                    && row.name == name
                    && row.unit == unit
                    && row.tracking_mode == tracking_mode
            }) {
                Ok(receipt)
            } else {
                Err(stock_receipt_err())
            }
        })
    }

    fn get_agreement_workspace<'a>(&'a self) -> Fut<'a, AgreementWorkspace> {
        Box::pin(async move { self.agreement_workspace_now() })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_agreement<'a>(
        &'a self,
        branch_id: &'a str,
        department_id: Option<&'a str>,
        customer_id: &'a str,
        asset_id: Option<&'a str>,
        title: &'a str,
        start_date: &'a str,
        end_date: &'a str,
        currency: &'a str,
        visit_rate_minor: i64,
        warranty_discount_bps: i64,
        key: &'a str,
    ) -> Fut<'a, AgreementReceipt> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let (body, want) = agreement_create_body(
                branch_id,
                department_id,
                customer_id,
                asset_id,
                title,
                start_date,
                end_date,
                currency,
                visit_rate_minor,
                warranty_discount_bps,
            )?;
            let trimmed_key = key.trim();
            let reply = self.post("", &body, trimmed_key)?;
            let data = data_of(&reply.body)?;
            let receipt = agreement_post_receipt(
                &data,
                &format!("service-agreement-{trimmed_key}"),
                "draft",
                1,
            )?;
            match after_write(self.agreement_create_readback_now(trimmed_key, &want), agreement_receipt_err())? {
                Some(saved) if saved == receipt => Ok(receipt),
                _ => Err(agreement_receipt_err()),
            }
        })
    }

    fn agreement_review<'a>(
        &'a self,
        id: &'a str,
        action: AgreementReviewAction,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, AgreementReceipt> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            self.check_record(id, "agreement id is required")?;
            let (body, reason) = agreement_review_body(id, action, expected_version, reason)?;
            let trimmed_key = key.trim();
            let trimmed_id = id.trim();
            let reply = self.post("", &body, trimmed_key)?;
            let data = data_of(&reply.body)?;
            let receipt = agreement_post_receipt(
                &data,
                trimmed_id,
                action.receipt_status(),
                expected_version + 1,
            )?;
            match after_write(
                self.agreement_review_readback_now(
                    trimmed_key,
                    trimmed_id,
                    action,
                    expected_version,
                    &reason,
                ),
                agreement_receipt_err(),
            )? {
                Some(saved) if saved == receipt => Ok(receipt),
                _ => Err(agreement_receipt_err()),
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_request<'a>(
        &'a self,
        agreement_id: &'a str,
        agreement_version: i64,
        title: &'a str,
        issue: &'a str,
        site: &'a str,
        technician_id: &'a str,
        scheduled_at: Option<i64>,
        key: &'a str,
    ) -> Fut<'a, RequestReceipt> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let (body, want) = request_create_body(
                agreement_id,
                agreement_version,
                title,
                issue,
                site,
                technician_id,
                scheduled_at,
            )?;
            let trimmed_key = key.trim();
            let reply = self.post("", &body, trimmed_key)?;
            let data = data_of(&reply.body)?;
            let receipt = request_post_receipt(
                &data,
                &format!("service-order-{trimmed_key}"),
                &format!("ticket-{trimmed_key}"),
                want.status,
            )?;
            match after_write(self.request_readback_now(trimmed_key, &want), request_receipt_err())? {
                Some(saved) if saved == receipt => Ok(receipt),
                _ => Err(request_receipt_err()),
            }
        })
    }

    fn order_create_source<'a>(&'a self) -> Fut<'a, OrderCreateSource> {
        Box::pin(async move { self.order_create_source_now() })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_order<'a>(
        &'a self,
        ticket_id: &'a str,
        ticket_version: i64,
        customer_id: &'a str,
        agreement_id: &'a str,
        agreement_version: i64,
        asset_id: Option<&'a str>,
        issue: &'a str,
        site: &'a str,
        technician_id: &'a str,
        scheduled_at: Option<i64>,
        key: &'a str,
    ) -> Fut<'a, OrderCreateReceipt> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let (body, want) = order_create_body(
                ticket_id,
                ticket_version,
                customer_id,
                agreement_id,
                agreement_version,
                asset_id,
                issue,
                site,
                technician_id,
                scheduled_at,
            )?;
            let trimmed_key = key.trim();
            let reply = self.post("", &body, trimmed_key)?;
            let data = data_of(&reply.body)?;
            let receipt = order_post_receipt(
                &data,
                &format!("service-order-{trimmed_key}"),
                want.status,
            )?;
            match after_write(self.order_create_readback_now(trimmed_key, &want), order_receipt_err())? {
                Some(saved) if saved == receipt => Ok(receipt),
                _ => Err(order_receipt_err()),
            }
        })
    }

    fn executive_report<'a>(&'a self, query: &'a ExecutiveQuery) -> Fut<'a, ExecutiveReport> {
        Box::pin(async move { self.executive_report_now(query) })
    }

    fn executive_evidence_search<'a>(
        &'a self,
        query: &'a ExecutiveEvidenceQuery,
        key: &'a str,
    ) -> Fut<'a, ExecutiveEvidenceSearch> {
        Box::pin(async move { self.executive_evidence_search_now(query, key) })
    }

    fn executive_evidence_open<'a>(
        &'a self,
        query: &'a ExecutiveEvidenceQuery,
        record_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, ExecutiveEvidenceOpen> {
        Box::pin(async move { self.executive_evidence_open_now(query, record_id, key) })
    }

    fn list_visit_files<'a>(
        &'a self,
        job_id: &'a str,
        purpose: VisitPurpose,
        _expected_version: i64,
    ) -> VisitFilesFuture<'a> {
        Box::pin(async move { self.visit_files_now(job_id, purpose).await })
    }

    fn visit_files_upload_available<'a>(&'a self) -> Fut<'a, bool> {
        Box::pin(async move {
            Ok(self.visit_can_upload())
        })
    }

    #[cfg(target_arch = "wasm32")]
    fn visit_download_available(&self) -> bool {
        erpx_client::Browser::field_service_origin_matches(&self.slug, "")
            && self.context.is_some()
            && self.context_user.is_some()
    }

    #[cfg(target_arch = "wasm32")]
    fn download_visit_file<'a>(
        &'a self,
        link: &'a VisitLink,
        href: &'a str,
    ) -> Pin<Box<dyn Future<Output = bool> + 'a>> {
        Box::pin(async move {
            let (Some(context), Some(actor), Some(bytes)) =
                (&self.context, self.context_user.as_deref(), link.bytes)
            else {
                return false;
            };
            if !link.ready()
                || !link.source_id.as_deref().is_some_and(visit_id_ok)
                || !(1..=VISIT_UPLOAD_MAX_BYTES).contains(&bytes)
                || self.visit_file_href(&link.id, false).as_deref() != Some(href)
            {
                return false;
            }
            erpx_client::visit_download::save_original(
                &self.slug, context, actor, &link.id, href, &link.media_type, bytes as usize,
            ).await.is_some()
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn visit_download_available(&self) -> bool {
        self.context.is_some()
            && self.context_user.is_some()
            && self
                .documents
                .as_ref()
                .is_some_and(|transport| transport.download_available())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn download_visit_file<'a>(
        &'a self,
        link: &'a VisitLink,
        href: &'a str,
    ) -> Pin<Box<dyn Future<Output = bool> + 'a>> {
        Box::pin(async move {
            let (Some(bytes), Some(transport)) = (link.bytes, self.documents.as_ref()) else {
                return false;
            };
            if self.context.is_none()
                || self.context_user.is_none()
                || !transport.download_available()
                || !link.ready()
                || !link.source_id.as_deref().is_some_and(visit_id_ok)
                || !(1..=VISIT_UPLOAD_MAX_BYTES).contains(&bytes)
                || self.visit_file_href(&link.id, false).as_deref() != Some(href)
            {
                return false;
            }
            let Some(name) =
                erpx_client::visit_download::file_name(&link.id, &link.media_type)
            else {
                return false;
            };
            let mut headers = self.send_headers();
            headers.retain(|(name, _)| {
                !name.eq_ignore_ascii_case("content-type")
                    && !name.eq_ignore_ascii_case("content-length")
                    && !name.eq_ignore_ascii_case("idempotency-key")
            });
            let Ok(reply) = transport.get_bytes(href, &headers) else {
                return false;
            };
            if reply.status != 200 {
                return false;
            }
            let Some(digest) = erpx_client::visit_download::headers_ok(
                &reply.headers,
                &link.media_type,
                bytes as usize,
            ) else {
                return false;
            };
            if !erpx_client::visit_download::verified(&reply.body, bytes as usize, &digest) {
                return false;
            }
            transport.save_bytes(&name, &reply.body).is_ok()
        })
    }

    fn visit_file_href(&self, link_id: &str, preview: bool) -> Option<String> {
        let link_id = link_id.trim();
        if self.slug.is_empty() || !visit_id_ok(link_id) {
            return None;
        }
        let variant = if preview { "preview" } else { "original" };
        Some(self.url(&format!(
            "/attachment-links/{}/content?variant={variant}",
            escape(link_id)
        )))
    }

    #[allow(clippy::too_many_arguments)]
    fn add_visit_file<'a>(
        &'a self,
        job_id: &'a str,
        purpose: VisitPurpose,
        expected_version: i64,
        file: &'a UploadFile,
        caption: Option<&'a str>,
        key: &'a str,
    ) -> VisitFilesFuture<'a> {
        Box::pin(async move {
            self.visit_add_now(job_id, purpose, expected_version, file, caption, key).await
        })
    }

    fn bind_visit_files<'a>(
        &'a self,
        job_id: &'a str,
        purpose: VisitPurpose,
        expected_version: i64,
        set_id: &'a str,
        key: &'a str,
    ) -> VisitFilesFuture<'a> {
        Box::pin(async move { self.visit_bind_now(job_id, purpose, expected_version, set_id, key).await })
    }

    #[allow(clippy::too_many_arguments)]
    fn withdraw_visit_file<'a>(
        &'a self,
        job_id: &'a str,
        purpose: VisitPurpose,
        expected_version: i64,
        link_id: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> VisitFilesFuture<'a> {
        Box::pin(async move {
            self.visit_withdraw_now(job_id, purpose, expected_version, link_id, reason, key).await
        })
    }

    fn get_work_role_choices<'a>(&'a self, company_id: &'a str) -> Fut<'a, WorkRoleChoices> {
        Box::pin(async move { self.work_role_choices_now(company_id) })
    }

    fn product_entry_choices<'a>(&'a self) -> Fut<'a, Vec<ProductEntryChoice>> {
        Box::pin(async move { self.product_entry_choices_now() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    struct Stub {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        reply: Arc<(u16, String)>,
    }

    impl Stub {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                reply: Arc::new((status, body.to_owned())),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for Stub {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                String::new(),
            ));
            let (status, body) = self.reply.as_ref();
            Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "POST".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            let (status, body) = self.reply.as_ref();
            Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            })
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "PATCH".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            let (status, body) = self.reply.as_ref();
            Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            })
        }
    }

    fn run<T>(future: impl Future<Output = T>) -> T {
        use std::task::{Context as TaskContext, Poll, Waker};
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

    fn port(stub: Stub) -> HttpServicePort<Stub> {
        HttpServicePort::new("http://127.0.0.1:4100", "acme", vec![], stub)
    }

    #[test]
    fn http_visit_file_href_scoped_url_and_id_gate() {
        let http = port(Stub::new(200, "{}"));
        assert_eq!(
            http.visit_file_href("link-1", false).as_deref(),
            Some(
                "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/attachment-links/link-1/content?variant=original"
            )
        );
        assert_eq!(
            http.visit_file_href("link-1", true).as_deref(),
            Some(
                "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/attachment-links/link-1/content?variant=preview"
            )
        );
        assert_eq!(
            http.visit_file_href(" link-1 ", false),
            http.visit_file_href("link-1", false)
        );
        assert_eq!(http.visit_file_href("", false), None);
        assert_eq!(http.visit_file_href("   ", false), None);
        assert_eq!(http.visit_file_href("../evil", false), None);
        assert_eq!(http.visit_file_href("a/b", false), None);
        assert_eq!(http.visit_file_href("a\\b", false), None);
        let unscoped =
            HttpServicePort::new("http://127.0.0.1:4100", "", vec![], Stub::new(200, "{}"));
        assert_eq!(unscoped.visit_file_href("link-1", false), None);
    }

    #[test]
    fn visit_body_schedule_shape() {
        let body = visit_body(
            "job1",
            DispatchAction::Schedule,
            3,
            Some("tech1"),
            Some(1_700_003_600_000),
            "  Booked visit  ",
        )
        .expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["id"], "job1");
        assert_eq!(value["action"], "schedule");
        assert_eq!(value["expectedVersion"], 3);
        assert_eq!(value["technicianId"], "tech1");
        assert_eq!(value["scheduledAt"], 1_700_003_600_000_i64);
        assert_eq!(value["reason"], "Booked visit");
        assert!(value.get("entity").is_none());
    }

    #[test]
    fn visit_body_dispatch_omits_schedule_fields() {
        let body =
            visit_body("job1", DispatchAction::Dispatch, 4, None, None, "Ready now").expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["action"], "dispatch");
        assert!(value.get("technicianId").is_none());
        assert!(value.get("scheduledAt").is_none());
    }

    #[test]
    fn visit_body_rejects_local_gaps() {
        assert!(matches!(
            visit_body("", DispatchAction::Start, 1, None, None, "Go now"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            visit_body("job1", DispatchAction::Start, 0, None, None, "Go now"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            visit_body(
                "job1",
                DispatchAction::Start,
                9_007_199_254_740_992,
                None,
                None,
                "Go now"
            ),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            visit_body("job1", DispatchAction::Start, 1, None, None, "no"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            visit_body(
                "job1",
                DispatchAction::Schedule,
                1,
                None,
                Some(5),
                "Book it"
            ),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            visit_body(
                "job1",
                DispatchAction::Schedule,
                1,
                Some("t1"),
                None,
                "Book it"
            ),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            visit_body(
                "job1",
                DispatchAction::Schedule,
                1,
                Some("t1"),
                Some(0),
                "Book it"
            ),
            Err(ServiceError::Invalid(_))
        ));
    }

    #[test]
    fn action_state_gates_match_domain() {
        assert!(DispatchAction::Schedule.allows("open"));
        assert!(DispatchAction::Schedule.allows("scheduled"));
        assert!(!DispatchAction::Schedule.allows("dispatched"));
        assert!(DispatchAction::Dispatch.allows("scheduled"));
        assert!(!DispatchAction::Dispatch.allows("open"));
        assert!(DispatchAction::Start.allows("dispatched"));
        assert!(!DispatchAction::Start.allows("scheduled"));
    }

    #[test]
    fn roster_parses_people_and_can_write() {
        let stub = Stub::new(
            200,
            r#"{"data":{"people":[{"id":"tech1","name":"Tech One","branch_id":"b1"}],"canWrite":true}}"#,
        );
        let roster = run(port(stub.clone()).dispatch_roster()).expect("roster");
        assert!(roster.can_write);
        assert_eq!(
            roster.people,
            vec![Person {
                id: "tech1".to_owned(),
                name: "Tech One".to_owned(),
            }]
        );
        assert_eq!(stub.calls().len(), 1);
        assert_eq!(
            stub.calls()[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/workspace"
        );
    }

    #[test]
    fn work_parses_items_with_optional_fields() {
        let stub = Stub::new(
            200,
            r#"{"data":[{"id":"job1","type":"field_service","title":"Field visit · Pump","detail":"Site A · Acme","href":"/field-service/job1","status":"open","updatedAt":1720000000000,"queue":"todo","canAct":true,"responsibleQueue":"Assigned technician","relationships":["assigned"],"nextAction":"Continue scheduled field visit","dueAt":1720003600000,"blocker":null},{"id":"agr1","type":"field_service","title":"Agreement review · City","detail":"Acme · 2026-01-01 to 2026-12-31","href":"/field-service","status":"draft","updatedAt":1719990000000,"queue":"waiting","canAct":false,"responsibleQueue":"Independent service manager","relationships":["requested"]}],"workflowSourceIds":["job1"],"context":{}}"#,
        );
        let page = run(port(stub.clone()).list_work()).expect("work page");
        assert_eq!(page.items.len(), 2);
        let first = &page.items[0];
        assert_eq!(first.id, "job1");
        assert_eq!(first.kind, "field_service");
        assert_eq!(first.queue, "todo");
        assert!(first.can_act);
        assert_eq!(
            first.next_action.as_deref(),
            Some("Continue scheduled field visit")
        );
        assert_eq!(first.due_at, Some(1720003600000));
        assert_eq!(first.blocker, None);
        let second = &page.items[1];
        assert_eq!(second.href, "/field-service");
        assert_eq!(second.next_action, None);
        assert_eq!(second.due_at, None);
        assert_eq!(second.blocker, None);
        assert_eq!(stub.calls().len(), 1);
        assert_eq!(
            stub.calls()[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/work"
        );
    }

    #[test]
    fn work_rejects_malformed_rows() {
        let bodies = [
            r#"{"data":[{"id":"job1","type":"field_service","title":"Field visit · Pump","detail":"Site A · Acme","href":"/field-service/job1","status":"open","updatedAt":1,"queue":"bogus","canAct":true,"responsibleQueue":"Assigned technician","relationships":["assigned"]}],"context":{}}"#,
            r#"{"data":[{"id":"job1","type":"field_service","title":"Field visit · Pump","detail":"Site A · Acme","href":"/field-service/job1","status":"open","updatedAt":1,"queue":"todo","responsibleQueue":"Assigned technician","relationships":["assigned"]}],"context":{}}"#,
            r#"{"data":[{"id":"job1","type":"field_service","title":"Field visit · Pump","detail":"Site A · Acme","href":"/field-service/job1","status":"open","updatedAt":1,"queue":"todo","canAct":true,"responsibleQueue":"Assigned technician","relationships":["assigned"],"dueAt":"soon"}],"context":{}}"#,
            r#"{"data":[{"id":"job1","type":"field_service","title":"Field visit · Pump","detail":"Site A · Acme","href":"/field-service/job1","status":"open","updatedAt":1,"queue":"todo","canAct":true,"responsibleQueue":"Assigned technician","relationships":["assigned"],"blocker":7}],"context":{}}"#,
            r#"{"data":{"items":[]},"context":{}}"#,
            r#"{"context":{}}"#,
        ];
        for body in bodies {
            let stub = Stub::new(200, body);
            assert!(
                matches!(
                    run(port(stub).list_work()),
                    Err(ServiceError::Unavailable(_))
                ),
                "{body}"
            );
        }
    }

    #[test]
    fn http_context_user_stamp_reaches_jobs_get_and_visit_post_once() {
        fn user_headers(headers: &[(String, String)]) -> Vec<&str> {
            headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
            headers
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
        }
        let context = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None)
            .expect("context");
        let stub = Stub::new(200, r#"{"data":{"orders":[]},"context":{}}"#);
        let port = HttpServicePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
                ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            ],
            stub.clone(),
        )
        .with_context(context.clone())
        .with_context_user("u-1");
        run(port.list_jobs()).expect("page");
        let calls = stub.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(user_headers(&calls[0].2), vec!["u-1"]);
        assert_eq!(
            header_value(&calls[0].2, "x-erpx-context-company"),
            Some("co1")
        );
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"dispatched","version":4},"context":{}}"#,
            ),
            (
                200,
                r#"{"data":{"order":{"id":"job1","version":4,"status":"dispatched","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null},"context":{"companyId":"co1"}}"#,
            ),
        ]);
        let port = HttpServicePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
                ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            ],
            stub.clone(),
        )
        .with_context(context.clone())
        .with_context_user("u-1");
        run(port.visit_action(
            "job1",
            DispatchAction::Dispatch,
            3,
            None,
            None,
            "Ready now",
            "key-1",
        ))
        .expect("job");
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(user_headers(&calls[0].2), vec!["u-1"]);
        assert_eq!(
            header_value(&calls[0].2, "x-erpx-context-company"),
            Some("co1")
        );
        assert_eq!(calls[1].0, "GET");
        assert_eq!(user_headers(&calls[1].2), vec!["u-1"]);
        let stub = Stub::new(200, r#"{"data":{"orders":[]},"context":{}}"#);
        let port = HttpServicePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
            stub.clone(),
        )
        .with_context(context)
        .with_context_user("");
        run(port.list_jobs()).expect("page");
        let calls = stub.calls();
        assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
    }

    #[test]
    fn http_scope_stamp_tracks_slug_actor_company_branch_and_assignment() {
        fn build(
            slug: &str,
            context: Option<Context>,
            user: Option<&str>,
        ) -> HttpServicePort<Stub> {
            let port =
                HttpServicePort::new("http://127.0.0.1:4100", slug, vec![], Stub::new(200, "{}"));
            let port = match context {
                Some(context) => port.with_context(context),
                None => port,
            };
            match user {
                Some(user) => port.with_context_user(user),
                None => port,
            }
        }
        let plain = build("acme", None, None);
        assert_eq!(plain.scope_stamp(), "4:acme|0|");
        assert_eq!(
            build("acme", None, Some("u-1")).scope_stamp(),
            "9:acme\u{1f}|u-1|0|"
        );
        assert_ne!(build("northstar", None, None).scope_stamp(), plain.scope_stamp());
        let ctx = || {
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
        };
        let scoped = build("acme", Some(ctx()), Some("u-1"));
        assert_eq!(scoped.scope_stamp(), build("acme", Some(ctx()), Some("u-1")).scope_stamp());
        assert_ne!(scoped.scope_stamp(), plain.scope_stamp());
        assert_ne!(
            scoped.scope_stamp(),
            build("acme", Some(ctx()), Some("u-2")).scope_stamp()
        );
        assert_ne!(
            scoped.scope_stamp(),
            build("acme", Some(ctx()), None).scope_stamp()
        );
        let other_company = Context::new("co2", "asg1", 7, 3, Some("bkk".to_owned()), None)
            .expect("context");
        assert_ne!(
            scoped.scope_stamp(),
            build("acme", Some(other_company), Some("u-1")).scope_stamp()
        );
        let other_branch = Context::new("co1", "asg1", 7, 3, Some("cnx".to_owned()), None)
            .expect("context");
        assert_ne!(
            scoped.scope_stamp(),
            build("acme", Some(other_branch), Some("u-1")).scope_stamp()
        );
        let other_assignment =
            Context::new("co1", "asg2", 7, 3, Some("bkk".to_owned()), None).expect("context");
        assert_ne!(
            scoped.scope_stamp(),
            build("acme", Some(other_assignment), Some("u-1")).scope_stamp()
        );
        let newer_revision =
            Context::new("co1", "asg1", 8, 3, Some("bkk".to_owned()), None).expect("context");
        assert_ne!(
            scoped.scope_stamp(),
            build("acme", Some(newer_revision), Some("u-1")).scope_stamp()
        );
        let selected = |selector: &str| {
            HttpServicePort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![("x-erpx-requested-company".to_owned(), selector.to_owned())],
                Stub::new(200, "{}"),
            )
        };
        assert_eq!(selected("co1").scope_stamp(), plain.scope_stamp());
        assert_eq!(
            selected("co1").scope_stamp(),
            selected("co2").scope_stamp()
        );
        for colliding in ["", "acme|0|", "4:acme|0|", "0|"] {
            assert_eq!(selected(colliding).scope_stamp(), "4:acme|0|", "{colliding}");
        }
        let colliding_slug = build("acme|0|", None, None);
        assert_eq!(colliding_slug.scope_stamp(), "7:acme|0||0|");
        assert_ne!(colliding_slug.scope_stamp(), plain.scope_stamp());
        let guarded_context = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None)
            .expect("context")
            .with_proof("proof-secret");
        let guarded = HttpServicePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("Authorization".to_owned(), "Bearer secret-token".to_owned()),
                ("x-erpx-requested-company".to_owned(), "co-other".to_owned()),
            ],
            Stub::new(200, "{}"),
        )
        .with_context(guarded_context.clone())
        .with_context_user("u-1");
        let guarded_stamp = guarded.scope_stamp();
        let plain_scoped = build("acme", Some(guarded_context), Some("u-1"));
        assert_eq!(guarded_stamp, plain_scoped.scope_stamp());
        assert!(guarded_stamp.ends_with("|0|"));
        assert!(!guarded_stamp.contains("secret-token"));
        assert!(!guarded_stamp.contains("proof-secret"));
        assert!(!guarded_stamp.contains("co-other"));
    }

    #[test]
    fn http_context_user_sequential_rejection_clears_prior_actor() {
        fn user_headers(headers: &[(String, String)]) -> Vec<&str> {
            headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        fn header_values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        let context = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None)
            .expect("context");
        for rejected in ["".to_owned(), "bad\nuser".to_owned(), "x".repeat(257)] {
            let stub = Stub::new(200, r#"{"data":{"orders":[]},"context":{}}"#);
            let port = HttpServicePort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![
                    ("Authorization".to_owned(), "Bearer token".to_owned()),
                    ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
                ],
                stub.clone(),
            )
            .with_context(context.clone())
            .with_context_user("u-1")
            .with_context_user(rejected);
            run(port.list_jobs()).expect("page");
            let calls = stub.calls();
            assert_eq!(calls.len(), 1);
            assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
            assert_eq!(
                header_values(&calls[0].2, "authorization"),
                vec!["Bearer token"]
            );
        }
        let stub = Stub::new(200, r#"{"data":{"orders":[]},"context":{}}"#);
        let port = HttpServicePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
            stub.clone(),
        )
        .with_context(context.clone())
        .with_context_user("u-1")
        .with_context_user("u-2")
        .with_context(context);
        run(port.list_jobs()).expect("page");
        let calls = stub.calls();
        assert_eq!(user_headers(&calls[0].2), vec!["u-2"]);
    }

    #[test]
    fn http_stale_authority_headers_never_override_context() {
        fn values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        let context = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None)
            .expect("context")
            .with_module("field-service")
            .with_destination("console")
            .with_proof("proof-1");
        let stub = Stub::new(200, r#"{"data":{"orders":[]},"context":{}}"#);
        let port = HttpServicePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("Authorization".to_owned(), "Bearer token".to_owned()),
                ("x-custom".to_owned(), "keep".to_owned()),
                ("X-ERPX-CONTEXT-COMPANY".to_owned(), "stale-co".to_owned()),
                ("x-erpx-workspace-branch".to_owned(), "stale-branch".to_owned()),
                (
                    "x-erpx-workspace-department".to_owned(),
                    "stale-dept".to_owned(),
                ),
                ("x-erpx-context-module".to_owned(), "stale-module".to_owned()),
                (
                    "x-erpx-context-destination".to_owned(),
                    "stale-dest".to_owned(),
                ),
                ("x-erpx-context-proof".to_owned(), "stale-proof".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user-2".to_owned()),
                ("x-erpx-context-role".to_owned(), "owner".to_owned()),
                ("x-erpx-context-roles".to_owned(), "owner".to_owned()),
                ("x-erpx-requested-company".to_owned(), "stale-co".to_owned()),
            ],
            stub.clone(),
        )
        .with_context(context);
        run(port.list_jobs()).expect("page");
        let calls = stub.calls();
        assert_eq!(calls.len(), 1);
        let sent = &calls[0].2;
        assert_eq!(values(sent, "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(values(sent, "x-erpx-workspace-branch"), vec!["bkk"]);
        assert_eq!(values(sent, "x-erpx-workspace-department"), Vec::<&str>::new());
        assert_eq!(values(sent, "x-erpx-context-module"), vec!["field-service"]);
        assert_eq!(values(sent, "x-erpx-context-destination"), vec!["console"]);
        assert_eq!(values(sent, "x-erpx-context-proof"), vec!["proof-1"]);
        assert_eq!(values(sent, "x-erpx-context-user"), Vec::<&str>::new());
        assert_eq!(values(sent, "x-erpx-context-role"), Vec::<&str>::new());
        assert_eq!(values(sent, "x-erpx-context-roles"), Vec::<&str>::new());
        assert_eq!(values(sent, "x-erpx-requested-company"), Vec::<&str>::new());
        assert_eq!(values(sent, "authorization"), vec!["Bearer token"]);
        assert_eq!(values(sent, "x-custom"), vec!["keep"]);
        assert_eq!(values(sent, "accept"), vec!["application/json"]);
    }

    #[test]
    fn http_stale_context_record_never_reaches_service_get_or_post() {
        fn values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        fn stale_headers() -> Vec<(String, String)> {
            vec![
                ("Authorization".to_owned(), "Bearer token".to_owned()),
                ("x-custom".to_owned(), "keep".to_owned()),
                ("X-ERPX-CONTEXT-RECORD".to_owned(), "stale-1".to_owned()),
                ("x-erpx-context-record".to_owned(), "stale-2".to_owned()),
                ("X-ErPx-CoNtExT-ReCoRd".to_owned(), "stale-3".to_owned()),
                ("x-erpx-context-company".to_owned(), "stale-co".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ]
        }
        let context = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None)
            .expect("context");
        let stub = Stub::new(200, r#"{"data":{"orders":[]},"context":{}}"#);
        let port = HttpServicePort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale_headers(),
            stub.clone(),
        )
        .with_context(context.clone())
        .with_context_user("u-1");
        run(port.list_jobs()).expect("page");
        let calls = stub.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            values(&calls[0].2, "x-erpx-context-record"),
            Vec::<&str>::new()
        );
        assert_eq!(values(&calls[0].2, "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(values(&calls[0].2, "x-erpx-context-user"), vec!["u-1"]);
        assert_eq!(values(&calls[0].2, "authorization"), vec!["Bearer token"]);
        assert_eq!(values(&calls[0].2, "x-custom"), vec!["keep"]);
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"dispatched","version":4},"context":{}}"#,
            ),
            (
                200,
                r#"{"data":{"order":{"id":"job1","version":4,"status":"dispatched","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null},"context":{"companyId":"co1"}}"#,
            ),
        ]);
        let port = HttpServicePort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale_headers(),
            stub.clone(),
        )
        .with_context(context)
        .with_context_user("u-1");
        run(port.visit_action(
            "job1",
            DispatchAction::Dispatch,
            3,
            None,
            None,
            "Ready now",
            "key-1",
        ))
        .expect("job");
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(calls[1].0, "GET");
        for call in &calls {
            assert_eq!(
                values(&call.2, "x-erpx-context-record"),
                Vec::<&str>::new()
            );
            assert_eq!(values(&call.2, "x-erpx-context-company"), vec!["co1"]);
            assert_eq!(values(&call.2, "x-erpx-context-user"), vec!["u-1"]);
            assert_eq!(values(&call.2, "authorization"), vec!["Bearer token"]);
        }
    }

    #[test]
    fn http_stale_idempotency_key_and_content_type_never_reach_post() {
        fn values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        let context = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None)
            .expect("context");
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"dispatched","version":4},"context":{}}"#,
            ),
            (
                200,
                r#"{"data":{"order":{"id":"job1","version":4,"status":"dispatched","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null},"context":{"companyId":"co1"}}"#,
            ),
        ]);
        let port = HttpServicePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("Authorization".to_owned(), "Bearer token".to_owned()),
                ("Idempotency-Key".to_owned(), "stale-nonce-1".to_owned()),
                ("idempotency-key".to_owned(), "stale-nonce-2".to_owned()),
                ("CONTENT-TYPE".to_owned(), "text/plain".to_owned()),
            ],
            stub.clone(),
        )
        .with_context(context)
        .with_context_user("u-1");
        run(port.visit_action(
            "job1",
            DispatchAction::Dispatch,
            3,
            None,
            None,
            "Ready now",
            "key-1",
        ))
        .expect("job");
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(values(&calls[0].2, "idempotency-key"), vec!["key-1"]);
        assert_eq!(
            values(&calls[0].2, "content-type"),
            vec!["application/json"]
        );
    }

    #[test]
    fn roster_malformed_people_fail_closed() {
        let stub = Stub::new(200, r#"{"data":{"people":[{"id":"t1"}],"canWrite":true}}"#);
        let err = run(port(stub).dispatch_roster()).expect_err("must fail");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        let stub = Stub::new(200, r#"{"data":{"people":[]}}"#);
        let err = run(port(stub).dispatch_roster()).expect_err("must fail");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn visit_action_posts_then_rereads_job() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"dispatched","version":4},"context":{}}"#,
            ),
            (
                200,
                r#"{"data":{"order":{"id":"job1","version":4,"status":"dispatched","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null},"context":{"companyId":"co1"}}"#,
            ),
        ]);
        let job = run(seq_port(stub.clone()).visit_action(
            "job1",
            DispatchAction::Dispatch,
            3,
            None,
            None,
            "Ready now",
            "key-1",
        ))
        .expect("job");
        assert_eq!(job.status, "dispatched");
        assert_eq!(job.version, 4);
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "key-1"));
        assert!(!calls[0]
            .2
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case("origin")));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "dispatch");
        assert_eq!(sent["expectedVersion"], 3);
        assert_eq!(calls[1].0, "GET");
    }

    #[test]
    fn visit_action_conflict_and_denied_map() {
        let stub = Stub::new(
            409,
            r#"{"error":{"code":"FIELD_SERVICE_STATE_CHANGED","message":"Refresh the service order before continuing."}}"#,
        );
        let err = run(port(stub).visit_action(
            "job1",
            DispatchAction::Dispatch,
            3,
            None,
            None,
            "Ready now",
            "key-2",
        ))
        .expect_err("conflict");
        assert!(matches!(err, ServiceError::Conflict(..)));
        let stub = Stub::new(
            403,
            r#"{"error":{"code":"FIELD_SERVICE_OWNER_REQUIRED","message":"The technician or an eligible reviewer must perform this action."}}"#,
        );
        let err = run(port(stub).visit_action(
            "job1",
            DispatchAction::Start,
            3,
            None,
            None,
            "Begin work",
            "key-3",
        ))
        .expect_err("denied");
        assert_eq!(err, ServiceError::Forbidden);
    }

    #[test]
    fn visit_action_local_validation_skips_network() {
        let stub = Stub::new(200, "{}");
        let err = run(port(stub.clone()).visit_action(
            "job1",
            DispatchAction::Schedule,
            3,
            None,
            None,
            "Book it",
            "key-4",
        ))
        .expect_err("invalid");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
    }

    fn exception_body_text() -> &'static str {
        r#"{"data":{"row":{"id":"exc1","title":"Missed visit","issue":"No answer","status":"acknowledged","priority":"high","area":"field","source_id":"job1","version":4,"owner_id":"user1","policy_id":"pol1"},"history":[{"action":"acknowledge"}],"source":{"kind":"field_service_order","id":"job1","title":"Compressor fault","status":"open","version":3},"canWrite":true,"canReview":false}}"#
    }

    #[test]
    fn exception_body_field_shapes() {
        let body = exception_body(
            ExceptionAction::Assign,
            4,
            Some(" user2 "),
            Some("ignored text"),
            Some("critical"),
            "  Taking this one  ",
        )
        .expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["action"], "assign");
        assert_eq!(value["expectedVersion"], 4);
        assert_eq!(value["ownerId"], "user2");
        assert_eq!(value["reason"], "Taking this one");
        assert!(value.get("resolution").is_none());
        assert!(value.get("priority").is_none());
        assert!(value.get("escalationOwnerId").is_none());

        let body = exception_body(
            ExceptionAction::Escalate,
            4,
            Some("user9"),
            None,
            None,
            "Needs backup",
        )
        .expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["escalationOwnerId"], "user9");
        assert!(value.get("ownerId").is_none());

        let body = exception_body(
            ExceptionAction::Resolve,
            5,
            None,
            Some("  Site visited and fixed  "),
            None,
            "Work finished",
        )
        .expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["resolution"], "Site visited and fixed");

        let body = exception_body(
            ExceptionAction::Prioritize,
            2,
            None,
            None,
            Some("critical"),
            "Customer waiting",
        )
        .expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["priority"], "critical");

        let body = exception_body(
            ExceptionAction::Acknowledge,
            1,
            None,
            None,
            None,
            "Seen now",
        )
        .expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["action"], "acknowledge");
        assert!(value.get("ownerId").is_none());
    }

    #[test]
    fn exception_body_rejects_local_gaps() {
        assert!(matches!(
            exception_body(ExceptionAction::Start, 0, None, None, None, "Begin work"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            exception_body(ExceptionAction::Start, 1, None, None, None, "no"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            exception_body(ExceptionAction::Assign, 1, None, None, None, "Take it"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            exception_body(
                ExceptionAction::Assign,
                1,
                Some(&"x".repeat(181)),
                None,
                None,
                "Take it"
            ),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            exception_body(
                ExceptionAction::Resolve,
                1,
                None,
                Some("no"),
                None,
                "Done now"
            ),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            exception_body(
                ExceptionAction::Prioritize,
                1,
                None,
                None,
                Some("urgent"),
                "Raise it"
            ),
            Err(ServiceError::Invalid(_))
        ));
    }

    #[test]
    fn exception_action_gates_match_domain() {
        assert!(ExceptionAction::Acknowledge.allows("open"));
        assert!(!ExceptionAction::Acknowledge.allows("acknowledged"));
        assert!(ExceptionAction::Start.allows("acknowledged"));
        assert!(ExceptionAction::Start.allows("escalated"));
        assert!(ExceptionAction::Resolve.allows("in_progress"));
        assert!(ExceptionAction::Approve.allows("awaiting_review"));
        assert!(ExceptionAction::Reject.allows("awaiting_review"));
        assert!(ExceptionAction::Close.allows("resolved"));
        assert!(ExceptionAction::Reopen.allows("closed"));
        assert!(ExceptionAction::Assign.allows("awaiting_review"));
        assert!(!ExceptionAction::Assign.allows("resolved"));
        assert!(ExceptionAction::Prioritize.allows("escalated"));
        assert!(!ExceptionAction::Prioritize.allows("awaiting_review"));
        assert!(ExceptionAction::Escalate.allows("open"));
        assert!(!ExceptionAction::Escalate.allows("escalated"));
        assert!(ExceptionAction::Cancel.allows("in_progress"));
        assert!(ExceptionAction::Assign.manages());
        assert!(ExceptionAction::Approve.manages());
        assert!(ExceptionAction::Cancel.manages());
        assert!(!ExceptionAction::Acknowledge.manages());
        assert!(!ExceptionAction::Resolve.manages());
    }

    #[test]
    fn exception_detail_parses_flags_history_source() {
        let stub = Stub::new(200, exception_body_text());
        let detail = run(port(stub.clone()).get_exception_detail("exc1"))
            .expect("detail")
            .expect("some");
        assert!(detail.can_write);
        assert!(!detail.can_review);
        assert_eq!(detail.owner_id.as_deref(), Some("user1"));
        assert_eq!(detail.policy_id.as_deref(), Some("pol1"));
        assert_eq!(detail.history.len(), 1);
        assert_eq!(detail.source["title"], "Compressor fault");
        assert_eq!(detail.exception.status, "acknowledged");
        assert_eq!(stub.calls()[0].0, "GET");
        assert!(stub.calls()[0].1.ends_with("/operations/exc1"));
    }

    #[test]
    fn exception_detail_actor_falls_back_to_operations_list() {
        let stub = StubSeq::new(&[
            (200, exception_body_text()),
            (
                200,
                r#"{"data":{"exceptions":[],"actorId":"user9","canWrite":true,"canReview":false},"context":{}}"#,
            ),
        ]);
        let detail = run(seq_port(stub.clone()).get_exception_detail("exc1"))
            .expect("detail")
            .expect("some");
        assert_eq!(detail.actor_id.as_deref(), Some("user9"));
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert!(calls[0].1.ends_with("/operations/exc1"));
        assert!(calls[1].1.ends_with("/field-service/operations"));
    }

    #[test]
    fn exception_detail_actor_missing_stays_unknown() {
        let stub = Stub::new(200, exception_body_text());
        let detail = run(port(stub).get_exception_detail("exc1"))
            .expect("detail")
            .expect("some");
        assert_eq!(detail.actor_id, None);
    }

    #[test]
    fn exception_detail_mismatched_id_and_denied_fail_closed() {
        let stub = Stub::new(200, exception_body_text());
        let detail = run(port(stub.clone()).get_exception_detail("exc1"))
            .expect("matching detail")
            .expect("some detail");
        assert_eq!(detail.exception.id, "exc1");
        let stub = Stub::new(200, exception_body_text());
        let err = run(port(stub.clone()).get_exception_detail("exc2")).expect_err("mismatched id");
        assert_eq!(
            err,
            ServiceError::Unavailable("exception id mismatch".to_owned())
        );
        assert_eq!(stub.calls().len(), 1);
        let stub = Stub::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
        );
        let err = run(port(stub.clone()).get_exception_detail("exc1")).expect_err("denied");
        assert_eq!(err, ServiceError::Forbidden);
        assert_eq!(stub.calls().len(), 1);
        let stub = Stub::new(
            403,
            r#"{"error":{"code":"PACKAGE_REQUIRED","message":"Current Service purchase history is required."}}"#,
        );
        let err = run(port(stub.clone()).get_exception_detail("exc1")).expect_err("package");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Current Service purchase history is required.".to_owned()
            )
        );
        assert_eq!(stub.calls().len(), 1);
        let stub = Stub::new(
            404,
            r#"{"error":{"code":"OPERATIONS_EXCEPTION_NOT_FOUND","message":"Exception not found in this scope."}}"#,
        );
        assert_eq!(
            run(port(stub).get_exception_detail("exc1")).expect("missing read"),
            None
        );
    }

    #[test]
    fn exception_action_posts_then_rereads() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"exc1","status":"acknowledged","version":4},"context":{}}"#,
            ),
            (200, exception_body_text()),
            (200, exception_body_text()),
        ]);
        let exc = run(seq_port(stub.clone()).exception_action(
            "exc1",
            ExceptionAction::Acknowledge,
            3,
            None,
            None,
            None,
            "Seen now",
            "key-9",
        ))
        .expect("exc");
        assert_eq!(exc.id, "exc1");
        let calls = stub.calls();
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0].1.ends_with("/operations/exc1"));
        assert!(calls[0]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "key-9"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "acknowledge");
        assert_eq!(sent["expectedVersion"], 3);
        assert_eq!(calls[1].0, "GET");
        assert!(calls[1].1.ends_with("/operations/exc1"));
        assert_eq!(calls[2].0, "GET");
        assert!(calls[2].1.ends_with("/field-service/operations"));
    }

    #[test]
    fn exception_action_reread_forbidden_is_saved_but_unverified() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"exc1","status":"acknowledged","version":4},"context":{}}"#,
            ),
            (
                403,
                r#"{"error":{"code":"FORBIDDEN","message":"Denied."}}"#,
            ),
        ]);
        let err = run(seq_port(stub.clone()).exception_action(
            "exc1",
            ExceptionAction::Acknowledge,
            3,
            None,
            None,
            None,
            "Seen now",
            "key-9",
        ))
        .expect_err("reread forbidden");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the updated exception could not be re-read. Refresh the exceptions list."
                    .to_owned()
            )
        );
        assert_eq!(stub.calls().len(), 2);
    }

    #[test]
    fn acknowledge_exception_rejects_wrong_receipt_without_readback() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"exc1","status":"open","version":4},"context":{}}"#,
            ),
            (200, exception_body_text()),
        ]);
        let err = run(seq_port(stub.clone()).exception_action(
            "exc1",
            ExceptionAction::Acknowledge,
            3,
            None,
            None,
            None,
            "Seen now",
            "key-ack-1",
        ))
        .expect_err("wrong receipt");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the exception receipt could not be verified. Refresh the exceptions list."
                    .to_owned()
            )
        );
        assert_eq!(stub.calls().len(), 1);
    }

    #[test]
    fn exception_action_conflict_maps() {
        let stub = Stub::new(
            409,
            r#"{"error":{"code":"OPERATIONS_STATE_CHANGED","message":"Review the current exception state."}}"#,
        );
        let err = run(port(stub).exception_action(
            "exc1",
            ExceptionAction::Start,
            3,
            None,
            None,
            None,
            "Begin work",
            "key-10",
        ))
        .expect_err("conflict");
        assert!(matches!(err, ServiceError::Conflict(..)));
    }

    fn reopen_body_text() -> &'static str {
        r#"{"data":{"row":{"id":"exc1","title":"Missed visit","issue":"No answer","status":"in_progress","priority":"high","area":"field","source_id":"job1","version":6,"owner_id":"user1","policy_id":"pol1"},"history":[{"id":"operations-event-kexc-reopen-1","exception_id":"exc1","version":6,"action":"reopen","actor_id":"user1","reason":"Visit still blocked","status":"in_progress"}],"source":{"kind":"field_service_order","id":"job1","title":"Compressor fault","status":"open","version":3},"canWrite":true,"canReview":true,"actorId":"user1"},"context":{}}"#
    }

    #[test]
    fn reopen_exception_posts_receipt_then_rereads() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"exc1","status":"in_progress","version":6},"context":{}}"#,
            ),
            (200, reopen_body_text()),
        ]);
        let exc = run(seq_port(stub.clone()).exception_action(
            "exc1",
            ExceptionAction::Reopen,
            5,
            None,
            None,
            None,
            "Visit still blocked",
            "kexc-reopen-1",
        ))
        .expect("exc");
        assert_eq!(exc.status, "in_progress");
        assert_eq!(exc.version, 6);
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0].1.ends_with("/operations/exc1"));
        assert!(calls[0]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "kexc-reopen-1"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "reopen");
        assert_eq!(sent["expectedVersion"], 5);
        assert_eq!(sent["reason"], "Visit still blocked");
        assert_eq!(calls[1].0, "GET");
        assert!(calls[1].1.ends_with("/operations/exc1"));
    }

    #[test]
    fn reopen_exception_rejects_wrong_receipt_without_readback() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"exc1","status":"closed","version":6},"context":{}}"#,
            ),
            (200, reopen_body_text()),
        ]);
        let err = run(seq_port(stub.clone()).exception_action(
            "exc1",
            ExceptionAction::Reopen,
            5,
            None,
            None,
            None,
            "Visit still blocked",
            "kexc-reopen-2",
        ))
        .expect_err("wrong receipt");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the exception receipt could not be verified. Refresh the exceptions list."
                    .to_owned()
            )
        );
        assert_eq!(stub.calls().len(), 1);
    }

    #[test]
    fn complete_body_field_shapes() {
        let body = complete_body(
            "job1",
            4,
            90,
            "  Photo of repaired compressor  ",
            "  Site manager confirmed by phone  ",
            "  Work finished and tested  ",
        )
        .expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["id"], "job1");
        assert_eq!(value["action"], "complete");
        assert_eq!(value["expectedVersion"], 4);
        assert_eq!(value["laborMinutes"], 90);
        assert_eq!(value["evidence"], "Photo of repaired compressor");
        assert_eq!(
            value["customerConfirmation"],
            "Site manager confirmed by phone"
        );
        assert_eq!(value["reason"], "Work finished and tested");
        assert!(value.get("technicianId").is_none());
        let body = complete_body(
            "job1",
            1,
            0,
            "Evidence noted",
            "Confirmed on site",
            "No labor booked",
        )
        .expect("zero labor body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["laborMinutes"], 0);
    }

    #[test]
    fn complete_body_rejects_local_gaps() {
        assert!(matches!(
            complete_body(
                "",
                1,
                10,
                "Evidence noted",
                "Confirmed on site",
                "Work done now"
            ),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            complete_body(
                "job1",
                0,
                10,
                "Evidence noted",
                "Confirmed on site",
                "Work done now"
            ),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            complete_body(
                "job1",
                1,
                -1,
                "Evidence noted",
                "Confirmed on site",
                "Work done now"
            ),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            complete_body(
                "job1",
                1,
                9_007_199_254_740_992,
                "Evidence noted",
                "Confirmed on site",
                "Work done now"
            ),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            complete_body("job1", 1, 10, "no", "Confirmed on site", "Work done now"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            complete_body("job1", 1, 10, "Evidence noted", "no", "Work done now"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            complete_body("job1", 1, 10, "Evidence noted", "Confirmed on site", "no"),
            Err(ServiceError::Invalid(_))
        ));
    }

    #[test]
    fn complete_visit_posts_then_rereads_job() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"completed","version":5},"context":{}}"#,
            ),
            (
                200,
                r#"{"context":{"companyId":"co1"},"receipt":{"id":"job1","status":"completed","version":5},"order":{"id":"job1","status":"completed","version":5},"event":{"version":5,"action":"complete","actorId":"tech1","reason":"Work finished and tested","status":"completed","technicianId":"tech1","scheduledAt":1700003600000,"laborMinutes":90,"evidence":"Photo of repaired compressor","customerConfirmation":"Site manager confirmed by phone"}}"#,
            ),
            (
                200,
                r#"{"data":{"order":{"id":"job1","version":5,"status":"completed","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null},"context":{"companyId":"co1"}}"#,
            ),
        ]);
        let job = run(seq_port(stub.clone()).complete_visit(
            "job1",
            4,
            90,
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested",
            "key-complete-1",
        ))
        .expect("job");
        assert_eq!(job.status, "completed");
        assert_eq!(job.version, 5);
        let calls = stub.calls();
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "key-complete-1"));
        assert!(!calls[0]
            .2
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case("origin")));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "complete");
        assert_eq!(sent["laborMinutes"], 90);
        assert_eq!(sent["expectedVersion"], 4);
        assert_eq!(calls[1].0, "GET");
        assert!(calls[1].1.ends_with("/field-service/visits/key-complete-1"));
        assert_eq!(calls[2].0, "GET");
    }

    #[test]
    fn complete_visit_unverified_when_stored_evidence_differs() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"completed","version":5},"context":{}}"#,
            ),
            (
                200,
                r#"{"context":{"companyId":"co1"},"receipt":{"id":"job1","status":"completed","version":5},"order":{"id":"job1","status":"completed","version":5},"event":{"version":5,"action":"complete","actorId":"tech1","reason":"Work finished and tested","status":"completed","technicianId":"tech1","scheduledAt":1700003600000,"laborMinutes":90,"evidence":"Different evidence captured","customerConfirmation":"Site manager confirmed by phone"}}"#,
            ),
        ]);
        let err = run(seq_port(stub.clone()).complete_visit(
            "job1",
            4,
            90,
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested",
            "key-evidence-1",
        ))
        .expect_err("stored evidence differs must be saved but unverified");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the visit completion receipt could not be verified. Refresh the job."
                    .to_owned()
            )
        );
        assert_eq!(stub.calls().len(), 2);
    }

    #[test]
    fn complete_visit_unverified_when_stored_actor_differs_from_stamped_user() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"completed","version":5},"context":{}}"#,
            ),
            (
                200,
                r#"{"context":{"companyId":"co1"},"receipt":{"id":"job1","status":"completed","version":5},"order":{"id":"job1","status":"completed","version":5},"event":{"version":5,"action":"complete","actorId":"tech1","reason":"Work finished and tested","status":"completed","technicianId":"tech1","scheduledAt":1700003600000,"laborMinutes":90,"evidence":"Photo of repaired compressor","customerConfirmation":"Site manager confirmed by phone"}}"#,
            ),
        ]);
        let err = run(
            seq_port(stub.clone())
                .with_context_user("user1")
                .complete_visit(
                    "job1",
                    4,
                    90,
                    "Photo of repaired compressor",
                    "Site manager confirmed by phone",
                    "Work finished and tested",
                    "key-actor-1",
                ),
        )
        .expect_err("stored actor differs from stamped user");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the visit completion receipt could not be verified. Refresh the job."
                    .to_owned()
            )
        );
        assert_eq!(stub.calls().len(), 2);
    }

    #[test]
    fn visit_action_rejects_wrong_record_receipt_without_readback() {
        let stub = StubSeq::new(&[(
            200,
            r#"{"data":{"id":"job2","status":"dispatched","version":4},"context":{}}"#,
        )]);
        let err = run(seq_port(stub.clone()).visit_action(
            "job1",
            DispatchAction::Dispatch,
            3,
            None,
            None,
            "Ready now",
            "key-receipt-1",
        ))
        .expect_err("wrong record receipt must fail");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the job receipt could not be verified. Refresh the jobs list."
                    .to_owned()
            )
        );
        assert_eq!(stub.calls().len(), 1);
    }

    #[test]
    fn complete_visit_rejects_partial_receipt_without_readback() {
        let stub = StubSeq::new(&[(
            200,
            r#"{"data":{"id":"job1","version":5},"context":{}}"#,
        )]);
        let err = run(seq_port(stub.clone()).complete_visit(
            "job1",
            4,
            90,
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested",
            "key-receipt-2",
        ))
        .expect_err("partial receipt must fail");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the job receipt could not be verified. Refresh the jobs list."
                    .to_owned()
            )
        );
        assert_eq!(stub.calls().len(), 1);
    }

    #[test]
    fn complete_visit_conflict_maps() {
        let stub = Stub::new(
            409,
            r#"{"error":{"code":"FIELD_SERVICE_STATE_CHANGED","message":"Refresh the service order before continuing."}}"#,
        );
        let err = run(port(stub).complete_visit(
            "job1",
            4,
            90,
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested",
            "key-complete-2",
        ))
        .expect_err("conflict");
        assert!(matches!(err, ServiceError::Conflict(..)));
    }

    #[test]
    fn complete_visit_local_validation_skips_network() {
        let stub = Stub::new(200, "{}");
        let err = run(port(stub.clone()).complete_visit(
            "job1",
            4,
            90,
            "no",
            "Site manager confirmed by phone",
            "Work finished and tested",
            "key-complete-3",
        ))
        .expect_err("invalid");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
    }

    #[test]
    fn resume_body_field_shapes() {
        let body = resume_body("job1", 4, "  Access restored  ").expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["id"], "job1");
        assert_eq!(value["action"], "resume");
        assert_eq!(value["expectedVersion"], 4);
        assert_eq!(value["reason"], "Access restored");
        assert!(value.get("technicianId").is_none());
        assert!(value.get("scheduledAt").is_none());
        assert!(value.get("laborMinutes").is_none());
    }

    #[test]
    fn resume_body_rejects_local_gaps() {
        assert!(matches!(
            resume_body("", 1, "Access restored"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            resume_body("job1", 0, "Access restored"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            resume_body("job1", 9_007_199_254_740_992, "Access restored"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            resume_body("job1", 1, "no"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            resume_body("job1", 1, &"x".repeat(3001)),
            Err(ServiceError::Invalid(_))
        ));
        assert!(resume_body("job1", 1, &"x".repeat(3000)).is_ok());
    }

    #[test]
    fn resume_visit_posts_then_rereads_job() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"in_visit","version":5},"context":{}}"#,
            ),
            (
                200,
                r#"{"data":{"order":{"id":"job1","version":5,"status":"in_visit","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[{"id":"evt1","version":5,"action":"resume","actor_id":"u-1","reason":"Access restored","status":"in_visit","technician_id":"tech1","scheduled_at":1700003600000}],"canEditVisitFiles":false,"billing":null},"context":{"companyId":"co1"}}"#,
            ),
        ]);
        let job =
            run(seq_port(stub.clone()).resume_visit("job1", 4, "Access restored", "key-resume-1"))
                .expect("job");
        assert_eq!(job.status, "in_visit");
        assert_eq!(job.version, 5);
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "key-resume-1"));
        assert!(!calls[0]
            .2
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case("origin")));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "resume");
        assert_eq!(sent["expectedVersion"], 4);
        assert_eq!(calls[1].0, "GET");
    }

    #[test]
    fn resume_visit_conflict_maps() {
        let stub = Stub::new(
            409,
            r#"{"error":{"code":"FIELD_SERVICE_STATE_CHANGED","message":"Refresh the service order before continuing."}}"#,
        );
        let err = run(port(stub).resume_visit("job1", 4, "Access restored", "key-resume-2"))
            .expect_err("conflict");
        assert!(matches!(err, ServiceError::Conflict(..)));
    }

    #[test]
    fn resume_visit_local_validation_skips_network() {
        let stub = Stub::new(200, "{}");
        let err = run(port(stub.clone()).resume_visit("job1", 4, "no", "key-resume-3"))
            .expect_err("invalid");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
    }

    #[test]
    fn cancel_body_field_shapes() {
        let body = cancel_body("job1", 4, "  Customer withdrew the visit  ").expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["id"], "job1");
        assert_eq!(value["action"], "cancel");
        assert_eq!(value["expectedVersion"], 4);
        assert_eq!(value["reason"], "Customer withdrew the visit");
        assert!(value.get("technicianId").is_none());
        assert!(value.get("scheduledAt").is_none());
        assert!(value.get("laborMinutes").is_none());
    }

    #[test]
    fn cancel_body_rejects_local_gaps() {
        assert!(matches!(
            cancel_body("", 1, "Customer withdrew the visit"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            cancel_body("job1", 0, "Customer withdrew the visit"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            cancel_body("job1", 9_007_199_254_740_992, "Customer withdrew the visit"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            cancel_body("job1", 1, "no"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            cancel_body("job1", 1, &"x".repeat(3001)),
            Err(ServiceError::Invalid(_))
        ));
        assert!(cancel_body("job1", 1, &"x".repeat(3000)).is_ok());
    }

    #[test]
    fn cancel_visit_posts_then_rereads_job() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"cancelled","version":5},"context":{}}"#,
            ),
            (
                200,
                r#"{"data":{"order":{"id":"job1","version":5,"status":"cancelled","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[{"id":"evt1","version":5,"action":"cancel","actor_id":"u-1","reason":"Customer withdrew the visit","status":"cancelled","technician_id":"tech1","scheduled_at":1700003600000}],"canEditVisitFiles":false,"canUseParts":false,"billing":null},"context":{}}"#,
            ),
        ]);
        let job = run(seq_port(stub.clone()).cancel_visit(
            "job1",
            4,
            "Customer withdrew the visit",
            "key-cancel-1",
        ))
        .expect("job");
        assert_eq!(job.status, "cancelled");
        assert_eq!(job.version, 5);
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "key-cancel-1"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "cancel");
        assert_eq!(sent["expectedVersion"], 4);
        assert_eq!(calls[1].0, "GET");
    }

    #[test]
    fn cancel_visit_conflict_maps() {
        let stub = Stub::new(
            409,
            r#"{"error":{"code":"FIELD_SERVICE_STATE_CHANGED","message":"Refresh the service order before continuing."}}"#,
        );
        let err = run(port(stub).cancel_visit(
            "job1",
            4,
            "Customer withdrew the visit",
            "key-cancel-2",
        ))
        .expect_err("conflict");
        assert!(matches!(err, ServiceError::Conflict(..)));
    }

    #[test]
    fn cancel_visit_local_validation_skips_network() {
        let stub = Stub::new(200, "{}");
        let err = run(port(stub.clone()).cancel_visit("job1", 4, "no", "key-cancel-3"))
            .expect_err("invalid");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
    }

    #[test]
    fn cancel_visit_result_unknown_when_reread_stale() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"cancelled","version":5},"context":{}}"#,
            ),
            (
                200,
                r#"{"data":{"order":{"id":"job1","version":4,"status":"open","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null}}"#,
            ),
        ]);
        let err = run(seq_port(stub.clone()).cancel_visit(
            "job1",
            4,
            "Customer withdrew the visit",
            "key-cancel-4",
        ))
        .expect_err("unknown");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        assert_eq!(stub.calls().len(), 2);
    }

    #[test]
    fn visit_exception_body_field_shapes() {
        let body = visit_exception_body("job1", 4, "  No access to plant room  ").expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["id"], "job1");
        assert_eq!(value["action"], "exception");
        assert_eq!(value["expectedVersion"], 4);
        assert_eq!(value["reason"], "No access to plant room");
        assert!(value.get("technicianId").is_none());
        assert!(value.get("scheduledAt").is_none());
        assert!(value.get("laborMinutes").is_none());
        assert!(value.get("evidence").is_none());
    }

    #[test]
    fn visit_exception_body_rejects_local_gaps() {
        assert!(matches!(
            visit_exception_body("", 1, "No access to plant room"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            visit_exception_body("job1", 0, "No access to plant room"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            visit_exception_body("job1", 9_007_199_254_740_992, "No access to plant room"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            visit_exception_body("job1", 1, "no"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            visit_exception_body("job1", 1, &"x".repeat(3001)),
            Err(ServiceError::Invalid(_))
        ));
        assert!(visit_exception_body("job1", 1, &"x".repeat(3000)).is_ok());
    }

    #[test]
    fn visit_exception_posts_then_rereads_job() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"exception","version":5},"context":{}}"#,
            ),
            (
                200,
                r#"{"data":{"order":{"id":"job1","version":5,"status":"exception","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":"No access to plant room"},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[{"id":"evt1","version":5,"action":"exception","actor_id":"u-1","reason":"No access to plant room","status":"exception","technician_id":"tech1","scheduled_at":1700003600000}],"canEditVisitFiles":false,"canUseParts":false,"billing":null},"context":{}}"#,
            ),
        ]);
        let job = run(seq_port(stub.clone()).report_visit_exception(
            "job1",
            4,
            "No access to plant room",
            "key-exception-1",
        ))
        .expect("job");
        assert_eq!(job.status, "exception");
        assert_eq!(job.version, 5);
        assert_eq!(job.exception_reason, "No access to plant room");
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "key-exception-1"));
        assert!(!calls[0]
            .2
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case("origin")));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "exception");
        assert_eq!(sent["expectedVersion"], 4);
        assert_eq!(calls[1].0, "GET");
    }

    #[test]
    fn visit_exception_conflict_maps() {
        let stub = Stub::new(
            409,
            r#"{"error":{"code":"FIELD_SERVICE_STATE_CHANGED","message":"Refresh the service order before continuing."}}"#,
        );
        let err = run(port(stub).report_visit_exception(
            "job1",
            4,
            "No access to plant room",
            "key-exception-2",
        ))
        .expect_err("conflict");
        assert!(matches!(err, ServiceError::Conflict(..)));
    }

    #[test]
    fn visit_exception_denial_maps() {
        let stub = Stub::new(
            403,
            r#"{"error":{"code":"FIELD_SERVICE_OWNER_REQUIRED","message":"The technician or an eligible reviewer must perform this action."}}"#,
        );
        let err = run(port(stub).report_visit_exception(
            "job1",
            4,
            "No access to plant room",
            "key-exception-3",
        ))
        .expect_err("denied");
        assert_eq!(err, ServiceError::Forbidden);
    }

    #[test]
    fn visit_exception_local_validation_skips_network() {
        let stub = Stub::new(200, "{}");
        let err =
            run(port(stub.clone()).report_visit_exception("job1", 4, "no", "key-exception-4"))
                .expect_err("invalid");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
    }

    #[test]
    fn billing_release_body_field_shapes() {
        let body = billing_release_body("job1", 5, "  Evidence reviewed and priced  ")
            .expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["id"], "job1");
        assert_eq!(value["action"], "release-billing");
        assert_eq!(value["expectedVersion"], 5);
        assert_eq!(value["reason"], "Evidence reviewed and priced");
        assert!(value.get("technicianId").is_none());
        assert!(value.get("scheduledAt").is_none());
        assert!(value.get("laborMinutes").is_none());
        assert!(value.get("evidence").is_none());
    }

    #[test]
    fn billing_release_body_rejects_local_gaps() {
        assert!(matches!(
            billing_release_body("", 1, "Evidence reviewed and priced"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            billing_release_body("job1", 0, "Evidence reviewed and priced"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            billing_release_body("job1", 9_007_199_254_740_992, "Evidence reviewed and priced"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            billing_release_body("job1", 1, "no"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            billing_release_body("job1", 1, &"x".repeat(3001)),
            Err(ServiceError::Invalid(_))
        ));
        assert!(billing_release_body("job1", 1, &"x".repeat(3000)).is_ok());
    }

    #[test]
    fn billing_release_posts_then_rereads_job() {
        let stub = StubSeq::new(&[
            (200, r#"{"data":{"id":"job1","status":"billed","version":6},"context":{}}"#),
            (200, r#"{"data":{"order":{"id":"job1","version":6,"status":"billed","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null,"can_work":1,"can_release_billing":1},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[{"id":"event-complete-1","version":5,"action":"complete","status":"completed","actor_id":"tech1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Work finished and tested","details_json":"{\"laborMinutes\":90,\"evidence\":\"Photo of repaired compressor\",\"customerConfirmation\":\"Site manager confirmed by phone\"}"},{"id":"service-order-event-key-billing-1","version":6,"action":"release-billing","status":"billed","actor_id":"reviewer1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Evidence reviewed and priced"}],"canEditVisitFiles":false,"canUseParts":false,"billing":{"id":"field-billing-key-billing-1","order_id":"job1","currency":"THB","amount_minor":1500,"status":"released","source_order_version":6,"released_by":"reviewer1","reason":"Evidence reviewed and priced","invoice_id":null}},"context":{}}"#),
        ]);
        let receipt = run(seq_port(stub.clone()).release_billing(
            "job1",
            5,
            "Evidence reviewed and priced",
            "key-billing-1",
        ))
        .expect("job");
        assert_eq!(receipt.job.status, "billed");
        assert_eq!(receipt.job.version, 6);
        assert!(receipt.job.can_release_billing);
        assert_eq!(receipt.invoice_href, None);
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "key-billing-1"));
        assert!(!calls[0]
            .2
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case("origin")));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "release-billing");
        assert_eq!(sent["expectedVersion"], 5);
        assert_eq!(calls[1].0, "GET");
    }

    #[test]
    fn billing_release_carries_confirmed_invoice_href_with_finance_read() {
        let stub = StubSeq::new(&[
            (200, r#"{"data":{"id":"job1","status":"billed","version":6},"context":{}}"#),
            (200, r#"{"data":{"order":{"id":"job1","version":6,"status":"billed","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null,"can_work":1,"can_release_billing":1},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[{"id":"event-complete-1","version":5,"action":"complete","status":"completed","actor_id":"tech1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Work finished and tested","details_json":"{\"laborMinutes\":90,\"evidence\":\"Photo of repaired compressor\",\"customerConfirmation\":\"Site manager confirmed by phone\"}"},{"id":"service-order-event-key-billing-1","version":6,"action":"release-billing","status":"billed","actor_id":"reviewer1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Evidence reviewed and priced"}],"canEditVisitFiles":false,"canUseParts":false,"billing":{"id":"field-billing-key-billing-1","order_id":"job1","currency":"THB","amount_minor":1500,"status":"released","source_order_version":6,"released_by":"reviewer1","reason":"Evidence reviewed and priced","invoice_id":"field-invoice-key-billing-1"}},"context":{"companyId":"co1","permissions":["finance.read"]}}"#),
        ]);
        let receipt = run(seq_port(stub).release_billing(
            "job1",
            5,
            "Evidence reviewed and priced",
            "key-billing-1",
        ))
        .expect("receipt");
        assert_eq!(receipt.job.status, "billed");
        assert_eq!(
            receipt.invoice_href.as_deref(),
            Some("/finance/invoices/field-invoice-key-billing-1")
        );
    }

    #[test]
    fn billing_release_withholds_invoice_href_without_finance_read() {
        let stub = StubSeq::new(&[
            (200, r#"{"data":{"id":"job1","status":"billed","version":6},"context":{}}"#),
            (200, r#"{"data":{"order":{"id":"job1","version":6,"status":"billed","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null,"can_work":1,"can_release_billing":1},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[{"id":"event-complete-1","version":5,"action":"complete","status":"completed","actor_id":"tech1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Work finished and tested","details_json":"{\"laborMinutes\":90,\"evidence\":\"Photo of repaired compressor\",\"customerConfirmation\":\"Site manager confirmed by phone\"}"},{"id":"service-order-event-key-billing-1","version":6,"action":"release-billing","status":"billed","actor_id":"reviewer1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Evidence reviewed and priced"}],"canEditVisitFiles":false,"canUseParts":false,"billing":{"id":"field-billing-key-billing-1","order_id":"job1","currency":"THB","amount_minor":1500,"status":"released","source_order_version":6,"released_by":"reviewer1","reason":"Evidence reviewed and priced","invoice_id":"field-invoice-key-billing-1"}},"context":{"companyId":"co1","permissions":["records.read"]}}"#),
        ]);
        let receipt = run(seq_port(stub).release_billing(
            "job1",
            5,
            "Evidence reviewed and priced",
            "key-billing-1",
        ))
        .expect("receipt");
        assert_eq!(receipt.job.status, "billed");
        assert_eq!(receipt.invoice_href, None);
    }

    #[test]
    fn billing_release_conflict_maps() {
        let stub = Stub::new(
            409,
            r#"{"error":{"code":"FIELD_SERVICE_STATE_CHANGED","message":"Refresh the service order before continuing."}}"#,
        );
        let err = run(port(stub).release_billing(
            "job1",
            5,
            "Evidence reviewed and priced",
            "key-billing-2",
        ))
        .expect_err("conflict");
        assert!(matches!(err, ServiceError::Conflict(..)));
    }

    #[test]
    fn billing_release_independence_conflict_maps() {
        let stub = Stub::new(
            409,
            r#"{"error":{"code":"INDEPENDENT_BILLING_RELEASE_REQUIRED","message":"A different eligible reviewer must release billing."}}"#,
        );
        let err = run(port(stub).release_billing(
            "job1",
            5,
            "Evidence reviewed and priced",
            "key-billing-3",
        ))
        .expect_err("independence conflict");
        assert!(matches!(err, ServiceError::Conflict(..)));
    }

    #[test]
    fn billing_release_denial_maps() {
        let stub = Stub::new(
            403,
            r#"{"error":{"code":"FIELD_SERVICE_OWNER_REQUIRED","message":"The technician or an eligible reviewer must perform this action."}}"#,
        );
        let err = run(port(stub).release_billing(
            "job1",
            5,
            "Evidence reviewed and priced",
            "key-billing-4",
        ))
        .expect_err("denied");
        assert_eq!(err, ServiceError::Forbidden);
    }

    #[test]
    fn billing_release_local_validation_skips_network() {
        let stub = Stub::new(200, "{}");
        let err = run(port(stub.clone()).release_billing("job1", 5, "no", "key-billing-5"))
            .expect_err("invalid");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
    }

    #[test]
    fn billing_release_rejects_wrong_receipt_without_readback() {
        let stub = StubSeq::new(&[
            (200, r#"{"data":{"id":"job1","status":"billed","version":7},"context":{}}"#),
            (200, r#"{"data":{"order":{"id":"job1","version":6,"status":"billed","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null,"can_work":1,"can_release_billing":1},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[{"id":"event-complete-1","version":5,"action":"complete","status":"completed","actor_id":"tech1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Work finished and tested","details_json":"{\"laborMinutes\":90,\"evidence\":\"Photo of repaired compressor\",\"customerConfirmation\":\"Site manager confirmed by phone\"}"},{"id":"service-order-event-key-billing-1","version":6,"action":"release-billing","status":"billed","actor_id":"reviewer1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Evidence reviewed and priced"}],"canEditVisitFiles":false,"canUseParts":false,"billing":{"id":"field-billing-key-billing-1","order_id":"job1","currency":"THB","amount_minor":1500,"status":"released","source_order_version":6,"released_by":"reviewer1","reason":"Evidence reviewed and priced","invoice_id":null}},"context":{}}"#),
        ]);
        let err = run(seq_port(stub.clone()).release_billing(
            "job1",
            5,
            "Evidence reviewed and priced",
            "key-billing-1",
        ))
        .expect_err("wrong receipt must fail before reread");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the job receipt could not be verified. Refresh the jobs list.".to_owned()
            )
        );
        assert_eq!(stub.calls().len(), 1);
    }

    #[test]
    fn billing_release_unverified_when_release_row_differs() {
        let stub = StubSeq::new(&[
            (200, r#"{"data":{"id":"job1","status":"billed","version":6},"context":{}}"#),
            (200, r#"{"data":{"order":{"id":"job1","version":6,"status":"billed","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null,"can_work":1,"can_release_billing":1},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[{"id":"event-complete-1","version":5,"action":"complete","status":"completed","actor_id":"tech1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Work finished and tested","details_json":"{\"laborMinutes\":90,\"evidence\":\"Photo of repaired compressor\",\"customerConfirmation\":\"Site manager confirmed by phone\"}"},{"id":"service-order-event-key-billing-1","version":6,"action":"release-billing","status":"billed","actor_id":"reviewer1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Evidence reviewed and priced"}],"canEditVisitFiles":false,"canUseParts":false,"billing":{"id":"field-billing-other-key","order_id":"job1","currency":"THB","amount_minor":1500,"status":"released","source_order_version":6,"released_by":"reviewer1","reason":"Evidence reviewed and priced","invoice_id":null}},"context":{}}"#),
        ]);
        let err = run(seq_port(stub.clone()).release_billing(
            "job1",
            5,
            "Evidence reviewed and priced",
            "key-billing-1",
        ))
        .expect_err("foreign release row must fail");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the updated job could not be re-read. Refresh the jobs list.".to_owned()
            )
        );
        assert_eq!(stub.calls().len(), 2);
    }

    #[test]
    fn billing_release_unverified_when_invoice_differs_from_release() {
        let stub = StubSeq::new(&[
            (200, r#"{"data":{"id":"job1","status":"billed","version":6},"context":{}}"#),
            (200, r#"{"data":{"order":{"id":"job1","version":6,"status":"billed","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null,"can_work":1,"can_release_billing":1},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[{"id":"event-complete-1","version":5,"action":"complete","status":"completed","actor_id":"tech1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Work finished and tested","details_json":"{\"laborMinutes\":90,\"evidence\":\"Photo of repaired compressor\",\"customerConfirmation\":\"Site manager confirmed by phone\"}"},{"id":"service-order-event-key-billing-1","version":6,"action":"release-billing","status":"billed","actor_id":"reviewer1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Evidence reviewed and priced"}],"canEditVisitFiles":false,"canUseParts":false,"billing":{"id":"field-billing-key-billing-1","order_id":"job1","currency":"THB","amount_minor":1500,"status":"released","source_order_version":6,"released_by":"reviewer1","reason":"Evidence reviewed and priced","invoice_id":"field-invoice-other"}},"context":{"companyId":"co1","permissions":["finance.read"]}}"#),
        ]);
        let err = run(seq_port(stub).release_billing(
            "job1",
            5,
            "Evidence reviewed and priced",
            "key-billing-1",
        ))
        .expect_err("foreign invoice link must fail");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the updated job could not be re-read. Refresh the jobs list.".to_owned()
            )
        );
    }

    #[test]
    fn billing_release_unverified_when_reported_labor_missing() {
        let stub = StubSeq::new(&[
            (200, r#"{"data":{"id":"job1","status":"billed","version":6},"context":{}}"#),
            (200, r#"{"data":{"order":{"id":"job1","version":6,"status":"billed","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null,"can_work":1,"can_release_billing":1},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[{"id":"event-complete-1","version":5,"action":"complete","status":"completed","actor_id":"tech1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Work finished and tested","details_json":"{}"},{"id":"service-order-event-key-billing-1","version":6,"action":"release-billing","status":"billed","actor_id":"reviewer1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Evidence reviewed and priced"}],"canEditVisitFiles":false,"canUseParts":false,"billing":{"id":"field-billing-key-billing-1","order_id":"job1","currency":"THB","amount_minor":1500,"status":"released","source_order_version":6,"released_by":"reviewer1","reason":"Evidence reviewed and priced","invoice_id":null}},"context":{}}"#),
        ]);
        let err = run(seq_port(stub).release_billing(
            "job1",
            5,
            "Evidence reviewed and priced",
            "key-billing-1",
        ))
        .expect_err("missing reported labor must fail");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the updated job could not be re-read. Refresh the jobs list.".to_owned()
            )
        );
    }

    #[test]
    fn billing_release_unverified_when_actor_differs_from_context_user() {
        let stub = StubSeq::new(&[
            (200, r#"{"data":{"id":"job1","status":"billed","version":6},"context":{}}"#),
            (200, r#"{"data":{"order":{"id":"job1","version":6,"status":"billed","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null,"can_work":1,"can_release_billing":1},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[{"id":"event-complete-1","version":5,"action":"complete","status":"completed","actor_id":"tech1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Work finished and tested","details_json":"{\"laborMinutes\":90,\"evidence\":\"Photo of repaired compressor\",\"customerConfirmation\":\"Site manager confirmed by phone\"}"},{"id":"service-order-event-key-billing-1","version":6,"action":"release-billing","status":"billed","actor_id":"tech1","technician_id":"tech1","scheduled_at":1700003600000,"reason":"Evidence reviewed and priced"}],"canEditVisitFiles":false,"canUseParts":false,"billing":{"id":"field-billing-key-billing-1","order_id":"job1","currency":"THB","amount_minor":1500,"status":"released","source_order_version":6,"released_by":"reviewer1","reason":"Evidence reviewed and priced","invoice_id":null}},"context":{}}"#),
        ]);
        let http = seq_port(stub).with_context_user("reviewer1");
        let err = run(http.release_billing(
            "job1",
            5,
            "Evidence reviewed and priced",
            "key-billing-1",
        ))
        .expect_err("foreign actor must fail");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the updated job could not be re-read. Refresh the jobs list.".to_owned()
            )
        );
    }

    #[test]
    fn visit_action_stale_reread_is_saved_but_unverified() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"dispatched","version":4},"context":{}}"#,
            ),
            (
                200,
                r#"{"data":{"order":{"id":"job1","version":3,"status":"dispatched","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null}}"#,
            ),
        ]);
        let err = run(seq_port(stub).visit_action(
            "job1",
            DispatchAction::Dispatch,
            3,
            None,
            None,
            "Ready now",
            "key-stale-1",
        ))
        .expect_err("stale reread must fail");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the updated job could not be re-read. Refresh the jobs list."
                    .to_owned()
            )
        );
    }

    #[test]
    fn complete_visit_wrong_status_reread_is_saved_but_unverified() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"completed","version":5},"context":{}}"#,
            ),
            (
                200,
                r#"{"context":{"companyId":"co1"},"receipt":{"id":"job1","status":"completed","version":5},"order":{"id":"job1","status":"completed","version":5},"event":{"version":5,"action":"complete","actorId":"tech1","reason":"Work finished and tested","status":"completed","technicianId":"tech1","scheduledAt":1700003600000,"laborMinutes":90,"evidence":"Photo of repaired compressor","customerConfirmation":"Site manager confirmed by phone"}}"#,
            ),
            (
                200,
                r#"{"data":{"order":{"id":"job1","version":5,"status":"in_visit","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null}}"#,
            ),
        ]);
        let err = run(seq_port(stub).complete_visit(
            "job1",
            4,
            90,
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested",
            "key-stale-2",
        ))
        .expect_err("wrong status must fail");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn complete_visit_reread_forbidden_is_saved_but_unverified() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"completed","version":5},"context":{}}"#,
            ),
            (
                403,
                r#"{"error":{"code":"FORBIDDEN","message":"Forbidden"}}"#,
            ),
        ]);
        let err = run(seq_port(stub.clone()).complete_visit(
            "job1",
            4,
            90,
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested",
            "key-reread-403",
        ))
        .expect_err("reread forbidden after save must be saved but unverified");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the updated job could not be re-read. Refresh the jobs list."
                    .to_owned()
            )
        );
        assert_eq!(stub.calls().len(), 2);
    }

    #[test]
    fn complete_visit_reread_unauthorized_stays_sign_in() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"completed","version":5},"context":{}}"#,
            ),
            (401, "{}"),
        ]);
        let err = run(seq_port(stub.clone()).complete_visit(
            "job1",
            4,
            90,
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested",
            "key-reread-401",
        ))
        .expect_err("reread unauthorized after save must stay sign-in");
        assert_eq!(err, ServiceError::Unauthorized);
        assert_eq!(stub.calls().len(), 2);
    }

    #[test]
    fn visit_action_reread_forbidden_is_saved_but_unverified() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"dispatched","version":5},"context":{}}"#,
            ),
            (
                403,
                r#"{"error":{"code":"FORBIDDEN","message":"Forbidden"}}"#,
            ),
        ]);
        let err = run(seq_port(stub.clone()).visit_action(
            "job1",
            DispatchAction::Dispatch,
            4,
            None,
            None,
            "Ready now",
            "key-visit-reread-403",
        ))
        .expect_err("reread forbidden after save must be saved but unverified");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the updated job could not be re-read. Refresh the jobs list."
                    .to_owned()
            )
        );
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[1].0, "GET");
    }

    #[test]
    fn resume_visit_reread_forbidden_is_saved_but_unverified() {
        let stub = StubSeq::new(&[
            (200, r#"{"data":{"id":"job1","status":"in_visit","version":5},"context":{}}"#),
            (
                403,
                r#"{"error":{"code":"FORBIDDEN","message":"Forbidden"}}"#,
            ),
        ]);
        let err = run(seq_port(stub.clone()).resume_visit(
            "job1",
            4,
            "Access restored",
            "key-resume-reread-403",
        ))
        .expect_err("reread forbidden after save must be saved but unverified");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the updated job could not be re-read. Refresh the jobs list."
                    .to_owned()
            )
        );
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[1].0, "GET");
    }

    #[test]
    fn resume_visit_reread_unauthorized_stays_sign_in() {
        let stub = StubSeq::new(&[(200, r#"{"data":{"id":"job1","status":"in_visit","version":5},"context":{}}"#), (401, "{}")]);
        let err = run(seq_port(stub.clone()).resume_visit(
            "job1",
            4,
            "Access restored",
            "key-resume-reread-401",
        ))
        .expect_err("reread unauthorized after save must stay sign-in");
        assert_eq!(err, ServiceError::Unauthorized);
        assert_eq!(stub.calls().len(), 2);
    }

    #[test]
    fn resume_visit_reread_malformed_is_saved_but_unverified() {
        let stub = StubSeq::new(&[(200, r#"{"data":{"id":"job1","status":"in_visit","version":5},"context":{}}"#), (200, "{}")]);
        let err = run(seq_port(stub.clone()).resume_visit(
            "job1",
            4,
            "Access restored",
            "key-resume-reread-malformed",
        ))
        .expect_err("malformed reread after save must be saved but unverified");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the updated job could not be re-read. Refresh the jobs list."
                    .to_owned()
            )
        );
        assert_eq!(stub.calls().len(), 2);
    }

    #[test]
    fn visit_exception_reread_forbidden_is_saved_but_unverified() {
        let stub = StubSeq::new(&[
            (200, r#"{"data":{"id":"job1","status":"exception","version":5},"context":{}}"#),
            (
                403,
                r#"{"error":{"code":"FORBIDDEN","message":"Forbidden"}}"#,
            ),
        ]);
        let err = run(seq_port(stub.clone()).report_visit_exception(
            "job1",
            4,
            "No access to plant room",
            "key-exception-reread-403",
        ))
        .expect_err("reread forbidden after save must be saved but unverified");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the updated job could not be re-read. Refresh the jobs list."
                    .to_owned()
            )
        );
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[1].0, "GET");
    }

    #[test]
    fn visit_exception_reread_unauthorized_stays_sign_in() {
        let stub = StubSeq::new(&[(200, r#"{"data":{"id":"job1","status":"exception","version":5},"context":{}}"#), (401, "{}")]);
        let err = run(seq_port(stub.clone()).report_visit_exception(
            "job1",
            4,
            "No access to plant room",
            "key-exception-reread-401",
        ))
        .expect_err("reread unauthorized after save must stay sign-in");
        assert_eq!(err, ServiceError::Unauthorized);
        assert_eq!(stub.calls().len(), 2);
    }

    #[test]
    fn billing_release_reread_forbidden_is_saved_but_unverified() {
        let stub = StubSeq::new(&[
            (200, r#"{"data":{"id":"job1","status":"billed","version":6},"context":{}}"#),
            (
                403,
                r#"{"error":{"code":"FORBIDDEN","message":"Forbidden"}}"#,
            ),
        ]);
        let err = run(seq_port(stub.clone()).release_billing(
            "job1",
            5,
            "Evidence reviewed and priced",
            "key-billing-reread-403",
        ))
        .expect_err("reread forbidden after save must be saved but unverified");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the updated job could not be re-read. Refresh the jobs list."
                    .to_owned()
            )
        );
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[1].0, "GET");
    }

    #[test]
    fn billing_release_reread_unauthorized_stays_sign_in() {
        let stub = StubSeq::new(&[(200, r#"{"data":{"id":"job1","status":"billed","version":6},"context":{}}"#), (401, "{}")]);
        let err = run(seq_port(stub.clone()).release_billing(
            "job1",
            5,
            "Evidence reviewed and priced",
            "key-billing-reread-401",
        ))
        .expect_err("reread unauthorized after save must stay sign-in");
        assert_eq!(err, ServiceError::Unauthorized);
        assert_eq!(stub.calls().len(), 2);
    }

    #[test]
    fn cancel_visit_reread_forbidden_is_saved_but_unverified() {
        let stub = StubSeq::new(&[
            (200, r#"{"data":{"id":"job1","status":"cancelled","version":5},"context":{}}"#),
            (
                403,
                r#"{"error":{"code":"FORBIDDEN","message":"Forbidden"}}"#,
            ),
        ]);
        let err = run(seq_port(stub.clone()).cancel_visit(
            "job1",
            4,
            "Customer withdrew the visit",
            "key-cancel-reread-403",
        ))
        .expect_err("reread forbidden after save must be saved but unverified");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the updated job could not be re-read. Refresh the jobs list."
                    .to_owned()
            )
        );
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[1].0, "GET");
    }

    #[test]
    fn cancel_visit_reread_unauthorized_stays_sign_in() {
        let stub = StubSeq::new(&[(200, r#"{"data":{"id":"job1","status":"cancelled","version":5},"context":{}}"#), (401, "{}")]);
        let err = run(seq_port(stub.clone()).cancel_visit(
            "job1",
            4,
            "Customer withdrew the visit",
            "key-cancel-reread-401",
        ))
        .expect_err("reread unauthorized after save must stay sign-in");
        assert_eq!(err, ServiceError::Unauthorized);
        assert_eq!(stub.calls().len(), 2);
    }

    #[test]
    fn resume_visit_rejects_wrong_receipt_without_readback() {
        let stub = StubSeq::new(&[(
            200,
            r#"{"data":{"id":"job1","status":"exception","version":5},"context":{}}"#,
        )]);
        let err = run(seq_port(stub.clone()).resume_visit(
            "job1",
            4,
            "Access restored",
            "key-receipt-resume",
        ))
        .expect_err("wrong resume receipt must fail");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the job receipt could not be verified. Refresh the jobs list."
                    .to_owned()
            )
        );
        assert_eq!(stub.calls().len(), 1);
    }

    #[test]
    fn visit_exception_rejects_wrong_receipt_without_readback() {
        let stub = StubSeq::new(&[(
            200,
            r#"{"data":{"id":"job1","status":"in_visit","version":5},"context":{}}"#,
        )]);
        let err = run(seq_port(stub.clone()).report_visit_exception(
            "job1",
            4,
            "No access to plant room",
            "key-receipt-exception",
        ))
        .expect_err("wrong exception receipt must fail");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the job receipt could not be verified. Refresh the jobs list."
                    .to_owned()
            )
        );
        assert_eq!(stub.calls().len(), 1);
    }

    #[test]
    fn cancel_visit_rejects_wrong_receipt_without_readback() {
        let stub = StubSeq::new(&[(
            200,
            r#"{"data":{"id":"job1","status":"cancelled","version":6},"context":{}}"#,
        )]);
        let err = run(seq_port(stub.clone()).cancel_visit(
            "job1",
            4,
            "Customer withdrew the visit",
            "key-receipt-cancel",
        ))
        .expect_err("wrong cancel receipt must fail");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the job receipt could not be verified. Refresh the jobs list."
                    .to_owned()
            )
        );
        assert_eq!(stub.calls().len(), 1);
    }

    #[test]
    fn visit_recovery_event_requires_stored_actor_technician_schedule_reason_and_status() {
        let row = |actor: &str, action: &str, status: &str, technician: &str, reason: &str| {
            serde_json::json!({
                "id": "evt1",
                "version": 5,
                "action": action,
                "actor_id": actor,
                "reason": reason,
                "status": status,
                "technician_id": technician,
                "scheduled_at": 1700003600000_i64
            })
        };
        let resumed = vec![row("tech1", "resume", "in_visit", "tech1", "Access restored")];
        assert!(visit_recovery_event_ok(
            &resumed,
            5,
            "resume",
            "in_visit",
            "Access restored",
            Some("tech1"),
            "tech1",
            Some(1700003600000)
        ));
        assert!(visit_recovery_event_ok(
            &resumed,
            5,
            "resume",
            "in_visit",
            "Access restored",
            None,
            "tech1",
            Some(1700003600000)
        ));
        assert!(!visit_recovery_event_ok(
            &resumed,
            5,
            "resume",
            "in_visit",
            "Access restored",
            Some("tech2"),
            "tech1",
            Some(1700003600000)
        ));
        assert!(!visit_recovery_event_ok(
            &resumed,
            5,
            "resume",
            "in_visit",
            "Access restored",
            Some("tech1"),
            "tech2",
            Some(1700003600000)
        ));
        assert!(!visit_recovery_event_ok(
            &resumed,
            5,
            "resume",
            "in_visit",
            "Access restored",
            Some("tech1"),
            "tech1",
            Some(1700003600001)
        ));
        assert!(!visit_recovery_event_ok(
            &resumed,
            5,
            "resume",
            "in_visit",
            "Access restored",
            Some("tech1"),
            "tech1",
            None
        ));
        assert!(!visit_recovery_event_ok(
            &resumed,
            4,
            "resume",
            "in_visit",
            "Access restored",
            Some("tech1"),
            "tech1",
            Some(1700003600000)
        ));
        assert!(!visit_recovery_event_ok(
            &resumed,
            5,
            "resume",
            "in_visit",
            "Other reason",
            Some("tech1"),
            "tech1",
            Some(1700003600000)
        ));
        assert!(!visit_recovery_event_ok(
            &[row("", "resume", "in_visit", "tech1", "Access restored")],
            5,
            "resume",
            "in_visit",
            "Access restored",
            None,
            "tech1",
            Some(1700003600000)
        ));
        assert!(!visit_recovery_event_ok(
            &[row("tech1", "resume", "exception", "tech1", "Access restored")],
            5,
            "resume",
            "in_visit",
            "Access restored",
            None,
            "tech1",
            Some(1700003600000)
        ));
        assert!(!visit_recovery_event_ok(
            &resumed,
            5,
            "cancel",
            "cancelled",
            "Access restored",
            Some("tech1"),
            "tech1",
            Some(1700003600000)
        ));
        assert!(!visit_recovery_event_ok(
            &[],
            5,
            "resume",
            "in_visit",
            "Access restored",
            Some("tech1"),
            "tech1",
            Some(1700003600000)
        ));
    }

    #[test]
    fn resume_visit_posts_then_rereads_with_stored_event() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"in_visit","version":5},"context":{}}"#,
            ),
            (
                200,
                r#"{"data":{"order":{"id":"job1","version":5,"status":"in_visit","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[{"id":"evt1","version":5,"action":"resume","actor_id":"tech1","reason":"Access restored","status":"in_visit","technician_id":"tech1","scheduled_at":1700003600000}],"canEditVisitFiles":false,"billing":null},"context":{"companyId":"co1"}}"#,
            ),
        ]);
        let job = run(
            seq_port(stub.clone())
                .with_context_user("tech1")
                .resume_visit("job1", 4, "Access restored", "key-resume-event-1"),
        )
        .expect("job");
        assert_eq!(job.status, "in_visit");
        assert_eq!(job.version, 5);
        assert_eq!(stub.calls().len(), 2);
    }

    #[test]
    fn resume_visit_unverified_when_stored_actor_differs() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"in_visit","version":5},"context":{}}"#,
            ),
            (
                200,
                r#"{"data":{"order":{"id":"job1","version":5,"status":"in_visit","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[{"id":"evt1","version":5,"action":"resume","actor_id":"tech2","reason":"Access restored","status":"in_visit","technician_id":"tech1","scheduled_at":1700003600000}],"canEditVisitFiles":false,"billing":null},"context":{"companyId":"co1"}}"#,
            ),
        ]);
        let err = run(
            seq_port(stub.clone())
                .with_context_user("tech1")
                .resume_visit("job1", 4, "Access restored", "key-resume-actor-1"),
        )
        .expect_err("stored actor mismatch must fail closed");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the updated job could not be re-read. Refresh the jobs list."
                    .to_owned()
            )
        );
        assert_eq!(stub.calls().len(), 2);
    }

    #[test]
    fn exception_action_wrong_status_reread_is_saved_but_unverified() {
        let stub = Stub::new(200, exception_body_text());
        let err = run(port(stub).exception_action(
            "exc1",
            ExceptionAction::Start,
            3,
            None,
            None,
            None,
            "Begin work",
            "key-stale-3",
        ))
        .expect_err("wrong status must fail");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the updated exception could not be re-read. Refresh the exceptions list."
                    .to_owned()
            )
        );
    }

    #[test]
    fn conflict_carries_error_code() {
        let stub = Stub::new(
            409,
            r#"{"error":{"code":"FIELD_SERVICE_STATE_CHANGED","message":"Refresh the service order before continuing."}}"#,
        );
        let err = run(port(stub).visit_action(
            "job1",
            DispatchAction::Dispatch,
            3,
            None,
            None,
            "Ready now",
            "key-code-1",
        ))
        .expect_err("conflict");
        assert_eq!(
            err,
            ServiceError::Conflict(
                "Refresh the service order before continuing.".to_owned(),
                Some("FIELD_SERVICE_STATE_CHANGED".to_owned())
            )
        );
    }

    #[test]
    fn stock_of_requires_exact_typed_fields() {
        let good = serde_json::json!({
            "warehouse_id": "wh1",
            "warehouse_name": "Main",
            "product_id": "p1",
            "sku": "VLV-1",
            "product_name": "Valve",
            "unit": "pcs",
            "tracking_mode": "none",
            "available_milli": 2500
        });
        assert!(stock_of(&good).is_some());
        let partial = serde_json::json!({
            "warehouse_id": "wh1",
            "product_name": "Valve",
            "available_milli": 2500
        });
        assert!(stock_of(&partial).is_none());
        let mut extra = good.clone();
        extra["id"] = serde_json::json!("stock1");
        assert!(stock_of(&extra).is_none());
        let mut negative = good.clone();
        negative["available_milli"] = serde_json::json!(-1);
        assert!(stock_of(&negative).is_none());
        let mut blank_tracking = good.clone();
        blank_tracking["tracking_mode"] = serde_json::json!("");
        assert!(stock_of(&blank_tracking).is_none());
    }

    #[test]
    fn job_detail_partial_stock_row_fails_whole_read() {
        let partial = serde_json::json!({
            "order": {"id": "job1", "version": 4, "status": "in_visit", "technician_id": "tech1", "issue": "Compressor fault", "site": "Plant 2", "scheduled_at": 1700003600000i64, "exception_reason": null},
            "spares": {"stock": [{"warehouse_id": "wh1", "available_milli": 2500}], "lots": []},
            "parts": [], "consumptions": [], "history": [],
            "canEditVisitFiles": false, "billing": null
        });
        let err = job_detail_of(&partial, "job1", false).expect_err("partial stock must fail");
        assert_eq!(
            err,
            ServiceError::Unavailable("malformed stock row".to_owned())
        );
        let full = serde_json::json!({
            "order": {"id": "job1", "version": 4, "status": "in_visit", "technician_id": "tech1", "issue": "Compressor fault", "site": "Plant 2", "scheduled_at": 1700003600000i64, "exception_reason": null},
            "spares": {"stock": [{"warehouse_id": "wh1", "warehouse_name": "Main", "product_id": "p1", "sku": "VLV-1", "product_name": "Valve", "unit": "pcs", "tracking_mode": "none", "available_milli": 2500}], "lots": []},
            "parts": [], "consumptions": [], "history": [],
            "canEditVisitFiles": false, "billing": null
        });
        let detail = job_detail_of(&full, "job1", false).expect("full stock row");
        assert_eq!(detail.stock.len(), 1);
    }

    #[test]
    fn finance_read_comes_from_context_permissions_only() {
        assert!(finance_read_of(
            r#"{"data":{},"context":{"permissions":["records.read","finance.read"]}}"#
        ));
        assert!(!finance_read_of(
            r#"{"data":{},"context":{"permissions":["records.read"]}}"#
        ));
        assert!(!finance_read_of(r#"{"data":{},"context":{}}"#));
        assert!(!finance_read_of(r#"{"data":{}}"#));
        assert!(!finance_read_of("not json"));
    }

    #[test]
    fn job_detail_strips_finance_links_without_finance_read() {
        let data = serde_json::json!({
            "order": {"id": "job1", "version": 4, "status": "in_visit", "technician_id": "tech1", "issue": "Compressor fault", "site": "Plant 2", "scheduled_at": 1700003600000i64, "exception_reason": null},
            "spares": {"stock": [], "lots": []},
            "parts": [],
            "consumptions": [{"id": "cons1", "product_name": "Gasket", "quantity_milli": 2000, "currency": "THB", "value_minor": 1250, "journal_status": "posted", "journal_id": "jrnl-1"}],
            "history": [],
            "canEditVisitFiles": false, "billing": {"id": "bill1", "currency": "THB", "amount_minor": 1500, "status": "released", "invoice_id": "inv-1"}
        });
        let denied = job_detail_of(&data, "job1", false).expect("denied detail");
        assert!(denied.consumptions[0].get("journal_id").is_none());
        let denied_billing = denied.billing.expect("denied billing");
        assert!(denied_billing.get("invoice_id").is_none());
        let allowed = job_detail_of(&data, "job1", true).expect("allowed detail");
        assert_eq!(allowed.consumptions[0]["journal_id"], "jrnl-1");
        let allowed_billing = allowed.billing.expect("allowed billing");
        assert_eq!(allowed_billing["invoice_id"], "inv-1");
    }

    #[test]
    fn detail_row_parsers_are_strict_and_build_finance_hrefs() {
        let part = part_row_of(&serde_json::json!({
            "sku": "VLV-1", "quantity_milli": 2000, "consumed_milli": 500, "released_milli": 250
        }))
        .expect("part row");
        assert_eq!(part.sku, "VLV-1");
        assert!(part_row_of(&serde_json::json!({
            "sku": "VLV-1", "quantity_milli": 1000, "consumed_milli": 900, "released_milli": 200
        }))
        .is_none());
        assert!(part_row_of(&serde_json::json!({
            "sku": "", "quantity_milli": 1000, "consumed_milli": 0, "released_milli": 0
        }))
        .is_none());
        let cost = consumption_of(&serde_json::json!({
            "product_name": "Gasket", "quantity_milli": 2000, "currency": "THB",
            "value_minor": 1250, "journal_status": "posted", "journal_id": "jrnl 1"
        }))
        .expect("consumption row");
        assert_eq!(cost.journal_href.as_deref(), Some("/finance/journals/jrnl%201"));
        let blind = consumption_of(&serde_json::json!({
            "product_name": "Gasket", "quantity_milli": 2000, "currency": "THB",
            "value_minor": 1250, "journal_status": "posted", "journal_id": null
        }))
        .expect("consumption without journal link");
        assert_eq!(blind.journal_href, None);
        assert!(consumption_of(&serde_json::json!({
            "product_name": "Gasket", "quantity_milli": 2000, "currency": "THB",
            "value_minor": 1250, "journal_status": "posted", "journal_id": "../jrnl"
        }))
        .is_none());
        let billing = billing_of(&serde_json::json!({
            "currency": "THB", "amount_minor": 1500, "status": "released", "invoice_id": "inv-1"
        }))
        .expect("billing row");
        assert_eq!(billing.invoice_href.as_deref(), Some("/finance/invoices/inv-1"));
        assert!(billing_of(&serde_json::json!({
            "currency": "THB", "amount_minor": -1, "status": "released", "invoice_id": "inv-1"
        }))
        .is_none());
        let entry = history_entry_of(&serde_json::json!({
            "version": 3, "action": "schedule", "reason": "Booked"
        }))
        .expect("history entry");
        assert_eq!(entry.action, "schedule");
        assert!(history_entry_of(&serde_json::json!({
            "version": 0, "action": "schedule", "reason": "Booked"
        }))
        .is_none());
    }

    #[test]
    fn initial_count_action_body_rejects_duplicate_attachments() {
        let err = initial_count_action_body(
            InitialCountAction::Submit,
            1,
            None,
            &["set-1".to_owned(), " set-1 ".to_owned()],
        )
        .expect_err("duplicates must fail");
        assert_eq!(
            err,
            ServiceError::Invalid("Attach each evidence set only once.".to_owned())
        );
        assert!(initial_count_action_body(
            InitialCountAction::Submit,
            1,
            None,
            &["set-1".to_owned(), "set-2".to_owned()],
        )
        .is_ok());
    }

    fn count_update_workspace_text(
        status: &str,
        version: i64,
        quantity: &str,
        reason: &str,
    ) -> String {
        let raw = r#"{"data":{"companyId":"co1","available":true,"currency":null,"documentCurrency":"THB","contextKey":null,"unavailableReason":null,"canPrepare":false,"canCreateWarehouse":false,"canCreateProduct":false,"selection":{"warehouseId":null,"productId":null,"countDate":null},"readiness":{"schemaAvailable":true,"postingConfigured":true,"varianceAccountAvailable":true,"postingPeriodAvailable":true},"branches":[],"warehouses":[],"products":[],"record":{"sourceKind":"service-initial-physical-stock-count","id":"count-1","number":"CNT-1","status":"__STATUS__","version":__VERSION__,"countDate":"2026-01-15","reason":"__REASON__","warehouseId":"wh1","warehouseName":"Main","productId":"p1","sku":"VLV-1","productName":"Valve","unit":"pcs","trackingMode":"none","countedQuantity":"__QTY__","countedValue":"35.00","unitCost":"10.00","lots":[],"journalId":null,"canSubmit":true,"canApprove":false,"canPost":false,"canReject":false,"canCancel":true,"decisions":[]}},"context":{}}"#;
        raw.replace("__STATUS__", status)
            .replace("__VERSION__", &version.to_string())
            .replace("__REASON__", reason)
            .replace("__QTY__", quantity)
    }

    #[test]
    fn initial_count_update_body_shapes_and_gaps() {
        let (body, warehouse, product, date, reason) = initial_count_update_body(
            2,
            " wh1 ",
            " p1 ",
            "2026-01-15",
            "  Corrected count evidence  ",
            "3.5",
            Some("10.00"),
            &[],
        )
        .expect("update body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(
            value,
            serde_json::json!({
                "warehouseId": "wh1",
                "countDate": "2026-01-15",
                "reason": "Corrected count evidence",
                "expectedVersion": 2,
                "lines": [{"productId": "p1", "countedQuantity": "3.5", "allocations": [], "unitCost": "10.00"}]
            })
        );
        assert_eq!(
            (warehouse.as_str(), product.as_str(), date.as_str(), reason.as_str()),
            ("wh1", "p1", "2026-01-15", "Corrected count evidence")
        );
        let allocation = InitialCountAllocation {
            lot_id: None,
            lot_code: Some(" Lot A ".to_owned()),
            serial_number: None,
            manufactured_date: Some("2026-01-01".to_owned()),
            expiry_date: None,
            counted_quantity: "3.500".to_owned(),
            unit_cost: Some("10.00".to_owned()),
        };
        let mut with_lot_id = allocation.clone();
        with_lot_id.lot_id = Some("lot-1".to_owned());
        with_lot_id.counted_quantity = "1".to_owned();
        let (body, ..) = initial_count_update_body(
            1,
            "wh1",
            "p1",
            "2026-01-15",
            "Corrected count evidence",
            "3.500",
            None,
            &[allocation],
        )
        .expect("lot update body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["lines"][0]["allocations"][0]["lotCode"], "Lot A");
        assert_eq!(value["lines"][0]["allocations"][0]["manufacturedDate"], "2026-01-01");
        assert!(value["lines"][0].get("unitCost").is_none());
        for (version, warehouse, product, date, reason, quantity, cost, rows) in [
            (0, "wh1", "p1", "2026-01-15", "Corrected count evidence", "1", Some("1.00"), vec![]),
            (1, "  ", "p1", "2026-01-15", "Corrected count evidence", "1", Some("1.00"), vec![]),
            (1, "wh1", "", "2026-01-15", "Corrected count evidence", "1", Some("1.00"), vec![]),
            (1, "wh1", "p1", "2026-02-30", "Corrected count evidence", "1", Some("1.00"), vec![]),
            (1, "wh1", "p1", "2026-01-15", "four", "1", Some("1.00"), vec![]),
            (1, "wh1", "p1", "2026-01-15", "Corrected count evidence", "1.2345", Some("1.00"), vec![]),
            (1, "wh1", "p1", "2026-01-15", "Corrected count evidence", "1", Some("1.234"), vec![]),
            (1, "wh1", "p1", "2026-01-15", "Corrected count evidence", "1", None, vec![with_lot_id.clone()]),
        ] {
            let err = initial_count_update_body(
                version,
                warehouse,
                product,
                date,
                reason,
                quantity,
                cost,
                &rows,
            )
            .expect_err("update gap");
            assert!(matches!(err, ServiceError::Invalid(_)), "{err:?}");
        }
    }

    #[test]
    fn initial_count_update_posts_verifies_and_reads_back() {
        let saved = count_update_workspace_text(
            "draft",
            3,
            "3.500",
            "Corrected count evidence",
        );
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"count-1","status":"draft","version":3},"context":{}}"#,
            ),
            (200, saved.as_str()),
        ]);
        let receipt = run(seq_port(stub.clone()).update_initial_count(
            "count-1",
            2,
            "wh1",
            "p1",
            "2026-01-15",
            "Corrected count evidence",
            "3.5",
            Some("10.00"),
            &[],
            "k1",
        ))
        .expect("count updated");
        assert_eq!(receipt.id, "count-1");
        assert_eq!(receipt.status, "draft");
        assert_eq!(receipt.version, 3);
        assert_eq!(receipt.journal_id, None);
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0]
            .1
            .ends_with("/field-service/initial-physical-stock/count-1/update"));
        assert!(calls[0]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "k1"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["warehouseId"], "wh1");
        assert_eq!(sent["expectedVersion"], 2);
        assert_eq!(sent["lines"][0]["productId"], "p1");
        assert_eq!(calls[1].0, "GET");
        assert!(calls[1]
            .1
            .ends_with("/field-service/initial-physical-stock/count-1"));
    }

    #[test]
    fn initial_count_update_rejects_mismatch_conflict_and_local_gaps() {
        let wrong = StubSeq::new(&[(
            200,
            r#"{"data":{"id":"count-1","status":"draft","version":9},"context":{}}"#,
        )]);
        let err = run(seq_port(wrong.clone()).update_initial_count(
            "count-1",
            2,
            "wh1",
            "p1",
            "2026-01-15",
            "Corrected count evidence",
            "3.5",
            Some("10.00"),
            &[],
            "k1",
        ))
        .expect_err("receipt mismatch");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        assert_eq!(wrong.calls().len(), 1);

        let stale = count_update_workspace_text("draft", 2, "3.500", "First count evidence");
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"count-1","status":"draft","version":3},"context":{}}"#,
            ),
            (200, stale.as_str()),
        ]);
        let err = run(seq_port(stub.clone()).update_initial_count(
            "count-1",
            2,
            "wh1",
            "p1",
            "2026-01-15",
            "Corrected count evidence",
            "3.5",
            Some("10.00"),
            &[],
            "k1",
        ))
        .expect_err("readback mismatch");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        assert_eq!(stub.calls().len(), 2);

        let conflict = Stub::new(
            409,
            r#"{"error":{"code":"CONFLICT","message":"The count changed. Refresh and review again."}}"#,
        );
        let err = run(port(conflict.clone()).update_initial_count(
            "count-1",
            2,
            "wh1",
            "p1",
            "2026-01-15",
            "Corrected count evidence",
            "3.5",
            Some("10.00"),
            &[],
            "k1",
        ))
        .expect_err("conflict");
        assert!(matches!(err, ServiceError::Conflict(..)));
        assert_eq!(conflict.calls().len(), 1);

        let denied = Stub::new(
            403,
            r#"{"error":{"code":"COUNT_LOCKED","message":"Only the preparer can edit a draft or returned count."}}"#,
        );
        let err = run(port(denied.clone()).update_initial_count(
            "count-1",
            2,
            "wh1",
            "p1",
            "2026-01-15",
            "Corrected count evidence",
            "3.5",
            Some("10.00"),
            &[],
            "k1",
        ))
        .expect_err("denied");
        assert!(matches!(err, ServiceError::Forbidden));
        assert_eq!(denied.calls().len(), 1);

        let quiet = Stub::new(200, "{}");
        for (id, version, key) in [
            ("count-1", 0, "k1"),
            ("count-1", 2, "  "),
            ("", 2, "k1"),
        ] {
            let err = run(port(quiet.clone()).update_initial_count(
                id,
                version,
                "wh1",
                "p1",
                "2026-01-15",
                "Corrected count evidence",
                "3.5",
                Some("10.00"),
                &[],
                key,
            ))
            .expect_err("local validation");
            assert!(matches!(err, ServiceError::Invalid(_)), "{err:?}");
        }
        assert_eq!(quiet.calls().len(), 0);
    }

    #[derive(Clone)]
    struct StubSeq {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        replies: Arc<Mutex<std::collections::VecDeque<(u16, String)>>>,
    }

    impl StubSeq {
        fn new(replies: &[(u16, &str)]) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                replies: Arc::new(Mutex::new(
                    replies
                        .iter()
                        .map(|(status, body)| (*status, (*body).to_owned()))
                        .collect(),
                )),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }

        fn next(&self) -> TransportResponse {
            let found = self
                .replies
                .lock()
                .expect("reply lock")
                .pop_front()
                .unwrap_or((500, "{}".to_owned()));
            TransportResponse {
                status: found.0,
                body: found.1,
            }
        }
    }

    impl Transport for StubSeq {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                String::new(),
            ));
            Ok(self.next())
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "POST".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            Ok(self.next())
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "PATCH".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            Ok(self.next())
        }
    }

    fn seq_port(stub: StubSeq) -> HttpServicePort<StubSeq> {
        HttpServicePort::new("http://127.0.0.1:4100", "acme", vec![], stub)
    }

    fn open_detail_text() -> &'static str {
        r#"{"data":{"row":{"id":"operations-exception-k1","title":"Site locked","issue":"Gate locked on arrival","status":"open","priority":"high","area":"field","source_id":"job1","version":1,"owner_id":"user1","policy_id":"pol1"},"history":[],"source":{"kind":"field_service_order","id":"job1","title":"Compressor fault","status":"open","version":3},"canWrite":true,"canReview":false,"actorId":"user1"}}"#
    }

    #[test]
    fn open_context_parses_published_policies_people_and_can_write() {
        let stub = Stub::new(
            200,
            r#"{"data":{"exceptions":[],"policies":[{"id":"pol1","name":"Field response","area":"field","version":2,"status":"published","source_kinds_json":"[\"field_service_order\"]"},{"id":"pol2","name":"Draft rule","area":"field","version":1,"status":"draft","source_kinds_json":"[\"field_service_order\"]"}],"people":[{"id":"user1","name":"User One"}],"actorId":"user1","canWrite":true,"canReview":false,"summary":{},"work":[]}}"#,
        );
        let ctx = run(port(stub).open_context()).expect("context");
        assert!(ctx.can_write);
        assert_eq!(ctx.policies.len(), 1);
        assert_eq!(ctx.policies[0].id, "pol1");
        assert_eq!(ctx.policies[0].name, "Field response");
        assert_eq!(ctx.policies[0].area, "field");
        assert_eq!(ctx.policies[0].version, 2);
        assert_eq!(ctx.people.len(), 1);
        assert_eq!(ctx.people[0].id, "user1");
    }

    #[test]
    fn open_context_malformed_published_policy_fails_closed() {
        let stub = Stub::new(
            200,
            r#"{"data":{"exceptions":[],"policies":[{"id":"pol1","name":"Field response","area":"field","status":"published","source_kinds_json":"[\"field_service_order\"]"}],"people":[],"canWrite":true}}"#,
        );
        let err = run(port(stub).open_context()).expect_err("malformed");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        let stub = Stub::new(
            200,
            r#"{"data":{"exceptions":[],"policies":[{"id":"pol1","name":"Field response","area":"field","version":1,"status":"published","source_kinds_json":"not json"}],"people":[],"canWrite":true}}"#,
        );
        let err = run(port(stub).open_context()).expect_err("malformed kinds");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn open_exception_posts_root_then_rereads() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"operations-exception-k1","status":"open","version":1}}"#,
            ),
            (200, open_detail_text()),
        ]);
        let exc = run(seq_port(stub.clone()).open_exception(
            "job1",
            3,
            "pol1",
            2,
            "Site locked",
            "Gate locked on arrival",
            "high",
            "user1",
            "k1",
        ))
        .expect("exception");
        assert_eq!(exc.id, "operations-exception-k1");
        assert_eq!(exc.status, "open");
        assert_eq!(exc.version, 1);
        assert_eq!(exc.source_id, "job1");
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/operations"
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "k1"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["entity"], "exception");
        assert!(sent.get("id").is_none());
        assert_eq!(sent["source"]["kind"], "field_service_order");
        assert_eq!(sent["source"]["id"], "job1");
        assert_eq!(sent["source"]["version"], 3);
        assert_eq!(sent["policyId"], "pol1");
        assert_eq!(sent["policyVersion"], 2);
        assert_eq!(sent["title"], "Site locked");
        assert_eq!(sent["issue"], "Gate locked on arrival");
        assert_eq!(sent["priority"], "high");
        assert_eq!(sent["ownerId"], "user1");
        assert_eq!(calls[1].0, "GET");
        assert!(calls[1]
            .1
            .ends_with("/field-service/operations/operations-exception-k1"));
    }

    #[test]
    fn open_exception_conflict_maps() {
        let stub = Stub::new(
            409,
            r#"{"error":{"code":"OPERATIONS_POLICY_UNAVAILABLE","message":"Choose a published policy that permits this source kind."}}"#,
        );
        let err = run(port(stub).open_exception(
            "job1",
            3,
            "pol1",
            2,
            "Site locked",
            "Gate locked on arrival",
            "high",
            "user1",
            "k2",
        ))
        .expect_err("conflict");
        assert!(matches!(err, ServiceError::Conflict(..)));
    }

    #[test]
    fn open_exception_local_validation_skips_network() {
        let stub = Stub::new(200, "{}");
        let err = run(port(stub.clone()).open_exception(
            "job1",
            3,
            "pol1",
            2,
            "no",
            "Gate locked on arrival",
            "high",
            "user1",
            "k3",
        ))
        .expect_err("invalid title");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
        let stub = Stub::new(200, "{}");
        let err = run(port(stub.clone()).open_exception(
            "job1",
            0,
            "pol1",
            2,
            "Site locked",
            "Gate locked on arrival",
            "high",
            "user1",
            "k4",
        ))
        .expect_err("invalid version");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
    }

    #[test]
    fn open_exception_rejects_foreign_source() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"operations-exception-k1","status":"open","version":1}}"#,
            ),
            (
                200,
                r#"{"data":{"row":{"id":"operations-exception-k1","title":"Site locked","issue":"Gate locked","status":"open","priority":"high","area":"field","source_id":"job9","version":1,"owner_id":"user1","policy_id":"pol1"},"history":[],"source":{"kind":"field_service_order","id":"job9","title":"Other fault","status":"open","version":1},"canWrite":true,"canReview":false}}"#,
            ),
        ]);
        let err = run(seq_port(stub).open_exception(
            "job1",
            3,
            "pol1",
            2,
            "Site locked",
            "Gate locked on arrival",
            "high",
            "user1",
            "k5",
        ))
        .expect_err("foreign source");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn open_exception_rejects_receipt_id_not_bound_to_key() {
        let stub = Stub::new(
            200,
            r#"{"data":{"id":"operations-exception-other","status":"open","version":1}}"#,
        );
        let err = run(port(stub.clone()).open_exception(
            "job1",
            3,
            "pol1",
            2,
            "Site locked",
            "Gate locked on arrival",
            "high",
            "user1",
            "k9",
        ))
        .expect_err("unbound receipt id");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        assert_eq!(stub.calls().len(), 1);
    }

    #[test]
    fn open_exception_rejects_reread_title_mismatch() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"operations-exception-k1","status":"open","version":1}}"#,
            ),
            (
                200,
                r#"{"data":{"row":{"id":"operations-exception-k1","title":"Other title","issue":"Gate locked on arrival","status":"open","priority":"high","area":"field","source_id":"job1","version":1,"owner_id":"user1","policy_id":"pol1"},"history":[],"source":{"kind":"field_service_order","id":"job1","title":"Compressor fault","status":"open","version":3},"canWrite":true,"canReview":false}}"#,
            ),
        ]);
        let err = run(seq_port(stub).open_exception(
            "job1",
            3,
            "pol1",
            2,
            "Site locked",
            "Gate locked on arrival",
            "high",
            "user1",
            "k1",
        ))
        .expect_err("mismatched reread title");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn open_exception_rejects_reread_policy_and_owner_mismatch() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"operations-exception-k1","status":"open","version":1}}"#,
            ),
            (
                200,
                r#"{"data":{"row":{"id":"operations-exception-k1","title":"Site locked","issue":"Gate locked on arrival","status":"open","priority":"high","area":"field","source_id":"job1","version":1,"owner_id":"user9","policy_id":"pol9"},"history":[],"source":{"kind":"field_service_order","id":"job1","title":"Compressor fault","status":"open","version":3},"canWrite":true,"canReview":false}}"#,
            ),
        ]);
        let err = run(seq_port(stub).open_exception(
            "job1",
            3,
            "pol1",
            2,
            "Site locked",
            "Gate locked on arrival",
            "high",
            "user1",
            "k1",
        ))
        .expect_err("mismatched reread policy owner");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    fn reserve_detail_text(version: i64, can_use_parts: bool) -> String {
        format!(
            r#"{{"data":{{"order":{{"id":"job1","version":{version},"status":"open","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null,"can_work":1,"can_release_billing":0}},"spares":{{"stock":[],"lots":[]}},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"canUseParts":{can_use_parts},"billing":null}},"context":{{}}}}"#
        )
    }

    #[test]
    fn reserve_body_field_shapes() {
        let body = reserve_body(
            "job1",
            3,
            " wh1 ",
            " p1 ",
            2500,
            1_800_000_000_000,
            "  Needed for repair  ",
        )
        .expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["id"], "job1");
        assert_eq!(value["action"], "reserve-part");
        assert_eq!(value["expectedVersion"], 3);
        assert_eq!(value["warehouseId"], "wh1");
        assert_eq!(value["productId"], "p1");
        assert_eq!(value["quantityMilli"], 2500);
        assert_eq!(value["expiresAt"], 1_800_000_000_000_i64);
        assert_eq!(value["reason"], "Needed for repair");
        assert_eq!(value.as_object().map(|object| object.len()), Some(8));
    }

    #[test]
    fn reserve_body_rejects_local_gaps() {
        assert!(matches!(
            reserve_body("", 1, "wh1", "p1", 1000, 10, "Needed"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            reserve_body("job1", 0, "wh1", "p1", 1000, 10, "Needed"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            reserve_body("job1", 1, "  ", "p1", 1000, 10, "Needed"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            reserve_body("job1", 1, "wh1", "", 1000, 10, "Needed"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            reserve_body("job1", 1, "wh1", "p1", 0, 10, "Needed"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            reserve_body("job1", 1, "wh1", "p1", 1000, 0, "Needed"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            reserve_body("job1", 1, "wh1", "p1", 1000, 10, "no"),
            Err(ServiceError::Invalid(_))
        ));
    }

    #[test]
    fn reservation_of_requires_exact_eight_fields() {
        let row: Value = serde_json::from_str(
            r#"{"id":"field-part-k1","orderId":"job1","warehouseId":"wh1","productId":"p1","quantityMilli":2500,"consumedMilli":0,"releasedMilli":500,"expiresAt":1800000000000}"#,
        )
        .expect("json");
        let found = reservation_of(&row).expect("reservation");
        assert_eq!(found.id, "field-part-k1");
        assert_eq!(found.quantity_milli, 2500);
        let extra: Value = serde_json::from_str(
            r#"{"id":"field-part-k1","orderId":"job1","warehouseId":"wh1","productId":"p1","quantityMilli":2500,"consumedMilli":0,"releasedMilli":0,"expiresAt":1800000000000,"extra":1}"#,
        )
        .expect("json");
        assert!(reservation_of(&extra).is_none());
        let over: Value = serde_json::from_str(
            r#"{"id":"field-part-k1","orderId":"job1","warehouseId":"wh1","productId":"p1","quantityMilli":100,"consumedMilli":60,"releasedMilli":50,"expiresAt":1800000000000}"#,
        )
        .expect("json");
        assert!(reservation_of(&over).is_none());
    }

    #[test]
    fn reserve_part_posts_verifies_receipt_and_reads_back() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"open","version":4},"context":{}}"#,
            ),
            (
                200,
                r#"{"id":"field-part-k1","orderId":"job1","warehouseId":"wh1","productId":"p1","quantityMilli":2500,"consumedMilli":0,"releasedMilli":0,"expiresAt":1800000000000}"#,
            ),
            (200, &reserve_detail_text(4, true)),
        ]);
        let reservation = run(seq_port(stub.clone()).reserve_part(
            "job1",
            3,
            "wh1",
            "p1",
            2500,
            1_800_000_000_000,
            "Needed for repair",
            "k1",
        ))
        .expect("reservation");
        assert_eq!(reservation.id, "field-part-k1");
        assert_eq!(reservation.order_id, "job1");
        assert_eq!(reservation.quantity_milli, 2500);
        let calls = stub.calls();
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "reserve-part");
        assert_eq!(sent["quantityMilli"], 2500);
        assert_eq!(
            calls[1].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/job1/parts-reservations/field-part-k1"
        );
        assert_eq!(
            calls[2].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/orders/job1/detail"
        );
    }

    #[test]
    fn reserve_part_rejects_receipt_mismatch_without_readback() {
        let stub = StubSeq::new(&[(
            200,
            r#"{"data":{"id":"job1","status":"open","version":9},"context":{}}"#,
        )]);
        let err = run(seq_port(stub.clone()).reserve_part(
            "job1",
            3,
            "wh1",
            "p1",
            2500,
            1_800_000_000_000,
            "Needed for repair",
            "k1",
        ))
        .expect_err("receipt mismatch");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        assert_eq!(stub.calls().len(), 1);
    }

    #[test]
    fn reserve_part_rejects_readback_mismatch() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"open","version":4},"context":{}}"#,
            ),
            (
                200,
                r#"{"id":"field-part-k1","orderId":"job1","warehouseId":"wh1","productId":"p9","quantityMilli":2500,"consumedMilli":0,"releasedMilli":0,"expiresAt":1800000000000}"#,
            ),
        ]);
        let err = run(seq_port(stub).reserve_part(
            "job1",
            3,
            "wh1",
            "p1",
            2500,
            1_800_000_000_000,
            "Needed for repair",
            "k1",
        ))
        .expect_err("readback mismatch");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn reserve_part_rejects_detail_version_mismatch() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"open","version":4},"context":{}}"#,
            ),
            (
                200,
                r#"{"id":"field-part-k1","orderId":"job1","warehouseId":"wh1","productId":"p1","quantityMilli":2500,"consumedMilli":0,"releasedMilli":0,"expiresAt":1800000000000}"#,
            ),
            (200, &reserve_detail_text(3, true)),
        ]);
        let err = run(seq_port(stub).reserve_part(
            "job1",
            3,
            "wh1",
            "p1",
            2500,
            1_800_000_000_000,
            "Needed for repair",
            "k1",
        ))
        .expect_err("detail mismatch");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    fn issue_readback_text(consumption_id: &str, consumed_milli: i64) -> String {
        format!(
            r#"{{"context":{{"companyId":"company1"}},"order":{{"id":"job1","status":"in_visit","version":5}},"receipt":{{"id":"job1","status":"in_visit","version":5}},"event":{{"version":5,"actorId":"tech1","reason":"Fitted valve","status":"in_visit","reservationId":"res1","consumptionId":"{consumption_id}","journalId":"journal-1","quantityMilli":1000,"costMinor":500}},"reservation":{{"id":"res1","orderId":"job1","warehouseId":"wh1","productId":"p1","quantityMilli":2500,"consumedMilli":{consumed_milli},"releasedMilli":0,"expiresAt":1800000000000}},"stock":{{"warehouseId":"wh1","productId":"p1","quantityMilli":9000,"version":3}}}}"#
        )
    }

    fn issue_lot(lot_id: &str, quantity_milli: i64, balance_version: i64) -> IssueAllocation {
        IssueAllocation {
            lot_id: lot_id.to_owned(),
            quantity_milli,
            balance_version,
        }
    }

    #[test]
    fn issue_body_field_shapes() {
        let allocations = vec![issue_lot(" lot1 ", 600, 2), issue_lot("lot2", 400, 1)];
        let body = issue_body(
            "job1",
            4,
            " res1 ",
            1000,
            Some("2026-01-15"),
            &allocations,
            "  Fitted valve  ",
        )
        .expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["id"], "job1");
        assert_eq!(value["action"], "issue-part");
        assert_eq!(value["expectedVersion"], 4);
        assert_eq!(value["reservationId"], "res1");
        assert_eq!(value["quantityMilli"], 1000);
        assert_eq!(value["entryDate"], "2026-01-15");
        assert_eq!(value["allocations"][0]["lotId"], "lot1");
        assert_eq!(value["allocations"][0]["quantityMilli"], 600);
        assert_eq!(value["allocations"][0]["balanceVersion"], 2);
        assert_eq!(value["allocations"][1]["lotId"], "lot2");
        assert_eq!(value["reason"], "Fitted valve");
        assert_eq!(value.as_object().map(|object| object.len()), Some(8));
        let plain =
            issue_body("job1", 4, "res1", 1000, None, &[], "Fitted valve").expect("body");
        let value: Value = serde_json::from_str(&plain).expect("json");
        assert_eq!(value["allocations"], serde_json::json!([]));
        assert!(value.get("entryDate").is_none());
        assert_eq!(value.as_object().map(|object| object.len()), Some(7));
    }

    #[test]
    fn issue_body_rejects_local_gaps() {
        let good = vec![issue_lot("lot1", 1000, 1)];
        for body in [
            issue_body("", 4, "res1", 1000, None, &good, "Fitted valve"),
            issue_body("job1", 0, "res1", 1000, None, &good, "Fitted valve"),
            issue_body("job1", 4, "  ", 1000, None, &good, "Fitted valve"),
            issue_body("job1", 4, "res1", 0, None, &good, "Fitted valve"),
            issue_body("job1", 4, "res1", 1000, Some("2026-02-30"), &good, "Fitted valve"),
            issue_body("job1", 4, "res1", 1000, Some(""), &good, "Fitted valve"),
            issue_body("job1", 4, "res1", 1000, None, &good, "no"),
            issue_body(
                "job1",
                4,
                "res1",
                1000,
                None,
                &[issue_lot("lot1", 500, 1), issue_lot(" lot1 ", 500, 1)],
                "Fitted valve",
            ),
            issue_body(
                "job1",
                4,
                "res1",
                1000,
                None,
                &[issue_lot("lot1", 0, 1)],
                "Fitted valve",
            ),
            issue_body(
                "job1",
                4,
                "res1",
                1000,
                None,
                &[issue_lot("lot1", 1000, 0)],
                "Fitted valve",
            ),
        ] {
            assert!(matches!(body, Err(ServiceError::Invalid(_))));
        }
        let many: Vec<IssueAllocation> = (0..201)
            .map(|index| issue_lot(&format!("lot{index}"), 1, 1))
            .collect();
        assert!(matches!(
            issue_body("job1", 4, "res1", 1000, None, &many, "Fitted valve"),
            Err(ServiceError::Invalid(_))
        ));
    }

    #[test]
    fn issue_part_posts_verifies_receipt_and_reads_back() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"in_visit","version":5},"context":{}}"#,
            ),
            (200, &issue_readback_text("operational-part-k1", 1000)),
        ]);
        let allocations = vec![issue_lot("lot1", 1000, 2)];
        let receipt = run(seq_port(stub.clone()).issue_part(
            "job1",
            4,
            "res1",
            1000,
            Some("2026-01-15"),
            &allocations,
            "Fitted valve",
            "k1",
        ))
        .expect("receipt");
        assert_eq!(receipt.id, "job1");
        assert_eq!(receipt.status, "in_visit");
        assert_eq!(receipt.version, 5);
        assert_eq!(receipt.reservation_id, "res1");
        assert_eq!(receipt.consumption_id, "operational-part-k1");
        assert_eq!(receipt.journal_id, "journal-1");
        assert_eq!(receipt.quantity_milli, 1000);
        assert_eq!(receipt.cost_minor, 500);
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
        );
        assert!(
            calls[0]
                .2
                .iter()
                .any(|(name, value)| name == "idempotency-key" && value == "k1")
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "issue-part");
        assert_eq!(sent["reservationId"], "res1");
        assert_eq!(sent["entryDate"], "2026-01-15");
        assert_eq!(calls[1].0, "GET");
        assert_eq!(
            calls[1].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/job1/issues/k1"
        );
    }

    #[test]
    fn issue_part_rejects_receipt_mismatch_without_readback() {
        let stub = StubSeq::new(&[(
            200,
            r#"{"data":{"id":"job1","status":"in_visit","version":9},"context":{}}"#,
        )]);
        let err = run(seq_port(stub.clone()).issue_part(
            "job1",
            4,
            "res1",
            1000,
            None,
            &[],
            "Fitted valve",
            "k1",
        ))
        .expect_err("receipt mismatch");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        assert_eq!(stub.calls().len(), 1);
    }

    #[test]
    fn issue_part_rejects_readback_mismatch() {
        for (consumption, consumed) in [("operational-part-other", 1000), ("operational-part-k1", 0)] {
            let stub = StubSeq::new(&[
                (
                    200,
                    r#"{"data":{"id":"job1","status":"in_visit","version":5},"context":{}}"#,
                ),
                (200, &issue_readback_text(consumption, consumed)),
            ]);
            let err = run(seq_port(stub).issue_part(
                "job1",
                4,
                "res1",
                1000,
                None,
                &[],
                "Fitted valve",
                "k1",
            ))
            .expect_err("readback mismatch");
            assert!(matches!(err, ServiceError::Unavailable(_)));
        }
    }

    #[test]
    fn issue_part_forbidden_and_local_validation_stop_network() {
        let stub = StubSeq::new(&[(
            403,
            r#"{"error":{"code":"FIELD_SERVICE_OWNER_REQUIRED","message":"The technician or an eligible reviewer must perform this action."}}"#,
        )]);
        let err = run(seq_port(stub.clone()).issue_part(
            "job1",
            4,
            "res1",
            1000,
            None,
            &[],
            "Fitted valve",
            "k1",
        ))
        .expect_err("forbidden");
        assert_eq!(err, ServiceError::Forbidden);
        assert_eq!(stub.calls().len(), 1);
        let quiet = StubSeq::new(&[]);
        let err = run(seq_port(quiet.clone()).issue_part(
            "job1",
            4,
            "res1",
            0,
            None,
            &[],
            "Fitted valve",
            "k1",
        ))
        .expect_err("local validation");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert_eq!(quiet.calls().len(), 0);
    }

    #[test]
    fn issue_part_replay_same_key_same_receipt() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"in_visit","version":5},"context":{}}"#,
            ),
            (200, &issue_readback_text("operational-part-k1", 1000)),
            (
                200,
                r#"{"data":{"id":"job1","status":"in_visit","version":5},"context":{}}"#,
            ),
            (200, &issue_readback_text("operational-part-k1", 1000)),
        ]);
        let port = seq_port(stub.clone());
        let first = run(port.issue_part("job1", 4, "res1", 1000, None, &[], "Fitted valve", "k1"))
            .expect("first");
        let second =
            run(port.issue_part("job1", 4, "res1", 1000, None, &[], "Fitted valve", "k1"))
                .expect("second");
        assert_eq!(first, second);
        let calls = stub.calls();
        assert_eq!(calls.len(), 4);
        assert_eq!(calls[0].3, calls[2].3);
    }

    #[test]
    fn job_detail_parses_can_use_parts_fail_closed() {
        let allowed = Stub::new(200, &reserve_detail_text(2, true));
        let detail = run(port(allowed).get_job_detail("job1"))
            .expect("detail")
            .expect("some detail");
        assert!(detail.can_use_parts);
        let denied = Stub::new(200, &reserve_detail_text(2, false));
        let detail = run(port(denied).get_job_detail("job1"))
            .expect("detail")
            .expect("some detail");
        assert!(!detail.can_use_parts);
        let legacy = r#"{"data":{"order":{"id":"job1","version":2,"status":"open","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":null,"exception_reason":null,"can_work":1,"can_release_billing":0},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null},"context":{}}"#;
        let detail = run(port(Stub::new(200, legacy)).get_job_detail("job1"))
            .expect("detail")
            .expect("some detail");
        assert!(!detail.can_use_parts);
    }

    #[test]
    fn job_detail_mismatched_id_and_denied_fail_closed() {
        let stub = Stub::new(200, &reserve_detail_text(2, true));
        let detail = run(port(stub.clone()).get_job_detail("job1"))
            .expect("matching detail")
            .expect("some detail");
        assert_eq!(detail.job.id, "job1");
        assert_eq!(stub.calls().len(), 1);
        let mismatched = reserve_detail_text(2, true).replace(r#""id":"job1""#, r#""id":"job2""#);
        let stub = Stub::new(200, &mismatched);
        let err = run(port(stub.clone()).get_job_detail("job1")).expect_err("mismatched id");
        assert_eq!(
            err,
            ServiceError::Unavailable("job id mismatch".to_owned())
        );
        assert_eq!(stub.calls().len(), 1);
        let stub = Stub::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
        );
        let err = run(port(stub.clone()).get_job_detail("job1")).expect_err("denied");
        assert_eq!(err, ServiceError::Forbidden);
        assert_eq!(stub.calls().len(), 1);
        let stub = Stub::new(
            403,
            r#"{"error":{"code":"PACKAGE_REQUIRED","message":"Current Service purchase history is required."}}"#,
        );
        let err = run(port(stub.clone()).get_job_detail("job1")).expect_err("package");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Current Service purchase history is required.".to_owned()
            )
        );
        assert_eq!(stub.calls().len(), 1);
        let stub = Stub::new(
            404,
            r#"{"error":{"code":"FIELD_SERVICE_ORDER_NOT_FOUND","message":"Order not found in this scope."}}"#,
        );
        assert_eq!(
            run(port(stub).get_job_detail("job1")).expect("missing read"),
            None
        );
    }

    #[test]
    fn job_detail_malformed_rows_fail_whole_read() {
        let valid = serde_json::json!({
            "order": {"id": "job1", "version": 4, "status": "in_visit", "technician_id": "tech1", "issue": "Compressor fault", "site": "Plant 2", "scheduled_at": 1700003600000i64, "exception_reason": null},
            "spares": {"stock": [], "lots": [{"lot_id": "lot1", "warehouse_id": "wh1", "product_id": "p1", "lot_code": null, "serial_number": null, "quantity_milli": 1000, "version": 1, "expiry_date": null}]},
            "parts": [{"id": "part1", "warehouse_id": "wh1", "product_id": "p1", "sku": "VLV-1", "quantity_milli": 2000, "consumed_milli": 500, "released_milli": 250}],
            "consumptions": [{"id": "cons1", "product_name": "Gasket", "quantity_milli": 2000, "currency": "THB", "value_minor": 1250, "journal_status": "posted", "journal_id": "jrnl-1"}],
            "history": [{"id": "evt1", "version": 1, "action": "schedule", "reason": "Booked"}],
            "canEditVisitFiles": false, "billing": {"id": "bill1", "currency": "THB", "amount_minor": 1500, "status": "released", "invoice_id": null}
        });
        let detail = job_detail_of(&valid, "job1", false).expect("valid detail");
        assert_eq!(detail.parts.len(), 1);
        assert_eq!(detail.lots.len(), 1);
        let mut bad = valid.clone();
        bad["parts"][0]
            .as_object_mut()
            .expect("part object")
            .remove("warehouse_id");
        let err = job_detail_of(&bad, "job1", false).expect_err("part without warehouse");
        assert_eq!(err, ServiceError::Unavailable("malformed part row".to_owned()));
        let mut bad = valid.clone();
        bad["consumptions"][0]["journal_id"] = Value::Null;
        let err = job_detail_of(&bad, "job1", false).expect_err("consumption without journal");
        assert_eq!(
            err,
            ServiceError::Unavailable("malformed consumption row".to_owned())
        );
        let mut bad = valid.clone();
        bad["history"][0]
            .as_object_mut()
            .expect("history object")
            .remove("reason");
        let err = job_detail_of(&bad, "job1", false).expect_err("history without reason");
        assert_eq!(
            err,
            ServiceError::Unavailable("malformed history row".to_owned())
        );
        let mut bad = valid.clone();
        bad["spares"]["lots"][0]["quantity_milli"] = serde_json::json!(0);
        let err = job_detail_of(&bad, "job1", false).expect_err("zero lot quantity");
        assert_eq!(err, ServiceError::Unavailable("malformed lot row".to_owned()));
        let mut bad = valid.clone();
        bad["billing"]
            .as_object_mut()
            .expect("billing object")
            .remove("invoice_id");
        let err = job_detail_of(&bad, "job1", false).expect_err("billing without invoice");
        assert_eq!(err, ServiceError::Unavailable("malformed billing".to_owned()));
    }

    #[test]
    fn job_detail_stale_company_context_fails_closed() {
        let context = Context::new(
            "co1",
            "asg1",
            7,
            3,
            Some("bkk".to_owned()),
            Some("field".to_owned()),
        )
        .expect("context");
        let matching = reserve_detail_text(2, true)
            .replace(r#""context":{}"#, r#""context":{"companyId":"co1"}"#);
        let detail = run(
            port(Stub::new(200, &matching))
                .with_context(context.clone())
                .get_job_detail("job1"),
        )
        .expect("matching detail")
        .expect("some detail");
        assert_eq!(detail.job.id, "job1");
        let stale = matching.replace(r#""companyId":"co1""#, r#""companyId":"co2""#);
        let err = run(
            port(Stub::new(200, &stale))
                .with_context(context)
                .get_job_detail("job1"),
        )
        .expect_err("stale company");
        assert_eq!(
            err,
            ServiceError::Unavailable("malformed job detail".to_owned())
        );
    }

    fn support_body(
        id: &str,
        company: &str,
        source_kind: &str,
        managed: bool,
        version: i64,
        can_work: bool,
    ) -> String {
        format!(
            "{{\"data\":{{\"row\":{{\"id\":\"{id}\",\"company_id\":\"{company}\",\"source_kind\":\"{source_kind}\",\"title\":\"Gate locked\",\"issue\":\"Gate locked on arrival\",\"status\":\"open\",\"version\":{version}}},\"history\":[{{\"event\":\"opened\"}}],\"managedInFieldService\":{managed},\"canWork\":{can_work},\"canManage\":false,\"canReport\":false,\"canConfirm\":false}},\"context\":{{}}}}"
        )
    }

    fn support_port(stub: Stub) -> HttpServicePort<Stub> {
        port(stub).with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context"),
        )
    }

    #[test]
    fn support_reads_managed_case_via_exact_url() {
        let stub = Stub::new(200, &support_body("t1", "co1", "field_service", true, 2, false));
        let detail = run(support_port(stub.clone()).get_support("t1"))
            .expect("support read")
            .expect("some support");
        assert_eq!(detail.support.id, "t1");
        assert_eq!(detail.support.title, "Gate locked");
        assert_eq!(detail.support.source_kind, "field_service");
        assert_eq!(detail.support.version, 2);
        assert!(detail.managed_in_field_service);
        assert_eq!(detail.history.len(), 1);
        let calls = stub.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/support/t1"
        );
    }

    #[test]
    fn support_reads_unmanaged_case() {
        let stub = Stub::new(200, &support_body("t2", "co1", "general", false, 1, false));
        let detail = run(support_port(stub).get_support("t2"))
            .expect("support read")
            .expect("some support");
        assert!(!detail.managed_in_field_service);
        assert_eq!(detail.support.source_kind, "general");
    }

    #[test]
    fn support_rejects_foreign_and_writable_payloads() {
        let cases = [
            support_body("other", "co1", "field_service", true, 1, false),
            support_body("t1", "co2", "field_service", true, 1, false),
            support_body("t1", "co1", "field_service", false, 1, false),
            support_body("t1", "co1", "mystery", false, 1, false),
            support_body("t1", "co1", "general", false, 0, false),
            support_body("t1", "co1", "general", false, 1, true),
        ];
        for body in cases {
            let err = run(support_port(Stub::new(200, &body)).get_support("t1"))
                .expect_err("payload must fail");
            assert!(matches!(err, ServiceError::Unavailable(_)));
        }
        let missing_history = "{\"data\":{\"row\":{\"id\":\"t1\",\"company_id\":\"co1\",\"source_kind\":\"general\",\"title\":\"Gate locked\",\"issue\":\"Gate locked\",\"status\":\"open\",\"version\":1},\"managedInFieldService\":false,\"canWork\":false,\"canManage\":false,\"canReport\":false,\"canConfirm\":false},\"context\":{}}";
        let err = run(support_port(Stub::new(200, missing_history)).get_support("t1"))
            .expect_err("missing history must fail");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn support_not_found_code_is_none_and_generic_404_fails() {
        let stub = Stub::new(
            404,
            r#"{"error":{"code":"SUPPORT_TICKET_NOT_FOUND","message":"Ticket not found in this scope."}}"#,
        );
        assert_eq!(run(support_port(stub).get_support("t9")).expect("missing read"), None);
        let stub = Stub::new(404, r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#);
        let err = run(support_port(stub).get_support("t9")).expect_err("generic 404 must fail");
        assert_eq!(err, ServiceError::NotFound);
    }

    #[test]
    fn support_local_id_validation_skips_network() {
        let stub = Stub::new(200, &support_body("t1", "co1", "general", false, 1, false));
        let client = support_port(stub.clone());
        for bad in ["", ".", "..", "a\u{1}b"] {
            let err = run(client.get_support(bad)).expect_err("bad id must fail");
            assert!(matches!(err, ServiceError::Invalid(_)));
        }
        let long = "x".repeat(257);
        let err = run(client.get_support(&long)).expect_err("long id must fail");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
    }

    #[test]
    fn support_detail_mismatch_and_denied_fail_closed() {
        let stub = Stub::new(
            200,
            &support_body("t1", "co1", "field_service", true, 2, false),
        );
        let detail = run(support_port(stub.clone()).get_support("t1"))
            .expect("matching support")
            .expect("some support");
        assert_eq!(detail.support.id, "t1");
        assert_eq!(stub.calls().len(), 1);
        let stub = Stub::new(
            200,
            &support_body("other", "co1", "field_service", true, 1, false),
        );
        let err = run(support_port(stub.clone()).get_support("t1")).expect_err("mismatched id");
        assert_eq!(
            err,
            ServiceError::Unavailable("support id mismatch".to_owned())
        );
        assert_eq!(stub.calls().len(), 1);
        let stub = Stub::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
        );
        let err = run(support_port(stub.clone()).get_support("t1")).expect_err("denied");
        assert_eq!(err, ServiceError::Forbidden);
        assert_eq!(stub.calls().len(), 1);
        let stub = Stub::new(
            403,
            r#"{"error":{"code":"PACKAGE_REQUIRED","message":"Current Service purchase history is required."}}"#,
        );
        let err = run(support_port(stub.clone()).get_support("t1")).expect_err("package");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Current Service purchase history is required.".to_owned()
            )
        );
        assert_eq!(stub.calls().len(), 1);
    }

    fn collab_relation(id: &str, version: i64) -> String {
        format!(
            r#"{{"id":"{id}","company_id":"co1","branch_id":null,"department_id":null,"source_type":"field_service_order","source_id":"job1","source_version":3,"target_type":"support_ticket","target_id":"t1","target_version":2,"relation":"related","status":"active","reason":"Linked for follow-up","created_by":"user1","removed_by":null,"removed_at":null,"version":{version},"created_at":1700000000000,"updated_at":1700000000000}}"#
        )
    }

    fn collab_card(id: &str, status: &str, version: i64, evidence: Option<&str>) -> String {
        let evidence = match evidence {
            Some(text) => format!("\"{text}\""),
            None => "null".to_owned(),
        };
        format!(
            r#"{{"id":"{id}","company_id":"co1","branch_id":"bkk","department_id":null,"source_type":"field_service_order","source_id":"job1","source_version":3,"title":"Confirm site access","owner_id":"user1","owner_name":"User One","due_at":1800000000000,"status":"{status}","completion_evidence":{evidence},"created_by":"user2","version":{version},"created_at":1700000000000,"updated_at":1700000000000,"owner_eligible":1,"source_title":"Compressor fault","source_href":"/field-service/job1"}}"#
        )
    }

    fn collab_body(relations: &str, cards: &str) -> String {
        format!(
            r#"{{"data":{{"relations":[{relations}],"cards":[{cards}],"people":[{{"id":"user1","name":"User One"}}],"sourceTypes":["field_service_order","support_ticket"],"fieldOnlyRelations":true,"cardSourceTypes":["field_service_order"],"work":[],"canWrite":true,"canReview":true}},"context":{{}}}}"#
        )
    }

    #[test]
    fn collab_bodies_match_wire() {
        let created = relation_create_body(
            "field_service_order",
            " job1 ",
            "support_ticket",
            "t1",
            "blocks",
            "  Blocks the visit  ",
        )
        .expect("relation body");
        let value: Value = serde_json::from_str(&created).expect("json");
        assert_eq!(value["entity"], "relation");
        assert_eq!(value["sourceType"], "field_service_order");
        assert_eq!(value["sourceId"], "job1");
        assert_eq!(value["targetType"], "support_ticket");
        assert_eq!(value["targetId"], "t1");
        assert_eq!(value["relation"], "blocks");
        assert_eq!(value["reason"], "Blocks the visit");
        let removed =
            relation_remove_body("rel1", 2, "Dup link").expect("remove body");
        let value: Value = serde_json::from_str(&removed).expect("json");
        assert_eq!(value["entity"], "relation");
        assert_eq!(value["id"], "rel1");
        assert_eq!(value["action"], "remove");
        assert_eq!(value["expectedVersion"], 2);
        let card = card_create_body("job1", " Confirm access ", "user1", 1_800_000_000_000, "Site contact")
            .expect("card body");
        let value: Value = serde_json::from_str(&card).expect("json");
        assert_eq!(value["sourceType"], "field_service_order");
        assert_eq!(value["title"], "Confirm access");
        assert_eq!(value["dueAt"], 1_800_000_000_000_i64);
        assert!(value.get("entity").is_none());
        let done = card_change_body(
            "card1",
            CardAct::Complete,
            2,
            None,
            None,
            Some("Gate code shared"),
            "Access confirmed",
        )
        .expect("complete body");
        let value: Value = serde_json::from_str(&done).expect("json");
        assert_eq!(value["action"], "complete");
        assert_eq!(value["evidence"], "Gate code shared");
        assert!(value.get("ownerId").is_none());
        let moved = card_change_body(
            "card1",
            CardAct::Reassign,
            2,
            Some("user2"),
            Some(1_800_000_000_000),
            None,
            "Owner away",
        )
        .expect("reassign body");
        let value: Value = serde_json::from_str(&moved).expect("json");
        assert_eq!(value["action"], "reassign");
        assert_eq!(value["ownerId"], "user2");
        assert_eq!(value["dueAt"], 1_800_000_000_000_i64);
        assert!(value.get("evidence").is_none());
    }

    #[test]
    fn collab_bodies_reject_local_gaps() {
        for result in [
            relation_create_body("support_ticket", "t1", "support_ticket", "t2", "related", "Link them"),
            relation_create_body("field_service_order", "job1", "field_service_order", "job1", "related", "Link them"),
            relation_create_body("field_service_order", "job1", "support_ticket", "t1", "owns", "Link them"),
            relation_create_body("field_service_order", "", "support_ticket", "t1", "related", "Link them"),
            relation_create_body("field_service_order", "job1", "support_ticket", "t1", "related", "no"),
            relation_remove_body("", 1, "Removed link"),
            relation_remove_body("rel1", 0, "Removed link"),
            card_create_body("", "Confirm access", "user1", 5, "Site contact"),
            card_create_body("job1", "no", "user1", 5, "Site contact"),
            card_create_body("job1", "Confirm access", "", 5, "Site contact"),
            card_create_body("job1", "Confirm access", "user1", 0, "Site contact"),
        ] {
            assert!(matches!(result, Err(ServiceError::Invalid(_))));
        }
        assert!(matches!(
            card_change_body("card1", CardAct::Complete, 1, None, None, None, "Done now"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            card_change_body("card1", CardAct::Reassign, 1, None, Some(5), None, "Owner away"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            card_change_body("card1", CardAct::Reassign, 1, Some("user2"), None, None, "Owner away"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            card_change_body("card1", CardAct::Cancel, 0, None, None, None, "No longer needed"),
            Err(ServiceError::Invalid(_))
        ));
    }

    #[test]
    fn collab_list_parses_workspace() {
        let body = collab_body(
            &collab_relation("rel1", 1),
            &collab_card("card1", "completed", 3, Some("Photos taken")),
        );
        let stub = Stub::new(200, &body);
        let page = run(port(stub.clone()).list_collaboration()).expect("page");
        assert!(page.can_write);
        assert!(page.can_review);
        assert_eq!(page.relations.len(), 1);
        assert_eq!(page.relations[0].relation, "related");
        assert_eq!(page.cards.len(), 1);
        assert!(page.cards[0].owner_eligible);
        assert_eq!(page.cards[0].owner_name.as_deref(), Some("User One"));
        assert_eq!(
            page.cards[0].completion_evidence.as_deref(),
            Some("Photos taken")
        );
        assert_eq!(page.people.len(), 1);
        assert_eq!(stub.calls().len(), 1);
        assert_eq!(stub.calls()[0].0, "GET");
        assert!(stub.calls()[0].1.ends_with("/field-service/collaboration"));
    }

    #[test]
    fn collab_list_malformed_fails_closed() {
        let good = collab_body(&collab_relation("rel1", 1), &collab_card("card1", "open", 1, None));
        let cases = [
            good.replace("\"fieldOnlyRelations\":true", "\"fieldOnlyRelations\":false"),
            good.replace(
                "\"sourceTypes\":[\"field_service_order\",\"support_ticket\"]",
                "\"sourceTypes\":[\"support_ticket\",\"field_service_order\"]",
            ),
            collab_body(
                &collab_relation("rel1", 1).replace("\"status\":\"active\"", "\"status\":\"removed\""),
                "",
            ),
            collab_body(
                "",
                &collab_card("card1", "open", 1, None)
                    .replace("/field-service/job1", "/holdings/acme/field-service/job1"),
            ),
            collab_body("", &collab_card("card1", "completed", 2, None)),
            collab_body(
                "",
                &collab_card("card1", "open", 1, None).replace("\"owner_eligible\":1", "\"owner_eligible\":2"),
            ),
            collab_body(
                &collab_relation("rel1", 1).replace("\"reason\":\"Linked for follow-up\"", "\"reason\":{\"text\":\"x\"}"),
                "",
            ),
        ];
        for body in cases {
            let err = run(port(Stub::new(200, &body)).list_collaboration())
                .expect_err("malformed collaboration must fail");
            assert!(
                matches!(err, ServiceError::Unavailable(_)),
                "{body} gave {err:?}"
            );
        }
    }

    #[test]
    fn collab_list_rejects_foreign_company_rows() {
        let mixed = collab_body(
            &collab_relation("rel1", 1).replace("\"company_id\":\"co1\"", "\"company_id\":\"co2\""),
            &collab_card("card1", "open", 1, None),
        );
        let err = run(port(Stub::new(200, &mixed)).list_collaboration())
            .expect_err("mixed company rows must fail");
        assert!(matches!(err, ServiceError::Unavailable(_)), "{err:?}");
        let context = Context::new("co9", "asg1", 7, 3, None, None).expect("context");
        let body = collab_body(
            &collab_relation("rel1", 1),
            &collab_card("card1", "open", 1, None),
        );
        let err = run(
            port(Stub::new(200, &body))
                .with_context(context)
                .list_collaboration(),
        )
        .expect_err("rows from another company must fail");
        assert!(matches!(err, ServiceError::Unavailable(_)), "{err:?}");
    }

    #[test]
    fn collab_list_rejects_missing_company_rows() {
        let context = Context::new("co1", "asg1", 7, 3, None, None).expect("context");
        let missing_relation = collab_body(
            &collab_relation("rel1", 1).replace("\"company_id\":\"co1\",", ""),
            &collab_card("card1", "open", 1, None),
        );
        let err = run(
            port(Stub::new(200, &missing_relation))
                .with_context(context)
                .list_collaboration(),
        )
        .expect_err("relation without company must fail");
        assert!(matches!(err, ServiceError::Unavailable(_)), "{err:?}");
        let missing_card = collab_body(
            &collab_relation("rel1", 1),
            &collab_card("card1", "open", 1, None).replace("\"company_id\":\"co1\",", ""),
        );
        let err = run(port(Stub::new(200, &missing_card)).list_collaboration())
            .expect_err("card without company must fail");
        assert!(matches!(err, ServiceError::Unavailable(_)), "{err:?}");
        let empty_company = collab_body(
            &collab_relation("rel1", 1).replace("\"company_id\":\"co1\"", "\"company_id\":\"\""),
            &collab_card("card1", "open", 1, None),
        );
        let err = run(port(Stub::new(200, &empty_company)).list_collaboration())
            .expect_err("empty company must fail");
        assert!(matches!(err, ServiceError::Unavailable(_)), "{err:?}");
    }

    #[test]
    fn collab_create_relation_posts_verifies_and_rereads() {
        let receipt = r#"{"data":{"id":"record-relation-k-rel-1","version":1,"status":"active"},"context":{}}"#;
        let page = collab_body(&collab_relation("record-relation-k-rel-1", 1), "");
        let stub = StubSeq::new(&[(200, receipt), (200, &page)]);
        let got = run(seq_port(stub.clone()).create_relation(
            "field_service_order",
            "job1",
            "support_ticket",
            "t1",
            "related",
            "Linked for follow-up",
            "k-rel-1",
        ))
        .expect("receipt");
        assert_eq!(got.id, "record-relation-k-rel-1");
        assert_eq!(got.version, 1);
        assert_eq!(got.status, "active");
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0].1.ends_with("/field-service/collaboration"));
        assert_eq!(calls[1].0, "GET");
        let sent: Value = serde_json::from_str(&calls[0].3).expect("posted json");
        assert_eq!(sent["entity"], "relation");
        assert_eq!(sent["sourceId"], "job1");
    }

    #[test]
    fn collab_create_card_and_change_verify_receipts() {
        let receipt = r#"{"data":{"id":"action-card-k-card-1","version":1,"status":"open"},"context":{}}"#;
        let page = collab_body("", &collab_card("action-card-k-card-1", "open", 1, None));
        let stub = StubSeq::new(&[(200, receipt), (200, &page)]);
        let got = run(seq_port(stub.clone()).create_card(
            "job1",
            "Confirm site access",
            "user1",
            1_800_000_000_000,
            "Site contact needed",
            "k-card-1",
        ))
        .expect("receipt");
        assert_eq!(got.status, "open");
        assert_eq!(stub.calls().len(), 2);
        let done_receipt = r#"{"data":{"id":"card1","version":3,"status":"completed"},"context":{}}"#;
        let done_page = collab_body("", &collab_card("card1", "completed", 3, Some("Gate code shared")));
        let stub = StubSeq::new(&[(200, done_receipt), (200, &done_page)]);
        let got = run(seq_port(stub.clone()).change_card(
            "card1",
            CardAct::Complete,
            2,
            None,
            None,
            Some("Gate code shared"),
            "Access confirmed",
            "k-done-1",
        ))
        .expect("receipt");
        assert_eq!(got.version, 3);
        assert_eq!(got.status, "completed");
        let moved_receipt = r#"{"data":{"id":"card1","version":3,"status":"open"},"context":{}}"#;
        let moved_page = collab_body("", &collab_card("card1", "open", 3, None));
        let stub = StubSeq::new(&[(200, moved_receipt), (200, &moved_page)]);
        let got = run(seq_port(stub.clone()).change_card(
            "card1",
            CardAct::Reassign,
            2,
            Some("user2"),
            Some(1_800_000_000_000),
            None,
            "Owner away",
            "k-move-1",
        ))
        .expect("receipt");
        assert_eq!(got.status, "open");
    }

    #[test]
    fn collab_remove_relation_rereads_absent() {
        let receipt = r#"{"data":{"id":"rel1","version":2,"status":"removed"},"context":{}}"#;
        let page = collab_body("", "");
        let stub = StubSeq::new(&[(200, receipt), (200, &page)]);
        let got = run(seq_port(stub.clone()).remove_relation("rel1", 1, "Duplicate link", "k-rm-1"))
            .expect("receipt");
        assert_eq!(got.status, "removed");
        assert_eq!(stub.calls().len(), 2);
        let sent: Value = serde_json::from_str(&stub.calls()[0].3).expect("posted json");
        assert_eq!(sent["action"], "remove");
        assert_eq!(sent["expectedVersion"], 1);
    }

    #[test]
    fn collab_receipt_mismatch_and_conflict_map() {
        let foreign = r#"{"data":{"id":"record-relation-other","version":1,"status":"active"},"context":{}}"#;
        let stub = StubSeq::new(&[(200, foreign)]);
        let err = run(seq_port(stub.clone()).create_relation(
            "field_service_order",
            "job1",
            "support_ticket",
            "t1",
            "related",
            "Linked for follow-up",
            "k-rel-2",
        ))
        .expect_err("foreign receipt must fail");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        assert_eq!(stub.calls().len(), 1);
        let stub = Stub::new(
            409,
            r#"{"error":{"code":"COLLABORATION_SOURCE_CHANGED","message":"Refresh the collaboration record."}}"#,
        );
        let err = run(port(stub).remove_relation("rel1", 1, "Duplicate link", "k-rm-2"))
            .expect_err("conflict must map");
        assert_eq!(
            err,
            ServiceError::Conflict(
                "Refresh the collaboration record.".to_owned(),
                Some("COLLABORATION_SOURCE_CHANGED".to_owned())
            )
        );
    }

    #[test]
    fn collab_page_rejects_duplicate_ids() {
        let good = collab_body(
            &collab_relation("rel1", 1),
            &collab_card("card1", "open", 1, None),
        );
        let stub = Stub::new(200, &good);
        let page = run(port(stub.clone()).list_collaboration()).expect("matching page");
        assert_eq!(page.relations.len(), 1);
        assert_eq!(page.cards.len(), 1);
        assert_eq!(page.people.len(), 1);
        assert_eq!(stub.calls().len(), 1);
        let dup_people = good.replace(
            r#""people":[{"id":"user1","name":"User One"}]"#,
            r#""people":[{"id":"user1","name":"User One"},{"id":"user1","name":"User One"}]"#,
        );
        let err = run(port(Stub::new(200, &dup_people)).list_collaboration())
            .expect_err("duplicate person must fail");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        let relation = collab_relation("rel1", 1);
        let dup_rel = collab_body(&format!("{relation},{relation}"), "");
        let err = run(port(Stub::new(200, &dup_rel)).list_collaboration())
            .expect_err("duplicate relation must fail");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        let card = collab_card("card1", "open", 1, None);
        let dup_card = collab_body("", &format!("{card},{card}"));
        let err = run(port(Stub::new(200, &dup_card)).list_collaboration())
            .expect_err("duplicate card must fail");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        let receipt = r#"{"data":{"id":"action-card-k-dup-1","version":1,"status":"open"},"context":{}}"#;
        let page = collab_body("", &format!("{0},{0}", collab_card("action-card-k-dup-1", "open", 1, None)));
        let stub = StubSeq::new(&[(200, receipt), (200, &page)]);
        let err = run(seq_port(stub.clone()).create_card(
            "job1",
            "Confirm site access",
            "user1",
            1_800_000_000_000,
            "Site contact needed",
            "k-dup-1",
        ))
        .expect_err("duplicate reread must fail");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        assert_eq!(stub.calls().len(), 2);
    }

    #[test]
    fn collab_local_validation_skips_network() {
        let stub = Stub::new(200, "{}");
        let client = port(stub.clone());
        let err = run(client.create_card("job1", "Confirm access", "user1", 5, "Site contact", ""))
            .expect_err("empty key must fail");
        assert!(matches!(err, ServiceError::Invalid(_)));
        let err = run(client.change_card("card1", CardAct::Complete, 1, None, None, Some("Gate code"), "no", "k1"))
            .expect_err("short reason must fail");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
    }

    fn inbox_row_text(id: &str, read_at: Option<i64>, archived_at: Option<i64>) -> String {
        let stamp = |value: Option<i64>| match value {
            Some(value) => value.to_string(),
            None => "null".to_owned(),
        };
        let row = r#"{"id":"__ID__","event_id":"evt-1","company_id":"co1","user_id":"u1","delivered_at":1700000000000,"read_at":__READ__,"archived_at":__ARCH__,"source_type":"field_service_order","source_id":"job1","source_version":3,"category":"work","preview":"Visit scheduled","native_field_item":{"id":"__ID__","eventId":"evt-1","category":"work","message":"Visit scheduled","href":"/field-service/job1","createdAt":1700000000000,"readAt":__READ__,"archivedAt":__ARCH__,"sourceType":"field_service_order","sourceId":"job1","source":{"kind":"field_service_order","id":"job1","href":"/field-service/job1","label":"Field service order"}}}"#;
        row.replace("__ID__", id)
            .replace("__READ__", &stamp(read_at))
            .replace("__ARCH__", &stamp(archived_at))
    }

    fn inbox_page_text(rows: &str, permissions: &str) -> String {
        format!(
            r#"{{"data":[{rows}],"context":{{"companyId":"co1","userId":"u1","permissions":[{permissions}]}}}}"#
        )
    }

    #[test]
    fn inbox_page_parses_items_and_write_flag_from_permissions() {
        let rows = format!(
            "{},{}",
            inbox_row_text("d1", None, None),
            inbox_row_text("d2", Some(1_700_000_100_000), None)
        );
        let page = run(port(Stub::new(
            200,
            &inbox_page_text(&rows, r#""records.read""#),
        ))
        .list_inbox())
        .expect("inbox page");
        assert!(page.can_write);
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].id, "d1");
        assert_eq!(page.items[0].read_at, None);
        assert_eq!(page.items[0].href, "/field-service/job1");
        assert_eq!(page.items[0].preview, "Visit scheduled");
        assert_eq!(page.items[1].read_at, Some(1_700_000_100_000));
        let denied = run(port(Stub::new(
            200,
            &inbox_page_text(&rows, r#""finance.write""#),
        ))
        .list_inbox())
        .expect("denied inbox page");
        assert!(!denied.can_write);
        assert_eq!(denied.items.len(), 2);
    }

    #[test]
    fn inbox_page_malformed_fails_closed() {
        let row = inbox_row_text("d1", None, None);
        let cases = [
            inbox_page_text(&row, r#""records.read""#).replace(r#""companyId":"co1""#, r#""companyId":"co2""#),
            inbox_page_text(&row.replace("/field-service/job1", "/field-service/job2"), r#""records.read""#),
            inbox_page_text(&row.replace(r#""category":"work""#, r#""category":"bogus""#), r#""records.read""#),
            inbox_page_text(&format!("{row},{row}"), r#""records.read""#),
            format!(r#"{{"data":[{row}]}}"#),
            inbox_page_text(&row, "1"),
        ];
        for body in cases {
            let err = run(port(Stub::new(200, &body)).list_inbox()).expect_err("malformed inbox");
            assert!(matches!(err, ServiceError::Unavailable(_)), "{err:?} {body}");
        }
    }

    #[test]
    fn inbox_list_request_shape() {
        let stub = Stub::new(
            200,
            &inbox_page_text(&inbox_row_text("d1", None, None), r#""support.read""#),
        );
        let page = run(port(stub.clone()).list_inbox()).expect("inbox page");
        assert!(page.can_write);
        let calls = stub.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0]
            .1
            .ends_with("/inbox-candidates?all=true&search=&limit=100"));
    }

    #[test]
    fn inbox_state_body_shapes_and_gaps() {
        let read: Value =
            serde_json::from_str(&inbox_state_body(Some(true), None).expect("read body"))
                .expect("json");
        assert_eq!(read, serde_json::json!({"read": true}));
        let archive: Value =
            serde_json::from_str(&inbox_state_body(None, Some(false)).expect("archive body"))
                .expect("json");
        assert_eq!(archive, serde_json::json!({"archived": false}));
        let both: Value = serde_json::from_str(
            &inbox_state_body(Some(false), Some(true)).expect("both body"),
        )
        .expect("json");
        assert_eq!(both, serde_json::json!({"read": false, "archived": true}));
        assert!(matches!(
            inbox_state_body(None, None),
            Err(ServiceError::Invalid(_))
        ));
    }

    #[test]
    fn inbox_receipt_matches_patch_plan() {
        let body = r#"{"data":{"id":"d1","readAt":1700000001000,"archivedAt":null},"context":{}}"#;
        let receipt = inbox_receipt_of(body, "d1", Some(true), None, None, None).expect("receipt");
        assert_eq!(receipt.read_at, Some(1_700_000_001_000));
        assert_eq!(receipt.archived_at, None);
        for (id, read, archived) in [
            ("d2", Some(true), None),
            ("d1", Some(false), None),
            ("d1", None, Some(true)),
        ] {
            let err = inbox_receipt_of(body, id, read, archived, None, None)
                .expect_err("receipt must not verify");
            assert!(matches!(err, ServiceError::Unavailable(_)));
        }
        let extra = r#"{"data":{"id":"d1","readAt":1700000001000,"archivedAt":null,"x":1},"context":{}}"#;
        assert!(matches!(
            inbox_receipt_of(extra, "d1", Some(true), None, None, None),
            Err(ServiceError::Unavailable(_))
        ));
    }

    #[test]
    fn inbox_mark_read_posts_verifies_and_reads_back() {
        let before = inbox_page_text(&inbox_row_text("d1", None, None), r#""records.read""#);
        let receipt = r#"{"data":{"id":"d1","readAt":1700000001000,"archivedAt":null},"context":{}}"#;
        let after = inbox_page_text(
            &inbox_row_text("d1", Some(1_700_000_001_000), None),
            r#""records.read""#,
        );
        let stub = StubSeq::new(&[(200, &before), (200, receipt), (200, &after)]);
        let got = run(seq_port(stub.clone()).set_inbox_state("d1", Some(true), None, "key-inbox-1"))
            .expect("mark read");
        assert_eq!(got.id, "d1");
        assert_eq!(got.read_at, Some(1_700_000_001_000));
        let calls = stub.calls();
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[1].0, "POST");
        assert!(calls[1].1.ends_with("/inbox/d1/state"));
        assert_eq!(calls[1].3, r#"{"read":true}"#);
        assert!(calls[1]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "key-inbox-1"));
    }

    #[test]
    fn inbox_archive_verifies_absence_on_read_back() {
        let before = inbox_page_text(&inbox_row_text("d1", None, None), r#""records.read""#);
        let receipt = r#"{"data":{"id":"d1","readAt":null,"archivedAt":1700000002000},"context":{}}"#;
        let empty = inbox_page_text("", r#""records.read""#);
        let stub = StubSeq::new(&[(200, &before), (200, receipt), (200, &empty)]);
        let got = run(seq_port(stub.clone()).set_inbox_state("d1", None, Some(true), "key-inbox-2"))
            .expect("archive");
        assert_eq!(got.archived_at, Some(1_700_000_002_000));
        assert_eq!(stub.calls().len(), 3);
        let still_there = StubSeq::new(&[(200, &before), (200, receipt), (200, &before)]);
        let err = run(seq_port(still_there).set_inbox_state("d1", None, Some(true), "key-inbox-3"))
            .expect_err("archive must verify absence");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn inbox_state_receipt_mismatch_and_forbidden_stop_after_post() {
        let before = inbox_page_text(&inbox_row_text("d1", None, None), r#""records.read""#);
        let wrong = r#"{"data":{"id":"d1","readAt":null,"archivedAt":null},"context":{}}"#;
        let stub = StubSeq::new(&[(200, &before), (200, wrong)]);
        let err = run(seq_port(stub.clone()).set_inbox_state("d1", Some(true), None, "key-inbox-4"))
            .expect_err("receipt mismatch");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        assert_eq!(stub.calls().len(), 2);
        let denied = StubSeq::new(&[
            (200, &before),
            (403, r#"{"error":{"code":"FORBIDDEN","message":"No permission."}}"#),
        ]);
        let err = run(seq_port(denied.clone()).set_inbox_state("d1", Some(true), None, "key-inbox-5"))
            .expect_err("denied");
        assert!(matches!(err, ServiceError::Forbidden));
        assert_eq!(denied.calls().len(), 2);
    }

    #[test]
    fn inbox_state_missing_delivery_and_local_validation_skip_network() {
        let empty = inbox_page_text("", r#""records.read""#);
        let stub = StubSeq::new(&[(200, &empty)]);
        let err = run(seq_port(stub.clone()).set_inbox_state("d9", Some(true), None, "key-inbox-6"))
            .expect_err("missing delivery");
        assert!(matches!(err, ServiceError::NotFound));
        assert_eq!(stub.calls().len(), 1);
        let stub = Stub::new(200, "{}");
        for (id, read, archived, key) in [
            ("", Some(true), None, "key-inbox-7"),
            ("d1", None, None, "key-inbox-7"),
            ("d1", Some(true), None, "  "),
        ] {
            let err = run(port(stub.clone()).set_inbox_state(id, read, archived, key))
                .expect_err("local validation");
            assert!(matches!(err, ServiceError::Invalid(_)));
        }
        assert!(stub.calls().is_empty());
    }

    fn stock_workspace_text(warehouses: &str, products: &str) -> String {
        format!(
            r#"{{"data":{{"companyId":"co1","available":true,"currency":null,"documentCurrency":"THB","contextKey":null,"unavailableReason":"selection-required","canPrepare":false,"canCreateWarehouse":true,"canCreateProduct":true,"selection":{{"warehouseId":null,"productId":null,"countDate":null}},"readiness":{{"schemaAvailable":true,"postingConfigured":true,"varianceAccountAvailable":false,"postingPeriodAvailable":false}},"branches":[{{"id":"br1","name":"Bangkok"}}],"warehouses":{warehouses},"products":{products},"record":null}},"context":{{}}}}"#
        )
    }

    #[test]
    fn stock_body_shapes_and_gaps() {
        let (body, code, name, branch) =
            stock_warehouse_body("  WH1 ", " Main warehouse ", "br1").expect("warehouse body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["code"], "WH1");
        assert_eq!(value["name"], "Main warehouse");
        assert_eq!(value["branchId"], "br1");
        assert!(value.get("status").is_none());
        assert_eq!(
            (code.as_str(), name.as_str(), branch.as_str()),
            ("WH1", "Main warehouse", "br1")
        );
        assert!(matches!(
            stock_warehouse_body("W", "Main warehouse", "br1"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            stock_warehouse_body("WH1", "x", "br1"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            stock_warehouse_body("WH1", "Main warehouse", "  "),
            Err(ServiceError::Invalid(_))
        ));

        let (body, sku, name, unit, tracking) =
            stock_product_body(" SKU1 ", " Filter ", "", " none ", " 12.5 ", 700)
                .expect("product body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["sku"], "SKU1");
        assert_eq!(value["name"], "Filter");
        assert_eq!(value["unit"], "each");
        assert_eq!(value["trackingMode"], "none");
        assert_eq!(value["price"], "12.5");
        assert_eq!(value["taxBps"], 700);
        assert_eq!(
            (
                sku.as_str(),
                name.as_str(),
                unit.as_str(),
                tracking.as_str()
            ),
            ("SKU1", "Filter", "each", "none")
        );
        assert!(matches!(
            stock_product_body("SKU1", "Filter", "each", "batch", "1", 0),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            stock_product_body("SKU1", "Filter", "each", "none", "1.234", 0),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            stock_product_body("SKU1", "Filter", "each", "none", "12.", 0),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            stock_product_body("SKU1", "Filter", "each", "none", "1", 10_001),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            stock_product_body("S", "Filter", "each", "none", "1", 0),
            Err(ServiceError::Invalid(_))
        ));
    }

    #[test]
    fn stock_master_receipt_binds_kind_and_key() {
        let ok: Value = serde_json::json!({"id": "warehouses-k1", "version": 1});
        let receipt = stock_master_receipt(&ok, "warehouses", "k1").expect("receipt");
        assert_eq!(receipt.id, "warehouses-k1");
        assert_eq!(receipt.version, 1);
        let foreign: Value = serde_json::json!({"id": "products-k1", "version": 1});
        assert!(matches!(
            stock_master_receipt(&foreign, "warehouses", "k1"),
            Err(ServiceError::Unavailable(_))
        ));
        let extra: Value =
            serde_json::json!({"id": "warehouses-k1", "version": 1, "status": "active"});
        assert!(matches!(
            stock_master_receipt(&extra, "warehouses", "k1"),
            Err(ServiceError::Unavailable(_))
        ));
        let version: Value = serde_json::json!({"id": "warehouses-k1", "version": 2});
        assert!(matches!(
            stock_master_receipt(&version, "warehouses", "k1"),
            Err(ServiceError::Unavailable(_))
        ));
    }

    #[test]
    fn create_stock_warehouse_posts_verifies_and_reads_back() {
        let saved = stock_workspace_text(
            r#"[{"id":"warehouses-k1","name":"Main warehouse","branchId":"br1"}]"#,
            "[]",
        );
        let stub = StubSeq::new(&[
            (200, r#"{"data":{"id":"warehouses-k1","version":1},"context":{}}"#),
            (200, saved.as_str()),
        ]);
        let receipt = run(
            seq_port(stub.clone())
                .create_stock_warehouse(" WH1 ", " Main warehouse ", "br1", "k1"),
        )
        .expect("warehouse created");
        assert_eq!(receipt.id, "warehouses-k1");
        assert_eq!(receipt.version, 1);
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0]
            .1
            .ends_with("/field-service/parts-setup/masters/warehouses"));
        assert!(calls[0]
            .2
            .iter()
            .any(|(key, value)| key.eq_ignore_ascii_case("idempotency-key") && value == "k1"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["code"], "WH1");
        assert_eq!(sent["name"], "Main warehouse");
        assert_eq!(sent["branchId"], "br1");
        assert_eq!(calls[1].0, "GET");
        assert!(calls[1].1.ends_with("/field-service/initial-physical-stock"));
    }

    #[test]
    fn create_stock_product_posts_verifies_and_reads_back() {
        let saved = stock_workspace_text(
            "[]",
            r#"[{"id":"products-k2","sku":"SKU1","name":"Filter","unit":"each","trackingMode":"lot"}]"#,
        );
        let stub = StubSeq::new(&[
            (201, r#"{"data":{"id":"products-k2","version":1},"context":{}}"#),
            (200, saved.as_str()),
        ]);
        let receipt = run(
            seq_port(stub.clone()).create_stock_product(
                " SKU1 ",
                " Filter ",
                "",
                "lot",
                "9.99",
                700,
                "k2",
            ),
        )
        .expect("product created");
        assert_eq!(receipt.id, "products-k2");
        assert_eq!(receipt.version, 1);
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0]
            .1
            .ends_with("/field-service/parts-setup/masters/products"));
        assert!(calls[0]
            .2
            .iter()
            .any(|(key, value)| key.eq_ignore_ascii_case("idempotency-key") && value == "k2"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["sku"], "SKU1");
        assert_eq!(sent["unit"], "each");
        assert_eq!(sent["trackingMode"], "lot");
        assert_eq!(sent["price"], "9.99");
        assert_eq!(sent["taxBps"], 700);
        assert_eq!(calls[1].0, "GET");
    }

    #[test]
    fn create_stock_master_rejects_mismatch_and_maps_denial() {
        let empty = stock_workspace_text("[]", "[]");
        let stub = StubSeq::new(&[
            (200, r#"{"data":{"id":"warehouses-k1","version":1},"context":{}}"#),
            (200, empty.as_str()),
        ]);
        let err = run(
            seq_port(stub.clone())
                .create_stock_warehouse("WH1", "Main warehouse", "br1", "k1"),
        )
        .expect_err("readback mismatch");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        assert_eq!(stub.calls().len(), 2);

        let stub = StubSeq::new(&[(
            200,
            r#"{"data":{"id":"warehouses-other","version":1},"context":{}}"#,
        )]);
        let err = run(
            seq_port(stub.clone())
                .create_stock_warehouse("WH1", "Main warehouse", "br1", "k1"),
        )
        .expect_err("foreign receipt");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        assert_eq!(stub.calls().len(), 1);

        let denied = Stub::new(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Stock assignment required."}}"#,
        );
        let err = run(
            port(denied).create_stock_product("SKU1", "Filter", "each", "none", "1.00", 0, "k9"),
        )
        .expect_err("denied");
        assert!(matches!(err, ServiceError::Forbidden));

        let conflict = Stub::new(
            409,
            r#"{"error":{"code":"SERVICE_INITIAL_PHYSICAL_STOCK_SETUP_REQUIRED","message":"Configure the posting mapping first."}}"#,
        );
        let err =
            run(port(conflict).create_stock_warehouse("WH1", "Main warehouse", "br1", "k9"))
                .expect_err("conflict");
        assert_eq!(
            err,
            ServiceError::Conflict(
                "Configure the posting mapping first.".to_owned(),
                Some("SERVICE_INITIAL_PHYSICAL_STOCK_SETUP_REQUIRED".to_owned())
            )
        );
    }

    #[test]
    fn create_stock_master_local_validation_skips_network() {
        let stub = Stub::new(200, "{}");
        let client = port(stub.clone());
        let err = run(client.create_stock_warehouse("W", "Main warehouse", "br1", "k1"))
            .expect_err("short code");
        assert!(matches!(err, ServiceError::Invalid(_)));
        let err = run(client.create_stock_warehouse("WH1", "Main warehouse", "br1", "  "))
            .expect_err("empty key");
        assert!(matches!(err, ServiceError::Invalid(_)));
        let err = run(client.create_stock_product("SKU1", "Filter", "each", "batch", "1", 0, "k1"))
            .expect_err("tracking");
        assert!(matches!(err, ServiceError::Invalid(_)));
        let err =
            run(client.create_stock_product("SKU1", "Filter", "each", "none", "1", 10_001, "k1"))
                .expect_err("tax");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
    }

    fn order_agreement_row() -> &'static str {
        r#"{"id":"agr1","title":"Annual cover","status":"active","version":2,"customer_id":"party1","customer_name":"Existing Co","branch_id":"br1","department_id":"dept1","asset_id":null,"asset_code":null,"start_date":"2026-01-01","end_date":"2026-12-31","currency":"THB","visit_rate_minor":150000,"warranty_discount_bps":500,"can_review":0,"can_activate":0,"can_reject":0,"can_retire":0,"can_request":1}"#
    }

    fn order_source_text(tickets: &str) -> String {
        format!(
            r#"{{"data":{{"agreements":[{agreement}],"orders":[],"customers":[],"assets":[{{"id":"asset1","code":"CMP-1","name":"Compressor","version":3,"branch_id":"br1","department_id":"dept1"}}],"tickets":[{tickets}],"people":[],"nodes":[],"referenceScope":{{"branchId":"br1","departmentId":"dept1"}},"workspaceKey":"wk1","canWrite":true,"canCreateAgreement":false,"canCreateOrder":true,"canUseParts":false,"canUseAssetReferences":true}},"context":{{}}}}"#,
            agreement = order_agreement_row(),
            tickets = tickets,
        )
    }

    fn order_readback_text() -> &'static str {
        r#"{"context":{"companyId":"co1"},"receipt":{"id":"service-order-k1","status":"open","version":1},"order":{"id":"service-order-k1","ticketId":"ticket1","ticketVersion":2,"agreementId":"agr1","agreementVersion":2,"customerId":"party1","assetId":null,"status":"open","version":1},"ticket":{"id":"ticket1","status":"open","version":2},"event":{"actorId":"user1","status":"open","version":1,"issue":"Compressor fault","site":"Plant 2","technicianId":"tech1","scheduledAt":null}}"#
    }

    #[test]
    fn order_create_body_field_shapes() {
        let (body, want) = order_create_body(
            " ticket1 ",
            2,
            " party1 ",
            " agr1 ",
            2,
            Some(" asset1 "),
            " Compressor fault ",
            " Plant 2 ",
            " tech1 ",
            Some(1_700_003_600_000),
        )
        .expect("order body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["ticketId"], "ticket1");
        assert_eq!(value["ticketVersion"], 2);
        assert_eq!(value["agreementId"], "agr1");
        assert_eq!(value["agreementVersion"], 2);
        assert_eq!(value["assetId"], "asset1");
        assert_eq!(value["issue"], "Compressor fault");
        assert_eq!(value["site"], "Plant 2");
        assert_eq!(value["technicianId"], "tech1");
        assert_eq!(value["scheduledAt"], 1_700_003_600_000_i64);
        assert!(value.get("entity").is_none());
        assert!(value.get("title").is_none());
        assert!(value.get("customerId").is_none());
        assert_eq!(want.status, "scheduled");

        let (body, want) = order_create_body(
            "ticket1", 2, "party1", "agr1", 2, None, "Compressor fault", "Plant 2", "tech1", None,
        )
        .expect("order body without optionals");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert!(value.get("assetId").is_none());
        assert!(value.get("scheduledAt").is_none());
        assert_eq!(want.status, "open");
        assert_eq!(want.asset_id, None);
    }

    #[test]
    fn order_create_body_rejects_local_gaps() {
        let ok = |ticket: &str,
                  ticket_version: i64,
                  customer: &str,
                  agreement: &str,
                  agreement_version: i64,
                  issue: &str,
                  site: &str,
                  technician: &str,
                  scheduled: Option<i64>| {
            order_create_body(
                ticket,
                ticket_version,
                customer,
                agreement,
                agreement_version,
                None,
                issue,
                site,
                technician,
                scheduled,
            )
        };
        assert!(matches!(
            ok("", 1, "party1", "agr1", 1, "Broken", "Shop", "tech1", None),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            ok("ticket1", 0, "party1", "agr1", 1, "Broken", "Shop", "tech1", None),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            ok("ticket1", 1, " ", "agr1", 1, "Broken", "Shop", "tech1", None),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            ok("ticket1", 1, "party1", "agr1", 0, "Broken", "Shop", "tech1", None),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            ok("ticket1", 1, "party1", "agr1", 1, "no", "Shop", "tech1", None),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            ok("ticket1", 1, "party1", "agr1", 1, "Broken", "no", "tech1", None),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            ok("ticket1", 1, "party1", "agr1", 1, "Broken", "Shop", "", None),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            ok("ticket1", 1, "party1", "agr1", 1, "Broken", "Shop", "tech1", Some(0)),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            ok(
                "ticket1",
                1,
                "party1",
                "agr1",
                1,
                "Broken",
                "Shop",
                "tech1",
                Some(9_007_199_254_740_992)
            ),
            Err(ServiceError::Invalid(_))
        ));
    }

    #[test]
    fn order_source_parses_tickets_agreements_and_flags() {
        let body = order_source_text(
            r#"{"id":"ticket1","title":"Compressor down","version":2,"customer_id":"party1","branch_id":"br1","department_id":"dept1"}"#,
        );
        let stub = Stub::new(200, &body);
        let source = run(port(stub).order_create_source()).expect("order source");
        assert!(source.can_create_order);
        assert!(source.can_use_asset_references);
        assert_eq!(source.tickets.len(), 1);
        assert_eq!(source.tickets[0].id, "ticket1");
        assert_eq!(source.tickets[0].title, "Compressor down");
        assert_eq!(source.tickets[0].version, 2);
        assert_eq!(source.tickets[0].customer_id, "party1");
        assert_eq!(source.tickets[0].branch_id, "br1");
        assert_eq!(source.tickets[0].department_id.as_deref(), Some("dept1"));
        assert_eq!(source.agreements.len(), 1);
        assert_eq!(source.agreements[0].id, "agr1");
        assert_eq!(source.assets.len(), 1);
        assert_eq!(source.assets[0].code, "CMP-1");
    }

    #[test]
    fn order_source_malformed_fails_closed() {
        let missing = order_source_text("").replace(r#""tickets":[],"#, "");
        let err = run(port(Stub::new(200, &missing)).order_create_source())
            .expect_err("missing tickets");
        assert!(matches!(err, ServiceError::Unavailable(_)));

        let bad_ticket = order_source_text(
            r#"{"id":"ticket1","title":"Compressor down","version":0,"customer_id":"party1","branch_id":"br1","department_id":null}"#,
        );
        let err = run(port(Stub::new(200, &bad_ticket)).order_create_source())
            .expect_err("zero ticket version");
        assert!(matches!(err, ServiceError::Unavailable(_)));

        let foreign = order_source_text(
            r#"{"id":"ticket1","version":2,"customer_id":"party1","branch_id":"br1","department_id":null}"#,
        );
        let err = run(port(Stub::new(200, &foreign)).order_create_source())
            .expect_err("ticket without title");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn order_source_stale_company_context_fails_closed() {
        let context = Context::new(
            "co1",
            "asg1",
            7,
            3,
            Some("bkk".to_owned()),
            Some("field".to_owned()),
        )
        .expect("context");
        let matching = order_source_text("")
            .replace(r#""context":{}"#, r#""context":{"companyId":"co1"}"#);
        run(
            port(Stub::new(200, &matching))
                .with_context(context.clone())
                .order_create_source(),
        )
        .expect("matching source");
        let stale = matching.replace(r#""companyId":"co1""#, r#""companyId":"co2""#);
        let err = run(
            port(Stub::new(200, &stale))
                .with_context(context)
                .order_create_source(),
        )
        .expect_err("stale company");
        assert_eq!(
            err,
            ServiceError::Unavailable("malformed service order source".to_owned())
        );
    }

    #[test]
    fn agreement_workspace_stale_context_fails_closed() {
        let context = Context::new(
            "co1",
            "asg1",
            7,
            3,
            Some("bkk".to_owned()),
            Some("field".to_owned()),
        )
        .expect("context");
        let matching = order_source_text("").replace(
            r#""context":{}"#,
            r#""context":{"userId":"user1","holdingId":"holding1","companyId":"co1","branchId":"br1","departmentId":"dept1","branchSlug":"bkk","departmentSlug":"field","assignmentId":"asg1","assignmentVersion":3,"revision":7,"role":"worker","assignmentScopeKind":"department","modules":["field_service"],"permissions":["records.read"],"expiresAt":1800000000000}"#,
        );
        let stub = Stub::new(200, &matching);
        let workspace = run(
            port(stub.clone())
                .with_context(context.clone())
                .get_agreement_workspace(),
        )
        .expect("matching workspace");
        assert_eq!(workspace.scope_branch_id.as_deref(), Some("br1"));
        assert_eq!(workspace.scope_department_id.as_deref(), Some("dept1"));
        assert_eq!(stub.calls().len(), 1);
        let stale_slug = matching.replace(r#""branchSlug":"bkk""#, r#""branchSlug":"hn""#);
        let err = run(
            port(Stub::new(200, &stale_slug))
                .with_context(context.clone())
                .get_agreement_workspace(),
        )
        .expect_err("stale branch slug");
        assert_eq!(
            err,
            ServiceError::Unavailable("malformed agreement workspace".to_owned())
        );
        let stale_scope = matching.replace(
            r#""companyId":"co1","branchId":"br1""#,
            r#""companyId":"co1","branchId":"br2""#,
        );
        let err = run(
            port(Stub::new(200, &stale_scope))
                .with_context(context.clone())
                .get_agreement_workspace(),
        )
        .expect_err("stale scope branch");
        assert_eq!(
            err,
            ServiceError::Unavailable("malformed agreement workspace".to_owned())
        );
        let absent = order_source_text("").replace(r#","context":{}"#, "");
        let null_context =
            order_source_text("").replace(r#""context":{}"#, r#""context":null"#);
        let string_context =
            order_source_text("").replace(r#""context":{}"#, r#""context":"x""#);
        let stale_company = matching.replace(r#""companyId":"co1""#, r#""companyId":"co2""#);
        for body in [
            absent,
            null_context,
            string_context,
            order_source_text(""),
            stale_company,
        ] {
            let err = run(
                port(Stub::new(200, &body))
                    .with_context(context.clone())
                    .get_agreement_workspace(),
            )
            .expect_err("malformed envelope context");
            assert_eq!(
                err,
                ServiceError::Unavailable("malformed agreement workspace".to_owned())
            );
        }
        let err = run(port(Stub::new(200, &matching)).get_agreement_workspace())
            .expect_err("matching envelope without client context");
        assert_eq!(
            err,
            ServiceError::Unavailable("malformed agreement workspace".to_owned())
        );
    }

    #[test]
    fn create_order_posts_then_reads_back() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"service-order-k1","status":"open","version":1},"context":{}}"#,
            ),
            (200, order_readback_text()),
        ]);
        let receipt = run(seq_port(stub.clone()).create_order(
            " ticket1 ",
            2,
            " party1 ",
            " agr1 ",
            2,
            None,
            " Compressor fault ",
            " Plant 2 ",
            " tech1 ",
            None,
            "k1",
        ))
        .expect("order created");
        assert_eq!(receipt.id, "service-order-k1");
        assert_eq!(receipt.status, "open");
        assert_eq!(receipt.version, 1);
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0]
            .1
            .ends_with("/api/v1/holdings/acme/field-service"));
        assert!(calls[0]
            .2
            .iter()
            .any(|(name, value)| name.eq_ignore_ascii_case("idempotency-key") && value == "k1"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["ticketId"], "ticket1");
        assert_eq!(sent["ticketVersion"], 2);
        assert_eq!(sent["agreementId"], "agr1");
        assert_eq!(sent["issue"], "Compressor fault");
        assert!(sent.get("entity").is_none());
        assert_eq!(calls[1].0, "GET");
        assert!(calls[1].1.ends_with("/field-service/orders/k1"));
    }

    #[test]
    fn create_order_validation_and_denial_stop_after_post() {
        let stub = Stub::new(200, "{}");
        let err = run(port(stub.clone()).create_order(
            "ticket1", 2, "party1", "agr1", 2, None, "no", "Plant 2", "tech1", None, "k1",
        ))
        .expect_err("short issue");
        assert!(matches!(err, ServiceError::Invalid(_)));
        let err = run(port(stub.clone()).create_order(
            "ticket1", 2, "party1", "agr1", 2, None, "Broken", "Plant 2", "tech1", None, " ",
        ))
        .expect_err("empty key");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());

        let denied = Stub::new(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Field service write required."}}"#,
        );
        let err = run(port(denied).create_order(
            "ticket1", 2, "party1", "agr1", 2, None, "Broken", "Plant 2", "tech1", None, "k1",
        ))
        .expect_err("denied");
        assert!(matches!(err, ServiceError::Forbidden));

        let conflict = StubSeq::new(&[(
            409,
            r#"{"error":{"code":"CONFLICT","message":"The record changed, a reference is unavailable, or this value already exists. Refresh and review again."}}"#,
        )]);
        let err = run(seq_port(conflict.clone()).create_order(
            "ticket1", 2, "party1", "agr1", 2, None, "Broken", "Plant 2", "tech1", None, "k1",
        ))
        .expect_err("conflict");
        assert!(matches!(err, ServiceError::Conflict(..)));
        assert_eq!(conflict.calls().len(), 1);
    }

    #[test]
    fn create_order_result_unknown_on_mismatch() {
        let stub = StubSeq::new(&[(
            200,
            r#"{"data":{"id":"service-order-other","status":"open","version":1},"context":{}}"#,
        )]);
        let err = run(seq_port(stub.clone()).create_order(
            "ticket1", 2, "party1", "agr1", 2, None, "Broken", "Plant 2", "tech1", None, "k1",
        ))
        .expect_err("foreign receipt");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        assert_eq!(stub.calls().len(), 1);

        let readback = order_readback_text().replace(r#""customerId":"party1""#, r#""customerId":"party2""#);
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"service-order-k1","status":"open","version":1},"context":{}}"#,
            ),
            (200, readback.as_str()),
        ]);
        let err = run(seq_port(stub.clone()).create_order(
            "ticket1", 2, "party1", "agr1", 2, None, "Compressor fault", "Plant 2", "tech1", None,
            "k1",
        ))
        .expect_err("readback customer mismatch");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        assert_eq!(stub.calls().len(), 2);

        let missing = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"service-order-k1","status":"open","version":1},"context":{}}"#,
            ),
            (
                404,
                r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
            ),
        ]);
        let err = run(seq_port(missing.clone()).create_order(
            "ticket1", 2, "party1", "agr1", 2, None, "Compressor fault", "Plant 2", "tech1", None,
            "k1",
        ))
        .expect_err("readback missing");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        assert_eq!(missing.calls().len(), 2);
    }

    #[test]
    fn create_order_readback_denial_is_saved_but_unverified() {
        for (status, body) in [
            (403, r#"{"error":{"code":"FORBIDDEN","message":"Denied."}}"#),
            (409, r#"{"error":{"code":"CONFLICT","message":"Stale."}}"#),
        ] {
            let stub = StubSeq::new(&[
                (
                    200,
                    r#"{"data":{"id":"service-order-k1","status":"open","version":1},"context":{}}"#,
                ),
                (status, body),
            ]);
            let err = run(seq_port(stub.clone()).create_order(
                "ticket1",
                2,
                "party1",
                "agr1",
                2,
                None,
                "Compressor fault",
                "Plant 2",
                "tech1",
                None,
                "k1",
            ))
            .expect_err("readback denial");
            assert_eq!(
                err,
                ServiceError::Unavailable(
                    "Saved, but the service order receipt could not be verified. Refresh the jobs list."
                        .to_owned()
                )
            );
            assert_eq!(stub.calls().len(), 2);
        }
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"service-order-k1","status":"open","version":1},"context":{}}"#,
            ),
            (
                401,
                r#"{"error":{"code":"UNAUTHORIZED","message":"Sign in."}}"#,
            ),
        ]);
        let err = run(seq_port(stub.clone()).create_order(
            "ticket1",
            2,
            "party1",
            "agr1",
            2,
            None,
            "Compressor fault",
            "Plant 2",
            "tech1",
            None,
            "k1",
        ))
        .expect_err("readback unauthorized");
        assert_eq!(err, ServiceError::Unauthorized);
        assert_eq!(stub.calls().len(), 2);
    }

    #[test]
    fn create_order_replay_same_key_same_receipt() {
        let run_once = || {
            let stub = StubSeq::new(&[
                (
                    200,
                    r#"{"data":{"id":"service-order-k1","status":"open","version":1},"context":{}}"#,
                ),
                (200, order_readback_text()),
            ]);
            run(seq_port(stub.clone()).create_order(
                "ticket1", 2, "party1", "agr1", 2, None, "Compressor fault", "Plant 2", "tech1",
                None, "k1",
            ))
            .expect("order replay")
        };
        let first = run_once();
        let second = run_once();
        assert_eq!(first, second);
        assert_eq!(first.id, "service-order-k1");
    }

    #[test]
    fn create_order_posts_then_reads_back_with_stamped_actor() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"service-order-k1","status":"open","version":1},"context":{}}"#,
            ),
            (200, order_readback_text()),
        ]);
        let receipt = run(
            seq_port(stub.clone())
                .with_context_user("user1")
                .create_order(
                    "ticket1",
                    2,
                    "party1",
                    "agr1",
                    2,
                    None,
                    "Compressor fault",
                    "Plant 2",
                    "tech1",
                    None,
                    "k1",
                ),
        )
        .expect("order created by stamped actor");
        assert_eq!(receipt.id, "service-order-k1");
        assert_eq!(receipt.status, "open");
        assert_eq!(receipt.version, 1);
        assert_eq!(stub.calls().len(), 2);
    }

    #[test]
    fn create_order_unverified_when_stored_actor_differs_from_stamped_user() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"service-order-k1","status":"open","version":1},"context":{}}"#,
            ),
            (200, order_readback_text()),
        ]);
        let err = run(
            seq_port(stub.clone())
                .with_context_user("user2")
                .create_order(
                    "ticket1",
                    2,
                    "party1",
                    "agr1",
                    2,
                    None,
                    "Compressor fault",
                    "Plant 2",
                    "tech1",
                    None,
                    "k1",
                ),
        )
        .expect_err("stored actor differs from stamped user");
        assert_eq!(
            err,
            ServiceError::Unavailable(
                "Saved, but the service order receipt could not be verified. Refresh the jobs list."
                    .to_owned()
            )
        );
        assert_eq!(stub.calls().len(), 2);
    }

    fn executive_query(metric: ExecutiveMetric) -> ExecutiveQuery {
        ExecutiveQuery {
            access_only: false,
            metric,
            breakdown: ExecutiveBreakdown::Default,
            from_at: 0,
            to_at: 86_400_000,
            search: String::new(),
            before: None,
            evidence_limit: None,
        }
    }

    #[test]
    fn executive_query_string_shapes() {
        assert_eq!(
            executive_query_string(&ExecutiveQuery::probe()),
            "accessOnly=true&metric=open-service-orders&fromAt=0&toAt=0"
        );
        assert_eq!(
            executive_query_string(&executive_query(ExecutiveMetric::Open)),
            "metric=open-service-orders&fromAt=0&toAt=86400000"
        );
        let mut billing = executive_query(ExecutiveMetric::Billing);
        billing.breakdown = ExecutiveBreakdown::Month;
        assert_eq!(
            executive_query_string(&billing),
            "metric=service-billing-releases&breakdown=month&fromAt=0&toAt=86400000"
        );
        let mut evidence = executive_query(ExecutiveMetric::Completion);
        evidence.search = "a b&c".to_owned();
        evidence.before = Some((1_700_000_000_000, "job 1".to_owned()));
        evidence.evidence_limit = Some(25);
        assert_eq!(
            executive_query_string(&evidence),
            "metric=field-visit-completion&fromAt=0&toAt=86400000&query=a%20b%26c&beforeAt=1700000000000&beforeId=job%201&evidenceLimit=25"
        );
    }

    #[test]
    fn executive_query_validation_mirrors_server_bounds() {
        assert!(executive_query(ExecutiveMetric::Open).validate().is_ok());
        let mut bad = executive_query(ExecutiveMetric::Open);
        bad.breakdown = ExecutiveBreakdown::Month;
        assert!(matches!(bad.validate(), Err(ServiceError::Invalid(_))));
        bad = executive_query(ExecutiveMetric::Billing);
        bad.breakdown = ExecutiveBreakdown::Technician;
        assert!(matches!(bad.validate(), Err(ServiceError::Invalid(_))));
        bad = executive_query(ExecutiveMetric::Open);
        bad.from_at = 1;
        assert!(matches!(bad.validate(), Err(ServiceError::Invalid(_))));
        bad = executive_query(ExecutiveMetric::Open);
        bad.to_at = -86_400_000;
        assert!(matches!(bad.validate(), Err(ServiceError::Invalid(_))));
        bad = executive_query(ExecutiveMetric::Open);
        bad.search = "job".to_owned();
        assert!(matches!(bad.validate(), Err(ServiceError::Invalid(_))));
        bad = executive_query(ExecutiveMetric::Completion);
        bad.evidence_limit = Some(0);
        assert!(matches!(bad.validate(), Err(ServiceError::Invalid(_))));
        bad = executive_query(ExecutiveMetric::Completion);
        bad.before = Some((1, String::new()));
        assert!(matches!(bad.validate(), Err(ServiceError::Invalid(_))));
        bad = executive_query(ExecutiveMetric::Completion);
        bad.search = "x".repeat(201);
        assert!(matches!(bad.validate(), Err(ServiceError::Invalid(_))));
        bad = ExecutiveQuery::probe();
        bad.evidence_limit = Some(25);
        assert!(matches!(bad.validate(), Err(ServiceError::Invalid(_))));
        let mut good = executive_query(ExecutiveMetric::Completion);
        good.breakdown = ExecutiveBreakdown::Technician;
        good.search = "scheduled".to_owned();
        good.before = Some((1_700_000_000_000, "job1".to_owned()));
        good.evidence_limit = Some(100);
        assert!(good.validate().is_ok());
    }

    #[test]
    fn executive_report_reads_aggregate_probe_and_evidence() {
        let aggregate = "{\"context\":{\"userId\":\"u1\"},\"data\":{\"raw\":[{\"label\":\"open\",\"value\":\"2\"}],\"sources\":[{\"label\":\"open\",\"id\":\"job1\",\"facts\":{\"id\":\"job1\",\"status\":\"open\",\"version\":3,\"created_at\":1,\"updated_at\":2},\"owner_kind\":\"field_service\",\"owner_id\":\"job1\",\"owner_args\":null}]}}";
        let stub = Stub::new(200, aggregate);
        let report = run(
            port(stub.clone())
                .executive_report(&executive_query(ExecutiveMetric::Open)),
        )
        .expect("aggregate");
        assert_eq!(
            report,
            ExecutiveReport::Aggregate {
                rows: vec![ExecutiveRow {
                    label: "open".to_owned(),
                    value: Some("2".to_owned()),
                    numerator: None,
                    denominator: None,
                }],
                sources: vec![ExecutiveSource {
                    label: "open".to_owned(),
                    id: "job1".to_owned(),
                    status: "open".to_owned(),
                    version: 3,
                }],
            }
        );
        let calls = stub.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0]
            .1
            .ends_with("/executive?metric=open-service-orders&fromAt=0&toAt=86400000"));

        let probe_stub = Stub::new(
            200,
            "{\"context\":{},\"data\":{\"available\":true}}",
        );
        assert_eq!(
            run(port(probe_stub).executive_report(&ExecutiveQuery::probe()))
                .expect("probe"),
            ExecutiveReport::Probe(true)
        );

        let mut evidence_query = executive_query(ExecutiveMetric::Completion);
        evidence_query.evidence_limit = Some(25);
        let evidence = "{\"context\":{},\"data\":{\"evidence\":[{\"id\":\"job1\",\"scheduled_at\":1700000000000,\"visit_completed_at\":null,\"status\":\"scheduled\",\"version\":2}]}}";
        assert_eq!(
            run(port(Stub::new(200, evidence)).executive_report(&evidence_query))
                .expect("evidence"),
            ExecutiveReport::Evidence(vec![ExecutiveEvidenceRow {
                id: "job1".to_owned(),
                status: "scheduled".to_owned(),
                scheduled_at: Some(1_700_000_000_000),
                visit_completed_at: None,
                version: 2,
            }])
        );
    }

    #[test]
    fn executive_report_malformed_fails_closed() {
        let cases = [
            (
                ExecutiveMetric::Open,
                "{\"context\":{},\"data\":{\"raw\":[],\"sources\":[]},\"extra\":1}",
            ),
            (
                ExecutiveMetric::Open,
                "{\"context\":{},\"data\":{\"evidence\":[]}}",
            ),
            (
                ExecutiveMetric::Open,
                "{\"context\":{},\"data\":{\"raw\":[{\"value\":\"1\"}],\"sources\":[]}}",
            ),
            (
                ExecutiveMetric::Completion,
                "{\"context\":{},\"data\":{\"raw\":[{\"label\":\"Field visits\",\"value\":\"2\"}],\"sources\":[]}}",
            ),
            (
                ExecutiveMetric::Open,
                "{\"context\":{},\"data\":{\"raw\":[],\"sources\":[{\"label\":\"open\",\"id\":\"job1\",\"facts\":{\"id\":\"job1\",\"status\":\"open\",\"version\":3,\"created_at\":1,\"updated_at\":2},\"owner_kind\":\"field_service\",\"owner_id\":\"job2\",\"owner_args\":null}]}}",
            ),
        ];
        for (metric, body) in cases {
            let err = run(port(Stub::new(200, body)).executive_report(&executive_query(metric)))
                .expect_err("malformed");
            assert!(matches!(err, ServiceError::Unavailable(_)), "{body}");
        }
        let mut evidence_query = executive_query(ExecutiveMetric::Completion);
        evidence_query.evidence_limit = Some(25);
        let err = run(
            port(Stub::new(
                200,
                "{\"context\":{},\"data\":{\"evidence\":[{\"id\":\"job1\",\"scheduled_at\":1,\"visit_completed_at\":null,\"status\":\"scheduled\",\"version\":2,\"extra\":1}]}}",
            ))
            .executive_report(&evidence_query),
        )
        .expect_err("evidence extra key");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn executive_report_denial_maps_and_local_validation_skips_network() {
        let forbidden = run(
            port(Stub::new(
                403,
                "{\"error\":{\"code\":\"FORBIDDEN\",\"message\":\"Denied.\"}}",
            ))
            .executive_report(&executive_query(ExecutiveMetric::Open)),
        )
        .expect_err("forbidden");
        assert!(matches!(forbidden, ServiceError::Forbidden));
        let invalid = run(
            port(Stub::new(
                422,
                "{\"error\":{\"code\":\"INVALID_FIELD_REPORT_QUERY\",\"message\":\"Bad report.\"}}",
            ))
            .executive_report(&executive_query(ExecutiveMetric::Open)),
        )
        .expect_err("invalid");
        assert!(matches!(invalid, ServiceError::Invalid(_)));
        let stub = Stub::new(200, "{}");
        let mut bad = executive_query(ExecutiveMetric::Open);
        bad.breakdown = ExecutiveBreakdown::Month;
        let err = run(port(stub.clone()).executive_report(&bad)).expect_err("local gap");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
    }

    const EVIDENCE_KEY: &str = "evidence-key-1";

    fn evidence_query() -> ExecutiveEvidenceQuery {
        ExecutiveEvidenceQuery {
            from: "2026-01-01".to_owned(),
            to: "2026-01-31".to_owned(),
            currency: "THB".to_owned(),
            search: " scheduled ".to_owned(),
            cursor: None,
            limit: 25,
        }
    }

    fn evidence_hash_text() -> String {
        "a".repeat(64)
    }

    fn evidence_search_text(has_more: bool, next_cursor: &str, items: &str) -> String {
        format!(
            r#"{{"context":{{}},"data":{{"provider":"field-service-orders","metric":"field-visit-completion","fields":["scheduled_at","visit_completed_at","status","version"],"items":{items},"hasMore":{has_more},"nextCursor":{next_cursor},"queryHash":"{}"}}}}"#,
            evidence_hash_text()
        )
    }

    fn evidence_item_text() -> &'static str {
        r#"{"id":"job1","label":"job1","summary":"scheduled · 2026-01-01T00:00:00.000 UTC","status":"scheduled","version":2,"href":"/field-service/job1"}"#
    }

    #[test]
    fn executive_evidence_body_shapes_and_gaps() {
        let body = executive_evidence_body(&evidence_query(), None).expect("search body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["metric"], "field-visit-completion");
        assert_eq!(value["filters"]["from"], "2026-01-01");
        assert_eq!(value["filters"]["to"], "2026-01-31");
        assert_eq!(value["filters"]["currency"], "THB");
        assert_eq!(value["query"], "scheduled");
        assert_eq!(value["limit"], 25);
        assert!(value["recordId"].is_null());
        assert!(value.get("cursor").is_none());
        let mut paged = evidence_query();
        paged.cursor = Some("opaque-cursor".to_owned());
        let paged_body = executive_evidence_body(&paged, None).expect("paged body");
        let paged_value: Value = serde_json::from_str(&paged_body).expect("json");
        assert_eq!(paged_value["cursor"], "opaque-cursor");
        let open_body =
            executive_evidence_body(&evidence_query(), Some("  job1  ")).expect("open body");
        let open_value: Value = serde_json::from_str(&open_body).expect("json");
        assert_eq!(open_value["recordId"], "job1");
        let mut paged_open = evidence_query();
        paged_open.cursor = Some("opaque-cursor".to_owned());
        let paged_open_body =
            executive_evidence_body(&paged_open, Some("job1")).expect("open body");
        let paged_open_value: Value = serde_json::from_str(&paged_open_body).expect("json");
        assert!(paged_open_value.get("cursor").is_none());
        assert!(matches!(
            executive_evidence_body(&evidence_query(), Some(&"x".repeat(201))),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            executive_evidence_body(&evidence_query(), Some("job\t1")),
            Err(ServiceError::Invalid(_))
        ));
        let mut bad = evidence_query();
        bad.currency = "thb".to_owned();
        assert!(matches!(
            executive_evidence_body(&bad, None),
            Err(ServiceError::Invalid(_))
        ));
        bad = evidence_query();
        bad.currency = "THBX".to_owned();
        assert!(matches!(
            executive_evidence_body(&bad, None),
            Err(ServiceError::Invalid(_))
        ));
        bad = evidence_query();
        bad.from = "2026-02-29".to_owned();
        assert!(matches!(
            executive_evidence_body(&bad, None),
            Err(ServiceError::Invalid(_))
        ));
        bad = evidence_query();
        bad.to = "2027-02-01".to_owned();
        assert!(matches!(
            executive_evidence_body(&bad, None),
            Err(ServiceError::Invalid(_))
        ));
        bad = evidence_query();
        bad.to = "2025-12-31".to_owned();
        assert!(matches!(
            executive_evidence_body(&bad, None),
            Err(ServiceError::Invalid(_))
        ));
        bad = evidence_query();
        bad.search = "é".repeat(101);
        assert!(matches!(
            executive_evidence_body(&bad, None),
            Err(ServiceError::Invalid(_))
        ));
        bad = evidence_query();
        bad.limit = 0;
        assert!(matches!(
            executive_evidence_body(&bad, None),
            Err(ServiceError::Invalid(_))
        ));
        bad = evidence_query();
        bad.limit = 51;
        assert!(matches!(
            executive_evidence_body(&bad, None),
            Err(ServiceError::Invalid(_))
        ));
        bad = evidence_query();
        bad.cursor = Some("x".repeat(2001));
        assert!(matches!(
            executive_evidence_body(&bad, None),
            Err(ServiceError::Invalid(_))
        ));
        bad = evidence_query();
        bad.cursor = Some("   ".to_owned());
        assert!(matches!(
            executive_evidence_body(&bad, None),
            Err(ServiceError::Invalid(_))
        ));
        bad = evidence_query();
        bad.cursor = Some("abc\tdef".to_owned());
        assert!(matches!(
            executive_evidence_body(&bad, None),
            Err(ServiceError::Invalid(_))
        ));
        bad = evidence_query();
        bad.cursor = Some(String::new());
        assert!(matches!(
            executive_evidence_body(&bad, None),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            executive_evidence_body(&evidence_query(), Some("  ")),
            Err(ServiceError::Invalid(_))
        ));
    }

    #[test]
    fn executive_evidence_search_posts_and_parses() {
        let items = format!("[{}]", evidence_item_text());
        let stub = Stub::new(200, &evidence_search_text(false, "null", &items));
        let found = run(port(stub.clone()).executive_evidence_search(&evidence_query(), EVIDENCE_KEY))
            .expect("search");
        assert_eq!(
            found,
            ExecutiveEvidenceSearch {
                items: vec![ExecutiveEvidenceItem {
                    id: "job1".to_owned(),
                    label: "job1".to_owned(),
                    summary: "scheduled · 2026-01-01T00:00:00.000 UTC".to_owned(),
                    status: "scheduled".to_owned(),
                    version: 2,
                    href: "/field-service/job1".to_owned(),
                }],
                has_more: false,
                next_cursor: None,
                query_hash: evidence_hash_text(),
            }
        );
        let calls = stub.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0]
            .1
            .ends_with("/field-service/executive-evidence/search"));
        assert!(calls[0]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == EVIDENCE_KEY));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["metric"], "field-visit-completion");
        assert_eq!(sent["query"], "scheduled");
    }

    #[test]
    fn executive_evidence_search_malformed_fails_closed() {
        let items = format!("[{}]", evidence_item_text());
        let cases = [
            evidence_search_text(false, "\"cursor\"", &items),
            evidence_search_text(true, "null", &items),
            evidence_search_text(false, "null", "[]").replace(
                "field-service-orders",
                "other-provider",
            ),
            evidence_search_text(false, "null", "[]").replace(
                "\"scheduled_at\",\"visit_completed_at\"",
                "\"scheduled_at\"",
            ),
            evidence_search_text(false, "null", "[]").replace(&evidence_hash_text(), "short"),
            evidence_search_text(
                false,
                "null",
                r#"[{"id":"job1","label":"job1","summary":"s","status":"scheduled","version":2,"href":"/field-service/other"}]"#,
            ),
            evidence_search_text(
                false,
                "null",
                r#"[{"id":"job1","label":"job1","summary":"s","status":"scheduled","version":2,"href":"/field-service/job1","extra":1}]"#,
            ),
            evidence_search_text(
                false,
                "null",
                r#"[{"id":"job1","label":"job1","summary":"s","status":"scheduled","version":0,"href":"/field-service/job1"}]"#,
            ),
        ];
        for body in cases {
            let err = run(
                port(Stub::new(200, &body)).executive_evidence_search(&evidence_query(), EVIDENCE_KEY),
            )
            .expect_err("malformed evidence");
            assert!(matches!(err, ServiceError::Unavailable(_)), "{body}");
        }
        let mut tight = evidence_query();
        tight.limit = 1;
        let two = format!("[{},{}]", evidence_item_text(), evidence_item_text());
        let err = run(
            port(Stub::new(
                200,
                &evidence_search_text(false, "null", &two),
            ))
            .executive_evidence_search(&tight, EVIDENCE_KEY),
        )
        .expect_err("over limit");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn executive_evidence_open_posts_and_parses() {
        let body = format!(
            r#"{{"context":{{}},"data":{{"provider":"field-service-orders","metric":"field-visit-completion","fields":["scheduled_at","visit_completed_at","status","version"],"record":{{"id":"job1","scheduled_at":1767225600000,"visit_completed_at":null,"status":"scheduled","version":2,"href":"/field-service/job1"}},"queryHash":"{}"}}}}"#,
            evidence_hash_text()
        );
        let stub = Stub::new(200, &body);
        let opened = run(
            port(stub.clone()).executive_evidence_open(&evidence_query(), "job1", EVIDENCE_KEY),
        )
        .expect("open");
        assert_eq!(
            opened,
            ExecutiveEvidenceOpen {
                record: ExecutiveEvidenceRecord {
                    id: "job1".to_owned(),
                    status: "scheduled".to_owned(),
                    scheduled_at: 1_767_225_600_000,
                    visit_completed_at: None,
                    version: 2,
                    href: "/field-service/job1".to_owned(),
                },
                query_hash: evidence_hash_text(),
            }
        );
        let calls = stub.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0]
            .1
            .ends_with("/field-service/executive-evidence/open"));
        assert!(calls[0]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == EVIDENCE_KEY));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["recordId"], "job1");
        let err = run(
            port(Stub::new(200, &body)).executive_evidence_open(&evidence_query(), "job2", EVIDENCE_KEY),
        )
        .expect_err("id mismatch");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn executive_evidence_denial_maps_and_local_validation_skips_network() {
        let forbidden = run(
            port(Stub::new(
                403,
                "{\"error\":{\"code\":\"EVIDENCE_FORBIDDEN\",\"message\":\"Not in this role.\"}}",
            ))
            .executive_evidence_search(&evidence_query(), EVIDENCE_KEY),
        )
        .expect_err("forbidden");
        assert!(matches!(forbidden, ServiceError::Forbidden));
        let missing = run(
            port(Stub::new(
                404,
                "{\"error\":{\"code\":\"EVIDENCE_NOT_FOUND\",\"message\":\"Not available.\"}}",
            ))
            .executive_evidence_open(&evidence_query(), "job9", EVIDENCE_KEY),
        )
        .expect_err("missing record");
        assert!(matches!(missing, ServiceError::NotFound));
        let stub = Stub::new(200, "{}");
        let mut bad = evidence_query();
        bad.currency = "usd".to_owned();
        let err = run(port(stub.clone()).executive_evidence_search(&bad, EVIDENCE_KEY)).expect_err("local gap");
        assert!(matches!(err, ServiceError::Invalid(_)));
        let err = run(
            port(stub.clone()).executive_evidence_open(&evidence_query(), "  ", EVIDENCE_KEY),
        )
        .expect_err("empty record");
        assert!(matches!(err, ServiceError::Invalid(_)));
        let err = run(port(stub.clone()).executive_evidence_search(&evidence_query(), "  "))
            .expect_err("blank key");
        assert!(matches!(err, ServiceError::Invalid(_)));
        let err = run(
            port(stub.clone()).executive_evidence_open(&evidence_query(), "job1", ""),
        )
        .expect_err("empty key");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
    }

    #[test]
    fn executive_evidence_open_extra_record_key_fails_closed() {
        let body = format!(
            r#"{{"context":{{}},"data":{{"provider":"field-service-orders","metric":"field-visit-completion","fields":["scheduled_at","visit_completed_at","status","version"],"record":{{"id":"job1","scheduled_at":1767225600000,"visit_completed_at":null,"status":"scheduled","version":2,"href":"/field-service/job1","extra":1}},"queryHash":"{}"}}}}"#,
            evidence_hash_text()
        );
        let err = run(
            port(Stub::new(200, &body)).executive_evidence_open(&evidence_query(), "job1", EVIDENCE_KEY),
        )
        .expect_err("extra record key");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        let body = format!(
            r#"{{"context":{{}},"data":{{"provider":"field-service-orders","metric":"field-visit-completion","fields":["scheduled_at","visit_completed_at","status","version"],"record":{{"id":"job1","scheduled_at":1767225600000,"visit_completed_at":null,"status":"scheduled","version":9007199254740992,"href":"/field-service/job1"}},"queryHash":"{}"}}}}"#,
            evidence_hash_text()
        );
        let err = run(
            port(Stub::new(200, &body)).executive_evidence_open(&evidence_query(), "job1", EVIDENCE_KEY),
        )
        .expect_err("oversized record version");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn executive_evidence_search_oversized_item_version_fails_closed() {
        let items = r#"[{"id":"job1","label":"job1","summary":"s","status":"scheduled","version":9007199254740992,"href":"/field-service/job1"}]"#;
        let err = run(
            port(Stub::new(
                200,
                &evidence_search_text(false, "null", items),
            ))
            .executive_evidence_search(&evidence_query(), EVIDENCE_KEY),
        )
        .expect_err("oversized item version");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    const PREREQ_KEY: &str =
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn prereq_text(charts: &str, accounts: &str, periods: &str, rates: &str) -> String {
        format!(
            r#"{{"data":{{"companyId":"co1","available":true,"configured":false,"contextKey":"{PREREQ_KEY}","canCreateChart":true,"canCreateAccount":true,"canCreatePeriod":true,"canConfirmRate":true,"charts":{charts},"accounts":{accounts},"periods":{periods},"rates":{rates},"unavailableReason":null}},"context":{{}}}}"#
        )
    }

    fn prereq_chart_row() -> &'static str {
        r#"{"id":"chart-1","name":"Main Chart","baseCurrency":"THB"}"#
    }

    #[test]
    fn http_get_parts_prerequisites_parse_and_unavailable_shape() {
        let body = prereq_text(
            &format!("[{}]", prereq_chart_row()),
            r#"[{"id":"acct-1","chartId":"chart-1","code":"1100","name":"Receivables","category":"asset","currency":"THB","controlKind":"receivable"}]"#,
            r#"[{"id":"period-1","name":"2026-01","startDate":"2026-01-01","endDate":"2026-01-31","state":"open","version":0}]"#,
            r#"[{"id":"fx-1","currency":"THB","effectiveDate":"2026-01-01","currencyPerUsd":"35.5","confirmedAt":1700000000000}]"#,
        );
        let stub = Stub::new(200, &body);
        let prereqs = run(port(stub.clone()).get_parts_prerequisites()).expect("prerequisites");
        assert_eq!(prereqs.company_id, "co1");
        assert!(prereqs.available);
        assert_eq!(prereqs.configured, Some(false));
        assert!(prereqs.can_create_chart && prereqs.can_confirm_rate);
        assert_eq!(prereqs.charts[0].base_currency, "THB");
        assert_eq!(prereqs.accounts[0].control_kind, "receivable");
        assert_eq!(prereqs.periods[0].state, "open");
        assert_eq!(prereqs.rates[0].currency_per_usd, "35.5");
        assert!(stub
            .calls()[0]
            .1
            .ends_with("/field-service/parts-setup/prerequisites"));
        let unavailable = r#"{"data":{"companyId":"co1","available":false,"configured":null,"contextKey":null,"canCreateChart":false,"canCreateAccount":false,"canCreatePeriod":false,"canConfirmRate":false,"charts":[],"accounts":[],"periods":[],"rates":[],"unavailableReason":"authority-required"},"context":{}}"#;
        let prereqs =
            run(port(Stub::new(200, unavailable)).get_parts_prerequisites()).expect("unavailable");
        assert!(!prereqs.available);
        assert_eq!(prereqs.unavailable_reason.as_deref(), Some("authority-required"));
        assert!(prereqs.charts.is_empty());
    }

    #[test]
    fn http_parts_prerequisites_malformed_fails_closed() {
        let missing_context = prereq_text("[]", "[]", "[]", "[]").replace(
            &format!(r#""contextKey":"{PREREQ_KEY}""#),
            r#""contextKey":null"#,
        );
        let err = run(port(Stub::new(200, &missing_context)).get_parts_prerequisites())
            .expect_err("missing context");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        let bad_reason = prereq_text("[]", "[]", "[]", "[]").replace(
            r#""unavailableReason":null"#,
            r#""unavailableReason":"mystery""#,
        );
        let err =
            run(port(Stub::new(200, &bad_reason)).get_parts_prerequisites()).expect_err("reason");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        let bad_period = prereq_text(
            "[]",
            "[]",
            r#"[{"id":"period-1","name":"2026-01","startDate":"2026-01-01","endDate":"2026-01-31","state":"open"}]"#,
            "[]",
        );
        let err = run(port(Stub::new(200, &bad_period)).get_parts_prerequisites())
            .expect_err("period version");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn http_configuration_scope_denied_is_unavailable_not_forbidden() {
        let body = r#"{"error":{"code":"FIELD_SERVICE_CONFIGURATION_SCOPE_CHANGED","message":"The configured Field Service scope changed."}}"#;
        let stub = Stub::new(403, body);
        let err = run(port(stub.clone()).get_parts_prerequisites()).expect_err("scope");
        assert_eq!(
            err,
            ServiceError::Unavailable("The configured Field Service scope changed.".to_owned())
        );
        assert_eq!(stub.calls().len(), 1);
        let err = run(port(Stub::new(403, body)).get_customer_preparation()).expect_err("scope");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        let denied = run(port(Stub::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"Denied."}}"#,
        ))
        .get_parts_prerequisites())
        .expect_err("forbidden");
        assert_eq!(denied, ServiceError::Forbidden);
    }

    #[test]
    fn http_package_required_is_unavailable_not_forbidden() {
        let body = r#"{"error":{"code":"PACKAGE_REQUIRED","message":"Current Service purchase history is required."}}"#;
        let stub = Stub::new(403, body);
        let err = run(port(stub.clone()).get_parts_prerequisites()).expect_err("package");
        assert_eq!(
            err,
            ServiceError::Unavailable("Current Service purchase history is required.".to_owned())
        );
        assert_eq!(stub.calls().len(), 1);
        let err = run(port(Stub::new(403, body)).list_jobs()).expect_err("package jobs");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        let err =
            run(port(Stub::new(403, body)).get_customer_preparation()).expect_err("package prep");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        for (code, message) in [
            ("FORBIDDEN", "No permission."),
            ("PERMISSION_REQUIRED", "Stock assignment required."),
            (
                "FIELD_SERVICE_OWNER_REQUIRED",
                "The technician or an eligible reviewer must perform this action.",
            ),
            (
                "MODULE_UNAVAILABLE",
                "This module is unavailable for the current role.",
            ),
        ] {
            let denied = format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#);
            let err =
                run(port(Stub::new(403, &denied)).get_parts_prerequisites()).expect_err("denied");
            assert_eq!(err, ServiceError::Forbidden, "{code}");
        }
    }

    #[test]
    fn prereq_body_field_shapes() {
        let (body, name, currency, basis) =
            prereq_chart_body(PREREQ_KEY, " Main Chart ", "thb", None).expect("chart body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["expectedVersion"], 0);
        assert_eq!(value["contextKey"], PREREQ_KEY);
        assert_eq!(value["input"]["name"], "Main Chart");
        assert_eq!(value["input"]["baseCurrency"], "THB");
        assert!(value["input"].get("accountingBasis").is_none());
        assert_eq!((name.as_str(), currency.as_str(), basis.as_str()), ("Main Chart", "THB", "IFRS"));
        let (body, ..) =
            prereq_chart_body(PREREQ_KEY, "Main Chart", "THB", Some(" GAAP ")).expect("basis");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["input"]["accountingBasis"], "GAAP");
        assert!(matches!(
            prereq_chart_body(PREREQ_KEY, "Main Chart", "TH", None),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            prereq_chart_body("short", "Main Chart", "THB", None),
            Err(ServiceError::Invalid(_))
        ));
        let (body, chart, code, _name, category, parent, currency, control, kind) =
            prereq_account_body(PREREQ_KEY, "chart-1", " 1100 ", "Receivables", "asset", None, None, false, None)
                .expect("account body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["input"]["chartId"], "chart-1");
        assert_eq!(value["input"]["code"], "1100");
        assert_eq!(value["input"]["isControl"], false);
        assert_eq!(value["input"]["controlKind"], "none");
        assert!(value["input"].get("currency").is_none());
        assert!(value["input"].get("parentId").is_none());
        assert_eq!(
            (chart.as_str(), code.as_str(), category.as_str(), kind.as_str()),
            ("chart-1", "1100", "asset", "none")
        );
        assert!(parent.is_none() && currency.is_none() && !control);
        assert!(matches!(
            prereq_account_body(PREREQ_KEY, "chart-1", "1100", "R", "bogus", None, None, false, None),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            prereq_account_body(PREREQ_KEY, "chart-1", "1100", "R", "asset", None, None, false, Some("bogus")),
            Err(ServiceError::Invalid(_))
        ));
        let (body, name, start, end) =
            prereq_period_body(PREREQ_KEY, "2026-01", "2026-01-01", "2026-01-31").expect("period");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["input"]["startDate"], "2026-01-01");
        assert_eq!((name.as_str(), start.as_str(), end.as_str()), ("2026-01", "2026-01-01", "2026-01-31"));
        assert!(matches!(
            prereq_period_body(PREREQ_KEY, "2026-01", "2026-02-01", "2026-01-01"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            prereq_period_body(PREREQ_KEY, "2026-01", "2026-02-29", "2026-03-01"),
            Err(ServiceError::Invalid(_))
        ));
        let (body, currency, date, rate) =
            prereq_rate_body(PREREQ_KEY, "THB", "2026-01-01", "35.50", Some(" Jan ")).expect("rate");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["input"]["currencyPerUsd"], "35.50");
        assert_eq!(value["input"]["note"], "Jan");
        assert_eq!(
            (currency.as_str(), date.as_str(), rate.as_str()),
            ("THB", "2026-01-01", "35.50")
        );
        assert!(matches!(
            prereq_rate_body(PREREQ_KEY, "USD", "2026-01-01", "1", None),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            prereq_rate_body(PREREQ_KEY, "thb", "2026-01-01", "35", None),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            prereq_rate_body(PREREQ_KEY, "THB", "2026-01-01", "0.00", None),
            Err(ServiceError::Invalid(_))
        ));
    }

    #[test]
    fn http_create_parts_chart_posts_verifies_and_reads_back() {
        let saved = prereq_text(&format!("[{}]", prereq_chart_row()), "[]", "[]", "[]");
        let stub = StubSeq::new(&[
            (
                201,
                r#"{"data":{"id":"chart-1","name":"Main Chart","baseCurrency":"THB","accountingBasis":"IFRS","companyId":"co1","version":1},"context":{}}"#,
            ),
            (200, saved.as_str()),
        ]);
        let receipt = run(
            seq_port(stub.clone()).create_parts_chart(PREREQ_KEY, "Main Chart", "thb", None, "k1"),
        )
        .expect("chart created");
        assert_eq!(receipt.id, "chart-1");
        assert_eq!(receipt.accounting_basis, "IFRS");
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert!(calls[0].1.ends_with("/field-service/parts-setup/charts"));
        assert!(calls[0].3.contains(r#""expectedVersion":0"#));
        assert_eq!(calls[1].0, "GET");
    }

    #[test]
    fn http_create_parts_chart_validation_forbidden_and_replay() {
        let quiet = Stub::new(200, "{}");
        let err = run(
            port(quiet.clone()).create_parts_chart(PREREQ_KEY, "Main Chart", "THB", None, "  "),
        )
        .expect_err("key required");
        assert!(matches!(err, ServiceError::Invalid(_)));
        let err = run(
            port(quiet.clone()).create_parts_chart("bad-key", "Main Chart", "THB", None, "k1"),
        )
        .expect_err("context");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(quiet.calls().is_empty());
        let denied = StubSeq::new(&[(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"Denied."}}"#,
        )]);
        let err = run(
            seq_port(denied.clone())
                .create_parts_chart(PREREQ_KEY, "Main Chart", "THB", None, "k1"),
        )
        .expect_err("forbidden");
        assert!(matches!(err, ServiceError::Forbidden));
        assert_eq!(denied.calls().len(), 1);
        let saved = prereq_text(&format!("[{}]", prereq_chart_row()), "[]", "[]", "[]");
        let receipt = r#"{"data":{"id":"chart-1","name":"Main Chart","baseCurrency":"THB","accountingBasis":"IFRS","companyId":"co1","version":1},"context":{}}"#;
        let stub = StubSeq::new(&[
            (201, receipt),
            (200, saved.as_str()),
            (201, receipt),
            (200, saved.as_str()),
        ]);
        let first = run(seq_port(stub.clone()).create_parts_chart(
            PREREQ_KEY, "Main Chart", "THB", None, "k1",
        ))
        .expect("first");
        let second = run(seq_port(stub.clone()).create_parts_chart(
            PREREQ_KEY, "Main Chart", "THB", None, "k1",
        ))
        .expect("replay");
        assert_eq!(first, second);
        assert_eq!(stub.calls().len(), 4);
    }

    #[test]
    fn http_create_parts_chart_result_unknown_on_mismatch() {
        let wrong_basis = StubSeq::new(&[(
            201,
            r#"{"data":{"id":"chart-1","name":"Main Chart","baseCurrency":"THB","accountingBasis":"GAAP","companyId":"co1","version":1},"context":{}}"#,
        )]);
        let err = run(
            seq_port(wrong_basis.clone()).create_parts_chart(PREREQ_KEY, "Main Chart", "THB", None, "k1"),
        )
        .expect_err("basis mismatch");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        assert_eq!(wrong_basis.calls().len(), 1);
        let receipt = r#"{"data":{"id":"chart-1","name":"Main Chart","baseCurrency":"THB","accountingBasis":"IFRS","companyId":"co1","version":1},"context":{}}"#;
        let missing = StubSeq::new(&[(201, receipt), (200, prereq_text("[]", "[]", "[]", "[]").as_str())]);
        let err = run(seq_port(missing).create_parts_chart(PREREQ_KEY, "Main Chart", "THB", None, "k1"))
            .expect_err("readback missing");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn http_create_parts_account_posts_verifies_and_reads_back() {
        let saved = prereq_text(
            &format!("[{}]", prereq_chart_row()),
            r#"[{"id":"acct-1","chartId":"chart-1","code":"1100","name":"Receivables","category":"asset","currency":"THB","controlKind":"receivable"}]"#,
            "[]",
            "[]",
        );
        let stub = StubSeq::new(&[
            (
                201,
                r#"{"data":{"id":"acct-1","chartId":"chart-1","code":"1100","name":"Receivables","category":"asset","isControl":true,"controlKind":"receivable","companyId":"co1","currency":"THB","version":1},"context":{}}"#,
            ),
            (200, saved.as_str()),
        ]);
        let receipt = run(seq_port(stub.clone()).create_parts_account(
            PREREQ_KEY,
            "chart-1",
            "1100",
            "Receivables",
            "asset",
            None,
            None,
            true,
            Some("receivable"),
            "k1",
        ))
        .expect("account created");
        assert_eq!(receipt.currency, "THB");
        assert!(receipt.is_control);
        assert!(receipt.parent_id.is_none());
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert!(calls[0].1.ends_with("/field-service/parts-setup/accounts"));
        let wrong_currency = StubSeq::new(&[
            (
                201,
                r#"{"data":{"id":"acct-1","chartId":"chart-1","code":"1100","name":"Receivables","category":"asset","isControl":true,"controlKind":"receivable","companyId":"co1","currency":"USD","version":1},"context":{}}"#,
            ),
            (200, saved.as_str()),
        ]);
        let err = run(seq_port(wrong_currency).create_parts_account(
            PREREQ_KEY,
            "chart-1",
            "1100",
            "Receivables",
            "asset",
            None,
            None,
            true,
            Some("receivable"),
            "k1",
        ))
        .expect_err("currency mismatch");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn http_create_parts_period_and_rate_post_and_read_back() {
        let saved_period = prereq_text(
            "[]",
            "[]",
            r#"[{"id":"period-1","name":"2026-01","startDate":"2026-01-01","endDate":"2026-01-31","state":"open","version":0}]"#,
            "[]",
        );
        let stub = StubSeq::new(&[
            (
                201,
                r#"{"data":{"id":"period-1","name":"2026-01","startDate":"2026-01-01","endDate":"2026-01-31","state":"open","companyId":"co1","version":0},"context":{}}"#,
            ),
            (200, saved_period.as_str()),
        ]);
        let receipt = run(seq_port(stub.clone()).create_parts_period(
            PREREQ_KEY,
            "2026-01",
            "2026-01-01",
            "2026-01-31",
            "k1",
        ))
        .expect("period created");
        assert_eq!(receipt.version, 0);
        assert!(stub.calls()[0]
            .1
            .ends_with("/field-service/parts-setup/periods"));
        let quiet = Stub::new(200, "{}");
        let err = run(port(quiet.clone()).create_parts_period(
            PREREQ_KEY,
            "2026-01",
            "2026-02-01",
            "2026-01-01",
            "k1",
        ))
        .expect_err("end before start");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(quiet.calls().is_empty());
        let saved_rate = prereq_text(
            "[]",
            "[]",
            "[]",
            r#"[{"id":"fx-1","currency":"THB","effectiveDate":"2026-01-01","currencyPerUsd":"35.5","confirmedAt":1700000000000}]"#,
        );
        let stub = StubSeq::new(&[
            (
                201,
                r#"{"data":{"id":"fx-1","currency":"THB","effectiveDate":"2026-01-01","currencyPerUsd":"35.50","confirmedAt":1700000000000},"context":{}}"#,
            ),
            (200, saved_rate.as_str()),
        ]);
        let receipt = run(seq_port(stub.clone()).confirm_parts_rate(
            PREREQ_KEY,
            "THB",
            "2026-01-01",
            "35.50",
            None,
            "k1",
        ))
        .expect("rate confirmed");
        assert_eq!(receipt.confirmed_at, 1_700_000_000_000);
        assert!(stub.calls()[0]
            .1
            .ends_with("/field-service/parts-setup/rates"));
        let err = run(port(Stub::new(200, "{}")).confirm_parts_rate(
            PREREQ_KEY,
            "USD",
            "2026-01-01",
            "1",
            None,
            "k1",
        ))
        .expect_err("usd rate");
        assert!(matches!(err, ServiceError::Invalid(_)));
    }

    fn visit_set_text(state: &str, link_state: &str, source_state: &str, source_id: &str) -> String {
        format!(
            r#"{{"id":"set-1","targetType":"field_service_visit","targetId":"job1","componentKind":"record","componentRef":null,"purposeKey":"site_photo","expectedTargetVersion":3,"policyVersion":1,"classification":"internal","requiredCount":0,"maxFiles":10,"state":"{state}","createdAt":1700000000000,"updatedAt":1700000000000,"links":[{{"id":"link-1","sourceId":{source_id},"filename":"site.jpg","mediaType":"image/jpeg","bytes":12,"sourceState":"{source_state}","linkState":"{link_state}","caption":null,"previewAvailable":true,"createdAt":1700000000000,"expiresAt":1700001000000,"boundAt":null}}]}}"#
        )
    }

    fn visit_empty_set_text() -> &'static str {
        r#"{"id":"set-1","targetType":"field_service_visit","targetId":"job1","componentKind":"record","componentRef":null,"purposeKey":"site_photo","expectedTargetVersion":3,"policyVersion":1,"classification":"internal","requiredCount":0,"maxFiles":10,"state":"draft","createdAt":1700000000000,"updatedAt":1700000000000,"links":[]}"#
    }

    #[derive(Clone)]
    struct BytesStub {
        log: Arc<Mutex<Vec<(String, Vec<(String, String)>, Vec<u8>)>>>,
        reply: Arc<(u16, String)>,
    }

    impl BytesStub {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                reply: Arc::new((status, body.to_owned())),
            }
        }

        fn calls(&self) -> Vec<(String, Vec<(String, String)>, Vec<u8>)> {
            self.log.lock().expect("bytes lock").clone()
        }
    }

    impl BytesTransport for BytesStub {
        fn put_bytes(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &[u8],
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("bytes lock").push((
                url.to_owned(),
                headers.to_vec(),
                body.to_vec(),
            ));
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
        }
    }

    #[derive(Clone)]
    struct DownloadStub {
        reply: Arc<Result<BinaryResponse, String>>,
        available: bool,
        gets: Arc<Mutex<Vec<(String, Vec<(String, String)>)>>>,
        saved: Arc<Mutex<Vec<(String, Vec<u8>)>>>,
    }

    impl DownloadStub {
        fn new(reply: Result<BinaryResponse, String>, available: bool) -> Self {
            Self {
                reply: Arc::new(reply),
                available,
                gets: Arc::new(Mutex::new(Vec::new())),
                saved: Arc::new(Mutex::new(Vec::new())),
            }
        }

        fn gets(&self) -> Vec<(String, Vec<(String, String)>)> {
            self.gets.lock().expect("gets lock").clone()
        }

        fn saved(&self) -> Vec<(String, Vec<u8>)> {
            self.saved.lock().expect("saved lock").clone()
        }
    }

    impl BytesTransport for DownloadStub {
        fn put_bytes(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &[u8],
        ) -> Result<TransportResponse, String> {
            Err("Visit download refused.".to_owned())
        }

        fn get_bytes(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<BinaryResponse, String> {
            self.gets
                .lock()
                .expect("gets lock")
                .push((url.to_owned(), headers.to_vec()));
            match self.reply.as_ref() {
                Ok(reply) => Ok(reply.clone()),
                Err(error) => Err(error.clone()),
            }
        }

        fn save_bytes(&self, name: &str, body: &[u8]) -> Result<(), String> {
            self.saved
                .lock()
                .expect("saved lock")
                .push((name.to_owned(), body.to_vec()));
            Ok(())
        }

        fn download_available(&self) -> bool {
            self.available
        }
    }

    fn visit_download_link() -> VisitLink {
        VisitLink {
            id: "link-1".to_owned(),
            source_id: Some("src-1".to_owned()),
            filename: "site.jpg".to_owned(),
            media_type: "image/jpeg".to_owned(),
            bytes: Some(3),
            source_state: Some("available".to_owned()),
            link_state: "bound".to_owned(),
            caption: None,
            preview_available: true,
            created_at: 1700000000000,
            expires_at: 1700001000000,
            bound_at: None,
        }
    }

    fn visit_download_reply() -> BinaryResponse {
        BinaryResponse {
            status: 200,
            headers: vec![
                ("content-type".to_owned(), "image/jpeg".to_owned()),
                ("content-length".to_owned(), "3".to_owned()),
                ("cache-control".to_owned(), "private, no-store".to_owned()),
                ("x-content-type-options".to_owned(), "nosniff".to_owned()),
                (
                    "content-disposition".to_owned(),
                    "attachment; filename*=UTF-8''site.jpg".to_owned(),
                ),
                (
                    "x-erpx-checksum-sha256".to_owned(),
                    "c35b21d6ca39aa7cc3b79a705d989f1a6e88b99ab43988d74048799e3db926a3"
                        .to_owned(),
                ),
            ],
            body: b"pdf".to_vec(),
        }
    }

    fn visit_download_port(stub: DownloadStub) -> HttpServicePort<StubSeq> {
        seq_port(StubSeq::new(&[(200, "{}")]))
            .with_context(Context::new("co1", "asg1", 7, 3, None, None).expect("context"))
            .with_context_user("user1")
            .with_document_transport(Arc::new(stub))
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn http_visit_download_native_saves_only_verified_original() {
        let stub = DownloadStub::new(Ok(visit_download_reply()), true);
        let http = visit_download_port(stub.clone());
        assert!(http.visit_download_available());
        let link = visit_download_link();
        let href = http.visit_file_href(&link.id, false).expect("href");
        assert!(run(http.download_visit_file(&link, &href)));
        assert_eq!(
            stub.saved(),
            vec![("visit-link-1.jpg".to_owned(), b"pdf".to_vec())]
        );
        let gets = stub.gets();
        assert_eq!(gets.len(), 1);
        assert_eq!(gets[0].0, href);
        assert!(gets[0]
            .1
            .iter()
            .any(|(key, value)| key.as_str() == "x-erpx-context-user" && value.as_str() == "user1"));
        assert!(!gets[0]
            .1
            .iter()
            .any(|(key, _)| key.eq_ignore_ascii_case("content-length")));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn http_visit_download_native_refuses_unverified_content() {
        let link = visit_download_link();
        let mut tampered = visit_download_reply();
        tampered.headers[5].1 = "00".repeat(32);
        let mut wrong_type = visit_download_reply();
        wrong_type.headers[0].1 = "text/html".to_owned();
        let mut wrong_length = visit_download_reply();
        wrong_length.headers[1].1 = "4".to_owned();
        let mut redirected = visit_download_reply();
        redirected.status = 302;
        let mut oversized = visit_download_reply();
        oversized.body = b"pdfx".to_vec();
        let mut cacheable = visit_download_reply();
        cacheable.headers[2].1 = "public".to_owned();
        for reply in [tampered, wrong_type, wrong_length, redirected, oversized, cacheable] {
            let stub = DownloadStub::new(Ok(reply), true);
            let http = visit_download_port(stub.clone());
            let href = http.visit_file_href(&link.id, false).expect("href");
            assert!(!run(http.download_visit_file(&link, &href)));
            assert!(stub.saved().is_empty());
        }
        let stub = DownloadStub::new(Err("Visit download refused.".to_owned()), true);
        let http = visit_download_port(stub.clone());
        let href = http.visit_file_href(&link.id, false).expect("href");
        assert!(!run(http.download_visit_file(&link, &href)));
        assert!(stub.saved().is_empty());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn http_visit_download_native_gates_unavailable_and_unready_files() {
        let stub = DownloadStub::new(Ok(visit_download_reply()), false);
        let http = visit_download_port(stub.clone());
        assert!(!http.visit_download_available());
        let link = visit_download_link();
        let href = http.visit_file_href(&link.id, false).expect("href");
        assert!(!run(http.download_visit_file(&link, &href)));
        assert!(stub.gets().is_empty());
        let stub = DownloadStub::new(Ok(visit_download_reply()), true);
        let http = visit_download_port(stub.clone());
        let mut unready = visit_download_link();
        unready.source_state = Some("scanning".to_owned());
        assert!(!run(http.download_visit_file(&unready, &href)));
        let mut unbound = visit_download_link();
        unbound.source_id = None;
        assert!(!run(http.download_visit_file(&unbound, &href)));
        assert!(!run(http.download_visit_file(&link, "https://other.invalid/x")));
        assert!(stub.gets().is_empty());
        assert!(stub.saved().is_empty());
    }

    fn visit_port(stub: StubSeq, bytes: BytesStub) -> HttpServicePort<StubSeq> {
        seq_port(stub)
            .with_context(Context::new("co1", "asg1", 7, 3, None, None).expect("context"))
            .with_context_user("user1")
            .with_document_transport(Arc::new(bytes))
    }

    fn visit_upload_reply() -> BytesStub {
        scoped_visit_upload_reply("68248af4994721e8d8c9ea3382fea2a7")
    }

    fn visit_reservation_text(suffix: &str) -> String {
        serde_json::json!({
            "data": {
                "uploadIntentId": format!("attachment-upload-{suffix}"),
                "attachmentLinkId": format!("attachment-link-{suffix}"),
                "uploadUrl": format!("/api/v1/holdings/acme/field-service/uploads/attachment-upload-{suffix}/content"),
                "expiresAt": 1700001000000_i64,
            }
        }).to_string()
    }

    fn scoped_visit_upload_reply(suffix: &str) -> BytesStub {
        BytesStub::new(
            202,
            &serde_json::json!({
                "data": {
                    "uploadIntentId": format!("attachment-upload-{suffix}"),
                    "attachmentLinkId": format!("attachment-link-{suffix}"),
                    "sourceId": "src-1",
                    "state": "quarantined",
                    "status": "scan_pending",
                }
            }).to_string(),
        )
    }

    fn visit_file() -> UploadFile {
        UploadFile::new("site.jpg".to_owned(), "image/jpeg".to_owned(), b"bytes".to_vec())
            .expect("valid visit file")
    }

    #[test]
    fn visit_list_parses_sets_disabled_and_malformed() {
        let set = visit_set_text("draft", "draft", "available", "\"src-1\"");
        let body = format!("{{\"data\":[{set}]}}");
        let stub = StubSeq::new(&[(200, body.as_str())]);
        let page = run(seq_port(stub.clone()).list_visit_files("job1", VisitPurpose::SitePhoto, 3))
            .expect("visit list");
        assert!(page.available);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "set-1");
        assert!(page.items[0].links[0].ready());
        assert!(page.items[0].bindable());
        assert!(stub.calls()[0]
            .1
            .contains("/field-service/attachment-sets?targetType=field_service_visit&targetId=job1&purposeKey=site_photo&componentKind=record"));
        let stub = StubSeq::new(&[(
            404,
            r#"{"error":{"code":"ATTACHMENTS_DISABLED","message":"disabled"}}"#,
        )]);
        let page = run(seq_port(stub).list_visit_files("job1", VisitPurpose::SitePhoto, 3))
            .expect("disabled page");
        assert!(!page.available);
        assert!(page.items.is_empty());
        let stub = StubSeq::new(&[(
            200,
            r#"{"data":[{"id":"set-1","targetType":"field_service_visit","targetId":"job1","componentKind":"record","purposeKey":"site_photo","expectedTargetVersion":3,"requiredCount":0,"maxFiles":10,"state":"draft"}]}"#,
        )]);
        let err = run(seq_port(stub).list_visit_files("job1", VisitPurpose::SitePhoto, 3))
            .expect_err("missing links");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn visit_add_creates_reserves_uploads_and_rereads() {
        let suffix = "68248af4994721e8d8c9ea3382fea2a7";
        let reservation = visit_reservation_text(suffix);
        let listed = format!(
            "{{\"data\":[{}]}}",
            visit_set_text("draft", "draft", "available", "\"src-1\"").replace("link-1", &format!("attachment-link-{suffix}"))
        );
        let created = format!("{{\"data\":{}}}", visit_empty_set_text());
        let stub = StubSeq::new(&[
            (200, "{\"data\":[]}"),
            (201, created.as_str()),
            (
                201,
                reservation.as_str(),
            ),
            (200, listed.as_str()),
        ]);
        let bytes = visit_upload_reply();
        let page = run(visit_port(stub.clone(), bytes.clone()).add_visit_file(
            "job1",
            VisitPurpose::SitePhoto,
            3,
            &visit_file(),
            Some("  Arrival  "),
            "k1",
        ))
        .expect("visit file added");
        assert_eq!(page.items[0].links[0].id, format!("attachment-link-{suffix}"));
        let calls = stub.calls();
        assert_eq!(calls.len(), 4);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(calls[1].0, "POST");
        assert!(calls[1]
            .1
            .ends_with("/field-service/attachment-sets"));
        assert!(calls[1].3.contains("\"targetType\":\"field_service_visit\""));
        assert!(calls[1].3.contains("\"purposeKey\":\"site_photo\""));
        assert!(calls[1].3.contains("\"expectedTargetVersion\":3"));
        assert!(calls[1]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v.starts_with("erpx-v1-")));
        assert_eq!(calls[2].0, "POST");
        assert!(calls[2].1.ends_with("/attachment-sets/set-1/files"));
        assert!(calls[2].3.contains("\"filename\":\"site.jpg\""));
        assert!(calls[2].3.contains("\"mediaType\":\"image/jpeg\""));
        assert!(calls[2].3.contains("\"bytes\":5"));
        assert!(calls[2].3.contains("\"caption\":\"Arrival\""));
        assert_eq!(calls[3].0, "GET");
        let uploads = bytes.calls();
        assert_eq!(uploads.len(), 1);
        assert_eq!(
            uploads[0].0,
            format!("http://127.0.0.1:4100/api/v1/holdings/acme/field-service/uploads/attachment-upload-{suffix}/content")
        );
        assert_eq!(uploads[0].2, b"bytes".to_vec());
        assert!(uploads[0]
            .1
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("content-type") && v == "image/jpeg"));
    }

    #[test]
    fn visit_add_reserve_key_binds_media_type_and_caption() {
        fn reserve_key(caption: Option<&str>, media: &str) -> String {
            let suffix = match (media, caption) {
                ("image/jpeg", Some("Arrival")) => "68248af4994721e8d8c9ea3382fea2a7",
                ("image/jpeg", Some("Other")) => "8ee0047b52b39480d3a2ced888d558b2",
                ("image/png", Some("Arrival")) => "ae891f4e5ea228b4abf16fc277a769bc",
                ("image/jpeg", None) => "7a5157a5fd406565eb9bf2978cf4701f",
                _ => panic!("unexpected reservation fixture"),
            };
            let reservation = visit_reservation_text(suffix);
        let listed = format!(
                "{{\"data\":[{}]}}",
                visit_set_text("draft", "draft", "available", "\"src-1\"").replace("link-1", &format!("attachment-link-{suffix}"))
            );
            let created = format!("{{\"data\":{}}}", visit_empty_set_text());
            let stub = StubSeq::new(&[
                (200, "{\"data\":[]}"),
                (201, created.as_str()),
                (
                    201,
                    reservation.as_str(),
                ),
                (200, listed.as_str()),
            ]);
            let file = UploadFile::new(
                "site.jpg".to_owned(),
                media.to_owned(),
                b"bytes".to_vec(),
            )
            .expect("valid visit file");
            run(visit_port(stub.clone(), scoped_visit_upload_reply(suffix)).add_visit_file(
                "job1",
                VisitPurpose::SitePhoto,
                3,
                &file,
                caption,
                "k1",
            ))
            .expect("visit file added");
            let calls = stub.calls();
            calls[2]
                .2
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                .map(|(_, value)| value.clone())
                .expect("reserve key")
        }
        let first = reserve_key(Some("Arrival"), "image/jpeg");
        assert_eq!(reserve_key(Some("Arrival"), "image/jpeg"), first);
        assert_ne!(reserve_key(Some("Other"), "image/jpeg"), first);
        assert_ne!(reserve_key(Some("Arrival"), "image/png"), first);
        assert_ne!(reserve_key(None, "image/jpeg"), first);
    }

    #[test]
    fn visit_add_refuses_another_actors_reservation_before_put() {
        let created = format!("{{\"data\":{}}}", visit_empty_set_text());
        let reservation = visit_reservation_text("68248af4994721e8d8c9ea3382fea2a7");
        let stub = StubSeq::new(&[
            (200, "{\"data\":[]}"),
            (201, created.as_str()),
            (201, reservation.as_str()),
        ]);
        let bytes = visit_upload_reply();
        let port = visit_port(stub.clone(), bytes.clone()).with_context_user("user2");
        let error = run(port.add_visit_file(
            "job1",
            VisitPurpose::SitePhoto,
            3,
            &visit_file(),
            Some("Arrival"),
            "k1",
        )).expect_err("reservation belongs to user1");
        assert!(matches!(error, ServiceError::Unavailable(_)));
        assert_eq!(stub.calls().len(), 3);
        assert!(bytes.calls().is_empty());
    }

    #[test]
    fn visit_add_validation_and_missing_transport_skip_network() {
        let pdf = UploadFile::new(
            "report.pdf".to_owned(),
            "application/pdf".to_owned(),
            b"bytes".to_vec(),
        )
        .expect("pdf shape");
        let stub = StubSeq::new(&[]);
        let err = run(visit_port(stub.clone(), visit_upload_reply()).add_visit_file(
            "job1",
            VisitPurpose::SitePhoto,
            3,
            &pdf,
            None,
            "k1",
        ))
        .expect_err("pdf site photo");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
        let stub = StubSeq::new(&[]);
        let err = run(seq_port(stub.clone()).add_visit_file(
            "job1",
            VisitPurpose::SitePhoto,
            3,
            &visit_file(),
            None,
            "k1",
        ))
        .expect_err("no bytes transport");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
        let stub = StubSeq::new(&[]);
        let err = run(visit_port(stub.clone(), visit_upload_reply()).add_visit_file(
            "job1",
            VisitPurpose::SitePhoto,
            3,
            &visit_file(),
            None,
            " ",
        ))
        .expect_err("empty key");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
        assert!(UploadFile::new(
            "empty.jpg".to_owned(),
            "image/jpeg".to_owned(),
            Vec::new(),
        )
        .is_none());
    }

    #[test]
    fn visit_bind_verifies_manifest_at_root_route() {
        let draft = format!(
            "{{\"data\":[{}]}}",
            visit_set_text("draft", "draft", "available", "\"src-1\"")
        );
        let bound = format!(
            "{{\"data\":[{}]}}",
            visit_set_text("bound", "bound", "available", "\"src-1\"")
        );
        let stub = StubSeq::new(&[
            (200, draft.as_str()),
            (
                200,
                "{\"data\":{\"setId\":\"set-1\",\"version\":4,\"manifest\":[{\"linkId\":\"link-1\",\"sourceId\":\"src-1\",\"purposeKey\":\"site_photo\",\"checksumSha256\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\",\"mediaType\":\"image/jpeg\",\"bytes\":12}]},\"context\":{}}",
            ),
            (200, bound.as_str()),
        ]);
        let page = run(seq_port(stub.clone()).bind_visit_files(
            "job1",
            VisitPurpose::SitePhoto,
            3,
            "set-1",
            "k1",
        ))
        .expect("visit files bound");
        assert_eq!(page.items[0].state, "bound");
        let calls = stub.calls();
        assert_eq!(calls.len(), 3);
        assert_eq!(
            calls[1].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/attachment-sets/set-1/bind"
        );
        assert!(calls[1].3.contains("\"expectedTargetVersion\":3"));
        assert!(calls[1]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "k1"));
    }

    #[test]
    fn visit_bind_rejects_unready_link_without_post() {
        let draft = format!(
            "{{\"data\":[{}]}}",
            visit_set_text("draft", "draft", "scanning", "null")
        );
        let stub = StubSeq::new(&[(200, draft.as_str())]);
        let err = run(seq_port(stub.clone()).bind_visit_files(
            "job1",
            VisitPurpose::SitePhoto,
            3,
            "set-1",
            "k1",
        ))
        .expect_err("unready bind");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert_eq!(stub.calls().len(), 1);
    }

    #[test]
    fn visit_withdraw_posts_root_route_and_rereads() {
        let withdrawn = format!(
            "{{\"data\":[{}]}}",
            visit_set_text("draft", "withdrawn", "scanning", "null")
        );
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"linkId":"link-1","setId":"set-1","sourceId":null,"sourceState":"scanning","linkState":"withdrawn","scan":{"attempts":0,"lastResult":null,"lastError":null,"signature":null,"definitionUpdatedAt":null,"scannedAt":null},"previewAvailable":false,"bindable":false,"expiresAt":1700001000000,"boundAt":null,"withdrawnAt":1700000001000},"context":{}}"#,
            ),
            (200, withdrawn.as_str()),
        ]);
        let page = run(seq_port(stub.clone()).withdraw_visit_file(
            "job1",
            VisitPurpose::SitePhoto,
            3,
            "link-1",
            "  Wrong site photo  ",
            "k1",
        ))
        .expect("visit file withdrawn");
        assert!(!page.items[0].links[0].active());
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/attachment-links/link-1/withdraw"
        );
        assert!(calls[0].3.contains("\"reason\":\"Wrong site photo\""));
        assert!(calls[0]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "k1"));
    }

    #[test]
    fn visit_media_type_and_file_rules_match_server() {
        assert_eq!(
            visit_media_type("report.PDF", None).as_deref(),
            Some("application/pdf")
        );
        assert_eq!(
            visit_media_type("photo.bin", Some("IMAGE/JPEG")).as_deref(),
            Some("image/jpeg")
        );
        assert_eq!(visit_media_type("notes.txt", None), None);
        let pdf = UploadFile::new(
            "report.pdf".to_owned(),
            "application/pdf".to_owned(),
            b"bytes".to_vec(),
        )
        .expect("pdf shape");
        assert!(!visit_file_ok(VisitPurpose::SitePhoto, &pdf));
        assert!(visit_file_ok(VisitPurpose::TechnicianReport, &pdf));
        assert!(visit_file_ok(VisitPurpose::SitePhoto, &visit_file()));
        let text = UploadFile {
            name: "notes.txt".to_owned(),
            media_type: "text/plain".to_owned(),
            bytes: Arc::new(b"bytes".to_vec()),
        };
        assert!(!visit_file_ok(VisitPurpose::SignedJobSheet, &text));
    }

    #[test]
    fn work_role_choices_read_active_assignments_scoped_to_company() {
        let stub = Stub::new(
            200,
            r#"{"data":{"valid":true,"options":[{"id":"asg1","version":3,"role":"field_worker","companyId":"co1","branchId":null,"modules":["field_service"],"scopeKind":"department","scopeNodeId":"dept1","label":"Field worker","validUntil":9000,"branchSlug":"bkk","departmentSlug":"field","href":"/holdings/acme/branches/bkk/departments/field/home"},{"id":"asg2","version":1,"role":"dispatcher","companyId":"co1","branchId":null,"modules":["field_service"],"scopeKind":"holding","scopeNodeId":null,"label":"Dispatcher","validUntil":9000,"branchSlug":null,"departmentSlug":null,"href":"/holdings/acme/home"}],"revision":7,"assignmentVersion":3,"assignmentId":"asg1","companyId":"co1","userId":"user1"}}"#,
        );
        let choices = run(port(stub.clone()).get_work_role_choices("co1"))
            .expect("work role choices");
        assert_eq!(choices.company_id, "co1");
        assert_eq!(choices.user_id, "user1");
        assert_eq!(choices.revision, 7);
        assert_eq!(choices.selected_id.as_deref(), Some("asg1"));
        assert_eq!(choices.selected_version, Some(3));
        assert_eq!(choices.options.len(), 2);
        assert_eq!(choices.options[0].assignment_id, "asg1");
        assert_eq!(choices.options[0].assignment_version, 3);
        assert_eq!(choices.options[0].role, "field_worker");
        assert_eq!(choices.options[0].label, "Field worker");
        assert_eq!(
            choices.options[0].href,
            "/holdings/acme/branches/bkk/departments/field/home"
        );
        assert_eq!(choices.options[1].href, "/holdings/acme/home");
        assert_eq!(
            work_role_selected_href(&choices, "co1").as_deref(),
            Some("/holdings/acme/branches/bkk/departments/field/home")
        );
        assert_eq!(work_role_selected_href(&choices, "co2"), None);
        let calls = stub.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/assignments/active"
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(name, value)| name.eq_ignore_ascii_case("x-erpx-requested-company")
                && value == "co1"));
    }

    #[test]
    fn work_role_choices_drop_stale_workspace_selectors() {
        fn values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        let stub = Stub::new(
            200,
            r#"{"data":{"valid":false,"options":[],"revision":7,"assignmentVersion":null,"assignmentId":null,"companyId":"co1","userId":"user1"}}"#,
        );
        let context = Context::new(
            "co1",
            "asg1",
            7,
            3,
            Some("bkk".to_owned()),
            Some("field".to_owned()),
        )
        .expect("context");
        let port = HttpServicePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("Authorization".to_owned(), "Bearer token".to_owned()),
                (
                    "x-erpx-workspace-branch".to_owned(),
                    "stale-branch".to_owned(),
                ),
                (
                    "x-erpx-workspace-department".to_owned(),
                    "stale-dept".to_owned(),
                ),
            ],
            stub.clone(),
        )
        .with_context(context)
        .with_context_user("user1");
        run(port.get_work_role_choices("co1")).expect("work role choices");
        let calls = stub.calls();
        assert_eq!(calls.len(), 1);
        let sent = &calls[0].2;
        assert_eq!(values(sent, "x-erpx-workspace-branch"), Vec::<&str>::new());
        assert_eq!(
            values(sent, "x-erpx-workspace-department"),
            Vec::<&str>::new()
        );
        assert_eq!(values(sent, "x-erpx-requested-company"), vec!["co1"]);
        assert_eq!(values(sent, "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(values(sent, "authorization"), vec!["Bearer token"]);
    }

    #[test]
    fn work_role_choices_reject_foreign_or_stale_responses() {
        let foreign = r#"{"data":{"valid":false,"options":[],"revision":0,"assignmentVersion":null,"assignmentId":null,"companyId":"co2","userId":"user1"}}"#;
        let err = run(port(Stub::new(200, foreign)).get_work_role_choices("co1"))
            .expect_err("foreign company response");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        let stale = r#"{"data":{"valid":true,"options":[{"id":"asg1","version":3,"role":"field_worker","companyId":"co1","label":"Field worker"}],"revision":7,"assignmentVersion":2,"assignmentId":"asg1","companyId":"co1","userId":"user1"}}"#;
        let err = run(port(Stub::new(200, stale)).get_work_role_choices("co1"))
            .expect_err("stale selection response");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        let mismatched = r#"{"data":{"valid":true,"options":[{"id":"asg1","version":3,"role":"field_worker","companyId":"co1","label":"Field worker","href":"/holdings/acme/home"}],"revision":7,"assignmentVersion":3,"assignmentId":"asg9","companyId":"co1","userId":"user1"}}"#;
        let err = run(port(Stub::new(200, mismatched)).get_work_role_choices("co1"))
            .expect_err("mismatched assignment receipt");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        let ghost = r#"{"data":{"valid":false,"options":[],"revision":0,"assignmentVersion":3,"assignmentId":"asg1","companyId":"co1","userId":"user1"}}"#;
        let err = run(port(Stub::new(200, ghost)).get_work_role_choices("co1"))
            .expect_err("invalid selection carrying an assignment");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        for href in ["https://evil.test/home", "//evil.test/home", "holdings/acme/home", "/holdings/acme/home page"] {
            let unsafe_body = format!(
                r#"{{"data":{{"valid":true,"options":[{{"id":"asg1","version":3,"role":"field_worker","companyId":"co1","label":"Field worker","href":{href:?}}}] ,"revision":7,"assignmentVersion":3,"assignmentId":"asg1","companyId":"co1","userId":"user1"}}}}"#
            );
            let err = run(port(Stub::new(200, &unsafe_body)).get_work_role_choices("co1"))
                .expect_err("unsafe workspace href");
            assert!(matches!(err, ServiceError::Unavailable(_)), "{href}");
        }
        let missing_href = r#"{"data":{"valid":true,"options":[{"id":"asg1","version":3,"role":"field_worker","companyId":"co1","label":"Field worker"}],"revision":7,"assignmentVersion":3,"assignmentId":"asg1","companyId":"co1","userId":"user1"}}"#;
        let err = run(port(Stub::new(200, missing_href)).get_work_role_choices("co1"))
            .expect_err("missing workspace href");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn work_role_choices_map_auth_errors() {
        let err = run(
            port(Stub::new(
                401,
                r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in."}}"#,
            ))
            .get_work_role_choices("co1"),
        )
        .expect_err("unauthorized");
        assert!(matches!(err, ServiceError::Unauthorized));
        let err = run(
            port(Stub::new(
                403,
                r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access."}}"#,
            ))
            .get_work_role_choices("co1"),
        )
        .expect_err("forbidden");
        assert!(matches!(err, ServiceError::Forbidden));
        let err = run(
            port(Stub::new(
                404,
                r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
            ))
            .get_work_role_choices("co1"),
        )
        .expect_err("not found");
        assert!(matches!(err, ServiceError::NotFound));
        let err = run(port(Stub::new(200, "{}")).get_work_role_choices(" "))
            .expect_err("company required");
        assert!(matches!(err, ServiceError::Invalid(_)));
    }

    #[test]
    fn product_entry_reads_switcher_choices_and_directs_sole_service_workspace() {
        let href = "https://acme.example.test/launch?companyId=c1&app=service";
        let body = r#"{"data":{"user":{"id":"user1","name":"User","email":"u@example.test"},"workspaces":[{"key":"https://finance.example.test/launch","kind":"work","productId":"finance","companyId":"c9","target":"/holdings/acme/finance","scope":{"kind":"holding","holdingSlug":"acme"}},{"key":"__HREF__","kind":"work","productId":"service","companyId":"c1","target":"/holdings/acme/services/field-service","scope":{"kind":"holding","holdingSlug":"acme"}},{"key":"https://admin.example.test/launch","kind":"admin","productId":"admin","companyId":"c1","target":"/admin","scope":{"kind":"holding","holdingSlug":"acme"}}],"workspace":null,"roles":[],"revision":0,"provider":null}}"#
            .replace("__HREF__", href);
        let stub = Stub::new(200, &body);
        let choices = run(
            port(stub.clone())
                .with_context_user("user1")
                .product_entry_choices(),
        )
        .expect("entry choices");
        assert_eq!(
            choices,
            vec![ProductEntryChoice {
                product_id: "service".to_owned(),
                href: href.to_owned(),
                holding_slug: "acme".to_owned(),
            }]
        );
        let calls = stub.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/account/switcher-context"
        );
        let holding = ProductEntryHolding {
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example.test".to_owned(),
        };
        assert_eq!(
            direct_product_entry_href("service", &choices, Some(&holding)),
            Some(href.to_owned())
        );
        assert_eq!(direct_product_entry_href("service", &choices, None), None);
        let cross = ProductEntryHolding {
            holding_slug: "northstar".to_owned(),
            origin: "https://northstar.example.test".to_owned(),
        };
        assert_eq!(direct_product_entry_href("service", &choices, Some(&cross)), None);
        assert_eq!(direct_product_entry_href("apps", &choices, None), None);
        let mut two = choices.clone();
        two.push(choices[0].clone());
        assert_eq!(direct_product_entry_href("service", &two, None), None);
        assert_eq!(direct_product_entry_href("service", &[], None), None);
        let foreign_user = run(
            port(Stub::new(200, &body))
                .with_context_user("user2")
                .product_entry_choices(),
        )
        .expect_err("foreign user response");
        assert!(matches!(foreign_user, ServiceError::Unavailable(_)));
    }

    #[test]
    fn product_entry_direct_rejects_unsafe_hrefs_and_maps_session_errors() {
        let base = ProductEntryChoice {
            product_id: "service".to_owned(),
            href: "/holdings/acme/services/field-service".to_owned(),
            holding_slug: "acme".to_owned(),
        };
        assert_eq!(
            direct_product_entry_href("service", std::slice::from_ref(&base), None),
            Some(base.href.clone())
        );
        for href in [
            "javascript:alert(1)",
            "http://service.example.test/sso",
            "//evil.example.test/sso",
            "https://user:secret@service.example.test/sso",
            "https://evil.example.test/sso",
            "/",
            "",
            "/holdings/acme/services/field-service\nset-cookie: forged",
        ] {
            let choice = ProductEntryChoice {
                href: href.to_owned(),
                ..base.clone()
            };
            assert_eq!(
                direct_product_entry_href("service", std::slice::from_ref(&choice), None),
                None,
                "{href:?}"
            );
        }
        let wrong_product = ProductEntryChoice {
            product_id: "sales".to_owned(),
            ..base.clone()
        };
        assert_eq!(
            direct_product_entry_href("service", std::slice::from_ref(&wrong_product), None),
            None
        );
        let bad_slug = ProductEntryChoice {
            holding_slug: "Acme".to_owned(),
            ..base.clone()
        };
        assert_eq!(
            direct_product_entry_href("service", std::slice::from_ref(&bad_slug), None),
            None
        );
        for origin in [
            "http://acme.example.test",
            "https://user@acme.example.test",
            "https://acme.example.test?next=/holdings/acme",
        ] {
            let holding = ProductEntryHolding {
                holding_slug: "acme".to_owned(),
                origin: origin.to_owned(),
            };
            assert_eq!(
                direct_product_entry_href("service", std::slice::from_ref(&base), Some(&holding)),
                None,
                "{origin:?}"
            );
        }
        let bare = ProductEntryChoice {
            href: "holdings/acme/services/field-service".to_owned(),
            ..base.clone()
        };
        let holding = ProductEntryHolding {
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example.test".to_owned(),
        };
        assert_eq!(
            direct_product_entry_href("service", std::slice::from_ref(&bare), Some(&holding)),
            None
        );
        assert_eq!(
            direct_product_entry_href("service", std::slice::from_ref(&bare), None),
            Some(bare.href.clone())
        );
        let signed_out = port(Stub::new(
            401,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"sign in"}}"#,
        ));
        assert_eq!(
            run(signed_out.product_entry_choices()),
            Err(ServiceError::Unauthorized)
        );
        let malformed = port(Stub::new(
            200,
            r#"{"data":{"workspaces":[{"kind":"work","productId":"service","scope":{"kind":"holding","holdingSlug":"acme"}}]}}"#,
        ));
        assert!(matches!(
            run(malformed.product_entry_choices()).expect_err("malformed row"),
            ServiceError::Unavailable(_)
        ));
        let empty = port(Stub::new(200, r#"{"data":{"workspaces":[]}}"#));
        assert_eq!(run(empty.product_entry_choices()).expect("empty"), Vec::new());
    }
}
