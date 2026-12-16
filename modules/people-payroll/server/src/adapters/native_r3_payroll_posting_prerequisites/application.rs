//! Ports and orchestration for the posting-prerequisite writes,
//! the final-pay cancellation and the posted-payslip issue. Each
//! use case mirrors its retained TypeScript function in gate order,
//! read order and effect order inside the caller's serializable
//! unit; the store executes reads, locks, guards and statements
//! (`postgres`), while the commercial purchase boundary and the PMS
//! module fence stay composition ports (fail-closed until bound,
//! as in the payroll-recovery slice). Queued-authority re-reads,
//! package/scheduled lock tables and deferred-effect flushes are
//! composition fences — see the lane report.

use super::domain::{
    AccountInput, AccountResult, ChartInput, ChartResult, ConfirmationInput, ConfirmationResult,
    FinalPayInput, FinalPayResult, FinalPayView, IssuableItem, IssuableRun, IssueInput,
    IssueResult, OP_ACCOUNT, OP_CHART, OP_FINAL_PAY_CANCEL, OP_ISSUE_PAYSLIPS, OP_PERIOD, OP_RATE,
    PeriodInput, PeriodResult, PostingActor, PostingRequest, PrerequisiteAccount,
    PrerequisiteChart, PrerequisiteGroup, PrerequisitePeriod, PrerequisiteRate, PrerequisitesView,
    RateInput, RateResult, References, account_invalid, cancellation_forbidden, chart_currency,
    chart_not_found, commit_key_required, confirmation_not_found, context_changed, context_key,
    date10, final_pay_blocker, final_pay_changed, final_pay_json, final_pay_not_found,
    final_pay_schema_required, final_pay_unavailable, final_pay_versions_changed, finance_scope,
    fingerprint, invalid, invalid_fx_rate, invalid_period, issue_json, pay_group_not_found,
    payroll_scope, payslip_changed_identity, payslip_changed_posting, payslip_empty,
    payslip_not_found_grant, payslip_not_found_role, payslip_not_postable, payslip_scope,
    payslip_snapshot_json, payslip_source_digest, posting_changed, prerequisite_empty,
    rate_positive, render_payslip, require_money_scale, require_permission, trim_rate_text,
    unavailable, valid_commit_key,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub type PostingFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Read purchased access for one capability (retained
/// `readPurchasedAccess` / `readPurchasedAccesses` verdicts the GET
/// views consume directly instead of throwing).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PurchaseAccess {
    pub history: bool,
    pub new_work: bool,
    pub settle_existing: bool,
}

/// Commercial purchased-capability fence (`checkPurchasedCapability`
/// for one capability/purpose). Composition binds the commercial
/// impl; the fail-closed impl answers 503 and never grants.
pub trait PurchasePort: Send + Sync {
    fn check<'a>(
        &'a self,
        actor: &'a PostingActor,
        capability: &'a str,
        purpose: &'a str,
    ) -> PostingFuture<'a, ()>;

    /// Retained `readPurchasedAccess` verdict. The default fails
    /// closed (503) until composition binds the read, exactly like
    /// `check`; the GET prerequisite/final-pay views propagate it.
    fn access<'a>(
        &'a self,
        _actor: &'a PostingActor,
        _capability: &'a str,
    ) -> PostingFuture<'a, PurchaseAccess> {
        Box::pin(async move { Err(port_unavailable()) })
    }
}

/// PMS production-module fence (`assertProductionModuleEnabled`).
pub trait ModulePort: Send + Sync {
    fn assert_enabled<'a>(
        &'a self,
        actor: &'a PostingActor,
        features: &'a [&'static str],
    ) -> PostingFuture<'a, ()>;
}

fn port_unavailable() -> BusinessError {
    unavailable()
}

/// Fail-closed purchase port (composition binds the commercial impl).
pub struct FailClosedPurchase;
impl PurchasePort for FailClosedPurchase {
    fn check<'a>(
        &'a self,
        _actor: &'a PostingActor,
        _capability: &'a str,
        _purpose: &'a str,
    ) -> PostingFuture<'a, ()> {
        Box::pin(async move { Err(port_unavailable()) })
    }
}

/// Fail-closed module fence (composition binds the PMS impl).
pub struct FailClosedModule;
impl ModulePort for FailClosedModule {
    fn assert_enabled<'a>(
        &'a self,
        _actor: &'a PostingActor,
        _features: &'a [&'static str],
    ) -> PostingFuture<'a, ()> {
        Box::pin(async move { Err(port_unavailable()) })
    }
}

/// Composition-bound fences for the slice.
#[derive(Clone)]
pub struct PostingPorts {
    pub purchase: Arc<dyn PurchasePort>,
    pub module: Arc<dyn ModulePort>,
}

impl Default for PostingPorts {
    fn default() -> Self {
        Self {
            purchase: Arc::new(FailClosedPurchase),
            module: Arc::new(FailClosedModule),
        }
    }
}

/// One prepared payslip row for the commit unit.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedSlip {
    pub id: String,
    pub item_id: String,
    pub engagement_id: String,
    pub person_id: String,
    pub recipient_user_id: Option<String>,
    pub input_snapshot_json: String,
    pub result_json: String,
    pub net_minor: i64,
    pub run_revision: i64,
    pub run_version: i64,
    pub pay_date: String,
    pub currency: String,
    pub gross_minor: i64,
    pub deductions_minor: i64,
    pub source_digest: String,
    pub snapshot_json: String,
    pub html: String,
    pub checksum: String,
}

