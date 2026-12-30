use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    ASSET_DOCS, AccountOption, Asset, AssetDetailView, AssetEvent, AssetPage, AssetWorkspaceView,
    AssetsError, AssetsPort, ChartOption, CompleteRequest, ConditionRequest, Consumption,
    CreatePlanRequest, CreateRequest, CreateWorkRequest, DocBind, DocCreate, DocLink,
    DocQuery, DocReserve, DocSet, DocStatus, DocWithdraw, DowntimeEvidence, DowntimePage,
    DowntimeQuery,
    FinanceOption,
    FinancialAccountRequest, FinancialAsset, FinancialAssetOutcome, FinancialCancelOutcome,
    FinancialChartRequest, FinancialCreateRequest, FinancialDecideOutcome,
    FinancialDecideRequest, FinancialDecisionRequest, FinancialDepreciateOutcome,
    FinancialDepreciateRequest,
    FinancialDepreciation, FinancialDetailView, FinancialDisposal,
    FinancialDisposalRequest, FinancialEditRequest, FinancialEvent, FinancialLink, FinancialPage,
    FinancialPeriodRequest, FinancialPrepareOutcome, FinancialPrerequisites, FinancialRateRequest,
    FinancialRecognizeOutcome, FinancialRecognizeRequest, IssuePartRequest, LIST_PAGE_SIZE,
    LinkFinanceRequest, LotAllocation, MaintenanceReference, NodeOption, Occurrence, PeriodOption,
    PlaceRequest, Plan, PlanChangeRequest, PlanDetailView, PlanPage, RateOption, RetireOutcome,
    RetireRequest,
    RevisePlanRequest, ScheduleRequest, SpareLotOption, SpareStockOption, Work, WorkAssetOption,
    WORK_DOCS, WorkChangeRequest, WorkDetailView, WorkEvent, WorkJournalView, WorkOutcome,
    WorkPage,
    WorkWorkspaceView,
    decimal_cost_ok,
    decimal_minor_exact, doc_file_error, doc_media, valid_date, valid_money, valid_rate_quote,
};

const CSS: &str = include_str!("assets.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";
const FINANCIAL_SIGN_IN_TEXT: &str =
    "Sign-in required. Sign in to view financial assets, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub amount: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a AssetsError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, AssetsError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn money(minor: i64, currency: &str) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    let whole = grouped(abs / 100);
    let text = format!("{sign}{whole}.{:02}", abs % 100);
    if currency.trim().is_empty() {
        text
    } else {
        format!("{text} {currency}")
    }
}

fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn error_line(error: &AssetsError) -> String {
    match error {
        AssetsError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        AssetsError::Forbidden => {
            "You don't have permission to view assets in this workspace. Ask an administrator if you need access."
                .to_owned()
        }
        AssetsError::NotFound => "That record was not found.".to_owned(),
        AssetsError::Conflict(message) => {
            if message.trim().is_empty() {
                "This record changed since you loaded it. Refresh to load the current record, then try again."
                    .to_owned()
            } else {
                format!("{message} Refresh to load the current record, then try again.")
            }
        }
        AssetsError::Unavailable(message) => message.clone(),
        AssetsError::Invalid(message) => message.clone(),
    }
}

pub fn financial_error_line(error: &AssetsError) -> String {
    match error {
        AssetsError::Unauthorized => FINANCIAL_SIGN_IN_TEXT.to_owned(),
        _ => error_line(error),
    }
}

pub fn retryable(error: &AssetsError) -> bool {
    matches!(
        error,
        AssetsError::Unauthorized
            | AssetsError::Forbidden
            | AssetsError::Conflict(_)
            | AssetsError::Unavailable(_)
    )
}

pub fn retry_after_reject(error: &AssetsError) -> bool {
    !matches!(error, AssetsError::Unavailable(_))
}

pub fn sign_in_href(error: &AssetsError) -> Option<&'static str> {
    match error {
        AssetsError::Unauthorized => Some("/login"),
        _ => None,
    }
}

pub fn asset_row(asset: &Asset) -> Row {
    Row {
        id: asset.id.clone(),
        title: join_bits(&[&asset.code, &asset.name]),
        sub: join_bits(&[&asset.category, &asset.state]),
        amount: money(asset.cost_minor, &asset.currency),
    }
}

pub fn work_row(work: &Work) -> Row {
    let scheduled = if work.scheduled_at.is_some() {
        scheduled_label(work)
    } else {
        String::new()
    };
    Row {
        id: work.id.clone(),
        title: work.title.clone(),
        sub: join_bits(&[
            &work.asset_code,
            &work.asset_name,
            &work.priority,
            &work.state,
            &scheduled,
        ]),
        amount: String::new(),
    }
}

fn join_bits(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join(" · ")
}

pub fn asset_rows(page: &AssetPage) -> Vec<Row> {
    page.items.iter().map(asset_row).collect()
}

pub fn work_rows(page: &WorkPage) -> Vec<Row> {
    page.items.iter().map(work_row).collect()
}

pub fn shown_count(total: usize, shown: usize) -> usize {
    let want = if shown == 0 { LIST_PAGE_SIZE } else { shown };
    want.min(total)
}

pub fn has_next_page(total: usize, shown: usize) -> bool {
    shown_count(total, shown) < total
}

pub fn next_shown(total: usize, shown: usize) -> usize {
    shown_count(total, shown)
        .saturating_add(LIST_PAGE_SIZE)
        .min(total)
}

pub fn kept_pick(picked: &Option<String>, rows: &[Row], ready: bool) -> Option<String> {
    if !ready {
        return picked.clone();
    }
    picked
        .as_ref()
        .filter(|id| rows.iter().any(|row| &row.id == *id))
        .cloned()
}

fn pick_after_detail<T>(
    picked: &Option<String>,
    detail: Option<&Result<Option<T>, AssetsError>>,
) -> Option<String> {
    match detail {
        Some(Err(error)) if record_unavailable(error) => None,
        Some(Ok(None)) => None,
        _ => picked.clone(),
    }
}

pub fn asset_pick_after_detail(
    picked: &Option<String>,
    detail: Option<&Result<Option<AssetDetailView>, AssetsError>>,
) -> Option<String> {
    pick_after_detail(picked, detail)
}

pub fn financial_pick_after_detail(
    picked: &Option<String>,
    detail: Option<&Result<Option<FinancialDetailView>, AssetsError>>,
) -> Option<String> {
    pick_after_detail(picked, detail)
}

pub fn work_pick_after_detail(
    picked: &Option<String>,
    detail: Option<&Result<Option<WorkDetailView>, AssetsError>>,
) -> Option<String> {
    pick_after_detail(picked, detail)
}

pub fn plan_pick_after_detail(
    picked: &Option<String>,
    detail: Option<&Result<Option<PlanDetailView>, AssetsError>>,
) -> Option<String> {
    pick_after_detail(picked, detail)
}

pub fn selected_asset_detail<'a>(
    picked: &Option<String>,
    detail: Option<&'a Result<Option<AssetDetailView>, AssetsError>>,
) -> Option<&'a AssetDetailView> {
    let want = asset_pick_after_detail(picked, detail)?;
    match detail {
        Some(Ok(Some(view))) if view.asset.id == want => Some(view),
        _ => None,
    }
}

fn selected_detail<'a, T>(
    picked: &Option<String>,
    detail: Option<&'a Result<Option<T>, AssetsError>>,
    id: impl Fn(&T) -> &str,
) -> Option<&'a T> {
    let want = picked.as_ref()?;
    match detail {
        Some(Err(error)) if record_unavailable(error) => None,
        Some(Ok(Some(view))) if id(view) == want.as_str() => Some(view),
        _ => None,
    }
}

pub fn selected_financial_detail<'a>(
    picked: &Option<String>,
    detail: Option<&'a Result<Option<FinancialDetailView>, AssetsError>>,
) -> Option<&'a FinancialDetailView> {
    selected_detail(picked, detail, |view| view.detail.id.as_str())
}

pub fn selected_work_detail<'a>(
    picked: &Option<String>,
    detail: Option<&'a Result<Option<WorkDetailView>, AssetsError>>,
) -> Option<&'a WorkDetailView> {
    selected_detail(picked, detail, |view| view.work.id.as_str())
}

pub fn selected_plan_detail<'a>(
    picked: &Option<String>,
    detail: Option<&'a Result<Option<PlanDetailView>, AssetsError>>,
) -> Option<&'a PlanDetailView> {
    selected_detail(picked, detail, |view| view.plan.id.as_str())
}

fn record_heading(label: &str, id: &str, ok: bool) -> String {
    if ok {
        format!("{label} {id}")
    } else {
        label.to_owned()
    }
}

pub const PLAN_OVERLAY_CSS: &str = ".ast-plan-scrim{position:fixed;inset:0;z-index:40;border:0;padding:0;background:rgba(10,16,24,.45);cursor:pointer}.ast-plan-overlay{position:fixed;top:0;right:0;bottom:0;z-index:41;width:min(560px,100vw);overflow-y:auto;box-sizing:border-box;margin:0;border-radius:0}@media (prefers-reduced-motion:reduce){.ast-plan-scrim,.ast-plan-overlay{transition:none!important;animation:none!important}}";

pub fn plan_overlay_id(want: &Option<String>, open: &Option<String>) -> Option<String> {
    match (want, open) {
        (Some(want), Some(open)) if want == open => Some(want.clone()),
        _ => None,
    }
}

pub fn plan_focus_after_close(picked: &Option<String>, open: &Option<String>) -> Option<String> {
    match open {
        Some(id) if picked.as_ref() == Some(id) => Some(id.clone()),
        _ => picked.clone(),
    }
}

pub fn plan_row_dom_id(id: &str) -> String {
    format!("ast-plan-row-{id}")
}

pub fn plan_focus_script(id: &str) -> String {
    format!(
        "document.getElementById({:?})?.focus();",
        plan_row_dom_id(id)
    )
}

#[cfg(target_arch = "wasm32")]
fn focus_plan_row(id: &str) {
    document::eval(&plan_focus_script(id));
}

#[cfg(not(target_arch = "wasm32"))]
fn focus_plan_row(_id: &str) {}

pub fn assign_dirty(placement: &str, custodian: &str, reason: &str, held: bool) -> bool {
    held || !placement.trim().is_empty() || !custodian.trim().is_empty() || !reason.trim().is_empty()
}

pub fn condition_dirty(current: &str, initial: &str, reason: &str, held: bool) -> bool {
    held || current != initial || !reason.trim().is_empty()
}

pub fn link_dirty(finance: &str, reason: &str, held: bool) -> bool {
    held || !finance.trim().is_empty() || !reason.trim().is_empty()
}

pub fn reason_dirty(reason: &str, held: bool) -> bool {
    held || !reason.trim().is_empty()
}

pub fn revise_dirty(
    title: &str,
    initial_title: &str,
    priority: &str,
    initial_priority: &str,
    owner: &str,
    initial_owner: &str,
    interval: &str,
    initial_interval: &str,
    due: &str,
    initial_due: &str,
    zone: &str,
    initial_zone: &str,
    lead: &str,
    initial_lead: &str,
    reason: &str,
    held: bool,
) -> bool {
    held || title != initial_title || priority != initial_priority || owner != initial_owner || interval != initial_interval || due != initial_due || zone != initial_zone || lead != initial_lead || !reason.trim().is_empty()
}

pub fn plan_action_dirty(action: &str, initial_action: &str, reason: &str, held: bool) -> bool {
    held || action != initial_action || !reason.trim().is_empty()
}

pub fn docs_dirty(
    purpose: &str,
    first_purpose: &str,
    caption: &str,
    reason: &str,
    has_file: bool,
    held: bool,
) -> bool {
    held
        || has_file
        || purpose != first_purpose
        || !caption.trim().is_empty()
        || !reason.trim().is_empty()
}

pub fn work_dirty(
    action: &str,
    first_action: &str,
    owner: &str,
    when: &str,
    condition: &str,
    evidence: &str,
    spare: &str,
    quantity: &str,
    entry_date: &str,
    lots: &HashMap<String, String>,
    reason: &str,
    held: bool,
) -> bool {
    held
        || action != first_action
        || !owner.trim().is_empty()
        || !when.trim().is_empty()
        || condition != "good"
        || !evidence.trim().is_empty()
        || !spare.trim().is_empty()
        || !quantity.trim().is_empty()
        || !entry_date.trim().is_empty()
        || lots.values().any(|value| !value.trim().is_empty())
        || !reason.trim().is_empty()
}

pub fn same_pick(picked: &Option<String>, target: &Option<String>) -> bool {
    picked == target
}

pub fn discard_clears(picked: &Option<String>, target: &Option<String>) -> bool {
    picked != target
}

pub fn drawer_dirty(panels: &BTreeMap<String, bool>) -> bool {
    panels.values().any(|dirty| *dirty)
}

pub fn guard_close(dirty: bool, target: Option<String>) -> Option<Option<String>> {
    if dirty {
        Some(target)
    } else {
        None
    }
}

pub fn kept_drawer_pick(
    picked: &Option<String>,
    rows: &[Row],
    ready: bool,
    dirty: bool,
    detail_confirms: bool,
) -> Option<String> {
    let kept = kept_pick(picked, rows, ready);
    if kept.is_some() || !dirty || !detail_confirms {
        return kept;
    }
    picked.clone()
}

pub fn kept_work_drawer_pick(
    picked: &Option<String>,
    rows: &[Row],
    ready: bool,
    dirty: bool,
    detail: Option<&WorkDetailView>,
) -> Option<String> {
    let confirms = detail.is_some_and(|view| picked.as_ref() == Some(&view.work.id));
    let resumed = detail.is_some_and(|view| {
        view.work.blocked_reason.trim().is_empty()
            && maintenance_resumed_event(view).is_some()
            && maintenance_retained_block_event(view).is_some()
    });
    kept_drawer_pick(picked, rows, ready, dirty, confirms).or_else(|| {
        if confirms && resumed {
            picked.clone()
        } else {
            None
        }
    })
}

pub fn ctx_scope(holding_slug: &str, port: usize, id: &str) -> String {
    format!("{holding_slug}\u{1f}{port:x}\u{1f}{id}")
}

fn scoped_key(holding_slug: &str, stamp: &str, id: &str) -> String {
    format!("{holding_slug}\u{1f}{stamp}\u{1f}{id}")
}

pub fn port_scope(holding_slug: &str, port: &Arc<dyn AssetsPort>, id: &str) -> String {
    let stamp = port.scope_stamp();
    if stamp.is_empty() {
        return ctx_scope(holding_slug, Arc::as_ptr(port) as *const () as usize, id);
    }
    scoped_key(holding_slug, &stamp, id)
}

pub fn asset_page_rows(page: &AssetPage, filter: Custody, shown: usize) -> Vec<Row> {
    let all: Vec<Row> = custody_assets(page, filter)
        .iter()
        .map(|asset| asset_row(*asset))
        .collect();
    let count = shown_count(all.len(), shown);
    all.into_iter().take(count).collect()
}

pub fn work_page_rows(page: &WorkPage, shown: usize) -> Vec<Row> {
    let all = work_rows(page);
    let count = shown_count(all.len(), shown);
    all.into_iter().take(count).collect()
}

pub fn work_matches(work: &Work, term: &str, state: &str, priority: &str) -> bool {
    let want = term.trim().to_lowercase();
    let found = want.is_empty()
        || [
            work.title.as_str(),
            work.asset_code.as_str(),
            work.asset_name.as_str(),
            work.priority.as_str(),
            work.state.as_str(),
            work.owner.as_str(),
        ]
        .iter()
        .any(|text| text.to_lowercase().contains(&want));
    found
        && (state.trim().is_empty() || work.state.trim() == state.trim())
        && (priority.trim().is_empty() || work.priority.trim() == priority.trim())
}

pub fn matching_work<'a>(
    page: &'a WorkPage,
    term: &str,
    state: &str,
    priority: &str,
) -> Vec<&'a Work> {
    page.items
        .iter()
        .filter(|work| work_matches(work, term, state, priority))
        .collect()
}

pub fn work_states(page: &WorkPage) -> Vec<String> {
    distinct_texts(
        &page
            .items
            .iter()
            .map(|work| work.state.clone())
            .collect::<Vec<String>>(),
    )
}

pub fn work_priorities(page: &WorkPage) -> Vec<String> {
    distinct_texts(
        &page
            .items
            .iter()
            .map(|work| work.priority.clone())
            .collect::<Vec<String>>(),
    )
}

pub fn work_page_rows_filtered(
    page: &WorkPage,
    term: &str,
    state: &str,
    priority: &str,
    shown: usize,
) -> Vec<Row> {
    let all: Vec<Row> = matching_work(page, term, state, priority)
        .iter()
        .map(|work| work_row(*work))
        .collect();
    let count = shown_count(all.len(), shown);
    all.into_iter().take(count).collect()
}

pub fn plan_page_rows(page: &PlanPage, shown: usize) -> Vec<Row> {
    let all = plan_rows(page);
    let count = shown_count(all.len(), shown);
    all.into_iter().take(count).collect()
}

pub fn plan_matches(plan: &Plan, term: &str, state: &str, priority: &str) -> bool {
    let want = term.trim().to_lowercase();
    let found = want.is_empty()
        || [
            plan.title.as_str(),
            plan.asset_code.as_str(),
            plan.asset_name.as_str(),
            plan.priority.as_str(),
            plan.state.as_str(),
            plan.owner.as_str(),
            plan.time_zone.as_str(),
        ]
        .iter()
        .any(|text| text.to_lowercase().contains(&want));
    found
        && (state.trim().is_empty() || plan.state.trim() == state.trim())
        && (priority.trim().is_empty() || plan.priority.trim() == priority.trim())
}

pub fn matching_plans<'a>(
    page: &'a PlanPage,
    term: &str,
    state: &str,
    priority: &str,
) -> Vec<&'a Plan> {
    page.items
        .iter()
        .filter(|plan| plan_matches(plan, term, state, priority))
        .collect()
}

pub fn plan_states(page: &PlanPage) -> Vec<String> {
    distinct_texts(
        &page
            .items
            .iter()
            .map(|plan| plan.state.clone())
            .collect::<Vec<String>>(),
    )
}

pub fn plan_priorities(page: &PlanPage) -> Vec<String> {
    distinct_texts(
        &page
            .items
            .iter()
            .map(|plan| plan.priority.clone())
            .collect::<Vec<String>>(),
    )
}

pub fn plan_page_rows_filtered(
    page: &PlanPage,
    term: &str,
    state: &str,
    priority: &str,
    shown: usize,
) -> Vec<Row> {
    let all: Vec<Row> = matching_plans(page, term, state, priority)
        .iter()
        .map(|plan| plan_row(*plan))
        .collect();
    let count = shown_count(all.len(), shown);
    all.into_iter().take(count).collect()
}

pub fn generated_occurrences<'a>(view: &'a PlanDetailView) -> Vec<&'a Occurrence> {
    let mut seen: Vec<&str> = Vec::new();
    let mut out: Vec<&Occurrence> = Vec::new();
    for occurrence in &view.occurrences {
        let work_id = occurrence.work_order_id.trim();
        if work_id.is_empty() || seen.contains(&work_id) {
            continue;
        }
        seen.push(work_id);
        out.push(occurrence);
    }
    out
}

pub fn occurrence_row(occurrence: &Occurrence) -> Row {
    let work_id = occurrence.work_order_id.trim();
    Row {
        id: work_id.to_owned(),
        title: join_bits(&[&occurrence.due_local, &occurrence.status]),
        sub: join_bits(&[
            &scheduled_text(Some(occurrence.due_at)),
            &format!("Work {work_id}"),
        ]),
        amount: work_id.to_owned(),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Custody {
    #[default]
    All,
    Named,
    Unnamed,
}

pub fn named(asset: &Asset) -> bool {
    !asset.custodian.trim().is_empty()
}

pub fn custody_label(asset: &Asset) -> String {
    if named(asset) {
        format!("Custodian named · {}", asset.custodian.trim())
    } else {
        "No custodian named".to_owned()
    }
}

pub fn custody_counts(page: &AssetPage) -> (usize, usize) {
    let named_count = page.items.iter().filter(|asset| named(asset)).count();
    (named_count, page.items.len() - named_count)
}

pub fn custody_assets<'a>(page: &'a AssetPage, filter: Custody) -> Vec<&'a Asset> {
    page.items
        .iter()
        .filter(|asset| match filter {
            Custody::All => true,
            Custody::Named => named(asset),
            Custody::Unnamed => !named(asset),
        })
        .collect()
}

pub fn asset_matches(asset: &Asset, term: &str, category: &str, status: &str) -> bool {
    crate::port::asset_matches_query(
        asset,
        &crate::port::AssetQuery {
            term: term.to_owned(),
            category: category.to_owned(),
            status: status.to_owned(),
            unit: String::new(),
        },
    )
}

pub fn register_assets<'a>(
    page: &'a AssetPage,
    filter: Custody,
    term: &str,
    category: &str,
    status: &str,
) -> Vec<&'a Asset> {
    custody_assets(page, filter)
        .into_iter()
        .filter(|asset| asset_matches(asset, term, category, status))
        .collect()
}

fn distinct_texts(values: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for value in values {
        let text = value.trim().to_owned();
        if !text.is_empty() && !out.contains(&text) {
            out.push(text);
        }
    }
    out
}

pub fn register_categories(page: &AssetPage) -> Vec<String> {
    distinct_texts(
        &page
            .items
            .iter()
            .map(|asset| asset.category.clone())
            .collect::<Vec<String>>(),
    )
}

pub fn register_statuses(page: &AssetPage) -> Vec<String> {
    distinct_texts(
        &page
            .items
            .iter()
            .map(|asset| asset.state.clone())
            .collect::<Vec<String>>(),
    )
}

pub fn asset_page_rows_filtered(
    page: &AssetPage,
    filter: Custody,
    term: &str,
    category: &str,
    status: &str,
    shown: usize,
) -> Vec<Row> {
    let all: Vec<Row> = register_assets(page, filter, term, category, status)
        .iter()
        .map(|asset| asset_row(*asset))
        .collect();
    let count = shown_count(all.len(), shown);
    all.into_iter().take(count).collect()
}

pub fn named_detail(view: &AssetDetailView) -> bool {
    !view.custodian_id.trim().is_empty() || named(&view.asset)
}

pub fn place_blocker(view: &AssetDetailView) -> Option<String> {
    if !view.can_create {
        return Some("You don't have permission to assign custody in this workspace.".to_owned());
    }
    if view.version < 1 {
        return Some(
            "This record has no current version to assign against. Refresh and try again."
                .to_owned(),
        );
    }
    if view.asset.condition == "unsafe" {
        return Some("Resolve the unsafe condition before placing this asset.".to_owned());
    }
    if !matches!(view.asset.state.as_str(), "registered" | "in_service") {
        return Some(format!(
            "Only available assets can be placed. This asset is {}.",
            view.asset.state
        ));
    }
    if view.asset.cost_minor > 0 && view.finance_asset_id.trim().is_empty() {
        return Some("Link a Finance asset before placing this cost-bearing asset.".to_owned());
    }
    if view.asset.cost_minor > 0 {
        let recognized = view.linked_finance.as_ref().is_some_and(|finance| {
            finance.id == view.finance_asset_id.trim()
                && finance
                    .activation_journal_id
                    .as_deref()
                    .is_some_and(|journal| !journal.trim().is_empty())
        });
        if !recognized {
            return Some(
                "The linked Finance asset is not recognized in service. Refresh the record and review the Finance link before placing this asset."
                    .to_owned(),
            );
        }
    }
    if view.people.is_empty() {
        return Some("No active people are available to assign as custodian.".to_owned());
    }
    None
}

pub fn place_input_error(
    placement: &str,
    custodian_id: &str,
    reason: &str,
) -> Option<&'static str> {
    if custodian_id.trim().is_empty() {
        Some("Choose a custodian.")
    } else if !(2..=200).contains(&placement.trim().chars().count()) {
        Some("Enter a placement between 2 and 200 characters.")
    } else if !(3..=2000).contains(&reason.trim().chars().count()) {
        Some("Enter a reason between 3 and 2000 characters.")
    } else {
        None
    }
}

pub fn place_error_field(message: &str) -> Option<&'static str> {
    match message {
        "Choose a custodian." => Some("ast-custodian"),
        "Enter a placement between 2 and 200 characters." => Some("ast-placement"),
        "Enter a reason between 3 and 2000 characters." => Some("ast-reason"),
        _ => None,
    }
}

#[cfg(test)]
mod place_error_tests {
    use super::*;

    #[test]
    fn place_error_field_maps_each_field_message() {
        assert_eq!(
            place_error_field(place_input_error("", "", "").unwrap()),
            Some("ast-custodian")
        );
        assert_eq!(
            place_error_field(place_input_error("x", "person-1", "because").unwrap()),
            Some("ast-placement")
        );
        assert_eq!(
            place_error_field(place_input_error("Bay 4", "person-1", "no").unwrap()),
            Some("ast-reason")
        );
        assert_eq!(place_error_field("Retry the submitted custody assignment first, or refresh the record to start again."), None);
        assert_eq!(place_error_field(""), None);
    }
}

pub fn place_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-place-{nonce}"))
    } else {
        None
    }
}

pub fn place_intent_error(
    held: &PlaceRequest,
    placement: &str,
    custodian_id: &str,
    reason: &str,
    expected_version: i64,
) -> Option<&'static str> {
    if held.placement.trim() != placement.trim()
        || held.custodian_id.trim() != custodian_id.trim()
        || held.reason.trim() != reason.trim()
        || held.expected_version != expected_version
    {
        Some("Retry the submitted custody assignment first, or refresh the record to start again.")
    } else {
        None
    }
}

pub fn place_retry_blocked(pending: bool, error: Option<&AssetsError>) -> bool {
    pending || matches!(error, Some(error) if !retry_after_reject(error))
}

pub fn place_stale_blocker(
    view: &AssetDetailView,
    held: Option<&PlaceRequest>,
    done_version: Option<i64>,
) -> Option<String> {
    let held = held?;
    if let Some(done) = done_version {
        if view.version > done {
            return Some(format!(
                "This record changed since this custody assignment was recorded (version {done}). Reload the record to review the current detail."
            ));
        }
        return None;
    }
    if held.expected_version != view.version {
        return Some(format!(
            "This record changed since you prepared this custody assignment (version {}). Refresh the record to start again.",
            held.expected_version
        ));
    }
    None
}

#[cfg(test)]
mod place_stale_tests {
    use super::*;

    fn view(version: i64, custodian_id: &str) -> AssetDetailView {
        AssetDetailView {
            asset: Asset {
                id: "ast1".to_owned(),
                code: "AST-1".to_owned(),
                name: "Pump".to_owned(),
                category: "pump".to_owned(),
                cost_minor: 0,
                currency: "THB".to_owned(),
                condition: "good".to_owned(),
                state: "in_service".to_owned(),
                placement: "Bay 2".to_owned(),
                custodian: "Nok".to_owned(),
            },
            version,
            custodian_id: custodian_id.to_owned(),
            can_create: true,
            register_settle_existing: None,
            can_review: false,
            can_link_finance: false,
            finance_asset_id: String::new(),
            finance_asset_version: None,
            finance_options: Vec::new(),
            people: Vec::new(),
            actor_id: "u1".to_owned(),
            retire_requester: String::new(),
            history: Vec::new(),
            maintenance: Vec::new(),
            linked_finance: None,
        }
    }

    fn held(version: i64) -> PlaceRequest {
        PlaceRequest {
            expected_version: version,
            placement: "Bay 2".to_owned(),
            custodian_id: "u1".to_owned(),
            reason: "New bay".to_owned(),
            idempotency_key: "assets-place-test".to_owned(),
        }
    }

    #[test]
    fn stale_intent_after_custodian_change_needs_refresh() {
        let held = held(3);
        let changed = view(4, "u2");
        let message = place_stale_blocker(&changed, Some(&held), None).expect("stale intent");
        assert!(message.contains("Refresh the record"));
        assert!(message.contains("start again"));
    }

    #[test]
    fn stale_receipt_after_later_change_needs_reload() {
        let held = held(3);
        let later = view(5, "u2");
        let message = place_stale_blocker(&later, Some(&held), Some(4)).expect("stale receipt");
        assert!(message.contains("Reload the record"));
    }

    #[test]
    fn retry_blocked_while_pending_or_unknown() {
        let conflict = AssetsError::Conflict(String::new());
        let unknown = AssetsError::Unavailable("down".to_owned());
        assert!(place_retry_blocked(true, Some(&conflict)));
        assert!(place_retry_blocked(false, Some(&unknown)));
        assert!(place_retry_blocked(true, Some(&unknown)));
        assert!(!place_retry_blocked(false, Some(&conflict)));
        assert!(!place_retry_blocked(
            false,
            Some(&AssetsError::Invalid("x".to_owned()))
        ));
        assert!(!place_retry_blocked(false, None));
    }

    #[test]
    fn current_intent_and_receipt_are_not_stale() {
        let held = held(3);
        assert_eq!(place_stale_blocker(&view(3, "u2"), Some(&held), None), None);
        assert_eq!(
            place_stale_blocker(&view(4, "u1"), Some(&held), Some(4)),
            None
        );
    }
}

pub fn pending_retirement_request<'a>(view: &'a AssetDetailView) -> Option<&'a AssetEvent> {
    if view.asset.state != "retirement_pending" {
        return None;
    }
    view.history
        .iter()
        .rev()
        .find(|event| event.action == "retire-request")
}

pub fn retirement_history_rows(view: &AssetDetailView) -> Vec<Row> {
    view.history
        .iter()
        .filter(|event| matches!(event.action.as_str(), "retire-request" | "retire-approve"))
        .map(|event| {
            let actor = event.actor_id.trim();
            let who = if actor.is_empty() {
                String::new()
            } else if event.action == "retire-approve" {
                format!("Approved by {actor}")
            } else {
                format!("Requested by {actor}")
            };
            let at = if event.created_at > 0 {
                scheduled_text(Some(event.created_at))
            } else {
                String::new()
            };
            Row {
                id: event.id.clone(),
                title: format!("Version {} · {}", event.version, event.action),
                sub: join_bits(&[&who, &event.reason]),
                amount: at,
            }
        })
        .collect()
}

pub fn retire_renewable(view: &AssetDetailView) -> bool {
    view.asset.state == "retirement_pending"
        && !view.actor_id.trim().is_empty()
        && view.retire_requester == view.actor_id
}

pub fn retire_blocker(view: &AssetDetailView) -> Option<String> {
    if !view.can_create {
        return Some(
            "You don't have permission to request retirement in this workspace.".to_owned(),
        );
    }
    if view.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again.".to_owned(),
        );
    }
    if matches!(view.asset.state.as_str(), "registered" | "in_service") {
        return None;
    }
    if view.asset.state == "retirement_pending" {
        if retire_renewable(view) {
            return None;
        }
        return Some(
            "Only the original retirement requester can review and renew this pending request."
                .to_owned(),
        );
    }
    Some(format!(
        "Retirement cannot be requested for this asset. This asset is {}.",
        view.asset.state
    ))
}

pub fn approve_blocker(view: &AssetDetailView) -> Option<String> {
    if !view.can_create {
        return Some(
            "You don't have permission to approve retirement in this workspace.".to_owned(),
        );
    }
    if !view.can_review {
        return Some(
            "You don't have permission to review retirements in this workspace.".to_owned(),
        );
    }
    if view.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again.".to_owned(),
        );
    }
    if view.asset.state != "retirement_pending" {
        return Some("Retirement is not awaiting review for this asset.".to_owned());
    }
    if view.actor_id.trim().is_empty() {
        return Some(
            "We could not confirm the current reviewer for this asset. Refresh the record and try again."
                .to_owned(),
        );
    }
    if !view.actor_id.trim().is_empty()
        && !view.retire_requester.trim().is_empty()
        && view.retire_requester == view.actor_id
    {
        return Some("A different reviewer must approve this retirement.".to_owned());
    }
    if view.asset.cost_minor > 0 {
        let linked_id = view.finance_asset_id.trim();
        let disposal_blocked = linked_id.is_empty()
            || view.linked_finance.as_ref().is_some_and(|finance| {
                finance.id != linked_id || !finance.has_posted_disposal
            });
        if disposal_blocked {
            return Some(
                "Finance must post the linked asset disposal before physical retirement can be approved."
                    .to_owned(),
            );
        }
    }
    None
}

pub fn retire_input_error(reason: &str) -> Option<&'static str> {
    if !(3..=2000).contains(&reason.trim().chars().count()) {
        Some("Enter a reason between 3 and 2000 characters.")
    } else {
        None
    }
}

pub fn retire_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-retire-{nonce}"))
    } else {
        None
    }
}

pub fn retire_stale_blocker(
    view: &AssetDetailView,
    held: Option<&RetireRequest>,
    done_version: Option<i64>,
) -> Option<String> {
    let held = held?;
    if let Some(done) = done_version {
        if view.version > done {
            return Some(format!(
                "This record changed since this retirement change was recorded (version {done}). Reload the record to review the current detail."
            ));
        }
        return None;
    }
    if held.expected_version != view.version {
        return Some(format!(
            "This record changed since you prepared this retirement change (version {}). Refresh the record to start again.",
            held.expected_version
        ));
    }
    None
}

pub fn retirement_readback_confirmed(
    view: &AssetDetailView,
    done: &RetireOutcome,
    approve: bool,
) -> bool {
    let expected_status = if approve { "retired" } else { "retirement_pending" };
    let expected_action = if approve {
        "retire-approve"
    } else {
        "retire-request"
    };
    if view.asset.id != done.id
        || view.version != done.version
        || view.asset.state != expected_status
        || done.status != expected_status
        || view.retire_requester.trim().is_empty()
    {
        return false;
    }
    if approve
        && (!view.custodian_id.trim().is_empty() || !view.asset.placement.trim().is_empty())
    {
        return false;
    }
    let Some(event) = view
        .history
        .iter()
        .rev()
        .find(|event| event.version == done.version)
    else {
        return false;
    };
    event.action == expected_action
        && event.asset_id == done.id
        && event.lifecycle_status == expected_status
        && !event.actor_id.trim().is_empty()
        && !event.reason.trim().is_empty()
        && if approve {
            event.actor_id != view.retire_requester
        } else {
            event.actor_id == view.retire_requester
        }
}

pub const RETIRE_RELOAD_TEXT: &str = "This retirement change may already have been recorded. Reload the record to check the current detail before trying again.";

pub fn retire_reload_required(error: &AssetsError) -> bool {
    !retry_after_reject(error)
}

pub fn retire_submit_blocked(error: Option<&AssetsError>) -> bool {
    error.is_some_and(retire_reload_required)
}

pub async fn retire_submit(
    port: &dyn AssetsPort,
    id: &str,
    request: &RetireRequest,
    approve: bool,
) -> Result<RetireOutcome, AssetsError> {
    let done = if approve {
        port.approve_retirement(id, request).await?
    } else {
        port.request_retirement(id, request).await?
    };
    let readback = port.get_asset_detail(id).await?;
    match readback {
        Some(view) if retirement_readback_confirmed(&view, &done, approve) => Ok(done),
        _ => Err(AssetsError::Unavailable(
            "asset retirement readback mismatch".into(),
        )),
    }
}

#[cfg(test)]
mod retire_stale_tests {
    use super::*;

    fn view(version: i64, retire_requester: &str) -> AssetDetailView {
        AssetDetailView {
            asset: Asset {
                id: "ast1".to_owned(),
                code: "AST-1".to_owned(),
                name: "Pump".to_owned(),
                category: "pump".to_owned(),
                cost_minor: 0,
                currency: "THB".to_owned(),
                condition: "good".to_owned(),
                state: "retirement_pending".to_owned(),
                placement: "Bay 2".to_owned(),
                custodian: "Nok".to_owned(),
            },
            version,
            custodian_id: "u1".to_owned(),
            can_create: true,
            register_settle_existing: None,
            can_review: true,
            can_link_finance: false,
            finance_asset_id: String::new(),
            finance_asset_version: None,
            finance_options: Vec::new(),
            people: Vec::new(),
            actor_id: "u9".to_owned(),
            retire_requester: retire_requester.to_owned(),
            history: Vec::new(),
            maintenance: Vec::new(),
            linked_finance: None,
        }
    }

    fn held(version: i64) -> RetireRequest {
        RetireRequest {
            expected_version: version,
            reason: "Surplus to requirement".to_owned(),
            idempotency_key: "assets-retire-test".to_owned(),
        }
    }

    #[test]
    fn stale_intent_after_requester_change_needs_refresh() {
        let held = held(3);
        let changed = view(4, "u9");
        let message = retire_stale_blocker(&changed, Some(&held), None).expect("stale intent");
        assert!(message.contains("Refresh the record"));
        assert!(message.contains("start again"));
    }

    #[test]
    fn stale_receipt_after_later_change_needs_reload() {
        let held = held(3);
        let later = view(5, "u2");
        let message = retire_stale_blocker(&later, Some(&held), Some(4)).expect("stale receipt");
        assert!(message.contains("Reload the record"));
    }

    #[test]
    fn current_intent_and_receipt_are_not_stale() {
        let held = held(3);
        assert_eq!(
            retire_stale_blocker(&view(3, "u2"), Some(&held), None),
            None
        );
        assert_eq!(
            retire_stale_blocker(&view(4, "u2"), Some(&held), Some(4)),
            None
        );
    }
}

pub fn condition_blocker(view: &AssetDetailView) -> Option<String> {
    if !view.can_create {
        return Some("You don't have permission to record condition in this workspace.".to_owned());
    }
    if view.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again.".to_owned(),
        );
    }
    if view.asset.state == "retired" {
        return Some("A retired asset cannot receive a current condition.".to_owned());
    }
    None
}

pub fn condition_input_error(condition: &str, reason: &str) -> Option<&'static str> {
    if !matches!(condition, "good" | "degraded" | "unsafe") {
        Some("Choose a condition.")
    } else if !(3..=2000).contains(&reason.trim().chars().count()) {
        Some("Enter a reason between 3 and 2000 characters.")
    } else {
        None
    }
}

pub fn condition_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-condition-{nonce}"))
    } else {
        None
    }
}

pub fn finance_candidate<'a>(
    view: &'a AssetDetailView,
    finance_asset_id: &str,
) -> Option<&'a FinanceOption> {
    view.finance_options
        .iter()
        .find(|option| option.id == finance_asset_id)
}

pub fn link_candidates(view: &AssetDetailView) -> Vec<&FinanceOption> {
    view.finance_options
        .iter()
        .filter(|option| {
            option.currency == view.asset.currency
                && option.cost_minor == view.asset.cost_minor
                && option
                    .activation_journal_id
                    .as_deref()
                    .is_some_and(|journal| !journal.trim().is_empty())
                && (option.status == "in_service"
                    || (option.status == "retired" && view.asset.state == "retirement_pending"))
        })
        .collect()
}

fn finance_label(option: &FinanceOption) -> String {
    join_bits(&[&option.asset_number, &option.name, &option.currency])
}

pub fn link_blocker(view: &AssetDetailView) -> Option<String> {
    if !view.can_link_finance {
        return Some(
            "You don't have permission to link a Finance asset in this workspace.".to_owned(),
        );
    }
    if view.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again.".to_owned(),
        );
    }
    if !view.finance_asset_id.trim().is_empty() {
        return Some("The recorded Finance asset cannot be replaced.".to_owned());
    }
    if link_candidates(view).is_empty() {
        return Some("No recognized Finance asset is available to link.".to_owned());
    }
    None
}

pub fn link_input_error(
    finance_asset_id: &str,
    finance_asset_version: i64,
    reason: &str,
) -> Option<&'static str> {
    if finance_asset_id.trim().is_empty() || finance_asset_version < 1 {
        Some("Choose a Finance asset.")
    } else if !(3..=2000).contains(&reason.trim().chars().count()) {
        Some("Enter a reason between 3 and 2000 characters.")
    } else {
        None
    }
}

pub fn link_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-link-finance-{nonce}"))
    } else {
        None
    }
}

pub fn create_branches(view: &AssetWorkspaceView) -> Vec<&NodeOption> {
    view.nodes
        .iter()
        .filter(|node| matches!(node.kind.as_str(), "branch" | "headquarters"))
        .collect()
}

pub fn create_departments<'a>(
    view: &'a AssetWorkspaceView,
    branch_id: &str,
) -> Vec<&'a NodeOption> {
    let branch_id = branch_id.trim();
    if branch_id.is_empty() {
        return Vec::new();
    }
    view.nodes
        .iter()
        .filter(|node| node.kind == "department" && node.branch_id.as_deref() == Some(branch_id))
        .collect()
}

pub fn create_finance_options(view: &AssetWorkspaceView) -> Vec<&FinanceOption> {
    view.finance_options
        .iter()
        .filter(|option| {
            option.status == "in_service"
                && option
                    .activation_journal_id
                    .as_deref()
                    .is_some_and(|journal| !journal.trim().is_empty())
        })
        .collect()
}

pub fn create_blocker(view: &AssetWorkspaceView) -> Option<String> {
    if !view.can_create {
        return Some("You don't have permission to register assets in this workspace.".to_owned());
    }
    if create_branches(view).is_empty() {
        return Some("No branch is available to register this asset under.".to_owned());
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub fn create_input_error(
    branch_id: &str,
    code: &str,
    name: &str,
    category: &str,
    currency: &str,
    cost: &str,
    acquired_date: &str,
    warranty_end: &str,
    finance_asset_id: &str,
    finance_asset_version: i64,
) -> Option<&'static str> {
    if branch_id.trim().is_empty() {
        Some("Choose a branch.")
    } else if !(1..=80).contains(&code.trim().chars().count()) {
        Some("Enter an asset code of at most 80 characters.")
    } else if !(2..=160).contains(&name.trim().chars().count()) {
        Some("Enter an asset name between 2 and 160 characters.")
    } else if !(2..=80).contains(&category.trim().chars().count()) {
        Some("Enter an asset category between 2 and 80 characters.")
    } else if currency.trim().chars().count() != 3 {
        Some("Use a three-letter ISO currency.")
    } else if !decimal_cost_ok(cost.trim()) {
        Some("Enter a valid acquisition cost.")
    } else if !valid_date(acquired_date.trim()) {
        Some("Enter a real date in YYYY-MM-DD form.")
    } else if !warranty_end.trim().is_empty() && !valid_date(warranty_end.trim()) {
        Some("Enter a real date in YYYY-MM-DD form.")
    } else if finance_asset_id.trim().is_empty() != (finance_asset_version < 1) {
        Some("Choose a Finance asset.")
    } else {
        None
    }
}

pub fn create_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-create-{nonce}"))
    } else {
        None
    }
}

pub fn work_reason_error(reason: &str) -> Option<&'static str> {
    if !(3..=2000).contains(&reason.trim().chars().count()) {
        Some("Enter a reason between 3 and 2000 characters.")
    } else {
        None
    }
}

pub fn retained_block_reason(view: &WorkDetailView) -> Option<String> {
    view.history
        .iter()
        .rev()
        .find(|event| event.action == "block")
        .map(|event| event.reason.trim())
        .filter(|reason| !reason.is_empty())
        .map(str::to_owned)
}

pub fn blocked_reason_text(view: &WorkDetailView) -> Option<String> {
    if view.work.state != "blocked" {
        return None;
    }
    let field = view.work.blocked_reason.trim();
    if !field.is_empty() {
        return Some(field.to_owned());
    }
    retained_block_reason(view)
}

pub fn completion_outcome(view: &WorkDetailView) -> Option<(String, String)> {
    let condition = view.work.resulting_condition.trim();
    if condition.is_empty() {
        return None;
    }
    Some((
        condition.to_owned(),
        view.work.completion_evidence.trim().to_owned(),
    ))
}

pub fn work_done_matches(done: &WorkOutcome, held: &WorkIntent, work_id: &str) -> bool {
    done.id == work_id
        && held.expected_version().checked_add(1) == Some(done.version)
        && done.status == work_after_status(held.action())
}

pub fn resume_closed(
    fresh: &WorkDetailView,
    request: &WorkChangeRequest,
    done: &WorkOutcome,
) -> bool {
    fresh.work.id == done.id
        && fresh.work.version == done.version
        && request.expected_version.checked_add(1) == Some(done.version)
        && done.status == "in_progress"
        && fresh.work.state == "in_progress"
        && fresh.work.blocked_reason.trim().is_empty()
        && blocked_reason_text(fresh).is_none()
        && retained_block_reason(fresh).is_some()
        && maintenance_retained_block_event(fresh).is_some()
        && fresh
            .history
            .iter()
            .rev()
            .find(|event| event.action == "resume")
            .is_some_and(|event| {
                event.version == done.version
                    && event.status == "in_progress"
                    && event.reason.trim() == request.reason.trim()
                    && !event.reason.trim().is_empty()
            })
}

pub fn downtime_window(view: &WorkDetailView) -> Option<String> {
    let started = view.work.downtime_started_at?;
    let start = scheduled_text(Some(started));
    Some(match view.work.downtime_ended_at {
        Some(ended) => format!("{start} to {}", scheduled_text(Some(ended))),
        None => format!("{start} · ongoing"),
    })
}

pub fn linked_asset_status(view: &WorkDetailView) -> Option<(String, String)> {
    let asset = view
        .assets
        .iter()
        .find(|asset| asset.id == view.work.asset_id)?;
    let condition = asset.condition.trim();
    let lifecycle = asset.lifecycle_status.trim();
    if condition.is_empty() && lifecycle.is_empty() {
        return None;
    }
    Some((condition.to_owned(), lifecycle.to_owned()))
}

pub fn work_is_owner(view: &WorkDetailView) -> bool {
    !view.actor_id.trim().is_empty() && view.work.owner_id == view.actor_id
}

pub fn work_can_act(view: &WorkDetailView) -> bool {
    view.can_create && (view.work.can_review || (work_is_owner(view) && view.work.owner_eligible))
}

pub fn work_allowed_actions(state: &str) -> Vec<&'static str> {
    match state {
        "open" | "scheduled" => vec!["schedule", "start", "cancel"],
        "in_progress" => vec!["block", "issue-part", "complete", "cancel"],
        "blocked" => vec!["resume", "cancel"],
        _ => Vec::new(),
    }
}

pub fn work_after_status(action: &str) -> &'static str {
    match action {
        "schedule" => "scheduled",
        "start" | "resume" | "issue-part" => "in_progress",
        "block" => "blocked",
        "complete" => "completed",
        "cancel" => "cancelled",
        _ => "",
    }
}

pub fn work_action_label(action: &str) -> &'static str {
    match action {
        "schedule" => "Schedule work",
        "start" => "Start work",
        "block" => "Block work",
        "resume" => "Resume work",
        "issue-part" => "Issue spare parts",
        "complete" => "Complete work",
        "cancel" => "Cancel work",
        _ => "Record action",
    }
}

pub fn work_action_blocker(view: &WorkDetailView, action: &str) -> Option<String> {
    if !view.can_create {
        return Some("You don't have permission to change work in this workspace.".to_owned());
    }
    if view.work.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again.".to_owned(),
        );
    }
    if !work_can_act(view) {
        return Some(
            "Only the current owner or an eligible reviewer can perform this action.".to_owned(),
        );
    }
    if !work_allowed_actions(&view.work.state).contains(&action) {
        return Some(format!(
            "Work in state {} cannot be {}. Refresh to review the current work.",
            view.work.state, action
        ));
    }
    None
}

pub fn work_blocker(view: &WorkDetailView) -> Option<String> {
    if !view.can_create {
        return Some("You don't have permission to change work in this workspace.".to_owned());
    }
    if view.work.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again.".to_owned(),
        );
    }
    if !work_can_act(view) {
        return Some(
            "Only the current owner or an eligible reviewer can perform this action.".to_owned(),
        );
    }
    if work_allowed_actions(&view.work.state).is_empty() {
        return Some(format!(
            "This work is {} and cannot change further.",
            view.work.state
        ));
    }
    None
}

pub fn schedule_input_error(
    owner_id: &str,
    scheduled_at: i64,
    reason: &str,
) -> Option<&'static str> {
    if owner_id.trim().is_empty() {
        Some("Choose an owner.")
    } else if scheduled_at < 1 {
        Some("Enter a valid scheduled time.")
    } else {
        work_reason_error(reason)
    }
}

pub fn complete_input_error(condition: &str, evidence: &str, reason: &str) -> Option<&'static str> {
    if !matches!(condition, "good" | "degraded" | "unsafe") {
        Some("Choose a resulting condition.")
    } else if !(3..=4000).contains(&evidence.trim().chars().count()) {
        Some("Enter completion evidence between 3 and 4000 characters.")
    } else {
        work_reason_error(reason)
    }
}

pub fn work_key(action: &str) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-work-{action}-{nonce}"))
    } else {
        None
    }
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn work_datetime_ms(value: &str) -> Option<i64> {
    let text = value.trim();
    let bytes = text.as_bytes();
    if !matches!(bytes.len(), 16 | 19)
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || (bytes.len() == 19 && bytes[16] != b':')
    {
        return None;
    }
    for (index, byte) in bytes.iter().enumerate() {
        if !matches!(index, 4 | 7 | 10 | 13 | 16) && !byte.is_ascii_digit() {
            return None;
        }
    }
    if !valid_date(&text[0..10]) {
        return None;
    }
    let hour: i64 = text[11..13].parse().ok()?;
    let minute: i64 = text[14..16].parse().ok()?;
    let second: i64 = if bytes.len() == 19 {
        text[17..19].parse().ok()?
    } else {
        0
    };
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let year: i64 = text[0..4].parse().ok()?;
    let month: i64 = text[5..7].parse().ok()?;
    let day: i64 = text[8..10].parse().ok()?;
    let ms =
        ((days_from_civil(year, month, day) * 24 + hour) * 60 + minute) * 60_000 + second * 1000;
    (ms >= 1).then_some(ms)
}

pub fn downtime_input_error(from: &str, to: &str, text: &str) -> Option<&'static str> {
    let Some(from_ms) = work_datetime_ms(from) else {
        return Some("Enter a valid start date and time in UTC.");
    };
    let Some(to_ms) = work_datetime_ms(to) else {
        return Some("Enter a valid end date and time in UTC.");
    };
    if from_ms >= to_ms {
        return Some("Choose an end after the start.");
    }
    if text.chars().count() > 200 {
        return Some("Search text must be 200 characters or fewer.");
    }
    None
}

pub fn downtime_duration(started_at: i64, ended_at: i64) -> String {
    let secs = ended_at.saturating_sub(started_at).div_euclid(1000).max(0);
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3600;
    let minutes = (secs % 3600) / 60;
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else if minutes > 0 {
        format!("{minutes}m")
    } else {
        format!("{secs}s")
    }
}

pub fn downtime_row(evidence: &DowntimeEvidence) -> Row {
    Row {
        id: evidence.id.clone(),
        title: evidence.title.clone(),
        sub: join_bits(&[&evidence.asset_code, &evidence.asset_name, &evidence.status]),
        amount: downtime_duration(evidence.started_at, evidence.ended_at),
    }
}

pub fn downtime_work_id(evidence: &DowntimeEvidence) -> String {
    evidence.id.trim().to_owned()
}

pub fn openable_downtime<'a>(items: &'a [DowntimeEvidence]) -> Vec<&'a DowntimeEvidence> {
    items
        .iter()
        .filter(|evidence| !downtime_work_id(evidence).is_empty())
        .collect()
}

pub fn downtime_next_cursor(items: &[DowntimeEvidence]) -> Option<(i64, String)> {
    items.last().map(|last| (last.ended_at, last.id.clone()))
}

pub const DOWNTIME_WINDOW_MS: i64 = 90 * 86_400_000;

pub fn downtime_default_from(now_ms: i64) -> i64 {
    (now_ms - DOWNTIME_WINDOW_MS).max(0)
}

pub fn quantity_milli_of(value: &str) -> Option<i64> {
    const MAX_QUANTITY: i64 = 9_007_199_254_740_991;
    let text = value.trim();
    let (whole_text, fraction_text) = match text.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (text, None),
    };
    if whole_text.is_empty() || !whole_text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let whole: i64 = whole_text.parse().ok()?;
    let fraction: i64 = match fraction_text {
        None => 0,
        Some(fraction) => {
            if fraction.is_empty() || !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            if fraction.len() > 3 && fraction[3..].bytes().any(|byte| byte != b'0') {
                return None;
            }
            let mut padded = fraction[..fraction.len().min(3)].to_owned();
            while padded.len() < 3 {
                padded.push('0');
            }
            padded.parse().ok()?
        }
    };
    let milli = whole.checked_mul(1000)?.checked_add(fraction)?;
    (1..=MAX_QUANTITY).contains(&milli).then_some(milli)
}

pub fn milli_text(milli: i64) -> String {
    let sign = if milli < 0 { "-" } else { "" };
    let absolute = milli.unsigned_abs();
    let whole = absolute / 1000;
    let fraction = absolute % 1000;
    if fraction == 0 {
        format!("{sign}{whole}")
    } else {
        let mut text = format!("{fraction:03}");
        while text.ends_with('0') {
            text.pop();
        }
        format!("{sign}{whole}.{text}")
    }
}

pub fn spare_choices(view: &WorkDetailView) -> Vec<&SpareStockOption> {
    view.stock
        .iter()
        .filter(|choice| choice.available_milli > 0)
        .collect()
}

pub fn spare_lots_for<'a>(
    view: &'a WorkDetailView,
    choice: &SpareStockOption,
) -> Vec<&'a SpareLotOption> {
    view.lots
        .iter()
        .filter(|lot| {
            lot.warehouse_id == choice.warehouse_id && lot.product_id == choice.product_id
        })
        .collect()
}

pub fn spare_choice_label(choice: &SpareStockOption) -> String {
    join_bits(&[&choice.sku, &choice.product_name, &choice.warehouse_name])
        + &format!(" · {} {}", milli_text(choice.available_milli), choice.unit)
}

pub fn lot_label(lot: &SpareLotOption, unit: &str) -> String {
    let face = if !lot.serial_number.trim().is_empty() {
        lot.serial_number.trim()
    } else if !lot.lot_code.trim().is_empty() {
        lot.lot_code.trim()
    } else {
        lot.lot_id.trim()
    };
    format!(
        "{face} · available {} {unit}",
        milli_text(lot.quantity_milli)
    )
}

pub fn consumption_row(consumption: &Consumption) -> Row {
    Row {
        id: consumption.id.clone(),
        title: join_bits(&[
            &consumption.product_name,
            &milli_text(consumption.quantity_milli),
        ]),
        sub: consumption.journal_status.clone(),
        amount: money(consumption.value_minor, &consumption.currency),
    }
}

pub fn journal_href(holding_slug: &str, journal_id: &str) -> Option<String> {
    let slug = holding_slug.trim();
    if slug.is_empty()
        || slug.len() > 180
        || !slug
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return None;
    }
    let id = journal_id.trim();
    if id.is_empty()
        || id.len() > 180
        || !id.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
    {
        return None;
    }
    Some(format!("/holdings/{slug}/finance/accounting/journals/{id}"))
}

pub fn finance_asset_href(holding_slug: &str, asset_id: &str) -> Option<String> {
    let slug = holding_slug.trim();
    if slug.is_empty()
        || slug.len() > 180
        || !slug
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return None;
    }
    let id = asset_id.trim();
    if id.is_empty()
        || matches!(id, "." | "..")
        || id.len() > 180
        || !id.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
    {
        return None;
    }
    Some(format!("/holdings/{slug}/services/assets/accounting/{id}"))
}

pub fn spare_journal_links(holding_slug: &str, view: &WorkJournalView) -> Vec<Row> {
    if !view.can_read_finance {
        return Vec::new();
    }
    view.journals
        .iter()
        .filter_map(|journal| {
            let href = journal_href(holding_slug, &journal.journal_id)?;
            Some(Row {
                id: journal.consumption_id.clone(),
                title: "Review accounting".to_owned(),
                sub: journal.journal_id.clone(),
                amount: href,
            })
        })
        .collect()
}

pub fn register_href(holding_slug: &str, id: Option<&str>) -> Option<String> {
    let slug = holding_slug.trim();
    if slug.is_empty()
        || slug.len() > 180
        || !slug
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return None;
    }
    match id {
        None => Some(format!("/holdings/{slug}/services/assets/register")),
        Some(value) => {
            let id = value.trim();
            if id.is_empty()
                || matches!(id, "." | "..")
                || id.len() > 180
                || !id.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
                })
            {
                return None;
            }
            let mut encoded = String::with_capacity(id.len());
            for byte in id.bytes() {
                if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_') {
                    encoded.push(byte as char);
                } else {
                    encoded.push_str(&format!("%{byte:02X}"));
                }
            }
            Some(format!("/holdings/{slug}/services/assets/register/{encoded}"))
        }
    }
}

fn pct_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte == b' ' {
            out.push('+');
        } else if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn filter_part_ok(value: &str) -> bool {
    !value.contains('%')
        && !value.contains('\\')
        && !value.contains("//")
        && !value
            .chars()
            .any(|ch| ch != ' ' && (ch.is_control() || ch.is_whitespace()))
}

fn pct_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' => {
                let decoded = bytes
                    .get(index + 1..index + 3)
                    .and_then(|pair| std::str::from_utf8(pair).ok())
                    .and_then(|pair| u8::from_str_radix(pair, 16).ok());
                match decoded {
                    Some(byte) => {
                        out.push(byte);
                        index += 3;
                    }
                    None => {
                        out.push(b'%');
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn register_href_filtered(
    holding_slug: &str,
    id: Option<&str>,
    query: &crate::port::AssetQuery,
    unit: &str,
) -> Option<String> {
    query.suffix().ok()?;
    let unit = unit.trim();
    if unit.chars().count() > 200 {
        return None;
    }
    if !filter_part_ok(query.term.trim())
        || !filter_part_ok(query.category.trim())
        || !filter_part_ok(query.status.trim())
        || !filter_part_ok(unit)
    {
        return None;
    }
    let mut href = register_href(holding_slug, id)?;
    let mut parts = Vec::new();
    let term = query.term.trim();
    if !term.is_empty() {
        parts.push(format!("q={}", pct_encode(term)));
    }
    let category = query.category.trim();
    if !category.is_empty() {
        parts.push(format!("category={}", pct_encode(category)));
    }
    let status = query.status.trim();
    if !status.is_empty() {
        parts.push(format!("status={}", pct_encode(status)));
    }
    if !unit.is_empty() {
        parts.push(format!("unit={}", pct_encode(unit)));
    }
    if !parts.is_empty() {
        href.push('?');
        href.push_str(&parts.join("&"));
    }
    Some(href)
}

pub fn register_filter_from_query(query: &str) -> (crate::port::AssetQuery, String) {
    let mut term: Option<String> = None;
    let mut category: Option<String> = None;
    let mut status: Option<String> = None;
    let mut unit: Option<String> = None;
    let text = query.split('#').next().unwrap_or("");
    let text = text.strip_prefix('?').unwrap_or(text);
    for part in text.split('&') {
        if part.is_empty() {
            continue;
        }
        let (key, value) = match part.split_once('=') {
            Some((key, value)) => (key, value),
            None => (part, ""),
        };
        let slot = match pct_decode(key).as_str() {
            "q" => &mut term,
            "category" => &mut category,
            "status" => &mut status,
            "unit" => &mut unit,
            _ => continue,
        };
        if slot.is_none() {
            *slot = Some(pct_decode(value));
        }
    }
    let unit = unit.unwrap_or_default();
    (
        crate::port::AssetQuery {
            term: term.unwrap_or_default(),
            category: category.unwrap_or_default(),
            status: status.unwrap_or_default(),
            unit: unit.clone(),
        },
        unit,
    )
}

pub fn register_unit_known(unit: &str, nodes: &[NodeOption]) -> bool {
    let unit = unit.trim();
    unit.is_empty()
        || nodes.iter().any(|node| {
            node.id.trim() == unit
                && matches!(
                    node.kind.trim(),
                    "branch" | "headquarters" | "department"
                )
        })
}

pub fn register_unit_options(nodes: &[NodeOption]) -> Vec<NodeOption> {
    let mut out: Vec<NodeOption> = Vec::new();
    for node in nodes {
        let id = node.id.trim();
        if id.is_empty()
            || !matches!(
                node.kind.trim(),
                "branch" | "headquarters" | "department"
            )
        {
            continue;
        }
        if out.iter().any(|seen| seen.id.trim() == id) {
            continue;
        }
        out.push(NodeOption {
            id: id.to_owned(),
            kind: node.kind.trim().to_owned(),
            display_name: node.display_name.clone(),
            branch_id: node.branch_id.clone(),
        });
    }
    out
}

pub fn register_unit_label(node: &NodeOption) -> String {
    let name = node.display_name.trim();
    if name.is_empty() {
        node.id.trim().to_owned()
    } else {
        name.to_owned()
    }
}

pub fn register_workspace_categories(view: &AssetWorkspaceView) -> Vec<String> {
    register_categories(&AssetPage {
        items: view.items.clone(),
    })
}

pub fn register_workspace_statuses(view: &AssetWorkspaceView) -> Vec<String> {
    register_statuses(&AssetPage {
        items: view.items.clone(),
    })
}

pub fn register_facet_union(workspace_values: &[String], page_values: &[String]) -> Vec<String> {
    let mut out = workspace_values.to_vec();
    for value in page_values {
        if !out.contains(value) {
            out.push(value.clone());
        }
    }
    out
}

pub fn register_server_query(
    term: &str,
    category: &str,
    status: &str,
    unit: &str,
) -> crate::port::AssetQuery {
    crate::port::AssetQuery {
        term: term.to_owned(),
        category: category.to_owned(),
        status: status.to_owned(),
        unit: unit.trim().to_owned(),
    }
}

pub fn register_cleared_query() -> crate::port::AssetQuery {
    crate::port::AssetQuery::default()
}

pub fn linked_register_rows(holding_slug: &str, links: &[FinancialLink]) -> Vec<Row> {
    links
        .iter()
        .map(|link| Row {
            id: link.id.clone(),
            title: join_bits(&[&link.code, &link.name, &link.status]),
            sub: format!("v{}", link.version),
            amount: register_href(holding_slug, Some(&link.id)).unwrap_or_default(),
        })
        .collect()
}

pub fn register_prompt_visible(can_register_physical: bool, view: &FinancialDetailView) -> bool {
    can_register_physical && view.detail.status == "in_service" && view.physical_links.is_empty()
}

pub fn register_prompt_trusted(page: Option<&FinancialPage>, view: &FinancialDetailView) -> bool {
    let Some(page) = page else {
        return false;
    };
    if !page.available || !page.can_register_physical || !view.can_register_physical {
        return false;
    }
    let (Some(page_key), Some(view_key)) = (
        page.context_key.as_deref().map(str::trim),
        view.context_key.as_deref().map(str::trim),
    ) else {
        return false;
    };
    !page_key.is_empty()
        && page_key == view_key
        && register_prompt_visible(page.can_register_physical, view)
}

pub fn register_prompt_detail(view: &FinancialDetailView) -> bool {
    register_prompt_visible(view.can_register_physical, view)
}

pub fn support_issue_href(holding_slug: &str, path: &str) -> Option<String> {
    let slug = holding_slug.trim();
    if slug.is_empty()
        || slug.len() > 180
        || !slug
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return None;
    }
    if !path.starts_with("/support?")
        || path
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control() || matches!(ch, '#' | '"' | '<'))
    {
        return None;
    }
    Some(format!("/holdings/{slug}{path}"))
}

pub fn issue_blocker(view: &WorkDetailView) -> Option<String> {
    if let Some(blocker) = work_action_blocker(view, "issue-part") {
        return Some(blocker);
    }
    if spare_choices(view).is_empty() {
        return Some(
            "No available spare stock. Receive or reserve the required parts before issuing them."
                .to_owned(),
        );
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub fn issue_input_error(
    view: &WorkDetailView,
    warehouse_id: &str,
    product_id: &str,
    quantity: &str,
    entry_date: &str,
    allocations: &[(String, String)],
    reason: &str,
) -> Option<&'static str> {
    let choice = view.stock.iter().find(|choice| {
        choice.warehouse_id == warehouse_id.trim() && choice.product_id == product_id.trim()
    });
    let Some(choice) = choice else {
        return Some("Choose a spare part and warehouse.");
    };
    if choice.available_milli < 1 {
        return Some("Choose an available spare part and warehouse.");
    }
    let Some(amount) = quantity_milli_of(quantity) else {
        return Some("Enter a quantity greater than zero.");
    };
    if amount > choice.available_milli {
        return Some("The quantity exceeds available spare stock.");
    }
    if !valid_date(entry_date.trim()) {
        return Some("Enter a real date in YYYY-MM-DD form.");
    }
    if allocations.len() > 200 {
        return Some("Allocate at most 200 lots.");
    }
    let mut allocated: i64 = 0;
    for (index, (lot_id, lot_quantity)) in allocations.iter().enumerate() {
        if lot_quantity.trim().is_empty() {
            continue;
        }
        let lot_id = lot_id.trim();
        if allocations[..index]
            .iter()
            .any(|(seen, _)| seen.trim() == lot_id)
        {
            return Some("Allocate each lot once.");
        }
        let Some(lot) = view.lots.iter().find(|lot| {
            lot.lot_id == lot_id
                && lot.warehouse_id == choice.warehouse_id
                && lot.product_id == choice.product_id
        }) else {
            return Some("Choose lots from the selected warehouse and product.");
        };
        let Some(lot_amount) = quantity_milli_of(lot_quantity) else {
            return Some("Enter a lot quantity greater than zero, or leave it empty.");
        };
        if lot_amount > lot.quantity_milli {
            return Some("A lot quantity exceeds the available lot balance.");
        }
        allocated += lot_amount;
    }
    if choice.tracking_mode != "none" {
        if spare_lots_for(view, choice).is_empty() {
            return Some("No eligible lot or serial is available for the selected part.");
        }
        if allocated != amount {
            return Some("Allocate the full issued quantity to the selected lots or serials.");
        }
    }
    work_reason_error(reason)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkIntent {
    Change(&'static str, WorkChangeRequest),
    Schedule(ScheduleRequest),
    Complete(CompleteRequest),
    IssuePart(IssuePartRequest),
}

impl WorkIntent {
    pub fn action(&self) -> &'static str {
        match self {
            Self::Change(action, _) => action,
            Self::Schedule(_) => "schedule",
            Self::Complete(_) => "complete",
            Self::IssuePart(_) => "issue-part",
        }
    }

    pub fn expected_version(&self) -> i64 {
        match self {
            Self::Change(_, request) => request.expected_version,
            Self::Schedule(request) => request.expected_version,
            Self::Complete(request) => request.expected_version,
            Self::IssuePart(request) => request.expected_version,
        }
    }
}

pub fn same_work_intent(held: &WorkIntent, candidate: &WorkIntent) -> bool {
    match (held, candidate) {
        (WorkIntent::Change(a1, r1), WorkIntent::Change(a2, r2)) => {
            a1 == a2
                && r1.expected_version == r2.expected_version
                && r1.reason.trim() == r2.reason.trim()
        }
        (WorkIntent::Schedule(r1), WorkIntent::Schedule(r2)) => {
            r1.expected_version == r2.expected_version
                && r1.owner_id.trim() == r2.owner_id.trim()
                && r1.scheduled_at == r2.scheduled_at
                && r1.reason.trim() == r2.reason.trim()
        }
        (WorkIntent::Complete(r1), WorkIntent::Complete(r2)) => {
            r1.expected_version == r2.expected_version
                && r1.resulting_condition == r2.resulting_condition
                && r1.evidence.trim() == r2.evidence.trim()
                && r1.reason.trim() == r2.reason.trim()
        }
        (WorkIntent::IssuePart(r1), WorkIntent::IssuePart(r2)) => {
            r1.expected_version == r2.expected_version
                && r1.warehouse_id.trim() == r2.warehouse_id.trim()
                && r1.product_id.trim() == r2.product_id.trim()
                && r1.quantity_milli == r2.quantity_milli
                && r1.entry_date.trim() == r2.entry_date.trim()
                && r1.reason.trim() == r2.reason.trim()
                && r1.allocations.len() == r2.allocations.len()
                && r1
                    .allocations
                    .iter()
                    .zip(r2.allocations.iter())
                    .all(|(a, b)| {
                        a.lot_id.trim() == b.lot_id.trim()
                            && a.quantity_milli == b.quantity_milli
                            && a.balance_version == b.balance_version
                    })
        }
        _ => false,
    }
}

pub fn create_work_blocker(view: &WorkWorkspaceView) -> Option<String> {
    if !view.can_create {
        return Some("You don't have permission to open work in this workspace.".to_owned());
    }
    if view.assets.is_empty() {
        return Some("No available asset can take new work right now.".to_owned());
    }
    if view.people.is_empty() {
        return Some("No active people are available as work owner.".to_owned());
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub fn create_work_input_error(
    asset_id: &str,
    asset_version: i64,
    title: &str,
    priority: &str,
    owner_id: &str,
    scheduled_text: &str,
    reason: &str,
) -> Option<&'static str> {
    if asset_id.trim().is_empty() || asset_version < 1 {
        Some("Choose an asset.")
    } else if !(3..=160).contains(&title.trim().chars().count()) {
        Some("Enter a title between 3 and 160 characters.")
    } else if !matches!(priority, "normal" | "high" | "critical") {
        Some("Choose a priority.")
    } else if owner_id.trim().is_empty() {
        Some("Choose an owner.")
    } else if !scheduled_text.trim().is_empty() && work_datetime_ms(scheduled_text).is_none() {
        Some("Enter a valid scheduled time, or leave it empty.")
    } else {
        work_reason_error(reason)
    }
}

pub fn same_create_work(held: &CreateWorkRequest, candidate: &CreateWorkRequest) -> bool {
    held.asset_id.trim() == candidate.asset_id.trim()
        && held.asset_version == candidate.asset_version
        && held.title.trim() == candidate.title.trim()
        && held.priority == candidate.priority
        && held.owner_id.trim() == candidate.owner_id.trim()
        && held.scheduled_at == candidate.scheduled_at
        && held.reason.trim() == candidate.reason.trim()
}

pub fn work_asset_label(option: &WorkAssetOption) -> String {
    join_bits(&[&option.code, &option.name])
}

pub fn plan_row(plan: &Plan) -> Row {
    Row {
        id: plan.id.clone(),
        title: join_bits(&[&plan.asset_code, &plan.title]),
        sub: join_bits(&[
            "Preventive",
            &format!("every {} days", plan.interval_days),
            &plan.time_zone,
            &plan.priority,
            &plan.state,
        ]),
        amount: String::new(),
    }
}

pub fn plan_rows(page: &PlanPage) -> Vec<Row> {
    page.items.iter().map(plan_row).collect()
}

pub fn plan_is_owner(view: &PlanDetailView) -> bool {
    !view.actor_id.trim().is_empty() && view.plan.owner_id == view.actor_id
}

pub fn plan_allowed_actions(view: &PlanDetailView) -> Vec<&'static str> {
    if !view.can_write || view.plan.state == "cancelled" {
        return Vec::new();
    }
    let mut actions = Vec::new();
    let actor_known = !view.actor_id.trim().is_empty();
    if view.can_review
        && matches!(view.plan.state.as_str(), "draft" | "paused")
        && actor_known
        && view.plan.edited_by != view.actor_id
        && view.plan.owner_eligible
    {
        actions.push("activate");
    }
    if view.plan.state == "active" && (plan_is_owner(view) || view.can_review) {
        actions.push("generate");
    }
    if view.can_review && view.plan.state == "active" {
        actions.push("pause");
    }
    if view.can_review {
        actions.push("cancel");
    }
    actions
}

pub fn plan_after_status(action: &str) -> &'static str {
    match action {
        "activate" | "generate" => "active",
        "pause" => "paused",
        "cancel" => "cancelled",
        _ => "",
    }
}

pub fn plan_action_label(action: &str) -> &'static str {
    match action {
        "activate" => "Review and activate",
        "generate" => "Generate due work",
        "pause" => "Pause for revision",
        "cancel" => "Cancel future occurrences",
        _ => "Record action",
    }
}

pub fn plan_action_blocker(view: &PlanDetailView, action: &str) -> Option<String> {
    if !view.can_write {
        return Some(
            "You don't have permission to change preventive plans in this workspace.".to_owned(),
        );
    }
    if view.plan.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again.".to_owned(),
        );
    }
    if plan_allowed_actions(view).contains(&action) {
        return None;
    }
    Some(match action {
        "activate" => {
            "Only an eligible reviewer other than the editor can activate this plan, and the assigned owner must still be eligible."
                .to_owned()
        }
        "generate" => {
            "Only the assigned owner or an eligible reviewer can generate due work from an active plan."
                .to_owned()
        }
        "pause" => "Only an eligible reviewer can pause an active plan.".to_owned(),
        "cancel" => "Only an eligible reviewer can cancel this plan.".to_owned(),
        _ => format!(
            "Plan in state {} cannot be {}. Refresh to review the current plan.",
            view.plan.state, action
        ),
    })
}

pub fn plan_blocker(view: &PlanDetailView) -> Option<String> {
    if !view.can_write {
        return Some(
            "You don't have permission to change preventive plans in this workspace.".to_owned(),
        );
    }
    if view.plan.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again.".to_owned(),
        );
    }
    if view.plan.state == "cancelled" {
        return Some("This plan is cancelled and cannot change further.".to_owned());
    }
    if plan_allowed_actions(view).is_empty() {
        return Some(
            "No plan action is available for your role in the plan's current state.".to_owned(),
        );
    }
    None
}

pub fn revise_blocker(view: &PlanDetailView) -> Option<String> {
    if !view.can_write {
        return Some(
            "You don't have permission to revise preventive plans in this workspace.".to_owned(),
        );
    }
    if view.plan.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again.".to_owned(),
        );
    }
    if !matches!(view.plan.state.as_str(), "draft" | "paused") {
        return Some(
            "Only a draft or paused plan can be revised. Pause this plan before revising its definition."
                .to_owned(),
        );
    }
    let actor_known = !view.actor_id.trim().is_empty();
    if !((actor_known && view.plan.created_by == view.actor_id) || view.can_review) {
        return Some(
            "Only the plan requester or an eligible reviewer can revise this plan.".to_owned(),
        );
    }
    if !view.asset_version.is_some_and(|version| version >= 1) {
        return Some(
            "This plan has no current asset version to revise against. Refresh and try again."
                .to_owned(),
        );
    }
    None
}

pub fn create_plan_blocker(view: &WorkWorkspaceView) -> Option<String> {
    if !view.can_create {
        return Some(
            "You don't have permission to create preventive plans in this workspace.".to_owned(),
        );
    }
    if view.assets.is_empty() {
        return Some("No available asset can take a preventive plan right now.".to_owned());
    }
    if view.people.is_empty() {
        return Some("No active people are available as plan owner.".to_owned());
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub fn plan_save_input_error(
    asset_id: &str,
    asset_version: i64,
    title: &str,
    priority: &str,
    owner_id: &str,
    interval_text: &str,
    first_due_text: &str,
    time_zone: &str,
    lead_text: &str,
    reason: &str,
) -> Option<&'static str> {
    if asset_id.trim().is_empty() || asset_version < 1 {
        Some("Choose an asset.")
    } else if !(3..=160).contains(&title.trim().chars().count()) {
        Some("Enter a title between 3 and 160 characters.")
    } else if !matches!(priority, "normal" | "high" | "critical") {
        Some("Choose a priority.")
    } else if owner_id.trim().is_empty() {
        Some("Choose an owner.")
    } else if !matches!(interval_text.trim().parse::<i64>(), Ok(value) if (1..=3650).contains(&value))
    {
        Some("Enter a repeat interval between 1 and 3650 days.")
    } else if work_datetime_ms(first_due_text).is_none() {
        Some("Enter a valid first due time.")
    } else if !(1..=80).contains(&time_zone.trim().chars().count()) {
        Some("Enter a plan time zone.")
    } else if !matches!(lead_text.trim().parse::<i64>(), Ok(value) if (0..=60).contains(&value)) {
        Some("Enter a planning window between 0 and 60 days.")
    } else {
        work_reason_error(reason)
    }
}

pub fn plan_key(action: &str) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-plan-{action}-{nonce}"))
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanIntent {
    Change(&'static str, PlanChangeRequest),
}

impl PlanIntent {
    pub fn action(&self) -> &'static str {
        match self {
            Self::Change(action, _) => action,
        }
    }

    pub fn expected_version(&self) -> i64 {
        match self {
            Self::Change(_, request) => request.expected_version,
        }
    }
}

pub fn same_plan_intent(held: &PlanIntent, candidate: &PlanIntent) -> bool {
    match (held, candidate) {
        (PlanIntent::Change(a1, r1), PlanIntent::Change(a2, r2)) => {
            a1 == a2
                && r1.expected_version == r2.expected_version
                && r1.reason.trim() == r2.reason.trim()
        }
    }
}

pub fn same_create_plan(held: &CreatePlanRequest, candidate: &CreatePlanRequest) -> bool {
    held.asset_id.trim() == candidate.asset_id.trim()
        && held.asset_version == candidate.asset_version
        && held.title.trim() == candidate.title.trim()
        && held.priority == candidate.priority
        && held.owner_id.trim() == candidate.owner_id.trim()
        && held.interval_days == candidate.interval_days
        && held.first_due_at == candidate.first_due_at
        && held.time_zone.trim() == candidate.time_zone.trim()
        && held.lead_days == candidate.lead_days
        && held.reason.trim() == candidate.reason.trim()
}

pub fn same_revise_plan(held: &RevisePlanRequest, candidate: &RevisePlanRequest) -> bool {
    held.expected_version == candidate.expected_version
        && held.asset_id.trim() == candidate.asset_id.trim()
        && held.asset_version == candidate.asset_version
        && held.title.trim() == candidate.title.trim()
        && held.priority == candidate.priority
        && held.owner_id.trim() == candidate.owner_id.trim()
        && held.interval_days == candidate.interval_days
        && held.first_due_at == candidate.first_due_at
        && held.time_zone.trim() == candidate.time_zone.trim()
        && held.lead_days == candidate.lead_days
        && held.reason.trim() == candidate.reason.trim()
}

pub fn datetime_input_text(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}",
        tod / 3600,
        (tod % 3600) / 60
    )
}

pub fn custody_row(asset: &Asset) -> Row {
    let label = custody_label(asset);
    Row {
        id: asset.id.clone(),
        title: join_bits(&[&asset.code, &asset.name]),
        sub: join_bits(&[&label, &asset.placement, &asset.state]),
        amount: String::new(),
    }
}

pub fn asset_event_row(event: &AssetEvent) -> Row {
    let custodian = match event.custodian_id.as_deref().map(str::trim) {
        Some(id) if !id.is_empty() => format!("Custodian {id}"),
        _ => String::new(),
    };
    Row {
        id: event.id.clone(),
        title: format!("Version {} · {}", event.version, event.action),
        sub: join_bits(&[
            &event.reason,
            &event.condition,
            &event.lifecycle_status,
            event.placement.as_deref().unwrap_or(""),
            &custodian,
        ]),
        amount: String::new(),
    }
}

pub fn current_custody_event<'a>(view: &'a AssetDetailView) -> Option<&'a AssetEvent> {
    let custodian_id = view.custodian_id.trim();
    if custodian_id.is_empty() {
        return None;
    }
    view.history.iter().rev().find(|event| {
        event.action == "place"
            && event.custodian_id.as_deref().unwrap_or("").trim() == custodian_id
    })
}

pub fn custody_history_rows(view: &AssetDetailView) -> Vec<Row> {
    let current_version = current_custody_event(view).map(|event| event.version);
    view.history
        .iter()
        .filter(|event| event.action == "place")
        .map(|event| {
            let custodian_id = event.custodian_id.as_deref().unwrap_or("").trim();
            let who = if custodian_id.is_empty() {
                "No custodian named".to_owned()
            } else {
                view.people
                    .iter()
                    .find(|person| person.id == custodian_id)
                    .map(|person| person.name.trim())
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| custodian_id.to_owned())
            };
            let recorded_by = if event.actor_id.trim().is_empty() {
                String::new()
            } else {
                format!("Recorded by {}", event.actor_id.trim())
            };
            let at = if event.created_at > 0 {
                scheduled_text(Some(event.created_at))
            } else {
                String::new()
            };
            let amount = if Some(event.version) == current_version {
                join_bits(&["Current", &at])
            } else {
                at
            };
            Row {
                id: event.id.clone(),
                title: format!("Custodian · {who}"),
                sub: join_bits(&[
                    event.placement.as_deref().unwrap_or(""),
                    &recorded_by,
                    &event.reason,
                ]),
                amount,
            }
        })
        .collect()
}

pub fn maintenance_reference_row(reference: &MaintenanceReference) -> Row {
    Row {
        id: reference.id.clone(),
        title: reference.title.clone(),
        sub: join_bits(&[&reference.status, &reference.priority]),
        amount: scheduled_text(reference.scheduled_at),
    }
}

pub fn maintenance_work_id(reference: &MaintenanceReference) -> String {
    reference.id.trim().to_owned()
}

pub fn openable_maintenance<'a>(view: &'a AssetDetailView) -> Vec<&'a MaintenanceReference> {
    let mut seen: Vec<&str> = Vec::new();
    let mut out: Vec<&MaintenanceReference> = Vec::new();
    for reference in &view.maintenance {
        let work_id = reference.id.trim();
        if work_id.is_empty() || seen.contains(&work_id) {
            continue;
        }
        seen.push(work_id);
        out.push(reference);
    }
    out
}

pub fn work_linked(view: &WorkDetailView, asset_id: &str) -> bool {
    !asset_id.trim().is_empty() && view.work.asset_id.trim() == asset_id.trim()
}

pub fn picked_maintenance<'a>(
    view: &'a AssetDetailView,
    picked: &Option<String>,
) -> Option<&'a MaintenanceReference> {
    let want = picked.as_deref()?.trim();
    if want.is_empty() {
        return None;
    }
    openable_maintenance(view)
        .into_iter()
        .find(|reference| maintenance_work_id(reference) == want)
}

pub fn maintenance_detail_matches(reference: &MaintenanceReference, view: &WorkDetailView) -> bool {
    maintenance_work_id(reference) == view.work.id.trim()
        && reference.title == view.work.title
        && reference.status.trim() == view.work.state.trim()
        && reference.priority == view.work.priority
        && reference.owner_id == view.work.owner_id
        && reference.scheduled_at == view.work.scheduled_at
        && reference.version == view.work.version
}

pub fn selected_maintenance_detail<'a>(
    view: &'a AssetDetailView,
    picked: &Option<String>,
    detail: Option<&'a Result<Option<WorkDetailView>, AssetsError>>,
) -> Option<&'a WorkDetailView> {
    let reference = picked_maintenance(view, picked)?;
    let selected = selected_work_detail(picked, detail)?;
    (work_linked(selected, &view.asset.id) && maintenance_detail_matches(reference, selected))
        .then_some(selected)
}

pub fn maintenance_terminal_event(view: &WorkDetailView) -> Option<&WorkEvent> {
    let state = view.work.state.trim();
    let action = match state {
        "completed" => "complete",
        "cancelled" => "cancel",
        _ => return None,
    };
    if state == "completed"
        && (view.work.resulting_condition.trim().is_empty()
            || view.work.completion_evidence.trim().is_empty())
    {
        return None;
    }
    view.history.iter().rev().find(|event| {
        event.action == action && event.status == state && event.version == view.work.version
    })
}

pub fn maintenance_terminal_readback(
    reference: &MaintenanceReference,
    view: &WorkDetailView,
) -> bool {
    maintenance_work_id(reference) == view.work.id.trim()
        && reference.title == view.work.title
        && reference.priority == view.work.priority
        && reference.owner_id == view.work.owner_id
        && reference.scheduled_at == view.work.scheduled_at
        && reference.version < view.work.version
        && maintenance_terminal_event(view).is_some()
}

pub fn maintenance_blocked_event(view: &WorkDetailView) -> Option<&WorkEvent> {
    if view.work.state.trim() != "blocked" {
        return None;
    }
    view.history.iter().rev().find(|event| {
        event.action == "block"
            && event.status == "blocked"
            && event.version == view.work.version
            && !event.reason.trim().is_empty()
    })
}

pub fn maintenance_blocked_readback(
    reference: &MaintenanceReference,
    view: &WorkDetailView,
) -> bool {
    maintenance_work_id(reference) == view.work.id.trim()
        && reference.title == view.work.title
        && reference.priority == view.work.priority
        && reference.owner_id == view.work.owner_id
        && reference.scheduled_at == view.work.scheduled_at
        && reference.version < view.work.version
        && maintenance_blocked_event(view).is_some_and(|event| {
            blocked_reason_text(view).as_deref() == Some(event.reason.trim())
        })
}

pub fn maintenance_resumed_event(view: &WorkDetailView) -> Option<&WorkEvent> {
    if view.work.state.trim() != "in_progress" {
        return None;
    }
    view.history.iter().rev().find(|event| {
        event.action == "resume"
            && event.status == "in_progress"
            && event.version == view.work.version
            && !event.reason.trim().is_empty()
    })
}

pub fn maintenance_retained_block_event(view: &WorkDetailView) -> Option<&WorkEvent> {
    view.history.iter().rev().find(|event| {
        event.action == "block"
            && event.status == "blocked"
            && event.version < view.work.version
            && !event.reason.trim().is_empty()
    })
}

pub fn maintenance_resumed_readback(
    reference: &MaintenanceReference,
    view: &WorkDetailView,
) -> bool {
    maintenance_work_id(reference) == view.work.id.trim()
        && reference.title == view.work.title
        && reference.priority == view.work.priority
        && reference.owner_id == view.work.owner_id
        && reference.scheduled_at == view.work.scheduled_at
        && reference.version < view.work.version
        && view.work.blocked_reason.trim().is_empty()
        && blocked_reason_text(view).is_none()
        && maintenance_resumed_event(view).is_some()
        && maintenance_retained_block_event(view).is_some()
}

pub fn maintenance_started_event(view: &WorkDetailView) -> Option<&WorkEvent> {
    if view.work.state.trim() != "in_progress" {
        return None;
    }
    view.history.iter().rev().find(|event| {
        event.action == "start"
            && event.status == "in_progress"
            && event.version == view.work.version
            && !event.reason.trim().is_empty()
    })
}

pub fn maintenance_started_readback(
    reference: &MaintenanceReference,
    view: &WorkDetailView,
) -> bool {
    maintenance_work_id(reference) == view.work.id.trim()
        && reference.title == view.work.title
        && reference.priority == view.work.priority
        && reference.owner_id == view.work.owner_id
        && reference.scheduled_at == view.work.scheduled_at
        && reference.version < view.work.version
        && matches!(reference.status.trim(), "open" | "scheduled")
        && view.work.blocked_reason.trim().is_empty()
        && maintenance_started_event(view).is_some()
}

pub fn selected_maintenance_history<'a>(
    view: &'a AssetDetailView,
    picked: &Option<String>,
    detail: Option<&'a Result<Option<WorkDetailView>, AssetsError>>,
) -> Option<&'a WorkDetailView> {
    let reference = picked_maintenance(view, picked)?;
    let selected = selected_work_detail(picked, detail)?;
    (work_linked(selected, &view.asset.id)
        && (maintenance_detail_matches(reference, selected)
            || maintenance_terminal_readback(reference, selected)
            || maintenance_blocked_readback(reference, selected)
            || maintenance_resumed_readback(reference, selected)
            || maintenance_started_readback(reference, selected)))
        .then_some(selected)
}

pub fn finance_card_visible(view: &AssetDetailView) -> bool {
    view.linked_finance.is_some()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocFile {
    pub name: String,
    pub media: String,
    pub bytes: Arc<Vec<u8>>,
}

pub fn doc_hash(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

pub fn doc_current<'a>(sets: &'a [DocSet], version: i64) -> Option<&'a DocSet> {
    sets.iter()
        .find(|set| set.version == version && set.state == "draft")
        .or_else(|| sets.iter().find(|set| set.version == version))
}

pub fn doc_history<'a>(sets: &'a [DocSet], current: Option<&DocSet>) -> Vec<&'a DocSet> {
    let current_id = current.map(|set| set.id.as_str());
    sets.iter()
        .filter(|set| set.state == "bound" && Some(set.id.as_str()) != current_id)
        .collect()
}

pub fn doc_active(link: &DocLink) -> bool {
    !matches!(link.link_state.as_str(), "withdrawn" | "expired")
}

pub fn doc_ready(link: &DocLink) -> bool {
    doc_active(link) && link.source_state.as_deref() == Some("available")
}

pub fn doc_ready_count(set: &DocSet) -> usize {
    set.links.iter().filter(|link| doc_ready(link)).count()
}

pub fn doc_max_files(set: &DocSet) -> usize {
    (set.max_files.clamp(1, 100)) as usize
}

pub fn doc_bindable(set: &DocSet) -> bool {
    if set.state != "draft" {
        return false;
    }
    let ready = doc_ready_count(set);
    ready >= 1
        && ready as i64 >= set.required.max(0)
        && set.links.iter().filter(|link| doc_active(link)).all(doc_ready)
}

pub fn doc_link_state(link: &DocLink) -> String {
    match link.source_state.as_deref() {
        Some("available") => format!("Ready · {}", link.link_state),
        Some("scanning") | Some("quarantined") => "Scanning".to_owned(),
        Some("scan_error") => "Scan error".to_owned(),
        Some("malware_rejected") => "Rejected by scan".to_owned(),
        Some("destroyed") => "Destroyed".to_owned(),
        Some(other) => other.to_owned(),
        None => link.link_state.clone(),
    }
}

pub fn doc_link_row(link: &DocLink) -> Row {
    let size = link
        .bytes
        .map(|value| format!("{} B", value.max(0)))
        .unwrap_or_else(|| "size unknown".to_owned());
    Row {
        id: link.id.clone(),
        title: link.filename.clone(),
        sub: join_bits(&[&link.media, &size, &doc_link_state(link)]),
        amount: String::new(),
    }
}

pub fn doc_key(kind: &str) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-doc-{kind}-{nonce}"))
    } else {
        None
    }
}

pub fn doc_upload_blocker(
    editable: bool,
    version: i64,
    upload_ok: bool,
    set: Option<&DocSet>,
) -> Option<String> {
    if !editable {
        return Some(
            "Your role can review attached files in this workspace but cannot add new ones."
                .to_owned(),
        );
    }
    if version < 1 {
        return Some(
            "This record has no current version to attach files against. Refresh and try again."
                .to_owned(),
        );
    }
    if let Some(set) = set {
        if set.state == "bound" {
            return Some("These files are locked to the record. Refresh to review them.".to_owned());
        }
        let active_count = set.links.iter().filter(|link| doc_active(link)).count();
        if active_count >= doc_max_files(set) {
            return Some(format!(
                "This set already holds the maximum of {} files.",
                doc_max_files(set)
            ));
        }
    }
    if !upload_ok {
        return Some(
            "File uploads are not available in this workspace. You can still review attached files."
                .to_owned(),
        );
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocUp {
    pub purpose: String,
    pub set_id: Option<String>,
    pub name: String,
    pub media: String,
    pub size: i64,
    pub hash: String,
    pub caption: String,
    pub create_key: String,
    pub reserve_key: String,
}

pub fn same_doc_up(held: &DocUp, purpose: &str, file: &DocFile, caption: &str) -> bool {
    held.purpose == purpose
        && held.name == file.name
        && held.media == file.media
        && held.size == file.bytes.len() as i64
        && held.hash == doc_hash(&file.bytes)
        && held.caption == caption.trim()
}

pub fn doc_up_error(
    held: &DocUp,
    purpose: &str,
    file: &DocFile,
    caption: &str,
) -> Option<&'static str> {
    if same_doc_up(held, purpose, file, caption) {
        None
    } else {
        Some("Retry the submitted upload first, or refresh the record to start again.")
    }
}

pub fn doc_up_retry_error(
    held: &DocUp,
    purpose: &str,
    file: Option<&DocFile>,
    caption: &str,
) -> Option<&'static str> {
    match file {
        Some(file) => doc_up_error(held, purpose, file, caption),
        None => Some("Retry the submitted upload first, or refresh the record to start again."),
    }
}

pub fn same_doc_bind(held: &DocBind, set_id: &str, version: i64) -> bool {
    held.set_id == set_id && held.version == version
}

pub fn same_doc_withdraw(held: &DocWithdraw, link_id: &str, reason: &str) -> bool {
    held.link_id == link_id && held.reason == reason.trim()
}

pub fn home_work_retry_visible(got: &Option<Result<WorkPage, AssetsError>>) -> bool {
    matches!(view(got.as_ref()), View::Fail(error) if retryable(error))
}

pub fn home_entry_block(
    assets: Option<&Result<AssetPage, AssetsError>>,
    work: Option<&Result<WorkPage, AssetsError>>,
    workspace: Option<&Result<AssetWorkspaceView, AssetsError>>,
) -> Option<AssetsError> {
    fn denied<T>(value: Option<&Result<T, AssetsError>>) -> Option<AssetsError> {
        match value {
            Some(Err(error))
                if matches!(error, AssetsError::Unauthorized | AssetsError::Forbidden) =>
            {
                Some(error.clone())
            }
            _ => None,
        }
    }
    if let Some(error) = denied(workspace)
        .or_else(|| denied(assets))
        .or_else(|| denied(work))
    {
        return Some(error);
    }
    match workspace {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    }
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> (usize, bool)) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => {
            let (count, more) = of(page);
            let caption = if more {
                "First page · more available"
            } else {
                "First page"
            };
            (count.to_string(), caption.to_owned())
        }
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "ast-head",
            p { class: "ast-eyebrow", "Assets · {slug}" }
            h1 { class: "ast-title", "{title}" }
        }
    }
}

fn fail_block(error: &AssetsError, retry: Callback<()>) -> Element {
    fail_block_as(error, retry, SIGN_IN_TEXT)
}

fn financial_fail_block(error: &AssetsError, retry: Callback<()>) -> Element {
    fail_block_as(error, retry, FINANCIAL_SIGN_IN_TEXT)
}

fn fail_block_as(error: &AssetsError, retry: Callback<()>, sign_in_text: &str) -> Element {
    if *error == AssetsError::Forbidden {
        rsx! {
            div { class: "ast-signin", role: "alert",
                p { class: "ast-signin-title", "No permission" }
                p { class: "ast-muted", "{error_line(error)}" }
                button {
                    class: "ast-btn ast-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else if *error == AssetsError::Unauthorized {
        rsx! {
            div { class: "ast-signin", role: "alert",
                p { class: "ast-signin-title", "Sign-in required" }
                p { class: "ast-muted", "{sign_in_text}" }
                if let Some(href) = sign_in_href(error) {
                    a { class: "ast-btn", href: "{href}", "Sign in" }
                }
                button {
                    class: "ast-btn ast-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "ast-load-error",
                p { class: "ast-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "ast-btn ast-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn record_unavailable_block() -> Element {
    rsx! {
        div { class: "ast-empty", role: "alert",
            p { class: "ast-empty-title", "{RECORD_UNAVAILABLE_TEXT}" }
            p { class: "ast-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

fn custody_detail_view(view: &AssetDetailView) -> Element {
    let asset = &view.asset;
    let has = named_detail(view);
    let status = if has {
        "Custodian named"
    } else {
        "No custodian named"
    };
    let who = if !asset.custodian.trim().is_empty() {
        asset.custodian.trim()
    } else if has {
        "Custodian recorded — name unavailable"
    } else {
        "Not named on this record"
    };
    let finance = if view.finance_asset_id.trim().is_empty() {
        "Not linked"
    } else {
        view.finance_asset_id.trim()
    };
    let placed = if asset.placement.trim().is_empty() {
        "Not placed"
    } else {
        asset.placement.trim()
    };
    let assignment = current_custody_event(view);
    let assigned_by = assignment
        .map(|event| event.actor_id.trim())
        .filter(|actor| !actor.is_empty())
        .unwrap_or("Not recorded");
    let assigned_at = assignment
        .filter(|event| event.created_at > 0)
        .map(|event| scheduled_text(Some(event.created_at)))
        .unwrap_or_else(|| "Not recorded".to_owned());
    rsx! {
        div { class: "ast-custody", aria_label: "Custody and assignment",
            h3 { class: "ast-h3", "Custody and assignment" }
            span {
                class: if has { "ast-badge" } else { "ast-badge ast-badge-open" },
                "{status}"
            }
            dl { class: "ast-fields",
                div { class: "ast-field", dt { "Custodian" } dd { "{who}" } }
                div { class: "ast-field", dt { "Assigned by" } dd { "{assigned_by}" } }
                div { class: "ast-field", dt { "Assigned at" } dd { "{assigned_at}" } }
                div { class: "ast-field", dt { "Placement" } dd { "{placed}" } }
                div { class: "ast-field", dt { "State" } dd { "{asset.state}" } }
                div { class: "ast-field", dt { "Finance asset" } dd { "{finance}" } }
                div { class: "ast-field", dt { "Version" } dd { "{view.version}" } }
            }
        }
    }
}

fn asset_detail_view(view: &AssetDetailView, holding_slug: &str) -> Element {
    let asset = &view.asset;
    let finance_href = view
        .linked_finance
        .as_ref()
        .and_then(|finance| finance_asset_href(holding_slug, &finance.id));
    let maintenance_rows: Vec<Row> = view
        .maintenance
        .iter()
        .map(maintenance_reference_row)
        .collect();
    let history_rows: Vec<Row> = view.history.iter().map(asset_event_row).collect();
    let custody_rows: Vec<Row> = custody_history_rows(view);
    let retirement_rows: Vec<Row> = retirement_history_rows(view);
    let pending_request = pending_retirement_request(view);
    let pending_by = pending_request
        .map(|event| event.actor_id.trim())
        .filter(|actor| !actor.is_empty())
        .unwrap_or("Not recorded");
    let pending_at = pending_request
        .filter(|event| event.created_at > 0)
        .map(|event| scheduled_text(Some(event.created_at)))
        .unwrap_or_else(|| "Not recorded".to_owned());
    let pending_reason = pending_request
        .map(|event| event.reason.trim())
        .filter(|reason| !reason.is_empty())
        .unwrap_or("Not recorded");
    let request_count = view
        .history
        .iter()
        .filter(|event| event.action == "retire-request")
        .count();
    rsx! {
        div {
            dl { class: "ast-fields",
                div { class: "ast-field", dt { "Code" } dd { "{asset.code}" } }
                div { class: "ast-field", dt { "Name" } dd { "{asset.name}" } }
                div { class: "ast-field", dt { "Category" } dd { "{asset.category}" } }
                div { class: "ast-field", dt { "Condition" } dd { "{asset.condition}" } }
                div { class: "ast-field", dt { "Cost" } dd { "{money(asset.cost_minor, &asset.currency)}" } }
            }
            {custody_detail_view(view)}
            if let Some(finance) = &view.linked_finance {
                div { class: "ast-custody", aria_label: "Finance recognition",
                    h3 { class: "ast-h3", "Finance recognition" }
                    dl { class: "ast-fields",
                        div { class: "ast-field", dt { "Asset number" } dd {
                            if let Some(href) = &finance_href {
                                a { href: "{href}", "{finance.asset_number}" }
                            } else {
                                "{finance.asset_number}"
                            }
                        } }
                        div { class: "ast-field", dt { "Status" } dd { "{finance.status}" } }
                        div { class: "ast-field", dt { "Cost" } dd { "{money(finance.cost_minor, &finance.currency)}" } }
                        div { class: "ast-field", dt { "Accumulated depreciation" } dd { "{finance.accumulated_depreciation_minor.map(|value| money(value, &finance.currency)).unwrap_or_else(|| \"Not recorded\".to_owned())}" } }
                    }
                    p { class: "ast-muted", "Acquisition cost and depreciation are recorded in the linked Finance asset." }
                }
            }
            h3 { class: "ast-h3", "Custody history" }
            if custody_rows.is_empty() {
                p { class: "ast-muted", "No custody assignments yet." }
            }
            div { class: "ast-rows",
                for row in custody_rows {
                    div { key: "custody-event-{row.id}", class: "ast-row",
                        span {
                            span { class: "ast-row-title", "{row.title}" }
                            span { class: "ast-row-sub", "{row.sub}" }
                        }
                        span { class: "ast-row-amount", "{row.amount}" }
                    }
                }
            }
            h3 { class: "ast-h3", "Maintenance history" }
            if maintenance_rows.is_empty() {
                p { class: "ast-muted", "No maintenance work." }
            }
            div { class: "ast-rows",
                for row in maintenance_rows {
                    div { key: "maintenance-{row.id}", class: "ast-row",
                        span {
                            span { class: "ast-row-title", "{row.title}" }
                            span { class: "ast-row-sub", "{row.sub}" }
                        }
                        span { class: "ast-row-amount", "{row.amount}" }
                    }
                }
            }
            h3 { class: "ast-h3", "Immutable asset history" }
            if history_rows.is_empty() {
                p { class: "ast-muted", "No history yet." }
            }
            div { class: "ast-rows",
                for row in history_rows {
                    div { key: "asset-event-{row.id}", class: "ast-row",
                        span {
                            span { class: "ast-row-title", "{row.title}" }
                            span { class: "ast-row-sub", "{row.sub}" }
                        }
                        span { class: "ast-row-amount", "{row.amount}" }
                    }
                }
            }
            if !retirement_rows.is_empty() {
                h3 { class: "ast-h3", "Retirement review" }
                if pending_request.is_some() {
                    dl { class: "ast-fields",
                        div { class: "ast-field", dt { "Requested by" } dd { "{pending_by}" } }
                        div { class: "ast-field", dt { "Requested at" } dd { "{pending_at}" } }
                        div { class: "ast-field", dt { "Reason" } dd { "{pending_reason}" } }
                        div { class: "ast-field", dt { "Requests" } dd { "{request_count}" } }
                    }
                }
                div { class: "ast-rows",
                    for row in retirement_rows {
                        div { key: "retirement-event-{row.id}", class: "ast-row",
                            span {
                                span { class: "ast-row-title", "{row.title}" }
                                span { class: "ast-row-sub", "{row.sub}" }
                            }
                            span { class: "ast-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone)]
struct AssignPort(Arc<dyn AssetsPort>);

impl PartialEq for AssignPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn AssignCustodyPanel(
    port: AssignPort,
    view: AssetDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    AssignCustody(port.0, view, on_saved, on_dirty)
}

#[allow(non_snake_case)]
fn AssignCustody(
    port: Arc<dyn AssetsPort>,
    view: AssetDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let mut placement = use_signal(String::new);
    let mut custodian = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<PlaceRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_id = view.asset.id.clone();
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.place_asset(&submit_id, &request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let mut edit_reported = use_signal(|| None::<bool>);
    use_effect(move || {
        let dirty = assign_dirty(
            &placement.read().clone(),
            &custodian.read().clone(),
            &reason.read().clone(),
            intent.read().is_some(),
        );
        if *edit_reported.read() != Some(dirty) {
            edit_reported.set(Some(dirty));
            on_dirty.call(dirty);
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if done.id == view.asset.id
                && held.expected_version.checked_add(1) == Some(done.version)
                && done.status == "in_service" =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && matches!(*submit.state().read(), UseResourceState::Pending);
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let placement_now = placement.read().clone();
    let custodian_now = custodian.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let retry_error = submit_error.clone();
    let retry_same = Callback::new(move |_: ()| {
        if place_retry_blocked(submit.pending(), retry_error.as_ref()) {
            return;
        }
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        placement.set(String::new());
        custodian.set(String::new());
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let held_intent = intent.read().clone();
    let stale_blocker = if (*got_submit).is_some() {
        place_stale_blocker(
            &view,
            held_intent.as_ref(),
            receipt.as_ref().map(|done| done.version),
        )
    } else {
        None
    };
    if let Some(message) = &stale_blocker {
        let reload_receipt = receipt.is_some();
        return rsx! {
            div { class: "ast-assign", aria_label: "Assign custody",
                h3 { class: "ast-h3", "Assign custody" }
                p { class: "ast-muted", role: "status", "{message}" }
                if reload_receipt {
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                } else {
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Refresh record"
                    }
                }
            }
        };
    }
    if let Some(blocker) = place_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Assign custody",
                h3 { class: "ast-h3", "Assign custody" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    let bad_field = validation_now.as_deref().and_then(place_error_field);
    rsx! {
        div { class: "ast-assign", aria_label: "Assign custody",
            h3 { class: "ast-h3", "Assign custody" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Assignment recorded" }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}). Reload to review the updated custody detail." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Placing this asset records the custodian and placement. Your permission is checked again when it is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    disabled: submitting,
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh record"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-placement",
                    "Placement"
                    input {
                        id: "ast-placement",
                        class: "ast-input",
                        aria_invalid: if bad_field == Some("ast-placement") { "true" } else { "false" },
                        aria_describedby: if bad_field == Some("ast-placement") { "ast-place-error" } else { "" },
                        value: "{placement_now}",
                        oninput: move |event| placement.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "ast-custodian",
                    "Custodian"
                    select {
                        id: "ast-custodian",
                        class: "ast-input",
                        aria_invalid: if bad_field == Some("ast-custodian") { "true" } else { "false" },
                        aria_describedby: if bad_field == Some("ast-custodian") { "ast-place-error" } else { "" },
                        value: "{custodian_now}",
                        onchange: move |event| custodian.set(event.value()),
                        option { value: "", "Choose a custodian" }
                        for person in view.people.clone() {
                            option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-reason",
                    "Reason"
                    textarea {
                        id: "ast-reason",
                        class: "ast-input",
                        aria_invalid: if bad_field == Some("ast-reason") { "true" } else { "false" },
                        aria_describedby: if bad_field == Some("ast-reason") { "ast-place-error" } else { "" },
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { id: "ast-place-error", class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let placement_text = placement.read().clone();
                        let custodian_text = custodian.read().clone();
                        let reason_text = reason.read().clone();
                        match place_input_error(&placement_text, &custodian_text, &reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                if let Some(held) = intent.read().clone() {
                                    match place_intent_error(
                                        &held,
                                        &placement_text,
                                        &custodian_text,
                                        &reason_text,
                                        view_for_submit.version,
                                    ) {
                                        Some(message) => {
                                            validation.set(Some(message.to_owned()))
                                        }
                                        None => {
                                            validation.set(None);
                                            let mut s = submit;
                                            s.restart();
                                        }
                                    }
                                } else {
                                    match place_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            let request = PlaceRequest {
                                                expected_version: view_for_submit.version,
                                                placement: placement_text.trim().to_owned(),
                                                custodian_id: custodian_text.trim().to_owned(),
                                                reason: reason_text.trim().to_owned(),
                                                idempotency_key: key,
                                            };
                                            intent.set(Some(request));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh the record and try again."
                                                .to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Record assignment" }
                }
            }
        }
    }
}

#[component]
fn RetireCustodyPanel(
    port: AssignPort,
    view: AssetDetailView,
    approve: bool,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    RetireCustody(port.0, view, approve, on_saved, on_dirty)
}

#[allow(non_snake_case)]
fn RetireCustody(
    port: Arc<dyn AssetsPort>,
    view: AssetDetailView,
    approve: bool,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<RetireRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_id = view.asset.id.clone();
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(request) => retire_submit(&*p, &submit_id, &request, approve)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let mut edit_reported = use_signal(|| None::<bool>);
    use_effect(move || {
        let dirty = reason_dirty(&reason.read().clone(), intent.read().is_some());
        if *edit_reported.read() != Some(dirty) {
            edit_reported.set(Some(dirty));
            on_dirty.call(dirty);
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if done.id == view.asset.id
                && held.expected_version.checked_add(1) == Some(done.version)
                && done.status
                    == if approve {
                        "retired"
                    } else {
                        "retirement_pending"
                    } =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let pending = view.asset.state == "retirement_pending";
    let title = if approve {
        "Approve retirement"
    } else if pending {
        "Review updated retirement request"
    } else {
        "Request retirement"
    };
    let intro = if approve {
        "Approving retirement retires this asset and clears its placement and custodian. For assets with cost, Finance disposal must already be posted. Your permission is checked again when it is recorded."
    } else if pending {
        "Review the current asset before renewing. Enter the current reason and evidence. A different authorized reviewer must approve the renewed request."
    } else {
        "Requesting retirement starts review of this asset. The custodian stays named until a reviewer approves. Your permission is checked again when it is recorded."
    };
    let view_for_submit = view.clone();
    let reason_id = if approve {
        "ast-approve-reason"
    } else {
        "ast-retire-reason"
    };
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let blocker = if approve {
        approve_blocker(&view)
    } else {
        retire_blocker(&view)
    };
    let pending_line = pending_retirement_request(&view).map(|event| {
        let who = event.actor_id.trim();
        let who = if who.is_empty() { "Not recorded" } else { who };
        let at = if event.created_at > 0 {
            scheduled_text(Some(event.created_at))
        } else {
            "Not recorded".to_owned()
        };
        let reason = event.reason.trim();
        let reason = if reason.is_empty() { "Not recorded" } else { reason };
        format!("Requested by {who} · {at}. {reason}")
    });
    let held_intent = intent.read().clone();
    let stale_blocker = if (*got_submit).is_some() {
        retire_stale_blocker(
            &view,
            held_intent.as_ref(),
            receipt.as_ref().map(|done| done.version),
        )
    } else {
        None
    };
    if retire_submit_blocked(submit_error.as_ref()) {
        return rsx! {
            div { class: "ast-assign", aria_label: "{title}",
                h3 { class: "ast-h3", "{title}" }
                p { class: "ast-muted", role: "status", "{RETIRE_RELOAD_TEXT}" }
                button {
                    class: "ast-btn ast-btn-ghost",
                    type: "button",
                    onclick: move |_| reload_done.call(()),
                    "Reload record"
                }
            }
        };
    }
    if let Some(message) = &stale_blocker {
        let reload_receipt = receipt.is_some();
        return rsx! {
            div { class: "ast-assign", aria_label: "{title}",
                h3 { class: "ast-h3", "{title}" }
                p { class: "ast-muted", role: "status", "{message}" }
                if reload_receipt {
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                } else {
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Refresh record"
                    }
                }
            }
        };
    }
    if let Some(blocker) = &blocker {
        return rsx! {
            div { class: "ast-assign", aria_label: "{title}",
                h3 { class: "ast-h3", "{title}" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "{title}",
            h3 { class: "ast-h3", "{title}" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", if approve { "Retirement approved" } else { "Retirement requested" } }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}) after the record was read back. Reload to review the current detail." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "{intro}" }
                if let Some(text) = &pending_line {
                    p { class: "ast-muted", role: "status", "{text}" }
                }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh record"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{reason_id}",
                    "Reason and evidence"
                    textarea {
                        id: "{reason_id}",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let reason_text = reason.read().clone();
                        let trimmed = reason_text.trim().to_owned();
                        match retire_input_error(&reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                if let Some(held) = intent.read().clone() {
                                    if held.reason.trim() != trimmed
                                        || held.expected_version != view_for_submit.version
                                    {
                                        validation.set(Some(
                                            "Retry the submitted retirement change first, or refresh the record to start again.".to_owned(),
                                        ));
                                    } else {
                                        validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    }
                                } else {
                                    match retire_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            intent.set(Some(RetireRequest {
                                                expected_version: view_for_submit.version,
                                                reason: trimmed,
                                                idempotency_key: key,
                                            }));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh the record and try again.".to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting {
                        "Recording…"
                    } else if approve {
                        "Approve retirement"
                    } else if pending {
                        "Send updated request"
                    } else {
                        "Send retirement request"
                    }
                }
            }
        }
    }
}

#[component]
fn ConditionCustodyPanel(
    port: AssignPort,
    view: AssetDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    ConditionCustody(port.0, view, on_saved, on_dirty)
}

#[allow(non_snake_case)]
fn ConditionCustody(
    port: Arc<dyn AssetsPort>,
    view: AssetDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let initial = if matches!(
        view.asset.condition.as_str(),
        "good" | "degraded" | "unsafe"
    ) {
        view.asset.condition.clone()
    } else {
        "good".to_owned()
    };
    let initial_condition = initial.clone();
    let mut condition = use_signal(move || initial.clone());
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<ConditionRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_id = view.asset.id.clone();
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.record_condition(&submit_id, &request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let mut edit_reported = use_signal(|| None::<bool>);
    use_effect(move || {
        let dirty = condition_dirty(
            &condition.read().clone(),
            &initial_condition,
            &reason.read().clone(),
            intent.read().is_some(),
        );
        if *edit_reported.read() != Some(dirty) {
            edit_reported.set(Some(dirty));
            on_dirty.call(dirty);
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if done.id == view.asset.id
                && held.expected_version.checked_add(1) == Some(done.version)
                && done.status == view.asset.state =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let condition_now = condition.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = condition_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Record condition",
                h3 { class: "ast-h3", "Record condition" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Record condition",
            h3 { class: "ast-h3", "Record condition" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Condition recorded" }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}). Reload to review the updated record." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Recording condition updates this asset's condition without changing its custodian or placement. Marking an asset unsafe blocks custody assignment until its condition is resolved. Your permission is checked again when it is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh record"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-condition",
                    "Condition"
                    select {
                        id: "ast-condition",
                        class: "ast-input",
                        value: "{condition_now}",
                        onchange: move |event| condition.set(event.value()),
                        option { value: "good", "Good" }
                        option { value: "degraded", "Degraded" }
                        option { value: "unsafe", "Unsafe" }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-condition-reason",
                    "Reason and evidence"
                    textarea {
                        id: "ast-condition-reason",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let condition_text = condition.read().clone();
                        let reason_text = reason.read().clone();
                        let trimmed = reason_text.trim().to_owned();
                        match condition_input_error(&condition_text, &reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                if let Some(held) = intent.read().clone() {
                                    if held.condition != condition_text
                                        || held.reason.trim() != trimmed
                                        || held.expected_version != view_for_submit.version
                                    {
                                        validation.set(Some(
                                            "Retry the submitted condition change first, or refresh the record to start again.".to_owned(),
                                        ));
                                    } else {
                                        validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    }
                                } else {
                                    match condition_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            intent.set(Some(ConditionRequest {
                                                expected_version: view_for_submit.version,
                                                condition: condition_text,
                                                reason: trimmed,
                                                idempotency_key: key,
                                            }));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh the record and try again.".to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Record condition" }
                }
            }
        }
    }
}

#[component]
fn LinkCustodyPanel(
    port: AssignPort,
    view: AssetDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    LinkCustody(port.0, view, on_saved, on_dirty)
}

#[allow(non_snake_case)]
fn LinkCustody(
    port: Arc<dyn AssetsPort>,
    view: AssetDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let mut finance = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<LinkFinanceRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_id = view.asset.id.clone();
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.link_finance(&submit_id, &request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let mut edit_reported = use_signal(|| None::<bool>);
    use_effect(move || {
        let dirty = link_dirty(
            &finance.read().clone(),
            &reason.read().clone(),
            intent.read().is_some(),
        );
        if *edit_reported.read() != Some(dirty) {
            edit_reported.set(Some(dirty));
            on_dirty.call(dirty);
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if done.id == view.asset.id
                && held.expected_version.checked_add(1) == Some(done.version)
                && done.status == view.asset.state =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let finance_now = finance.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        finance.set(String::new());
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = link_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Link Finance asset",
                h3 { class: "ast-h3", "Link Finance asset" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    let candidates = link_candidates(&view);
    rsx! {
        div { class: "ast-assign", aria_label: "Link Finance asset",
            h3 { class: "ast-h3", "Link Finance asset" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Finance asset linked" }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}). Reload to review the updated record." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Linking records a recognized Finance asset against this physical asset. The recorded Finance asset cannot be replaced. Your permission is checked again when it is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh record"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-finance-asset",
                    "Finance asset"
                    select {
                        id: "ast-finance-asset",
                        class: "ast-input",
                        value: "{finance_now}",
                        onchange: move |event| finance.set(event.value()),
                        option { value: "", "Choose a Finance asset" }
                        for option in candidates.clone() {
                            option { key: "{option.id}", value: "{option.id}", "{finance_label(option)}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-link-reason",
                    "Reason and evidence"
                    textarea {
                        id: "ast-link-reason",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let finance_text = finance.read().clone();
                        let reason_text = reason.read().clone();
                        let trimmed = reason_text.trim().to_owned();
                        let candidate = finance_candidate(&view_for_submit, &finance_text);
                        let candidate_id = candidate
                            .map(|option| option.id.clone())
                            .unwrap_or_default();
                        let candidate_version =
                            candidate.map(|option| option.version).unwrap_or(0);
                        match link_input_error(&candidate_id, candidate_version, &reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                if let Some(held) = intent.read().clone() {
                                    if held.finance_asset_id != candidate_id
                                        || held.finance_asset_version != candidate_version
                                        || held.reason.trim() != trimmed
                                        || held.expected_version != view_for_submit.version
                                    {
                                        validation.set(Some(
                                            "Retry the submitted Finance link first, or refresh the record to start again.".to_owned(),
                                        ));
                                    } else {
                                        validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    }
                                } else {
                                    match link_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            intent.set(Some(LinkFinanceRequest {
                                                expected_version: view_for_submit.version,
                                                finance_asset_id: candidate_id,
                                                finance_asset_version: candidate_version,
                                                reason: trimmed,
                                                idempotency_key: key,
                                            }));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh the record and try again.".to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Link Finance asset" }
                }
            }
        }
    }
}

#[component]
fn RegisterCustodyPanel(
    port: AssignPort,
    view: AssetWorkspaceView,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    RegisterCustody(port.0, view, prefix, on_saved)
}

#[allow(non_snake_case)]
fn RegisterCustody(
    port: Arc<dyn AssetsPort>,
    view: AssetWorkspaceView,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let mut branch = use_signal(String::new);
    let mut department = use_signal(String::new);
    let mut code = use_signal(String::new);
    let mut name = use_signal(String::new);
    let mut category = use_signal(String::new);
    let mut currency = use_signal(|| "THB".to_owned());
    let mut cost = use_signal(|| "0.00".to_owned());
    let mut finance = use_signal(String::new);
    let mut acquired = use_signal(String::new);
    let mut warranty = use_signal(String::new);
    let mut intent = use_signal(|| None::<CreateRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.create_asset(&request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if done.id == format!("asset-{}", held.idempotency_key)
                && done.version == 1
                && done.status == "registered"
                && decimal_minor_exact(&held.cost)
                    .zip(decimal_minor_exact(&done.cost))
                    .is_some_and(|(want, got)| want == got)
                && done.currency.trim().eq_ignore_ascii_case(held.currency.trim())
                && !done.currency.trim().is_empty() =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let branches = create_branches(&view);
    let branch_now = branch.read().clone();
    let departments = create_departments(&view, &branch_now);
    let finance_options = create_finance_options(&view);
    let department_now = department.read().clone();
    let code_now = code.read().clone();
    let name_now = name.read().clone();
    let category_now = category.read().clone();
    let currency_now = currency.read().clone();
    let cost_now = cost.read().clone();
    let finance_now = finance.read().clone();
    let acquired_now = acquired.read().clone();
    let warranty_now = warranty.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let branch_id = format!("{prefix}-branch");
    let department_id = format!("{prefix}-department");
    let code_id = format!("{prefix}-code");
    let name_id = format!("{prefix}-name");
    let category_id = format!("{prefix}-category");
    let currency_id = format!("{prefix}-currency");
    let cost_id = format!("{prefix}-cost");
    let finance_id = format!("{prefix}-finance");
    let acquired_id = format!("{prefix}-acquired");
    let warranty_id = format!("{prefix}-warranty");
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        branch.set(String::new());
        department.set(String::new());
        code.set(String::new());
        name.set(String::new());
        category.set(String::new());
        currency.set("THB".to_owned());
        cost.set("0.00".to_owned());
        finance.set(String::new());
        acquired.set(String::new());
        warranty.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = create_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Register asset",
                h3 { class: "ast-h3", "Register asset" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Register asset",
            h3 { class: "ast-h3", "Register asset" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Asset registered" }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}). Reload to review the updated register." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Registering creates the asset in the selected branch. A chosen Finance asset must already be recognized and in service with the same cost and currency. Your permission is checked again when it is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh register"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{branch_id}",
                    "Branch"
                    select {
                        id: "{branch_id}",
                        class: "ast-input",
                        value: "{branch_now}",
                        onchange: move |event| {
                            branch.set(event.value());
                            department.set(String::new());
                        },
                        option { value: "", "Choose a branch" }
                        for node in branches.clone() {
                            option { key: "{node.id}", value: "{node.id}", "{node.display_name}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{department_id}",
                    "Department"
                    select {
                        id: "{department_id}",
                        class: "ast-input",
                        value: "{department_now}",
                        onchange: move |event| department.set(event.value()),
                        option { value: "", "No department" }
                        for node in departments.clone() {
                            option { key: "{node.id}", value: "{node.id}", "{node.display_name}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{code_id}",
                    "Asset code"
                    input {
                        id: "{code_id}",
                        class: "ast-input",
                        value: "{code_now}",
                        oninput: move |event| code.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{name_id}",
                    "Name"
                    input {
                        id: "{name_id}",
                        class: "ast-input",
                        value: "{name_now}",
                        oninput: move |event| name.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{category_id}",
                    "Category"
                    input {
                        id: "{category_id}",
                        class: "ast-input",
                        value: "{category_now}",
                        oninput: move |event| category.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{currency_id}",
                    "Currency"
                    input {
                        id: "{currency_id}",
                        class: "ast-input",
                        value: "{currency_now}",
                        oninput: move |event| currency.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{cost_id}",
                    "Acquisition cost"
                    input {
                        id: "{cost_id}",
                        class: "ast-input",
                        value: "{cost_now}",
                        oninput: move |event| cost.set(event.value()),
                    }
                }
                if view.can_link_finance {
                    label { class: "ast-form-label", r#for: "{finance_id}",
                        "Recognized Finance asset (optional)"
                        select {
                            id: "{finance_id}",
                            class: "ast-input",
                            value: "{finance_now}",
                            onchange: move |event| finance.set(event.value()),
                            option { value: "", "Link after registration" }
                            for option in finance_options.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{finance_label(option)}" }
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{acquired_id}",
                    "Acquired date"
                    input {
                        id: "{acquired_id}",
                        class: "ast-input",
                        type: "date",
                        value: "{acquired_now}",
                        oninput: move |event| acquired.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{warranty_id}",
                    "Warranty end (optional)"
                    input {
                        id: "{warranty_id}",
                        class: "ast-input",
                        type: "date",
                        value: "{warranty_now}",
                        oninput: move |event| warranty.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let branch_text = branch.read().clone();
                        let department_text = department.read().clone().trim().to_owned();
                        let code_text = code.read().clone();
                        let name_text = name.read().clone();
                        let category_text = category.read().clone();
                        let currency_text = currency.read().clone();
                        let cost_text = cost.read().clone();
                        let finance_text = finance.read().clone();
                        let acquired_text = acquired.read().clone();
                        let warranty_text = warranty.read().clone();
                        let candidate = view_for_submit
                            .finance_options
                            .iter()
                            .find(|option| option.id == finance_text.trim());
                        let candidate_id = candidate
                            .map(|option| option.id.clone())
                            .unwrap_or_default();
                        let candidate_version =
                            candidate.map(|option| option.version).unwrap_or(0);
                        match create_input_error(
                            &branch_text,
                            &code_text,
                            &name_text,
                            &category_text,
                            &currency_text,
                            &cost_text,
                            &acquired_text,
                            &warranty_text,
                            &candidate_id,
                            candidate_version,
                        ) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                let next = CreateRequest {
                                    branch_id: branch_text.trim().to_owned(),
                                    department_id: (!department_text.is_empty())
                                        .then_some(department_text.clone()),
                                    code: code_text.trim().to_owned(),
                                    name: name_text.trim().to_owned(),
                                    category: category_text.trim().to_owned(),
                                    currency: currency_text.trim().to_owned(),
                                    cost: cost_text.trim().to_owned(),
                                    acquired_date: acquired_text.trim().to_owned(),
                                    warranty_end: (!warranty_text.trim().is_empty())
                                        .then_some(warranty_text.trim().to_owned()),
                                    finance_asset_id: (!candidate_id.is_empty())
                                        .then_some(candidate_id.clone()),
                                    finance_asset_version: (candidate_version >= 1)
                                        .then_some(candidate_version),
                                    idempotency_key: String::new(),
                                };
                                if let Some(held) = intent.read().clone() {
                                    let same = held.branch_id == next.branch_id
                                        && held.department_id == next.department_id
                                        && held.code == next.code
                                        && held.name == next.name
                                        && held.category == next.category
                                        && held.currency == next.currency
                                        && held.cost == next.cost
                                        && held.acquired_date == next.acquired_date
                                        && held.warranty_end == next.warranty_end
                                        && held.finance_asset_id == next.finance_asset_id
                                        && held.finance_asset_version
                                            == next.finance_asset_version;
                                    if same {
                                        validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    } else {
                                        validation.set(Some(
                                            "Retry the submitted registration first, or refresh the register to start again.".to_owned(),
                                        ));
                                    }
                                } else {
                                    match create_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            intent.set(Some(CreateRequest {
                                                idempotency_key: key,
                                                ..next
                                            }));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh the register and try again.".to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Register asset" }
                }
            }
        }
    }
}

pub fn scheduled_text(scheduled_at: Option<i64>) -> String {
    let Some(ms) = scheduled_at else {
        return "Not scheduled".to_owned();
    };
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} UTC",
        tod / 3600,
        (tod % 3600) / 60
    )
}

pub fn scheduled_label(work: &Work) -> String {
    scheduled_text(work.scheduled_at)
}

fn work_detail_view(view: &WorkDetailView) -> Element {
    let work = &view.work;
    let asset_label = join_bits(&[&work.asset_code, &work.asset_name]);
    let owner_label = if work.owner.trim().is_empty() {
        work.owner_id.trim()
    } else {
        work.owner.trim()
    };
    let scheduled = scheduled_text(work.scheduled_at);
    let consumption_rows: Vec<Row> = view.consumptions.iter().map(consumption_row).collect();
    rsx! {
        div {
            dl { class: "ast-fields",
                div { class: "ast-field", dt { "Title" } dd { "{work.title}" } }
                div { class: "ast-field", dt { "Asset" } dd { "{asset_label}" } }
                div { class: "ast-field", dt { "Priority" } dd { "{work.priority}" } }
                div { class: "ast-field", dt { "State" } dd { "{work.state}" } }
                div { class: "ast-field", dt { "Owner" } dd { "{owner_label}" } }
                div { class: "ast-field", dt { "Scheduled" } dd { "{scheduled}" } }
                div { class: "ast-field", dt { "Version" } dd { "{work.version}" } }
            }
            if let Some(reason) = blocked_reason_text(view) {
                p { class: "ast-muted", "Blocked: {reason}" }
            }
            if let Some((condition, evidence)) = completion_outcome(view) {
                p { class: "ast-muted", "Resulting condition: {condition}" }
                if !evidence.is_empty() {
                    p { class: "ast-muted", "Completion evidence: {evidence}" }
                }
            }
            if let Some(window) = downtime_window(view) {
                p { class: "ast-muted", "Downtime: {window}" }
            }
            if let Some((condition, lifecycle)) = linked_asset_status(view) {
                if !condition.is_empty() {
                    p { class: "ast-muted", "Equipment condition: {condition}" }
                }
                if !lifecycle.is_empty() {
                    p { class: "ast-muted", "Equipment status: {lifecycle}" }
                }
            }
            h3 { class: "ast-h3", "History" }
            if view.history.is_empty() {
                p { class: "ast-muted", "No history yet." }
            }
            div { class: "ast-rows",
                for event in view.history.clone() {
                    div { key: "work-event-{event.version}", class: "ast-row",
                        span {
                            span { class: "ast-row-title", "{event.action} · {event.status}" }
                            span { class: "ast-row-sub", "{event.reason}" }
                        }
                        span { class: "ast-row-amount", "v{event.version}" }
                    }
                }
            }
            h3 { class: "ast-h3", "Spare parts issued" }
            if consumption_rows.is_empty() {
                p { class: "ast-muted", "No spare parts issued yet." }
            }
            div { class: "ast-rows",
                for row in consumption_rows.clone() {
                    div { key: "consumption-{row.id}", class: "ast-row",
                        span {
                            span { class: "ast-row-title", "{row.title}" }
                            span { class: "ast-row-sub", "{row.sub}" }
                        }
                        span { class: "ast-row-amount", "{row.amount}" }
                    }
                }
            }
        }
    }
}

fn spare_key(choice: &SpareStockOption) -> String {
    format!("{}\u{1f}{}", choice.warehouse_id, choice.product_id)
}

fn spare_ids(key: &str) -> (String, String) {
    match key.split_once('\u{1f}') {
        Some((warehouse_id, product_id)) => (warehouse_id.to_owned(), product_id.to_owned()),
        None => (String::new(), String::new()),
    }
}

#[component]
fn WorkActionPanel(
    port: AssignPort,
    view: WorkDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    WorkActions(port.0, view, on_saved, on_dirty)
}

#[component]
fn SpareJournalPanel(port: AssignPort, holding_slug: String, work_id: String) -> Element {
    SpareJournals(port.0, holding_slug, work_id)
}

#[allow(non_snake_case)]
fn SpareJournals(port: Arc<dyn AssetsPort>, holding_slug: String, work_id: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let want = work_id.clone();
    let journals = use_resource(move || {
        let p = live_port.peek().clone();
        let want = want.clone();
        async move { p.get_work_journals(&want).await }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut j = journals;
        j.restart();
    }
    let got = journals.read();
    let waiting = (*got).is_none();
    let (links, failure) = match view((*got).as_ref()) {
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Ready(journal_view) => (spare_journal_links(&holding_slug, journal_view), None),
        View::Wait => (Vec::new(), None),
    };
    let retry = Callback::new(move |_: ()| {
        let mut resource = journals;
        resource.restart();
    });
    rsx! {
        div {
            if let Some(error) = &failure {
                {fail_block(error, retry)}
            }
            if !waiting && failure.is_none() && !links.is_empty() {
                div { class: "ast-assign", aria_label: "Spare part accounting",
                    h3 { class: "ast-h3", "Spare part accounting" }
                    p { class: "ast-muted", "Journal entries for issued spare parts. Your Finance read permission is checked again when this evidence loads." }
                    div { class: "ast-rows",
                        for row in links.clone() {
                            div { key: "spare-journal-{row.id}", class: "ast-row",
                                span {
                                    span { class: "ast-row-title", "{row.title}" }
                                    span { class: "ast-row-sub", "{row.sub}" }
                                }
                                a { class: "ast-row-amount", href: "{row.amount}", "Open journal" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
fn WorkActions(
    port: Arc<dyn AssetsPort>,
    view: WorkDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let allowed = work_allowed_actions(&view.work.state);
    let first_action = allowed.first().copied().unwrap_or("").to_owned();
    let first_action_value = first_action.clone();
    let mut action = use_signal(|| first_action);
    let mut owner = use_signal(String::new);
    let mut when_text = use_signal(String::new);
    let mut condition = use_signal(|| "good".to_owned());
    let mut evidence = use_signal(String::new);
    let mut spare = use_signal(String::new);
    let mut quantity = use_signal(String::new);
    let mut entry_date = use_signal(String::new);
    let mut lot_quantity = use_signal(HashMap::<String, String>::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<WorkIntent>);
    let mut confirm = use_signal(|| None::<WorkOutcome>);
    let mut validation = use_signal(|| None::<String>);
    let submit_id = view.work.id.clone();
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(WorkIntent::Change("start", request)) => {
                    p.start_work(&submit_id, &request).await.map(Some)
                }
                Some(WorkIntent::Change("block", request)) => {
                    p.block_work(&submit_id, &request).await.map(Some)
                }
                Some(WorkIntent::Change("resume", request)) => {
                    p.resume_work(&submit_id, &request).await.map(Some)
                }
                Some(WorkIntent::Change("cancel", request)) => {
                    p.cancel_work(&submit_id, &request).await.map(Some)
                }
                Some(WorkIntent::Change(_, _)) => {
                    Err(AssetsError::Invalid("Choose an action.".to_owned()))
                }
                Some(WorkIntent::Schedule(request)) => {
                    p.schedule_work(&submit_id, &request).await.map(Some)
                }
                Some(WorkIntent::Complete(request)) => {
                    p.complete_work(&submit_id, &request).await.map(Some)
                }
                Some(WorkIntent::IssuePart(request)) => {
                    p.issue_part(&submit_id, &request).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let fresh_id = view.work.id.clone();
    let fresh_src = fresh_id.clone();
    let fresh = use_resource(move || {
        let p = live_port.peek().clone();
        let fresh_id = fresh_src.clone();
        async move {
            match confirm.read().clone() {
                Some(done) => p
                    .get_work_detail(&fresh_id)
                    .await
                    .map(|detail| detail.map(|view| (done, view))),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
        let mut f = fresh;
        f.restart();
    }
    let mut edit_reported = use_signal(|| None::<bool>);
    use_effect(move || {
        let dirty = work_dirty(
            &action.read().clone(),
            &first_action_value,
            &owner.read().clone(),
            &when_text.read().clone(),
            &condition.read().clone(),
            &evidence.read().clone(),
            &spare.read().clone(),
            &quantity.read().clone(),
            &entry_date.read().clone(),
            &lot_quantity.read().clone(),
            &reason.read().clone(),
            intent.read().is_some(),
        );
        if *edit_reported.read() != Some(dirty) {
            edit_reported.set(Some(dirty));
            on_dirty.call(dirty);
        }
    });
    let confirm_id = fresh_id.clone();
    use_effect(move || {
        let wanted = match ((*submit.read()).as_ref(), intent.read().clone()) {
            (Some(Ok(Some(done))), Some(held @ WorkIntent::Change("resume", _)))
                if work_done_matches(done, &held, &confirm_id) =>
            {
                Some(done.clone())
            }
            _ => None,
        };
        if *confirm.read() != wanted {
            confirm.set(wanted);
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held)) if work_done_matches(done, &held, &view.work.id) => {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "work command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let fresh_pair = match (&receipt, intent.read().clone()) {
        (Some(done), Some(held @ WorkIntent::Change("resume", _))) => Some((done.clone(), held)),
        _ => None,
    };
    let got_fresh = fresh.read();
    let mut fresh_ok: Option<WorkDetailView> = None;
    let mut fresh_error: Option<AssetsError> = None;
    if let Some((done, held)) = &fresh_pair {
        if view.work.version > done.version {
            fresh_error = Some(AssetsError::Unavailable(
                "work command receipt mismatch".into(),
            ));
        } else {
            match got_fresh.as_ref() {
                Some(Ok(Some((fresh_done, fresh_view)))) if fresh_done == done => {
                    let closed = match held {
                        WorkIntent::Change("resume", request) => {
                            resume_closed(fresh_view, request, done)
                        }
                        _ => false,
                    };
                    if closed {
                        fresh_ok = Some(fresh_view.clone());
                    } else {
                        fresh_error = Some(AssetsError::Unavailable(
                            "work command receipt mismatch".into(),
                        ));
                    }
                }
                Some(Ok(Some(_))) => {
                    fresh_error = Some(AssetsError::Unavailable(
                        "work command receipt mismatch".into(),
                    ));
                }
                Some(Ok(None)) => {
                    if confirm.read().as_ref() == Some(done) {
                        fresh_error = Some(AssetsError::Unavailable(
                            "work command receipt mismatch".into(),
                        ));
                    }
                }
                Some(Err(error)) => fresh_error = Some(error.clone()),
                None => {}
            }
        }
    }
    let fresh_line = match fresh_ok.as_ref() {
        Some(fresh_view) => retained_block_reason(fresh_view)
            .map(|reason| format!("Blocked reason retained in history: {reason}")),
        None => None,
    };
    let form_error = fresh_error.clone().or_else(|| submit_error.clone());
    let fresh_failed = fresh_error.is_some();
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = form_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let action_now = action.read().clone();
    let owner_now = owner.read().clone();
    let when_now = when_text.read().clone();
    let condition_now = condition.read().clone();
    let evidence_now = evidence.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let spare_now = spare.read().clone();
    let quantity_now = quantity.read().clone();
    let entry_date_now = entry_date.read().clone();
    let choices = spare_choices(&view);
    let chosen = choices
        .iter()
        .find(|choice| spare_key(choice) == spare_now)
        .or_else(|| choices.first())
        .map(|choice| (*choice).clone());
    let chosen_key = chosen.as_ref().map(spare_key).unwrap_or_default();
    let chosen_unit = chosen
        .as_ref()
        .map(|choice| choice.unit.clone())
        .unwrap_or_default();
    let chosen_lots: Vec<SpareLotOption> = chosen
        .as_ref()
        .map(|choice| {
            spare_lots_for(&view, choice)
                .iter()
                .map(|lot| (*lot).clone())
                .collect()
        })
        .unwrap_or_default();
    let lot_quantity_now = lot_quantity.read().clone();
    let view_for_submit = view.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let retry_confirm = Callback::new(move |_: ()| {
        let mut f = fresh;
        f.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        confirm.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        let mut f = fresh;
        f.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        confirm.set(None);
        validation.set(None);
        owner.set(String::new());
        when_text.set(String::new());
        condition.set("good".to_owned());
        evidence.set(String::new());
        spare.set(String::new());
        quantity.set(String::new());
        entry_date.set(String::new());
        lot_quantity.set(HashMap::new());
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        let mut f = fresh;
        f.restart();
        on_saved.call(());
    });
    if let Some(blocker) = work_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Work actions",
                h3 { class: "ast-h3", "Work actions" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Work actions",
            h3 { class: "ast-h3", "Work actions" }
            if let Some(fresh_view) = &fresh_ok {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Work updated" }
                    p { class: "ast-muted", "Work {fresh_view.work.id} is now version {fresh_view.work.version} ({fresh_view.work.state}). Reload to review the updated work order." }
                    if let Some(line) = &fresh_line {
                        p { class: "ast-muted", "{line}" }
                    }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else if let Some(done) = receipt.as_ref().filter(|_| fresh_pair.is_none()) {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Work updated" }
                    p { class: "ast-muted", "Work {done.id} is now version {done.version} ({done.status}). Reload to review the updated work order." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else if fresh_pair.is_some() && fresh_error.is_none() {
                div { class: "ast-done", role: "status",
                    p { class: "ast-muted", "Confirming resumed work…" }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| refresh.call(()),
                        "Refresh work order"
                    }
                }
            } else {
                p { class: "ast-muted", "Only the current owner or an eligible reviewer can record these actions. Your permission is checked again when the action is recorded." }
                if let Some(error) = &form_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| {
                                        if fresh_failed {
                                            retry_confirm.call(())
                                        } else {
                                            retry_same.call(())
                                        }
                                    },
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh work order"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-work-action",
                    "Action"
                    select {
                        id: "ast-work-action",
                        class: "ast-input",
                        value: "{action_now}",
                        onchange: move |event| action.set(event.value()),
                        for name in allowed.clone() {
                            option { key: "{name}", value: "{name}", "{work_action_label(name)}" }
                        }
                    }
                }
                if action_now == "schedule" {
                    label { class: "ast-form-label", r#for: "ast-work-owner",
                        "Owner"
                        select {
                            id: "ast-work-owner",
                            class: "ast-input",
                            value: "{owner_now}",
                            onchange: move |event| owner.set(event.value()),
                            option { value: "", "Choose an owner" }
                            for person in view.people.clone() {
                                option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-work-when",
                        "Scheduled time (UTC)"
                        input {
                            id: "ast-work-when",
                            class: "ast-input",
                            r#type: "datetime-local",
                            value: "{when_now}",
                            oninput: move |event| when_text.set(event.value()),
                        }
                    }
                }
                if action_now == "complete" {
                    label { class: "ast-form-label", r#for: "ast-work-condition",
                        "Resulting condition"
                        select {
                            id: "ast-work-condition",
                            class: "ast-input",
                            value: "{condition_now}",
                            onchange: move |event| condition.set(event.value()),
                            option { value: "good", "Good" }
                            option { value: "degraded", "Degraded" }
                            option { value: "unsafe", "Unsafe" }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-work-evidence",
                        "Completion evidence"
                        textarea {
                            id: "ast-work-evidence",
                            class: "ast-input",
                            rows: 3,
                            value: "{evidence_now}",
                            oninput: move |event| evidence.set(event.value()),
                        }
                    }
                }
                if action_now == "issue-part" {
                    if choices.is_empty() {
                        p { class: "ast-muted", "No available spare stock. Receive or reserve the required parts before issuing them." }
                    } else {
                        label { class: "ast-form-label", r#for: "ast-spare-choice",
                            "Spare and warehouse"
                            select {
                                id: "ast-spare-choice",
                                class: "ast-input",
                                value: "{chosen_key}",
                                onchange: move |event| spare.set(event.value()),
                                for choice in choices.clone() {
                                    option { key: "{spare_key(choice)}", value: "{spare_key(choice)}", "{spare_choice_label(choice)}" }
                                }
                            }
                        }
                        label { class: "ast-form-label", r#for: "ast-spare-quantity",
                            "Quantity"
                            input {
                                id: "ast-spare-quantity",
                                class: "ast-input",
                                value: "{quantity_now}",
                                oninput: move |event| quantity.set(event.value()),
                            }
                        }
                        label { class: "ast-form-label", r#for: "ast-spare-entry-date",
                            "Used on"
                            input {
                                id: "ast-spare-entry-date",
                                class: "ast-input",
                                r#type: "date",
                                value: "{entry_date_now}",
                                oninput: move |event| entry_date.set(event.value()),
                            }
                        }
                        if chosen.as_ref().is_some_and(|choice| choice.tracking_mode != "none") {
                            div {
                                if chosen_lots.is_empty() {
                                    p { class: "ast-muted", "No eligible lot or serial is available." }
                                }
                                for lot in chosen_lots.clone() {
                                    label { class: "ast-form-label", r#for: "ast-lot-{lot.lot_id}",
                                        "{lot_label(&lot, &chosen_unit)}"
                                        input {
                                            id: "ast-lot-{lot.lot_id}",
                                            class: "ast-input",
                                            value: "{lot_quantity_now.get(&lot.lot_id).cloned().unwrap_or_default()}",
                                            oninput: move |event| {
                                                let mut next = lot_quantity.read().clone();
                                                next.insert(lot.lot_id.clone(), event.value());
                                                lot_quantity.set(next);
                                            },
                                        }
                                    }
                                }
                            }
                        }
                        p { class: "ast-muted", "Finance reviews the spare cost before this work can close." }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-work-reason",
                    "Reason"
                    textarea {
                        id: "ast-work-reason",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let chosen = action.read().clone();
                        let reason_text = reason.read().clone();
                        let owner_text = owner.read().clone();
                        let at = work_datetime_ms(&when_text.read()).unwrap_or(0);
                        let condition_text = condition.read().clone();
                        let evidence_text = evidence.read().clone();
                        let version = view_for_submit.work.version;
                        let input_error = match chosen.as_str() {
                            "schedule" => schedule_input_error(&owner_text, at, &reason_text),
                            "complete" => {
                                complete_input_error(&condition_text, &evidence_text, &reason_text)
                            }
                            "issue-part" => {
                                let requested = spare_ids(&spare.read().clone());
                                let effective = view_for_submit
                                    .stock
                                    .iter()
                                    .find(|choice| {
                                        choice.warehouse_id == requested.0
                                            && choice.product_id == requested.1
                                    })
                                    .or_else(|| {
                                        spare_choices(&view_for_submit).first().copied()
                                    });
                                let (warehouse_id, product_id) = effective
                                    .map(|choice| {
                                        (
                                            choice.warehouse_id.clone(),
                                            choice.product_id.clone(),
                                        )
                                    })
                                    .unwrap_or(requested);
                                let lots_now = view_for_submit
                                    .stock
                                    .iter()
                                    .find(|choice| {
                                        choice.warehouse_id == warehouse_id
                                            && choice.product_id == product_id
                                    })
                                    .map(|choice| {
                                        spare_lots_for(&view_for_submit, choice)
                                            .iter()
                                            .map(|lot| (*lot).clone())
                                            .collect::<Vec<SpareLotOption>>()
                                    })
                                    .unwrap_or_default();
                                let raw_allocations: Vec<(String, String)> = lots_now
                                    .iter()
                                    .filter_map(|lot| {
                                        let text = lot_quantity
                                            .read()
                                            .get(&lot.lot_id)
                                            .cloned()
                                            .unwrap_or_default();
                                        (!text.trim().is_empty())
                                            .then(|| (lot.lot_id.clone(), text))
                                    })
                                    .collect();
                                issue_input_error(
                                    &view_for_submit,
                                    &warehouse_id,
                                    &product_id,
                                    &quantity.read().clone(),
                                    &entry_date.read().clone(),
                                    &raw_allocations,
                                    &reason_text,
                                )
                            }
                            _ => work_reason_error(&reason_text),
                        };
                        match input_error {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                let candidate = match chosen.as_str() {
                                    "schedule" => work_key("schedule").map(|key| {
                                        WorkIntent::Schedule(ScheduleRequest {
                                            expected_version: version,
                                            owner_id: owner_text.trim().to_owned(),
                                            scheduled_at: at,
                                            reason: reason_text.trim().to_owned(),
                                            idempotency_key: key,
                                        })
                                    }),
                                    "complete" => work_key("complete").map(|key| {
                                        WorkIntent::Complete(CompleteRequest {
                                            expected_version: version,
                                            resulting_condition: condition_text.clone(),
                                            evidence: evidence_text.trim().to_owned(),
                                            reason: reason_text.trim().to_owned(),
                                            idempotency_key: key,
                                        })
                                    }),
                                    "issue-part" => work_key("issue-part").map(|key| {
                                        let requested = spare_ids(&spare.read().clone());
                                        let effective = view_for_submit
                                            .stock
                                            .iter()
                                            .find(|choice| {
                                                choice.warehouse_id == requested.0
                                                    && choice.product_id == requested.1
                                            })
                                            .or_else(|| {
                                                spare_choices(&view_for_submit)
                                                    .first()
                                                    .copied()
                                            });
                                        let (warehouse_id, product_id) = effective
                                            .map(|choice| {
                                                (
                                                    choice.warehouse_id.clone(),
                                                    choice.product_id.clone(),
                                                )
                                            })
                                            .unwrap_or(requested);
                                        let lots_now = view_for_submit
                                            .stock
                                            .iter()
                                            .find(|choice| {
                                                choice.warehouse_id == warehouse_id
                                                    && choice.product_id == product_id
                                            })
                                            .map(|choice| {
                                                spare_lots_for(&view_for_submit, choice)
                                                    .iter()
                                                    .map(|lot| (*lot).clone())
                                                    .collect::<Vec<SpareLotOption>>()
                                            })
                                            .unwrap_or_default();
                                        let allocations = lots_now
                                            .iter()
                                            .filter_map(|lot| {
                                                let text = lot_quantity
                                                    .read()
                                                    .get(&lot.lot_id)
                                                    .cloned()
                                                    .unwrap_or_default();
                                                if text.trim().is_empty() {
                                                    None
                                                } else {
                                                    Some(LotAllocation {
                                                        lot_id: lot.lot_id.clone(),
                                                        quantity_milli: quantity_milli_of(&text)
                                                            .unwrap_or(0),
                                                        balance_version: lot.version,
                                                    })
                                                }
                                            })
                                            .collect();
                                        WorkIntent::IssuePart(IssuePartRequest {
                                            expected_version: version,
                                            warehouse_id: warehouse_id.trim().to_owned(),
                                            product_id: product_id.trim().to_owned(),
                                            quantity_milli: quantity_milli_of(
                                                &quantity.read().clone(),
                                            )
                                            .unwrap_or(0),
                                            entry_date: entry_date.read().trim().to_owned(),
                                            allocations,
                                            reason: reason_text.trim().to_owned(),
                                            idempotency_key: key,
                                        })
                                    }),
                                    "start" => work_key("start").map(|key| {
                                        WorkIntent::Change(
                                            "start",
                                            WorkChangeRequest {
                                                expected_version: version,
                                                reason: reason_text.trim().to_owned(),
                                                idempotency_key: key,
                                            },
                                        )
                                    }),
                                    "block" => work_key("block").map(|key| {
                                        WorkIntent::Change(
                                            "block",
                                            WorkChangeRequest {
                                                expected_version: version,
                                                reason: reason_text.trim().to_owned(),
                                                idempotency_key: key,
                                            },
                                        )
                                    }),
                                    "resume" => work_key("resume").map(|key| {
                                        WorkIntent::Change(
                                            "resume",
                                            WorkChangeRequest {
                                                expected_version: version,
                                                reason: reason_text.trim().to_owned(),
                                                idempotency_key: key,
                                            },
                                        )
                                    }),
                                    "cancel" => work_key("cancel").map(|key| {
                                        WorkIntent::Change(
                                            "cancel",
                                            WorkChangeRequest {
                                                expected_version: version,
                                                reason: reason_text.trim().to_owned(),
                                                idempotency_key: key,
                                            },
                                        )
                                    }),
                                    _ => None,
                                };
                                match candidate {
                                    Some(candidate) => {
                                        if let Some(held) = intent.read().clone() {
                                            if same_work_intent(&held, &candidate) {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else {
                                                validation.set(Some(
                                                    "Retry the submitted work action first, or refresh the record to start again.".to_owned(),
                                                ));
                                            }
                                        } else {
                                            validation.set(None);
                                            intent.set(Some(candidate));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                    }
                                    None => validation.set(Some(
                                        "Use a valid command key for this action.".to_owned(),
                                    )),
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "{work_action_label(&action_now)}" }
                }
            }
        }
    }
}

#[component]
fn OpenWorkPanel(
    port: AssignPort,
    view: WorkWorkspaceView,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    OpenWork(port.0, view, prefix, on_saved)
}

#[allow(non_snake_case)]
fn OpenWork(
    port: Arc<dyn AssetsPort>,
    view: WorkWorkspaceView,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let mut asset = use_signal(String::new);
    let mut title = use_signal(String::new);
    let mut priority = use_signal(|| "normal".to_owned());
    let mut owner = use_signal(String::new);
    let mut when_text = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<CreateWorkRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.create_work(&request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if done.id == format!("maintenance-{}", held.idempotency_key)
                && done.version == 1
                && done.status
                    == if held.scheduled_at.is_some() {
                        "scheduled"
                    } else {
                        "open"
                    } =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "work command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let asset_now = asset.read().clone();
    let title_now = title.read().clone();
    let priority_now = priority.read().clone();
    let owner_now = owner.read().clone();
    let when_now = when_text.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let asset_field = format!("{prefix}-work-asset");
    let title_field = format!("{prefix}-work-title");
    let priority_field = format!("{prefix}-work-priority");
    let owner_field = format!("{prefix}-work-owner");
    let when_field = format!("{prefix}-work-when");
    let reason_field = format!("{prefix}-work-reason");
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        asset.set(String::new());
        title.set(String::new());
        priority.set("normal".to_owned());
        owner.set(String::new());
        when_text.set(String::new());
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = create_work_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Open work order",
                h3 { class: "ast-h3", "Open work order" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Open work order",
            h3 { class: "ast-h3", "Open work order" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Work opened" }
                    p { class: "ast-muted", "Work {done.id} is now version {done.version} ({done.status}). Reload to review the updated work list." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Opening work assigns an owner and optionally schedules the first visit. The asset must have no active work. Your permission is checked again when the work is opened." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh work list"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{asset_field}",
                    "Asset"
                    select {
                        id: "{asset_field}",
                        class: "ast-input",
                        value: "{asset_now}",
                        onchange: move |event| asset.set(event.value()),
                        option { value: "", "Choose an asset" }
                        for option in view.assets.clone() {
                            option { key: "{option.id}", value: "{option.id}", "{work_asset_label(&option)}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{title_field}",
                    "Title"
                    input {
                        id: "{title_field}",
                        class: "ast-input",
                        value: "{title_now}",
                        oninput: move |event| title.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{priority_field}",
                    "Priority"
                    select {
                        id: "{priority_field}",
                        class: "ast-input",
                        value: "{priority_now}",
                        onchange: move |event| priority.set(event.value()),
                        option { value: "normal", "Normal" }
                        option { value: "high", "High" }
                        option { value: "critical", "Critical" }
                    }
                }
                label { class: "ast-form-label", r#for: "{owner_field}",
                    "Owner"
                    select {
                        id: "{owner_field}",
                        class: "ast-input",
                        value: "{owner_now}",
                        onchange: move |event| owner.set(event.value()),
                        option { value: "", "Choose an owner" }
                        for person in view.people.clone() {
                            option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{when_field}",
                    "Scheduled time (UTC, optional)"
                    input {
                        id: "{when_field}",
                        class: "ast-input",
                        r#type: "datetime-local",
                        value: "{when_now}",
                        oninput: move |event| when_text.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{reason_field}",
                    "Reason"
                    textarea {
                        id: "{reason_field}",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let asset_text = asset.read().clone();
                        let asset_version = view_for_submit
                            .assets
                            .iter()
                            .find(|option| option.id == asset_text.trim())
                            .map(|option| option.version)
                            .unwrap_or(0);
                        let title_text = title.read().clone();
                        let priority_text = priority.read().clone();
                        let owner_text = owner.read().clone();
                        let when_raw = when_text.read().clone();
                        let reason_text = reason.read().clone();
                        match create_work_input_error(
                            &asset_text,
                            asset_version,
                            &title_text,
                            &priority_text,
                            &owner_text,
                            &when_raw,
                            &reason_text,
                        ) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                let candidate = work_key("create").map(|key| CreateWorkRequest {
                                    asset_id: asset_text.trim().to_owned(),
                                    asset_version,
                                    title: title_text.trim().to_owned(),
                                    priority: priority_text.clone(),
                                    owner_id: owner_text.trim().to_owned(),
                                    scheduled_at: if when_raw.trim().is_empty() {
                                        None
                                    } else {
                                        work_datetime_ms(&when_raw)
                                    },
                                    reason: reason_text.trim().to_owned(),
                                    idempotency_key: key,
                                });
                                match candidate {
                                    Some(candidate) => {
                                        if let Some(held) = intent.read().clone() {
                                            if same_create_work(&held, &candidate) {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else {
                                                validation.set(Some(
                                                    "Retry the submitted work order first, or refresh the record to start again.".to_owned(),
                                                ));
                                            }
                                        } else {
                                            validation.set(None);
                                            intent.set(Some(candidate));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                    }
                                    None => validation.set(Some(
                                        "Use a valid command key for this action.".to_owned(),
                                    )),
                                }
                            }
                        }
                    },
                    if submitting { "Opening…" } else { "Open work order" }
                }
            }
        }
    }
}

fn plan_detail_view(view: &PlanDetailView) -> Element {
    let plan = &view.plan;
    let asset_label = join_bits(&[&plan.asset_code, &plan.asset_name]);
    let owner_label = if plan.owner.trim().is_empty() {
        plan.owner_id.trim()
    } else {
        plan.owner.trim()
    };
    let next_due = scheduled_text(Some(plan.next_due_at));
    rsx! {
        div {
            dl { class: "ast-fields",
                div { class: "ast-field", dt { "Title" } dd { "{plan.title}" } }
                div { class: "ast-field", dt { "Asset" } dd { "{asset_label}" } }
                div { class: "ast-field", dt { "Priority" } dd { "{plan.priority}" } }
                div { class: "ast-field", dt { "State" } dd { "{plan.state}" } }
                div { class: "ast-field", dt { "Owner" } dd { "{owner_label}" } }
                div { class: "ast-field", dt { "Repeat" } dd { "Every {plan.interval_days} days" } }
                div { class: "ast-field", dt { "Time zone" } dd { "{plan.time_zone}" } }
                div { class: "ast-field", dt { "Next due" } dd { "{plan.next_due_local} · {next_due}" } }
                div { class: "ast-field", dt { "Planning window" } dd { "{plan.lead_days} days" } }
                div { class: "ast-field", dt { "Version" } dd { "{plan.version}" } }
            }
            h3 { class: "ast-h3", "History" }
            if view.history.is_empty() {
                p { class: "ast-muted", "No history yet." }
            }
            div { class: "ast-rows",
                for event in view.history.clone() {
                    div { key: "plan-event-{event.version}", class: "ast-row",
                        span {
                            span { class: "ast-row-title", "{event.action}" }
                            span { class: "ast-row-sub", "{event.reason}" }
                        }
                        span { class: "ast-row-amount", "v{event.version}" }
                    }
                }
            }
            h3 { class: "ast-h3", "Generated work" }
            if view.occurrences.is_empty() {
                p { class: "ast-muted", "No work generated yet." }
            }
            div { class: "ast-rows",
                for occurrence in view.occurrences.clone() {
                    div { key: "plan-occurrence-{occurrence.id}", class: "ast-row",
                        span {
                            span { class: "ast-row-title", "{occurrence.due_local} · {occurrence.status}" }
                            span { class: "ast-row-sub", "{scheduled_text(Some(occurrence.due_at))}" }
                        }
                        span { class: "ast-row-amount", "{occurrence.work_order_id}" }
                    }
                }
            }
        }
    }
}

#[component]
fn CreatePlanPanel(
    port: AssignPort,
    view: WorkWorkspaceView,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    CreatePlan(port.0, view, prefix, on_saved)
}

#[allow(non_snake_case)]
fn CreatePlan(
    port: Arc<dyn AssetsPort>,
    view: WorkWorkspaceView,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let mut asset = use_signal(String::new);
    let mut title = use_signal(String::new);
    let mut priority = use_signal(|| "normal".to_owned());
    let mut owner = use_signal(String::new);
    let mut interval = use_signal(|| "30".to_owned());
    let mut due = use_signal(String::new);
    let mut zone = use_signal(|| "Asia/Bangkok".to_owned());
    let mut lead = use_signal(|| "7".to_owned());
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<CreatePlanRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.create_plan(&request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if done.id == format!("maintenance-plan-{}", held.idempotency_key)
                && done.version == 1
                && done.status == "draft" =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "plan command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let asset_now = asset.read().clone();
    let title_now = title.read().clone();
    let priority_now = priority.read().clone();
    let owner_now = owner.read().clone();
    let interval_now = interval.read().clone();
    let due_now = due.read().clone();
    let zone_now = zone.read().clone();
    let lead_now = lead.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let asset_field = format!("{prefix}-plan-asset");
    let title_field = format!("{prefix}-plan-title");
    let priority_field = format!("{prefix}-plan-priority");
    let owner_field = format!("{prefix}-plan-owner");
    let interval_field = format!("{prefix}-plan-interval");
    let due_field = format!("{prefix}-plan-due");
    let zone_field = format!("{prefix}-plan-zone");
    let lead_field = format!("{prefix}-plan-lead");
    let reason_field = format!("{prefix}-plan-reason");
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        asset.set(String::new());
        title.set(String::new());
        priority.set("normal".to_owned());
        owner.set(String::new());
        interval.set("30".to_owned());
        due.set(String::new());
        zone.set("Asia/Bangkok".to_owned());
        lead.set("7".to_owned());
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = create_plan_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Create preventive plan",
                h3 { class: "ast-h3", "Create preventive plan" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Create preventive plan",
            h3 { class: "ast-h3", "Create preventive plan" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Preventive plan created" }
                    p { class: "ast-muted", "Plan {done.id} is now version {done.version} ({done.status}). Reload to review the updated plans." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload plans"
                    }
                }
            } else {
                p { class: "ast-muted", "The schedule keeps its local time in the plan time zone. A new plan starts as a draft; a different reviewer must activate it before work can be generated. Your permission is checked again when the plan is created." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh plans"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{asset_field}",
                    "Asset"
                    select {
                        id: "{asset_field}",
                        class: "ast-input",
                        value: "{asset_now}",
                        onchange: move |event| asset.set(event.value()),
                        option { value: "", "Choose an asset" }
                        for option in view.assets.clone() {
                            option { key: "{option.id}", value: "{option.id}", "{work_asset_label(&option)}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{title_field}",
                    "Inspection or service"
                    input {
                        id: "{title_field}",
                        class: "ast-input",
                        value: "{title_now}",
                        oninput: move |event| title.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{priority_field}",
                    "Priority"
                    select {
                        id: "{priority_field}",
                        class: "ast-input",
                        value: "{priority_now}",
                        onchange: move |event| priority.set(event.value()),
                        option { value: "normal", "Normal" }
                        option { value: "high", "High" }
                        option { value: "critical", "Critical" }
                    }
                }
                label { class: "ast-form-label", r#for: "{owner_field}",
                    "Assigned owner"
                    select {
                        id: "{owner_field}",
                        class: "ast-input",
                        value: "{owner_now}",
                        onchange: move |event| owner.set(event.value()),
                        option { value: "", "Choose an owner" }
                        for person in view.people.clone() {
                            option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{interval_field}",
                    "Repeat every days"
                    input {
                        id: "{interval_field}",
                        class: "ast-input",
                        r#type: "number",
                        value: "{interval_now}",
                        oninput: move |event| interval.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{due_field}",
                    "First due time"
                    input {
                        id: "{due_field}",
                        class: "ast-input",
                        r#type: "datetime-local",
                        value: "{due_now}",
                        oninput: move |event| due.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{zone_field}",
                    "Plan time zone"
                    input {
                        id: "{zone_field}",
                        class: "ast-input",
                        value: "{zone_now}",
                        oninput: move |event| zone.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{lead_field}",
                    "Planning window in days"
                    input {
                        id: "{lead_field}",
                        class: "ast-input",
                        r#type: "number",
                        value: "{lead_now}",
                        oninput: move |event| lead.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{reason_field}",
                    "Reason"
                    textarea {
                        id: "{reason_field}",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let asset_text = asset.read().clone();
                        let asset_version = view_for_submit
                            .assets
                            .iter()
                            .find(|option| option.id == asset_text.trim())
                            .map(|option| option.version)
                            .unwrap_or(0);
                        let title_text = title.read().clone();
                        let priority_text = priority.read().clone();
                        let owner_text = owner.read().clone();
                        let interval_text = interval.read().clone();
                        let due_text = due.read().clone();
                        let zone_text = zone.read().clone();
                        let lead_text = lead.read().clone();
                        let reason_text = reason.read().clone();
                        match plan_save_input_error(
                            &asset_text,
                            asset_version,
                            &title_text,
                            &priority_text,
                            &owner_text,
                            &interval_text,
                            &due_text,
                            &zone_text,
                            &lead_text,
                            &reason_text,
                        ) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                let candidate = plan_key("create").map(|key| CreatePlanRequest {
                                    asset_id: asset_text.trim().to_owned(),
                                    asset_version,
                                    title: title_text.trim().to_owned(),
                                    priority: priority_text.clone(),
                                    owner_id: owner_text.trim().to_owned(),
                                    interval_days: interval_text.trim().parse().unwrap_or(0),
                                    first_due_at: work_datetime_ms(&due_text).unwrap_or(0),
                                    time_zone: zone_text.trim().to_owned(),
                                    lead_days: lead_text.trim().parse().unwrap_or(0),
                                    reason: reason_text.trim().to_owned(),
                                    idempotency_key: key,
                                });
                                match candidate {
                                    Some(candidate) => {
                                        if let Some(held) = intent.read().clone() {
                                            if same_create_plan(&held, &candidate) {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else {
                                                validation.set(Some(
                                                    "Retry the submitted preventive plan first, or refresh the plans to start again.".to_owned(),
                                                ));
                                            }
                                        } else {
                                            validation.set(None);
                                            intent.set(Some(candidate));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                    }
                                    None => validation.set(Some(
                                        "Use a valid command key for this action.".to_owned(),
                                    )),
                                }
                            }
                        }
                    },
                    if submitting { "Creating…" } else { "Create plan" }
                }
            }
        }
    }
}

#[component]
fn RevisePlanPanel(
    port: AssignPort,
    view: PlanDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    RevisePlan(port.0, view, on_saved, on_dirty)
}

#[allow(non_snake_case)]
fn RevisePlan(
    port: Arc<dyn AssetsPort>,
    view: PlanDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let initial_title = view.plan.title.clone();
    let initial_priority = view.plan.priority.clone();
    let initial_owner = view.plan.owner_id.clone();
    let initial_interval = view.plan.interval_days.to_string();
    let initial_due = datetime_input_text(view.plan.next_due_at);
    let initial_zone = view.plan.time_zone.clone();
    let initial_lead = view.plan.lead_days.to_string();
    let first_title = initial_title.clone();
    let first_priority = initial_priority.clone();
    let first_owner = initial_owner.clone();
    let first_interval = initial_interval.clone();
    let first_due = initial_due.clone();
    let first_zone = initial_zone.clone();
    let first_lead = initial_lead.clone();
    let mut title = use_signal(move || first_title);
    let mut priority = use_signal(move || first_priority);
    let mut owner = use_signal(move || first_owner);
    let mut interval = use_signal(move || first_interval);
    let mut due = use_signal(move || first_due);
    let mut zone = use_signal(move || first_zone);
    let mut lead = use_signal(move || first_lead);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<RevisePlanRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_id = view.plan.id.clone();
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.revise_plan(&submit_id, &request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let mut edit_reported = use_signal(|| None::<bool>);
    use_effect(move || {
        let dirty = revise_dirty(
            &title.read().clone(),
            &initial_title,
            &priority.read().clone(),
            &initial_priority,
            &owner.read().clone(),
            &initial_owner,
            &interval.read().clone(),
            &initial_interval,
            &due.read().clone(),
            &initial_due,
            &zone.read().clone(),
            &initial_zone,
            &lead.read().clone(),
            &initial_lead,
            &reason.read().clone(),
            intent.read().is_some(),
        );
        if *edit_reported.read() != Some(dirty) {
            edit_reported.set(Some(dirty));
            on_dirty.call(dirty);
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if done.id == view.plan.id
                && held.expected_version.checked_add(1) == Some(done.version)
                && done.status == view.plan.state =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "plan command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let title_now = title.read().clone();
    let priority_now = priority.read().clone();
    let owner_now = owner.read().clone();
    let interval_now = interval.read().clone();
    let due_now = due.read().clone();
    let zone_now = zone.read().clone();
    let lead_now = lead.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let asset_label = join_bits(&[&view.plan.asset_code, &view.plan.asset_name]);
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = revise_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Revise preventive definition",
                h3 { class: "ast-h3", "Revise preventive definition" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Revise preventive definition",
            h3 { class: "ast-h3", "Revise preventive definition" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Preventive definition revised" }
                    p { class: "ast-muted", "Plan {done.id} is now version {done.version} ({done.status}). Reload to review the updated plan." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Only a draft or paused plan can be revised, and only for the same asset. The schedule keeps its local time in the plan time zone. Your permission is checked again when the revision is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh record"
                            }
                        }
                    }
                }
                p { class: "ast-muted", "Asset: {asset_label}" }
                label { class: "ast-form-label", r#for: "ast-plan-revise-title",
                    "Inspection or service"
                    input {
                        id: "ast-plan-revise-title",
                        class: "ast-input",
                        value: "{title_now}",
                        oninput: move |event| title.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-priority",
                    "Priority"
                    select {
                        id: "ast-plan-revise-priority",
                        class: "ast-input",
                        value: "{priority_now}",
                        onchange: move |event| priority.set(event.value()),
                        option { value: "normal", "Normal" }
                        option { value: "high", "High" }
                        option { value: "critical", "Critical" }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-owner",
                    "Assigned owner"
                    select {
                        id: "ast-plan-revise-owner",
                        class: "ast-input",
                        value: "{owner_now}",
                        onchange: move |event| owner.set(event.value()),
                        option { value: "", "Choose an owner" }
                        for person in view.people.clone() {
                            option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-interval",
                    "Repeat every days"
                    input {
                        id: "ast-plan-revise-interval",
                        class: "ast-input",
                        r#type: "number",
                        value: "{interval_now}",
                        oninput: move |event| interval.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-due",
                    "Next first due time"
                    input {
                        id: "ast-plan-revise-due",
                        class: "ast-input",
                        r#type: "datetime-local",
                        value: "{due_now}",
                        oninput: move |event| due.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-zone",
                    "Plan time zone"
                    input {
                        id: "ast-plan-revise-zone",
                        class: "ast-input",
                        value: "{zone_now}",
                        oninput: move |event| zone.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-lead",
                    "Planning window in days"
                    input {
                        id: "ast-plan-revise-lead",
                        class: "ast-input",
                        r#type: "number",
                        value: "{lead_now}",
                        oninput: move |event| lead.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-reason",
                    "Reason"
                    textarea {
                        id: "ast-plan-revise-reason",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let asset_version = view_for_submit.asset_version.unwrap_or(0);
                        let title_text = title.read().clone();
                        let priority_text = priority.read().clone();
                        let owner_text = owner.read().clone();
                        let interval_text = interval.read().clone();
                        let due_text = due.read().clone();
                        let zone_text = zone.read().clone();
                        let lead_text = lead.read().clone();
                        let reason_text = reason.read().clone();
                        match plan_save_input_error(
                            &view_for_submit.plan.asset_id,
                            asset_version,
                            &title_text,
                            &priority_text,
                            &owner_text,
                            &interval_text,
                            &due_text,
                            &zone_text,
                            &lead_text,
                            &reason_text,
                        ) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                let candidate = plan_key("revise").map(|key| RevisePlanRequest {
                                    expected_version: view_for_submit.plan.version,
                                    asset_id: view_for_submit.plan.asset_id.clone(),
                                    asset_version,
                                    title: title_text.trim().to_owned(),
                                    priority: priority_text.clone(),
                                    owner_id: owner_text.trim().to_owned(),
                                    interval_days: interval_text.trim().parse().unwrap_or(0),
                                    first_due_at: work_datetime_ms(&due_text).unwrap_or(0),
                                    time_zone: zone_text.trim().to_owned(),
                                    lead_days: lead_text.trim().parse().unwrap_or(0),
                                    reason: reason_text.trim().to_owned(),
                                    idempotency_key: key,
                                });
                                match candidate {
                                    Some(candidate) => {
                                        if let Some(held) = intent.read().clone() {
                                            if same_revise_plan(&held, &candidate) {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else {
                                                validation.set(Some(
                                                    "Retry the submitted revision first, or refresh the record to start again.".to_owned(),
                                                ));
                                            }
                                        } else {
                                            validation.set(None);
                                            intent.set(Some(candidate));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                    }
                                    None => validation.set(Some(
                                        "Use a valid command key for this action.".to_owned(),
                                    )),
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Save definition" }
                }
            }
        }
    }
}

#[component]
fn PlanActionPanel(
    port: AssignPort,
    view: PlanDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    PlanActions(port.0, view, on_saved, on_dirty)
}

#[allow(non_snake_case)]
fn PlanActions(
    port: Arc<dyn AssetsPort>,
    view: PlanDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let allowed = plan_allowed_actions(&view);
    let first_action = allowed.first().copied().unwrap_or("").to_owned();
    let initial_action = first_action.clone();
    let mut action = use_signal(|| first_action);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<PlanIntent>);
    let mut validation = use_signal(|| None::<String>);
    let submit_id = view.plan.id.clone();
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(PlanIntent::Change("activate", request)) => {
                    p.activate_plan(&submit_id, &request).await.map(Some)
                }
                Some(PlanIntent::Change("generate", request)) => {
                    p.generate_plan(&submit_id, &request).await.map(Some)
                }
                Some(PlanIntent::Change("pause", request)) => {
                    p.pause_plan(&submit_id, &request).await.map(Some)
                }
                Some(PlanIntent::Change("cancel", request)) => {
                    p.cancel_plan(&submit_id, &request).await.map(Some)
                }
                Some(PlanIntent::Change(_, _)) => {
                    Err(AssetsError::Invalid("Choose an action.".to_owned()))
                }
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let mut edit_reported = use_signal(|| None::<bool>);
    use_effect(move || {
        let dirty = plan_action_dirty(
            &action.read().clone(),
            &initial_action,
            &reason.read().clone(),
            intent.read().is_some(),
        );
        if *edit_reported.read() != Some(dirty) {
            edit_reported.set(Some(dirty));
            on_dirty.call(dirty);
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if done.id == view.plan.id
                && held.expected_version().checked_add(1) == Some(done.version)
                && done.status == plan_after_status(held.action()) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "plan command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let action_now = action.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = plan_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Plan actions",
                h3 { class: "ast-h3", "Plan actions" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Plan actions",
            h3 { class: "ast-h3", "Plan actions" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Plan updated" }
                    p { class: "ast-muted", "Plan {done.id} is now version {done.version} ({done.status}). Reload to review the updated preventive plan." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Activation requires a different reviewer than the editor. Generation requires the assigned owner or a reviewer and a due occurrence inside the planning window. Your permission is checked again when the action is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh plan"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-action",
                    "Action"
                    select {
                        id: "ast-plan-action",
                        class: "ast-input",
                        value: "{action_now}",
                        onchange: move |event| action.set(event.value()),
                        for name in allowed.clone() {
                            option { key: "{name}", value: "{name}", "{plan_action_label(name)}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-action-reason",
                    "Review evidence"
                    textarea {
                        id: "ast-plan-action-reason",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let chosen = action.read().clone();
                        let reason_text = reason.read().clone();
                        let chosen_static = match chosen.as_str() {
                            "activate" => "activate",
                            "generate" => "generate",
                            "pause" => "pause",
                            "cancel" => "cancel",
                            _ => "",
                        };
                        match work_reason_error(&reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                let candidate = if chosen_static.is_empty() {
                                    None
                                } else {
                                    plan_key(chosen_static).map(|key| {
                                        PlanIntent::Change(
                                            chosen_static,
                                            PlanChangeRequest {
                                                expected_version: view_for_submit.plan.version,
                                                reason: reason_text.trim().to_owned(),
                                                idempotency_key: key,
                                            },
                                        )
                                    })
                                };
                                match candidate {
                                    Some(candidate) => {
                                        if let Some(held) = intent.read().clone() {
                                            if same_plan_intent(&held, &candidate) {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else {
                                                validation.set(Some(
                                                    "Retry the submitted plan action first, or refresh the record to start again.".to_owned(),
                                                ));
                                            }
                                        } else {
                                            validation.set(None);
                                            intent.set(Some(candidate));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                    }
                                    None => validation.set(Some(
                                        "Use a valid command key for this action.".to_owned(),
                                    )),
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Record action" }
                }
            }
        }
    }
}

#[component]
fn GeneratedWorkPanel(
    port: AssignPort,
    holding_slug: String,
    view: PlanDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    GeneratedWork(port.0, holding_slug, view, on_saved, on_dirty)
}

#[allow(non_snake_case)]
fn GeneratedWork(
    port: Arc<dyn AssetsPort>,
    holding_slug: String,
    plan: PlanDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let occurrences = generated_occurrences(&plan);
    let mut picked = use_signal(|| None::<String>);
    let work = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_work_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut w = work;
        w.restart();
    }
    let retry_work = Callback::new(move |_: ()| {
        let mut r = work;
        r.restart();
    });
    let refresh_work = Callback::new(move |_: ()| {
        let mut r = work;
        r.restart();
        on_saved.call(());
    });
    let mut work_panels = use_signal(|| BTreeMap::<String, bool>::new());
    let mut pending_work = use_signal(|| None::<Option<String>>);
    let mut edit_reported = use_signal(|| None::<bool>);
    use_effect(move || {
        let dirty = drawer_dirty(&work_panels.read().clone());
        if *edit_reported.read() != Some(dirty) {
            edit_reported.set(Some(dirty));
            on_dirty.call(dirty);
        }
    });
    let request_work = Callback::new(move |target: Option<String>| {
        if same_pick(&picked.read().clone(), &target) {
            return;
        }
        if let Some(held) =
            guard_close(drawer_dirty(&work_panels.read().clone()), target.clone())
        {
            pending_work.set(Some(held));
        } else {
            picked.set(target);
        }
    });
    let keep_work = Callback::new(move |_: ()| {
        pending_work.set(None);
    });
    let discard_work = Callback::new(move |_: ()| {
        let target = pending_work.read().clone().flatten();
        let current = picked.read().clone();
        picked.set(target.clone());
        pending_work.set(None);
        if discard_clears(&current, &target) {
            work_panels.write().clear();
        }
    });
    let pending_work_now = pending_work.read().clone();
    if occurrences.is_empty() {
        return rsx! {};
    }
    let rows: Vec<Row> = occurrences
        .iter()
        .map(|occurrence| occurrence_row(occurrence))
        .collect();
    let want_work = picked.read().clone();
    let got_work = work.read();
    let heading = record_heading(
        "Work",
        want_work.as_deref().unwrap_or_default(),
        selected_work_detail(&want_work, (*got_work).as_ref()).is_some(),
    );
    rsx! {
        div { class: "ast-assign", aria_label: "Generated work record",
            h3 { class: "ast-h3", "Open generated work" }
            p { class: "ast-muted", "Open a work order generated by this plan to schedule, start, issue spare parts, or complete it." }
            div { class: "ast-rows",
                for row in rows.clone() {
                    button {
                        key: "generated-{row.id}",
                        class: if want_work.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                        aria_pressed: if want_work.as_ref() == Some(&row.id) { "true" } else { "false" },
                        onclick: move |_| request_work.call(Some(row.id.clone())),
                        span {
                            span { class: "ast-row-title", "{row.title}" }
                            span { class: "ast-row-sub", "{row.sub}" }
                        }
                        span { class: "ast-row-amount", "{row.amount}" }
                    }
                }
            }
            if let Some(_work_id) = &want_work {
                div { class: "ast-detail-head",
                    h3 { class: "ast-h3", "{heading}" }
                    button {
                        class: "ast-btn ast-btn-ghost ast-clear",
                        onclick: move |_| request_work.call(None),
                        "Clear"
                    }
                }
                if let Some(target) = &pending_work_now {
                    div { class: "ast-load-error", role: "alertdialog", aria_label: "Unsaved changes",
                        p { class: "ast-muted",
                            if target.is_some() {
                                "You have unsaved changes in this generated work record. Leaving it will discard them."
                            } else {
                                "You have unsaved changes in this generated work record. Closing it will discard them."
                            }
                        }
                        div { class: "ast-form-actions",
                            button {
                                class: "ast-btn",
                                r#type: "button",
                                onclick: move |_| keep_work.call(()),
                                "Keep editing"
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                r#type: "button",
                                onclick: move |_| discard_work.call(()),
                                "Discard changes"
                            }
                        }
                    }
                }
                match view((*got_work).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => {
                        if record_unavailable(error) {
                            record_unavailable_block()
                        } else {
                            fail_block(error, retry_work)
                        }
                    },
                    View::Ready(Some(detail)) if selected_work_detail(&want_work, (*got_work).as_ref()).is_some() => rsx! {
                        {work_detail_view(detail)}
                        WorkActionPanel {
                            key: "generated-work-actions-{detail.work.id}-v{detail.work.version}",
                            port: AssignPort(port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_work,
                            on_dirty: Callback::new(move |value: bool| {
                                let mut panels = work_panels;
                                if panels.read().get("actions") != Some(&value) {
                                    panels.write().insert("actions".to_owned(), value);
                                }
                            }),
                        }
                        SpareJournalPanel {
                            key: "spare-journals-{detail.work.id}-v{detail.work.version}",
                            port: AssignPort(port.clone()),
                            holding_slug: holding_slug.clone(),
                            work_id: detail.work.id.clone(),
                        }
                        DocPanel {
                            key: "work-docs-{detail.work.id}-v{detail.work.version}",
                            port: AssignPort(port.clone()),
                            target_type: "maintenance_work".to_owned(),
                            target_id: detail.work.id.clone(),
                            version: detail.work.version,
                            editable: detail.can_create && detail.maintenance_settle_existing != Some(false),
                            title: "Maintenance files".to_owned(),
                            work: true,
                            on_dirty: Callback::new(move |value: bool| {
                                let mut panels = work_panels;
                                if panels.read().get("docs") != Some(&value) {
                                    panels.write().insert("docs".to_owned(), value);
                                }
                            }),
                        }
                    },
                    View::Ready(Some(_)) => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Ready(None) => not_found("Generated work not found"),
                }
            }
        }
    }
}

#[component]
fn MaintenanceWorkPanel(
    port: AssignPort,
    holding_slug: String,
    view: AssetDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    MaintenanceWork(port.0, holding_slug, view, on_saved, on_dirty)
}

#[allow(non_snake_case)]
fn MaintenanceWork(
    port: Arc<dyn AssetsPort>,
    holding_slug: String,
    asset: AssetDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let references = openable_maintenance(&asset);
    let mut picked = use_signal(|| None::<String>);
    let work = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_work_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut w = work;
        w.restart();
    }
    let retry_work = Callback::new(move |_: ()| {
        let mut r = work;
        r.restart();
    });
    let refresh_work = Callback::new(move |_: ()| {
        let mut r = work;
        r.restart();
        on_saved.call(());
    });
    let mut work_panels = use_signal(|| BTreeMap::<String, bool>::new());
    let mut pending_work = use_signal(|| None::<Option<String>>);
    let mut edit_reported = use_signal(|| None::<bool>);
    use_effect(move || {
        let dirty = drawer_dirty(&work_panels.read().clone());
        if *edit_reported.read() != Some(dirty) {
            edit_reported.set(Some(dirty));
            on_dirty.call(dirty);
        }
    });
    let request_work = Callback::new(move |target: Option<String>| {
        if same_pick(&picked.read().clone(), &target) {
            return;
        }
        if let Some(held) =
            guard_close(drawer_dirty(&work_panels.read().clone()), target.clone())
        {
            pending_work.set(Some(held));
        } else {
            picked.set(target);
        }
    });
    let keep_work = Callback::new(move |_: ()| {
        pending_work.set(None);
    });
    let discard_work = Callback::new(move |_: ()| {
        let target = pending_work.read().clone().flatten();
        let current = picked.read().clone();
        picked.set(target.clone());
        pending_work.set(None);
        if discard_clears(&current, &target) {
            work_panels.write().clear();
        }
    });
    let pending_work_now = pending_work.read().clone();
    if references.is_empty() {
        return rsx! {};
    }
    let rows: Vec<Row> = references
        .iter()
        .map(|reference| {
            let mut row = maintenance_reference_row(reference);
            row.id = maintenance_work_id(reference);
            row
        })
        .collect();
    let want_work = picked.read().clone();
    let got_work = work.read();
    let heading = record_heading(
        "Work",
        want_work.as_deref().unwrap_or_default(),
        selected_maintenance_history(&asset, &want_work, (*got_work).as_ref()).is_some(),
    );
    rsx! {
        div { class: "ast-assign", aria_label: "Maintenance work record",
            h3 { class: "ast-h3", "Open maintenance work" }
            p { class: "ast-muted", "Open a work order recorded for this asset to schedule, start, issue spare parts, or complete it." }
            div { class: "ast-rows",
                for row in rows.clone() {
                    button {
                        key: "maintenance-{row.id}",
                        class: if want_work.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                        aria_pressed: if want_work.as_ref() == Some(&row.id) { "true" } else { "false" },
                        onclick: move |_| request_work.call(Some(row.id.clone())),
                        span {
                            span { class: "ast-row-title", "{row.title}" }
                            span { class: "ast-row-sub", "{row.sub}" }
                        }
                        span { class: "ast-row-amount", "{row.amount}" }
                    }
                }
            }
            if let Some(_work_id) = &want_work {
                div { class: "ast-detail-head",
                    h3 { class: "ast-h3", "{heading}" }
                    button {
                        class: "ast-btn ast-btn-ghost ast-clear",
                        onclick: move |_| request_work.call(None),
                        "Clear"
                    }
                }
                if let Some(target) = &pending_work_now {
                    div { class: "ast-load-error", role: "alertdialog", aria_label: "Unsaved changes",
                        p { class: "ast-muted",
                            if target.is_some() {
                                "You have unsaved changes in this work record. Leaving it will discard them."
                            } else {
                                "You have unsaved changes in this work record. Closing it will discard them."
                            }
                        }
                        div { class: "ast-form-actions",
                            button {
                                class: "ast-btn",
                                r#type: "button",
                                onclick: move |_| keep_work.call(()),
                                "Keep editing"
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                r#type: "button",
                                onclick: move |_| discard_work.call(()),
                                "Discard changes"
                            }
                        }
                    }
                }
                match view((*got_work).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_work),
                    View::Ready(Some(detail)) if selected_maintenance_history(&asset, &want_work, (*got_work).as_ref()).is_some() => rsx! {
                        {work_detail_view(detail)}
                        WorkActionPanel {
                            key: "maintenance-work-actions-{detail.work.id}-v{detail.work.version}",
                            port: AssignPort(port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_work,
                            on_dirty: Callback::new(move |value: bool| {
                                let mut panels = work_panels;
                                if panels.read().get("actions") != Some(&value) {
                                    panels.write().insert("actions".to_owned(), value);
                                }
                            }),
                        }
                        SpareJournalPanel {
                            key: "spare-journals-{detail.work.id}-v{detail.work.version}",
                            port: AssignPort(port.clone()),
                            holding_slug: holding_slug.clone(),
                            work_id: detail.work.id.clone(),
                        }
                        DocPanel {
                            key: "work-docs-{detail.work.id}-v{detail.work.version}",
                            port: AssignPort(port.clone()),
                            target_type: "maintenance_work".to_owned(),
                            target_id: detail.work.id.clone(),
                            version: detail.work.version,
                            editable: detail.can_create && detail.maintenance_settle_existing != Some(false),
                            title: "Maintenance files".to_owned(),
                            work: true,
                            on_dirty: Callback::new(move |value: bool| {
                                let mut panels = work_panels;
                                if panels.read().get("docs") != Some(&value) {
                                    panels.write().insert("docs".to_owned(), value);
                                }
                            }),
                        }
                    },
                    View::Ready(Some(_)) => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Ready(None) => not_found("Maintenance work not found"),
                }
            }
        }
    }
}

#[component]
fn SupportIssuePanel(port: AssignPort, holding_slug: String, asset_id: String, version: i64) -> Element {
    SupportIssue(port.0, holding_slug, asset_id, version)
}

#[allow(non_snake_case)]
fn SupportIssue(
    port: Arc<dyn AssetsPort>,
    holding_slug: String,
    asset_id: String,
    version: i64,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let want = asset_id.clone();
    let issue = use_resource(move || {
        let p = live_port.peek().clone();
        let want = want.clone();
        async move { p.support_issue_path(&want, version).await }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut i = issue;
        i.restart();
    }
    let got = issue.read();
    let retry = Callback::new(move |_: ()| {
        let mut resource = issue;
        resource.restart();
    });
    let href = match view((*got).as_ref()) {
        View::Ready(Some(path)) => support_issue_href(&holding_slug, path),
        _ => None,
    };
    rsx! {
        div {
            match view((*got).as_ref()) {
                View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                View::Fail(error) => fail_block(error, retry),
                View::Ready(None) => rsx! {},
                View::Ready(Some(_)) => {
                    if let Some(href) = href {
                        rsx! {
                            a { class: "ast-btn ast-btn-ghost", href: "{href}", "Report an asset issue" }
                        }
                    } else {
                        rsx! {}
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn doc_link_actions(
    link: DocLink,
    prefix: String,
    reason_now: String,
    busy_any: bool,
    mut reason: Signal<String>,
    mut validation: Signal<Option<String>>,
    mut wd_intent: Signal<Option<DocWithdraw>>,
    mut status_link: Signal<Option<String>>,
    wd_submit: Resource<Result<Option<DocStatus>, AssetsError>>,
    status_read: Resource<Result<Option<DocStatus>, AssetsError>>,
) -> Element {
    let status_id = link.id.clone();
    let withdraw_id = link.id.clone();
    rsx! {
        div { class: "ast-form-actions",
            if matches!(link.source_state.as_deref(), Some("scanning") | Some("quarantined")) {
                button {
                    class: "ast-btn ast-btn-ghost",
                    type: "button",
                    disabled: busy_any,
                    onclick: move |_| {
                        status_link.set(Some(status_id.clone()));
                        let mut r = status_read;
                        r.restart();
                    },
                    "Refresh scan status"
                }
            }
            label { class: "ast-form-label", r#for: "{prefix}-wd-{link.id}",
                "Withdraw reason"
                input {
                    id: "{prefix}-wd-{link.id}",
                    class: "ast-input",
                    value: "{reason_now}",
                    disabled: busy_any,
                    oninput: move |event| reason.set(event.value()),
                }
            }
            button {
                class: "ast-btn ast-btn-ghost",
                type: "button",
                disabled: busy_any,
                onclick: move |_| {
                    if wd_intent.read().is_some() && wd_submit.pending() {
                        return;
                    }
                    let reason_text = reason.read().clone();
                    if let Some(held) = wd_intent.read().clone() {
                        if !same_doc_withdraw(&held, &withdraw_id, &reason_text) {
                            validation.set(Some("Retry the submitted withdrawal first, or choose the file again.".to_owned()));
                            return;
                        }
                        let mut s = wd_submit;
                        s.restart();
                        return;
                    }
                    if let Some(message) = work_reason_error(&reason_text) {
                        validation.set(Some(message.to_owned()));
                        return;
                    }
                    let Some(key) = doc_key("withdraw") else {
                        validation.set(Some("This withdrawal could not be started. Refresh the record and try again.".to_owned()));
                        return;
                    };
                    wd_intent.set(Some(DocWithdraw {
                        link_id: withdraw_id.clone(),
                        reason: reason_text.trim().to_owned(),
                        key,
                    }));
                    validation.set(None);
                    let mut s = wd_submit;
                    s.restart();
                    s.clear();
                },
                "Withdraw file"
            }
        }
    }
}

#[component]
fn DocPanel(
    port: AssignPort,
    target_type: String,
    target_id: String,
    version: i64,
    editable: bool,
    title: String,
    work: bool,
    on_dirty: Callback<bool>,
) -> Element {
    DocDocs(port.0, target_type, target_id, version, editable, title, work, on_dirty)
}

#[allow(non_snake_case)]
fn DocDocs(
    port: Arc<dyn AssetsPort>,
    target_type: String,
    target_id: String,
    version: i64,
    editable: bool,
    title: String,
    work: bool,
    on_dirty: Callback<bool>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let purposes: &'static [crate::port::DocPurpose] = if work { WORK_DOCS } else { ASSET_DOCS };
    let first_purpose = purposes.first().map(|item| item.key.to_owned()).unwrap_or_default();
    let first_purpose_value = first_purpose.clone();
    let mut purpose = use_signal(|| first_purpose.clone());
    let mut caption = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut picked_file = use_signal(|| None::<dioxus::html::FileData>);
    let mut doc_file = use_signal(|| None::<DocFile>);
    let pick_error = use_signal(|| None::<String>);
    let pick_read = use_resource(move || {
        let picked = picked_file.read().clone();
        async move {
            match picked {
                Some(data) => {
                    let name = data.name();
                    let size = data.size() as i64;
                    match doc_media(&name, data.content_type().as_deref()) {
                        Some(media) if doc_file_error(&name, Some(media), size).is_none() => {
                            match data.read_bytes().await {
                                Ok(bytes) => Ok(Some(DocFile {
                                    name,
                                    media: media.to_owned(),
                                    bytes: Arc::new(bytes.to_vec()),
                                })),
                                Err(_) => Err("The selected file could not be read.".to_owned()),
                            }
                        }
                        _ => Err(doc_file_error(&name, data.content_type().as_deref(), size)
                            .unwrap_or("Select a JPEG, PNG, WebP, HEIC, HEIF, or PDF file.")
                            .to_owned()),
                    }
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        match &*pick_read.read() {
            Some(Ok(Some(file))) => {
                let mut current = doc_file;
                if current.read().as_ref() != Some(file) {
                    current.set(Some(file.clone()));
                }
                let mut failed = pick_error;
                if failed.read().is_some() {
                    failed.set(None);
                }
            }
            Some(Err(message)) => {
                let mut failed = pick_error;
                if failed.read().as_deref() != Some(message.as_str()) {
                    failed.set(Some(message.clone()));
                }
            }
            _ => {}
        }
    });
    let list_type = target_type.clone();
    let list_id = target_id.clone();
    let list = use_resource(move || {
        let p = live_port.peek().clone();
        let target_type = list_type.clone();
        let target_id = list_id.clone();
        async move {
            let purpose_now = purpose.read().clone();
            p.list_docs(&DocQuery {
                target_type,
                target_id,
                purpose: purpose_now,
            })
            .await
        }
    });
    let mut up_intent = use_signal(|| None::<DocUp>);
    let up_type = target_type.clone();
    let up_id = target_id.clone();
    let up_submit = use_resource(move || {
        let p = live_port.peek().clone();
        let target_type = up_type.clone();
        let target_id = up_id.clone();
        async move {
            let Some(held) = up_intent.read().clone() else {
                return Ok(None);
            };
            let Some(file) = doc_file.read().clone() else {
                return Ok(None);
            };
            if let Some(message) = doc_up_retry_error(
                &held,
                &purpose.read().clone(),
                Some(&file),
                &caption.read().clone(),
            ) {
                return Err(AssetsError::Invalid(message.to_owned()));
            }
            let sets = p
                .list_docs(&DocQuery {
                    target_type: target_type.clone(),
                    target_id: target_id.clone(),
                    purpose: held.purpose.clone(),
                })
                .await?
                .unwrap_or_default();
            let set_id = match doc_current(&sets, version)
                .filter(|set| set.state == "draft")
                .map(|set| set.id.clone())
            {
                Some(id) => id,
                None => {
                    p.create_doc_set(&DocCreate {
                        target_type: target_type.clone(),
                        target_id: target_id.clone(),
                        purpose: held.purpose.clone(),
                        version,
                        key: held.create_key.clone(),
                    })
                    .await?
                    .id
                }
            };
            let upload = p
                .reserve_doc(&DocReserve {
                    set_id,
                    filename: file.name.clone(),
                    media: file.media.clone(),
                    bytes: file.bytes.len() as i64,
                    caption: Some(held.caption.clone()).filter(|value| !value.is_empty()),
                    key: held.reserve_key.clone(),
                })
                .await?;
            p.upload_doc(&upload, &file.media, &file.bytes).await.map(Some)
        }
    });
    let mut bind_intent = use_signal(|| None::<DocBind>);
    let bind_submit = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            match bind_intent.read().clone() {
                Some(request) => p.bind_docs(&request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut wd_intent = use_signal(|| None::<DocWithdraw>);
    let wd_submit = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            match wd_intent.read().clone() {
                Some(request) => p.withdraw_doc(&request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut status_link = use_signal(|| None::<String>);
    let status_read = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            match status_link.read().clone() {
                Some(link_id) => p.doc_status(&link_id).await.map(Some),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut l = list;
        l.restart();
        let mut u = up_submit;
        u.restart();
        let mut b = bind_submit;
        b.restart();
        let mut w = wd_submit;
        w.restart();
        let mut t = status_read;
        t.restart();
    }
    let mut validation = use_signal(|| None::<String>);
    let mut edit_reported = use_signal(|| None::<bool>);
    use_effect(move || {
        let dirty = docs_dirty(
            &purpose.read().clone(),
            &first_purpose_value,
            &caption.read().clone(),
            &reason.read().clone(),
            picked_file.read().is_some() || doc_file.read().is_some(),
            up_intent.read().is_some()
                || bind_intent.read().is_some()
                || wd_intent.read().is_some(),
        );
        if *edit_reported.read() != Some(dirty) {
            edit_reported.set(Some(dirty));
            on_dirty.call(dirty);
        }
    });
    let got_list = list.read();
    let list_state: Result<Option<Vec<DocSet>>, AssetsError> = match (*got_list).as_ref() {
        None => return rsx! { div { class: "ast-assign", aria_label: "{title}", h3 { class: "ast-h3", "{title}" } p { class: "ast-muted", "Loading…" } } },
        Some(Ok(sets)) => Ok(sets.clone()),
        Some(Err(error)) => Err(error.clone()),
    };
    if let Err(error) = &list_state {
        let retry_list = Callback::new(move |_: ()| {
            let mut r = list;
            r.restart();
        });
        return rsx! {
            div { class: "ast-assign", aria_label: "{title}",
                h3 { class: "ast-h3", "{title}" }
                {fail_block(error, retry_list)}
            }
        };
    }
    let Some(sets) = list_state.ok().flatten() else {
        return rsx! {};
    };
    let purpose_now = purpose.read().clone();
    let selected = purposes
        .iter()
        .find(|item| item.key == purpose_now)
        .or_else(|| purposes.first());
    let current = doc_current(&sets, version).cloned();
    let history = doc_history(&sets, current.as_ref());
    let upload_ok = port.docs_upload_ok();
    let blocker = doc_upload_blocker(editable, version, upload_ok, current.as_ref());
    let caption_now = caption.read().clone();
    let reason_now = reason.read().clone();
    let file_now = doc_file.read().clone();
    let pick_error_now = pick_error.read().clone();
    let validation_now = validation.read().clone();
    let got_up = up_submit.read();
    let (up_done, up_error) = match ((*got_up).as_ref(), up_intent.read().clone()) {
        (Some(Ok(Some(link_id))), Some(_)) => (Some(link_id.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let up_busy = up_intent.read().is_some() && up_submit.pending();
    let got_bind = bind_submit.read();
    let (bind_done, bind_error) = match ((*got_bind).as_ref(), bind_intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if done.set_id == held.set_id && done.version > held.version =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable("document bind receipt mismatch".into())),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let bind_busy = bind_intent.read().is_some() && bind_submit.pending();
    let got_wd = wd_submit.read();
    let (wd_done, wd_error) = match ((*got_wd).as_ref(), wd_intent.read().clone()) {
        (Some(Ok(Some(status))), Some(held)) if status.link_id == held.link_id => {
            (Some(status.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable("document withdrawal receipt mismatch".into())),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let wd_busy = wd_intent.read().is_some() && wd_submit.pending();
    let up_unknown = up_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let bind_unknown = bind_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let wd_unknown = wd_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let got_status = status_read.read();
    let status_now = match (*got_status).as_ref() {
        Some(Ok(Some(status))) => Some(status.clone()),
        _ => None,
    };
    let on_upload = Callback::new(move |_: ()| {
        if up_intent.read().is_some() && up_submit.pending() {
            return;
        }
        let Some(file) = doc_file.read().clone() else {
            validation.set(Some("Choose a JPEG, PNG, WebP, HEIC, HEIF, or PDF file first.".to_owned()));
            return;
        };
        let purpose_now = purpose.read().clone();
        let caption_now = caption.read().clone();
        if let Some(held) = up_intent.read().clone() {
            if let Some(message) = doc_up_error(&held, &purpose_now, &file, &caption_now) {
                validation.set(Some(message.to_owned()));
                return;
            }
            let mut s = up_submit;
            s.restart();
            return;
        }
        if let Some(message) = doc_file_error(&file.name, Some(&file.media), file.bytes.len() as i64) {
            validation.set(Some(message.to_owned()));
            return;
        }
        if caption_now.trim().chars().count() > 500 {
            validation.set(Some("Caption must be 500 characters or fewer.".to_owned()));
            return;
        }
        let (Some(create_key), Some(reserve_key)) = (doc_key("create"), doc_key("reserve")) else {
            validation.set(Some("This upload could not be started. Refresh the record and try again.".to_owned()));
            return;
        };
        up_intent.set(Some(DocUp {
            purpose: purpose_now,
            set_id: None,
            name: file.name.clone(),
            media: file.media.clone(),
            size: file.bytes.len() as i64,
            hash: doc_hash(&file.bytes),
            caption: caption_now.trim().to_owned(),
            create_key,
            reserve_key,
        }));
        validation.set(None);
        let mut s = up_submit;
        s.restart();
        s.clear();
    });
    let current_for_bind = current.clone();
    let on_bind = Callback::new(move |_: ()| {
        if bind_intent.read().is_some() && bind_submit.pending() {
            return;
        }
        let Some(set) = current_for_bind.clone() else {
            return;
        };
        if let Some(held) = bind_intent.read().clone() {
            if !same_doc_bind(&held, &set.id, version) {
                validation.set(Some(
                    "Retry the submitted binding first, or refresh the record to start again."
                        .to_owned(),
                ));
                return;
            }
            let mut s = bind_submit;
            s.restart();
            return;
        }
        let Some(key) = doc_key("bind") else {
            validation.set(Some("This binding could not be started. Refresh the record and try again.".to_owned()));
            return;
        };
        bind_intent.set(Some(DocBind {
            set_id: set.id.clone(),
            version,
            key,
        }));
        validation.set(None);
        let mut s = bind_submit;
        s.restart();
        s.clear();
    });
    let on_withdraw_retry = Callback::new(move |_: ()| {
        let mut s = wd_submit;
        s.restart();
    });
    let on_bind_retry = Callback::new(move |_: ()| {
        let mut s = bind_submit;
        s.restart();
    });
    let on_up_retry = Callback::new(move |_: ()| {
        if up_intent.read().is_some() && up_submit.pending() {
            return;
        }
        if let Some(held) = up_intent.read().clone() {
            let file = doc_file.read().clone();
            if let Some(message) = doc_up_retry_error(
                &held,
                &purpose.read().clone(),
                file.as_ref(),
                &caption.read().clone(),
            ) {
                validation.set(Some(message.to_owned()));
                return;
            }
        }
        let mut s = up_submit;
        s.restart();
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let refresh_after_done = Callback::new(move |_: ()| {
        up_intent.set(None);
        bind_intent.set(None);
        wd_intent.set(None);
        validation.set(None);
        caption.set(String::new());
        reason.set(String::new());
        let mut f = doc_file;
        f.set(None);
        let mut p = picked_file;
        p.set(None);
        let mut a = up_submit;
        a.restart();
        let mut b = bind_submit;
        b.restart();
        let mut w = wd_submit;
        w.restart();
        let mut r = list;
        r.restart();
    });
    let prefix = format!("ast-doc-{}", target_type.replace('_', "-"));
    let busy_any = up_busy || bind_busy || wd_busy;
    rsx! {
        div { class: "ast-assign", aria_label: "{title}",
            h3 { class: "ast-h3", "{title}" }
            label { class: "ast-form-label", r#for: "{prefix}-purpose",
                "Document purpose"
                select {
                    id: "{prefix}-purpose",
                    class: "ast-input",
                    value: "{purpose_now}",
                    disabled: busy_any,
                    onchange: move |event| {
                        purpose.set(event.value());
                        let mut i = up_intent;
                        i.set(None);
                        let mut b = bind_intent;
                        b.set(None);
                        let mut w = wd_intent;
                        w.set(None);
                        validation.set(None);
                    },
                    for item in purposes.iter() {
                        option { key: "{item.key}", value: "{item.key}", "{item.label}" }
                    }
                }
            }
            if let Some(item) = selected {
                p { class: "ast-muted", "{item.desc}" }
            }
            if let Some(set) = &current {
                p { class: "ast-muted",
                    if set.state == "bound" {
                        "Attached files are locked to this record."
                    } else {
                        "{doc_ready_count(set)} of {doc_max_files(set)} files ready"
                        if set.required > 0 { " · {set.required} required" }
                    }
                }
                div { class: "ast-rows",
                    for link in set.links.clone() {
                        div { key: "doc-link-{link.id}", class: "ast-row",
                            span {
                                span { class: "ast-row-title", "{link.filename}" }
                                span { class: "ast-row-sub", "{doc_link_row(&link).sub}" }
                                if let Some(text) = &link.caption {
                                    span { class: "ast-row-sub", "{text}" }
                                }
                                if let Some(status) = &status_now {
                                    if status.link_id == link.id {
                                        if let Some(scan_error) = &status.scan_error {
                                            span { class: "ast-row-sub", "Scan: {scan_error}" }
                                        }
                                    }
                                }
                            }
                            if doc_ready(&link) {
                                if let Some(url) = port.doc_content_url(&link.id) {
                                    a { class: "ast-row-amount", href: "{url}", "Open file" }
                                }
                            }
                        }
                        if editable && set.state == "draft" && doc_active(&link) {
                            {doc_link_actions(link, prefix.clone(), reason_now.clone(), busy_any || wd_unknown, reason, validation, wd_intent, status_link, wd_submit, status_read)}
                        }
                    }
                }
                if set.links.iter().filter(|link| doc_active(link)).count() == 0 {
                    p { class: "ast-muted", "No files attached for this purpose yet." }
                }
            } else {
                p { class: "ast-muted", "No files attached for this purpose yet." }
            }
            if !history.is_empty() {
                h4 { class: "ast-h3", "Earlier attached files" }
                div { class: "ast-rows",
                    for past in history.clone() {
                        for link in past.links.clone() {
                            div { key: "doc-hist-{link.id}", class: "ast-row",
                                span {
                                    span { class: "ast-row-title", "{link.filename}" }
                                    span { class: "ast-row-sub", "{doc_link_row(&link).sub}" }
                                }
                                if doc_ready(&link) {
                                    if let Some(url) = port.doc_content_url(&link.id) {
                                        a { class: "ast-row-amount", href: "{url}", "Open file" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(message) = &blocker {
                p { class: "ast-muted", role: "status", "{message}" }
            } else {
                label { class: "ast-form-label", r#for: "{prefix}-file",
                    "Photo or document (up to 10 MB)"
                    input {
                        id: "{prefix}-file",
                        class: "ast-input",
                        r#type: "file",
                        accept: ".pdf,.jpg,.jpeg,.png,.webp,.heic,.heif",
                        disabled: busy_any,
                        onchange: move |event| {
                            if let Some(data) = event.files().into_iter().next() {
                                picked_file.set(Some(data));
                            }
                        },
                    }
                }
                if let Some(file) = &file_now {
                    p { class: "ast-muted", "{file.name} · {file.bytes.len()} bytes" }
                }
                if let Some(message) = &pick_error_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                label { class: "ast-form-label", r#for: "{prefix}-caption",
                    "Caption for the next file (optional)"
                    input {
                        id: "{prefix}-caption",
                        class: "ast-input",
                        maxlength: "500",
                        value: "{caption_now}",
                        disabled: busy_any,
                        oninput: move |event| caption.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                if up_done.is_some() {
                    p { class: "ast-muted", role: "status", "File uploaded and waiting for its scan. Refresh the files, then bind them to this record when they are ready." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| refresh_after_done.call(()),
                        "Refresh files"
                    }
                } else if let Some(error) = &up_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !up_unknown {
                                button { class: "ast-btn ast-btn-ghost", type: "button", onclick: move |_| on_up_retry.call(()), "Try again" }
                            }
                            button { class: "ast-btn ast-btn-ghost", type: "button", onclick: move |_| refresh_after_done.call(()), "Refresh files" }
                        }
                    }
                } else {
                    button {
                        class: "ast-btn",
                        type: "button",
                        disabled: busy_any || file_now.is_none(),
                        onclick: move |_| on_upload.call(()),
                        if up_busy { "Uploading…" } else { "Upload file" }
                    }
                }
            }
            if editable && version >= 1 {
                if let Some(set) = &current {
                    if set.state == "draft" {
                        if let Some(done) = &bind_done {
                            p { class: "ast-muted", role: "status", "Files attached. This record is now version {done.version}." }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh_after_done.call(()),
                                "Refresh files"
                            }
                        } else if let Some(error) = &bind_error {
                            div { class: "ast-load-error",
                                p { class: "ast-error", role: "alert", "{error_line(error)}" }
                                div { class: "ast-form-actions",
                                    if !bind_unknown {
                                        button { class: "ast-btn ast-btn-ghost", type: "button", onclick: move |_| on_bind_retry.call(()), "Try again" }
                                    }
                                    button { class: "ast-btn ast-btn-ghost", type: "button", onclick: move |_| refresh_after_done.call(()), "Refresh files" }
                                }
                            }
                        } else if doc_bindable(set) {
                            button {
                                class: "ast-btn",
                                type: "button",
                                disabled: busy_any,
                                onclick: move |_| on_bind.call(()),
                                if bind_busy { "Attaching…" } else { "Attach files to record" }
                            }
                        } else {
                            p { class: "ast-muted", "Files can be attached once every uploaded file has finished scanning." }
                        }
                    }
                }
            }
            if wd_done.is_some() {
                p { class: "ast-muted", role: "status", "File withdrawal recorded." }
                button {
                    class: "ast-btn ast-btn-ghost",
                    type: "button",
                    onclick: move |_| refresh_after_done.call(()),
                    "Refresh files"
                }
            } else if let Some(error) = &wd_error {
                div { class: "ast-load-error",
                    p { class: "ast-error", role: "alert", "{error_line(error)}" }
                    div { class: "ast-form-actions",
                        if !wd_unknown {
                            button { class: "ast-btn ast-btn-ghost", type: "button", onclick: move |_| on_withdraw_retry.call(()), "Try again" }
                        }
                        button { class: "ast-btn ast-btn-ghost", type: "button", onclick: move |_| refresh_after_done.call(()), "Refresh files" }
                    }
                }
            }
            button {
                class: "ast-btn ast-btn-ghost",
                type: "button",
                disabled: busy_any,
                onclick: move |_| retry_list.call(()),
                "Refresh files"
            }
        }
    }
}

pub fn financial_row(asset: &FinancialAsset) -> Row {
    Row {
        id: asset.id.clone(),
        title: join_bits(&[&asset.asset_number, &asset.name]),
        sub: join_bits(&[&asset.status, &asset.currency]),
        amount: money(asset.book_value_minor, &asset.currency),
    }
}

pub fn financial_rows(page: &FinancialPage) -> Vec<Row> {
    if !page.available {
        return Vec::new();
    }
    page.items.iter().map(financial_row).collect()
}

pub fn financial_matches(asset: &FinancialAsset, term: &str, status: &str) -> bool {
    let want = term.trim().to_lowercase();
    let found = want.is_empty()
        || [
            asset.asset_number.as_str(),
            asset.name.as_str(),
            asset.status.as_str(),
            asset.currency.as_str(),
        ]
        .iter()
        .any(|text| text.to_lowercase().contains(&want));
    found && (status.trim().is_empty() || asset.status.trim() == status.trim())
}

pub fn matching_financial<'a>(
    page: &'a FinancialPage,
    term: &str,
    status: &str,
) -> Vec<&'a FinancialAsset> {
    if !page.available {
        return Vec::new();
    }
    page.items
        .iter()
        .filter(|asset| financial_matches(asset, term, status))
        .collect()
}

pub fn financial_statuses(page: &FinancialPage) -> Vec<String> {
    if !page.available {
        return Vec::new();
    }
    distinct_texts(
        &page
            .items
            .iter()
            .map(|asset| asset.status.clone())
            .collect::<Vec<String>>(),
    )
}

pub fn financial_page_rows_filtered(
    page: &FinancialPage,
    term: &str,
    status: &str,
    shown: usize,
) -> Vec<Row> {
    let all: Vec<Row> = matching_financial(page, term, status)
        .iter()
        .map(|asset| financial_row(*asset))
        .collect();
    let count = shown_count(all.len(), shown);
    all.into_iter().take(count).collect()
}

pub fn financial_create_blocker(page: &FinancialPage) -> Option<String> {
    if !page.available {
        return Some(
            page.unavailable_reason
                .clone()
                .unwrap_or_else(|| "Financial assets are unavailable right now.".to_owned()),
        );
    }
    if !page.can_create {
        return Some(
            "You don't have permission to prepare financial assets in this workspace.".to_owned(),
        );
    }
    None
}

fn missing_account(value: &Option<String>) -> bool {
    value.as_deref().is_none_or(|text| text.trim().is_empty())
}

fn depreciate_basis(view: &FinancialDetailView) -> Option<i64> {
    let detail = &view.detail;
    if detail.status != "in_service"
        || missing_account(&detail.activation_journal_id)
        || missing_account(&detail.depreciation_account_id)
        || missing_account(&detail.depreciation_expense_account_id)
        || view.disposals.iter().any(|disposal| disposal.status == "draft")
        || view.depreciations.len() as i64 >= detail.useful_life_months
        || detail.version < 1
    {
        return None;
    }
    Some(detail.version)
}

fn depreciate_blocker_text(view: &FinancialDetailView) -> String {
    let detail = &view.detail;
    if detail.status != "in_service" || missing_account(&detail.activation_journal_id) {
        "Only a recognised in-service asset can post depreciation here. Recognise the acquisition first."
            .to_owned()
    } else if view.disposals.iter().any(|disposal| disposal.status == "draft") {
        "Decide the prepared disposal before posting more depreciation.".to_owned()
    } else if view.depreciations.len() as i64 >= detail.useful_life_months {
        "The scheduled depreciation for this asset is complete.".to_owned()
    } else if missing_account(&detail.depreciation_account_id)
        || missing_account(&detail.depreciation_expense_account_id)
    {
        "Configure both the accumulated depreciation and depreciation expense accounts before posting depreciation."
            .to_owned()
    } else {
        "Refresh the asset, then post depreciation again.".to_owned()
    }
}

pub fn financial_action_blocker(view: &FinancialDetailView, action: &str) -> Option<String> {
    let detail = &view.detail;
    match action {
        "edit" if detail.can_edit => None,
        "edit" => {
            Some("Only a preparer with Finance write permission can edit this draft.".to_owned())
        }
        "cancel" if detail.can_cancel => None,
        "cancel" => Some("This financial asset can no longer be cancelled.".to_owned()),
        "recognize" if detail.can_recognize => None,
        "recognize" => Some(
            "Only a different authorised Finance approver can recognise this draft.".to_owned(),
        ),
        "prepare-disposal" if detail.can_prepare_disposal => None,
        "prepare-disposal" => Some(
            "Only an in-service recognised asset without a draft disposal can take a new disposal."
                .to_owned(),
        ),
        "depreciate" if depreciate_basis(view).is_some() => None,
        "depreciate" => Some(depreciate_blocker_text(view)),
        _ => Some("That action is not available for this financial asset.".to_owned()),
    }
}

pub fn disposal_blocker(disposal: &FinancialDisposal, action: &str) -> Option<String> {
    match action {
        "post" if disposal.can_post => None,
        "post" => {
            Some("Only a different authorised Finance approver can post this disposal.".to_owned())
        }
        "cancel" if disposal.can_cancel => None,
        "cancel" => Some("This disposal can no longer be cancelled.".to_owned()),
        _ => Some("That action is not available for this disposal.".to_owned()),
    }
}

pub fn disposal_stale_blocker(
    disposal: &FinancialDisposal,
    held: Option<&(String, bool, FinancialDecideRequest)>,
    done_version: Option<i64>,
) -> Option<String> {
    let held = held?;
    if let Some(done) = done_version {
        if disposal.version > done {
            return Some(format!(
                "This disposal changed since this decision was recorded (version {done}). Reload the record to review the current disposal."
            ));
        }
        return None;
    }
    if held.0 != disposal.id
        || held.2.asset_version != disposal.asset_version
        || held.2.expected_version != disposal.version
    {
        return Some(format!(
            "This disposal changed since you prepared this decision (version {}). Refresh the record to start again.",
            held.2.expected_version
        ));
    }
    None
}

#[cfg(test)]
mod disposal_stale_tests {
    use super::*;

    fn disposal(id: &str, version: i64, asset_version: i64) -> FinancialDisposal {
        FinancialDisposal {
            id: id.to_owned(),
            asset_id: "fa1".to_owned(),
            status: "draft".to_owned(),
            version,
            asset_version,
            entry_date: "2026-02-01".to_owned(),
            proceeds_minor: 50000,
            journal_id: None,
            period_id: None,
            proceeds_account_id: None,
            evidence_ref: None,
            created_by: None,
            decided_by: None,
            can_post: true,
            can_cancel: true,
        }
    }

    fn held(
        id: &str,
        asset_version: i64,
        expected_version: i64,
    ) -> (String, bool, FinancialDecideRequest) {
        (
            id.to_owned(),
            true,
            FinancialDecideRequest {
                asset_id: "fa1".to_owned(),
                asset_version,
                expected_version,
                reason: "Reviewed".to_owned(),
                idempotency_key: "assets-decide-test".to_owned(),
            },
        )
    }

    #[test]
    fn stale_intent_after_disposal_change_needs_refresh() {
        let held = held("d1", 2, 1);
        let changed = disposal("d1", 2, 2);
        let message = disposal_stale_blocker(&changed, Some(&held), None).expect("stale intent");
        assert!(message.contains("Refresh the record"));
        assert!(message.contains("start again"));
    }

    #[test]
    fn stale_intent_after_asset_change_needs_refresh() {
        let held = held("d1", 2, 1);
        let changed = disposal("d1", 1, 3);
        let message = disposal_stale_blocker(&changed, Some(&held), None).expect("stale intent");
        assert!(message.contains("Refresh the record"));
    }

    #[test]
    fn stale_intent_after_picker_switch_needs_refresh() {
        let held = held("d1", 2, 1);
        let changed = disposal("d2", 1, 2);
        assert!(disposal_stale_blocker(&changed, Some(&held), None).is_some());
    }

    #[test]
    fn stale_receipt_after_later_change_needs_reload() {
        let held = held("d1", 2, 1);
        let later = disposal("d1", 3, 3);
        let message =
            disposal_stale_blocker(&later, Some(&held), Some(2)).expect("stale receipt");
        assert!(message.contains("Reload the record"));
    }

    #[test]
    fn current_intent_and_receipt_are_not_stale() {
        let held = held("d1", 2, 1);
        assert_eq!(
            disposal_stale_blocker(&disposal("d1", 1, 2), Some(&held), None),
            None
        );
        assert_eq!(
            disposal_stale_blocker(&disposal("d1", 2, 3), Some(&held), Some(2)),
            None
        );
        assert_eq!(
            disposal_stale_blocker(&disposal("d1", 9, 9), None, None),
            None
        );
    }
}

pub fn prerequisites_blocker(prerequisites: &FinancialPrerequisites) -> Option<String> {
    if !prerequisites.available {
        return Some(
            prerequisites
                .unavailable_reason
                .clone()
                .unwrap_or_else(|| "Posting setup is unavailable right now.".to_owned()),
        );
    }
    None
}

pub fn chart_row(chart: &ChartOption) -> Row {
    Row {
        id: chart.id.clone(),
        title: join_bits(&[&chart.name, &chart.base_currency]),
        sub: "Chart".to_owned(),
        amount: String::new(),
    }
}

pub fn account_row(account: &AccountOption) -> Row {
    Row {
        id: account.id.clone(),
        title: join_bits(&[&account.code, &account.name]),
        sub: join_bits(&[
            &account.category,
            account.control_kind.as_deref().unwrap_or(""),
        ]),
        amount: account.currency.clone().unwrap_or_default(),
    }
}

pub fn period_row(period: &PeriodOption) -> Row {
    Row {
        id: period.id.clone(),
        title: join_bits(&[&period.name, &period.state]),
        sub: join_bits(&[&period.start_date, &period.end_date]),
        amount: String::new(),
    }
}

pub fn rate_row(rate: &RateOption) -> Row {
    Row {
        id: rate.id.clone(),
        title: join_bits(&[&rate.currency, &rate.effective_date]),
        sub: rate.currency_per_usd.clone(),
        amount: String::new(),
    }
}

fn disposal_sub(disposal: &FinancialDisposal, period_bit: &str, proceeds_bit: &str) -> String {
    let evidence = disposal.evidence_ref.as_deref().unwrap_or("").trim();
    let prepared_by = disposal
        .created_by
        .as_deref()
        .map(|value| format!("Prepared by {value}"))
        .unwrap_or_default();
    let decided_by = disposal
        .decided_by
        .as_deref()
        .map(|value| format!("Decided by {value}"))
        .unwrap_or_default();
    let journal = disposal
        .journal_id
        .as_deref()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(|value| format!("Journal {value}"))
        .unwrap_or_default();
    join_bits(&[
        period_bit,
        evidence,
        proceeds_bit,
        &prepared_by,
        &decided_by,
        &journal,
    ])
}

pub fn disposal_record_text(view: &FinancialDetailView, disposal: &FinancialDisposal) -> String {
    let period_bit = disposal
        .period_id
        .as_deref()
        .map(|id| {
            let label = view
                .periods
                .iter()
                .chain(view.prerequisites.periods.iter())
                .find(|period| period.id == id)
                .map(|period| period.name.as_str())
                .unwrap_or(id);
            format!("Period {label}")
        })
        .unwrap_or_default();
    let proceeds_bit = disposal
        .proceeds_account_id
        .as_deref()
        .map(|id| {
            let label = view
                .accounts
                .iter()
                .chain(view.prerequisites.accounts.iter())
                .find(|account| account.id == id)
                .map(|account| join_bits(&[&account.code, &account.name]))
                .filter(|label| !label.is_empty())
                .unwrap_or_else(|| id.to_owned());
            format!("Proceeds account {label}")
        })
        .unwrap_or_default();
    disposal_sub(disposal, &period_bit, &proceeds_bit)
}

pub fn disposal_rows(view: &FinancialDetailView) -> Vec<Row> {
    view.disposals
        .iter()
        .map(|disposal| Row {
            id: disposal.id.clone(),
            title: join_bits(&[&disposal.status, &disposal.entry_date]),
            sub: disposal_record_text(view, disposal),
            amount: money(disposal.proceeds_minor, &view.detail.currency),
        })
        .collect()
}

pub fn disposal_row(disposal: &FinancialDisposal) -> Row {
    let period_bit = disposal
        .period_id
        .as_deref()
        .map(|id| format!("Period {id}"))
        .unwrap_or_default();
    let proceeds_bit = disposal
        .proceeds_account_id
        .as_deref()
        .map(|value| format!("Proceeds account {value}"))
        .unwrap_or_default();
    Row {
        id: disposal.id.clone(),
        title: join_bits(&[&disposal.status, &disposal.entry_date]),
        sub: disposal_sub(disposal, &period_bit, &proceeds_bit),
        amount: money(disposal.proceeds_minor, ""),
    }
}

pub fn disposal_journal_receipt(done: &FinancialDecideOutcome) -> String {
    let primary = done
        .journal_id
        .as_deref()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty());
    let mut bits: Vec<String> = Vec::new();
    if let Some(journal) = primary {
        bits.push(format!("Journal {journal}"));
    }
    let mut secondary: Vec<String> = Vec::new();
    for value in &done.secondary_journal_ids {
        let journal = value.trim();
        if !journal.is_empty()
            && Some(journal) != primary
            && !secondary.iter().any(|id| id == journal)
        {
            secondary.push(journal.to_owned());
        }
    }
    if !secondary.is_empty() {
        bits.push(format!("Secondary journals {}", secondary.join(", ")));
    }
    let parts: Vec<&str> = bits.iter().map(String::as_str).collect();
    join_bits(&parts)
}

pub fn depreciation_row(depreciation: &FinancialDepreciation) -> Row {
    Row {
        id: depreciation.id.clone(),
        title: join_bits(&[&depreciation.month, &depreciation.journal_id]),
        sub: depreciation.entry_date.clone(),
        amount: money(depreciation.amount_minor, ""),
    }
}

pub fn financial_event_row(event: &FinancialEvent) -> Row {
    Row {
        id: event.id.clone(),
        title: event.action.clone(),
        sub: String::new(),
        amount: format!("v{}", event.asset_version),
    }
}

pub fn financial_link_row(link: &FinancialLink) -> Row {
    Row {
        id: link.id.clone(),
        title: join_bits(&[&link.code, &link.name]),
        sub: link.status.clone(),
        amount: format!("v{}", link.version),
    }
}

pub fn financial_journal_links(holding_slug: &str, view: &FinancialDetailView) -> Vec<Row> {
    let mut links = Vec::new();
    let mut push = |id: String, title: &str, journal: &str| {
        if let Some(href) = journal_href(holding_slug, journal) {
            links.push(Row {
                id,
                title: title.to_owned(),
                sub: journal.trim().to_owned(),
                amount: href,
            });
        }
    };
    if let Some(journal) = view.detail.activation_journal_id.as_deref() {
        push(
            "activation".to_owned(),
            "Acquisition journal evidence",
            journal,
        );
    }
    for disposal in &view.disposals {
        if let Some(journal) = disposal.journal_id.as_deref() {
            push(
                format!("disposal-{}", disposal.id),
                "Disposal journal evidence",
                journal,
            );
        }
    }
    for depreciation in &view.depreciations {
        push(
            format!("depreciation-{}", depreciation.id),
            "Journal evidence",
            &depreciation.journal_id,
        );
    }
    links
}

pub fn minor_decimal(minor: i64) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

pub fn financial_setup_blocker(
    prerequisites: &FinancialPrerequisites,
    kind: &str,
) -> Option<String> {
    if !prerequisites.available {
        return Some(
            prerequisites
                .unavailable_reason
                .clone()
                .unwrap_or_else(|| "Posting setup is unavailable right now.".to_owned()),
        );
    }
    let allowed = match kind {
        "charts" => prerequisites.can_create_chart,
        "accounts" => prerequisites.can_create_account,
        "periods" => prerequisites.can_create_period,
        "rates" => prerequisites.can_confirm_rate,
        _ => return Some("That setup is not available.".to_owned()),
    };
    if allowed {
        None
    } else {
        Some(format!(
            "You don't have permission to set up {kind} in this workspace."
        ))
    }
}

pub fn financial_action_label(action: &str) -> &'static str {
    match action {
        "edit" => "Edit draft",
        "cancel" => "Cancel draft",
        "recognize" => "Recognise acquisition",
        "depreciate" => "Post depreciation",
        _ => "Prepare disposal",
    }
}

pub fn financial_decision_label(post: bool) -> &'static str {
    if post {
        "Post disposal"
    } else {
        "Cancel disposal"
    }
}

pub fn financial_setup_label(kind: &str) -> &'static str {
    match kind {
        "charts" => "Create a chart",
        "accounts" => "Add an account",
        "periods" => "Create a period",
        "rates" => "Confirm a rate",
        _ => "Record setup",
    }
}

pub fn financial_open_periods<'a>(periods: &'a [PeriodOption]) -> Vec<&'a PeriodOption> {
    periods
        .iter()
        .filter(|period| period.state == "open")
        .collect()
}

pub fn financial_account_options<'a>(
    accounts: &'a [AccountOption],
    chart_id: &str,
    categories: &[&str],
) -> Vec<&'a AccountOption> {
    let chart_id = chart_id.trim();
    accounts
        .iter()
        .filter(|account| {
            (chart_id.is_empty() || account.chart_id == chart_id)
                && categories.contains(&account.category.as_str())
        })
        .collect()
}

pub fn financial_account_label(account: &AccountOption) -> String {
    join_bits(&[
        &account.code,
        &account.name,
        account.currency.as_deref().unwrap_or(""),
    ])
}

#[allow(clippy::too_many_arguments)]
pub fn financial_asset_input_error(
    asset_number: &str,
    name: &str,
    currency: &str,
    cost: &str,
    residual: &str,
    useful_life: &str,
    in_service_date: &str,
    account_id: &str,
    depreciation_account_id: &str,
    depreciation_expense_account_id: &str,
) -> Option<&'static str> {
    if !(1..=64).contains(&asset_number.trim().chars().count()) {
        Some("Enter an asset number between 1 and 64 characters.")
    } else if !(1..=200).contains(&name.trim().chars().count()) {
        Some("Enter a name between 1 and 200 characters.")
    } else if account_id.trim().is_empty() {
        Some("Choose an acquisition account.")
    } else if depreciation_account_id.trim().is_empty() {
        Some("Choose a depreciation account.")
    } else if depreciation_expense_account_id.trim().is_empty() {
        Some("Choose a depreciation expense account.")
    } else if currency.trim().chars().count() != 3 {
        Some("Enter a three-letter currency code.")
    } else if !valid_money(cost.trim()) || !valid_money(residual.trim()) {
        Some("Enter decimal money amounts.")
    } else if decimal_minor_exact(cost.trim()).is_none()
        || decimal_minor_exact(residual.trim()).is_none()
    {
        Some("Enter cost and residual with at most two decimal places.")
    } else if decimal_minor_exact(cost.trim()).is_some_and(|minor| minor < 0)
        || decimal_minor_exact(residual.trim()).is_some_and(|minor| minor < 0)
    {
        Some("Enter cost and residual of zero or more.")
    } else if decimal_minor_exact(residual.trim()).is_some_and(|residual_minor| {
        decimal_minor_exact(cost.trim()).is_some_and(|cost_minor| residual_minor > cost_minor)
    }) {
        Some("Enter a residual no greater than the cost.")
    } else if useful_life
        .trim()
        .parse::<i64>()
        .map_or(true, |months| !(1..=1200).contains(&months))
    {
        Some("Enter a useful life between 1 and 1200 months.")
    } else if !valid_date(in_service_date.trim()) {
        Some("Enter a valid in-service date.")
    } else {
        None
    }
}

pub fn financial_recognize_input_error(
    view: &FinancialDetailView,
    period_id: &str,
    entry_date: &str,
    offset_account_id: &str,
    evidence_ref: &str,
    dimensions: &BTreeMap<String, String>,
) -> Option<&'static str> {
    if period_id.trim().is_empty() {
        Some("Choose an open period.")
    } else if !valid_date(entry_date.trim()) {
        Some("Enter a valid entry date.")
    } else if offset_account_id.trim().is_empty() {
        Some("Choose an offset account.")
    } else if !(3..=2000).contains(&evidence_ref.trim().chars().count()) {
        Some("Enter evidence between 3 and 2000 characters.")
    } else if view.dimensions.iter().any(|dimension| {
        dimension.required
            && dimensions
                .get(&dimension.code)
                .is_none_or(|value| value.trim().is_empty())
    }) {
        Some("Choose a value for every required dimension.")
    } else if dimensions
        .iter()
        .any(|(key, value)| key.chars().count() > 80 || value.chars().count() > 160)
    {
        Some("Dimension values are too long.")
    } else {
        None
    }
}

pub fn financial_month_ordinal(date: &str) -> Option<i64> {
    if !valid_date(date) {
        return None;
    }
    let year: i64 = date[..4].parse().ok()?;
    let month: i64 = date[5..7].parse().ok()?;
    Some(year * 12 + month - 1)
}

pub fn financial_next_month(view: &FinancialDetailView) -> Option<String> {
    let ordinal =
        financial_month_ordinal(&view.detail.in_service_date)? + view.depreciations.len() as i64;
    let year = ordinal.div_euclid(12);
    let month = ordinal.rem_euclid(12) + 1;
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let last = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    };
    Some(format!("{year:04}-{month:02}-{last:02}"))
}

pub fn financial_depreciate_input_error(
    view: &FinancialDetailView,
    period_id: &str,
    entry_date: &str,
    dimensions: &BTreeMap<String, String>,
) -> Option<&'static str> {
    let sequence_off = financial_month_ordinal(entry_date.trim()).is_some_and(|entry| {
        financial_month_ordinal(&view.detail.in_service_date).is_some_and(|service| {
            entry != service + view.depreciations.len() as i64
                || entry_date.trim() < view.detail.in_service_date.as_str()
        })
    });
    if period_id.trim().is_empty() {
        Some("Choose an open period.")
    } else if !valid_date(entry_date.trim()) {
        Some("Enter a valid entry date.")
    } else if sequence_off {
        Some(
            "Post each in-service calendar month once, in sequence. The next entry month follows the retained depreciation history.",
        )
    } else if view.dimensions.iter().any(|dimension| {
        dimension.required
            && dimensions
                .get(&dimension.code)
                .is_none_or(|value| value.trim().is_empty())
    }) {
        Some("Choose a value for every required dimension.")
    } else if dimensions
        .iter()
        .any(|(key, value)| key.chars().count() > 80 || value.chars().count() > 160)
    {
        Some("Dimension values are too long.")
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
pub fn financial_disposal_input_error(
    period_id: &str,
    entry_date: &str,
    proceeds: &str,
    proceeds_account_id: &str,
    gain_account_id: &str,
    loss_account_id: &str,
    evidence_ref: &str,
) -> Option<&'static str> {
    let proceeds = proceeds.trim();
    if period_id.trim().is_empty() {
        Some("Choose an open period.")
    } else if !valid_date(entry_date.trim()) {
        Some("Enter a valid entry date.")
    } else if !valid_money(proceeds) {
        Some("Enter decimal money amounts.")
    } else if decimal_minor_exact(proceeds).is_none() {
        Some("Enter proceeds with at most two decimal places.")
    } else if decimal_minor_exact(proceeds).is_some_and(|minor| minor < 0) {
        Some("Enter disposal proceeds of zero or more.")
    } else if decimal_minor_exact(proceeds).is_some_and(|minor| minor > 0)
        && proceeds_account_id.trim().is_empty()
    {
        Some("Choose a proceeds account for positive proceeds.")
    } else if gain_account_id.trim().is_empty() {
        Some("Choose a gain account.")
    } else if loss_account_id.trim().is_empty() {
        Some("Choose a loss account.")
    } else if !(3..=2000).contains(&evidence_ref.trim().chars().count()) {
        Some("Enter evidence between 3 and 2000 characters.")
    } else {
        None
    }
}

pub fn financial_chart_input_error(
    name: &str,
    base_currency: &str,
    accounting_basis: &str,
) -> Option<&'static str> {
    if !(1..=160).contains(&name.trim().chars().count()) {
        Some("Enter a chart name between 1 and 160 characters.")
    } else if base_currency.trim().chars().count() != 3 {
        Some("Enter a three-letter currency code.")
    } else if accounting_basis.trim().chars().count() > 40 {
        Some("Enter an accounting basis of at most 40 characters.")
    } else {
        None
    }
}

pub fn financial_account_input_error(
    chart_id: &str,
    code: &str,
    name: &str,
    category: &str,
    currency: &str,
    control_kind: &str,
) -> Option<&'static str> {
    if chart_id.trim().is_empty() {
        Some("Choose a chart.")
    } else if !(1..=40).contains(&code.trim().chars().count()) {
        Some("Enter an account code between 1 and 40 characters.")
    } else if !(1..=160).contains(&name.trim().chars().count()) {
        Some("Enter an account name between 1 and 160 characters.")
    } else if !matches!(
        category,
        "asset" | "liability" | "equity" | "revenue" | "expense" | "other_income" | "other_expense"
    ) {
        Some("Choose an account category.")
    } else if !currency.trim().is_empty() && currency.trim().chars().count() != 3 {
        Some("Enter a three-letter currency code.")
    } else if !matches!(
        control_kind.trim(),
        "none" | "receivable" | "payable" | "bank"
    ) {
        Some("Choose a control role.")
    } else {
        None
    }
}

pub fn financial_period_input_error(
    name: &str,
    start_date: &str,
    end_date: &str,
) -> Option<&'static str> {
    if !(1..=100).contains(&name.trim().chars().count()) {
        Some("Enter a period name between 1 and 100 characters.")
    } else if !valid_date(start_date.trim()) || !valid_date(end_date.trim()) {
        Some("Enter valid period dates.")
    } else if end_date.trim() < start_date.trim() {
        Some("Period end must be on or after its start.")
    } else {
        None
    }
}

pub fn financial_rate_input_error(
    currency: &str,
    effective_date: &str,
    currency_per_usd: &str,
    note: &str,
) -> Option<&'static str> {
    let currency = currency.trim().to_uppercase();
    if currency.chars().count() != 3
        || !currency.bytes().all(|byte| byte.is_ascii_uppercase())
        || currency == "USD"
    {
        Some("Enter a non-USD three-letter currency code.")
    } else if !valid_date(effective_date.trim()) {
        Some("Enter a valid effective date.")
    } else if !valid_rate_quote(currency_per_usd.trim()) {
        Some("Enter a positive decimal rate.")
    } else if note.trim().chars().count() > 500 {
        Some("Enter a note of at most 500 characters.")
    } else {
        None
    }
}

pub fn financial_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-financial-{nonce}"))
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FinancialIntent {
    Edit(FinancialEditRequest),
    Cancel(FinancialDecisionRequest),
    Recognize(FinancialRecognizeRequest),
    Depreciate(FinancialDepreciateRequest),
    Prepare(FinancialDisposalRequest),
}

impl FinancialIntent {
    pub fn action(&self) -> &'static str {
        match self {
            Self::Edit(_) => "edit",
            Self::Cancel(_) => "cancel",
            Self::Recognize(_) => "recognize",
            Self::Depreciate(_) => "depreciate",
            Self::Prepare(_) => "prepare-disposal",
        }
    }

    pub fn expected_version(&self) -> i64 {
        match self {
            Self::Edit(request) => request.expected_version,
            Self::Cancel(request) => request.expected_version,
            Self::Recognize(request) => request.expected_version,
            Self::Depreciate(request) => request.expected_version,
            Self::Prepare(request) => request.expected_version,
        }
    }
}

fn same_fin_fields(a_number: &str, a_name: &str, b_number: &str, b_name: &str) -> bool {
    a_number.trim() == b_number.trim() && a_name.trim() == b_name.trim()
}

pub fn same_financial_intent(held: &FinancialIntent, candidate: &FinancialIntent) -> bool {
    match (held, candidate) {
        (FinancialIntent::Edit(a), FinancialIntent::Edit(b)) => {
            same_fin_fields(&a.asset_number, &a.name, &b.asset_number, &b.name)
                && a.account_id.trim() == b.account_id.trim()
                && a.depreciation_account_id == b.depreciation_account_id
                && a.depreciation_expense_account_id == b.depreciation_expense_account_id
                && a.currency.trim().eq_ignore_ascii_case(b.currency.trim())
                && a.cost.trim() == b.cost.trim()
                && a.residual.trim() == b.residual.trim()
                && a.useful_life_months == b.useful_life_months
                && a.in_service_date.trim() == b.in_service_date.trim()
                && a.expected_version == b.expected_version
                && a.reason.trim() == b.reason.trim()
        }
        (FinancialIntent::Cancel(a), FinancialIntent::Cancel(b)) => {
            a.expected_version == b.expected_version && a.reason.trim() == b.reason.trim()
        }
        (FinancialIntent::Recognize(a), FinancialIntent::Recognize(b)) => {
            a.expected_version == b.expected_version
                && a.period_id.trim() == b.period_id.trim()
                && a.entry_date.trim() == b.entry_date.trim()
                && a.offset_account_id.trim() == b.offset_account_id.trim()
                && a.evidence_ref.trim() == b.evidence_ref.trim()
                && a.dimensions == b.dimensions
        }
        (FinancialIntent::Depreciate(a), FinancialIntent::Depreciate(b)) => {
            a.expected_version == b.expected_version
                && a.period_id.trim() == b.period_id.trim()
                && a.entry_date.trim() == b.entry_date.trim()
                && a.dimensions == b.dimensions
        }
        (FinancialIntent::Prepare(a), FinancialIntent::Prepare(b)) => {
            a.expected_version == b.expected_version
                && a.period_id.trim() == b.period_id.trim()
                && a.entry_date.trim() == b.entry_date.trim()
                && a.proceeds.trim() == b.proceeds.trim()
                && a.proceeds_account_id == b.proceeds_account_id
                && a.gain_account_id.trim() == b.gain_account_id.trim()
                && a.loss_account_id.trim() == b.loss_account_id.trim()
                && a.evidence_ref.trim() == b.evidence_ref.trim()
        }
        _ => false,
    }
}

pub fn same_create_financial(
    held: &FinancialCreateRequest,
    candidate: &FinancialCreateRequest,
) -> bool {
    same_fin_fields(
        &held.asset_number,
        &held.name,
        &candidate.asset_number,
        &candidate.name,
    ) && held.account_id.trim() == candidate.account_id.trim()
        && held.depreciation_account_id == candidate.depreciation_account_id
        && held.depreciation_expense_account_id == candidate.depreciation_expense_account_id
        && held
            .currency
            .trim()
            .eq_ignore_ascii_case(candidate.currency.trim())
        && held.cost.trim() == candidate.cost.trim()
        && held.residual.trim() == candidate.residual.trim()
        && held.useful_life_months == candidate.useful_life_months
        && held.in_service_date.trim() == candidate.in_service_date.trim()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FinancialSetupIntent {
    Chart(FinancialChartRequest),
    Account(FinancialAccountRequest),
    Period(FinancialPeriodRequest),
    Rate(FinancialRateRequest),
}

impl FinancialSetupIntent {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Chart(_) => "charts",
            Self::Account(_) => "accounts",
            Self::Period(_) => "periods",
            Self::Rate(_) => "rates",
        }
    }
}

pub fn same_financial_setup_intent(
    held: &FinancialSetupIntent,
    candidate: &FinancialSetupIntent,
) -> bool {
    match (held, candidate) {
        (FinancialSetupIntent::Chart(a), FinancialSetupIntent::Chart(b)) => {
            a.context_key.trim() == b.context_key.trim()
                && a.name.trim() == b.name.trim()
                && a.base_currency
                    .trim()
                    .eq_ignore_ascii_case(b.base_currency.trim())
                && a.accounting_basis.trim() == b.accounting_basis.trim()
        }
        (FinancialSetupIntent::Account(a), FinancialSetupIntent::Account(b)) => {
            a.context_key.trim() == b.context_key.trim()
                && a.chart_id.trim() == b.chart_id.trim()
                && a.code.trim() == b.code.trim()
                && a.name.trim() == b.name.trim()
                && a.category == b.category
                && a.currency == b.currency
                && a.control_kind.trim() == b.control_kind.trim()
                && a.is_control == b.is_control
        }
        (FinancialSetupIntent::Period(a), FinancialSetupIntent::Period(b)) => {
            a.context_key.trim() == b.context_key.trim()
                && a.name.trim() == b.name.trim()
                && a.start_date.trim() == b.start_date.trim()
                && a.end_date.trim() == b.end_date.trim()
        }
        (FinancialSetupIntent::Rate(a), FinancialSetupIntent::Rate(b)) => {
            a.context_key.trim() == b.context_key.trim()
                && a.currency.trim().eq_ignore_ascii_case(b.currency.trim())
                && a.effective_date.trim() == b.effective_date.trim()
                && a.currency_per_usd.trim() == b.currency_per_usd.trim()
                && a.note.trim() == b.note.trim()
        }
        _ => false,
    }
}

#[component]
fn FinancialCreatePanel(
    port: AssignPort,
    page: FinancialPage,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    FinancialCreate(port.0, page, prefix, on_saved)
}

#[allow(non_snake_case)]
fn FinancialCreate(
    port: Arc<dyn AssetsPort>,
    page: FinancialPage,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let mut chart = use_signal(String::new);
    let mut asset_number = use_signal(String::new);
    let mut name = use_signal(String::new);
    let mut currency = use_signal(String::new);
    let mut cost = use_signal(String::new);
    let mut residual = use_signal(|| "0".to_owned());
    let mut useful = use_signal(String::new);
    let mut in_service = use_signal(String::new);
    let mut account = use_signal(String::new);
    let mut depreciation = use_signal(String::new);
    let mut depreciation_expense = use_signal(String::new);
    let mut intent = use_signal(|| None::<FinancialCreateRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.create_financial(&request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if done.id == format!("asset-{}", held.idempotency_key)
                && done.version == 1
                && done.status == "draft"
                && decimal_minor_exact(held.cost.trim())
                    .zip(decimal_minor_exact(&done.cost))
                    .is_some_and(|(want, got)| want == got) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let chart_now = chart.read().clone();
    let account_now = account.read().clone();
    let cost_options: Vec<AccountOption> =
        financial_account_options(&page.accounts, &chart_now, &["asset"])
            .into_iter()
            .cloned()
            .collect();
    let mut depreciation_options: Vec<AccountOption> =
        financial_account_options(&page.accounts, &chart_now, &["asset"])
            .into_iter()
            .cloned()
            .collect();
    depreciation_options.retain(|option| option.id != account_now);
    let expense_options: Vec<AccountOption> =
        financial_account_options(&page.accounts, &chart_now, &["expense"])
            .into_iter()
            .cloned()
            .collect();
    let number_now = asset_number.read().clone();
    let name_now = name.read().clone();
    let currency_now = currency.read().clone();
    let cost_now = cost.read().clone();
    let residual_now = residual.read().clone();
    let useful_now = useful.read().clone();
    let in_service_now = in_service.read().clone();
    let depreciation_now = depreciation.read().clone();
    let depreciation_expense_now = depreciation_expense.read().clone();
    let validation_now = validation.read().clone();
    let page_for_submit = page.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        chart.set(String::new());
        asset_number.set(String::new());
        name.set(String::new());
        currency.set(String::new());
        cost.set(String::new());
        residual.set("0".to_owned());
        useful.set(String::new());
        in_service.set(String::new());
        account.set(String::new());
        depreciation.set(String::new());
        depreciation_expense.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = financial_create_blocker(&page) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Prepare financial asset",
                h3 { class: "ast-h3", "Prepare financial asset" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    let chart_id = format!("{prefix}-chart");
    let number_id = format!("{prefix}-asset-number");
    let name_id = format!("{prefix}-asset-name");
    let currency_id = format!("{prefix}-currency");
    let cost_id = format!("{prefix}-cost");
    let residual_id = format!("{prefix}-residual");
    let useful_id = format!("{prefix}-useful-life");
    let in_service_id = format!("{prefix}-in-service");
    let account_id = format!("{prefix}-account");
    let depreciation_id = format!("{prefix}-depreciation-account");
    let depreciation_expense_id = format!("{prefix}-depreciation-expense-account");
    rsx! {
        div { class: "ast-assign", aria_label: "Prepare financial asset",
            h3 { class: "ast-h3", "Prepare financial asset" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Financial asset prepared" }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}). Reload to review the prepared draft." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload financial assets"
                    }
                }
            } else {
                p { class: "ast-muted", "Preparing creates an unrecognised draft. A different authorised Finance approver must recognise it before it can be linked or placed. Your permission is checked again when it is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{financial_error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh financial assets"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{chart_id}",
                    "Chart"
                    select {
                        id: "{chart_id}",
                        class: "ast-input",
                        value: "{chart_now}",
                        onchange: move |event| {
                            chart.set(event.value());
                            account.set(String::new());
                            depreciation.set(String::new());
                            depreciation_expense.set(String::new());
                        },
                        option { value: "", "Choose a chart" }
                        for option in page.prerequisites.charts.clone() {
                            option { key: "{option.id}", value: "{option.id}", "{join_bits(&[&option.name, &option.base_currency])}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{number_id}",
                    "Asset number"
                    input {
                        id: "{number_id}",
                        class: "ast-input",
                        value: "{number_now}",
                        oninput: move |event| asset_number.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{name_id}",
                    "Name"
                    input {
                        id: "{name_id}",
                        class: "ast-input",
                        value: "{name_now}",
                        oninput: move |event| name.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{currency_id}",
                    "Currency"
                    input {
                        id: "{currency_id}",
                        class: "ast-input",
                        maxlength: "3",
                        value: "{currency_now}",
                        oninput: move |event| currency.set(event.value().to_uppercase()),
                    }
                }
                label { class: "ast-form-label", r#for: "{cost_id}",
                    "Cost"
                    input {
                        id: "{cost_id}",
                        class: "ast-input",
                        value: "{cost_now}",
                        oninput: move |event| cost.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{residual_id}",
                    "Residual value"
                    input {
                        id: "{residual_id}",
                        class: "ast-input",
                        value: "{residual_now}",
                        oninput: move |event| residual.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{useful_id}",
                    "Useful life (months)"
                    input {
                        id: "{useful_id}",
                        class: "ast-input",
                        maxlength: "4",
                        value: "{useful_now}",
                        oninput: move |event| useful.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{in_service_id}",
                    "In-service date"
                    input {
                        id: "{in_service_id}",
                        class: "ast-input",
                        r#type: "date",
                        value: "{in_service_now}",
                        oninput: move |event| in_service.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{account_id}",
                    "Acquisition account"
                    select {
                        id: "{account_id}",
                        class: "ast-input",
                        value: "{account_now}",
                        onchange: move |event| account.set(event.value()),
                        option { value: "", "Choose an account" }
                        for option in cost_options.clone() {
                            option { key: "{option.id}", value: "{option.id}", "{financial_account_label(&option)}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{depreciation_id}",
                    "Accumulated depreciation account"
                    select {
                        id: "{depreciation_id}",
                        class: "ast-input",
                        value: "{depreciation_now}",
                        onchange: move |event| depreciation.set(event.value()),
                        option { value: "", "Choose an account" }
                        for option in depreciation_options.clone() {
                            option { key: "{option.id}", value: "{option.id}", "{financial_account_label(&option)}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{depreciation_expense_id}",
                    "Depreciation expense account"
                    select {
                        id: "{depreciation_expense_id}",
                        class: "ast-input",
                        value: "{depreciation_expense_now}",
                        onchange: move |event| depreciation_expense.set(event.value()),
                        option { value: "", "Choose an account" }
                        for option in expense_options.clone() {
                            option { key: "{option.id}", value: "{option.id}", "{financial_account_label(&option)}" }
                        }
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let number_text = asset_number.read().clone();
                        let name_text = name.read().clone();
                        let currency_text = currency.read().clone();
                        let cost_text = cost.read().clone();
                        let residual_text = residual.read().clone();
                        let useful_text = useful.read().clone();
                        let in_service_text = in_service.read().clone();
                        let account_text = account.read().clone();
                        let depreciation_text = depreciation.read().clone();
                        let expense_text = depreciation_expense.read().clone();
                        match financial_asset_input_error(&number_text, &name_text, &currency_text, &cost_text, &residual_text, &useful_text, &in_service_text, &account_text, &depreciation_text, &expense_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                let candidate = FinancialCreateRequest {
                                    asset_number: number_text.trim().to_owned(),
                                    name: name_text.trim().to_owned(),
                                    account_id: account_text.trim().to_owned(),
                                    depreciation_account_id: Some(depreciation_text.trim().to_owned()),
                                    depreciation_expense_account_id: Some(expense_text.trim().to_owned()),
                                    currency: currency_text.trim().to_uppercase(),
                                    cost: cost_text.trim().to_owned(),
                                    residual: residual_text.trim().to_owned(),
                                    useful_life_months: useful_text.trim().parse().unwrap_or(0),
                                    in_service_date: in_service_text.trim().to_owned(),
                                    idempotency_key: String::new(),
                                };
                                let _ = &page_for_submit;
                                if let Some(held) = intent.read().clone() {
                                    if same_create_financial(&held, &candidate) {
                                        validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    } else {
                                        validation.set(Some(
                                            "Retry the submitted preparation first, or refresh financial assets to start again.".to_owned(),
                                        ));
                                    }
                                } else {
                                    match financial_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            intent.set(Some(FinancialCreateRequest {
                                                idempotency_key: key,
                                                ..candidate
                                            }));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh financial assets and try again.".to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Prepare asset" }
                }
            }
        }
    }
}

#[derive(Clone)]
enum FinancialSetupDone {
    Chart(crate::port::FinancialChartOutcome),
    Account(crate::port::FinancialAccountOutcome),
    Period(crate::port::FinancialPeriodOutcome),
    Rate(crate::port::FinancialRateOutcome),
}

impl FinancialSetupDone {
    fn id(&self) -> &str {
        match self {
            Self::Chart(done) => &done.id,
            Self::Account(done) => &done.id,
            Self::Period(done) => &done.id,
            Self::Rate(done) => &done.id,
        }
    }
}

#[component]
fn FinancialSetupPanel(
    port: AssignPort,
    prerequisites: FinancialPrerequisites,
    on_saved: Callback<()>,
) -> Element {
    FinancialSetup(port.0, prerequisites, on_saved)
}

#[allow(non_snake_case)]
fn FinancialSetup(
    port: Arc<dyn AssetsPort>,
    prerequisites: FinancialPrerequisites,
    on_saved: Callback<()>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let allowed_kinds: Vec<&'static str> = ["charts", "accounts", "periods", "rates"]
        .into_iter()
        .filter(|kind| financial_setup_blocker(&prerequisites, kind).is_none())
        .collect();
    let first_kind = allowed_kinds.first().copied().unwrap_or("").to_owned();
    let mut kind = use_signal(|| first_kind);
    let mut name = use_signal(String::new);
    let mut base_currency = use_signal(String::new);
    let mut basis = use_signal(|| "IFRS".to_owned());
    let mut chart_id = use_signal(String::new);
    let mut code = use_signal(String::new);
    let mut category = use_signal(String::new);
    let mut currency = use_signal(String::new);
    let mut control = use_signal(String::new);
    let mut start_date = use_signal(String::new);
    let mut end_date = use_signal(String::new);
    let mut rate_currency = use_signal(String::new);
    let mut effective_date = use_signal(String::new);
    let mut quote = use_signal(String::new);
    let mut note = use_signal(String::new);
    let mut intent = use_signal(|| None::<FinancialSetupIntent>);
    let mut validation = use_signal(|| None::<String>);
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            match intent.read().clone() {
                Some(FinancialSetupIntent::Chart(request)) => p
                    .create_financial_chart(&request)
                    .await
                    .map(|done| Some(FinancialSetupDone::Chart(done))),
                Some(FinancialSetupIntent::Account(request)) => p
                    .create_financial_account(&request)
                    .await
                    .map(|done| Some(FinancialSetupDone::Account(done))),
                Some(FinancialSetupIntent::Period(request)) => p
                    .create_financial_period(&request)
                    .await
                    .map(|done| Some(FinancialSetupDone::Period(done))),
                Some(FinancialSetupIntent::Rate(request)) => p
                    .confirm_financial_rate(&request)
                    .await
                    .map(|done| Some(FinancialSetupDone::Rate(done))),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if done.id()
                == match &held {
                    FinancialSetupIntent::Chart(request) => {
                        format!("chart-{}", request.idempotency_key)
                    }
                    FinancialSetupIntent::Account(request) => {
                        format!("acct-{}", request.idempotency_key)
                    }
                    FinancialSetupIntent::Period(request) => {
                        format!("period-{}", request.idempotency_key)
                    }
                    FinancialSetupIntent::Rate(_) => done.id().to_owned(),
                } =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let kind_now = kind.read().clone();
    let name_now = name.read().clone();
    let base_now = base_currency.read().clone();
    let basis_now = basis.read().clone();
    let chart_now = chart_id.read().clone();
    let code_now = code.read().clone();
    let category_now = category.read().clone();
    let currency_now = currency.read().clone();
    let control_now = control.read().clone();
    let start_now = start_date.read().clone();
    let end_now = end_date.read().clone();
    let rate_currency_now = rate_currency.read().clone();
    let effective_now = effective_date.read().clone();
    let quote_now = quote.read().clone();
    let note_now = note.read().clone();
    let validation_now = validation.read().clone();
    let prerequisites_for_submit = prerequisites.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        name.set(String::new());
        base_currency.set(String::new());
        basis.set("IFRS".to_owned());
        chart_id.set(String::new());
        code.set(String::new());
        category.set(String::new());
        currency.set(String::new());
        control.set(String::new());
        start_date.set(String::new());
        end_date.set(String::new());
        rate_currency.set(String::new());
        effective_date.set(String::new());
        quote.set(String::new());
        note.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if allowed_kinds.is_empty() {
        let blocker = financial_setup_blocker(&prerequisites, "charts")
            .unwrap_or_else(|| "Posting setup is unavailable right now.".to_owned());
        return rsx! {
            div { class: "ast-assign", aria_label: "Posting setup",
                h3 { class: "ast-h3", "Posting setup" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Posting setup",
            h3 { class: "ast-h3", "Posting setup" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Setup recorded" }
                    p { class: "ast-muted", "Saved reference {done.id()}. Reload to review the updated posting setup." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload financial assets"
                    }
                }
            } else {
                p { class: "ast-muted", "Charts, accounts, periods and manual rates are reviewed posting references. Your permission is checked again when the setup is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{financial_error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh financial assets"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-fin-setup-kind",
                    "Setup"
                    select {
                        id: "ast-fin-setup-kind",
                        class: "ast-input",
                        value: "{kind_now}",
                        onchange: move |event| kind.set(event.value()),
                        for name in allowed_kinds.clone() {
                            option { key: "{name}", value: "{name}", "{financial_setup_label(name)}" }
                        }
                    }
                }
                if kind_now == "charts" {
                    label { class: "ast-form-label", r#for: "ast-fin-chart-name",
                        "Chart name"
                        input {
                            id: "ast-fin-chart-name",
                            class: "ast-input",
                            maxlength: "160",
                            value: "{name_now}",
                            oninput: move |event| name.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-chart-currency",
                        "Base currency"
                        input {
                            id: "ast-fin-chart-currency",
                            class: "ast-input",
                            maxlength: "3",
                            value: "{base_now}",
                            oninput: move |event| base_currency.set(event.value().to_uppercase()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-chart-basis",
                        "Accounting basis"
                        input {
                            id: "ast-fin-chart-basis",
                            class: "ast-input",
                            maxlength: "40",
                            value: "{basis_now}",
                            oninput: move |event| basis.set(event.value()),
                        }
                    }
                }
                if kind_now == "accounts" {
                    label { class: "ast-form-label", r#for: "ast-fin-account-chart",
                        "Chart"
                        select {
                            id: "ast-fin-account-chart",
                            class: "ast-input",
                            value: "{chart_now}",
                            onchange: move |event| chart_id.set(event.value()),
                            option { value: "", "Choose a chart" }
                            for option in prerequisites.charts.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{join_bits(&[&option.name, &option.base_currency])}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-account-code",
                        "Account code"
                        input {
                            id: "ast-fin-account-code",
                            class: "ast-input",
                            maxlength: "40",
                            value: "{code_now}",
                            oninput: move |event| code.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-account-name",
                        "Account name"
                        input {
                            id: "ast-fin-account-name",
                            class: "ast-input",
                            maxlength: "160",
                            value: "{name_now}",
                            oninput: move |event| name.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-account-category",
                        "Category"
                        select {
                            id: "ast-fin-account-category",
                            class: "ast-input",
                            value: "{category_now}",
                            onchange: move |event| category.set(event.value()),
                            option { value: "", "Choose a category" }
                            option { value: "asset", "Asset" }
                            option { value: "liability", "Liability" }
                            option { value: "equity", "Equity" }
                            option { value: "revenue", "Revenue" }
                            option { value: "expense", "Expense" }
                            option { value: "other_income", "Other income" }
                            option { value: "other_expense", "Other expense" }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-account-currency",
                        "Account currency (optional)"
                        input {
                            id: "ast-fin-account-currency",
                            class: "ast-input",
                            maxlength: "3",
                            value: "{currency_now}",
                            oninput: move |event| currency.set(event.value().to_uppercase()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-account-control",
                        "Control role"
                        select {
                            id: "ast-fin-account-control",
                            class: "ast-input",
                            value: "{control_now}",
                            onchange: move |event| control.set(event.value()),
                            option { value: "", "Choose a control role" }
                            option { value: "none", "None" }
                            option { value: "receivable", "Receivable" }
                            option { value: "payable", "Payable" }
                            option { value: "bank", "Bank" }
                        }
                    }
                }
                if kind_now == "periods" {
                    label { class: "ast-form-label", r#for: "ast-fin-period-name",
                        "Period name"
                        input {
                            id: "ast-fin-period-name",
                            class: "ast-input",
                            maxlength: "100",
                            value: "{name_now}",
                            oninput: move |event| name.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-period-start",
                        "Start date"
                        input {
                            id: "ast-fin-period-start",
                            class: "ast-input",
                            r#type: "date",
                            value: "{start_now}",
                            oninput: move |event| start_date.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-period-end",
                        "End date"
                        input {
                            id: "ast-fin-period-end",
                            class: "ast-input",
                            r#type: "date",
                            value: "{end_now}",
                            oninput: move |event| end_date.set(event.value()),
                        }
                    }
                }
                if kind_now == "rates" {
                    label { class: "ast-form-label", r#for: "ast-fin-rate-currency",
                        "Currency (not USD)"
                        input {
                            id: "ast-fin-rate-currency",
                            class: "ast-input",
                            maxlength: "3",
                            value: "{rate_currency_now}",
                            oninput: move |event| rate_currency.set(event.value().to_uppercase()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-rate-date",
                        "Effective date"
                        input {
                            id: "ast-fin-rate-date",
                            class: "ast-input",
                            r#type: "date",
                            value: "{effective_now}",
                            oninput: move |event| effective_date.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-rate-quote",
                        "Amount per 1 USD"
                        input {
                            id: "ast-fin-rate-quote",
                            class: "ast-input",
                            maxlength: "39",
                            value: "{quote_now}",
                            oninput: move |event| quote.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-rate-note",
                        "Note (optional)"
                        input {
                            id: "ast-fin-rate-note",
                            class: "ast-input",
                            maxlength: "500",
                            value: "{note_now}",
                            oninput: move |event| note.set(event.value()),
                        }
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let context_key = prerequisites_for_submit.context_key.clone().unwrap_or_default();
                        let kind_text = kind.read().clone();
                        let candidate = if context_key.trim().is_empty() {
                            validation.set(Some(
                                "Review current posting references, then try again.".to_owned(),
                            ));
                            None
                        } else {
                            match kind_text.as_str() {
                                "charts" => {
                                    let name_text = name.read().clone();
                                    let base_text = base_currency.read().clone();
                                    let basis_text = basis.read().clone();
                                    match financial_chart_input_error(&name_text, &base_text, &basis_text) {
                                        Some(message) => {
                                            validation.set(Some(message.to_owned()));
                                            None
                                        }
                                        None => Some(FinancialSetupIntent::Chart(FinancialChartRequest {
                                            context_key: context_key.clone(),
                                            name: name_text.trim().to_owned(),
                                            base_currency: base_text.trim().to_uppercase(),
                                            accounting_basis: basis_text.trim().to_owned(),
                                            idempotency_key: String::new(),
                                        })),
                                    }
                                }
                                "accounts" => {
                                    let chart_text = chart_id.read().clone();
                                    let code_text = code.read().clone();
                                    let name_text = name.read().clone();
                                    let category_text = category.read().clone();
                                    let currency_text = currency.read().clone();
                                    let control_text = control.read().clone();
                                    match financial_account_input_error(&chart_text, &code_text, &name_text, &category_text, &currency_text, &control_text) {
                                        Some(message) => {
                                            validation.set(Some(message.to_owned()));
                                            None
                                        }
                                        None => Some(FinancialSetupIntent::Account(FinancialAccountRequest {
                                            context_key: context_key.clone(),
                                            chart_id: chart_text.trim().to_owned(),
                                            code: code_text.trim().to_owned(),
                                            name: name_text.trim().to_owned(),
                                            category: category_text.trim().to_owned(),
                                            currency: (!currency_text.trim().is_empty()).then_some(currency_text.trim().to_uppercase()),
                                            control_kind: control_text.trim().to_owned(),
                                            is_control: control_text.trim() != "none",
                                            idempotency_key: String::new(),
                                        })),
                                    }
                                }
                                "periods" => {
                                    let name_text = name.read().clone();
                                    let start_text = start_date.read().clone();
                                    let end_text = end_date.read().clone();
                                    match financial_period_input_error(&name_text, &start_text, &end_text) {
                                        Some(message) => {
                                            validation.set(Some(message.to_owned()));
                                            None
                                        }
                                        None => Some(FinancialSetupIntent::Period(FinancialPeriodRequest {
                                            context_key: context_key.clone(),
                                            name: name_text.trim().to_owned(),
                                            start_date: start_text.trim().to_owned(),
                                            end_date: end_text.trim().to_owned(),
                                            idempotency_key: String::new(),
                                        })),
                                    }
                                }
                                "rates" => {
                                    let currency_text = rate_currency.read().clone();
                                    let effective_text = effective_date.read().clone();
                                    let quote_text = quote.read().clone();
                                    let note_text = note.read().clone();
                                    match financial_rate_input_error(&currency_text, &effective_text, &quote_text, &note_text) {
                                        Some(message) => {
                                            validation.set(Some(message.to_owned()));
                                            None
                                        }
                                        None => Some(FinancialSetupIntent::Rate(FinancialRateRequest {
                                            context_key: context_key.clone(),
                                            currency: currency_text.trim().to_uppercase(),
                                            effective_date: effective_text.trim().to_owned(),
                                            currency_per_usd: quote_text.trim().to_owned(),
                                            note: note_text.trim().to_owned(),
                                            idempotency_key: String::new(),
                                        })),
                                    }
                                }
                                _ => {
                                    validation.set(Some("Choose a setup.".to_owned()));
                                    None
                                }
                            }
                        };
                        if let Some(candidate) = candidate {
                            if let Some(held) = intent.read().clone() {
                                if same_financial_setup_intent(&held, &candidate) {
                                    validation.set(None);
                                    let mut s = submit;
                                    s.restart();
                                } else {
                                    validation.set(Some(
                                        "Retry the submitted setup first, or refresh financial assets to start again.".to_owned(),
                                    ));
                                }
                            } else {
                                match financial_key() {
                                    Some(key) => {
                                        validation.set(None);
                                        let held = match candidate {
                                            FinancialSetupIntent::Chart(mut request) => {
                                                request.idempotency_key = key;
                                                FinancialSetupIntent::Chart(request)
                                            }
                                            FinancialSetupIntent::Account(mut request) => {
                                                request.idempotency_key = key;
                                                FinancialSetupIntent::Account(request)
                                            }
                                            FinancialSetupIntent::Period(mut request) => {
                                                request.idempotency_key = key;
                                                FinancialSetupIntent::Period(request)
                                        }
                                            FinancialSetupIntent::Rate(mut request) => {
                                                request.idempotency_key = key;
                                                FinancialSetupIntent::Rate(request)
                                            }
                                        };
                                        intent.set(Some(held));
                                        let mut s = submit;
                                        s.restart();
                                        s.clear();
                                    }
                                    None => validation.set(Some(
                                        "This action could not be prepared securely. Refresh financial assets and try again.".to_owned(),
                                    )),
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Record setup" }
                }
            }
        }
    }
}

#[derive(Clone)]
enum FinancialDone {
    Asset(FinancialAssetOutcome),
    Cancel(FinancialCancelOutcome),
    Recognize(FinancialRecognizeOutcome),
    Depreciate(FinancialDepreciateOutcome),
    Prepare(FinancialPrepareOutcome),
}

fn financial_done_matches(done: &FinancialDone, held: &FinancialIntent, asset_id: &str) -> bool {
    match (done, held) {
        (FinancialDone::Asset(outcome), FinancialIntent::Edit(request)) => {
            outcome.id == asset_id
                && outcome.status == "draft"
                && request.expected_version.checked_add(1) == Some(outcome.version)
        }
        (FinancialDone::Cancel(outcome), FinancialIntent::Cancel(request)) => {
            outcome.id == asset_id
                && outcome.status == "retired"
                && request.expected_version.checked_add(1) == Some(outcome.version)
        }
        (FinancialDone::Recognize(outcome), FinancialIntent::Recognize(request)) => {
            outcome.id == asset_id
                && outcome.status == "in_service"
                && request.expected_version.checked_add(1) == Some(outcome.version)
                && !outcome.journal_id.trim().is_empty()
        }
        (FinancialDone::Depreciate(outcome), FinancialIntent::Depreciate(request)) => {
            outcome.id == asset_id
                && outcome.status == "posted"
                && request.expected_version.checked_add(1) == Some(outcome.version)
                && !outcome.journal_id.trim().is_empty()
                && decimal_minor_exact(&outcome.amount).is_some_and(|minor| minor > 0)
        }
        (FinancialDone::Prepare(outcome), FinancialIntent::Prepare(_)) => {
            outcome.asset_id == asset_id && outcome.status == "draft" && outcome.version == 1
        }
        _ => false,
    }
}

impl FinancialDone {
    fn id(&self) -> &str {
        match self {
            Self::Asset(done) => &done.id,
            Self::Cancel(done) => &done.id,
            Self::Recognize(done) => &done.id,
            Self::Depreciate(done) => &done.id,
            Self::Prepare(done) => &done.id,
        }
    }

    fn version(&self) -> i64 {
        match self {
            Self::Asset(done) => done.version,
            Self::Cancel(done) => done.version,
            Self::Recognize(done) => done.version,
            Self::Depreciate(done) => done.version,
            Self::Prepare(done) => done.version,
        }
    }

    fn status(&self) -> &str {
        match self {
            Self::Asset(done) => &done.status,
            Self::Cancel(done) => &done.status,
            Self::Recognize(done) => &done.status,
            Self::Depreciate(done) => &done.status,
            Self::Prepare(done) => &done.status,
        }
    }
}

#[component]
fn FinancialDetailPanel(
    port: AssignPort,
    view: FinancialDetailView,
    on_saved: Callback<()>,
) -> Element {
    FinancialDetailActions(port.0, view, on_saved)
}

#[allow(non_snake_case)]
fn FinancialDetailActions(
    port: Arc<dyn AssetsPort>,
    view: FinancialDetailView,
    on_saved: Callback<()>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let allowed: Vec<&'static str> = ["edit", "cancel", "recognize", "depreciate", "prepare-disposal"]
        .into_iter()
        .filter(|action| financial_action_blocker(&view, action).is_none())
        .collect();
    let first_action = allowed.first().copied().unwrap_or("").to_owned();
    let mut action = use_signal(|| first_action);
    let edit_number = view.detail.asset_number.clone();
    let mut asset_number = use_signal(|| edit_number);
    let edit_name = view.detail.name.clone();
    let mut name = use_signal(|| edit_name);
    let edit_currency = view.detail.currency.clone();
    let mut currency = use_signal(|| edit_currency);
    let edit_cost = minor_decimal(view.detail.cost_minor);
    let mut cost = use_signal(|| edit_cost);
    let edit_residual = minor_decimal(view.detail.residual_minor);
    let mut residual = use_signal(|| edit_residual);
    let edit_useful = view.detail.useful_life_months.to_string();
    let mut useful = use_signal(|| edit_useful);
    let edit_in_service = view.detail.in_service_date.clone();
    let mut in_service = use_signal(|| edit_in_service);
    let edit_account = view.detail.account_id.clone();
    let mut account = use_signal(|| edit_account);
    let edit_depreciation = view
        .detail
        .depreciation_account_id
        .clone()
        .unwrap_or_default();
    let mut depreciation = use_signal(|| edit_depreciation);
    let edit_expense = view
        .detail
        .depreciation_expense_account_id
        .clone()
        .unwrap_or_default();
    let mut depreciation_expense = use_signal(|| edit_expense);
    let mut period = use_signal(String::new);
    let mut entry_date = use_signal(String::new);
    let mut offset = use_signal(String::new);
    let mut evidence = use_signal(String::new);
    let mut proceeds = use_signal(|| "0".to_owned());
    let mut proceeds_account = use_signal(String::new);
    let mut gain = use_signal(String::new);
    let mut loss = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut dimension_values = use_signal(HashMap::<String, String>::new);
    let mut intent = use_signal(|| None::<FinancialIntent>);
    let mut validation = use_signal(|| None::<String>);
    let submit_id = view.detail.id.clone();
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(FinancialIntent::Edit(request)) => p
                    .edit_financial(&submit_id, &request)
                    .await
                    .map(|done| Some(FinancialDone::Asset(done))),
                Some(FinancialIntent::Cancel(request)) => p
                    .cancel_financial(&submit_id, &request)
                    .await
                    .map(|done| Some(FinancialDone::Cancel(done))),
                Some(FinancialIntent::Recognize(request)) => p
                    .recognize_financial(&submit_id, &request)
                    .await
                    .map(|done| Some(FinancialDone::Recognize(done))),
                Some(FinancialIntent::Depreciate(request)) => p
                    .depreciate_financial(&submit_id, &request)
                    .await
                    .map(|done| Some(FinancialDone::Depreciate(done))),
                Some(FinancialIntent::Prepare(request)) => p
                    .prepare_financial_disposal(&submit_id, &request)
                    .await
                    .map(|done| Some(FinancialDone::Prepare(done))),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if financial_done_matches(&done, &held, &view.detail.id) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let action_now = action.read().clone();
    let number_now = asset_number.read().clone();
    let name_now = name.read().clone();
    let currency_now = currency.read().clone();
    let cost_now = cost.read().clone();
    let residual_now = residual.read().clone();
    let useful_now = useful.read().clone();
    let in_service_now = in_service.read().clone();
    let account_now = account.read().clone();
    let depreciation_now = depreciation.read().clone();
    let depreciation_expense_now = depreciation_expense.read().clone();
    let period_now = period.read().clone();
    let entry_now = entry_date.read().clone();
    let offset_now = offset.read().clone();
    let evidence_now = evidence.read().clone();
    let proceeds_now = proceeds.read().clone();
    let proceeds_account_now = proceeds_account.read().clone();
    let gain_now = gain.read().clone();
    let loss_now = loss.read().clone();
    let reason_now = reason.read().clone();
    let dimensions_now = dimension_values.read().clone();
    let validation_now = validation.read().clone();
    let depreciate_preview = financial_next_month(&view).map(|next| {
        format!(
            "Next in sequence: {next} \u{2014} month {} of {}.",
            view.depreciations.len() + 1,
            view.detail.useful_life_months
        )
    });
    let depreciate_receipt = match &receipt {
        Some(FinancialDone::Depreciate(outcome)) => Some(format!(
            "Depreciation posted {} \u{2014} journal {}. Reload to review the updated record.",
            decimal_minor_exact(&outcome.amount)
                .map(|minor| money(minor, &view.detail.currency))
                .unwrap_or_else(|| outcome.amount.clone()),
            outcome.journal_id
        )),
        _ => None,
    };
    let open_periods: Vec<PeriodOption> = financial_open_periods(&view.periods)
        .into_iter()
        .cloned()
        .collect();
    let cost_options: Vec<AccountOption> =
        financial_account_options(&view.accounts, &view.detail.chart_id, &["asset"])
            .into_iter()
            .cloned()
            .collect();
    let mut depreciation_options: Vec<AccountOption> =
        financial_account_options(&view.accounts, &view.detail.chart_id, &["asset"])
            .into_iter()
            .cloned()
            .collect();
    depreciation_options.retain(|option| option.id != account_now);
    let expense_options: Vec<AccountOption> =
        financial_account_options(&view.accounts, &view.detail.chart_id, &["expense"])
            .into_iter()
            .cloned()
            .collect();
    let mut offset_options: Vec<AccountOption> = financial_account_options(
        &view.accounts,
        &view.detail.chart_id,
        &[
            "asset",
            "liability",
            "equity",
            "revenue",
            "expense",
            "other_income",
            "other_expense",
        ],
    )
    .into_iter()
    .cloned()
    .collect();
    offset_options.retain(|option| {
        option.id != view.detail.account_id
            && Some(&option.id) != view.detail.depreciation_account_id.as_ref()
            && Some(&option.id) != view.detail.depreciation_expense_account_id.as_ref()
    });
    let gain_options: Vec<AccountOption> = financial_account_options(
        &view.accounts,
        &view.detail.chart_id,
        &["revenue", "other_income"],
    )
    .into_iter()
    .cloned()
    .collect();
    let loss_options: Vec<AccountOption> = financial_account_options(
        &view.accounts,
        &view.detail.chart_id,
        &["expense", "other_expense"],
    )
    .into_iter()
    .cloned()
    .collect();
    let view_for_submit = view.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        reason.set(String::new());
        evidence.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if allowed.is_empty() {
        let blocker = financial_action_blocker(&view, "edit")
            .unwrap_or_else(|| "That action is not available for this financial asset.".to_owned());
        return rsx! {
            div { class: "ast-assign", aria_label: "Financial asset actions",
                h3 { class: "ast-h3", "Financial asset actions" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Financial asset actions",
            h3 { class: "ast-h3", "Financial asset actions" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Financial asset updated" }
                    p { class: "ast-muted", "Asset {done.id()} is now version {done.version()} ({done.status()}). Reload to review the updated record." }
                    if let Some(text) = &depreciate_receipt {
                        p { class: "ast-muted", role: "status", "{text}" }
                    }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Recognition and disposal posting require a different authorised reviewer. Your permission is checked again when the action is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{financial_error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh record"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-fin-action",
                    "Action"
                    select {
                        id: "ast-fin-action",
                        class: "ast-input",
                        value: "{action_now}",
                        onchange: move |event| action.set(event.value()),
                        for name in allowed.clone() {
                            option { key: "{name}", value: "{name}", "{financial_action_label(name)}" }
                        }
                    }
                }
                if action_now == "edit" {
                    label { class: "ast-form-label", r#for: "ast-fin-edit-number",
                        "Asset number"
                        input {
                            id: "ast-fin-edit-number",
                            class: "ast-input",
                            value: "{number_now}",
                            oninput: move |event| asset_number.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-edit-name",
                        "Name"
                        input {
                            id: "ast-fin-edit-name",
                            class: "ast-input",
                            value: "{name_now}",
                            oninput: move |event| name.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-edit-currency",
                        "Currency"
                        input {
                            id: "ast-fin-edit-currency",
                            class: "ast-input",
                            maxlength: "3",
                            value: "{currency_now}",
                            oninput: move |event| currency.set(event.value().to_uppercase()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-edit-cost",
                        "Cost"
                        input {
                            id: "ast-fin-edit-cost",
                            class: "ast-input",
                            value: "{cost_now}",
                            oninput: move |event| cost.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-edit-residual",
                        "Residual value"
                        input {
                            id: "ast-fin-edit-residual",
                            class: "ast-input",
                            value: "{residual_now}",
                            oninput: move |event| residual.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-edit-useful",
                        "Useful life (months)"
                        input {
                            id: "ast-fin-edit-useful",
                            class: "ast-input",
                            maxlength: "4",
                            value: "{useful_now}",
                            oninput: move |event| useful.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-edit-in-service",
                        "In-service date"
                        input {
                            id: "ast-fin-edit-in-service",
                            class: "ast-input",
                            r#type: "date",
                            value: "{in_service_now}",
                            oninput: move |event| in_service.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-edit-account",
                        "Acquisition account"
                        select {
                            id: "ast-fin-edit-account",
                            class: "ast-input",
                            value: "{account_now}",
                            onchange: move |event| account.set(event.value()),
                            option { value: "", "Choose an account" }
                            for option in cost_options.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{financial_account_label(&option)}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-edit-depreciation",
                        "Accumulated depreciation account"
                        select {
                            id: "ast-fin-edit-depreciation",
                            class: "ast-input",
                            value: "{depreciation_now}",
                            onchange: move |event| depreciation.set(event.value()),
                            option { value: "", "Choose an account" }
                            for option in depreciation_options.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{financial_account_label(&option)}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-edit-expense",
                        "Depreciation expense account"
                        select {
                            id: "ast-fin-edit-expense",
                            class: "ast-input",
                            value: "{depreciation_expense_now}",
                            onchange: move |event| depreciation_expense.set(event.value()),
                            option { value: "", "Choose an account" }
                            for option in expense_options.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{financial_account_label(&option)}" }
                            }
                        }
                    }
                }
                if action_now == "recognize" || action_now == "depreciate" || action_now == "prepare-disposal" {
                    label { class: "ast-form-label", r#for: "ast-fin-period",
                        "Open period"
                        select {
                            id: "ast-fin-period",
                            class: "ast-input",
                            value: "{period_now}",
                            onchange: move |event| period.set(event.value()),
                            option { value: "", "Choose a period" }
                            for option in open_periods.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{join_bits(&[&option.name, &option.start_date, &option.end_date])}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-entry-date",
                        "Entry date"
                        input {
                            id: "ast-fin-entry-date",
                            class: "ast-input",
                            r#type: "date",
                            value: "{entry_now}",
                            oninput: move |event| entry_date.set(event.value()),
                        }
                    }
                }
                if action_now == "depreciate" {
                    if let Some(text) = &depreciate_preview {
                        p { class: "ast-muted", role: "status", "{text}" }
                    }
                }
                if action_now == "recognize" || action_now == "depreciate" {
                    if action_now == "recognize" {
                    label { class: "ast-form-label", r#for: "ast-fin-offset",
                        "Offset account"
                        select {
                            id: "ast-fin-offset",
                            class: "ast-input",
                            value: "{offset_now}",
                            onchange: move |event| offset.set(event.value()),
                            option { value: "", "Choose an account" }
                            for option in offset_options.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{financial_account_label(&option)}" }
                            }
                        }
                    }
                    }
                    for dimension in view.dimensions.clone() {
                        label { class: "ast-form-label", r#for: "ast-fin-dimension-{dimension.code}",
                            "{dimension.name}"
                            select {
                                id: "ast-fin-dimension-{dimension.code}",
                                class: "ast-input",
                                value: "{dimensions_now.get(&dimension.code).cloned().unwrap_or_default()}",
                                onchange: move |event| {
                                    let mut next = dimension_values.read().clone();
                                    next.insert(dimension.code.clone(), event.value());
                                    dimension_values.set(next);
                                },
                                option { value: "", "Choose a value" }
                                for value in view.dimension_values.clone() {
                                    if value.dimension_id == dimension.id {
                                        option { key: "{value.dimension_id}-{value.code}", value: "{value.code}", "{join_bits(&[&value.code, &value.name])}" }
                                    }
                                }
                            }
                        }
                    }
                }
                if action_now == "prepare-disposal" {
                    label { class: "ast-form-label", r#for: "ast-fin-proceeds",
                        "Proceeds"
                        input {
                            id: "ast-fin-proceeds",
                            class: "ast-input",
                            value: "{proceeds_now}",
                            oninput: move |event| proceeds.set(event.value()),
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-proceeds-account",
                        "Proceeds account (required for positive proceeds)"
                        select {
                            id: "ast-fin-proceeds-account",
                            class: "ast-input",
                            value: "{proceeds_account_now}",
                            onchange: move |event| proceeds_account.set(event.value()),
                            option { value: "", "No proceeds account" }
                            for option in cost_options.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{financial_account_label(&option)}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-gain",
                        "Gain account"
                        select {
                            id: "ast-fin-gain",
                            class: "ast-input",
                            value: "{gain_now}",
                            onchange: move |event| gain.set(event.value()),
                            option { value: "", "Choose an account" }
                            for option in gain_options.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{financial_account_label(&option)}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-fin-loss",
                        "Loss account"
                        select {
                            id: "ast-fin-loss",
                            class: "ast-input",
                            value: "{loss_now}",
                            onchange: move |event| loss.set(event.value()),
                            option { value: "", "Choose an account" }
                            for option in loss_options.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{financial_account_label(&option)}" }
                            }
                        }
                    }
                }
                if action_now == "recognize" || action_now == "prepare-disposal" {
                    label { class: "ast-form-label", r#for: "ast-fin-evidence",
                        "Evidence"
                        textarea {
                            id: "ast-fin-evidence",
                            class: "ast-input",
                            rows: 3,
                            value: "{evidence_now}",
                            oninput: move |event| evidence.set(event.value()),
                        }
                    }
                }
                if action_now == "edit" || action_now == "cancel" {
                    label { class: "ast-form-label", r#for: "ast-fin-reason",
                        "Reason"
                        textarea {
                            id: "ast-fin-reason",
                            class: "ast-input",
                            rows: 3,
                            value: "{reason_now}",
                            oninput: move |event| reason.set(event.value()),
                        }
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let chosen = action.read().clone();
                        let candidate = match chosen.as_str() {
                            "edit" => {
                                let number_text = asset_number.read().clone();
                                let name_text = name.read().clone();
                                let currency_text = currency.read().clone();
                                let cost_text = cost.read().clone();
                                let residual_text = residual.read().clone();
                                let useful_text = useful.read().clone();
                                let in_service_text = in_service.read().clone();
                                let account_text = account.read().clone();
                                let depreciation_text = depreciation.read().clone();
                                let expense_text = depreciation_expense.read().clone();
                                let reason_text = reason.read().clone();
                                match financial_asset_input_error(&number_text, &name_text, &currency_text, &cost_text, &residual_text, &useful_text, &in_service_text, &account_text, &depreciation_text, &expense_text).map(|message| message.to_owned()).or_else(|| work_reason_error(&reason_text).map(str::to_owned)) {
                                    Some(message) => {
                                        validation.set(Some(message));
                                        None
                                    }
                                    None => Some(FinancialIntent::Edit(FinancialEditRequest {
                                        asset_number: number_text.trim().to_owned(),
                                        name: name_text.trim().to_owned(),
                                        account_id: account_text.trim().to_owned(),
                                        depreciation_account_id: Some(depreciation_text.trim().to_owned()),
                                        depreciation_expense_account_id: Some(expense_text.trim().to_owned()),
                                        currency: currency_text.trim().to_uppercase(),
                                        cost: cost_text.trim().to_owned(),
                                        residual: residual_text.trim().to_owned(),
                                        useful_life_months: useful_text.trim().parse().unwrap_or(0),
                                        in_service_date: in_service_text.trim().to_owned(),
                                        expected_version: view_for_submit.detail.version,
                                        reason: reason_text.trim().to_owned(),
                                        idempotency_key: String::new(),
                                    })),
                                }
                            }
                            "cancel" => {
                                let reason_text = reason.read().clone();
                                match work_reason_error(&reason_text) {
                                    Some(message) => {
                                        validation.set(Some(message.to_owned()));
                                        None
                                    }
                                    None => Some(FinancialIntent::Cancel(FinancialDecisionRequest {
                                        expected_version: view_for_submit.detail.version,
                                        reason: reason_text.trim().to_owned(),
                                        idempotency_key: String::new(),
                                    })),
                                }
                            }
                            "recognize" => {
                                let period_text = period.read().clone();
                                let entry_text = entry_date.read().clone();
                                let offset_text = offset.read().clone();
                                let evidence_text = evidence.read().clone();
                                let dimensions: BTreeMap<String, String> = dimension_values.read().clone().into_iter().filter(|(_, value)| !value.trim().is_empty()).map(|(key, value)| (key, value.trim().to_owned())).collect();
                                match financial_recognize_input_error(&view_for_submit, &period_text, &entry_text, &offset_text, &evidence_text, &dimensions) {
                                    Some(message) => {
                                        validation.set(Some(message.to_owned()));
                                        None
                                    }
                                    None => Some(FinancialIntent::Recognize(FinancialRecognizeRequest {
                                        expected_version: view_for_submit.detail.version,
                                        period_id: period_text.trim().to_owned(),
                                        entry_date: entry_text.trim().to_owned(),
                                        offset_account_id: offset_text.trim().to_owned(),
                                        evidence_ref: evidence_text.trim().to_owned(),
                                        dimensions,
                                        idempotency_key: String::new(),
                                    })),
                                }
                            }
                            "depreciate" => {
                                let period_text = period.read().clone();
                                let entry_text = entry_date.read().clone();
                                let dimensions: BTreeMap<String, String> = dimension_values.read().clone().into_iter().filter(|(_, value)| !value.trim().is_empty()).map(|(key, value)| (key, value.trim().to_owned())).collect();
                                match financial_depreciate_input_error(&view_for_submit, &period_text, &entry_text, &dimensions) {
                                    Some(message) => {
                                        validation.set(Some(message.to_owned()));
                                        None
                                    }
                                    None => Some(FinancialIntent::Depreciate(FinancialDepreciateRequest {
                                        expected_version: view_for_submit.detail.version,
                                        period_id: period_text.trim().to_owned(),
                                        entry_date: entry_text.trim().to_owned(),
                                        dimensions,
                                        idempotency_key: String::new(),
                                    })),
                                }
                            }
                            "prepare-disposal" => {
                                let period_text = period.read().clone();
                                let entry_text = entry_date.read().clone();
                                let proceeds_text = proceeds.read().clone();
                                let proceeds_account_text = proceeds_account.read().clone();
                                let gain_text = gain.read().clone();
                                let loss_text = loss.read().clone();
                                let evidence_text = evidence.read().clone();
                                match financial_disposal_input_error(&period_text, &entry_text, &proceeds_text, &proceeds_account_text, &gain_text, &loss_text, &evidence_text) {
                                    Some(message) => {
                                        validation.set(Some(message.to_owned()));
                                        None
                                    }
                                    None => Some(FinancialIntent::Prepare(FinancialDisposalRequest {
                                        expected_version: view_for_submit.detail.version,
                                        period_id: period_text.trim().to_owned(),
                                        entry_date: entry_text.trim().to_owned(),
                                        proceeds: proceeds_text.trim().to_owned(),
                                        proceeds_account_id: (!proceeds_account_text.trim().is_empty()).then_some(proceeds_account_text.trim().to_owned()),
                                        gain_account_id: gain_text.trim().to_owned(),
                                        loss_account_id: loss_text.trim().to_owned(),
                                        evidence_ref: evidence_text.trim().to_owned(),
                                        idempotency_key: String::new(),
                                    })),
                                }
                            }
                            _ => None,
                        };
                        if let Some(candidate) = candidate {
                            if let Some(held) = intent.read().clone() {
                                if same_financial_intent(&held, &candidate) {
                                    validation.set(None);
                                    let mut s = submit;
                                    s.restart();
                                } else {
                                    validation.set(Some(
                                        "Retry the submitted financial action first, or refresh the record to start again.".to_owned(),
                                    ));
                                }
                            } else {
                                match financial_key() {
                                    Some(key) => {
                                        validation.set(None);
                                        let held = match candidate {
                                            FinancialIntent::Edit(mut request) => {
                                                request.idempotency_key = key;
                                                FinancialIntent::Edit(request)
                                            }
                                            FinancialIntent::Cancel(mut request) => {
                                                request.idempotency_key = key;
                                                FinancialIntent::Cancel(request)
                                            }
                                            FinancialIntent::Recognize(mut request) => {
                                                request.idempotency_key = key;
                                                FinancialIntent::Recognize(request)
                                            }
                                            FinancialIntent::Depreciate(mut request) => {
                                                request.idempotency_key = key;
                                                FinancialIntent::Depreciate(request)
                                            }
                                            FinancialIntent::Prepare(mut request) => {
                                                request.idempotency_key = key;
                                                FinancialIntent::Prepare(request)
                                            }
                                        };
                                        intent.set(Some(held));
                                        let mut s = submit;
                                        s.restart();
                                        s.clear();
                                    }
                                    None => validation.set(Some(
                                        "This action could not be prepared securely. Refresh the record and try again.".to_owned(),
                                    )),
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Record action" }
                }
            }
        }
    }
}

#[component]
fn FinancialDisposalPanel(
    port: AssignPort,
    view: FinancialDetailView,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    FinancialDisposalActions(port.0, view, prefix, on_saved)
}

#[allow(non_snake_case)]
fn FinancialDisposalActions(
    port: Arc<dyn AssetsPort>,
    view: FinancialDetailView,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let disposals = view.disposals.clone();
    let first_id = disposals
        .first()
        .map(|item| item.id.clone())
        .unwrap_or_default();
    let mut selected_id = use_signal(|| first_id);
    let selected_now = selected_id.read().clone();
    let selected = disposals
        .iter()
        .find(|item| item.id == selected_now)
        .or_else(|| disposals.first())
        .cloned();
    let allowed: Vec<bool> = match &selected {
        Some(disposal) => [true, false]
            .into_iter()
            .filter(|post| {
                disposal_blocker(disposal, if *post { "post" } else { "cancel" }).is_none()
            })
            .collect(),
        None => Vec::new(),
    };
    let first_post = allowed.first().copied().unwrap_or(true);
    let mut choice = use_signal(|| first_post);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<(String, bool, FinancialDecideRequest)>);
    let mut validation = use_signal(|| None::<String>);
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            match intent.read().clone() {
                Some((disposal_id, post, request)) => p
                    .decide_financial_disposal(&disposal_id, post, &request)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some((disposal_id, post, held)))
            if done.id == disposal_id
                && held.expected_version.checked_add(1) == Some(done.version)
                && done.status == if post { "posted" } else { "cancelled" } =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "financial asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let choice_now = choice.read().clone();
    let effective_post = if allowed.contains(&choice_now) {
        choice_now
    } else {
        first_post
    };
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let selected_for_submit = selected.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if disposals.is_empty() {
        return rsx! {
            div { class: "ast-assign", aria_label: "Disposal decisions",
                h3 { class: "ast-h3", "Disposal decisions" }
                p { class: "ast-muted", role: "status", "No disposals yet." }
            }
        };
    }
    let Some(disposal) = selected else {
        return rsx! {
            div { class: "ast-assign", aria_label: "Disposal decisions",
                h3 { class: "ast-h3", "Disposal decisions" }
                p { class: "ast-muted", role: "status", "No disposals yet." }
            }
        };
    };
    let held_intent = intent.read().clone();
    let stale_blocker = if (*got_submit).is_some() {
        disposal_stale_blocker(
            &disposal,
            held_intent.as_ref(),
            receipt.as_ref().map(|done| done.version),
        )
    } else {
        None
    };
    if let Some(message) = &stale_blocker {
        let reload_receipt = receipt.is_some();
        return rsx! {
            div { class: "ast-assign", aria_label: "Disposal decisions",
                h3 { class: "ast-h3", "Disposal decisions" }
                p { class: "ast-muted", role: "status", "{message}" }
                if reload_receipt {
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                } else {
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Refresh record"
                    }
                }
            }
        };
    }
    let disposal_id_value = disposal.id.clone();
    let decision_id = format!("{prefix}-decision");
    let disposal_pick_id = format!("{prefix}-disposal");
    let reason_id = format!("{prefix}-reason");
    let blocked_text = disposal_blocker(&disposal, "post")
        .unwrap_or_else(|| "That action is not available for this disposal.".to_owned());
    let record_text = disposal_record_text(&view, &disposal);
    let journal_receipt = receipt
        .as_ref()
        .map(disposal_journal_receipt)
        .filter(|text| !text.is_empty());
    rsx! {
        div { class: "ast-assign", aria_label: "Disposal decisions",
            h3 { class: "ast-h3", "Disposal decisions" }
            label { class: "ast-form-label", r#for: "{disposal_pick_id}",
                "Disposal"
                select {
                    id: "{disposal_pick_id}",
                    class: "ast-input",
                    value: "{disposal_id_value}",
                    onchange: move |event| selected_id.set(event.value()),
                    for item in disposals.clone() {
                        option { key: "{item.id}", value: "{item.id}", "{join_bits(&[&item.id, &item.status, &item.entry_date])} v{item.version}" }
                    }
                }
            }
            if !record_text.is_empty() {
                p { class: "ast-muted", "{record_text}" }
            }
            p { class: "ast-muted", "Proceeds {money(disposal.proceeds_minor, &view.detail.currency)} · Book value {money(view.detail.book_value_minor, &view.detail.currency)}" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Disposal updated" }
                    p { class: "ast-muted", "Disposal {done.id} is now version {done.version} ({done.status}). Reload to review the updated record." }
                    if let Some(text) = &journal_receipt {
                        p { class: "ast-muted", role: "status", "{text}" }
                    }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else if allowed.is_empty() {
                p { class: "ast-muted", role: "status", "{blocked_text}" }
            } else {
                p { class: "ast-muted", "Posting a disposal requires a different authorised Finance approver. Your permission is checked again when the decision is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{financial_error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh record"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{decision_id}",
                    "Decision"
                    select {
                        id: "{decision_id}",
                        class: "ast-input",
                        value: "{effective_post}",
                        onchange: move |event| choice.set(event.value() == "true"),
                        for post in allowed.clone() {
                            option { key: "{post}", value: "{post}", "{financial_decision_label(post)}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{reason_id}",
                    "Reason"
                    textarea {
                        id: "{reason_id}",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
                        let Some(current) = selected_for_submit.clone() else {
                            validation.set(Some("Refresh the record to load the current disposal.".to_owned()));
                            return;
                        };
                        let reason_text = reason.read().clone();
                        match work_reason_error(&reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                let candidate = FinancialDecideRequest {
                                    asset_id: current.asset_id.clone(),
                                    asset_version: current.asset_version,
                                    expected_version: current.version,
                                    reason: reason_text.trim().to_owned(),
                                    idempotency_key: String::new(),
                                };
                                if let Some((held_id, held_post, held)) = intent.read().clone() {
                                    if held_id == current.id && held_post == effective_post && held.asset_id.trim() == candidate.asset_id.trim() && held.asset_version == candidate.asset_version && held.expected_version == candidate.expected_version && held.reason.trim() == candidate.reason.trim() {
                                        validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    } else {
                                        validation.set(Some(
                                            "Retry the submitted disposal decision first, or refresh the record to start again.".to_owned(),
                                        ));
                                    }
                                } else {
                                    match financial_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            intent.set(Some((current.id.clone(), effective_post, FinancialDecideRequest {
                                                idempotency_key: key,
                                                ..candidate
                                            })));
                                            let mut s = submit;
                                            s.restart();
                                            s.clear();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh the record and try again.".to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Record decision" }
                }
            }
        }
    }
}

fn rows_view(title: &str, rows: Vec<Row>, empty: &str) -> Element {
    rsx! {
        h3 { class: "ast-h3", "{title}" }
        if rows.is_empty() {
            p { class: "ast-muted", "{empty}" }
        }
        div { class: "ast-rows",
            for row in rows.clone() {
                div { key: "{row.id}", class: "ast-row",
                    span {
                        span { class: "ast-row-title", "{row.title}" }
                        span { class: "ast-row-sub", "{row.sub}" }
                    }
                    span { class: "ast-row-amount", "{row.amount}" }
                }
            }
        }
    }
}

fn prerequisites_view(prerequisites: &FinancialPrerequisites) -> Element {
    if let Some(blocker) = prerequisites_blocker(prerequisites) {
        return rsx! {
            div { class: "ast-empty",
                p { class: "ast-empty-title", "Posting setup unavailable" }
                p { class: "ast-muted", "{blocker}" }
            }
        };
    }
    rsx! {
        div {
            {rows_view(
                "Charts of accounts",
                prerequisites.charts.iter().map(chart_row).collect(),
                "No active chart is available.",
            )}
            {rows_view(
                "Accounts",
                prerequisites.accounts.iter().map(account_row).collect(),
                "No active account is available.",
            )}
            {rows_view(
                "Periods",
                prerequisites.periods.iter().map(period_row).collect(),
                "No period is available.",
            )}
            {rows_view(
                "Exchange rates",
                prerequisites.rates.iter().map(rate_row).collect(),
                "No exchange rate is available.",
            )}
        }
    }
}

fn financial_detail_view(holding_slug: &str, prompt: bool, view: &FinancialDetailView) -> Element {
    let detail = &view.detail;
    let journal_links = financial_journal_links(holding_slug, view);
    rsx! {
        div {
            dl { class: "ast-fields",
                div { class: "ast-field", dt { "Asset number" } dd { "{detail.asset_number}" } }
                div { class: "ast-field", dt { "Name" } dd { "{detail.name}" } }
                div { class: "ast-field", dt { "Status" } dd { "{detail.status}" } }
                div { class: "ast-field", dt { "Cost" } dd { "{money(detail.cost_minor, &detail.currency)}" } }
                div { class: "ast-field", dt { "Book value" } dd { "{money(detail.book_value_minor, &detail.currency)}" } }
                div { class: "ast-field", dt { "Accumulated depreciation" } dd { "{money(detail.accumulated_depreciation_minor, &detail.currency)}" } }
                div { class: "ast-field", dt { "Residual" } dd { "{money(detail.residual_minor, &detail.currency)}" } }
                div { class: "ast-field", dt { "Useful life" } dd { "{detail.useful_life_months} months" } }
                div { class: "ast-field", dt { "In service" } dd { "{detail.in_service_date}" } }
                div { class: "ast-field", dt { "Version" } dd { "{detail.version}" } }
            }
            for action in ["edit", "cancel", "recognize", "depreciate", "prepare-disposal"] {
                if let Some(blocker) = financial_action_blocker(view, action) {
                    p { key: "fin-block-{action}", class: "ast-muted", "{blocker}" }
                }
            }
            {rows_view("Disposals", disposal_rows(&view), "No disposals yet.")}
            div { class: "ast-rows",
                for disposal in view.disposals.clone() {
                    if let Some(blocker) = disposal_blocker(&disposal, "post") {
                        p { key: "disp-post-{disposal.id}", class: "ast-muted", "{blocker}" }
                    }
                    if let Some(blocker) = disposal_blocker(&disposal, "cancel") {
                        p { key: "disp-cancel-{disposal.id}", class: "ast-muted", "{blocker}" }
                    }
                }
            }
            {rows_view(
                "Depreciation history",
                view.depreciations.iter().map(depreciation_row).collect(),
                "No depreciation posted yet.",
            )}
            h3 { class: "ast-h3", "Linked physical records" }
            if view.physical_links.is_empty() {
                p { class: "ast-muted", "No physical asset is linked in this workspace." }
            }
            div { class: "ast-rows",
                for row in linked_register_rows(holding_slug, &view.physical_links) {
                    div { key: "{row.id}", class: "ast-row",
                        span {
                            span { class: "ast-row-title", "{row.title}" }
                            span { class: "ast-row-sub", "{row.sub}" }
                        }
                        if !row.amount.is_empty() {
                            a { class: "ast-row-amount", href: "{row.amount}", "Open register record" }
                        }
                    }
                }
            }
            if prompt {
                if let Some(href) = register_href(holding_slug, None) {
                    p {
                        a { href: "{href}", "Register and select this recognized asset with original register authority" }
                        " · {money(detail.cost_minor, &detail.currency)}"
                    }
                }
            }
            {rows_view(
                "History",
                view.events.iter().map(financial_event_row).collect(),
                "No history yet.",
            )}
            if !journal_links.is_empty() {
                h3 { class: "ast-h3", "Journal evidence" }
                div { class: "ast-rows",
                    for row in journal_links.clone() {
                        div { key: "{row.id}", class: "ast-row",
                            span {
                                span { class: "ast-row-title", "{row.title}" }
                                span { class: "ast-row-sub", "{row.sub}" }
                            }
                            a { class: "ast-row-amount", href: "{row.amount}", "Open journal" }
                        }
                    }
                }
            }
            {prerequisites_view(&view.prerequisites)}
        }
    }
}

#[allow(non_snake_case)]
pub fn FinancialList(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let scope = port_scope(&holding_slug, &port, "");
    rsx! {
        FinancialListBodyView {
            key: "{scope}",
            port: AssignPort(port),
            holding_slug,
        }
    }
}

#[component]
fn FinancialListBodyView(port: AssignPort, holding_slug: String) -> Element {
    FinancialListBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn FinancialListBody(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let list = use_resource(move || {
        let p = live_port.peek().clone();
        async move { p.list_financial().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut shown = use_signal(|| LIST_PAGE_SIZE);
    let mut term = use_signal(String::new);
    let mut status = use_signal(String::new);
    let record = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_financial_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    }
    let got = list.read();
    let shown_now = *shown.read();
    let term_now = term.read().clone();
    let status_now = status.read().clone();
    let (
        rows,
        total,
        filtered_total,
        available,
        list_error,
        create_blocker,
        statuses,
        can_read_physical,
    ) = match view((*got).as_ref()) {
        View::Ready(page) => (
            financial_page_rows_filtered(page, &term_now, &status_now, shown_now),
            if page.available {
                page.items.len()
            } else {
                0
            },
            matching_financial(page, &term_now, &status_now).len(),
            page.available,
            None,
            financial_create_blocker(page),
            financial_statuses(page),
            page.can_read_physical_register,
        ),
        View::Fail(error) => (
            Vec::new(),
            0,
            0,
            false,
            Some(error.clone()),
            None,
            Vec::new(),
            false,
        ),
        View::Wait => (
            Vec::new(),
            0,
            0,
            false,
            None,
            None,
            Vec::new(),
            false,
        ),
    };
    let visible = shown_count(filtered_total, shown_now);
    let waiting = (*got).is_none();
    let ready = matches!(view((*got).as_ref()), View::Ready(_));
    let got_record = record.read();
    let want = financial_pick_after_detail(
        &kept_pick(&picked.read().clone(), &rows, ready),
        (*got_record).as_ref(),
    );
    let heading = record_heading(
        "Financial asset",
        want.as_deref().unwrap_or_default(),
        selected_financial_detail(&want, (*got_record).as_ref()).is_some(),
    );
    let mut scope_denied = use_signal(|| false);
    use_effect(move || {
        let raw = picked.read().clone();
        let detail = record.read();
        let settled = financial_pick_after_detail(&raw, (*detail).as_ref());
        if raw.is_some() && settled.is_none() {
            let mut current = picked;
            if current.read().is_some() {
                current.set(None);
            }
            let mut denied = scope_denied;
            if !*denied.read() {
                denied.set(true);
            }
        } else if settled.is_some() {
            let mut denied = scope_denied;
            if *denied.read() {
                denied.set(false);
            }
        }
    });
    let detail_page = match view((*got).as_ref()) {
        View::Ready(page) => Some(page.clone()),
        _ => None,
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_all = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let create_port = port.clone();
    let setup_port = port.clone();
    let detail_port = port.clone();
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Financial assets", &holding_slug)}
            section { class: "ast-card", aria_label: "Financial assets",
                h2 { class: "ast-h2", "Financial assets" }
                if waiting {
                    p { class: "ast-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {financial_fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() {
                    if let Some(blocker) = &create_blocker {
                        p { class: "ast-muted", "{blocker}" }
                    }
                    if can_read_physical {
                        if let Some(href) = register_href(&holding_slug, None) {
                            p {
                                a { class: "ast-btn ast-btn-ghost", href: "{href}", "Physical register and placement" }
                            }
                        }
                    }
                    if rows.is_empty() && total == 0 && create_blocker.is_none() {
                        div { class: "ast-empty",
                            p { class: "ast-empty-title", "No financial assets yet" }
                            p { class: "ast-muted", "Prepared financial assets will appear here as soon as they arrive." }
                        }
                    }
                    if available && total > 0 {
                        label { class: "ast-form-label", r#for: "ast-financial-search",
                            "Search financial assets"
                            input {
                                id: "ast-financial-search",
                                class: "ast-input",
                                value: "{term_now}",
                                oninput: move |event| {
                                    term.set(event.value());
                                    shown.set(LIST_PAGE_SIZE);
                                },
                            }
                        }
                        label { class: "ast-form-label", r#for: "ast-financial-status",
                            "Status"
                            select {
                                id: "ast-financial-status",
                                class: "ast-input",
                                value: "{status_now}",
                                onchange: move |event| {
                                    status.set(event.value());
                                    shown.set(LIST_PAGE_SIZE);
                                },
                                option { value: "", "All statuses" }
                                for option in statuses.clone() {
                                    option { key: "fst-{option}", value: "{option}", "{option}" }
                                }
                            }
                        }
                    }
                    if available && total > 0 && filtered_total == 0 {
                        div { class: "ast-empty",
                            p { class: "ast-empty-title", "No financial assets match these filters" }
                            p { class: "ast-muted", "Try another search or filter." }
                        }
                    }
                    div { class: "ast-rows",
                        for row in rows.clone() {
                            button {
                                key: "{row.id}",
                                class: if want.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                                aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                                onclick: move |_| picked.set(Some(row.id.clone())),
                                span {
                                    span { class: "ast-row-title", "{row.title}" }
                                    span { class: "ast-row-sub", "{row.sub}" }
                                }
                                span { class: "ast-row-amount", "{row.amount}" }
                            }
                        }
                    }
                    if available && has_next_page(filtered_total, shown_now) {
                        div { class: "ast-more",
                            button {
                                class: "ast-btn ast-btn-ghost",
                                onclick: move |_| {
                                    let next = next_shown(filtered_total, *shown.read());
                                    shown.set(next);
                                },
                                "Load next page"
                            }
                            p { class: "ast-muted", "Showing {visible} of {filtered_total}" }
                        }
                    }
                    match view((*got).as_ref()) {
                        View::Ready(page) => rsx! { {prerequisites_view(&page.prerequisites)} },
                        _ => rsx! {},
                    }
                }
            }
            match view((*got).as_ref()) {
                View::Ready(page) => rsx! {
                    section { class: "ast-card", aria_label: "Prepare financial asset",
                        FinancialCreatePanel {
                            port: AssignPort(create_port.clone()),
                            page: page.clone(),
                            prefix: "list",
                            on_saved: refresh_all,
                        }
                    }
                    section { class: "ast-card", aria_label: "Posting setup",
                        FinancialSetupPanel {
                            port: AssignPort(setup_port.clone()),
                            prerequisites: page.prerequisites.clone(),
                            on_saved: refresh_all,
                        }
                    }
                },
                _ => rsx! {},
            }
            if *scope_denied.read() {
                {record_unavailable_block()}
            }
            if let Some(_id) = &want {
                section { class: "ast-card", aria_label: "Financial asset record",
                    div { class: "ast-detail-head",
                        h2 { class: "ast-h2", "{heading}" }
                        button {
                            class: "ast-btn ast-btn-ghost ast-clear",
                            onclick: move |_| picked.set(None),
                            "Clear"
                        }
                    }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Fail(error) => {
                            if record_unavailable(error) {
                                record_unavailable_block()
                            } else {
                                financial_fail_block(error, retry_record)
                            }
                        },
                        View::Ready(Some(detail)) if selected_financial_detail(&want, (*got_record).as_ref()).is_some() => rsx! {
                            {financial_detail_view(
                                &holding_slug,
                                register_prompt_trusted(detail_page.as_ref(), detail),
                                detail,
                            )}
                            FinancialDetailPanel {
                                key: "financial-actions-{detail.detail.id}-v{detail.detail.version}",
                                port: AssignPort(detail_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_all,
                            }
                            FinancialDisposalPanel {
                                key: "financial-disposal-{detail.detail.id}-v{detail.detail.version}",
                                port: AssignPort(detail_port.clone()),
                                view: detail.clone(),
                                prefix: "list",
                                on_saved: refresh_all,
                            }
                        },
                        View::Ready(Some(_)) => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Ready(None) => record_unavailable_block(),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn FinancialRecord(port: Arc<dyn AssetsPort>, holding_slug: String, id: String) -> Element {
    let scope = port_scope(&holding_slug, &port, &id);
    rsx! {
        FinancialRecordBodyView {
            key: "{scope}",
            port: AssignPort(port),
            holding_slug,
            id,
        }
    }
}

#[component]
fn FinancialRecordBodyView(port: AssignPort, holding_slug: String, id: String) -> Element {
    FinancialRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn FinancialRecordBody(port: Arc<dyn AssetsPort>, holding_slug: String, id: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let want = id.clone();
    let record = use_resource(move || {
        let p = live_port.peek().clone();
        let want = want.clone();
        async move { p.get_financial_detail(&want).await }
    });
    let page = use_resource(move || {
        let p = live_port.peek().clone();
        async move { p.list_financial().await }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut r = record;
        r.restart();
        let mut p = page;
        p.restart();
    }
    let got = record.read();
    let got_page = page.read();
    let detail_page = match view((*got_page).as_ref()) {
        View::Ready(ready) => Some(ready.clone()),
        _ => None,
    };
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut p = page;
        p.restart();
    });
    let detail_port = port.clone();
    let heading = record_heading(
        "Financial asset",
        &id,
        selected_financial_detail(&Some(id.clone()), (*got).as_ref()).is_some(),
    );
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Financial asset", &holding_slug)}
            section { class: "ast-card", aria_label: "Financial asset record",
                h2 { class: "ast-h2", "{heading}" }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => {
                        if record_unavailable(error) {
                            record_unavailable_block()
                        } else {
                            financial_fail_block(error, retry)
                        }
                    },
                    View::Ready(Some(detail)) if selected_financial_detail(&Some(id.clone()), (*got).as_ref()).is_some() => rsx! {
                        {financial_detail_view(&holding_slug, detail.detail.id == id && register_prompt_trusted(detail_page.as_ref(), detail), detail)}
                        FinancialDetailPanel {
                            key: "financial-actions-{detail.detail.id}-v{detail.detail.version}",
                            port: AssignPort(detail_port.clone()),
                            view: detail.clone(),
                            on_saved: retry,
                        }
                        FinancialDisposalPanel {
                            key: "financial-disposal-{detail.detail.id}-v{detail.detail.version}",
                            port: AssignPort(detail_port.clone()),
                            view: detail.clone(),
                            prefix: "record",
                            on_saved: retry,
                        }
                    },
                    View::Ready(Some(_)) => record_unavailable_block(),
                    View::Ready(None) => record_unavailable_block(),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssetsHome(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let scope = port_scope(&holding_slug, &port, "");
    rsx! {
        AssetsHomeBodyView {
            key: "{scope}",
            port: AssignPort(port),
            holding_slug,
        }
    }
}

#[component]
fn AssetsHomeBodyView(port: AssignPort, holding_slug: String) -> Element {
    AssetsHomeBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn AssetsHomeBody(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let assets = use_resource(move || {
        let p = live_port.peek().clone();
        async move { p.list_assets().await }
    });
    let work = use_resource(move || {
        let p = live_port.peek().clone();
        async move { p.list_work().await }
    });
    let workspace = use_resource(move || {
        let p = live_port.peek().clone();
        async move { p.get_workspace().await }
    });
    let register_port = port.clone();
    let detail_port = port.clone();
    let mut picked = use_signal(|| None::<String>);
    let mut dirty_panels = use_signal(|| BTreeMap::<String, bool>::new());
    let mut pending_close = use_signal(|| None::<Option<String>>);
    let board = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_asset_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut a = assets;
        a.restart();
        let mut w = work;
        w.restart();
        let mut s = workspace;
        s.restart();
        let mut b = board;
        b.restart();
    }
    let got_assets = assets.read();
    let (ast_value, ast_caption) = tile(view((*got_assets).as_ref()), |page: &AssetPage| {
        (page.items.len(), false)
    });
    let (cus_value, cus_caption) = match view((*got_assets).as_ref()) {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => {
            let (_, unnamed_count) = custody_counts(page);
            (
                custody_counts(page).0.to_string(),
                format!("{unnamed_count} with no custodian named"),
            )
        }
    };
    let got_work = work.read();
    let (wrk_value, wrk_caption) = tile(view((*got_work).as_ref()), |page: &WorkPage| {
        (page.items.len(), false)
    });
    let work_retry_visible = home_work_retry_visible(&*got_work);
    let (named_rows, unnamed_rows, board_waiting, board_error) = match view((*got_assets).as_ref())
    {
        View::Ready(page) => (
            custody_assets(page, Custody::Named)
                .iter()
                .map(|asset| custody_row(*asset))
                .collect::<Vec<Row>>(),
            custody_assets(page, Custody::Unnamed)
                .iter()
                .map(|asset| custody_row(*asset))
                .collect::<Vec<Row>>(),
            false,
            None,
        ),
        View::Fail(error) => (Vec::new(), Vec::new(), false, Some(error.clone())),
        View::Wait => (Vec::new(), Vec::new(), true, None),
    };
    let got_board = board.read();
    let want = asset_pick_after_detail(&picked.read().clone(), (*got_board).as_ref());
    let mut scope_denied = use_signal(|| false);
    use_effect(move || {
        let raw = picked.read().clone();
        let detail = board.read();
        let settled = asset_pick_after_detail(&raw, (*detail).as_ref());
        if raw.is_some() && settled.is_none() {
            let mut current = picked;
            if current.read().is_some() {
                current.set(None);
            }
            let mut panels = dirty_panels;
            panels.write().clear();
            let mut pending = pending_close;
            pending.set(None);
            let mut denied = scope_denied;
            if !*denied.read() {
                denied.set(true);
            }
        } else if settled.is_some() {
            let mut denied = scope_denied;
            if *denied.read() {
                denied.set(false);
            }
        }
    });
    let retry_board = Callback::new(move |_: ()| {
        let mut r = board;
        r.restart();
    });
    let retry_assets = Callback::new(move |_: ()| {
        let mut r = assets;
        r.restart();
    });
    let got_workspace = workspace.read();
    let retry_workspace = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let retry_work = Callback::new(move |_: ()| {
        let mut r = work;
        r.restart();
    });
    let refresh_home = Callback::new(move |_: ()| {
        let mut a = assets;
        a.restart();
        let mut b = board;
        b.restart();
        let mut w = work;
        w.restart();
        let mut s = workspace;
        s.restart();
    });
    let request_close = Callback::new(move |target: Option<String>| {
        if same_pick(&picked.read().clone(), &target) {
            return;
        }
        if let Some(held) =
            guard_close(drawer_dirty(&dirty_panels.read().clone()), target.clone())
        {
            pending_close.set(Some(held));
        } else {
            picked.set(target);
        }
    });
    let keep_editing = Callback::new(move |_: ()| {
        pending_close.set(None);
    });
    let discard_close = Callback::new(move |_: ()| {
        let target = pending_close.read().clone().flatten();
        let current = picked.read().clone();
        picked.set(target.clone());
        pending_close.set(None);
        if discard_clears(&current, &target) {
            dirty_panels.write().clear();
        }
    });
    let pending_now = pending_close.read().clone();
    if let Some(error) = home_entry_block(
        (*got_assets).as_ref(),
        (*got_work).as_ref(),
        (*got_workspace).as_ref(),
    ) {
        return rsx! {
            div { class: "ast-root",
                style { "{CSS}" }
                {head("Assets home", &holding_slug)}
                section { class: "ast-card", aria_label: "Assets home",
                    {fail_block(&error, refresh_home)}
                }
            }
        };
    }
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Assets home", &holding_slug)}
            section { class: "ast-tiles", aria_label: "Assets summary",
                div { class: "ast-tile",
                    span { class: "ast-tile-label", "Register" }
                    span { class: "ast-tile-value", "{ast_value}" }
                    span { class: "ast-tile-caption", "{ast_caption}" }
                }
                div { class: "ast-tile",
                    span { class: "ast-tile-label", "Custody" }
                    span { class: "ast-tile-value", "{cus_value}" }
                    span { class: "ast-tile-caption", "{cus_caption}" }
                }
                div { class: "ast-tile",
                    span { class: "ast-tile-label", "Maintenance work" }
                    span { class: "ast-tile-value", "{wrk_value}" }
                    span { class: "ast-tile-caption", "{wrk_caption}" }
                    if work_retry_visible {
                        button {
                            class: "ast-btn ast-btn-ghost",
                            onclick: move |_| retry_work.call(()),
                            "Try again"
                        }
                    }
                }
            }
            section { class: "ast-card", aria_label: "Custody board",
                h2 { class: "ast-h2", "Custody board" }
                if board_waiting {
                    p { class: "ast-muted", "Loading…" }
                }
                if let Some(error) = &board_error {
                    {fail_block(error, retry_assets)}
                }
                if !board_waiting && board_error.is_none() {
                    p { class: "ast-muted", "Assets with no custodian named need assignment follow-up. Open one to review its record and follow up custody. Your permission is checked again when an action is recorded." }
                    h3 { class: "ast-h3", "No custodian named" }
                    if unnamed_rows.is_empty() {
                        p { class: "ast-muted", "None — every listed asset names a custodian." }
                    }
                    div { class: "ast-rows",
                        for row in unnamed_rows.clone() {
                            button {
                                key: "{row.id}",
                                class: if want.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                                aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                                onclick: move |_| request_close.call(Some(row.id.clone())),
                                span {
                                    span { class: "ast-row-title", "{row.title}" }
                                    span { class: "ast-row-sub", "{row.sub}" }
                                }
                                span { class: "ast-row-amount", "{row.amount}" }
                            }
                        }
                    }
                    h3 { class: "ast-h3", "Custodian named" }
                    if named_rows.is_empty() {
                        p { class: "ast-muted", "None yet — no listed asset names a custodian." }
                    }
                    div { class: "ast-rows",
                        for row in named_rows.clone() {
                            button {
                                key: "{row.id}",
                                class: if want.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                                aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                                onclick: move |_| request_close.call(Some(row.id.clone())),
                                span {
                                    span { class: "ast-row-title", "{row.title}" }
                                    span { class: "ast-row-sub", "{row.sub}" }
                                }
                                span { class: "ast-row-amount", "{row.amount}" }
                            }
                        }
                    }
                    if *scope_denied.read() {
                        {record_unavailable_block()}
                    }
                    if let Some(target) = &pending_now {
                        div { class: "ast-load-error", role: "alertdialog", aria_label: "Unsaved changes",
                            p { class: "ast-muted",
                                if target.is_some() {
                                    "You have unsaved changes in this record. Leaving it will discard them."
                                } else {
                                    "You have unsaved changes in this record. Closing it will discard them."
                                }
                            }
                            div { class: "ast-form-actions",
                                button {
                                    class: "ast-btn",
                                    r#type: "button",
                                    onclick: move |_| keep_editing.call(()),
                                    "Keep editing"
                                }
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    r#type: "button",
                                    onclick: move |_| discard_close.call(()),
                                    "Discard changes"
                                }
                            }
                        }
                    }
                    if let Some(_id) = &want {
                        match view((*got_board).as_ref()) {
                            View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                            View::Fail(error) => {
                                if record_unavailable(error) {
                                    record_unavailable_block()
                                } else {
                                    fail_block(error, retry_board)
                                }
                            },
                            View::Ready(Some(detail)) if selected_asset_detail(&want, (*got_board).as_ref()).is_some() => rsx! {
                                {asset_detail_view(detail, &holding_slug)}
                                SupportIssuePanel {
                                    key: "home-support-issue-{detail.asset.id}-v{detail.version}",
                                    port: AssignPort(detail_port.clone()),
                                    holding_slug: holding_slug.clone(),
                                    asset_id: detail.asset.id.clone(),
                                    version: detail.version,
                                }
                                AssignCustodyPanel {
                                    key: "home-assign-{detail.asset.id}",
                                    port: AssignPort(detail_port.clone()),
                                    view: detail.clone(),
                                    on_saved: refresh_home,
                                    on_dirty: Callback::new(move |value: bool| {
                                        let mut panels = dirty_panels;
                                        if panels.read().get("assign") != Some(&value) {
                                            panels.write().insert("assign".to_owned(), value);
                                        }
                                    }),
                                }
                                ConditionCustodyPanel {
                                    key: "home-condition-{detail.asset.id}",
                                    port: AssignPort(detail_port.clone()),
                                    view: detail.clone(),
                                    on_saved: refresh_home,
                                    on_dirty: Callback::new(move |value: bool| {
                                        let mut panels = dirty_panels;
                                        if panels.read().get("condition") != Some(&value) {
                                            panels.write().insert("condition".to_owned(), value);
                                        }
                                    }),
                                }
                                LinkCustodyPanel {
                                    key: "home-link-{detail.asset.id}",
                                    port: AssignPort(detail_port.clone()),
                                    view: detail.clone(),
                                    on_saved: refresh_home,
                                    on_dirty: Callback::new(move |value: bool| {
                                        let mut panels = dirty_panels;
                                        if panels.read().get("link") != Some(&value) {
                                            panels.write().insert("link".to_owned(), value);
                                        }
                                    }),
                                }
                                RetireCustodyPanel {
                                    key: "home-retire-request-{detail.asset.id}",
                                    port: AssignPort(detail_port.clone()),
                                    view: detail.clone(),
                                    approve: false,
                                    on_saved: refresh_home,
                                    on_dirty: Callback::new(move |value: bool| {
                                        let mut panels = dirty_panels;
                                        if panels.read().get("retire-request") != Some(&value) {
                                            panels.write().insert("retire-request".to_owned(), value);
                                        }
                                    }),
                                }
                                if detail.asset.state == "retirement_pending" {
                                    RetireCustodyPanel {
                                        key: "home-retire-approve-{detail.asset.id}",
                                        port: AssignPort(detail_port.clone()),
                                        view: detail.clone(),
                                        approve: true,
                                        on_saved: refresh_home,
                                        on_dirty: Callback::new(move |value: bool| {
                                            let mut panels = dirty_panels;
                                            if panels.read().get("retire-approve") != Some(&value) {
                                                panels.write().insert("retire-approve".to_owned(), value);
                                            }
                                        }),
                                    }
                                }
                                MaintenanceWorkPanel {
                                    key: "home-maintenance-work-{detail.asset.id}",
                                    holding_slug: holding_slug.clone(),
                                    port: AssignPort(detail_port.clone()),
                                    view: detail.clone(),
                                    on_saved: refresh_home,
                                    on_dirty: Callback::new(move |value: bool| {
                                        let mut panels = dirty_panels;
                                        if panels.read().get("maintenance") != Some(&value) {
                                            panels.write().insert("maintenance".to_owned(), value);
                                        }
                                    }),
                                }
                                DocPanel {
                                    key: "home-asset-docs-{detail.asset.id}-v{detail.version}",
                                    port: AssignPort(detail_port.clone()),
                                    target_type: "asset".to_owned(),
                                    target_id: detail.asset.id.clone(),
                                    version: detail.version,
                                    editable: detail.can_create && detail.register_settle_existing != Some(false),
                                    title: "Asset photos and documents".to_owned(),
                                    work: false,
                                    on_dirty: Callback::new(move |value: bool| {
                                        let mut panels = dirty_panels;
                                        if panels.read().get("docs") != Some(&value) {
                                            panels.write().insert("docs".to_owned(), value);
                                        }
                                    }),
                                }
                            },
                            View::Ready(Some(_)) => rsx! { p { class: "ast-muted", "Loading…" } },
                            View::Ready(None) => record_unavailable_block(),
                        }
                    }
                }
            }
            section { class: "ast-card", aria_label: "Register asset",
                match view((*got_workspace).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_workspace),
                    View::Ready(workspace) => rsx! {
                        RegisterCustodyPanel {
                            port: AssignPort(register_port.clone()),
                            view: workspace.clone(),
                            prefix: "home",
                            on_saved: refresh_home,
                        }
                    },
                }
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "ast-empty",
            p { class: "ast-empty-title", "{title}" }
            p { class: "ast-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssetList(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    AssetListInitial(port, holding_slug, String::new())
}

pub fn AssetListInitial(
    port: Arc<dyn AssetsPort>,
    holding_slug: String,
    initial_query: String,
) -> Element {
    let scope = port_scope(&holding_slug, &port, &format!("initial:{initial_query}"));
    let (initial, initial_unit) = register_filter_from_query(&initial_query);
    rsx! {
        AssetListBodyView {
            key: "{scope}",
            port: AssignPort(port),
            holding_slug,
            initial,
            initial_unit,
        }
    }
}

#[component]
fn AssetListBodyView(
    port: AssignPort,
    holding_slug: String,
    initial: crate::port::AssetQuery,
    initial_unit: String,
) -> Element {
    AssetListBody(port.0, holding_slug, initial, initial_unit)
}

#[allow(non_snake_case)]
fn AssetListBody(
    port: Arc<dyn AssetsPort>,
    holding_slug: String,
    initial: crate::port::AssetQuery,
    initial_unit: String,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let mut term = use_signal(|| initial.term.clone());
    let mut category = use_signal(|| initial.category.clone());
    let mut status = use_signal(|| initial.status.clone());
    let mut unit = use_signal(|| initial_unit.clone());
    let list = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            let term_now = term.read().clone();
            let category_now = category.read().clone();
            let status_now = status.read().clone();
            let unit_now = unit.read().clone();
            let query = register_server_query(&term_now, &category_now, &status_now, &unit_now);
            p.list_assets_filtered(&query).await
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut dirty_panels = use_signal(|| BTreeMap::<String, bool>::new());
    let mut pending_close = use_signal(|| None::<Option<String>>);
    let mut filter = use_signal(|| Custody::All);
    let mut shown = use_signal(|| LIST_PAGE_SIZE);
    let record = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_asset_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let assign_port = port.clone();
    let workspace = use_resource(move || {
        let p = live_port.peek().clone();
        async move { p.get_workspace().await }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut w = workspace;
        w.restart();
    }
    let got = list.read();
    let want_filter = *filter.read();
    let shown_now = *shown.read();
    let term_now = term.read().clone();
    let category_now = category.read().clone();
    let status_now = status.read().clone();
    let unit_now = unit.read().clone();
    let got_workspace = workspace.read();
    let (workspace_categories, workspace_statuses, unit_options) =
        match view((*got_workspace).as_ref()) {
            View::Ready(ws) => (
                register_workspace_categories(ws),
                register_workspace_statuses(ws),
                register_unit_options(&ws.nodes),
            ),
            _ => (Vec::new(), Vec::new(), Vec::new()),
        };
    let (rows, filtered_total, list_error, counts, categories, statuses) =
        match view((*got).as_ref()) {
            View::Ready(page) => (
                asset_page_rows_filtered(
                    page,
                    want_filter,
                    &term_now,
                    &category_now,
                    &status_now,
                    shown_now,
                ),
                register_assets(page, want_filter, &term_now, &category_now, &status_now).len(),
                None,
                (page.items.len(), custody_counts(page)),
                register_facet_union(&workspace_categories, &register_categories(page)),
                register_facet_union(&workspace_statuses, &register_statuses(page)),
            ),
            View::Fail(error) => (
                Vec::new(),
                0,
                Some(error.clone()),
                (0, (0, 0)),
                workspace_categories,
                workspace_statuses,
            ),
            View::Wait => (Vec::new(), 0, None, (0, (0, 0)), Vec::new(), Vec::new()),
        };
    let visible = shown_count(filtered_total, shown_now);
    let (total, (named_count, unnamed_count)) = counts;
    let query_active = !term_now.trim().is_empty()
        || !category_now.trim().is_empty()
        || !status_now.trim().is_empty()
        || !unit_now.trim().is_empty();
    let waiting = (*got).is_none();
    let ready = matches!(view((*got).as_ref()), View::Ready(_));
    let got_record = record.read();
    let picked_now = picked.read().clone();
    let detail_confirms = match (*got_record).as_ref() {
        Some(Ok(Some(detail))) => picked_now.as_ref() == Some(&detail.asset.id),
        _ => false,
    };
    let want = asset_pick_after_detail(
        &kept_drawer_pick(
            &picked_now,
            &rows,
            ready,
            drawer_dirty(&dirty_panels.read().clone()),
            detail_confirms,
        ),
        (*got_record).as_ref(),
    );
    let heading = record_heading(
        "Asset",
        want.as_deref().unwrap_or_default(),
        selected_asset_detail(&want, (*got_record).as_ref()).is_some(),
    );
    let mut scope_denied = use_signal(|| false);
    use_effect(move || {
        let raw = picked.read().clone();
        let detail = record.read();
        let settled = asset_pick_after_detail(&raw, (*detail).as_ref());
        if raw.is_some() && settled.is_none() {
            let mut current = picked;
            if current.read().is_some() {
                current.set(None);
            }
            let mut panels = dirty_panels;
            panels.write().clear();
            let mut pending = pending_close;
            pending.set(None);
            let mut denied = scope_denied;
            if !*denied.read() {
                denied.set(true);
            }
        } else if settled.is_some() {
            let mut denied = scope_denied;
            if *denied.read() {
                denied.set(false);
            }
        }
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_record = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let retry_workspace = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let refresh_register = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut w = workspace;
        w.restart();
    });
    let request_close = Callback::new(move |target: Option<String>| {
        if same_pick(&picked.read().clone(), &target) {
            return;
        }
        if let Some(held) =
            guard_close(drawer_dirty(&dirty_panels.read().clone()), target.clone())
        {
            pending_close.set(Some(held));
        } else {
            picked.set(target);
        }
    });
    let keep_editing = Callback::new(move |_: ()| {
        pending_close.set(None);
    });
    let discard_close = Callback::new(move |_: ()| {
        let target = pending_close.read().clone().flatten();
        let current = picked.read().clone();
        picked.set(target.clone());
        pending_close.set(None);
        if discard_clears(&current, &target) {
            dirty_panels.write().clear();
        }
    });
    let pending_now = pending_close.read().clone();
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Register", &holding_slug)}
            section { class: "ast-card", aria_label: "Register",
                h2 { class: "ast-h2", "Register" }
                if waiting {
                    p { class: "ast-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() {
                    div { class: "ast-chips", aria_label: "Custody filter",
                        button {
                            class: if want_filter == Custody::All { "ast-chip ast-chip-on" } else { "ast-chip" },
                            aria_pressed: if want_filter == Custody::All { "true" } else { "false" },
                            onclick: move |_| {
                                filter.set(Custody::All);
                                shown.set(LIST_PAGE_SIZE);
                            },
                            "All · {total}"
                        }
                        button {
                            class: if want_filter == Custody::Named { "ast-chip ast-chip-on" } else { "ast-chip" },
                            aria_pressed: if want_filter == Custody::Named { "true" } else { "false" },
                            onclick: move |_| {
                                filter.set(Custody::Named);
                                shown.set(LIST_PAGE_SIZE);
                            },
                            "Custodian named · {named_count}"
                        }
                        button {
                            class: if want_filter == Custody::Unnamed { "ast-chip ast-chip-on" } else { "ast-chip" },
                            aria_pressed: if want_filter == Custody::Unnamed { "true" } else { "false" },
                            onclick: move |_| {
                                filter.set(Custody::Unnamed);
                                shown.set(LIST_PAGE_SIZE);
                            },
                            "No custodian named · {unnamed_count}"
                        }
                    }
                }
                if !waiting && (total > 0 || query_active) {
                    label { class: "ast-form-label", r#for: "ast-register-search",
                        "Search register"
                        input {
                            id: "ast-register-search",
                            class: "ast-input",
                            value: "{term_now}",
                            oninput: move |event| {
                                term.set(event.value());
                                shown.set(LIST_PAGE_SIZE);
                            },
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-register-category",
                        "Category"
                        select {
                            id: "ast-register-category",
                            class: "ast-input",
                            value: "{category_now}",
                            onchange: move |event| {
                                category.set(event.value());
                                shown.set(LIST_PAGE_SIZE);
                            },
                            option { value: "", "All categories" }
                            if !category_now.is_empty() && !categories.contains(&category_now) {
                                option { value: "{category_now}", "{category_now}" }
                            }
                            for option in categories.clone() {
                                option { key: "cat-{option}", value: "{option}", "{option}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-register-status",
                        "Status"
                        select {
                            id: "ast-register-status",
                            class: "ast-input",
                            value: "{status_now}",
                            onchange: move |event| {
                                status.set(event.value());
                                shown.set(LIST_PAGE_SIZE);
                            },
                            option { value: "", "All statuses" }
                            if !status_now.is_empty() && !statuses.contains(&status_now) {
                                option { value: "{status_now}", "{status_now}" }
                            }
                            for option in statuses.clone() {
                                option { key: "sts-{option}", value: "{option}", "{option}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-register-unit",
                        "Organization"
                        select {
                            id: "ast-register-unit",
                            class: "ast-input",
                            value: "{unit_now}",
                            onchange: move |event| {
                                unit.set(event.value());
                                shown.set(LIST_PAGE_SIZE);
                            },
                            option { value: "", "All organizations" }
                            if !unit_now.is_empty()
                                && !unit_options.iter().any(|node| node.id == unit_now)
                            {
                                option { value: "{unit_now}", "{unit_now}" }
                            }
                            for node in unit_options.clone() {
                                option { key: "unit-{node.id}", value: "{node.id}", "{register_unit_label(&node)}" }
                            }
                        }
                    }
                    if query_active {
                        button {
                            class: "ast-btn ast-btn-ghost",
                            r#type: "button",
                            onclick: move |_| {
                                let cleared = register_cleared_query();
                                term.set(cleared.term);
                                category.set(cleared.category);
                                status.set(cleared.status);
                                unit.set(cleared.unit);
                                shown.set(LIST_PAGE_SIZE);
                            },
                            "Clear filters"
                        }
                    }
                }
                if !waiting && list_error.is_none() && total == 0 && !query_active {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No assets yet" }
                        p { class: "ast-muted", "Registered assets will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && (total > 0 || query_active) && filtered_total == 0 {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No assets match these filters" }
                        p { class: "ast-muted", "Try another search or filter." }
                    }
                }
                div { class: "ast-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| request_close.call(Some(row.id.clone())),
                            span {
                                span { class: "ast-row-title", "{row.title}" }
                                span { class: "ast-row-sub", "{row.sub}" }
                            }
                            span { class: "ast-row-amount", "{row.amount}" }
                        }
                    }
                }
                if !waiting && list_error.is_none() && has_next_page(filtered_total, shown_now) {
                    div { class: "ast-more",
                        button {
                            class: "ast-btn ast-btn-ghost",
                            onclick: move |_| {
                                let next = next_shown(filtered_total, *shown.read());
                                shown.set(next);
                            },
                            "Load next page"
                        }
                        p { class: "ast-muted", "Showing {visible} of {filtered_total}" }
                    }
                }
            }
            section { class: "ast-card", aria_label: "Register asset",
                match view((*got_workspace).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_workspace),
                    View::Ready(workspace) => rsx! {
                        RegisterCustodyPanel {
                            port: AssignPort(assign_port.clone()),
                            view: workspace.clone(),
                            prefix: "list",
                            on_saved: refresh_register,
                        }
                    },
                }
            }
            if *scope_denied.read() {
                {record_unavailable_block()}
            }
            if let Some(_id) = &want {
                section { class: "ast-card", aria_label: "Asset record",
                    div { class: "ast-detail-head",
                        h2 { class: "ast-h2", "{heading}" }
                        button {
                            class: "ast-btn ast-btn-ghost ast-clear",
                            onclick: move |_| request_close.call(None),
                            "Clear"
                        }
                    }
                    if let Some(target) = &pending_now {
                        div { class: "ast-load-error", role: "alertdialog", aria_label: "Unsaved changes",
                            p { class: "ast-muted",
                                if target.is_some() {
                                    "You have unsaved changes in this record. Leaving it will discard them. Your filters stay as they are."
                                } else {
                                    "You have unsaved changes in this record. Closing it will discard them. Your filters stay as they are."
                                }
                            }
                            div { class: "ast-form-actions",
                                button {
                                    class: "ast-btn",
                                    r#type: "button",
                                    onclick: move |_| keep_editing.call(()),
                                    "Keep editing"
                                }
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    r#type: "button",
                                    onclick: move |_| discard_close.call(()),
                                    "Discard changes"
                                }
                            }
                        }
                    }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Fail(error) => {
                            if record_unavailable(error) {
                                record_unavailable_block()
                            } else {
                                fail_block(error, retry_record)
                            }
                        },
                        View::Ready(Some(detail)) if selected_asset_detail(&want, (*got_record).as_ref()).is_some() => rsx! {
                            {asset_detail_view(detail, &holding_slug)}
                            AssignCustodyPanel {
                                key: "assign-{detail.asset.id}",
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("assign") != Some(&value) {
                                        panels.write().insert("assign".to_owned(), value);
                                    }
                                }),
                            }
                            ConditionCustodyPanel {
                                key: "condition-{detail.asset.id}",
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("condition") != Some(&value) {
                                        panels.write().insert("condition".to_owned(), value);
                                    }
                                }),
                            }
                            LinkCustodyPanel {
                                key: "link-{detail.asset.id}",
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("link") != Some(&value) {
                                        panels.write().insert("link".to_owned(), value);
                                    }
                                }),
                            }
                            RetireCustodyPanel {
                                key: "retire-request-{detail.asset.id}",
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                approve: false,
                                on_saved: refresh_record,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("retire-request") != Some(&value) {
                                        panels.write().insert("retire-request".to_owned(), value);
                                    }
                                }),
                            }
                            if detail.asset.state == "retirement_pending" {
                                RetireCustodyPanel {
                                    key: "retire-approve-{detail.asset.id}",
                                    port: AssignPort(assign_port.clone()),
                                    view: detail.clone(),
                                    approve: true,
                                    on_saved: refresh_record,
                                    on_dirty: Callback::new(move |value: bool| {
                                        let mut panels = dirty_panels;
                                        if panels.read().get("retire-approve") != Some(&value) {
                                            panels.write().insert("retire-approve".to_owned(), value);
                                        }
                                    }),
                                }
                            }
                            MaintenanceWorkPanel {
                                key: "maintenance-work-{detail.asset.id}",
                                holding_slug: holding_slug.clone(),
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("maintenance") != Some(&value) {
                                        panels.write().insert("maintenance".to_owned(), value);
                                    }
                                }),
                            }
                            DocPanel {
                                key: "asset-docs-{detail.asset.id}-v{detail.version}",
                                port: AssignPort(assign_port.clone()),
                                target_type: "asset".to_owned(),
                                target_id: detail.asset.id.clone(),
                                version: detail.version,
                                editable: detail.can_create && detail.register_settle_existing != Some(false),
                                title: "Asset photos and documents".to_owned(),
                                work: false,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("docs") != Some(&value) {
                                        panels.write().insert("docs".to_owned(), value);
                                    }
                                }),
                            }
                        },
                        View::Ready(Some(_)) => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Ready(None) => record_unavailable_block(),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssetRecord(port: Arc<dyn AssetsPort>, holding_slug: String, id: String) -> Element {
    let scope = port_scope(&holding_slug, &port, &id);
    rsx! {
        AssetRecordBodyView {
            key: "{scope}",
            port: AssignPort(port),
            holding_slug,
            id,
        }
    }
}

#[component]
fn AssetRecordBodyView(port: AssignPort, holding_slug: String, id: String) -> Element {
    AssetRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn AssetRecordBody(port: Arc<dyn AssetsPort>, holding_slug: String, id: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let want = id.clone();
    let record = use_resource(move || {
        let p = live_port.peek().clone();
        let want = want.clone();
        async move { p.get_asset_detail(&want).await }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut r = record;
        r.restart();
    }
    let assign_port = port.clone();
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let heading = record_heading(
        "Asset",
        &id,
        selected_asset_detail(&Some(id.clone()), (*got).as_ref()).is_some(),
    );
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Asset", &holding_slug)}
            section { class: "ast-card", aria_label: "Asset record",
                h2 { class: "ast-h2", "{heading}" }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => {
                        if record_unavailable(error) {
                            record_unavailable_block()
                        } else {
                            fail_block(error, retry)
                        }
                    },
                    View::Ready(Some(detail)) if selected_asset_detail(&Some(id.clone()), (*got).as_ref()).is_some() => rsx! {
                        {asset_detail_view(detail, &holding_slug)}
                        SupportIssuePanel {
                            key: "support-issue-{detail.asset.id}-v{detail.version}",
                            port: AssignPort(assign_port.clone()),
                            holding_slug: holding_slug.clone(),
                            asset_id: detail.asset.id.clone(),
                            version: detail.version,
                        }
                        AssignCustodyPanel {
                            key: "assign-{detail.asset.id}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                        ConditionCustodyPanel {
                            key: "condition-{detail.asset.id}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                        LinkCustodyPanel {
                            key: "link-{detail.asset.id}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                        RetireCustodyPanel {
                            key: "retire-request-{detail.asset.id}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            approve: false,
                            on_saved: refresh_record,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                        if detail.asset.state == "retirement_pending" {
                            RetireCustodyPanel {
                                key: "retire-approve-{detail.asset.id}",
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                approve: true,
                                on_saved: refresh_record,
                                on_dirty: Callback::new(|_: bool| {}),
                            }
                        }
                        MaintenanceWorkPanel {
                            key: "maintenance-work-{detail.asset.id}",
                            holding_slug: holding_slug.clone(),
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                        DocPanel {
                            key: "asset-docs-{detail.asset.id}-v{detail.version}",
                            port: AssignPort(assign_port.clone()),
                            target_type: "asset".to_owned(),
                            target_id: detail.asset.id.clone(),
                            version: detail.version,
                            editable: detail.can_create && detail.register_settle_existing != Some(false),
                            title: "Asset photos and documents".to_owned(),
                            work: false,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                    },
                    View::Ready(Some(_)) => record_unavailable_block(),
                    View::Ready(None) => rsx! {
                        div { class: "ast-empty", role: "status",
                            p { class: "ast-empty-title", "Asset not found in this workspace" }
                            p { class: "ast-muted", "It may belong to another workspace, or it may no longer exist." }
                        }
                    },
                }
            }
        }
    }
}

#[component]
fn DowntimePanel(port: AssignPort, holding_slug: String) -> Element {
    DowntimeEvidencePanel(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn DowntimeEvidencePanel(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let now_ms = erpx_client::now_ms().unwrap_or(0);
    let mut search_text = use_signal(String::new);
    let mut from_text = use_signal(move || datetime_input_text(downtime_default_from(now_ms)));
    let mut to_text = use_signal(move || datetime_input_text(now_ms));
    let mut current_query = use_signal(|| None::<DowntimeQuery>);
    let mut cursor_stack = use_signal(Vec::<Option<(i64, String)>>::new);
    let mut validation = use_signal(|| None::<String>);
    let mut picked_work = use_signal(|| None::<String>);
    let evidence = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            match current_query.read().clone() {
                Some(request) => p.list_downtime(&request).await,
                None => Ok(DowntimePage {
                    items: Vec::new(),
                    has_next: false,
                }),
            }
        }
    });
    let work_record = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            let want = picked_work.read().clone();
            match want {
                Some(id) => p.get_work_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut e = evidence;
        e.restart();
        let mut r = work_record;
        r.restart();
    }
    let got = evidence.read();
    let (page_items, page_has_next, list_error) = match view((*got).as_ref()) {
        View::Fail(error) => (Vec::new(), false, Some(error.clone())),
        View::Ready(page) => (page.items.clone(), page.has_next, None),
        View::Wait => (Vec::new(), false, None),
    };
    let submitted = current_query.read().is_some();
    let waiting = (*got).is_none() && submitted;
    let stack_now = cursor_stack.read().clone();
    let search_now = search_text.read().clone();
    let from_now = from_text.read().clone();
    let to_now = to_text.read().clone();
    let validation_now = validation.read().clone();
    let query_for_search = (search_now.clone(), from_now.clone(), to_now.clone());
    let retry = Callback::new(move |_: ()| {
        let mut resource = evidence;
        resource.restart();
    });
    let review = Callback::new(move |_: ()| {
        let (text, from, to) = query_for_search.clone();
        if let Some(message) = downtime_input_error(&from, &to, &text) {
            validation.set(Some(message.to_owned()));
            return;
        }
        let (Some(from_ms), Some(to_ms)) = (work_datetime_ms(&from), work_datetime_ms(&to)) else {
            validation.set(Some(
                "Enter valid window dates and times in UTC.".to_owned(),
            ));
            return;
        };
        validation.set(None);
        picked_work.set(None);
        cursor_stack.set(Vec::new());
        current_query.set(Some(DowntimeQuery {
            from_ms,
            to_ms,
            text: text.trim().to_owned(),
            limit: LIST_PAGE_SIZE as i32,
            cursor_ended_at: None,
            cursor_id: None,
            record_id: None,
        }));
        let mut resource = evidence;
        resource.restart();
    });
    let items_for_next = page_items.clone();
    let query_for_next = current_query.read().clone();
    let older = Callback::new(move |_: ()| {
        let Some((ended_at, id)) = downtime_next_cursor(&items_for_next) else {
            return;
        };
        let Some(mut request) = query_for_next.clone() else {
            return;
        };
        let previous = request
            .cursor_id
            .clone()
            .map(|cursor_id| (request.cursor_ended_at.unwrap_or(0), cursor_id));
        picked_work.set(None);
        cursor_stack.write().push(previous);
        request.cursor_ended_at = Some(ended_at);
        request.cursor_id = Some(id);
        current_query.set(Some(request));
        let mut resource = evidence;
        resource.restart();
    });
    let newer = Callback::new(move |_: ()| {
        let Some(mut request) = current_query.read().clone() else {
            return;
        };
        picked_work.set(None);
        let previous = cursor_stack.write().pop().unwrap_or(None);
        match previous {
            Some((ended_at, id)) => {
                request.cursor_ended_at = Some(ended_at);
                request.cursor_id = Some(id);
            }
            None => {
                request.cursor_ended_at = None;
                request.cursor_id = None;
            }
        }
        current_query.set(Some(request));
        let mut resource = evidence;
        resource.restart();
    });
    let rows: Vec<Row> = openable_downtime(&page_items)
        .iter()
        .map(|evidence| {
            let mut row = downtime_row(evidence);
            row.id = downtime_work_id(evidence);
            row
        })
        .collect();
    let want_work = picked_work.read().clone();
    let got_work = work_record.read();
    let heading = record_heading(
        "Downtime work",
        want_work.as_deref().unwrap_or_default(),
        selected_work_detail(&want_work, (*got_work).as_ref()).is_some(),
    );
    let retry_work = Callback::new(move |_: ()| {
        let mut r = work_record;
        r.restart();
    });
    let refresh_work = Callback::new(move |_: ()| {
        let mut r = work_record;
        r.restart();
    });
    let detail_port = port.clone();
    rsx! {
        div { class: "ast-assign", aria_label: "Downtime evidence",
            h3 { class: "ast-h3", "Downtime evidence" }
            p { class: "ast-muted", "Completed and cancelled work with recorded downtime, newest first. Times are UTC. Open an entry to review its work history and spare parts issued. Your permission is checked again when evidence loads." }
            label { class: "ast-form-label", r#for: "ast-downtime-search",
                "Search work or asset"
                input {
                    id: "ast-downtime-search",
                    class: "ast-input",
                    value: "{search_now}",
                    oninput: move |event| search_text.set(event.value()),
                }
            }
            label { class: "ast-form-label", r#for: "ast-downtime-from",
                "Window start (UTC)"
                input {
                    id: "ast-downtime-from",
                    class: "ast-input",
                    r#type: "datetime-local",
                    value: "{from_now}",
                    oninput: move |event| from_text.set(event.value()),
                }
            }
            label { class: "ast-form-label", r#for: "ast-downtime-to",
                "Window end (UTC)"
                input {
                    id: "ast-downtime-to",
                    class: "ast-input",
                    r#type: "datetime-local",
                    value: "{to_now}",
                    oninput: move |event| to_text.set(event.value()),
                }
            }
            if let Some(message) = &validation_now {
                p { class: "ast-error", role: "alert", "{message}" }
            }
            div { class: "ast-form-actions",
                button {
                    class: "ast-btn",
                    r#type: "button",
                    disabled: waiting,
                    onclick: move |_| review.call(()),
                    "Review downtime evidence"
                }
            }
            if !submitted {
                p { class: "ast-muted", "Choose a window and search to review recorded downtime." }
            }
            if waiting {
                p { class: "ast-muted", "Loading…" }
            }
            if let Some(error) = &list_error {
                {fail_block(error, retry)}
            }
            if submitted && !waiting && list_error.is_none() {
                if rows.is_empty() {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No downtime evidence in this window" }
                        p { class: "ast-muted", "Try a wider window or different search text." }
                    }
                }
                div { class: "ast-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want_work.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                            aria_pressed: if want_work.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked_work.set(Some(row.id.clone())),
                            span {
                                span { class: "ast-row-title", "{row.title}" }
                                span { class: "ast-row-sub", "{row.sub}" }
                            }
                            span { class: "ast-row-amount", "{row.amount}" }
                        }
                    }
                }
                if let Some(_work_id) = &want_work {
                    div { class: "ast-detail-head",
                        h3 { class: "ast-h3", "{heading}" }
                        button {
                            class: "ast-btn ast-btn-ghost ast-clear",
                            onclick: move |_| picked_work.set(None),
                            "Clear"
                        }
                    }
                    match view((*got_work).as_ref()) {
                        View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Fail(error) => {
                            if record_unavailable(error) {
                                record_unavailable_block()
                            } else {
                                fail_block(error, retry_work)
                            }
                        },
                        View::Ready(Some(detail)) if selected_work_detail(&want_work, (*got_work).as_ref()).is_some() => rsx! {
                            {work_detail_view(detail)}
                            WorkActionPanel {
                                key: "downtime-work-actions-{detail.work.id}-v{detail.work.version}",
                                port: AssignPort(detail_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_work,
                                on_dirty: Callback::new(|_: bool| {}),
                            }
                            SpareJournalPanel {
                                key: "spare-journals-{detail.work.id}-v{detail.work.version}",
                                port: AssignPort(detail_port.clone()),
                                holding_slug: holding_slug.clone(),
                                work_id: detail.work.id.clone(),
                            }
                            DocPanel {
                                key: "work-docs-{detail.work.id}-v{detail.work.version}",
                                port: AssignPort(detail_port.clone()),
                                target_type: "maintenance_work".to_owned(),
                                target_id: detail.work.id.clone(),
                                version: detail.work.version,
                                editable: detail.can_create && detail.maintenance_settle_existing != Some(false),
                                title: "Maintenance files".to_owned(),
                                work: true,
                                on_dirty: Callback::new(|_: bool| {}),
                            }
                        },
                        View::Ready(Some(_)) => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Ready(None) => not_found("Downtime work not found"),
                    }
                }
                if page_has_next || !stack_now.is_empty() {
                    div { class: "ast-more",
                        if !stack_now.is_empty() {
                            button {
                                class: "ast-btn ast-btn-ghost",
                                r#type: "button",
                                onclick: move |_| newer.call(()),
                                "Newer evidence"
                            }
                        }
                        if page_has_next {
                            button {
                                class: "ast-btn ast-btn-ghost",
                                r#type: "button",
                                onclick: move |_| older.call(()),
                                "Older evidence"
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn WorkList(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    WorkListStatus(port, holding_slug, String::new())
}

pub fn holding_slug_ok(holding_slug: &str) -> bool {
    !holding_slug.is_empty()
        && holding_slug.len() <= 128
        && holding_slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

pub fn WorkListStatus(port: Arc<dyn AssetsPort>, holding_slug: String, status: String) -> Element {
    let status = status.trim().to_owned();
    if !holding_slug_ok(&holding_slug) {
        return rsx! {
            div { class: "ast-root",
                style { "{CSS}" }
                {head("Maintenance", &holding_slug)}
                section { class: "ast-card", aria_label: "Maintenance",
                    {record_unavailable_block()}
                }
            }
        };
    }
    let scope = port_scope(&holding_slug, &port, &format!("status:{status}"));
    rsx! {
        WorkListBodyView {
            key: "{scope}",
            port: AssignPort(port),
            holding_slug,
            status,
        }
    }
}

#[component]
fn WorkListBodyView(port: AssignPort, holding_slug: String, status: String) -> Element {
    WorkListBody(port.0, holding_slug, status)
}

#[allow(non_snake_case)]
fn WorkListBody(port: Arc<dyn AssetsPort>, holding_slug: String, status: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let list = use_resource(move || {
        let p = live_port.peek().clone();
        async move { p.list_work().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut dirty_panels = use_signal(|| BTreeMap::<String, bool>::new());
    let mut pending_close = use_signal(|| None::<Option<String>>);
    let mut shown = use_signal(|| LIST_PAGE_SIZE);
    let mut term = use_signal(String::new);
    let mut state = use_signal(|| status.clone());
    let mut priority = use_signal(String::new);
    let record = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_work_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let open_port = port.clone();
    let workspace = use_resource(move || {
        let p = live_port.peek().clone();
        async move { p.get_work_workspace().await }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut w = workspace;
        w.restart();
    }
    let got = list.read();
    let shown_now = *shown.read();
    let term_now = term.read().clone();
    let state_now = state.read().clone();
    let priority_now = priority.read().clone();
    let (rows, total, filtered_total, list_error, states, priorities) =
        match view((*got).as_ref()) {
            View::Ready(page) => (
                work_page_rows_filtered(page, &term_now, &state_now, &priority_now, shown_now),
                page.items.len(),
                matching_work(page, &term_now, &state_now, &priority_now).len(),
                None,
                work_states(page),
                work_priorities(page),
            ),
            View::Fail(error) => (Vec::new(), 0, 0, Some(error.clone()), Vec::new(), Vec::new()),
            View::Wait => (Vec::new(), 0, 0, None, Vec::new(), Vec::new()),
        };
    let visible = shown_count(filtered_total, shown_now);
    let waiting = (*got).is_none();
    let ready = matches!(view((*got).as_ref()), View::Ready(_));
    let got_record = record.read();
    let picked_now = picked.read().clone();
    let want = work_pick_after_detail(
        &kept_work_drawer_pick(
            &picked_now,
            &rows,
            ready,
            drawer_dirty(&dirty_panels.read().clone()),
            match (*got_record).as_ref() {
                Some(Ok(Some(detail))) => Some(detail),
                _ => None,
            },
        ),
        (*got_record).as_ref(),
    );
    let heading = record_heading(
        "Work",
        want.as_deref().unwrap_or_default(),
        selected_work_detail(&want, (*got_record).as_ref()).is_some(),
    );
    let mut scope_denied = use_signal(|| false);
    use_effect(move || {
        let raw = picked.read().clone();
        let detail = record.read();
        let settled = work_pick_after_detail(&raw, (*detail).as_ref());
        if raw.is_some() && settled.is_none() {
            let mut current = picked;
            if current.read().is_some() {
                current.set(None);
            }
            let mut panels = dirty_panels;
            panels.write().clear();
            let mut pending = pending_close;
            pending.set(None);
            let mut denied = scope_denied;
            if !*denied.read() {
                denied.set(true);
            }
        } else if settled.is_some() {
            let mut denied = scope_denied;
            if *denied.read() {
                denied.set(false);
            }
        }
    });
    let request_switch = Callback::new(move |target: Option<String>| {
        if same_pick(&picked.read().clone(), &target) {
            return;
        }
        if let Some(held) =
            guard_close(drawer_dirty(&dirty_panels.read().clone()), target.clone())
        {
            pending_close.set(Some(held));
        } else {
            picked.set(target);
        }
    });
    let keep_editing = Callback::new(move |_: ()| {
        pending_close.set(None);
    });
    let discard_switch = Callback::new(move |_: ()| {
        let target = pending_close.read().clone().flatten();
        let current = picked.read().clone();
        picked.set(target.clone());
        pending_close.set(None);
        if discard_clears(&current, &target) {
            dirty_panels.write().clear();
        }
    });
    let pending_now = pending_close.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_record = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut w = workspace;
        w.restart();
    });
    let got_workspace = workspace.read();
    let retry_workspace = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let refresh_open = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut w = workspace;
        w.restart();
    });
    let downtime_port = port.clone();
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Maintenance", &holding_slug)}
            section { class: "ast-card", aria_label: "Maintenance",
                h2 { class: "ast-h2", "Maintenance" }
                if waiting {
                    p { class: "ast-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && total == 0 {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No work yet" }
                        p { class: "ast-muted", "Opened work orders will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 {
                    label { class: "ast-form-label", r#for: "ast-work-search",
                        "Search work"
                        input {
                            id: "ast-work-search",
                            class: "ast-input",
                            value: "{term_now}",
                            oninput: move |event| {
                                term.set(event.value());
                                shown.set(LIST_PAGE_SIZE);
                            },
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-work-state",
                        "State"
                        select {
                            id: "ast-work-state",
                            class: "ast-input",
                            value: "{state_now}",
                            onchange: move |event| {
                                state.set(event.value());
                                shown.set(LIST_PAGE_SIZE);
                            },
                            option { value: "", "All states" }
                            for option in states.clone() {
                                option { key: "wst-{option}", value: "{option}", "{option}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-work-priority",
                        "Priority"
                        select {
                            id: "ast-work-priority",
                            class: "ast-input",
                            value: "{priority_now}",
                            onchange: move |event| {
                                priority.set(event.value());
                                shown.set(LIST_PAGE_SIZE);
                            },
                            option { value: "", "All priorities" }
                            for option in priorities.clone() {
                                option { key: "wpr-{option}", value: "{option}", "{option}" }
                            }
                        }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 && filtered_total == 0 {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No work matches these filters" }
                        p { class: "ast-muted", "Try another search or filter." }
                    }
                }
                div { class: "ast-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| request_switch.call(Some(row.id.clone())),
                            span {
                                span { class: "ast-row-title", "{row.title}" }
                                span { class: "ast-row-sub", "{row.sub}" }
                            }
                            span { class: "ast-row-amount", "{row.amount}" }
                        }
                    }
                }
                if !waiting && list_error.is_none() && has_next_page(filtered_total, shown_now) {
                    div { class: "ast-more",
                        button {
                            class: "ast-btn ast-btn-ghost",
                            onclick: move |_| {
                                let next = next_shown(filtered_total, *shown.read());
                                shown.set(next);
                            },
                            "Load next page"
                        }
                        p { class: "ast-muted", "Showing {visible} of {filtered_total}" }
                    }
                }
            }
            section { class: "ast-card", aria_label: "Open work order",
                match view((*got_workspace).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_workspace),
                    View::Ready(workspace) => rsx! {
                        OpenWorkPanel {
                            port: AssignPort(open_port.clone()),
                            view: workspace.clone(),
                            prefix: "work-list",
                            on_saved: refresh_open,
                        }
                    },
                }
            }
            section { class: "ast-card", aria_label: "Downtime evidence",
                DowntimePanel {
                    port: AssignPort(downtime_port.clone()),
                    holding_slug: holding_slug.clone(),
                }
            }
            if *scope_denied.read() {
                {record_unavailable_block()}
            }
            if let Some(_id) = &want {
                section { class: "ast-card", aria_label: "Work record",
                    div { class: "ast-detail-head",
                        h2 { class: "ast-h2", "{heading}" }
                        button {
                            class: "ast-btn ast-btn-ghost ast-clear",
                            onclick: move |_| request_switch.call(None),
                            "Clear"
                        }
                    }
                    if let Some(target) = &pending_now {
                        div { class: "ast-load-error", role: "alertdialog", aria_label: "Unsaved changes",
                            p { class: "ast-muted",
                                if target.is_some() {
                                    "You have unsaved changes in this work record. Leaving it will discard them. Your filters stay as they are."
                                } else {
                                    "You have unsaved changes in this work record. Closing it will discard them. Your filters stay as they are."
                                }
                            }
                            div { class: "ast-form-actions",
                                button {
                                    class: "ast-btn",
                                    r#type: "button",
                                    onclick: move |_| keep_editing.call(()),
                                    "Keep editing"
                                }
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    r#type: "button",
                                    onclick: move |_| discard_switch.call(()),
                                    "Discard changes"
                                }
                            }
                        }
                    }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Fail(error) => {
                            if record_unavailable(error) {
                                record_unavailable_block()
                            } else {
                                fail_block(error, retry_record)
                            }
                        },
                        View::Ready(Some(detail)) if selected_work_detail(&want, (*got_record).as_ref()).is_some() => rsx! {
                            {work_detail_view(detail)}
                            WorkActionPanel {
                                key: "work-actions-{detail.work.id}-v{detail.work.version}",
                                port: AssignPort(open_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("actions") != Some(&value) {
                                        panels.write().insert("actions".to_owned(), value);
                                    }
                                }),
                            }
                            SpareJournalPanel {
                                key: "spare-journals-{detail.work.id}-v{detail.work.version}",
                                port: AssignPort(open_port.clone()),
                                holding_slug: holding_slug.clone(),
                                work_id: detail.work.id.clone(),
                            }
                            DocPanel {
                                key: "work-docs-{detail.work.id}-v{detail.work.version}",
                                port: AssignPort(open_port.clone()),
                                target_type: "maintenance_work".to_owned(),
                                target_id: detail.work.id.clone(),
                                version: detail.work.version,
                                editable: detail.can_create && detail.maintenance_settle_existing != Some(false),
                                title: "Maintenance files".to_owned(),
                                work: true,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("docs") != Some(&value) {
                                        panels.write().insert("docs".to_owned(), value);
                                    }
                                }),
                            }
                        },
                        View::Ready(Some(_)) => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Ready(None) => not_found("Work not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn WorkRecord(port: Arc<dyn AssetsPort>, holding_slug: String, id: String) -> Element {
    let scope = port_scope(&holding_slug, &port, &id);
    rsx! {
        WorkRecordBodyView {
            key: "{scope}",
            port: AssignPort(port),
            holding_slug,
            id,
        }
    }
}

#[component]
fn WorkRecordBodyView(port: AssignPort, holding_slug: String, id: String) -> Element {
    WorkRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn WorkRecordBody(port: Arc<dyn AssetsPort>, holding_slug: String, id: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let want = id.clone();
    let record = use_resource(move || {
        let p = live_port.peek().clone();
        let want = want.clone();
        async move { p.get_work_detail(&want).await }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut r = record;
        r.restart();
    }
    let assign_port = port.clone();
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let heading = record_heading(
        "Work",
        &id,
        selected_work_detail(&Some(id.clone()), (*got).as_ref()).is_some(),
    );
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Work", &holding_slug)}
            section { class: "ast-card", aria_label: "Work record",
                h2 { class: "ast-h2", "{heading}" }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => {
                        if record_unavailable(error) {
                            record_unavailable_block()
                        } else {
                            fail_block(error, retry)
                        }
                    },
                    View::Ready(Some(detail)) if selected_work_detail(&Some(id.clone()), (*got).as_ref()).is_some() => rsx! {
                        {work_detail_view(detail)}
                        WorkActionPanel {
                            key: "work-actions-{detail.work.id}-v{detail.work.version}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                        SpareJournalPanel {
                            key: "spare-journals-{detail.work.id}-v{detail.work.version}",
                            port: AssignPort(assign_port.clone()),
                            holding_slug: holding_slug.clone(),
                            work_id: detail.work.id.clone(),
                        }
                        DocPanel {
                            key: "work-docs-{detail.work.id}-v{detail.work.version}",
                            port: AssignPort(assign_port.clone()),
                            target_type: "maintenance_work".to_owned(),
                            target_id: detail.work.id.clone(),
                            version: detail.work.version,
                            editable: detail.can_create && detail.maintenance_settle_existing != Some(false),
                            title: "Maintenance files".to_owned(),
                            work: true,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                    },
                    View::Ready(Some(_)) => record_unavailable_block(),
                    View::Ready(None) => record_unavailable_block(),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PlanList(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let scope = port_scope(&holding_slug, &port, "");
    rsx! {
        PlanListBodyView {
            key: "{scope}",
            port: AssignPort(port),
            holding_slug,
        }
    }
}

#[component]
fn PlanListBodyView(port: AssignPort, holding_slug: String) -> Element {
    PlanListBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn PlanListBody(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let list = use_resource(move || {
        let p = live_port.peek().clone();
        async move { p.list_plans().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut open = use_signal(|| None::<String>);
    let mut dirty_panels = use_signal(|| BTreeMap::<String, bool>::new());
    let mut pending_close = use_signal(|| None::<Option<String>>);
    let mut shown = use_signal(|| LIST_PAGE_SIZE);
    let mut term = use_signal(String::new);
    let mut state = use_signal(String::new);
    let mut priority = use_signal(String::new);
    let record = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_plan_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let create_port = port.clone();
    let workspace = use_resource(move || {
        let p = live_port.peek().clone();
        async move { p.get_work_workspace().await }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut w = workspace;
        w.restart();
    }
    let got = list.read();
    let shown_now = *shown.read();
    let term_now = term.read().clone();
    let state_now = state.read().clone();
    let priority_now = priority.read().clone();
    let (rows, total, filtered_total, list_error, states, priorities) =
        match view((*got).as_ref()) {
            View::Ready(page) => (
                plan_page_rows_filtered(page, &term_now, &state_now, &priority_now, shown_now),
                page.items.len(),
                matching_plans(page, &term_now, &state_now, &priority_now).len(),
                None,
                plan_states(page),
                plan_priorities(page),
            ),
            View::Fail(error) => (Vec::new(), 0, 0, Some(error.clone()), Vec::new(), Vec::new()),
            View::Wait => (Vec::new(), 0, 0, None, Vec::new(), Vec::new()),
        };
    let visible = shown_count(filtered_total, shown_now);
    let waiting = (*got).is_none();
    let ready = matches!(view((*got).as_ref()), View::Ready(_));
    let got_record = record.read();
    let picked_now = picked.read().clone();
    let detail_confirms = match (*got_record).as_ref() {
        Some(Ok(Some(detail))) => picked_now.as_ref() == Some(&detail.plan.id),
        _ => false,
    };
    let want = plan_pick_after_detail(
        &kept_drawer_pick(
            &picked_now,
            &rows,
            ready,
            drawer_dirty(&dirty_panels.read().clone()),
            detail_confirms,
        ),
        (*got_record).as_ref(),
    );
    let mut scope_denied = use_signal(|| false);
    use_effect(move || {
        let raw = picked.read().clone();
        let detail = record.read();
        let settled = plan_pick_after_detail(&raw, (*detail).as_ref());
        if raw.is_some() && settled.is_none() {
            let mut current = picked;
            if current.read().is_some() {
                current.set(None);
            }
            let mut current_open = open;
            if current_open.read().is_some() {
                current_open.set(None);
            }
            let mut panels = dirty_panels;
            panels.write().clear();
            let mut pending = pending_close;
            pending.set(None);
            let mut denied = scope_denied;
            if !*denied.read() {
                denied.set(true);
            }
        } else if settled.is_some() {
            let mut denied = scope_denied;
            if *denied.read() {
                denied.set(false);
            }
        }
    });
    let close_overlay = Callback::new(move |_: ()| {
        let target = plan_focus_after_close(&picked.read().clone(), &open.read().clone());
        if let Some(held) =
            guard_close(drawer_dirty(&dirty_panels.read().clone()), target.clone())
        {
            pending_close.set(Some(held));
        } else {
            open.set(None);
            if let Some(target) = target {
                focus_plan_row(&target);
            }
        }
    });
    let keep_editing = Callback::new(move |_: ()| {
        pending_close.set(None);
    });
    let discard_close = Callback::new(move |_: ()| {
        let target = pending_close.read().clone().flatten();
        let current = open.read().clone();
        pending_close.set(None);
        dirty_panels.write().clear();
        if matches!(&target, Some(id) if current.as_ref() != Some(id)) {
            picked.set(target.clone());
            open.set(target);
        } else {
            open.set(None);
            if let Some(target) = target {
                focus_plan_row(&target);
            }
        }
    });
    let pending_now = pending_close.read().clone();
    let overlay_id = plan_overlay_id(&want, &open.read().clone());
    let heading = record_heading(
        "Plan",
        overlay_id.as_deref().unwrap_or_default(),
        selected_plan_detail(&overlay_id, (*got_record).as_ref()).is_some(),
    );
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_record = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut w = workspace;
        w.restart();
    });
    let got_workspace = workspace.read();
    let retry_workspace = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let refresh_create = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut w = workspace;
        w.restart();
    });
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Preventive plans", &holding_slug)}
            section { class: "ast-card", aria_label: "Preventive plans",
                h2 { class: "ast-h2", "Preventive plans" }
                if waiting {
                    p { class: "ast-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && total == 0 {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No preventive plans yet" }
                        p { class: "ast-muted", "Created plans will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 {
                    label { class: "ast-form-label", r#for: "ast-plan-search",
                        "Search plans"
                        input {
                            id: "ast-plan-search",
                            class: "ast-input",
                            value: "{term_now}",
                            oninput: move |event| {
                                term.set(event.value());
                                shown.set(LIST_PAGE_SIZE);
                            },
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-plan-state",
                        "State"
                        select {
                            id: "ast-plan-state",
                            class: "ast-input",
                            value: "{state_now}",
                            onchange: move |event| {
                                state.set(event.value());
                                shown.set(LIST_PAGE_SIZE);
                            },
                            option { value: "", "All states" }
                            for option in states.clone() {
                                option { key: "pst-{option}", value: "{option}", "{option}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-plan-priority",
                        "Priority"
                        select {
                            id: "ast-plan-priority",
                            class: "ast-input",
                            value: "{priority_now}",
                            onchange: move |event| {
                                priority.set(event.value());
                                shown.set(LIST_PAGE_SIZE);
                            },
                            option { value: "", "All priorities" }
                            for option in priorities.clone() {
                                option { key: "ppr-{option}", value: "{option}", "{option}" }
                            }
                        }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 && filtered_total == 0 {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No preventive plans match these filters" }
                        p { class: "ast-muted", "Try another search or filter." }
                    }
                }
                div { class: "ast-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            id: plan_row_dom_id(&row.id),
                            class: if want.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            aria_haspopup: "dialog",
                            onclick: move |_| {
                                let target = Some(row.id.clone());
                                if same_pick(&open.read().clone(), &target) {
                                    return;
                                }
                                if open.read().is_some() {
                                    if let Some(held) = guard_close(
                                        drawer_dirty(&dirty_panels.read().clone()),
                                        target.clone(),
                                    ) {
                                        pending_close.set(Some(held));
                                        return;
                                    }
                                }
                                picked.set(target.clone());
                                open.set(target);
                            },
                            span {
                                span { class: "ast-row-title", "{row.title}" }
                                span { class: "ast-row-sub", "{row.sub}" }
                            }
                            span { class: "ast-row-amount", "{row.amount}" }
                        }
                    }
                }
                if !waiting && list_error.is_none() && has_next_page(filtered_total, shown_now) {
                    div { class: "ast-more",
                        button {
                            class: "ast-btn ast-btn-ghost",
                            onclick: move |_| {
                                let next = next_shown(filtered_total, *shown.read());
                                shown.set(next);
                            },
                            "Load next page"
                        }
                        p { class: "ast-muted", "Showing {visible} of {filtered_total}" }
                    }
                }
            }
            section { class: "ast-card", aria_label: "Create preventive plan",
                match view((*got_workspace).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_workspace),
                    View::Ready(workspace) => rsx! {
                        CreatePlanPanel {
                            port: AssignPort(create_port.clone()),
                            view: workspace.clone(),
                            prefix: "plan-list",
                            on_saved: refresh_create,
                        }
                    },
                }
            }
            if *scope_denied.read() {
                {record_unavailable_block()}
            }
            if let Some(_id) = &overlay_id {
                button {
                    class: "ast-plan-scrim",
                    type: "button",
                    aria_label: "Close preventive plan record",
                    onclick: move |_| close_overlay.call(()),
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Escape) {
                            close_overlay.call(());
                        }
                    },
                }
                section { class: "ast-plan-overlay ast-card", role: "dialog", aria_modal: "true", aria_label: "Preventive plan record",
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Escape) {
                            close_overlay.call(());
                        }
                    },
                    style { "{PLAN_OVERLAY_CSS}" }
                    div { class: "ast-detail-head",
                        h2 { class: "ast-h2", "{heading}" }
                        button {
                            class: "ast-btn ast-btn-ghost ast-clear",
                            type: "button",
                            autofocus: true,
                            onclick: move |_| close_overlay.call(()),
                            "Close"
                        }
                    }
                    if let Some(_target) = &pending_now {
                        div { class: "ast-load-error", role: "alertdialog", aria_label: "Unsaved changes",
                            p { class: "ast-muted",
                                "You have unsaved changes in this plan record. Closing it will discard them."
                            }
                            div { class: "ast-form-actions",
                                button {
                                    class: "ast-btn",
                                    r#type: "button",
                                    onclick: move |_| keep_editing.call(()),
                                    "Keep editing"
                                }
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    r#type: "button",
                                    onclick: move |_| discard_close.call(()),
                                    "Discard changes"
                                }
                            }
                        }
                    }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Fail(error) => {
                            if record_unavailable(error) {
                                record_unavailable_block()
                            } else {
                                fail_block(error, retry_record)
                            }
                        },
                        View::Ready(Some(detail)) if selected_plan_detail(&overlay_id, (*got_record).as_ref()).is_some() => rsx! {
                            {plan_detail_view(detail)}
                            RevisePlanPanel {
                                key: "plan-revise-{detail.plan.id}-v{detail.plan.version}",
                                port: AssignPort(create_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("revise") != Some(&value) {
                                        panels.write().insert("revise".to_owned(), value);
                                    }
                                }),
                            }
                            PlanActionPanel {
                                key: "plan-actions-{detail.plan.id}-v{detail.plan.version}",
                                port: AssignPort(create_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("actions") != Some(&value) {
                                        panels.write().insert("actions".to_owned(), value);
                                    }
                                }),
                            }
                            GeneratedWorkPanel {
                                key: "generated-work-{detail.plan.id}-v{detail.plan.version}",
                                port: AssignPort(create_port.clone()),
                                holding_slug: holding_slug.clone(),
                                view: detail.clone(),
                                on_saved: refresh_record,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("generated") != Some(&value) {
                                        panels.write().insert("generated".to_owned(), value);
                                    }
                                }),
                            }
                        },
                        View::Ready(Some(_)) => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Ready(None) => not_found("Preventive plan not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PlanRecord(port: Arc<dyn AssetsPort>, holding_slug: String, id: String) -> Element {
    let scope = port_scope(&holding_slug, &port, &id);
    rsx! {
        PlanRecordBodyView {
            key: "{scope}",
            port: AssignPort(port),
            holding_slug,
            id,
        }
    }
}

#[component]
fn PlanRecordBodyView(port: AssignPort, holding_slug: String, id: String) -> Element {
    PlanRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn PlanRecordBody(port: Arc<dyn AssetsPort>, holding_slug: String, id: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let want = id.clone();
    let record = use_resource(move || {
        let p = live_port.peek().clone();
        let want = want.clone();
        async move { p.get_plan_detail(&want).await }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut r = record;
        r.restart();
    }
    let assign_port = port.clone();
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let heading = record_heading(
        "Plan",
        &id,
        selected_plan_detail(&Some(id.clone()), (*got).as_ref()).is_some(),
    );
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Preventive plan", &holding_slug)}
            section { class: "ast-card", aria_label: "Preventive plan record",
                h2 { class: "ast-h2", "{heading}" }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => {
                        if record_unavailable(error) {
                            record_unavailable_block()
                        } else {
                            fail_block(error, retry)
                        }
                    },
                    View::Ready(Some(detail)) if selected_plan_detail(&Some(id.clone()), (*got).as_ref()).is_some() => rsx! {
                        {plan_detail_view(detail)}
                        RevisePlanPanel {
                            key: "plan-revise-{detail.plan.id}-v{detail.plan.version}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                        PlanActionPanel {
                            key: "plan-actions-{detail.plan.id}-v{detail.plan.version}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                        GeneratedWorkPanel {
                            key: "generated-work-{detail.plan.id}-v{detail.plan.version}",
                            port: AssignPort(assign_port.clone()),
                            holding_slug: holding_slug.clone(),
                            view: detail.clone(),
                            on_saved: refresh_record,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                    },
                    View::Ready(Some(_)) => record_unavailable_block(),
                    View::Ready(None) => record_unavailable_block(),
                }
            }
        }
    }
}

pub const RECORD_UNAVAILABLE_TEXT: &str =
    "This record is unavailable in your current work scope.";

pub fn record_sections(kind: &str) -> Vec<&'static str> {
    match kind {
        "asset" | "maintenance" | "maintenance_plan" => vec!["overview"],
        _ => Vec::new(),
    }
}

pub fn record_section(kind: &str, requested: Option<&str>) -> Option<&'static str> {
    let sections = record_sections(kind);
    if sections.is_empty() {
        return None;
    }
    let picked = requested.map(str::trim).filter(|value| !value.is_empty());
    match picked {
        None => Some("overview"),
        Some(value) => sections.into_iter().find(|section| *section == value),
    }
}

pub fn record_id_ok(id: &str) -> bool {
    !id.trim().is_empty()
}

pub fn record_unavailable(error: &AssetsError) -> bool {
    matches!(error, AssetsError::Forbidden | AssetsError::NotFound)
}

pub const WORK_ROLE_CHANGED_TEXT: &str =
    "Your access or selected role changed. Review the current choices and choose again.";
pub const WORK_ROLE_NONE_TEXT: &str =
    "No current role and package can open this page. Return to Apps to choose a workspace.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleOption {
    pub assignment_id: String,
    pub assignment_version: i64,
    pub label: String,
    pub purchase_purpose: String,
    pub source_record: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleChoices {
    pub company_id: String,
    pub company_name: String,
    pub revision: i64,
    pub selected_id: Option<String>,
    pub target: Option<String>,
    pub options: Vec<WorkRoleOption>,
}

pub enum WorkRoleView<'a> {
    Denied,
    Wait,
    SignIn,
    Empty,
    Fail(&'a AssetsError),
    Redirect(String),
    Ready(&'a WorkRoleChoices),
}

fn work_role_id_ok(value: &str) -> bool {
    !value.trim().is_empty() && value.chars().count() <= 128
}

pub fn work_role_access_label(
    purpose: &str,
    source_record: bool,
    th: bool,
) -> Option<&'static str> {
    if source_record {
        return Some(if th {
            "เฉพาะงานที่ได้รับสิทธิ์"
        } else {
            "Authorized work"
        });
    }
    match purpose {
        "new-work" => None,
        "history" => Some(if th {
            "ประวัติเท่านั้น"
        } else {
            "History only"
        }),
        _ => Some(if th {
            "งานเดิมและประวัติ"
        } else {
            "Existing work and history"
        }),
    }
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
                && option.assignment_version > 0
                && !option.label.trim().is_empty()
        })
        .cloned()
        .collect()
}

pub fn work_role_launch_path(company_id: &str, target: &str) -> String {
    format!(
        "/launch?companyId={}&next={}",
        erpx_client::wire::escape(company_id),
        erpx_client::wire::escape(target)
    )
}

pub fn work_role_choose_path(company_id: &str, target: &str, access_changed: bool) -> String {
    let base = format!(
        "/choose-work-role?companyId={}&next={}",
        erpx_client::wire::escape(company_id),
        erpx_client::wire::escape(target)
    );
    if access_changed {
        format!("{base}&notice=access-changed")
    } else {
        base
    }
}

pub fn work_role_sign_in_path(company_id: &str, target: &str) -> String {
    format!(
        "/sso/start?next={}",
        erpx_client::wire::escape(&work_role_launch_path(company_id, target))
    )
}

pub fn work_role_launch_action(holding_routing: bool, audience: &str) -> String {
    if holding_routing && !audience.trim().is_empty() {
        format!("/launch?app={}", erpx_client::wire::escape(audience.trim()))
    } else {
        "/launch".to_owned()
    }
}

pub fn work_role_view<'a>(
    valid_input: bool,
    notice_access_changed: bool,
    company_id: &str,
    target: &str,
    result: Option<&'a Result<WorkRoleChoices, AssetsError>>,
) -> WorkRoleView<'a> {
    if !valid_input {
        return WorkRoleView::Denied;
    }
    match result {
        None => WorkRoleView::Wait,
        Some(Err(AssetsError::Unauthorized)) => WorkRoleView::SignIn,
        Some(Err(AssetsError::Forbidden | AssetsError::NotFound)) => WorkRoleView::Empty,
        Some(Err(error)) => WorkRoleView::Fail(error),
        Some(Ok(choices)) => {
            let live = choices
                .target
                .as_deref()
                .is_some_and(|value| !value.is_empty());
            if work_role_visible(choices, company_id).is_empty() {
                WorkRoleView::Empty
            } else if live && !notice_access_changed {
                WorkRoleView::Redirect(work_role_launch_path(company_id, target))
            } else {
                WorkRoleView::Ready(choices)
            }
        }
    }
}

#[allow(non_snake_case)]
#[allow(clippy::too_many_arguments)]
pub fn ChooseWorkRole(
    valid_input: bool,
    notice_access_changed: bool,
    holding_routing: bool,
    audience: String,
    company_id: String,
    target: String,
    apps_href: String,
    product_label: String,
    th: bool,
    choices: Option<Result<WorkRoleChoices, AssetsError>>,
) -> Element {
    let view = work_role_view(
        valid_input,
        notice_access_changed,
        &company_id,
        &target,
        choices.as_ref(),
    );
    let heading = if th {
        "เลือกบทบาททำงาน"
    } else {
        "Choose a work role"
    };
    let instruction = if th {
        "เลือกบทบาทที่จะใช้ในพื้นที่ทำงานนี้"
    } else {
        "Choose the role to use in this workspace."
    };
    let changed_text = if th {
        "สิทธิ์หรือบทบาทเปลี่ยนไป โปรดตรวจรายการล่าสุดและเลือกอีกครั้ง"
    } else {
        WORK_ROLE_CHANGED_TEXT
    };
    let none_text = if th {
        "ไม่มีบทบาทและแพ็กเกจที่พร้อมใช้สำหรับหน้านี้ โปรดกลับไปเลือกพื้นที่ทำงาน"
    } else {
        WORK_ROLE_NONE_TEXT
    };
    let submit_text = if th { "ใช้บทบาทนี้" } else { "Use this role" };
    let sign_in_text = if th { "เข้าสู่ระบบ" } else { "Sign in" };
    let sign_in_path = work_role_sign_in_path(&company_id, &target);
    let is_sign_in = matches!(view, WorkRoleView::SignIn);
    let is_empty = matches!(view, WorkRoleView::Empty);
    let launch_action = work_role_launch_action(holding_routing, &audience);
    let (state_text, redirect_now, choices_now) = match view {
        WorkRoleView::Denied => (Some(error_line(&AssetsError::NotFound)), None, None),
        WorkRoleView::Wait => (Some("Loading…".to_owned()), None, None),
        WorkRoleView::SignIn => (Some(SIGN_IN_TEXT.to_owned()), None, None),
        WorkRoleView::Empty => (Some(none_text.to_owned()), None, None),
        WorkRoleView::Fail(error) => (Some(error_line(error)), None, None),
        WorkRoleView::Redirect(path) => (None, Some(path), None),
        WorkRoleView::Ready(choices) => (None, None, Some(choices.clone())),
    };
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head(heading, &audience)}
            if let Some(text) = &state_text {
                p { class: "ast-muted", role: "alert", "{text}" }
            }
            if is_sign_in {
                a { class: "ast-btn ast-btn-ghost", href: "{sign_in_path}", "{sign_in_text}" }
            }
            if is_empty && !apps_href.is_empty() {
                a { class: "ast-btn ast-btn-ghost", href: "{apps_href}", "Apps" }
            }
            if let Some(choices_now) = &choices_now {
                p { class: "ast-muted", "{choices_now.company_name} · {product_label}" }
                p { class: "ast-muted", "{instruction}" }
                if notice_access_changed {
                    p { class: "ast-muted", role: "alert", "{changed_text}" }
                }
                for option in work_role_visible(choices_now, &company_id) {
                    form {
                        key: "{option.assignment_id}",
                        method: "post",
                        action: "{launch_action}",
                        strong { "{option.label}" }
                        if let Some(detail) = work_role_access_label(&option.purchase_purpose, option.source_record, th) {
                            span { class: "ast-muted", " {detail}" }
                        }
                        input { type: "hidden", name: "companyId", value: "{company_id}" }
                        input { type: "hidden", name: "next", value: "{target}" }
                        input { type: "hidden", name: "assignmentId", value: "{option.assignment_id}" }
                        input { type: "hidden", name: "assignmentVersion", value: "{option.assignment_version}" }
                        input { type: "hidden", name: "revision", value: "{choices_now.revision}" }
                        div {
                            button { class: "ast-btn", type: "submit", "{submit_text}" }
                        }
                    }
                }
            }
            if let Some(path) = &redirect_now {
                meta { http_equiv: "refresh", content: "0;url={path}" }
                a { class: "ast-btn", href: "{path}", "Continue" }
            }
        }
    }
}

#[cfg(test)]
mod work_role_tests {
    use super::*;

    fn option(id: &str, version: i64, label: &str) -> WorkRoleOption {
        WorkRoleOption {
            assignment_id: id.to_owned(),
            assignment_version: version,
            label: label.to_owned(),
            purchase_purpose: "history".to_owned(),
            source_record: false,
        }
    }

    fn choices(company_id: &str, target: Option<String>) -> WorkRoleChoices {
        WorkRoleChoices {
            company_id: company_id.to_owned(),
            company_name: "Acme Co".to_owned(),
            revision: 7,
            selected_id: None,
            target,
            options: vec![
                option("asg-1", 3, "Holding owner"),
                option("asg-2", 1, " "),
                option("asg-3", 0, "Stale"),
                option("", 1, "Blank id"),
            ],
        }
    }

    #[test]
    fn work_role_denied_states_grant_no_surface() {
        let ready = Ok(choices("co1", None));
        assert!(matches!(
            work_role_view(false, false, "co1", "/holdings/acme/assets", Some(&ready)),
            WorkRoleView::Denied
        ));
        for error in [AssetsError::Forbidden, AssetsError::NotFound] {
            let denied = Err(error);
            assert!(matches!(
                work_role_view(true, false, "co1", "/holdings/acme/assets", Some(&denied)),
                WorkRoleView::Empty
            ));
        }
        let signed_out = Err(AssetsError::Unauthorized);
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/assets", Some(&signed_out)),
            WorkRoleView::SignIn
        ));
        let foreign = Ok(choices("co-other", None));
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/assets", Some(&foreign)),
            WorkRoleView::Empty
        ));
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/assets", None),
            WorkRoleView::Wait
        ));
        let down = Err(AssetsError::Unavailable("lookup down".to_owned()));
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/assets", Some(&down)),
            WorkRoleView::Fail(_)
        ));
    }

    #[test]
    fn work_role_visible_filters_stale_options_and_foreign_company() {
        let owned = choices("co1", None);
        let visible = work_role_visible(&owned, "co1");
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].assignment_id, "asg-1");
        assert!(work_role_visible(&owned, "co-other").is_empty());
        assert!(work_role_visible(&owned, "").is_empty());
    }

    #[test]
    fn work_role_live_target_redirects_unless_access_changed() {
        let live = Ok(choices("co1", Some("/holdings/acme/assets".to_owned())));
        match work_role_view(true, false, "co1", "/holdings/acme/assets", Some(&live)) {
            WorkRoleView::Redirect(path) => {
                assert_eq!(path, "/launch?companyId=co1&next=%2Fholdings%2Facme%2Fassets")
            }
            _ => panic!("expected redirect"),
        }
        assert!(matches!(
            work_role_view(true, true, "co1", "/holdings/acme/assets", Some(&live)),
            WorkRoleView::Ready(_)
        ));
        let foreign_live = Ok(choices("co-other", Some("/holdings/acme/assets".to_owned())));
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/assets", Some(&foreign_live)),
            WorkRoleView::Empty
        ));
        let mut stale = choices("co1", Some("/holdings/acme/assets".to_owned()));
        stale.revision = -1;
        let stale_live = Ok(stale);
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/assets", Some(&stale_live)),
            WorkRoleView::Empty
        ));
        let unchosen = Ok(choices("co1", None));
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/assets", Some(&unchosen)),
            WorkRoleView::Ready(_)
        ));
    }

    #[test]
    fn work_role_paths_and_access_labels_follow_owner_contract() {
        assert_eq!(
            work_role_sign_in_path("co1", "/holdings/acme/assets"),
            "/sso/start?next=%2Flaunch%3FcompanyId%3Dco1%26next%3D%252Fholdings%252Facme%252Fassets"
        );
        assert_eq!(work_role_launch_action(true, "assets"), "/launch?app=assets");
        assert_eq!(work_role_launch_action(false, "assets"), "/launch");
        assert_eq!(work_role_launch_action(true, " "), "/launch");
        assert_eq!(
            work_role_choose_path("co1", "/holdings/acme/assets", true),
            "/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fassets&notice=access-changed"
        );
        assert_eq!(
            work_role_choose_path("co1", "/holdings/acme/assets", false),
            "/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fassets"
        );
        assert_eq!(work_role_access_label("new-work", false, false), None);
        assert_eq!(
            work_role_access_label("history", false, false),
            Some("History only")
        );
        assert_eq!(
            work_role_access_label("settle-existing", false, false),
            Some("Existing work and history")
        );
        assert_eq!(
            work_role_access_label("new-work", true, false),
            Some("Authorized work")
        );
        assert_eq!(
            work_role_access_label("history", false, true),
            Some("ประวัติเท่านั้น")
        );
        assert_eq!(
            WORK_ROLE_NONE_TEXT,
            "No current role and package can open this page. Return to Apps to choose a workspace."
        );
        assert_eq!(
            WORK_ROLE_CHANGED_TEXT,
            "Your access or selected role changed. Review the current choices and choose again."
        );
    }
}

#[cfg(test)]
mod record_drawer_tests {
    use super::*;

    #[test]
    fn record_sections_cover_the_three_record_kinds() {
        assert_eq!(record_sections("asset"), vec!["overview"]);
        assert_eq!(record_sections("maintenance"), vec!["overview"]);
        assert_eq!(record_sections("maintenance_plan"), vec!["overview"]);
        assert!(record_sections("customer").is_empty());
        assert!(record_sections("").is_empty());
        assert!(record_sections("Asset").is_empty());
    }

    #[test]
    fn record_section_defaults_to_overview_and_rejects_unknown() {
        for kind in ["asset", "maintenance", "maintenance_plan"] {
            assert_eq!(record_section(kind, None), Some("overview"));
            assert_eq!(record_section(kind, Some("")), Some("overview"));
            assert_eq!(record_section(kind, Some("  ")), Some("overview"));
            assert_eq!(record_section(kind, Some("overview")), Some("overview"));
            assert_eq!(record_section(kind, Some(" overview ")), Some("overview"));
            assert_eq!(record_section(kind, Some("history")), None);
            assert_eq!(record_section(kind, Some("Overview")), None);
            assert_eq!(record_section(kind, Some("details")), None);
        }
        assert_eq!(record_section("unknown", None), None);
        assert_eq!(record_section("unknown", Some("overview")), None);
    }

    #[test]
    fn record_id_ok_rejects_blank_ids() {
        assert!(record_id_ok("ast-1"));
        assert!(record_id_ok(" ast-1 "));
        assert!(!record_id_ok(""));
        assert!(!record_id_ok("   "));
    }

    #[test]
    fn record_unavailable_covers_forbidden_and_not_found_only() {
        assert!(record_unavailable(&AssetsError::Forbidden));
        assert!(record_unavailable(&AssetsError::NotFound));
        assert!(!record_unavailable(&AssetsError::Unauthorized));
        assert!(!record_unavailable(&AssetsError::Conflict("x".to_owned())));
        assert!(!record_unavailable(&AssetsError::Unavailable("x".to_owned())));
        assert!(!record_unavailable(&AssetsError::Invalid("x".to_owned())));
    }

    #[test]
    fn record_unavailable_text_matches_legacy_scope_alert() {
        assert_eq!(
            RECORD_UNAVAILABLE_TEXT,
            "This record is unavailable in your current work scope."
        );
    }
}

#[cfg(test)]
mod drawer_dirty_guard_tests {
    use super::*;

    #[test]
    fn custody_edits_are_dirty_until_reverted_or_held() {
        assert!(!assign_dirty("", "", "", false));
        assert!(!assign_dirty("  ", " ", " ", false));
        assert!(assign_dirty("Bay 2", "", "", false));
        assert!(assign_dirty("", "u1", "", false));
        assert!(assign_dirty("", "", "moved", false));
        assert!(assign_dirty("", "", "", true));
        assert!(!condition_dirty("good", "good", "", false));
        assert!(condition_dirty("unsafe", "good", "", false));
        assert!(condition_dirty("good", "good", "seen", false));
        assert!(condition_dirty("good", "good", "", true));
        assert!(!link_dirty("", "", false));
        assert!(link_dirty("fin-1", "", false));
        assert!(link_dirty("", "why", false));
        assert!(!reason_dirty("", false));
        assert!(reason_dirty("why", false));
        assert!(reason_dirty("", true));
    }

    #[test]
    fn docs_edits_are_dirty_until_reverted_or_held() {
        assert!(!docs_dirty("photo", "photo", "", "", false, false));
        assert!(docs_dirty("invoice", "photo", "", "", false, false));
        assert!(docs_dirty("photo", "photo", "caption", "", false, false));
        assert!(docs_dirty("photo", "photo", "", "why", false, false));
        assert!(docs_dirty("photo", "photo", "", "", true, false));
        assert!(docs_dirty("photo", "photo", "", "", false, true));
    }

    #[test]
    fn guard_close_confirms_only_when_dirty_and_keeps_target() {
        assert_eq!(guard_close(false, None), None);
        assert_eq!(guard_close(false, Some("a2".to_owned())), None);
        assert_eq!(guard_close(true, None), Some(None));
        assert_eq!(
            guard_close(true, Some("a2".to_owned())),
            Some(Some("a2".to_owned()))
        );
    }

    #[test]
    fn active_pick_close_is_noop_and_keeps_dirty_state() {
        let picked = Some("a1".to_owned());
        assert!(same_pick(&picked, &Some("a1".to_owned())));
        assert!(!discard_clears(&picked, &Some("a1".to_owned())));
        assert!(!same_pick(&picked, &Some("a2".to_owned())));
        assert!(discard_clears(&picked, &Some("a2".to_owned())));
        assert!(discard_clears(&picked, &None));
        assert!(!same_pick(&None, &Some("a1".to_owned())));
        assert!(same_pick(&None, &None));
    }

    #[test]
    fn work_edits_are_dirty_until_reverted_or_held() {
        let lots = HashMap::new();
        assert!(!work_dirty(
            "schedule", "schedule", "", "", "good", "", "", "", "", &lots, "", false
        ));
        assert!(work_dirty(
            "start", "schedule", "", "", "good", "", "", "", "", &lots, "", false
        ));
        assert!(work_dirty(
            "schedule", "schedule", "u1", "", "good", "", "", "", "", &lots, "", false
        ));
        assert!(work_dirty(
            "schedule", "schedule", "", "2026-01-01", "good", "", "", "", "", &lots, "", false
        ));
        assert!(work_dirty(
            "schedule", "schedule", "", "", "unsafe", "", "", "", "", &lots, "", false
        ));
        assert!(work_dirty(
            "schedule", "schedule", "", "", "good", "done", "", "", "", &lots, "", false
        ));
        assert!(work_dirty(
            "schedule", "schedule", "", "", "good", "", "w1", "", "", &lots, "", false
        ));
        assert!(work_dirty(
            "schedule", "schedule", "", "", "good", "", "", "2", "", &lots, "", false
        ));
        assert!(work_dirty(
            "schedule", "schedule", "", "", "good", "", "", "", "2026-01-01", &lots, "", false
        ));
        let mut lots = HashMap::new();
        lots.insert("lot1".to_owned(), "1".to_owned());
        assert!(work_dirty(
            "schedule", "schedule", "", "", "good", "", "", "", "", &lots, "", false
        ));
        let lots = HashMap::new();
        assert!(work_dirty(
            "schedule", "schedule", "", "", "good", "", "", "", "", &lots, "why", false
        ));
        assert!(work_dirty(
            "schedule", "schedule", "", "", "good", "", "", "", "", &lots, "", true
        ));
        assert!(!work_dirty(
            "schedule", "schedule", " ", " ", "good", " ", " ", " ", " ", &lots, " ", false
        ));
    }

    #[test]
    fn dirty_pick_survives_filter_hiding_only_when_detail_confirms() {
        let row = Row {
            id: "a1".to_owned(),
            title: "Pump".to_owned(),
            sub: "pump".to_owned(),
            amount: String::new(),
        };
        let picked = Some("a1".to_owned());
        let shown = vec![row.clone()];
        let hidden: Vec<Row> = Vec::new();
        assert_eq!(kept_drawer_pick(&picked, &shown, true, false, false), picked);
        assert_eq!(kept_drawer_pick(&picked, &hidden, true, true, true), picked);
        assert_eq!(kept_drawer_pick(&picked, &hidden, true, true, false), None);
        assert_eq!(kept_drawer_pick(&picked, &hidden, true, false, true), None);
        assert_eq!(kept_drawer_pick(&picked, &hidden, false, false, false), picked);
        assert_eq!(kept_drawer_pick(&None, &hidden, true, true, true), None);
    }

    #[test]
    fn drawer_dirty_aggregates_panels_and_clears_for_denied_scope() {
        let mut panels = BTreeMap::new();
        assert!(!drawer_dirty(&panels));
        panels.insert("assign".to_owned(), true);
        panels.insert("docs".to_owned(), false);
        assert!(drawer_dirty(&panels));
        panels.insert("assign".to_owned(), false);
        assert!(!drawer_dirty(&panels));
        panels.insert("docs".to_owned(), true);
        assert!(drawer_dirty(&panels));
        panels.clear();
        assert!(!drawer_dirty(&panels));
    }
}

#[cfg(test)]
mod home_recovery_tests {
    use super::*;

    #[test]
    fn home_work_retry_visible_only_after_failed_read() {
        assert!(!home_work_retry_visible(&None));
        assert!(!home_work_retry_visible(&Some(Ok(WorkPage {
            items: Vec::new(),
        }))));
        assert!(home_work_retry_visible(&Some(Err(AssetsError::Unavailable(
            "down".to_owned()
        )))));
        assert!(home_work_retry_visible(&Some(Err(AssetsError::Forbidden))));
        assert!(home_work_retry_visible(&Some(Err(AssetsError::Unauthorized))));
        assert!(home_work_retry_visible(&Some(Err(AssetsError::Conflict(
            "x".to_owned()
        )))));
        assert!(!home_work_retry_visible(&Some(Err(AssetsError::Invalid(
            "x".to_owned()
        )))));
        assert!(!home_work_retry_visible(&Some(Err(AssetsError::NotFound))));
    }
}

#[cfg(test)]
mod home_entry_gate_tests {
    use super::*;

    fn workspace() -> AssetWorkspaceView {
        AssetWorkspaceView {
            items: Vec::new(),
            can_create: false,
            can_link_finance: false,
            nodes: Vec::new(),
            finance_options: Vec::new(),
        }
    }

    #[test]
    fn home_entry_opens_only_when_workspace_read_succeeds() {
        let assets = Some(Ok(AssetPage { items: Vec::new() }));
        let work = Some(Ok(WorkPage { items: Vec::new() }));
        let ready = Some(Ok(workspace()));
        assert_eq!(home_entry_block(assets.as_ref(), work.as_ref(), ready.as_ref()), None);
        assert_eq!(home_entry_block(None, None, None), None);
        let assets_down = Some(Err(AssetsError::Unavailable("down".to_owned())));
        assert_eq!(
            home_entry_block(assets_down.as_ref(), work.as_ref(), ready.as_ref()),
            None
        );
    }

    #[test]
    fn home_entry_denies_signed_out_even_when_lists_succeed() {
        let assets = Some(Ok(AssetPage { items: Vec::new() }));
        let work = Some(Ok(WorkPage { items: Vec::new() }));
        let signed_out = Some(Err(AssetsError::Unauthorized));
        assert_eq!(
            home_entry_block(assets.as_ref(), work.as_ref(), signed_out.as_ref()),
            Some(AssetsError::Unauthorized)
        );
        let signed_out_assets = Some(Err(AssetsError::Unauthorized));
        let ready = Some(Ok(workspace()));
        assert_eq!(
            home_entry_block(signed_out_assets.as_ref(), work.as_ref(), ready.as_ref()),
            Some(AssetsError::Unauthorized)
        );
        assert_eq!(
            home_entry_block(assets.as_ref(), Some(&Err(AssetsError::Forbidden)), ready.as_ref()),
            Some(AssetsError::Forbidden)
        );
    }

    #[test]
    fn home_entry_failure_blocks_instead_of_opening_workspace() {
        let assets = Some(Ok(AssetPage { items: Vec::new() }));
        let work = Some(Ok(WorkPage { items: Vec::new() }));
        let down = Some(Err(AssetsError::Unavailable("down".to_owned())));
        assert_eq!(
            home_entry_block(assets.as_ref(), work.as_ref(), down.as_ref()),
            Some(AssetsError::Unavailable("down".to_owned()))
        );
        let signed_out = Some(Err(AssetsError::Unauthorized));
        assert_eq!(
            home_entry_block(signed_out.as_ref(), work.as_ref(), down.as_ref()),
            Some(AssetsError::Unauthorized)
        );
    }
}

#[cfg(test)]
mod plan_record_overlay_tests {
    use super::*;

    fn pick(id: Option<&str>) -> Option<String> {
        id.map(str::to_owned)
    }

    #[test]
    fn plan_record_overlay_shows_only_open_current_pick() {
        assert_eq!(
            plan_overlay_id(&pick(Some("p1")), &pick(Some("p1"))),
            pick(Some("p1"))
        );
        assert_eq!(plan_overlay_id(&pick(Some("p1")), &pick(None)), None);
        assert_eq!(plan_overlay_id(&pick(Some("p1")), &pick(Some("p2"))), None);
        assert_eq!(plan_overlay_id(&pick(None), &pick(Some("p1"))), None);
        assert_eq!(plan_overlay_id(&pick(None), &pick(None)), None);
    }

    #[test]
    fn plan_record_overlay_close_restores_prior_selection() {
        assert_eq!(
            plan_focus_after_close(&pick(Some("p1")), &pick(Some("p1"))),
            pick(Some("p1"))
        );
        assert_eq!(
            plan_focus_after_close(&pick(Some("p1")), &pick(None)),
            pick(Some("p1"))
        );
        assert_eq!(
            plan_focus_after_close(&pick(Some("p1")), &pick(Some("p2"))),
            pick(Some("p1"))
        );
        assert_eq!(plan_focus_after_close(&pick(None), &pick(Some("p1"))), None);
        assert_eq!(plan_focus_after_close(&pick(None), &pick(None)), None);
    }

    #[test]
    fn plan_record_overlay_row_focus_script_targets_row() {
        assert_eq!(plan_row_dom_id("p1"), "ast-plan-row-p1");
        assert_eq!(
            plan_focus_script("p1"),
            "document.getElementById(\"ast-plan-row-p1\")?.focus();"
        );
        assert_eq!(
            plan_focus_script("a\"b"),
            "document.getElementById(\"ast-plan-row-a\\\"b\")?.focus();"
        );
    }

    #[test]
    fn plan_record_overlay_css_covers_reduced_motion() {
        assert!(PLAN_OVERLAY_CSS.contains("@media (prefers-reduced-motion:reduce)"));
        assert!(PLAN_OVERLAY_CSS.contains("transition:none!important"));
        assert!(PLAN_OVERLAY_CSS.contains("animation:none!important"));
        assert!(PLAN_OVERLAY_CSS.contains(".ast-plan-overlay"));
        assert!(PLAN_OVERLAY_CSS.contains("position:fixed"));
    }
}

#[allow(non_snake_case)]
pub fn AssetsStandalone(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    rsx! {
        div {
            { AssetsHome(port.clone(), holding_slug.clone()) }
            { AssetList(port.clone(), holding_slug.clone()) }
            { WorkList(port.clone(), holding_slug.clone()) }
            { PlanList(port.clone(), holding_slug.clone()) }
            { FinancialList(port.clone(), holding_slug.clone()) }
        }
    }
}

#[cfg(test)]
mod downtime_screen_tests {
    use super::*;

    fn evidence(id: &str, started_at: i64, ended_at: i64) -> DowntimeEvidence {
        DowntimeEvidence {
            id: id.to_owned(),
            version: "3".to_owned(),
            status: "completed".to_owned(),
            title: "Fix pump".to_owned(),
            asset_code: "AST-1".to_owned(),
            asset_name: "Pump".to_owned(),
            started_at,
            ended_at,
        }
    }

    #[test]
    fn downtime_input_error_cases() {
        assert_eq!(
            downtime_input_error("2026-01-01T00:00", "2026-04-01T00:00", "pump"),
            None
        );
        assert_eq!(
            downtime_input_error("", "2026-04-01T00:00", ""),
            Some("Enter a valid start date and time in UTC.")
        );
        assert_eq!(
            downtime_input_error("2026-01-01T00:00", "not-a-date", ""),
            Some("Enter a valid end date and time in UTC.")
        );
        assert_eq!(
            downtime_input_error("2026-04-01T00:00", "2026-01-01T00:00", ""),
            Some("Choose an end after the start.")
        );
        assert_eq!(
            downtime_input_error("2026-01-01T00:00", "2026-04-01T00:00", &"x".repeat(201)),
            Some("Search text must be 200 characters or fewer.")
        );
    }

    #[test]
    fn downtime_duration_cases() {
        assert_eq!(downtime_duration(0, 45_000), "45s");
        assert_eq!(downtime_duration(0, 5 * 60_000), "5m");
        assert_eq!(downtime_duration(0, 90 * 60_000), "1h 30m");
        assert_eq!(downtime_duration(0, 26 * 3_600_000), "1d 2h");
        assert_eq!(downtime_duration(5000, 1000), "0s");
    }

    #[test]
    fn downtime_row_and_next_cursor() {
        let first = evidence("w2", 0, 90 * 60_000);
        let last = evidence("w1", 0, 45_000);
        let row = downtime_row(&first);
        assert_eq!(row.id, "w2");
        assert_eq!(row.title, "Fix pump");
        assert_eq!(row.sub, "AST-1 · Pump · completed");
        assert_eq!(row.amount, "1h 30m");
        assert_eq!(
            downtime_next_cursor(&[first, last]),
            Some((45_000, "w1".to_owned()))
        );
        assert_eq!(downtime_next_cursor(&[]), None);
    }

    #[test]
    fn downtime_default_from_windows() {
        assert_eq!(downtime_default_from(DOWNTIME_WINDOW_MS + 1000), 1000);
        assert_eq!(downtime_default_from(1000), 0);
    }
}

#[cfg(test)]
mod register_filter_tests {
    use super::*;

    fn asset(id: &str, category: &str, state: &str, custodian: &str) -> Asset {
        Asset {
            id: id.to_owned(),
            code: format!("AST-{id}"),
            name: format!("Pump {id}"),
            category: category.to_owned(),
            cost_minor: 1000,
            currency: "THB".to_owned(),
            condition: "good".to_owned(),
            state: state.to_owned(),
            placement: "Bay 2".to_owned(),
            custodian: custodian.to_owned(),
        }
    }

    fn page() -> AssetPage {
        AssetPage {
            items: vec![
                asset("1", "pump", "in_service", "Nok"),
                asset("2", "pump", "registered", ""),
                asset("3", "motor", "in_service", "Ari"),
                asset("4", " motor ", "retired", ""),
                asset("5", "", "retired", "Nok"),
            ],
        }
    }

    #[test]
    fn asset_matches_searches_real_fields_case_insensitively() {
        let items = page().items;
        let first = &items[0];
        assert!(asset_matches(first, "", "", ""));
        assert!(asset_matches(first, "ast-1", "", ""));
        assert!(asset_matches(first, "PUMP 1", "", ""));
        assert!(!asset_matches(first, "nok", "", ""));
        assert!(!asset_matches(first, "bay", "", ""));
        assert!(!asset_matches(first, "good", "", ""));
        assert!(asset_matches(first, "in_service", "", ""));
        assert!(!asset_matches(first, "motor", "", ""));
        assert!(!asset_matches(first, "  ", "pump", "retired"));
    }

    #[test]
    fn asset_matches_category_and_status_are_exact_after_trim() {
        let items = page().items;
        assert!(asset_matches(&items[0], "", "pump", "in_service"));
        assert!(!asset_matches(&items[0], "", "pum", "in_service"));
        assert!(!asset_matches(&items[0], "", "pump", "In_Service"));
        assert!(asset_matches(&items[3], "", "motor", "retired"));
    }

    #[test]
    fn register_assets_composes_custody_with_text_filters() {
        let source = page();
        let ids = |found: Vec<&Asset>| {
            found
                .iter()
                .map(|asset| asset.id.clone())
                .collect::<Vec<String>>()
        };
        assert_eq!(
            ids(register_assets(&source, Custody::Named, "in_service", "", "")),
            vec!["1".to_owned(), "3".to_owned()]
        );
        assert!(register_assets(&source, Custody::Named, "nok", "", "").is_empty());
        assert!(register_assets(&source, Custody::Named, "bay", "", "").is_empty());
        assert_eq!(
            ids(register_assets(
                &source,
                Custody::All,
                "",
                "pump",
                "in_service"
            )),
            vec!["1".to_owned()]
        );
        assert!(register_assets(&source, Custody::Unnamed, "ari", "", "").is_empty());
    }

    #[test]
    fn register_options_are_distinct_trimmed_and_skip_empty() {
        assert_eq!(register_categories(&page()), vec!["pump", "motor"]);
        assert_eq!(
            register_statuses(&page()),
            vec!["in_service", "registered", "retired"]
        );
        let empty = AssetPage { items: Vec::new() };
        assert!(register_categories(&empty).is_empty());
        assert!(register_statuses(&empty).is_empty());
    }

    #[test]
    fn asset_page_rows_filtered_pages_after_filtering() {
        let rows = asset_page_rows_filtered(&page(), Custody::All, "", "pump", "", 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "1");
        let rows = asset_page_rows_filtered(&page(), Custody::All, "", "pump", "", 25);
        assert_eq!(
            rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            vec!["1", "2"]
        );
        assert!(asset_page_rows_filtered(&page(), Custody::All, "zzz", "", "", 25).is_empty());
    }

    #[test]
    fn filtered_empty_keeps_register_facets() {
        let source = page();
        assert!(register_assets(&source, Custody::All, "zzz", "", "").is_empty());
        assert_eq!(source.items.len(), 5);
        assert_eq!(register_categories(&source), vec!["pump", "motor"]);
        assert_eq!(
            register_statuses(&source),
            vec!["in_service", "registered", "retired"]
        );
        assert_eq!(custody_counts(&source), (3, 2));
        assert!(register_assets(&source, Custody::Named, "", "pump", "retired").is_empty());
        assert_eq!(register_categories(&source), vec!["pump", "motor"]);
    }

    #[test]
    fn overlong_term_filters_locally_without_failing() {
        let source = page();
        let long = "x".repeat(201);
        assert!(!asset_matches(&source.items[0], &long, "", ""));
        assert!(register_assets(&source, Custody::All, &long, "", "").is_empty());
        assert_eq!(register_categories(&source), vec!["pump", "motor"]);
        assert_eq!(source.items.len(), 5);
    }

    fn filter_query(term: &str, category: &str, status: &str) -> crate::port::AssetQuery {
        crate::port::AssetQuery {
            term: term.to_owned(),
            category: category.to_owned(),
            status: status.to_owned(),
            unit: String::new(),
        }
    }

    #[test]
    fn register_href_filtered_retains_filters_through_selection() {
        let href = register_href_filtered(
            "acme",
            Some("a1"),
            &filter_query(" pump x ", "motor", "in_service"),
            "dept-1",
        );
        assert_eq!(
            href.as_deref(),
            Some("/holdings/acme/services/assets/register/a1?q=pump+x&category=motor&status=in_service&unit=dept-1")
        );
        let raw = href.unwrap();
        let query = raw.split('?').nth(1).unwrap_or("");
        let (back, unit) = register_filter_from_query(query);
        assert_eq!(
            back,
            crate::port::AssetQuery {
                term: "pump x".to_owned(),
                category: "motor".to_owned(),
                status: "in_service".to_owned(),
                unit: "dept-1".to_owned(),
            }
        );
        assert_eq!(unit, "dept-1");
        assert_eq!(
            register_href_filtered("acme", None, &filter_query("", "", ""), "  "),
            register_href("acme", None)
        );
        assert_eq!(
            register_href_filtered("acme", Some("a1"), &filter_query("", "", ""), ""),
            register_href("acme", Some("a1"))
        );
    }

    #[test]
    fn register_href_filtered_rejects_overlong_parts() {
        let long = "x".repeat(201);
        assert_eq!(
            register_href_filtered("acme", None, &filter_query(&long, "", ""), ""),
            None
        );
        assert_eq!(
            register_href_filtered("acme", None, &filter_query("", &long, ""), ""),
            None
        );
        assert_eq!(
            register_href_filtered("acme", None, &filter_query("", "", &long), ""),
            None
        );
        assert_eq!(
            register_href_filtered("acme", None, &filter_query("", "", ""), &long),
            None
        );
        assert_eq!(
            register_href_filtered("a/b", None, &filter_query("pump", "", ""), ""),
            None
        );
    }

    #[test]
    fn register_href_filtered_rejects_unrepresentable_parts() {
        for bad in ["50%", "a\\b", "a//b", "a\tb"] {
            assert_eq!(
                register_href_filtered("acme", None, &filter_query(bad, "", ""), ""),
                None
            );
            assert_eq!(
                register_href_filtered("acme", None, &filter_query("", bad, ""), ""),
                None
            );
            assert_eq!(
                register_href_filtered("acme", None, &filter_query("", "", bad), ""),
                None
            );
            assert_eq!(
                register_href_filtered("acme", None, &filter_query("", "", ""), bad),
                None
            );
        }
        let href = register_href_filtered("acme", None, &filter_query("a+b c", "", ""), "");
        assert_eq!(
            href.as_deref(),
            Some("/holdings/acme/services/assets/register?q=a%2Bb+c")
        );
        let (back, _) = register_filter_from_query(href.unwrap().split('?').nth(1).unwrap_or(""));
        assert_eq!(back, filter_query("a+b c", "", ""));
    }

    #[test]
    fn register_filter_from_query_first_value_wins_and_decodes() {
        let (query, unit) =
            register_filter_from_query("?q=a+b%20c&category=motor&category=pump&bogus=1&unit=%ZZ#x");
        assert_eq!(
            query,
            crate::port::AssetQuery {
                term: "a b c".to_owned(),
                category: "motor".to_owned(),
                status: String::new(),
                unit: "%ZZ".to_owned(),
            }
        );
        assert_eq!(unit, "%ZZ");
        let (query, unit) =
            register_filter_from_query("%71=pump&cat%65gory=motor&%73tatus=in_service&unit=dept-1");
        assert_eq!(
            query,
            crate::port::AssetQuery {
                term: "pump".to_owned(),
                category: "motor".to_owned(),
                status: "in_service".to_owned(),
                unit: "dept-1".to_owned(),
            }
        );
        assert_eq!(unit, "dept-1");
        let (query, unit) = register_filter_from_query("");
        assert_eq!(query, filter_query("", "", ""));
        assert_eq!(unit, "");
    }

    #[test]
    fn register_unit_known_matches_workspace_node_authority() {
        let node = |id: &str, kind: &str| NodeOption {
            id: id.to_owned(),
            kind: kind.to_owned(),
            display_name: id.to_owned(),
            branch_id: None,
        };
        let nodes = vec![
            node("hq", "headquarters"),
            node("b1", "branch"),
            node("d1", "department"),
            node("p1", "person"),
        ];
        assert!(register_unit_known("", &nodes));
        assert!(register_unit_known(" b1 ", &nodes));
        assert!(register_unit_known("d1", &nodes));
        assert!(register_unit_known("hq", &nodes));
        assert!(!register_unit_known("p1", &nodes));
        assert!(!register_unit_known("nope", &nodes));
    }

    #[test]
    fn register_initial_query_carries_unit_to_server_query() {
        let (parsed, unit) =
            register_filter_from_query("q=pump&category=motor&status=in_service&unit=dept-1");
        assert_eq!(parsed.unit, "dept-1");
        let query = register_server_query(&parsed.term, &parsed.category, &parsed.status, &unit);
        assert_eq!(query.unit, "dept-1");
        assert_eq!(
            query.suffix().expect("suffix"),
            "/assets?search=pump&category=motor&status=in_service&unit=dept-1"
        );
        let padded = register_server_query("", "", "", " dept-1 ");
        assert_eq!(padded.unit, "dept-1");
    }

    #[test]
    fn register_workspace_facets_ignore_filtered_page() {
        let items = page().items;
        let view = AssetWorkspaceView {
            items: items.clone(),
            can_create: false,
            can_link_finance: false,
            nodes: Vec::new(),
            finance_options: Vec::new(),
        };
        let filtered = AssetPage {
            items: vec![items[0].clone()],
        };
        assert_eq!(register_categories(&filtered), vec!["pump"]);
        assert_eq!(register_workspace_categories(&view), vec!["pump", "motor"]);
        assert_eq!(
            register_workspace_statuses(&view),
            vec!["in_service", "registered", "retired"]
        );
    }

    #[test]
    fn register_facet_union_keeps_page_values_beyond_workspace() {
        let workspace = vec!["pump".to_owned()];
        let page = vec!["motor".to_owned(), "pump".to_owned()];
        assert_eq!(
            register_facet_union(&workspace, &page),
            vec!["pump".to_owned(), "motor".to_owned()]
        );
        assert_eq!(
            register_facet_union(&[], &page),
            vec!["motor".to_owned(), "pump".to_owned()]
        );
    }

    #[test]
    fn register_unit_options_keep_org_kinds_in_order_and_skip_dupes() {
        let node = |id: &str, kind: &str, name: &str| NodeOption {
            id: id.to_owned(),
            kind: kind.to_owned(),
            display_name: name.to_owned(),
            branch_id: None,
        };
        let nodes = vec![
            node("hq", "headquarters", "Headquarters"),
            node("b1", "branch", "Branch One"),
            node("d1", "department", ""),
            node("p1", "person", "Person One"),
            node("b1", "branch", "Branch Duplicate"),
            node("  ", "branch", "Blank"),
        ];
        let options = register_unit_options(&nodes);
        assert_eq!(
            options.iter().map(|node| node.id.as_str()).collect::<Vec<_>>(),
            vec!["hq", "b1", "d1"]
        );
        assert_eq!(register_unit_label(&options[0]), "Headquarters");
        assert_eq!(register_unit_label(&options[2]), "d1");
    }

    #[test]
    fn register_cleared_query_drops_all_parts_including_unit() {
        let cleared = register_cleared_query();
        assert_eq!(cleared, crate::port::AssetQuery::default());
        assert_eq!(cleared.suffix().expect("suffix"), "/assets");
    }
}

#[cfg(test)]
mod list_discovery_tests {
    use super::*;

    fn work(id: &str, title: &str, state: &str, priority: &str, owner: &str) -> Work {
        Work {
            id: id.to_owned(),
            title: title.to_owned(),
            asset_code: format!("AST-{id}"),
            asset_name: format!("Asset {id}"),
            priority: priority.to_owned(),
            state: state.to_owned(),
            owner: owner.to_owned(),
            scheduled_at: None,
        }
    }

    fn plan(id: &str, title: &str, state: &str, priority: &str) -> Plan {
        Plan {
            id: id.to_owned(),
            title: title.to_owned(),
            asset_id: format!("ast-{id}"),
            asset_code: format!("AST-{id}"),
            asset_name: format!("Asset {id}"),
            priority: priority.to_owned(),
            owner: "Sam".to_owned(),
            owner_id: "u2".to_owned(),
            interval_days: 7,
            time_zone: "Asia/Bangkok".to_owned(),
            first_due_local: "2026-01-05T09:00".to_owned(),
            next_due_local: "2026-01-05T09:00".to_owned(),
            next_due_at: 1_767_229_200_000,
            lead_days: 7,
            state: state.to_owned(),
            version: 1,
            created_by: "u9".to_owned(),
            edited_by: "u9".to_owned(),
            owner_eligible: false,
        }
    }

    fn financial(id: &str, number: &str, status: &str) -> FinancialAsset {
        FinancialAsset {
            id: id.to_owned(),
            asset_number: number.to_owned(),
            name: format!("Finance {id}"),
            status: status.to_owned(),
            version: 1,
            currency: "THB".to_owned(),
            cost_minor: 1000,
            book_value_minor: 900,
        }
    }

    fn financial_page(items: Vec<FinancialAsset>) -> FinancialPage {
        FinancialPage {
            available: true,
            context_key: None,
            unavailable_reason: None,
            can_create: true,
            can_read_physical_register: false,
            can_register_physical: false,
            items,
            accounts: Vec::new(),
            periods: Vec::new(),
            dimensions: Vec::new(),
            dimension_values: Vec::new(),
            prerequisites: FinancialPrerequisites {
                available: true,
                context_key: None,
                unavailable_reason: None,
                can_create_chart: false,
                can_create_account: false,
                can_create_period: false,
                can_confirm_rate: false,
                charts: Vec::new(),
                accounts: Vec::new(),
                periods: Vec::new(),
                rates: Vec::new(),
            },
        }
    }

    #[test]
    fn work_matches_search_and_exact_filters() {
        let page = WorkPage {
            items: vec![
                work("1", "Fix pump", "open", "high", "Nok"),
                work("2", "Inspect motor", "in_progress", "normal", "Ari"),
                work("3", "Fix pump housing", "open", "normal", "Nok"),
            ],
        };
        let ids = |found: Vec<&Work>| {
            found
                .iter()
                .map(|item| item.id.clone())
                .collect::<Vec<String>>()
        };
        assert_eq!(
            ids(matching_work(&page, "PUMP", "", "")),
            vec!["1".to_owned(), "3".to_owned()]
        );
        assert_eq!(
            ids(matching_work(&page, "", "open", "normal")),
            vec!["3".to_owned()]
        );
        assert_eq!(
            ids(matching_work(&page, "nok", "", "")),
            vec!["1".to_owned(), "3".to_owned()]
        );
        assert!(matching_work(&page, "", "ope", "").is_empty());
        assert_eq!(work_states(&page), vec!["open", "in_progress"]);
        assert_eq!(work_priorities(&page), vec!["high", "normal"]);
        let rows = work_page_rows_filtered(&page, "pump", "", "", 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "1");
        assert_eq!(work_page_rows_filtered(&page, "pump", "", "", 25).len(), 2);
    }

    #[test]
    fn holding_slug_ok_accepts_selected_holdings_only() {
        assert!(holding_slug_ok("acme"));
        assert!(holding_slug_ok("acme-1_a"));
        assert!(holding_slug_ok(&"a".repeat(128)));
        assert!(!holding_slug_ok(""));
        assert!(!holding_slug_ok("   "));
        assert!(!holding_slug_ok(" acme "));
        assert!(!holding_slug_ok("ACME"));
        assert!(!holding_slug_ok("a/b"));
        assert!(!holding_slug_ok("a b"));
        assert!(!holding_slug_ok(".."));
        assert!(!holding_slug_ok("acme\u{301}"));
        assert!(!holding_slug_ok(&"a".repeat(129)));
    }

    #[test]
    fn plan_matches_search_and_exact_filters() {
        let page = PlanPage {
            items: vec![
                plan("1", "Weekly inspection", "active", "high"),
                plan("2", "Monthly pump check", "draft", "normal"),
                plan("3", "Weekly motor check", "paused", "high"),
            ],
        };
        let ids = |found: Vec<&Plan>| {
            found
                .iter()
                .map(|item| item.id.clone())
                .collect::<Vec<String>>()
        };
        assert_eq!(
            ids(matching_plans(&page, "weekly", "", "")),
            vec!["1".to_owned(), "3".to_owned()]
        );
        assert_eq!(
            ids(matching_plans(&page, "", "paused", "high")),
            vec!["3".to_owned()]
        );
        assert_eq!(
            ids(matching_plans(&page, "bangkok", "", "")),
            vec!["1".to_owned(), "2".to_owned(), "3".to_owned()]
        );
        assert!(matching_plans(&page, "", "Active", "").is_empty());
        assert_eq!(plan_states(&page), vec!["active", "draft", "paused"]);
        assert_eq!(plan_priorities(&page), vec!["high", "normal"]);
        let rows = plan_page_rows_filtered(&page, "weekly", "", "", 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "1");
    }

    #[test]
    fn financial_matches_search_status_and_unavailable_guard() {
        let page = financial_page(vec![
            financial("f1", "FA-901", "draft"),
            financial("f2", "FA-902", "in_service"),
            financial("f3", "FA-903", "draft"),
        ]);
        let ids = |found: Vec<&FinancialAsset>| {
            found
                .iter()
                .map(|item| item.id.clone())
                .collect::<Vec<String>>()
        };
        assert_eq!(
            ids(matching_financial(&page, "fa-90", "")),
            vec!["f1".to_owned(), "f2".to_owned(), "f3".to_owned()]
        );
        assert_eq!(
            ids(matching_financial(&page, "", "draft")),
            vec!["f1".to_owned(), "f3".to_owned()]
        );
        assert!(matching_financial(&page, "", "Draft").is_empty());
        assert_eq!(financial_statuses(&page), vec!["draft", "in_service"]);
        let rows = financial_page_rows_filtered(&page, "", "draft", 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "f1");
        assert_eq!(financial_page_rows_filtered(&page, "", "draft", 25).len(), 2);
        let mut closed = financial_page(vec![financial("f1", "FA-901", "draft")]);
        closed.available = false;
        assert!(matching_financial(&closed, "", "").is_empty());
        assert!(financial_statuses(&closed).is_empty());
        assert!(financial_page_rows_filtered(&closed, "", "", 25).is_empty());
    }
}

#[cfg(test)]
mod generated_work_tests {
    use super::*;

    fn occurrence(id: &str, work_id: &str) -> Occurrence {
        Occurrence {
            id: id.to_owned(),
            work_order_id: work_id.to_owned(),
            due_local: "2026-01-05T09:00".to_owned(),
            due_at: 1_767_229_200_000,
            status: "generated".to_owned(),
            work_version: 1,
        }
    }

    fn plan_view(occurrences: Vec<Occurrence>) -> PlanDetailView {
        PlanDetailView {
            plan: Plan {
                id: "plan1".to_owned(),
                title: "Weekly inspection".to_owned(),
                asset_id: "ast1".to_owned(),
                asset_code: "AST-1".to_owned(),
                asset_name: "Pump".to_owned(),
                priority: "high".to_owned(),
                owner: "Sam".to_owned(),
                owner_id: "u2".to_owned(),
                interval_days: 7,
                time_zone: "Asia/Bangkok".to_owned(),
                first_due_local: "2026-01-05T09:00".to_owned(),
                next_due_local: "2026-01-05T09:00".to_owned(),
                next_due_at: 1_767_229_200_000,
                lead_days: 7,
                state: "active".to_owned(),
                version: 2,
                created_by: "u9".to_owned(),
                edited_by: "u9".to_owned(),
                owner_eligible: true,
            },
            can_write: true,
            can_review: true,
            asset_version: Some(4),
            people: Vec::new(),
            actor_id: "rev9".to_owned(),
            history: Vec::new(),
            occurrences,
        }
    }

    #[test]
    fn generated_occurrences_keep_only_openable_work_in_order() {
        let view = plan_view(vec![
            occurrence("occ1", "w1"),
            occurrence("occ2", ""),
            occurrence("occ3", "  "),
            occurrence("occ4", "w1"),
            occurrence("occ5", " w2 "),
        ]);
        let found = generated_occurrences(&view);
        let ids = found
            .iter()
            .map(|item| item.id.clone())
            .collect::<Vec<String>>();
        assert_eq!(ids, vec!["occ1".to_owned(), "occ5".to_owned()]);
        let row_ids = found
            .iter()
            .map(|item| occurrence_row(item).id)
            .collect::<Vec<String>>();
        assert_eq!(row_ids, vec!["w1".to_owned(), "w2".to_owned()]);
    }

    #[test]
    fn generated_occurrences_empty_without_generated_work() {
        assert!(generated_occurrences(&plan_view(Vec::new())).is_empty());
        let blank = plan_view(vec![occurrence("occ1", "")]);
        assert!(generated_occurrences(&blank).is_empty());
    }

    #[test]
    fn occurrence_row_names_due_status_and_work() {
        let row = occurrence_row(&occurrence("occ1", " w1 "));
        assert_eq!(row.id, "w1");
        assert_eq!(row.title, "2026-01-05T09:00 · generated");
        assert_eq!(row.sub, "2026-01-01 01:00 UTC · Work w1");
        assert_eq!(row.amount, "w1");
    }
}

#[cfg(test)]
mod asset_maintenance_tests {
    use super::*;
    use crate::port::{WorkDetail, WorkEvent};

    fn reference(id: &str) -> MaintenanceReference {
        MaintenanceReference {
            id: id.to_owned(),
            title: format!("Fix {id}"),
            status: "open".to_owned(),
            priority: "high".to_owned(),
            owner_id: "u2".to_owned(),
            scheduled_at: None,
            version: 1,
        }
    }

    fn asset_view(maintenance: Vec<MaintenanceReference>) -> AssetDetailView {
        AssetDetailView {
            asset: Asset {
                id: "ast1".to_owned(),
                code: "AST-1".to_owned(),
                name: "Pump".to_owned(),
                category: "pump".to_owned(),
                cost_minor: 1000,
                currency: "THB".to_owned(),
                condition: "good".to_owned(),
                state: "in_service".to_owned(),
                placement: "Bay 2".to_owned(),
                custodian: "Nok".to_owned(),
            },
            version: 2,
            custodian_id: "u1".to_owned(),
            can_create: true,
            register_settle_existing: None,
            can_review: false,
            can_link_finance: false,
            finance_asset_id: String::new(),
            finance_asset_version: None,
            finance_options: Vec::new(),
            people: Vec::new(),
            actor_id: "u1".to_owned(),
            retire_requester: String::new(),
            history: Vec::new(),
            maintenance,
            linked_finance: None,
        }
    }

    fn work_view(state: &str, history: Vec<WorkEvent>) -> WorkDetailView {
        WorkDetailView {
            work: WorkDetail {
                id: "w1".to_owned(),
                title: "Fix pump".to_owned(),
                asset_id: "ast1".to_owned(),
                asset_code: "AST-1".to_owned(),
                asset_name: "Pump".to_owned(),
                priority: "high".to_owned(),
                state: state.to_owned(),
                owner: "Sam".to_owned(),
                owner_id: "u2".to_owned(),
                scheduled_at: None,
                downtime_started_at: None,
                downtime_ended_at: None,
                version: 3,
                owner_eligible: true,
                can_review: false,
                blocked_reason: String::new(),
                completion_evidence: String::new(),
                resulting_condition: String::new(),
            },
            can_create: true,
            maintenance_settle_existing: None,
            people: Vec::new(),
            assets: Vec::new(),
            actor_id: "u2".to_owned(),
            history,
            stock: Vec::new(),
            lots: Vec::new(),
            consumptions: Vec::new(),
        }
    }

    fn event(action: &str, reason: &str, version: i64) -> WorkEvent {
        WorkEvent {
            action: action.to_owned(),
            actor_id: "u2".to_owned(),
            reason: reason.to_owned(),
            status: action.to_owned(),
            version,
        }
    }

    #[test]
    fn kept_work_pick_retains_resumed_detail_hidden_by_blocked_filter() {
        let mut block = event("block", "Waiting on seal", 2);
        block.status = "blocked".to_owned();
        let mut resume = event("resume", "Seal arrived", 3);
        resume.status = "in_progress".to_owned();
        let resumed = work_view("in_progress", vec![block, resume]);
        let picked = Some("w1".to_owned());
        let hidden: Vec<Row> = Vec::new();
        assert_eq!(
            kept_work_drawer_pick(&picked, &hidden, true, false, Some(&resumed)),
            picked
        );
        let blocked = work_view("blocked", vec![event("block", "Waiting on seal", 3)]);
        assert_eq!(
            kept_work_drawer_pick(&picked, &hidden, true, false, Some(&blocked)),
            None
        );
        let mut still_blocked_reason = resumed.clone();
        still_blocked_reason.work.blocked_reason = "Waiting on seal".to_owned();
        assert_eq!(
            kept_work_drawer_pick(&picked, &hidden, true, false, Some(&still_blocked_reason)),
            None
        );
        let other = Some("w9".to_owned());
        assert_eq!(
            kept_work_drawer_pick(&other, &hidden, true, false, Some(&resumed)),
            None
        );
        assert_eq!(
            kept_work_drawer_pick(&picked, &hidden, true, false, None),
            None
        );
    }

    #[test]
    fn openable_maintenance_keeps_first_openable_work_in_order() {
        let view = asset_view(vec![
            reference("w1"),
            reference(""),
            reference("  "),
            reference("w1"),
            reference(" w2 "),
        ]);
        let found = openable_maintenance(&view);
        let ids = found
            .iter()
            .map(|item| maintenance_work_id(item))
            .collect::<Vec<String>>();
        assert_eq!(ids, vec!["w1".to_owned(), "w2".to_owned()]);
    }

    #[test]
    fn openable_maintenance_empty_without_references() {
        assert!(openable_maintenance(&asset_view(Vec::new())).is_empty());
        assert!(openable_maintenance(&asset_view(vec![reference(" ")])).is_empty());
    }

    #[test]
    fn retirement_review_reads_latest_pending_request_and_history() {
        fn event(id: &str, version: i64, action: &str, actor: &str, reason: &str, at: i64) -> AssetEvent {
            AssetEvent {
                id: id.to_owned(),
                asset_id: "ast1".to_owned(),
                version,
                action: action.to_owned(),
                actor_id: actor.to_owned(),
                reason: reason.to_owned(),
                condition: "good".to_owned(),
                lifecycle_status: "in_service".to_owned(),
                placement: Some("Bay 2".to_owned()),
                custodian_id: Some("u1".to_owned()),
                created_at: at,
            }
        }
        let mut view = asset_view(Vec::new());
        assert!(pending_retirement_request(&view).is_none());
        assert!(retirement_history_rows(&view).is_empty());
        view.asset.state = "retirement_pending".to_owned();
        view.history = vec![
            event("e2", 2, "place", "u9", "Placed in bay", 1767139200000),
            event("e3", 3, "retire-request", "u1", "Surplus to requirement", 1767225600000),
            event("e4", 4, "retire-request", "u1", "Renewed after review", 1767312000000),
        ];
        let pending = pending_retirement_request(&view).expect("pending request");
        assert_eq!(pending.version, 4);
        assert_eq!(pending.actor_id, "u1");
        assert_eq!(pending.reason, "Renewed after review");
        let rows = retirement_history_rows(&view);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].sub.contains("Requested by u1"));
        assert!(rows[0].sub.contains("Surplus to requirement"));
        assert!(!rows[0].amount.is_empty());
        assert!(rows[1].sub.contains("Renewed after review"));
        view.asset.state = "retired".to_owned();
        assert!(pending_retirement_request(&view).is_none());
        assert_eq!(retirement_history_rows(&view).len(), 2);
    }

    #[test]
    fn blocked_reason_text_uses_latest_block_event_only_while_blocked() {
        let blocked = work_view(
            "blocked",
            vec![
                event("start", "Started", 2),
                event("block", "  Waiting on seal  ", 3),
            ],
        );
        assert_eq!(
            blocked_reason_text(&blocked),
            Some("Waiting on seal".to_owned())
        );
        let resumed = work_view(
            "in_progress",
            vec![
                event("block", "Waiting on seal", 3),
                event("resume", "Seal arrived", 4),
            ],
        );
        assert_eq!(blocked_reason_text(&resumed), None);
        let blank = work_view("blocked", vec![event("block", "   ", 3)]);
        assert_eq!(blocked_reason_text(&blank), None);
        let no_history = work_view("blocked", Vec::new());
        assert_eq!(blocked_reason_text(&no_history), None);
    }

    #[test]
    fn completion_outcome_reads_resulting_condition_and_evidence() {
        let mut done = work_view("completed", Vec::new());
        assert_eq!(completion_outcome(&done), None);
        done.work.resulting_condition = "degraded".to_owned();
        done.work.completion_evidence = "  Replaced seal and pressure tested  ".to_owned();
        assert_eq!(
            completion_outcome(&done),
            Some((
                "degraded".to_owned(),
                "Replaced seal and pressure tested".to_owned()
            ))
        );
        done.work.resulting_condition = "  ".to_owned();
        assert_eq!(completion_outcome(&done), None);
    }

    #[test]
    fn linked_asset_status_matches_linked_asset_option_only() {
        let mut view = work_view("completed", Vec::new());
        assert_eq!(linked_asset_status(&view), None);
        view.assets = vec![WorkAssetOption {
            id: "ast2".to_owned(),
            code: "AST-2".to_owned(),
            name: "Valve".to_owned(),
            version: 2,
            condition: "good".to_owned(),
            lifecycle_status: "in_service".to_owned(),
        }];
        assert_eq!(linked_asset_status(&view), None);
        view.assets[0].id = "ast1".to_owned();
        assert_eq!(
            linked_asset_status(&view),
            Some(("good".to_owned(), "in_service".to_owned()))
        );
        view.assets[0].condition = String::new();
        view.assets[0].lifecycle_status = "maintenance".to_owned();
        assert_eq!(
            linked_asset_status(&view),
            Some((String::new(), "maintenance".to_owned()))
        );
    }

    #[test]
    fn downtime_window_shows_started_ended_and_ongoing() {
        let mut view = work_view("completed", Vec::new());
        assert_eq!(downtime_window(&view), None);
        view.work.downtime_started_at = Some(1_735_689_600_000);
        assert_eq!(
            downtime_window(&view),
            Some("2025-01-01 00:00 UTC · ongoing".to_owned())
        );
        view.work.downtime_ended_at = Some(1_735_776_000_000);
        assert_eq!(
            downtime_window(&view),
            Some("2025-01-01 00:00 UTC to 2025-01-02 00:00 UTC".to_owned())
        );
        view.work.downtime_started_at = None;
        assert_eq!(downtime_window(&view), None);
    }

    #[test]
    fn blocked_reason_text_prefers_work_field_over_history() {
        let mut blocked = work_view("blocked", vec![event("block", "History reason", 3)]);
        blocked.work.blocked_reason = "  Field reason  ".to_owned();
        assert_eq!(blocked_reason_text(&blocked), Some("Field reason".to_owned()));
    }

    #[test]
    fn selected_maintenance_history_reads_back_completed_detail_after_stale_open_reference() {
        let mut reference = reference("w1");
        reference.title = "Fix pump".to_owned();
        reference.status = "in_progress".to_owned();
        reference.version = 3;
        let asset = asset_view(vec![reference]);
        let picked = Some("w1".to_owned());
        let mut done_event = event("complete", "Replaced seal", 4);
        done_event.status = "completed".to_owned();
        let mut completed = work_view("completed", vec![done_event]);
        completed.work.version = 4;
        completed.work.resulting_condition = "good".to_owned();
        completed.work.completion_evidence = "Replaced seal and pressure tested".to_owned();
        let got = Ok(Some(completed.clone()));
        assert!(
            selected_maintenance_detail(&asset, &picked, Some(&got)).is_none(),
            "strict selector keeps the stale open reference unmatched"
        );
        assert_eq!(
            selected_maintenance_history(&asset, &picked, Some(&got))
                .map(|detail| detail.work.state.as_str()),
            Some("completed")
        );
        let no_event = Ok(Some({
            let mut view = completed.clone();
            view.history = vec![event("start", "Started", 2)];
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&no_event)).is_none());
        let wrong_event_version = Ok(Some({
            let mut view = completed.clone();
            view.history[0].version = 3;
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&wrong_event_version)).is_none()
        );
        let blank_evidence = Ok(Some({
            let mut view = completed.clone();
            view.work.completion_evidence = "  ".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&blank_evidence)).is_none());
        let blank_condition = Ok(Some({
            let mut view = completed.clone();
            view.work.resulting_condition = String::new();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&blank_condition)).is_none());
        let drifted_title = Ok(Some({
            let mut view = completed.clone();
            view.work.title = "Other task".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&drifted_title)).is_none());
        let foreign = Ok(Some({
            let mut view = completed.clone();
            view.work.asset_id = "ast2".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&foreign)).is_none());
        let mut cancel_event = event("cancel", "No longer needed", 4);
        cancel_event.status = "cancelled".to_owned();
        let mut cancelled = work_view("cancelled", vec![cancel_event]);
        cancelled.work.version = 4;
        let got_cancelled = Ok(Some(cancelled));
        assert_eq!(
            selected_maintenance_history(&asset, &picked, Some(&got_cancelled))
                .map(|detail| detail.work.state.as_str()),
            Some("cancelled")
        );
        let same_version = Ok(Some({
            let mut view = completed.clone();
            view.work.version = 3;
            view.history[0].version = 3;
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&same_version)).is_none());
    }

    #[test]
    fn selected_maintenance_history_reads_back_blocked_detail_after_stale_open_reference() {
        let mut reference = reference("w1");
        reference.title = "Fix pump".to_owned();
        reference.status = "in_progress".to_owned();
        reference.version = 2;
        let asset = asset_view(vec![reference]);
        let picked = Some("w1".to_owned());
        let mut block_event = event("block", "  Waiting on seal  ", 3);
        block_event.status = "blocked".to_owned();
        let mut blocked = work_view("blocked", vec![event("start", "Started", 2), block_event.clone()]);
        blocked.work.blocked_reason = "Waiting on seal".to_owned();
        let got = Ok(Some(blocked.clone()));
        assert!(
            selected_maintenance_detail(&asset, &picked, Some(&got)).is_none(),
            "strict selector keeps the stale open reference unmatched"
        );
        assert_eq!(
            selected_maintenance_history(&asset, &picked, Some(&got))
                .map(|detail| detail.work.state.as_str()),
            Some("blocked")
        );
        assert_eq!(
            selected_maintenance_history(&asset, &picked, Some(&got))
                .and_then(blocked_reason_text),
            Some("Waiting on seal".to_owned())
        );
        let history_only = Ok(Some({
            let mut view = blocked.clone();
            view.work.blocked_reason = String::new();
            view
        }));
        assert_eq!(
            selected_maintenance_history(&asset, &picked, Some(&history_only))
                .map(|detail| detail.work.state.as_str()),
            Some("blocked")
        );
        let field_diverges = Ok(Some({
            let mut view = blocked.clone();
            view.work.blocked_reason = "Waiting on valve".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&field_diverges)).is_none());
        let wrong_event_version = Ok(Some({
            let mut view = blocked.clone();
            view.work.blocked_reason = String::new();
            view.history[1].version = 2;
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&wrong_event_version)).is_none());
        let wrong_event_status = Ok(Some({
            let mut view = blocked.clone();
            view.history[1].status = "in_progress".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&wrong_event_status)).is_none());
        let wrong_event_action = Ok(Some({
            let mut view = blocked.clone();
            view.history[1].action = "start".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&wrong_event_action)).is_none());
        let blank_reason = Ok(Some({
            let mut view = blocked.clone();
            view.work.blocked_reason = "  ".to_owned();
            view.history[1].reason = "  ".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&blank_reason)).is_none());
        let resumed = Ok(Some({
            let mut view = blocked.clone();
            view.work.state = "in_progress".to_owned();
            view.work.version = 4;
            view.work.blocked_reason = String::new();
            view.history.push(event("resume", "Seal arrived", 4));
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&resumed)).is_none());
        let same_version = Ok(Some({
            let mut view = blocked.clone();
            view.work.version = 2;
            view.history[1].version = 2;
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&same_version)).is_none());
        let drifted_title = Ok(Some({
            let mut view = blocked.clone();
            view.work.title = "Other task".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&drifted_title)).is_none());
        let drifted_priority = Ok(Some({
            let mut view = blocked.clone();
            view.work.priority = "low".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&drifted_priority)).is_none());
        let drifted_owner = Ok(Some({
            let mut view = blocked.clone();
            view.work.owner_id = "u9".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&drifted_owner)).is_none());
        let drifted_schedule = Ok(Some({
            let mut view = blocked.clone();
            view.work.scheduled_at = Some(1_735_689_600_000);
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&drifted_schedule)).is_none());
        let foreign = Ok(Some({
            let mut view = blocked.clone();
            view.work.asset_id = "ast2".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&foreign)).is_none());
    }

    #[test]
    fn resume_closed_confirms_resumed_fresh_detail_and_refuses_stale_blocked_detail() {
        fn resumed() -> WorkDetailView {
            let mut block = event("block", "Waiting on seal", 3);
            block.status = "blocked".to_owned();
            let mut resume = event("resume", "Seal arrived", 4);
            resume.status = "in_progress".to_owned();
            let mut view = work_view(
                "in_progress",
                vec![event("start", "Started", 2), block, resume],
            );
            view.work.version = 4;
            view
        }
        let request = WorkChangeRequest {
            expected_version: 3,
            reason: "Seal arrived".to_owned(),
            idempotency_key: "resume-key".to_owned(),
        };
        let done = WorkOutcome {
            id: "w1".to_owned(),
            version: 4,
            status: "in_progress".to_owned(),
        };
        assert!(resume_closed(&resumed(), &request, &done));
        let mut blank_reason = resumed();
        blank_reason.work.blocked_reason = "   ".to_owned();
        assert!(resume_closed(&blank_reason, &request, &done));
        let mut stale_blocked = resumed();
        stale_blocked.work.state = "blocked".to_owned();
        stale_blocked.work.blocked_reason = "Waiting on seal".to_owned();
        assert!(!resume_closed(&stale_blocked, &request, &done));
        let mut carrying_reason = resumed();
        carrying_reason.work.blocked_reason = "Waiting on seal".to_owned();
        assert!(!resume_closed(&carrying_reason, &request, &done));
        let mut wrong_block_status = resumed();
        wrong_block_status.history[1].status = "in_progress".to_owned();
        assert!(!resume_closed(&wrong_block_status, &request, &done));
        let mut wrong_block_version = resumed();
        wrong_block_version.history[1].version = 4;
        assert!(!resume_closed(&wrong_block_version, &request, &done));
        let mut wrong_resume_status = resumed();
        wrong_resume_status.history[2].status = "resume".to_owned();
        assert!(!resume_closed(&wrong_resume_status, &request, &done));
        let mut wrong_resume_reason = resumed();
        wrong_resume_reason.history[2].reason = "Other reason".to_owned();
        assert!(!resume_closed(&wrong_resume_reason, &request, &done));
    }

    #[test]
    fn selected_maintenance_history_reads_back_resumed_detail_after_stale_blocked_reference() {
        let mut reference = reference("w1");
        reference.title = "Fix pump".to_owned();
        reference.status = "in_progress".to_owned();
        reference.version = 2;
        let asset = asset_view(vec![reference]);
        let picked = Some("w1".to_owned());
        let mut block_event = event("block", "Waiting on seal", 3);
        block_event.status = "blocked".to_owned();
        let mut resume_event = event("resume", "Seal arrived", 4);
        resume_event.status = "in_progress".to_owned();
        let mut resumed = work_view(
            "in_progress",
            vec![event("start", "Started", 2), block_event, resume_event],
        );
        resumed.work.version = 4;
        let got = Ok(Some(resumed.clone()));
        assert!(
            selected_maintenance_detail(&asset, &picked, Some(&got)).is_none(),
            "strict selector keeps the stale blocked reference unmatched"
        );
        assert_eq!(
            selected_maintenance_history(&asset, &picked, Some(&got))
                .map(|detail| detail.work.state.as_str()),
            Some("in_progress")
        );
        assert_eq!(
            selected_maintenance_history(&asset, &picked, Some(&got))
                .and_then(blocked_reason_text),
            None
        );
        assert_eq!(
            retained_block_reason(&resumed),
            Some("Waiting on seal".to_owned())
        );
        let wrong_resume_status = Ok(Some({
            let mut view = resumed.clone();
            view.history[2].status = "resume".to_owned();
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&wrong_resume_status)).is_none()
        );
        let carrying_reason = Ok(Some({
            let mut view = resumed.clone();
            view.work.blocked_reason = "Waiting on seal".to_owned();
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&carrying_reason)).is_none()
        );
        let wrong_block_status = Ok(Some({
            let mut view = resumed.clone();
            view.history[1].status = "in_progress".to_owned();
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&wrong_block_status)).is_none()
        );
        let wrong_block_version = Ok(Some({
            let mut view = resumed.clone();
            view.history[1].version = 4;
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&wrong_block_version)).is_none()
        );
        let drifted_title = Ok(Some({
            let mut view = resumed.clone();
            view.work.title = "Other task".to_owned();
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&drifted_title)).is_none()
        );
    }

    #[test]
    fn selected_maintenance_history_reads_back_started_detail_after_stale_scheduled_reference() {
        let mut scheduled_reference = reference("w1");
        scheduled_reference.title = "Fix pump".to_owned();
        scheduled_reference.status = "scheduled".to_owned();
        scheduled_reference.version = 2;
        let asset = asset_view(vec![scheduled_reference]);
        let picked = Some("w1".to_owned());
        let mut start_event = event("start", "Started from register", 3);
        start_event.status = "in_progress".to_owned();
        let started = work_view(
            "in_progress",
            vec![event("created", "Opened from register", 1), start_event],
        );
        let got = Ok(Some(started.clone()));
        assert!(
            selected_maintenance_detail(&asset, &picked, Some(&got)).is_none(),
            "strict selector keeps the stale scheduled reference unmatched"
        );
        assert_eq!(
            selected_maintenance_history(&asset, &picked, Some(&got))
                .map(|detail| detail.work.state.as_str()),
            Some("in_progress")
        );
        let no_event = Ok(Some({
            let mut view = started.clone();
            view.history = vec![event("created", "Opened from register", 1)];
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&no_event)).is_none());
        let wrong_event_version = Ok(Some({
            let mut view = started.clone();
            view.history[1].version = 2;
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&wrong_event_version)).is_none()
        );
        let wrong_event_status = Ok(Some({
            let mut view = started.clone();
            view.history[1].status = "start".to_owned();
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&wrong_event_status)).is_none()
        );
        let wrong_event_action = Ok(Some({
            let mut view = started.clone();
            view.history[1].action = "resume".to_owned();
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&wrong_event_action)).is_none()
        );
        let blank_reason = Ok(Some({
            let mut view = started.clone();
            view.history[1].reason = "  ".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&blank_reason)).is_none());
        let carrying_reason = Ok(Some({
            let mut view = started.clone();
            view.work.blocked_reason = "Waiting on seal".to_owned();
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&carrying_reason)).is_none()
        );
        let drifted_title = Ok(Some({
            let mut view = started.clone();
            view.work.title = "Other task".to_owned();
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&drifted_title)).is_none()
        );
        let drifted_priority = Ok(Some({
            let mut view = started.clone();
            view.work.priority = "low".to_owned();
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&drifted_priority)).is_none()
        );
        let drifted_owner = Ok(Some({
            let mut view = started.clone();
            view.work.owner_id = "u9".to_owned();
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&drifted_owner)).is_none()
        );
        let drifted_schedule = Ok(Some({
            let mut view = started.clone();
            view.work.scheduled_at = Some(1_735_689_600_000);
            view
        }));
        assert!(
            selected_maintenance_history(&asset, &picked, Some(&drifted_schedule)).is_none()
        );
        let foreign = Ok(Some({
            let mut view = started.clone();
            view.work.asset_id = "ast2".to_owned();
            view
        }));
        assert!(selected_maintenance_history(&asset, &picked, Some(&foreign)).is_none());
        let mut same_version_reference = reference("w1");
        same_version_reference.title = "Fix pump".to_owned();
        same_version_reference.status = "scheduled".to_owned();
        same_version_reference.version = 3;
        let same_version_asset = asset_view(vec![same_version_reference]);
        assert!(
            selected_maintenance_history(&same_version_asset, &picked, Some(&got)).is_none()
        );
        let mut completed_reference = reference("w1");
        completed_reference.title = "Fix pump".to_owned();
        completed_reference.status = "completed".to_owned();
        completed_reference.version = 2;
        let completed_asset = asset_view(vec![completed_reference]);
        assert!(
            selected_maintenance_history(&completed_asset, &picked, Some(&got)).is_none()
        );
    }

    fn evidence(id: &str) -> DowntimeEvidence {
        DowntimeEvidence {
            id: id.to_owned(),
            version: "3".to_owned(),
            status: "completed".to_owned(),
            title: "Fix pump".to_owned(),
            asset_code: "AST-1".to_owned(),
            asset_name: "Pump".to_owned(),
            started_at: 1_735_689_600_000,
            ended_at: 1_735_693_200_000,
        }
    }

    #[test]
    fn openable_downtime_keeps_work_ids_in_order_and_skips_blank_rows() {
        assert_eq!(downtime_work_id(&evidence(" w1 ")), "w1");
        let items = vec![evidence("w1"), evidence("  "), evidence("w2")];
        let found = openable_downtime(&items);
        let ids = found
            .iter()
            .map(|item| downtime_work_id(item))
            .collect::<Vec<String>>();
        assert_eq!(ids, vec!["w1".to_owned(), "w2".to_owned()]);
        assert!(openable_downtime(&[evidence(" ")]).is_empty());
    }

    #[test]
    fn downtime_terminal_work_stays_read_only_for_owner_and_stranger() {
        let owner = work_view("completed", Vec::new());
        assert!(work_allowed_actions(&owner.work.state).is_empty());
        assert!(
            work_blocker(&owner)
                .expect("terminal blocker")
                .contains("cannot change further")
        );
        for action in ["schedule", "start", "block", "resume", "complete", "issue-part", "cancel"] {
            assert!(work_action_blocker(&owner, action).is_some(), "{action}");
        }
        let mut stranger = work_view("cancelled", Vec::new());
        stranger.actor_id = "u9".to_owned();
        stranger.work.owner_eligible = false;
        assert!(
            work_blocker(&stranger)
                .expect("owner blocker")
                .contains("current owner or an eligible reviewer")
        );
    }
}

#[cfg(test)]
mod doc_screen_tests {
    use super::*;

    fn link(id: &str, link_state: &str, source: Option<&str>) -> DocLink {
        DocLink {
            id: id.to_owned(),
            source_id: Some("src".to_owned()),
            filename: format!("{id}.pdf"),
            media: "application/pdf".to_owned(),
            bytes: Some(10),
            source_state: source.map(str::to_owned),
            link_state: link_state.to_owned(),
            caption: None,
            preview: false,
            created_at: 1,
            expires_at: 2,
            bound_at: None,
        }
    }

    fn set(id: &str, version: i64, state: &str, required: i64, links: Vec<DocLink>) -> DocSet {
        DocSet {
            id: id.to_owned(),
            target_type: "asset".to_owned(),
            target_id: "ast1".to_owned(),
            component_ref: None,
            purpose: "manual".to_owned(),
            version,
            required,
            max_files: 2,
            state: state.to_owned(),
            links,
        }
    }

    #[test]
    fn doc_current_prefers_draft_at_version_then_history() {
        let sets = vec![
            set("old", 2, "bound", 0, vec![link("l0", "bound", Some("available"))]),
            set("new", 3, "draft", 0, vec![link("l1", "draft", Some("available"))]),
            set("cur", 4, "bound", 0, vec![link("l2", "bound", Some("available"))]),
        ];
        assert_eq!(doc_current(&sets, 3).expect("draft").id, "new");
        assert_eq!(doc_current(&sets, 4).expect("bound").id, "cur");
        assert!(doc_current(&sets, 9).is_none());
        let history = doc_history(&sets, doc_current(&sets, 4));
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].id, "old");
        assert_eq!(doc_history(&sets, doc_current(&sets, 3)).len(), 2);
    }

    #[test]
    fn doc_bindable_matrix() {
        let ready = set("s", 3, "draft", 0, vec![link("l1", "draft", Some("available"))]);
        assert!(doc_bindable(&ready));
        let scanning = set("s", 3, "draft", 0, vec![link("l1", "draft", Some("scanning"))]);
        assert!(!doc_bindable(&scanning));
        let needed = set("s", 3, "draft", 2, vec![link("l1", "draft", Some("available"))]);
        assert!(!doc_bindable(&needed));
        let bound = set("s", 3, "bound", 0, vec![link("l1", "bound", Some("available"))]);
        assert!(!doc_bindable(&bound));
        let mixed = set(
            "s",
            3,
            "draft",
            0,
            vec![
                link("l1", "draft", Some("available")),
                link("l2", "withdrawn", Some("available")),
            ],
        );
        assert!(doc_bindable(&mixed));
        let empty = set("s", 3, "draft", 0, vec![]);
        assert!(!doc_bindable(&empty));
    }

    #[test]
    fn doc_upload_blocker_matrix() {
        let draft = set("s", 3, "draft", 0, vec![link("l1", "draft", None)]);
        assert!(doc_upload_blocker(false, 3, true, None).expect("deny").contains("cannot add"));
        assert!(doc_upload_blocker(true, 0, true, None).is_some());
        assert!(doc_upload_blocker(true, 3, false, None).expect("no transport").contains("not available"));
        assert!(doc_upload_blocker(true, 3, true, Some(&draft)).is_none());
        let full = set(
            "s",
            3,
            "draft",
            0,
            vec![link("l1", "draft", None), link("l2", "draft", None)],
        );
        assert!(doc_upload_blocker(true, 3, true, Some(&full)).expect("full").contains("maximum"));
        let bound = set("s", 3, "bound", 0, vec![]);
        assert!(doc_upload_blocker(true, 3, true, Some(&bound)).is_some());
    }

    #[test]
    fn doc_intent_identity_binds_bytes_and_caption() {
        let file = DocFile {
            name: "manual.pdf".to_owned(),
            media: "application/pdf".to_owned(),
            bytes: Arc::new(vec![1, 2, 3]),
        };
        let held = DocUp {
            purpose: "manual".to_owned(),
            set_id: None,
            name: file.name.clone(),
            media: file.media.clone(),
            size: 3,
            hash: doc_hash(&file.bytes),
            caption: "Manual".to_owned(),
            create_key: "assets-doc-create-0001".to_owned(),
            reserve_key: "assets-doc-reserve-0001".to_owned(),
        };
        assert!(same_doc_up(&held, "manual", &file, " Manual "));
        assert!(doc_up_error(&held, "manual", &file, "Manual").is_none());
        let other = DocFile {
            bytes: Arc::new(vec![1, 2, 4]),
            ..file.clone()
        };
        assert!(!same_doc_up(&held, "manual", &other, "Manual"));
        assert!(doc_up_error(&held, "warranty", &file, "Manual").is_some());
        let bind = DocBind {
            set_id: "s1".to_owned(),
            version: 3,
            key: "assets-doc-bind-0001".to_owned(),
        };
        assert!(same_doc_bind(&bind, "s1", 3));
        assert!(!same_doc_bind(&bind, "s1", 4));
        let wd = DocWithdraw {
            link_id: "l1".to_owned(),
            reason: "Wrong file".to_owned(),
            key: "assets-doc-withdraw-001".to_owned(),
        };
        assert!(same_doc_withdraw(&wd, "l1", " Wrong file "));
        assert!(!same_doc_withdraw(&wd, "l2", "Wrong file"));
    }

    #[test]
    fn doc_upload_retry_replays_only_the_held_file() {
        let file = DocFile {
            name: "manual.pdf".to_owned(),
            media: "application/pdf".to_owned(),
            bytes: Arc::new(vec![1, 2, 3]),
        };
        let held = DocUp {
            purpose: "manual".to_owned(),
            set_id: None,
            name: file.name.clone(),
            media: file.media.clone(),
            size: 3,
            hash: doc_hash(&file.bytes),
            caption: "Manual".to_owned(),
            create_key: "assets-doc-create-0001".to_owned(),
            reserve_key: "assets-doc-reserve-0001".to_owned(),
        };
        assert!(doc_up_retry_error(&held, "manual", Some(&file), " Manual ").is_none());
        let other = DocFile {
            bytes: Arc::new(vec![1, 2, 4]),
            ..file.clone()
        };
        assert!(doc_up_retry_error(&held, "manual", Some(&other), "Manual").is_some());
        assert!(doc_up_retry_error(&held, "manual", Some(&file), "Edited").is_some());
        assert!(doc_up_retry_error(&held, "warranty", Some(&file), "Manual").is_some());
        assert!(doc_up_retry_error(&held, "manual", None, "Manual").is_some());
    }

    #[test]
    fn doc_link_row_and_state_text() {
        let ready = link("l1", "draft", Some("available"));
        assert_eq!(doc_link_row(&ready).sub, "application/pdf · 10 B · Ready · draft");
        assert_eq!(doc_link_state(&link("l2", "draft", Some("scanning"))), "Scanning");
        assert_eq!(doc_link_state(&link("l3", "draft", Some("malware_rejected"))), "Rejected by scan");
        assert_eq!(doc_link_state(&link("l4", "withdrawn", None)), "withdrawn");
        assert!(!doc_active(&link("l5", "expired", None)));
        assert!(doc_ready(&ready));
    }
}

#[cfg(test)]
mod spare_journal_screen_tests {
    use super::*;
    use crate::port::ConsumptionJournal;

    fn journal_view(can_read_finance: bool, journals: Vec<ConsumptionJournal>) -> WorkJournalView {
        WorkJournalView {
            can_read_finance,
            journals,
        }
    }

    fn journal(consumption_id: &str, journal_id: &str) -> ConsumptionJournal {
        ConsumptionJournal {
            consumption_id: consumption_id.to_owned(),
            journal_id: journal_id.to_owned(),
        }
    }

    #[test]
    fn journal_href_accepts_record_ids_and_rejects_unsafe_text() {
        assert_eq!(
            journal_href("acme", " journal-1 "),
            Some("/holdings/acme/finance/accounting/journals/journal-1".to_owned())
        );
        assert_eq!(
            journal_href("acme", "j_2.5:x"),
            Some("/holdings/acme/finance/accounting/journals/j_2.5:x".to_owned())
        );
        assert_eq!(journal_href("acme", ""), None);
        assert_eq!(journal_href("acme", "   "), None);
        assert_eq!(journal_href("acme", "a/b"), None);
        assert_eq!(journal_href("acme", "a?b"), None);
        assert_eq!(journal_href("acme", "a#b"), None);
        assert_eq!(journal_href("acme", "a b"), None);
        assert_eq!(journal_href("acme", &"x".repeat(181)), None);
        assert_eq!(journal_href("", "journal-1"), None);
        assert_eq!(journal_href("  ", "journal-1"), None);
        assert_eq!(journal_href("a/b", "journal-1"), None);
        assert_eq!(journal_href("a b", "journal-1"), None);
    }

    #[test]
    fn spare_journal_links_gate_on_finance_read_and_skip_invalid_journals() {
        let denied = journal_view(false, vec![journal("c1", "j1")]);
        assert!(spare_journal_links("acme", &denied).is_empty());
        let allowed = journal_view(
            true,
            vec![
                journal("c1", "j1"),
                journal("c2", "  "),
                journal("c3", "bad/id"),
                journal("c4", "j4"),
            ],
        );
        let links = spare_journal_links("acme", &allowed);
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].id, "c1");
        assert_eq!(links[0].title, "Review accounting");
        assert_eq!(links[0].sub, "j1");
        assert_eq!(links[0].amount, "/holdings/acme/finance/accounting/journals/j1");
        assert_eq!(links[1].id, "c4");
        assert_eq!(links[1].amount, "/holdings/acme/finance/accounting/journals/j4");
        let empty = journal_view(true, Vec::new());
        assert!(spare_journal_links("acme", &empty).is_empty());
    }
}

#[cfg(test)]
mod support_issue_screen_tests {
    use super::*;

    #[test]
    fn support_issue_href_builds_holding_scoped_path() {
        let path = "/support?sourceKind=asset&sourceId=ast%201&sourceVersion=3";
        assert_eq!(
            support_issue_href("acme", path),
            Some(
                "/holdings/acme/support?sourceKind=asset&sourceId=ast%201&sourceVersion=3"
                    .to_owned()
            )
        );
        assert_eq!(
            support_issue_href(" acme-1_a ", path),
            Some(
                "/holdings/acme-1_a/support?sourceKind=asset&sourceId=ast%201&sourceVersion=3"
                    .to_owned()
            )
        );
    }

    #[test]
    fn support_issue_href_rejects_unsafe_slug_and_path() {
        let path = "/support?sourceKind=asset&sourceId=ast1&sourceVersion=3";
        assert_eq!(support_issue_href("", path), None);
        assert_eq!(support_issue_href("  ", path), None);
        assert_eq!(support_issue_href("a/b", path), None);
        assert_eq!(support_issue_href("a.b", path), None);
        assert_eq!(support_issue_href("a b", path), None);
        assert_eq!(support_issue_href(&"x".repeat(181), path), None);
        assert_eq!(support_issue_href("acme", "/finance/journals/j1"), None);
        assert_eq!(support_issue_href("acme", "/support"), None);
        assert_eq!(support_issue_href("acme", "/support?x=1#frag"), None);
        assert_eq!(support_issue_href("acme", "/support?x=1 2"), None);
        assert_eq!(support_issue_href("acme", "/support?x=\"1\""), None);
    }
}

#[cfg(test)]
mod pick_screen_tests {
    use crate::port::{FinancialDetail, WorkDetail};

    use super::*;

    fn row(id: &str) -> Row {
        Row {
            id: id.to_owned(),
            title: id.to_owned(),
            sub: String::new(),
            amount: String::new(),
        }
    }

    #[test]
    fn kept_pick_drops_pick_outside_visible_rows() {
        let rows = vec![row("1"), row("2")];
        assert_eq!(
            kept_pick(&Some("2".to_owned()), &rows, true),
            Some("2".to_owned())
        );
        assert_eq!(kept_pick(&Some("9".to_owned()), &rows, true), None);
        assert_eq!(kept_pick(&None, &rows, true), None);
        assert_eq!(kept_pick(&Some("9".to_owned()), &[], true), None);
    }

    #[test]
    fn kept_pick_preserves_pick_until_list_ready() {
        assert_eq!(
            kept_pick(&Some("9".to_owned()), &[], false),
            Some("9".to_owned())
        );
        assert_eq!(kept_pick(&None, &[], false), None);
    }

    #[test]
    fn kept_pick_follows_paging_window() {
        let all: Vec<Row> = (0..LIST_PAGE_SIZE + 5)
            .map(|index| row(&index.to_string()))
            .collect();
        let later = (LIST_PAGE_SIZE + 4).to_string();
        let first: Vec<Row> = all.iter().take(shown_count(all.len(), 0)).cloned().collect();
        assert_eq!(kept_pick(&Some(later.clone()), &first, true), None);
        let grown: Vec<Row> = all
            .iter()
            .take(next_shown(all.len(), 0))
            .cloned()
            .collect();
        assert_eq!(
            kept_pick(&Some(later.clone()), &grown, true),
            Some(later)
        );
    }

    fn detail(id: &str) -> AssetDetailView {
        AssetDetailView {
            asset: Asset {
                id: id.to_owned(),
                code: "AST-1".to_owned(),
                name: "Pump".to_owned(),
                category: "pump".to_owned(),
                cost_minor: 1000,
                currency: "THB".to_owned(),
                condition: "good".to_owned(),
                state: "in_service".to_owned(),
                placement: String::new(),
                custodian: String::new(),
            },
            version: 1,
            custodian_id: String::new(),
            can_create: false,
            register_settle_existing: None,
            can_review: false,
            can_link_finance: false,
            finance_asset_id: String::new(),
            finance_asset_version: None,
            finance_options: Vec::new(),
            people: Vec::new(),
            actor_id: String::new(),
            retire_requester: String::new(),
            history: Vec::new(),
            maintenance: Vec::new(),
            linked_finance: None,
        }
    }

    #[test]
    fn asset_pick_after_detail_clears_denied_scope_and_missing_detail() {
        let picked = Some("1".to_owned());
        let denied = Err(AssetsError::Forbidden);
        assert_eq!(asset_pick_after_detail(&picked, Some(&denied)), None);
        let missing_err = Err(AssetsError::NotFound);
        assert_eq!(asset_pick_after_detail(&picked, Some(&missing_err)), None);
        let missing = Ok(None);
        assert_eq!(asset_pick_after_detail(&picked, Some(&missing)), None);
        assert_eq!(asset_pick_after_detail(&None, Some(&missing)), None);
    }

    #[test]
    fn asset_pick_after_detail_keeps_pick_for_loading_and_retryable_errors() {
        let picked = Some("1".to_owned());
        assert_eq!(asset_pick_after_detail(&picked, None), picked);
        for error in [
            AssetsError::Unauthorized,
            AssetsError::Conflict("x".to_owned()),
            AssetsError::Unavailable("x".to_owned()),
            AssetsError::Invalid("x".to_owned()),
        ] {
            let failed = Err(error);
            assert_eq!(asset_pick_after_detail(&picked, Some(&failed)), picked);
        }
        let ready = Ok(Some(detail("1")));
        assert_eq!(asset_pick_after_detail(&picked, Some(&ready)), picked);
        assert_eq!(asset_pick_after_detail(&None, Some(&ready)), None);
    }

    #[test]
    fn selected_asset_detail_hides_stale_record_after_failed_refresh() {
        let picked = Some("2".to_owned());
        let stale = Ok(Some(detail("1")));
        assert!(selected_asset_detail(&picked, Some(&stale)).is_none());
        let denied = Err(AssetsError::Forbidden);
        assert!(selected_asset_detail(&picked, Some(&denied)).is_none());
        let missing_err = Err(AssetsError::NotFound);
        assert!(selected_asset_detail(&picked, Some(&missing_err)).is_none());
        let missing = Ok(None);
        assert!(selected_asset_detail(&picked, Some(&missing)).is_none());
        assert!(selected_asset_detail(&picked, None).is_none());
        let current = Ok(Some(detail("2")));
        assert_eq!(
            selected_asset_detail(&picked, Some(&current)).map(|view| view.asset.id.as_str()),
            Some("2")
        );
    }

    fn financial_detail(id: &str) -> FinancialDetailView {
        FinancialDetailView {
            detail: FinancialDetail {
                id: id.to_owned(),
                asset_number: "FIN-1".to_owned(),
                name: "Pump".to_owned(),
                status: "in_service".to_owned(),
                version: 1,
                currency: "THB".to_owned(),
                cost_minor: 1000,
                book_value_minor: 1000,
                chart_id: String::new(),
                account_id: String::new(),
                depreciation_account_id: None,
                depreciation_expense_account_id: None,
                residual_minor: 0,
                useful_life_months: 36,
                in_service_date: String::new(),
                accumulated_depreciation_minor: 0,
                activation_journal_id: None,
                can_edit: false,
                can_cancel: false,
                can_recognize: false,
                can_prepare_disposal: false,
            },
            context_key: None,
            can_register_physical: false,
            disposals: Vec::new(),
            events: Vec::new(),
            depreciations: Vec::new(),
            physical_links: Vec::new(),
            accounts: Vec::new(),
            periods: Vec::new(),
            dimensions: Vec::new(),
            dimension_values: Vec::new(),
            prerequisites: FinancialPrerequisites {
                available: false,
                context_key: None,
                unavailable_reason: None,
                can_create_chart: false,
                can_create_account: false,
                can_create_period: false,
                can_confirm_rate: false,
                charts: Vec::new(),
                accounts: Vec::new(),
                periods: Vec::new(),
                rates: Vec::new(),
            },
        }
    }

    fn work_detail(id: &str) -> WorkDetailView {
        WorkDetailView {
            work: WorkDetail {
                id: id.to_owned(),
                title: "Fix pump".to_owned(),
                asset_id: "ast1".to_owned(),
                asset_code: "AST-1".to_owned(),
                asset_name: "Pump".to_owned(),
                priority: "normal".to_owned(),
                state: "open".to_owned(),
                owner: String::new(),
                owner_id: String::new(),
                scheduled_at: None,
                downtime_started_at: None,
                downtime_ended_at: None,
                version: 1,
                owner_eligible: false,
                can_review: false,
                blocked_reason: String::new(),
                completion_evidence: String::new(),
                resulting_condition: String::new(),
            },
            can_create: false,
            maintenance_settle_existing: None,
            people: Vec::new(),
            assets: Vec::new(),
            actor_id: String::new(),
            history: Vec::new(),
            stock: Vec::new(),
            lots: Vec::new(),
            consumptions: Vec::new(),
        }
    }

    fn plan_detail(id: &str) -> PlanDetailView {
        PlanDetailView {
            plan: Plan {
                id: id.to_owned(),
                title: "Inspect pump".to_owned(),
                asset_id: "ast1".to_owned(),
                asset_code: "AST-1".to_owned(),
                asset_name: "Pump".to_owned(),
                priority: "normal".to_owned(),
                owner: String::new(),
                owner_id: String::new(),
                interval_days: 30,
                time_zone: "Asia/Bangkok".to_owned(),
                first_due_local: String::new(),
                next_due_local: String::new(),
                next_due_at: 0,
                lead_days: 7,
                state: "active".to_owned(),
                version: 1,
                created_by: String::new(),
                edited_by: String::new(),
                owner_eligible: false,
            },
            can_write: false,
            can_review: false,
            asset_version: None,
            people: Vec::new(),
            actor_id: String::new(),
            history: Vec::new(),
            occurrences: Vec::new(),
        }
    }

    #[test]
    fn selected_financial_detail_hides_stale_record_after_pick_switch() {
        let picked = Some("2".to_owned());
        let stale = Ok(Some(financial_detail("1")));
        assert!(selected_financial_detail(&picked, Some(&stale)).is_none());
        let denied = Err(AssetsError::Forbidden);
        assert!(selected_financial_detail(&picked, Some(&denied)).is_none());
        let missing = Ok(None);
        assert!(selected_financial_detail(&picked, Some(&missing)).is_none());
        assert!(selected_financial_detail(&picked, None).is_none());
        let current = Ok(Some(financial_detail("2")));
        assert_eq!(
            selected_financial_detail(&picked, Some(&current))
                .map(|view| view.detail.id.as_str()),
            Some("2")
        );
    }

    #[test]
    fn financial_pick_after_detail_clears_denied_selection() {
        let picked = Some("2".to_owned());
        let denied = Err(AssetsError::Forbidden);
        assert_eq!(financial_pick_after_detail(&picked, Some(&denied)), None);
        let missing_scope = Err(AssetsError::NotFound);
        assert_eq!(financial_pick_after_detail(&picked, Some(&missing_scope)), None);
        let missing = Ok(None);
        assert_eq!(financial_pick_after_detail(&picked, Some(&missing)), None);
        let sign_in = Err(AssetsError::Unauthorized);
        assert_eq!(
            financial_pick_after_detail(&picked, Some(&sign_in)),
            picked.clone()
        );
        let conflict = Err(AssetsError::Conflict("changed".to_owned()));
        assert_eq!(
            financial_pick_after_detail(&picked, Some(&conflict)),
            picked.clone()
        );
        let current = Ok(Some(financial_detail("2")));
        assert_eq!(
            financial_pick_after_detail(&picked, Some(&current)),
            picked.clone()
        );
        assert_eq!(financial_pick_after_detail(&picked, None), picked);
    }

    #[test]
    fn financial_depreciate_blocker_follows_recognised_basis() {
        let mut view = financial_detail("fa1");
        assert!(financial_action_blocker(&view, "depreciate").is_some());
        view.detail.activation_journal_id = Some("jrn-act-1".to_owned());
        view.detail.depreciation_account_id = Some("acc-dep".to_owned());
        view.detail.depreciation_expense_account_id = Some("acc-exp".to_owned());
        assert_eq!(financial_action_blocker(&view, "depreciate"), None);
        view.disposals.push(FinancialDisposal {
            id: "disp1".to_owned(),
            asset_id: "fa1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            asset_version: 1,
            entry_date: "2026-02-01".to_owned(),
            proceeds_minor: 0,
            journal_id: None,
            period_id: None,
            proceeds_account_id: None,
            evidence_ref: None,
            created_by: None,
            decided_by: None,
            can_post: false,
            can_cancel: false,
        });
        assert!(financial_action_blocker(&view, "depreciate").is_some());
    }

    #[test]
    fn financial_depreciate_input_intent_and_receipt_match() {
        let view = financial_detail("fa1");
        assert_eq!(
            financial_depreciate_input_error(&view, "per1", "2026-02-15", &BTreeMap::new()),
            None
        );
        assert!(financial_depreciate_input_error(&view, "", "2026-02-15", &BTreeMap::new()).is_some());
        assert!(financial_depreciate_input_error(&view, "per1", "2026-02-30", &BTreeMap::new()).is_some());
        let held = FinancialIntent::Depreciate(FinancialDepreciateRequest {
            expected_version: 2,
            period_id: "per1".to_owned(),
            entry_date: "2026-02-15".to_owned(),
            dimensions: BTreeMap::new(),
            idempotency_key: "assets-financial-test-key".to_owned(),
        });
        assert_eq!(held.action(), "depreciate");
        assert_eq!(held.expected_version(), 2);
        let mut same = held.clone();
        if let FinancialIntent::Depreciate(request) = &mut same {
            request.period_id = "  per1  ".to_owned();
            request.idempotency_key = "assets-financial-other-key".to_owned();
        }
        assert!(same_financial_intent(&held, &same));
        let mut changed = held.clone();
        if let FinancialIntent::Depreciate(request) = &mut changed {
            request.entry_date = "2026-03-15".to_owned();
        }
        assert!(!same_financial_intent(&held, &changed));
        let done = FinancialDone::Depreciate(FinancialDepreciateOutcome {
            id: "fa1".to_owned(),
            status: "posted".to_owned(),
            version: 3,
            journal_id: "jrn-dep-1".to_owned(),
            amount: "31.07".to_owned(),
        });
        assert!(financial_done_matches(&done, &held, "fa1"));
        let zero = FinancialDone::Depreciate(FinancialDepreciateOutcome {
            id: "fa1".to_owned(),
            status: "posted".to_owned(),
            version: 3,
            journal_id: "jrn-dep-1".to_owned(),
            amount: "0.00".to_owned(),
        });
        assert!(!financial_done_matches(&zero, &held, "fa1"));
    }

    #[test]
    fn financial_depreciate_sequence_preview_follows_history() {
        let mut view = financial_detail("fa1");
        view.detail.in_service_date = "2026-01-15".to_owned();
        assert_eq!(financial_next_month(&view).as_deref(), Some("2026-01-31"));
        assert_eq!(
            financial_depreciate_input_error(&view, "per1", "2026-01-20", &BTreeMap::new()),
            None
        );
        assert!(
            financial_depreciate_input_error(&view, "per1", "2026-02-15", &BTreeMap::new())
                .is_some()
        );
        assert!(
            financial_depreciate_input_error(&view, "per1", "2026-01-01", &BTreeMap::new())
                .is_some()
        );
        view.depreciations.push(FinancialDepreciation {
            id: "dep1".to_owned(),
            month: "2026-01".to_owned(),
            entry_date: "2026-01-31".to_owned(),
            amount_minor: 100,
            journal_id: "j-dep-1".to_owned(),
        });
        assert_eq!(financial_next_month(&view).as_deref(), Some("2026-02-28"));
        assert_eq!(
            financial_depreciate_input_error(&view, "per1", "2026-02-15", &BTreeMap::new()),
            None
        );
    }

    #[test]
    fn financial_journal_links_use_canonical_href_and_skip_invalid() {
        let mut view = financial_detail("f1");
        view.detail.activation_journal_id = Some("j-act".to_owned());
        view.disposals.push(FinancialDisposal {
            id: "d1".to_owned(),
            asset_id: "f1".to_owned(),
            status: "posted".to_owned(),
            version: 1,
            asset_version: 1,
            entry_date: "2026-02-01".to_owned(),
            proceeds_minor: 500,
            journal_id: Some("j-disp".to_owned()),
            period_id: Some("p1".to_owned()),
            proceeds_account_id: Some("bank-1".to_owned()),
            evidence_ref: Some("Scrap certificate 7".to_owned()),
            created_by: Some("u-prep".to_owned()),
            decided_by: None,
            can_post: false,
            can_cancel: false,
        });
        view.depreciations.push(FinancialDepreciation {
            id: "dep1".to_owned(),
            month: "2026-02".to_owned(),
            entry_date: "2026-02-01".to_owned(),
            amount_minor: 100,
            journal_id: "j-dep".to_owned(),
        });
        let links = financial_journal_links("acme", &view);
        assert_eq!(links.len(), 3);
        assert_eq!(links[0].title, "Acquisition journal evidence");
        assert_eq!(links[0].amount, "/holdings/acme/finance/accounting/journals/j-act");
        assert_eq!(links[1].title, "Disposal journal evidence");
        assert_eq!(links[1].amount, "/holdings/acme/finance/accounting/journals/j-disp");
        assert_eq!(links[2].title, "Journal evidence");
        assert_eq!(links[2].amount, "/holdings/acme/finance/accounting/journals/j-dep");
        view.detail.activation_journal_id = Some("a/b".to_owned());
        view.disposals[0].journal_id = Some("  ".to_owned());
        view.depreciations[0].journal_id = "x?y".to_owned();
        assert!(financial_journal_links("acme", &view).is_empty());
        assert!(financial_journal_links("a/b", &financial_detail("f1")).is_empty());
    }

    #[test]
    fn disposal_record_text_shows_period_evidence_and_actors() {
        let mut view = financial_detail("f1");
        view.periods.push(PeriodOption {
            id: "p1".to_owned(),
            name: "Jan 2026".to_owned(),
            start_date: "2026-01-01".to_owned(),
            end_date: "2026-01-31".to_owned(),
            state: "closed".to_owned(),
            version: None,
        });
        view.accounts.push(AccountOption {
            id: "bank-1".to_owned(),
            chart_id: "ch1".to_owned(),
            code: "1101".to_owned(),
            name: "Bank".to_owned(),
            category: "asset".to_owned(),
            currency: Some("THB".to_owned()),
            control_kind: None,
            status: Some("active".to_owned()),
        });
        let disposal = FinancialDisposal {
            id: "d1".to_owned(),
            asset_id: "f1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            asset_version: 1,
            entry_date: "2026-02-01".to_owned(),
            proceeds_minor: 50_000,
            journal_id: None,
            period_id: Some("p1".to_owned()),
            proceeds_account_id: Some("bank-1".to_owned()),
            evidence_ref: Some("Scrap certificate 7".to_owned()),
            created_by: Some("u-prep".to_owned()),
            decided_by: None,
            can_post: true,
            can_cancel: true,
        };
        assert_eq!(
            disposal_record_text(&view, &disposal),
            "Period Jan 2026 · Scrap certificate 7 · Proceeds account 1101 · Bank · Prepared by u-prep"
        );
        assert_eq!(
            disposal_row(&disposal).sub,
            "Period p1 · Scrap certificate 7 · Proceeds account bank-1 · Prepared by u-prep"
        );
        view.disposals.push(disposal);
        assert_eq!(disposal_rows(&view)[0].sub, disposal_row(&view.disposals[0]).sub.replace("Period p1", "Period Jan 2026").replace("Proceeds account bank-1", "Proceeds account 1101 · Bank"));
        let unresolved = FinancialDisposal {
            proceeds_account_id: Some("bank-9".to_owned()),
            ..view.disposals[0].clone()
        };
        assert_eq!(
            disposal_record_text(&view, &unresolved),
            "Period Jan 2026 · Scrap certificate 7 · Proceeds account bank-9 · Prepared by u-prep"
        );
        let legacy = FinancialDisposal {
            period_id: None,
            proceeds_account_id: None,
            evidence_ref: None,
            created_by: None,
            decided_by: None,
            ..view.disposals[0].clone()
        };
        assert_eq!(disposal_record_text(&view, &legacy), "");
        assert_eq!(disposal_row(&legacy).sub, "");
    }

    #[test]
    fn disposal_journal_receipt_and_row_show_posted_journals() {
        let mut done = FinancialDecideOutcome {
            id: "d1".to_owned(),
            asset_id: "fa1".to_owned(),
            status: "posted".to_owned(),
            version: 2,
            journal_id: Some("j-disp".to_owned()),
            asset_version: 3,
            secondary_journal_ids: vec!["sj1".to_owned(), "sj2".to_owned()],
        };
        assert_eq!(
            disposal_journal_receipt(&done),
            "Journal j-disp · Secondary journals sj1, sj2"
        );
        done.secondary_journal_ids = vec![
            " sj1 ".to_owned(),
            String::new(),
            "sj1".to_owned(),
            "j-disp".to_owned(),
        ];
        assert_eq!(
            disposal_journal_receipt(&done),
            "Journal j-disp · Secondary journals sj1"
        );
        done.journal_id = None;
        done.secondary_journal_ids = Vec::new();
        assert_eq!(disposal_journal_receipt(&done), "");
        let mut disposal = FinancialDisposal {
            id: "d1".to_owned(),
            asset_id: "fa1".to_owned(),
            status: "posted".to_owned(),
            version: 2,
            asset_version: 3,
            entry_date: "2026-02-01".to_owned(),
            proceeds_minor: 50_000,
            journal_id: Some(" j-disp ".to_owned()),
            period_id: None,
            proceeds_account_id: None,
            evidence_ref: None,
            created_by: None,
            decided_by: None,
            can_post: false,
            can_cancel: false,
        };
        assert_eq!(disposal_row(&disposal).sub, "Journal j-disp");
        disposal.journal_id = Some("  ".to_owned());
        assert_eq!(disposal_row(&disposal).sub, "");
    }

    #[test]
    fn work_pick_after_detail_clears_denied_selection() {
        let picked = Some("2".to_owned());
        let denied = Err(AssetsError::Forbidden);
        assert_eq!(work_pick_after_detail(&picked, Some(&denied)), None);
        let missing_scope = Err(AssetsError::NotFound);
        assert_eq!(work_pick_after_detail(&picked, Some(&missing_scope)), None);
        let missing = Ok(None);
        assert_eq!(work_pick_after_detail(&picked, Some(&missing)), None);
        let sign_in = Err(AssetsError::Unauthorized);
        assert_eq!(
            work_pick_after_detail(&picked, Some(&sign_in)),
            picked.clone()
        );
        let conflict = Err(AssetsError::Conflict("changed".to_owned()));
        assert_eq!(
            work_pick_after_detail(&picked, Some(&conflict)),
            picked.clone()
        );
        let current = Ok(Some(work_detail("2")));
        assert_eq!(work_pick_after_detail(&picked, Some(&current)), picked.clone());
        assert_eq!(work_pick_after_detail(&picked, None), picked);
    }

    #[test]
    fn plan_pick_after_detail_clears_denied_selection() {
        let picked = Some("2".to_owned());
        let denied = Err(AssetsError::Forbidden);
        assert_eq!(plan_pick_after_detail(&picked, Some(&denied)), None);
        let missing_scope = Err(AssetsError::NotFound);
        assert_eq!(plan_pick_after_detail(&picked, Some(&missing_scope)), None);
        let missing = Ok(None);
        assert_eq!(plan_pick_after_detail(&picked, Some(&missing)), None);
        let sign_in = Err(AssetsError::Unauthorized);
        assert_eq!(
            plan_pick_after_detail(&picked, Some(&sign_in)),
            picked.clone()
        );
        let conflict = Err(AssetsError::Conflict("changed".to_owned()));
        assert_eq!(
            plan_pick_after_detail(&picked, Some(&conflict)),
            picked.clone()
        );
        let current = Ok(Some(plan_detail("2")));
        assert_eq!(plan_pick_after_detail(&picked, Some(&current)), picked.clone());
        assert_eq!(plan_pick_after_detail(&picked, None), picked);
    }

    #[test]
    fn selected_work_detail_hides_stale_record_after_pick_switch() {
        let picked = Some("2".to_owned());
        let stale = Ok(Some(work_detail("1")));
        assert!(selected_work_detail(&picked, Some(&stale)).is_none());
        let denied = Err(AssetsError::Forbidden);
        assert!(selected_work_detail(&picked, Some(&denied)).is_none());
        let missing = Ok(None);
        assert!(selected_work_detail(&picked, Some(&missing)).is_none());
        assert!(selected_work_detail(&picked, None).is_none());
        let current = Ok(Some(work_detail("2")));
        assert_eq!(
            selected_work_detail(&picked, Some(&current)).map(|view| view.work.id.as_str()),
            Some("2")
        );
    }

    #[test]
    fn selected_plan_detail_hides_stale_record_after_pick_switch() {
        let picked = Some("2".to_owned());
        let stale = Ok(Some(plan_detail("1")));
        assert!(selected_plan_detail(&picked, Some(&stale)).is_none());
        let denied = Err(AssetsError::Forbidden);
        assert!(selected_plan_detail(&picked, Some(&denied)).is_none());
        let missing = Ok(None);
        assert!(selected_plan_detail(&picked, Some(&missing)).is_none());
        assert!(selected_plan_detail(&picked, None).is_none());
        let current = Ok(Some(plan_detail("2")));
        assert_eq!(
            selected_plan_detail(&picked, Some(&current)).map(|view| view.plan.id.as_str()),
            Some("2")
        );
    }

    #[test]
    fn ctx_scope_changes_on_switch() {
        let base = ctx_scope("acme", 0x1000, "a1");
        assert_eq!(base, ctx_scope("acme", 0x1000, "a1"));
        assert_ne!(base, ctx_scope("northstar", 0x1000, "a1"));
        assert_ne!(base, ctx_scope("acme", 0x2000, "a1"));
        assert_ne!(base, ctx_scope("acme", 0x1000, "a2"));
        let stamped = scoped_key("acme", "co1|u-1", "a1");
        assert_eq!(stamped, scoped_key("acme", "co1|u-1", "a1"));
        assert_ne!(stamped, scoped_key("acme", "co1|u-2", "a1"));
        assert_ne!(stamped, scoped_key("acme", "co2|u-1", "a1"));
        assert_ne!(stamped, scoped_key("acme", "co1|u-1", "a2"));
    }
}

#[cfg(test)]
mod physical_register_screen_tests {
    use crate::port::FinancialDetail;

    use super::*;

    fn link(id: &str) -> FinancialLink {
        FinancialLink {
            id: id.to_owned(),
            code: "AST-1".to_owned(),
            name: "Pump".to_owned(),
            status: "in_service".to_owned(),
            version: 2,
        }
    }

    fn fin_view(status: &str, links: Vec<FinancialLink>) -> FinancialDetailView {
        FinancialDetailView {
            detail: FinancialDetail {
                id: "fa1".to_owned(),
                asset_number: "FIN-1".to_owned(),
                name: "Pump".to_owned(),
                status: status.to_owned(),
                version: 1,
                currency: "THB".to_owned(),
                cost_minor: 1000,
                book_value_minor: 1000,
                chart_id: String::new(),
                account_id: String::new(),
                depreciation_account_id: None,
                depreciation_expense_account_id: None,
                residual_minor: 0,
                useful_life_months: 36,
                in_service_date: String::new(),
                accumulated_depreciation_minor: 0,
                activation_journal_id: None,
                can_edit: false,
                can_cancel: false,
                can_recognize: false,
                can_prepare_disposal: false,
            },
            context_key: None,
            can_register_physical: false,
            disposals: Vec::new(),
            events: Vec::new(),
            depreciations: Vec::new(),
            physical_links: links,
            accounts: Vec::new(),
            periods: Vec::new(),
            dimensions: Vec::new(),
            dimension_values: Vec::new(),
            prerequisites: FinancialPrerequisites {
                available: false,
                context_key: None,
                unavailable_reason: None,
                can_create_chart: false,
                can_create_account: false,
                can_create_period: false,
                can_confirm_rate: false,
                charts: Vec::new(),
                accounts: Vec::new(),
                periods: Vec::new(),
                rates: Vec::new(),
            },
        }
    }

    fn fin_page(ctx: Option<&str>, available: bool, can: bool) -> FinancialPage {
        FinancialPage {
            available,
            context_key: ctx.map(str::to_owned),
            unavailable_reason: None,
            can_create: false,
            can_read_physical_register: false,
            can_register_physical: can,
            items: Vec::new(),
            accounts: Vec::new(),
            periods: Vec::new(),
            dimensions: Vec::new(),
            dimension_values: Vec::new(),
            prerequisites: FinancialPrerequisites {
                available: false,
                context_key: None,
                unavailable_reason: None,
                can_create_chart: false,
                can_create_account: false,
                can_create_period: false,
                can_confirm_rate: false,
                charts: Vec::new(),
                accounts: Vec::new(),
                periods: Vec::new(),
                rates: Vec::new(),
            },
        }
    }

    #[test]
    fn register_href_builds_list_and_record_paths() {
        assert_eq!(
            register_href("acme", None),
            Some("/holdings/acme/services/assets/register".to_owned())
        );
        assert_eq!(
            register_href(" acme-1_a ", Some(" ast-1 ")),
            Some("/holdings/acme-1_a/services/assets/register/ast-1".to_owned())
        );
        assert_eq!(
            register_href("acme", Some("a_2.5:x")),
            Some("/holdings/acme/services/assets/register/a_2%2E5%3Ax".to_owned())
        );
        assert_eq!(
            register_href("acme", Some("...")),
            Some("/holdings/acme/services/assets/register/%2E%2E%2E".to_owned())
        );
    }

    #[test]
    fn register_href_rejects_unsafe_slug_and_id() {
        assert_eq!(register_href("", None), None);
        assert_eq!(register_href("  ", None), None);
        assert_eq!(register_href("a/b", None), None);
        assert_eq!(register_href("a.b", None), None);
        assert_eq!(register_href("a b", None), None);
        assert_eq!(register_href(&"x".repeat(181), None), None);
        assert_eq!(register_href("acme", Some("")), None);
        assert_eq!(register_href("acme", Some("   ")), None);
        assert_eq!(register_href("acme", Some("a/b")), None);
        assert_eq!(register_href("acme", Some("a?b")), None);
        assert_eq!(register_href("acme", Some("a#b")), None);
        assert_eq!(register_href("acme", Some("a b")), None);
        assert_eq!(register_href("acme", Some(&"x".repeat(181))), None);
        assert_eq!(register_href("acme", Some(".")), None);
        assert_eq!(register_href("acme", Some("..")), None);
        assert_eq!(register_href("acme", Some(" .. ")), None);
    }

    #[test]
    fn linked_register_rows_link_valid_records_and_keep_invalid_visible() {
        let rows = linked_register_rows(
            "acme",
            &[link("ast-1"), link("bad/id"), link("ast-2")],
        );
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].id, "ast-1");
        assert_eq!(rows[0].title, "AST-1 · Pump · in_service");
        assert_eq!(rows[0].sub, "v2");
        assert_eq!(
            rows[0].amount,
            "/holdings/acme/services/assets/register/ast-1"
        );
        assert_eq!(rows[1].id, "bad/id");
        assert_eq!(rows[1].amount, "");
        assert_eq!(
            rows[2].amount,
            "/holdings/acme/services/assets/register/ast-2"
        );
        assert!(linked_register_rows("", &[link("ast-1")])[0].amount.is_empty());
        assert!(linked_register_rows("acme", &[]).is_empty());
    }

    #[test]
    fn register_prompt_visible_needs_flag_in_service_and_no_links() {
        assert!(register_prompt_visible(
            true,
            &fin_view("in_service", Vec::new())
        ));
        assert!(!register_prompt_visible(
            false,
            &fin_view("in_service", Vec::new())
        ));
        assert!(!register_prompt_visible(
            true,
            &fin_view("draft", Vec::new())
        ));
        assert!(!register_prompt_visible(
            true,
            &fin_view("in_service", vec![link("ast-1")])
        ));
    }

    #[test]
    fn register_prompt_trusted_denies_mismatch_and_missing_context() {
        let sized = |ctx: Option<&str>| {
            let mut sized = fin_view("in_service", Vec::new());
            sized.context_key = ctx.map(str::to_owned);
            sized.can_register_physical = true;
            sized
        };
        let view = sized(Some("ctx-a"));
        assert!(register_prompt_trusted(
            Some(&fin_page(Some("ctx-a"), true, true)),
            &view
        ));
        assert!(register_prompt_trusted(
            Some(&fin_page(Some(" ctx-a "), true, true)),
            &view
        ));
        assert!(!register_prompt_trusted(
            Some(&fin_page(Some("ctx-b"), true, true)),
            &view
        ));
        assert!(!register_prompt_trusted(None, &view));
        assert!(!register_prompt_trusted(
            Some(&fin_page(None, true, true)),
            &view
        ));
        assert!(!register_prompt_trusted(
            Some(&fin_page(Some("ctx-a"), true, true)),
            &sized(None)
        ));
        assert!(!register_prompt_trusted(
            Some(&fin_page(None, true, true)),
            &sized(None)
        ));
        assert!(!register_prompt_trusted(
            Some(&fin_page(Some(""), true, true)),
            &sized(Some(""))
        ));
        assert!(!register_prompt_trusted(
            Some(&fin_page(Some("ctx-a"), false, true)),
            &view
        ));
        assert!(!register_prompt_trusted(
            Some(&fin_page(Some("ctx-a"), true, false)),
            &view
        ));
        let mut unflagged = sized(Some("ctx-a"));
        unflagged.can_register_physical = false;
        assert!(!register_prompt_trusted(
            Some(&fin_page(Some("ctx-a"), true, true)),
            &unflagged
        ));
        let mut draft = fin_view("draft", Vec::new());
        draft.context_key = Some("ctx-a".to_owned());
        draft.can_register_physical = true;
        assert!(!register_prompt_trusted(
            Some(&fin_page(Some("ctx-a"), true, true)),
            &draft
        ));
        let mut linked = fin_view("in_service", vec![link("ast-1")]);
        linked.context_key = Some("ctx-a".to_owned());
        linked.can_register_physical = true;
        assert!(!register_prompt_trusted(
            Some(&fin_page(Some("ctx-a"), true, true)),
            &linked
        ));
    }

    #[test]
    fn register_prompt_detail_uses_view_flag_and_retains_conditions() {
        let mut ready = fin_view("in_service", Vec::new());
        assert!(!register_prompt_detail(&ready));
        ready.can_register_physical = true;
        assert!(register_prompt_detail(&ready));
        let mut draft = fin_view("draft", Vec::new());
        draft.can_register_physical = true;
        assert!(!register_prompt_detail(&draft));
        let mut linked = fin_view("in_service", vec![link("ast-1")]);
        linked.can_register_physical = true;
        assert!(!register_prompt_detail(&linked));
    }

    #[test]
    fn retry_after_reject_allows_confirmed_rejections_only() {
        assert!(retry_after_reject(&AssetsError::Invalid("x".to_owned())));
        assert!(retry_after_reject(&AssetsError::Conflict("x".to_owned())));
        assert!(retry_after_reject(&AssetsError::Forbidden));
        assert!(retry_after_reject(&AssetsError::Unauthorized));
        assert!(retry_after_reject(&AssetsError::NotFound));
        assert!(!retry_after_reject(&AssetsError::Unavailable(
            "x".to_owned()
        )));
    }
}

#[cfg(test)]
mod sign_in_href_tests {
    use super::*;

    #[test]
    fn sign_in_href_offers_login_only_for_signed_out_state() {
        assert_eq!(sign_in_href(&AssetsError::Unauthorized), Some("/login"));
        assert_eq!(sign_in_href(&AssetsError::Forbidden), None);
        assert_eq!(sign_in_href(&AssetsError::NotFound), None);
        assert_eq!(
            sign_in_href(&AssetsError::Conflict("changed".to_owned())),
            None
        );
        assert_eq!(
            sign_in_href(&AssetsError::Unavailable("down".to_owned())),
            None
        );
        assert_eq!(sign_in_href(&AssetsError::Invalid("bad".to_owned())), None);
    }
}

#[cfg(test)]
mod plan_close_guard_tests {
    use super::*;

    #[test]
    fn revise_edits_are_dirty_until_reverted_or_held() {
        assert!(!revise_dirty(
            "Title", "Title", "normal", "normal", "u2", "u2", "30", "30", "2026-01-01T09:00",
            "2026-01-01T09:00", "Asia/Bangkok", "Asia/Bangkok", "7", "7", "", false
        ));
        assert!(revise_dirty(
            "Other", "Title", "normal", "normal", "u2", "u2", "30", "30", "2026-01-01T09:00",
            "2026-01-01T09:00", "Asia/Bangkok", "Asia/Bangkok", "7", "7", "", false
        ));
        assert!(revise_dirty(
            "Title", "Title", "high", "normal", "u2", "u2", "30", "30", "2026-01-01T09:00",
            "2026-01-01T09:00", "Asia/Bangkok", "Asia/Bangkok", "7", "7", "", false
        ));
        assert!(revise_dirty(
            "Title", "Title", "normal", "normal", "u9", "u2", "30", "30", "2026-01-01T09:00",
            "2026-01-01T09:00", "Asia/Bangkok", "Asia/Bangkok", "7", "7", "", false
        ));
        assert!(revise_dirty(
            "Title", "Title", "normal", "normal", "u2", "u2", "14", "30", "2026-01-01T09:00",
            "2026-01-01T09:00", "Asia/Bangkok", "Asia/Bangkok", "7", "7", "", false
        ));
        assert!(revise_dirty(
            "Title", "Title", "normal", "normal", "u2", "u2", "30", "30", "2026-02-01T09:00",
            "2026-01-01T09:00", "Asia/Bangkok", "Asia/Bangkok", "7", "7", "", false
        ));
        assert!(revise_dirty(
            "Title", "Title", "normal", "normal", "u2", "u2", "30", "30", "2026-01-01T09:00",
            "2026-01-01T09:00", "UTC", "Asia/Bangkok", "7", "7", "", false
        ));
        assert!(revise_dirty(
            "Title", "Title", "normal", "normal", "u2", "u2", "30", "30", "2026-01-01T09:00",
            "2026-01-01T09:00", "Asia/Bangkok", "Asia/Bangkok", "3", "7", "", false
        ));
        assert!(revise_dirty(
            "Title", "Title", "normal", "normal", "u2", "u2", "30", "30", "2026-01-01T09:00",
            "2026-01-01T09:00", "Asia/Bangkok", "Asia/Bangkok", "7", "7", "why", false
        ));
        assert!(revise_dirty(
            "Title", "Title", "normal", "normal", "u2", "u2", "30", "30", "2026-01-01T09:00",
            "2026-01-01T09:00", "Asia/Bangkok", "Asia/Bangkok", "7", "7", "", true
        ));
        assert!(!revise_dirty(
            "Title", "Title", "normal", "normal", "u2", "u2", "30", "30", "2026-01-01T09:00",
            "2026-01-01T09:00", "Asia/Bangkok", "Asia/Bangkok", "7", "7", "  ", false
        ));
    }

    #[test]
    fn plan_action_edits_are_dirty_until_reverted_or_held() {
        assert!(!plan_action_dirty("activate", "activate", "", false));
        assert!(plan_action_dirty("pause", "activate", "", false));
        assert!(plan_action_dirty("activate", "activate", "why", false));
        assert!(plan_action_dirty("activate", "activate", "", true));
        assert!(!plan_action_dirty("activate", "activate", "  ", false));
    }

    #[test]
    fn finance_asset_href_targets_linked_finance_record() {
        assert_eq!(
            finance_asset_href("acme", "fin-1"),
            Some("/holdings/acme/services/assets/accounting/fin-1".to_owned())
        );
        assert_eq!(
            finance_asset_href(" acme ", " fin-1 "),
            Some("/holdings/acme/services/assets/accounting/fin-1".to_owned())
        );
        assert_eq!(finance_asset_href("", "fin-1"), None);
        assert_eq!(finance_asset_href("acme", ""), None);
        assert_eq!(finance_asset_href("acme", "  "), None);
        assert_eq!(finance_asset_href("acme", "."), None);
        assert_eq!(finance_asset_href("acme", ".."), None);
        assert_eq!(finance_asset_href("acme/x", "fin-1"), None);
        assert_eq!(finance_asset_href("acme", "../x"), None);
        assert_eq!(finance_asset_href("acme", "a/b"), None);
    }
}

#[cfg(test)]
mod financial_period_input_tests {
    use super::*;

    #[test]
    fn backwards_period_end_before_start_is_actionable() {
        assert_eq!(
            financial_period_input_error("2026-02", "2026-02-01", "2026-01-01"),
            Some("Period end must be on or after its start.")
        );
        assert_eq!(
            financial_period_input_error("2026-02", " 2026-02-01 ", " 2026-01-01 "),
            Some("Period end must be on or after its start.")
        );
    }

    #[test]
    fn forward_and_single_day_periods_pass() {
        assert_eq!(
            financial_period_input_error("2026-01", "2026-01-01", "2026-01-31"),
            None
        );
        assert_eq!(
            financial_period_input_error("2026-01", "2026-01-01", "2026-01-01"),
            None
        );
    }

    #[test]
    fn invalid_dates_and_name_keep_prior_errors() {
        assert_eq!(
            financial_period_input_error("2026-01", "2026-13-01", "2026-01-01"),
            Some("Enter valid period dates.")
        );
        assert_eq!(
            financial_period_input_error("", "2026-02-01", "2026-01-01"),
            Some("Enter a period name between 1 and 100 characters.")
        );
    }
}