/// Owner store on the caller's serializable unit (implemented by
/// `postgres::PgPostingStore`).
#[allow(clippy::too_many_arguments)]
pub trait PostingStore: Send {
    fn references(&mut self, actor: &PostingActor) -> PostingFuture<'_, References>;
    fn money_scale(&mut self, company_id: &str, currency: &str) -> PostingFuture<'_, Option<i64>>;
    fn lock_posting(&mut self, kind: &str) -> PostingFuture<'_, ()>;
    fn lock_final_pay(&mut self) -> PostingFuture<'_, ()>;
    fn receipt_image(
        &mut self,
        key: &str,
        operation: &str,
        actor: &PostingActor,
    ) -> PostingFuture<'_, Option<(String, String)>>;
    fn receipt_image_by_key(&mut self, key: &str) -> PostingFuture<'_, Option<String>>;
    fn command_receipt_record(
        &mut self,
        key: &str,
        operation: &str,
        actor: &PostingActor,
    ) -> PostingFuture<'_, Option<(String, String)>>;
    fn receipt_exists(&mut self, key: &str) -> PostingFuture<'_, bool>;
    fn replay(
        &mut self,
        actor: &PostingActor,
        key: &str,
        operation: &str,
        record_id: &str,
        hash: &str,
    ) -> PostingFuture<'_, Option<Value>>;
    fn chart_row(
        &mut self,
        chart_id: &str,
        company_id: &str,
    ) -> PostingFuture<'_, Option<(String, String)>>;
    fn commit_chart(
        &mut self,
        actor: &PostingActor,
        key: &str,
        request: &ChartInput,
        chart_id: &str,
        now_ms: i64,
    ) -> PostingFuture<'_, ChartResult>;
    fn commit_account(
        &mut self,
        actor: &PostingActor,
        key: &str,
        request: &AccountInput,
        account_id: &str,
        currency: &str,
        now_ms: i64,
    ) -> PostingFuture<'_, AccountResult>;
    fn commit_period(
        &mut self,
        actor: &PostingActor,
        key: &str,
        request: &PeriodInput,
        period_id: &str,
        now_ms: i64,
    ) -> PostingFuture<'_, PeriodResult>;
    fn commit_rate(
        &mut self,
        actor: &PostingActor,
        key: &str,
        request: &RateInput,
        rate_id: &str,
        now_ms: i64,
    ) -> PostingFuture<'_, RateResult>;
    fn final_pay_schema(&mut self) -> PostingFuture<'_, bool>;
    fn final_pay_source(
        &mut self,
        actor: &PostingActor,
        run_id: &str,
        exclude_event_id: &str,
    ) -> PostingFuture<'_, Option<super::domain::FinalPaySource>>;
    fn final_pay_terminal(
        &mut self,
        company_id: &str,
        preparation_id: &str,
    ) -> PostingFuture<'_, bool>;
    fn final_pay_valid(&mut self, preparation_id: &str) -> PostingFuture<'_, bool>;
    fn cancellation_grant(&mut self, actor: &PostingActor) -> PostingFuture<'_, bool>;
    fn same_person(&mut self, actor: &PostingActor, user_id: &str) -> PostingFuture<'_, bool>;
    fn final_pay_guard(
        &mut self,
        source: &super::domain::FinalPaySource,
    ) -> PostingFuture<'_, bool>;
    fn commit_final_pay(
        &mut self,
        actor: &PostingActor,
        source: &super::domain::FinalPaySource,
        input: &FinalPayInput,
        key: &str,
        now_ms: i64,
        result: &FinalPayResult,
    ) -> PostingFuture<'_, FinalPayResult>;
    fn active_grant(
        &mut self,
        actor: &PostingActor,
        permission: &str,
        now_ms: i64,
    ) -> PostingFuture<'_, bool>;
    fn payslip_posting(
        &mut self,
        run_id: &str,
        company_id: &str,
        expected_version: i64,
    ) -> PostingFuture<'_, Option<(String, i64)>>;
    fn issuable_run(
        &mut self,
        run_id: &str,
        company_id: &str,
    ) -> PostingFuture<'_, Option<IssuableRun>>;
    fn issuable_items(
        &mut self,
        company_id: &str,
        run_id: &str,
    ) -> PostingFuture<'_, Vec<IssuableItem>>;
    fn company_name(&mut self, company_id: &str) -> PostingFuture<'_, Option<String>>;
    fn commit_payslips(
        &mut self,
        actor: &PostingActor,
        key: &str,
        input: &IssueInput,
        run_id: &str,
        expected_version: i64,
        posting_version: i64,
        prepared: Vec<PreparedSlip>,
        now_ms: i64,
    ) -> PostingFuture<'_, IssueResult>;
}

const CAPABILITIES: [&str; 2] = ["people.directory", "people.payroll"];

fn operation_for(kind: &str) -> &'static str {
    match kind {
        "chart" => OP_CHART,
        "account" => OP_ACCOUNT,
        "period" => OP_PERIOD,
        _ => OP_RATE,
    }
}

/// Retained `authority()`: permission, Company scope, Finance read
/// for writers, then the production-module fence. The queued
/// re-read/stamp comparison is a composition fence (lane report).
async fn authority(
    ports: &PostingPorts,
    actor: &PostingActor,
    permission: &str,
) -> Result<(), BusinessError> {
    require_permission(actor, permission)?;
    finance_scope(actor)?;
    if permission == "finance.write" {
        require_permission(actor, "finance.read")?;
    }
    ports
        .module
        .assert_enabled(actor, &["people_payroll", "finance"])
        .await
}

async fn purchases(
    ports: &PostingPorts,
    actor: &PostingActor,
    purpose: &str,
) -> Result<(), BusinessError> {
    for capability in CAPABILITIES {
        ports.purchase.check(actor, capability, purpose).await?;
    }
    Ok(())
}

async fn validate_fresh(
    store: &mut dyn PostingStore,
    actor: &PostingActor,
    refs: &References,
    request: &PostingRequest,
) -> Result<(), BusinessError> {
    let group = refs
        .groups
        .iter()
        .find(|row| row.id == request.pay_group_id() && row.status == "active")
        .ok_or_else(pay_group_not_found)?;
    let configured = store
        .money_scale(&actor.company_id, &group.currency)
        .await?;
    require_money_scale(configured, &group.currency)?;
    match request {
        PostingRequest::Chart(input) => {
            if input.base_currency != group.currency {
                return Err(chart_currency(
                    "Payroll chart must use the pay-group currency.",
                ));
            }
        }
        PostingRequest::Account(input) => {
            let chart = refs.charts.iter().find(|row| {
                row.id == input.chart_id
                    && row.status == "active"
                    && row.base_currency == group.currency
            });
            let valid = match (chart, &input.parent_id) {
                (Some(chart), _) => {
                    let currency_ok = input
                        .currency
                        .as_deref()
                        .unwrap_or(chart.base_currency.as_str())
                        == group.currency;
                    let parent_ok = match &input.parent_id {
                        Some(Some(parent)) if !parent.is_empty() => refs
                            .accounts
                            .iter()
                            .any(|row| row.id == *parent && row.chart_id == chart.id),
                        _ => true,
                    };
                    currency_ok && parent_ok
                }
                (None, _) => false,
            };
            if !valid {
                return Err(account_invalid());
            }
        }
        PostingRequest::Period(_) => {}
        PostingRequest::Rate(input) => {
            if input.currency != group.currency {
                return Err(chart_currency(
                    "Confirm only the selected pay-group currency.",
                ));
            }
        }
    }
    Ok(())
}

fn same_except<T>(
    before: &[T],
    after: &[T],
    is_kind: bool,
    id: &str,
    row_id: fn(&T) -> &str,
) -> bool
where
    T: PartialEq,
{
    if !is_kind {
        return before == after;
    }
    let mut created_seen = false;
    let mut after_rest: Vec<&T> = Vec::new();
    for row in after {
        if row_id(row) == id {
            if created_seen {
                return false;
            }
            created_seen = true;
        } else {
            after_rest.push(row);
        }
    }
    created_seen
        && after_rest.len() == before.len()
        && after_rest
            .iter()
            .zip(before.iter())
            .all(|(left, right)| *left == right)
}

/// Retained `unchangedBeforeCreation`.
fn unchanged_before(before: &References, after: &References, kind: &str, id: &str) -> bool {
    same_except(&before.charts, &after.charts, kind == "chart", id, |row| {
        &row.id
    }) && same_except(
        &before.accounts,
        &after.accounts,
        kind == "account",
        id,
        |row| &row.id,
    ) && same_except(
        &before.periods,
        &after.periods,
        kind == "period",
        id,
        |row| &row.id,
    ) && same_except(&before.rates, &after.rates, kind == "rate", id, |row| {
        &row.id
    }) && before.money == after.money
        && before.payroll_image() == after.payroll_image()
}

fn field_str<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn field_i64(value: &Value, key: &str) -> Option<i64> {
    value.get(key).and_then(Value::as_i64)
}

/// Retained `createdReferenceMatches` over the re-read references.
fn created_matches(
    actor: &PostingActor,
    refs: &References,
    request: &PostingRequest,
    id: &str,
) -> bool {
    let source_of = |source: &str| -> Option<Value> { serde_json::from_str(source).ok() };
    match request {
        PostingRequest::Chart(input) => {
            let Some(row) = refs.charts.iter().find(|row| row.id == id) else {
                return false;
            };
            let Some(source) = source_of(&row.source) else {
                return false;
            };
            field_str(&source, "company_id") == Some(actor.company_id.as_str())
                && field_str(&source, "created_by") == Some(actor.user_id.as_str())
                && field_str(&source, "name") == Some(input.name.as_str())
                && field_str(&source, "base_currency") == Some(input.base_currency.as_str())
                && field_str(&source, "accounting_basis") == Some(input.accounting_basis.as_str())
                && field_str(&source, "status") == Some("active")
                && field_i64(&source, "version") == Some(1)
        }
        PostingRequest::Account(input) => {
            let Some(row) = refs.accounts.iter().find(|row| row.id == id) else {
                return false;
            };
            let Some(source) = source_of(&row.source) else {
                return false;
            };
            let Some(chart) = refs.charts.iter().find(|row| row.id == input.chart_id) else {
                return false;
            };
            let parent = match &input.parent_id {
                Some(Some(parent)) => Some(parent.as_str()),
                _ => None,
            };
            let is_control = input.is_control || input.control_kind != "none";
            field_str(&source, "company_id") == Some(actor.company_id.as_str())
                && field_str(&source, "chart_id") == Some(input.chart_id.as_str())
                && field_str(&source, "code") == Some(input.code.as_str())
                && field_str(&source, "name") == Some(input.name.as_str())
                && field_str(&source, "category") == Some(input.category.as_str())
                && field_str(&source, "parent_id") == parent
                && field_str(&source, "currency")
                    == Some(
                        input
                            .currency
                            .as_deref()
                            .unwrap_or(chart.base_currency.as_str()),
                    )
                && field_str(&source, "control_kind") == Some(input.control_kind.as_str())
                && field_i64(&source, "is_control") == Some(i64::from(is_control))
                && field_str(&source, "status") == Some("active")
                && field_i64(&source, "version") == Some(1)
        }
        PostingRequest::Period(input) => {
            let Some(row) = refs.periods.iter().find(|row| row.id == id) else {
                return false;
            };
            let Some(source) = source_of(&row.source) else {
                return false;
            };
            field_str(&source, "company_id") == Some(actor.company_id.as_str())
                && field_str(&source, "name") == Some(input.name.as_str())
                && field_str(&source, "start_date") == Some(input.start_date.as_str())
                && field_str(&source, "end_date") == Some(input.end_date.as_str())
                && field_str(&source, "state") == Some("open")
                && field_i64(&source, "close_version") == Some(0)
        }
        PostingRequest::Rate(input) => {
            let Some(row) = refs.rates.iter().find(|row| row.id == id) else {
                return false;
            };
            let Some(source) = source_of(&row.source) else {
                return false;
            };
            field_str(&source, "company_id") == Some(actor.company_id.as_str())
                && field_str(&source, "confirmed_by") == Some(actor.user_id.as_str())
                && field_str(&source, "currency") == Some(input.currency.as_str())
                && field_str(&source, "effective_date") == Some(input.effective_date.as_str())
                && field_str(&source, "note") == Some(input.note.as_str())
                && decimal_eq_18(&row.currency_per_usd, &input.currency_per_usd)
        }
    }
}

/// Retained rate equality at 18-decimal units (`decimalUnits(.., 18)`).
fn decimal_eq_18(left: &str, right: &str) -> bool {
    fn units(value: &str) -> Option<String> {
        let (neg, text) = match value.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, value),
        };
        let (whole, fraction) = match text.split_once('.') {
            Some((whole, fraction)) => (whole, fraction),
            None => (text, ""),
        };
        if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if fraction.len() > 18 && fraction[18..].bytes().any(|b| b != b'0') {
            return None;
        }
        let fraction = &fraction[..fraction.len().min(18)];
        let mut digits = format!("{}{}", whole, fraction);
        while digits.len() < whole.len() + 18 {
            digits.push('0');
        }
        let trimmed = digits.trim_start_matches('0');
        let normalized = if trimmed.is_empty() { "0" } else { trimmed };
        Some(if neg && normalized != "0" {
            format!("-{normalized}")
        } else {
            normalized.to_owned()
        })
    }
    units(left) == units(right) && units(left).is_some()
}

fn kind_contains(refs: &References, kind: &str, id: &str) -> bool {
    match kind {
        "chart" => refs.charts.iter().any(|row| row.id == id),
        "account" => refs.accounts.iter().any(|row| row.id == id),
        "period" => refs.periods.iter().any(|row| row.id == id),
        _ => refs.rates.iter().any(|row| row.id == id),
    }
}

fn result_id(value: &Value) -> Option<String> {
    value.get("id").and_then(Value::as_str).map(str::to_owned)
}

fn new_id(prefix: &str) -> String {
    format!("{prefix}-{}", uuid::Uuid::new_v4())
}

/// Retained `withPayrollPostingPrerequisiteCommand` + the retained
/// `createPayrollPosting*`/`confirmPayrollPostingRate` result gates.
pub async fn create_posting(
    store: &mut dyn PostingStore,
    ports: &PostingPorts,
    actor: &PostingActor,
    request: &PostingRequest,
    key: &str,
    now_ms: i64,
) -> Result<Value, BusinessError> {
    let kind = request.kind();
    let operation = operation_for(kind);
    let permission = if kind == "rate" {
        "finance.approve"
    } else {
        "finance.write"
    };
    store.lock_posting(kind).await?;
    authority(ports, actor, permission).await?;
    let receipt = store.receipt_image(key, operation, actor).await?;
    let purpose = if receipt.is_some() {
        "history"
    } else {
        "new-work"
    };
    purchases(ports, actor, purpose).await?;
    let before = store.references(actor).await?;
    let request_json = super::domain::request_json(request);
    let (result, result_id_value) = if let Some((_, record_id)) = &receipt {
        let hash = fingerprint(actor, operation, record_id, &request_json);
        let replay = store
            .replay(actor, key, operation, record_id, &hash)
            .await?;
        let Some(replay) = replay else {
            return Err(posting_changed());
        };
        let replay_id = result_id(&replay);
        if replay_id.as_deref() != Some(record_id.as_str())
            || !kind_contains(&before, kind, record_id)
            || !before
                .groups
                .iter()
                .any(|row| row.id == request.pay_group_id())
        {
            return Err(posting_changed());
        }
        (replay, record_id.clone())
    } else {
        if request.context_key() != context_key(actor, &before, request.pay_group_id()) {
            return Err(context_changed());
        }
        validate_fresh(store, actor, &before, request).await?;
        if !valid_commit_key(key) {
            return Err(commit_key_required());
        }
        match request {
            PostingRequest::Chart(input) => {
                let id = new_id("chart");
                let result = store.commit_chart(actor, key, input, &id, now_ms).await?;
                if result.version != 1 {
                    return Err(err(
                        FailureKind::Conflict,
                        "PAYROLL_POSTING_SOURCE_CHANGED",
                        "The original chart receipt is incomplete.",
                    ));
                }
                let value = serde_json::to_value(&result).map_err(|_| unavailable())?;
                (value, result.id)
            }
            PostingRequest::Account(input) => {
                let chart = store
                    .chart_row(&input.chart_id, &actor.company_id)
                    .await?
                    .ok_or_else(chart_not_found)?;
                let currency = input.currency.clone().unwrap_or_else(|| chart.1.clone());
                let id = new_id("acct");
                let result = store
                    .commit_account(actor, key, input, &id, &currency, now_ms)
                    .await?;
                if result.version != 1 {
                    return Err(err(
                        FailureKind::Conflict,
                        "PAYROLL_POSTING_SOURCE_CHANGED",
                        "The original account receipt is incomplete.",
                    ));
                }
                let value = serde_json::to_value(&result).map_err(|_| unavailable())?;
                (value, result.id)
            }
            PostingRequest::Period(input) => {
                if input.end_date < input.start_date {
                    return Err(invalid_period());
                }
                let id = new_id("period");
                let result = store.commit_period(actor, key, input, &id, now_ms).await?;
                if result.version != 0 || result.state != "open" {
                    return Err(err(
                        FailureKind::Conflict,
                        "PAYROLL_POSTING_SOURCE_CHANGED",
                        "The original period receipt is incomplete.",
                    ));
                }
                let value = serde_json::to_value(&result).map_err(|_| unavailable())?;
                (value, result.id)
            }
            PostingRequest::Rate(input) => {
                if !rate_positive(&input.currency_per_usd) {
                    return Err(invalid_fx_rate());
                }
                let id = new_id("fx");
                let result = store.commit_rate(actor, key, input, &id, now_ms).await?;
                let value = serde_json::to_value(&result).map_err(|_| unavailable())?;
                (value, result.id)
            }
        }
    };
    // Retained post-create fences over the re-read references.
    let created = store.references(actor).await?;
    let unchanged = if receipt.is_some() {
        created.image() == before.image()
    } else {
        created_matches(actor, &created, request, &result_id_value)
            && unchanged_before(&before, &created, kind, &result_id_value)
    };
    if !unchanged {
        return Err(posting_changed());
    }
    let expected_receipt = store.receipt_image_by_key(key).await?;
    match (&expected_receipt, &receipt) {
        (Some(image), Some((receipt_image, _))) if image == receipt_image => {}
        (Some(_), None) => {}
        _ => return Err(posting_changed()),
    }
    if created.image() != store.references(actor).await?.image()
        || expected_receipt != store.receipt_image_by_key(key).await?
    {
        return Err(posting_changed());
    }
    authority(ports, actor, permission).await?;
    purchases(ports, actor, purpose).await?;
    Ok(result)
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

/// Retained `payrollPostingPrerequisiteConfirmation` (replay-only;
/// no new business command or receipt is made).
pub async fn confirm_posting(
    store: &mut dyn PostingStore,
    ports: &PostingPorts,
    actor: &PostingActor,
    input: &ConfirmationInput,
    key: &str,
) -> Result<ConfirmationResult, BusinessError> {
    if !valid_commit_key(key) {
        return Err(invalid(
            "COMMAND_KEY_REQUIRED",
            "Use the original Idempotency-Key.",
        ));
    }
    let kind = input.request.kind();
    let operation = operation_for(kind);
    let permission = if kind == "rate" {
        "finance.approve"
    } else {
        "finance.write"
    };
    store.lock_posting("confirm").await?;
    authority(ports, actor, permission).await?;
    purchases(ports, actor, "history").await?;
    let before = store.references(actor).await?;
    let (record_id, receipt_image) = store
        .command_receipt_record(key, operation, actor)
        .await?
        .ok_or_else(confirmation_not_found)?;
    let hash = fingerprint(
        actor,
        operation,
        &record_id,
        &super::domain::request_json(&input.request),
    );
    let original = store
        .replay(actor, key, operation, &record_id, &hash)
        .await?;
    let native_source = match kind {
        "chart" => before
            .charts
            .iter()
            .find(|row| row.id == record_id)
            .map(|row| row.source.clone()),
        "account" => before
            .accounts
            .iter()
            .find(|row| row.id == record_id)
            .map(|row| row.source.clone()),
        "period" => before
            .periods
            .iter()
            .find(|row| row.id == record_id)
            .map(|row| row.source.clone()),
        _ => before
            .rates
            .iter()
            .find(|row| row.id == record_id)
            .map(|row| row.source.clone()),
    };
    if original.is_none()
        || result_id(original.as_ref().unwrap()) != Some(record_id.clone())
        || native_source.is_none()
        || !before
            .groups
            .iter()
            .any(|row| row.id == input.request.pay_group_id())
    {
        return Err(posting_changed());
    }
    let source: Value = serde_json::from_str(native_source.as_deref().unwrap_or(""))
        .map_err(|_| posting_changed())?;
    let state = if kind == "rate" {
        "confirmed".to_owned()
    } else if kind == "period" {
        field_str(&source, "state").unwrap_or_default().to_owned()
    } else {
        field_str(&source, "status").unwrap_or_default().to_owned()
    };
    let allowed: &[&str] = match kind {
        "chart" => &["draft", "active", "archived"],
        "account" => &["active", "inactive"],
        "period" => &["open", "closing", "closed"],
        _ => &["confirmed"],
    };
    if !matches!(
        state.as_str(),
        "draft" | "active" | "archived" | "inactive" | "open" | "closing" | "closed" | "confirmed"
    ) || !allowed.contains(&state.as_str())
    {
        return Err(posting_changed());
    }
    let version = if kind == "rate" {
        None
    } else {
        let raw = if kind == "period" {
            field_i64(&source, "close_version")
        } else {
            field_i64(&source, "version")
        };
        let minimum = if kind == "period" { 0 } else { 1 };
        match raw {
            Some(value) if value >= minimum => Some(value),
            _ => return Err(posting_changed()),
        }
    };
    if before.image() != store.references(actor).await?.image()
        || store.receipt_image_by_key(key).await? != Some(receipt_image)
    {
        return Err(posting_changed());
    }
    authority(ports, actor, permission).await?;
    purchases(ports, actor, "history").await?;
    Ok(ConfirmationResult {
        kind: input.kind.clone(),
        command_id: key.to_owned(),
        pay_group_id: input.request.pay_group_id().to_owned(),
        id: record_id,
        status: state,
        version,
    })
}

fn canonical(value: &Value) -> String {
    fn sorted(value: &Value) -> Value {
        match value {
            Value::Object(map) => {
                let mut entries: Vec<(&String, &Value)> = map.iter().collect();
                entries.sort_by(|a, b| a.0.cmp(b.0));
                let mut out = serde_json::Map::new();
                for (key, item) in entries {
                    out.insert(key.clone(), sorted(item));
                }
                Value::Object(out)
            }
            Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
            other => other.clone(),
        }
    }
    serde_json::to_string(&sorted(value)).unwrap_or_default()
}

fn unchanged_except(before: &str, after: &str, fields: &[&str]) -> bool {
    let parse = |text: &str| -> Option<Value> { serde_json::from_str(text).ok() };
    let (Some(mut left), Some(mut right)) = (parse(before), parse(after)) else {
        return false;
    };
    for slot in [&mut left, &mut right] {
        if let Value::Object(map) = slot {
            for field in fields {
                map.remove(*field);
            }
        }
    }
    canonical(&left) == canonical(&right)
}

/// Retained `cancelFinalPayPreparation` (owned transaction,
/// replay, version and blocker gates, guarded own-transition).
pub async fn cancel_final_pay(
    store: &mut dyn PostingStore,
    ports: &PostingPorts,
    actor: &PostingActor,
    run_id: &str,
    input: &FinalPayInput,
    key: &str,
    now_ms: i64,
) -> Result<FinalPayResult, BusinessError> {
    require_permission(actor, "payroll.prepare")?;
    payroll_scope(actor)?;
    store.lock_final_pay().await?;
    if !store.cancellation_grant(actor).await? {
        return Err(cancellation_forbidden());
    }
    let schema_available = store.final_pay_schema().await?;
    let prior = store.receipt_exists(key).await?;
    let purpose = if !prior { "settle-existing" } else { "history" };
    ports
        .purchase
        .check(actor, "people.payroll", purpose)
        .await?;
    if !schema_available {
        return Err(final_pay_schema_required());
    }
    let source = store
        .final_pay_source(actor, run_id, "")
        .await?
        .filter(|row| row.company_id == actor.company_id && row.run_id == run_id);
    let Some(source) = source else {
        return Err(final_pay_not_found());
    };
    let owner = source.prepared_by == actor.user_id
        || store.same_person(actor, &source.prepared_by).await?
        || source.assignee_id.as_deref() == Some(actor.user_id.as_str());
    if !owner {
        return Err(final_pay_not_found());
    }
    let hash = fingerprint(
        actor,
        OP_FINAL_PAY_CANCEL,
        &source.id,
        &final_pay_json(input),
    );
    if let Some(replay) = store
        .replay(actor, key, OP_FINAL_PAY_CANCEL, &source.id, &hash)
        .await?
    {
        let valid = store.final_pay_valid(&source.id).await?;
        let terminal = store
            .final_pay_terminal(&actor.company_id, &source.id)
            .await?;
        let matches = field_str(&replay, "id") == Some(source.id.as_str())
            && field_str(&replay, "runId") == Some(run_id)
            && field_str(&replay, "cancellationId")
                == Some(format!("final-pay-cancel-event-{key}").as_str());
        if !valid || !terminal || !matches {
            return Err(final_pay_changed());
        }
        return serde_json::from_value(replay).map_err(|_| unavailable());
    }
    if source.version != input.expected_version
        || source.run_version != input.expected_run_version
        || source.task_version != input.expected_task_version
        || source.case_version != input.expected_case_version
    {
        return Err(final_pay_versions_changed());
    }
    if let Some(blocker) = final_pay_blocker(&source) {
        return Err(final_pay_unavailable(blocker));
    }
    let result = FinalPayResult {
        id: source.id.clone(),
        run_id: source.run_id.clone(),
        task_id: source.task_id.clone(),
        case_id: source.case_id.clone(),
        status: "cancelled".to_owned(),
        version: source.version + 1,
        run_version: source.run_version + 1,
        task_version: source.task_version,
        case_version: source.case_version,
        cancellation_id: format!("final-pay-cancel-event-{key}"),
    };
    if !valid_commit_key(key) {
        return Err(commit_key_required());
    }
    if !store.final_pay_guard(&source).await? {
        return Err(final_pay_changed());
    }
    store
        .commit_final_pay(actor, &source, input, key, now_ms, &result)
        .await?;
    // Retained own-transition assertion on the re-read source.
    let after = store
        .final_pay_source(actor, run_id, &result.cancellation_id)
        .await?;
    let Some(after) = after else {
        return Err(final_pay_changed());
    };
    let transition_ok = after.status == "cancelled"
        && after.run_status == "cancelled"
        && after.version == result.version
        && after.run_version == result.run_version
        && after.task_image == source.task_image
        && after.case_image == source.case_image
        && after.engagement_image == source.engagement_image
        && after.children_image == source.children_image
        && after.events_image == source.events_image
        && after.no_money_effects
        && unchanged_except(
            &source.preparation_image,
            &after.preparation_image,
            &["status", "version", "updated_at"],
        )
        && unchanged_except(
            &source.run_image,
            &after.run_image,
            &["status", "version", "updated_at"],
        );
    if !transition_ok || !store.final_pay_valid(&source.id).await? {
        return Err(final_pay_changed());
    }
    let full = store
        .final_pay_source(actor, run_id, "")
        .await?
        .ok_or_else(final_pay_changed)?;
    let confirm = store
        .final_pay_source(actor, run_id, "")
        .await?
        .ok_or_else(final_pay_changed)?;
    if confirm.image != full.image {
        return Err(final_pay_changed());
    }
    ports
        .purchase
        .check(actor, "people.payroll", purpose)
        .await?;
    Ok(result)
}

fn prerequisite_group(row: &super::domain::PayGroupRow) -> PrerequisiteGroup {
    PrerequisiteGroup {
        id: row.id.clone(),
        name: row.name.clone(),
        currency: row.currency.clone(),
        status: row.status.clone(),
    }
}

/// Retained `payrollPostingPrerequisites` read: Company finance.approve
/// selector, history-purchase gate, reference image re-check and the
/// honest active chart/account/period/rate arrays for the selected
/// pay group. Queued-authority re-read/stamp comparison stays the
/// composition fence, as on the write paths.
pub async fn prerequisites(
    store: &mut dyn PostingStore,
    ports: &PostingPorts,
    actor: &PostingActor,
    pay_group_id: Option<&str>,
) -> Result<PrerequisitesView, BusinessError> {
    if actor.branch_id.is_some() || actor.department_id.is_some() || !actor.has("finance.approve") {
        return Ok(prerequisite_empty(&actor.company_id, "authority-required"));
    }
    store.lock_posting("").await?;
    authority(ports, actor, "finance.approve").await?;
    let mut accesses = Vec::with_capacity(CAPABILITIES.len());
    for capability in CAPABILITIES {
        accesses.push(ports.purchase.access(actor, capability).await?);
    }
    if !accesses.iter().all(|access| access.history) {
        return Ok(prerequisite_empty(&actor.company_id, "purchase-required"));
    }
    let refs = store.references(actor).await?;
    let groups: Vec<PrerequisiteGroup> = refs
        .groups
        .iter()
        .filter(|group| group.status == "active")
        .map(prerequisite_group)
        .collect();
    let group = pay_group_id.and_then(|selected| refs.groups.iter().find(|row| row.id == selected));
    let mut base = prerequisite_empty(
        &actor.company_id,
        if pay_group_id.is_some() {
            "pay-group-unavailable"
        } else {
            "pay-group-required"
        },
    );
    base.available = true;
    base.groups = groups;
    let mut supported = true;
    if let Some(group) = group {
        let configured = store
            .money_scale(&actor.company_id, &group.currency)
            .await?;
        match require_money_scale(configured, &group.currency) {
            Ok(()) => {}
            Err(error)
                if matches!(
                    error.code,
                    "CURRENCY_SCALE_REQUIRED" | "FINANCE_CURRENCY_SCALE_UNSUPPORTED"
                ) =>
            {
                supported = false;
            }
            Err(error) => return Err(error),
        }
    }
    authority(ports, actor, "finance.approve").await?;
    if refs.image() != store.references(actor).await?.image() {
        return Err(posting_changed());
    }
    purchases(ports, actor, "history").await?;
    let Some(group) = group else {
        return Ok(base);
    };
    let active =
        group.status == "active" && supported && accesses.iter().all(|access| access.new_work);
    let can_write = actor.has("finance.write") && actor.has("finance.read");
    let charts: Vec<PrerequisiteChart> = refs
        .charts
        .iter()
        .filter(|row| row.status == "active" && row.base_currency == group.currency)
        .map(|row| PrerequisiteChart {
            id: row.id.clone(),
            name: row.name.clone(),
            base_currency: row.base_currency.clone(),
        })
        .collect();
    let accounts: Vec<PrerequisiteAccount> = refs
        .accounts
        .iter()
        .filter(|row| {
            row.status == "active"
                && row.currency.as_deref() == Some(group.currency.as_str())
                && charts.iter().any(|chart| chart.id == row.chart_id)
                && ["asset", "liability", "expense"].contains(&row.category.as_str())
        })
        .map(|row| PrerequisiteAccount {
            id: row.id.clone(),
            chart_id: row.chart_id.clone(),
            code: row.code.clone(),
            name: row.name.clone(),
            category: row.category.clone(),
            currency: row.currency.clone().unwrap_or_default(),
            control_kind: row.control_kind.clone(),
        })
        .collect();
    let periods: Vec<PrerequisitePeriod> = refs
        .periods
        .iter()
        .filter(|row| row.state == "open")
        .map(|row| PrerequisitePeriod {
            id: row.id.clone(),
            name: row.name.clone(),
            start_date: date10(&row.start_date),
            end_date: date10(&row.end_date),
            state: row.state.clone(),
            version: row.version,
        })
        .collect();
    let rates: Vec<PrerequisiteRate> = refs
        .rates
        .iter()
        .filter(|row| row.currency == group.currency)
        .map(|row| PrerequisiteRate {
            id: row.id.clone(),
            currency: row.currency.clone(),
            effective_date: date10(&row.effective_date),
            currency_per_usd: trim_rate_text(&row.currency_per_usd),
            confirmed_at: row.confirmed_at,
        })
        .collect();
    Ok(PrerequisitesView {
        context_key: Some(context_key(actor, &refs, &group.id)),
        selection: Some(prerequisite_group(group)),
        can_create_chart: active && can_write,
        can_create_account: active && can_write,
        can_create_period: active && can_write,
        can_confirm_rate: active && group.currency != "USD",
        charts,
        accounts,
        periods,
        rates,
        unavailable_reason: if !supported {
            Some("currency-unsupported".to_owned())
        } else if group.status != "active" {
            Some("pay-group-unavailable".to_owned())
        } else {
            None
        },
        ..base
    })
}

/// Retained `getFinalPayCancellation` read (application `read` plus
/// the adapter terminal/purchase adjustments): Company payroll.prepare
/// authority with the cancellation grant, owner-only source, blocker
/// mapping and the settle-existing purchase verdict on `canCancel`.
pub async fn final_pay_view(
    store: &mut dyn PostingStore,
    ports: &PostingPorts,
    actor: &PostingActor,
    run_id: &str,
) -> Result<FinalPayView, BusinessError> {
    require_permission(actor, "payroll.prepare")?;
    payroll_scope(actor)?;
    store.lock_final_pay().await?;
    if !store.cancellation_grant(actor).await? {
        return Err(cancellation_forbidden());
    }
    let schema_available = store.final_pay_schema().await?;
    ports
        .purchase
        .check(actor, "people.payroll", "history")
        .await?;
    let source = store
        .final_pay_source(actor, run_id, "")
        .await?
        .filter(|row| row.company_id == actor.company_id && row.run_id == run_id);
    let Some(source) = source else {
        return Err(final_pay_not_found());
    };
    let owner = source.prepared_by == actor.user_id
        || store.same_person(actor, &source.prepared_by).await?
        || source.assignee_id.as_deref() == Some(actor.user_id.as_str());
    if !owner {
        return Err(final_pay_not_found());
    }
    let blocker = final_pay_blocker(&source);
    let mut view = FinalPayView {
        company_id: source.company_id.clone(),
        preparation_id: source.id.clone(),
        run_id: source.run_id.clone(),
        task_id: source.task_id.clone(),
        case_id: source.case_id.clone(),
        version: source.version,
        run_version: source.run_version,
        task_version: source.task_version,
        case_version: source.case_version,
        status: source.status.clone(),
        run_status: source.run_status.clone(),
        schema_available,
        can_cancel: schema_available && blocker.is_none(),
        unavailable_reason: if schema_available {
            blocker.map(str::to_owned)
        } else {
            Some("schema-required".to_owned())
        },
    };
    if schema_available
        && view.status == "cancelled"
        && !store
            .final_pay_terminal(&actor.company_id, &source.id)
            .await?
    {
        view.can_cancel = false;
        view.unavailable_reason = Some("source-unavailable".to_owned());
    }
    let access = ports.purchase.access(actor, "people.payroll").await?;
    if !access.settle_existing {
        view.can_cancel = false;
    }
    Ok(view)
}

/// Retained `issuePostedPayslips` (purchase fence, replay, current
/// access, posted-source gate, per-item snapshot preparation and
/// the guarded ledger commit).
pub async fn issue_payslips(
    store: &mut dyn PostingStore,
    ports: &PostingPorts,
    actor: &PostingActor,
    run_id: &str,
    input: &IssueInput,
    key: &str,
    now_ms: i64,
) -> Result<IssueResult, BusinessError> {
    require_permission(actor, "finance.approve")?;
    payslip_scope(actor)?;
    ports
        .purchase
        .check(actor, "people.payroll", "history")
        .await?;
    let hash = fingerprint(actor, OP_ISSUE_PAYSLIPS, run_id, &issue_json(input));
    if let Some(replay) = store
        .replay(actor, key, OP_ISSUE_PAYSLIPS, run_id, &hash)
        .await?
    {
        return serde_json::from_value(replay).map_err(|_| unavailable());
    }
    // Retained `currentAccess` (broad payroll.read or own grant).
    let permission = if actor.has("payroll.read")
        && actor.branch_id.is_none()
        && actor.department_id.is_none()
    {
        "payroll.read"
    } else {
        "self.requests"
    };
    if !actor.has(permission) {
        return Err(payslip_not_found_role());
    }
    if !store.active_grant(actor, permission, now_ms).await? {
        return Err(payslip_not_found_grant());
    }
    let (journal_id, posting_version) = store
        .payslip_posting(run_id, &actor.company_id, input.expected_version)
        .await?
        .ok_or_else(payslip_changed_posting)?;
    let run = store
        .issuable_run(run_id, &actor.company_id)
        .await?
        .filter(|row| row.input_digest.as_deref().is_some_and(|d| !d.is_empty()));
    let Some(run) = run else {
        return Err(payslip_not_postable());
    };
    let input_digest = run.input_digest.clone().unwrap_or_default();
    let items = store.issuable_items(&actor.company_id, run_id).await?;
    if items.is_empty() {
        return Err(payslip_empty());
    }
    let company_name = store
        .company_name(&actor.company_id)
        .await?
        .unwrap_or_else(|| actor.company_id.clone());
    let mut prepared: Vec<PreparedSlip> = Vec::new();
    for item in &items {
        let input_value: Value = serde_json::from_str(&item.input_snapshot_json)
            .map_err(|_| payslip_changed_identity())?;
        let result_value: Value =
            serde_json::from_str(&item.result_json).map_err(|_| payslip_changed_identity())?;
        let payee_id = input_value
            .get("payee")
            .and_then(|v| v.get("id"))
            .and_then(Value::as_str);
        let legal_name = input_value
            .get("payee")
            .and_then(|v| v.get("legal_name"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        if payee_id != Some(item.person_id.as_str())
            || legal_name.is_empty()
            || item.gross_minor - item.deductions_minor != item.net_minor
        {
            return Err(payslip_changed_identity());
        }
        let job_title = input_value
            .get("engagement")
            .and_then(|v| v.get("job_title"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let source_digest = payslip_source_digest(
            &input_digest,
            &item.id,
            &item.input_snapshot_json,
            &item.result_json,
        );
        let statutory = result_value
            .get("statutory")
            .is_some_and(|v| !v.is_null() && v != &Value::Bool(false));
        let snapshot_json = payslip_snapshot_json(
            &actor.company_id,
            &company_name,
            &item.person_id,
            &item.engagement_id,
            legal_name,
            &job_title,
            run_id,
            run.revision,
            run.version,
            &run.mode,
            &run.period_start,
            &run.period_end,
            &run.pay_date,
            &run.currency,
            &input_digest,
            &journal_id,
            now_ms,
            item.gross_minor,
            item.deductions_minor,
            item.employer_cost_minor,
            item.net_minor,
            &input_value,
            &result_value,
            statutory,
            &source_digest,
        );
        let (html, checksum) = render_payslip(
            &company_name,
            legal_name,
            &job_title,
            &item.person_id,
            run_id,
            run.revision,
            &run.mode,
            &run.period_start,
            &run.period_end,
            &run.pay_date,
            &run.currency,
            &journal_id,
            item.gross_minor,
            item.deductions_minor,
            item.net_minor,
            &result_value,
            statutory,
            &source_digest,
        );
        prepared.push(PreparedSlip {
            id: format!("payslip-{run_id}-{}", item.id),
            item_id: item.id.clone(),
            engagement_id: item.engagement_id.clone(),
            person_id: item.person_id.clone(),
            recipient_user_id: item.recipient_user_id.clone(),
            input_snapshot_json: item.input_snapshot_json.clone(),
            result_json: item.result_json.clone(),
            net_minor: item.net_minor,
            run_revision: run.revision,
            run_version: run.version,
            pay_date: run.pay_date.clone(),
            currency: run.currency.clone(),
            gross_minor: item.gross_minor,
            deductions_minor: item.deductions_minor,
            source_digest,
            snapshot_json,
            html,
            checksum,
        });
    }
    if !valid_commit_key(key) {
        return Err(commit_key_required());
    }
    store
        .commit_payslips(
            actor,
            key,
            input,
            run_id,
            input.expected_version,
            posting_version,
            prepared,
            now_ms,
        )
        .await
}
