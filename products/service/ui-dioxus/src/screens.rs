use std::sync::Arc;

use dioxus::prelude::*;

use serde_json::Value;

use crate::port::{
    Agreement, AgreementAsset, AgreementReceipt, AgreementReviewAction, AgreementWorkspace, Card,
    CardAct, CollabReceipt, CustomerConfirmation, CustomerPreparation, DispatchAction,
    DispatchRoster, Exception, ExceptionAction, ExceptionDetail, ExceptionPage,
    ExecutiveBreakdown, ExecutiveEvidenceItem, ExecutiveEvidenceQuery, ExecutiveEvidenceRecord,
    ExecutiveEvidenceRow, ExecutiveMetric, ExecutiveQuery, ExecutiveReport, ExecutiveRow,
    ExecutiveSource, InboxAct,
    InboxItem, InboxPage, InboxReceipt, InitialCountAction, InitialCountAllocation,
    InitialCountFlow, InitialCountRecord, InitialCountReceipt, InitialCountWorkspace, IssueAllocation,
    Job,
    JobDetail, JobPage, OpenContext, OrderCreateReceipt, OrderCreateSource, PartsAccount,
    PartsChart,
    PartsMapping, PartsPrerequisites, PartsReceipt, PartsSetup, Person, PrereqAccountReceipt,
    PrereqChartReceipt, PrereqPeriod, PrereqPeriodReceipt, PrereqRate, PrereqRateReceipt,
    BillingReleaseReceipt, Relation, RequestReceipt, Reservation, SalesIdentity, ServiceError,
    ServicePort,
    StockMasterReceipt, Support, SupportDetail, TicketReference, UploadFile, VisitFilesPage,
    VisitLink, VisitPurpose, VisitSet, billing_of, consumption_of, history_entry_of, part_row_of,
    visit_file_ok, visit_media_type,
};

const CSS: &str = include_str!("service.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub tag: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a ServiceError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, ServiceError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn selection_current<T: PartialEq>(started: &T, now: &T) -> bool {
    started == now
}

pub fn fresh_or_none<T>(
    current: bool,
    result: Result<Option<T>, ServiceError>,
) -> Result<Option<T>, ServiceError> {
    if current {
        result
    } else {
        Ok(None)
    }
}

pub fn error_line(error: &ServiceError) -> String {
    match error {
        ServiceError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        ServiceError::Forbidden => "You don't have permission to do this in this workspace. Ask an administrator if you need access.".to_owned(),
        ServiceError::NotFound => "That record was not found.".to_owned(),
        ServiceError::Conflict(message, _) => message.clone(),
        ServiceError::Unavailable(message) => message.clone(),
        ServiceError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &ServiceError) -> bool {
    matches!(
        error,
        ServiceError::Unauthorized | ServiceError::Unavailable(_)
    )
}

pub fn job_reload(error: &ServiceError) -> bool {
    matches!(error, ServiceError::Forbidden | ServiceError::Conflict(..))
}

pub fn agreement_workspace_stale(error: &ServiceError) -> bool {
    matches!(error, ServiceError::Unavailable(message) if message == "malformed agreement workspace")
}

pub fn stamp(at: &Option<i64>) -> String {
    match at {
        Some(value) if *value >= 1 => stamp_at(at),
        _ => "—".to_owned(),
    }
}

pub fn job_title(job: &Job) -> String {
    job.issue.trim().to_owned()
}

pub fn job_row(job: &Job) -> Row {
    Row {
        id: job.id.clone(),
        title: job_title(job),
        sub: join_bits(&[&job.site, &job.technician]),
        tag: job.status.clone(),
    }
}

pub fn exception_title(exc: &Exception) -> String {
    exc.title.trim().to_owned()
}

pub fn exception_row(exc: &Exception) -> Row {
    Row {
        id: exc.id.clone(),
        title: exception_title(exc),
        sub: join_bits(&[&exc.issue, &exc.area, &exc.status]),
        tag: exc.priority.clone(),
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

pub fn job_rows(page: &JobPage) -> Vec<Row> {
    page.items.iter().map(job_row).collect()
}

pub fn exception_rows(page: &ExceptionPage) -> Vec<Row> {
    page.items.iter().map(exception_row).collect()
}

pub fn exception_summary(page: &ExceptionPage) -> (usize, usize) {
    let mut active = 0;
    let mut awaiting_review = 0;
    for exc in &page.items {
        if matches!(exc.status.as_str(), "closed" | "cancelled") {
            continue;
        }
        active += 1;
        if exc.status == "awaiting_review" {
            awaiting_review += 1;
        }
    }
    (active, awaiting_review)
}

pub fn exception_summary_line(page: &ExceptionPage) -> String {
    let (active, awaiting_review) = exception_summary(page);
    format!("{active} active · {awaiting_review} awaiting independent review")
}

pub fn support_title(support: &Support) -> String {
    support.title.trim().to_owned()
}

pub fn support_managed_text(managed: bool) -> &'static str {
    if managed {
        "This case is managed in Field Service. Continue its service order to change its state."
    } else {
        "Support case readback. Continue in the Support workspace to manage this case."
    }
}

pub fn actions_for(job: &Job) -> Vec<DispatchAction> {
    let mut out = Vec::new();
    if DispatchAction::Schedule.allows(&job.status) {
        out.push(DispatchAction::Schedule);
    }
    if DispatchAction::Dispatch.allows(&job.status) {
        out.push(DispatchAction::Dispatch);
    }
    if DispatchAction::Start.allows(&job.status) {
        out.push(DispatchAction::Start);
    }
    out
}

pub fn queue_counts(page: &JobPage) -> (usize, usize, usize) {
    let mut open = 0;
    let mut scheduled = 0;
    let mut dispatched = 0;
    for job in &page.items {
        match job.status.as_str() {
            "open" => open += 1,
            "scheduled" => scheduled += 1,
            "dispatched" => dispatched += 1,
            _ => {}
        }
    }
    (open, scheduled, dispatched)
}

pub fn queue_label(status: &str) -> &'static str {
    match status {
        "open" => "open",
        "scheduled" => "scheduled",
        "dispatched" => "dispatched",
        _ => "other",
    }
}

pub fn filter_jobs(page: &JobPage, queue: &str, query: &str) -> Vec<Job> {
    let needle = query.trim().to_lowercase();
    page.items
        .iter()
        .filter(|job| queue == "all" || queue_label(&job.status) == queue)
        .filter(|job| {
            needle.is_empty()
                || job_title(job).to_lowercase().contains(&needle)
                || job.site.to_lowercase().contains(&needle)
                || job.technician.to_lowercase().contains(&needle)
                || job.status.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisitDraft {
    pub id: String,
    pub action: DispatchAction,
    pub expected_version: i64,
    pub technician_id: Option<String>,
    pub scheduled_at: Option<i64>,
    pub reason: String,
    pub key: String,
}

pub fn draft_ok(action: DispatchAction, technician: &str, at_text: &str, reason: &str) -> bool {
    let reason_len = reason.trim().chars().count();
    if !(3..=3000).contains(&reason_len) {
        return false;
    }
    if action.needs_schedule() {
        !technician.trim().is_empty() && epoch_at(at_text).is_some_and(|at| at >= 1)
    } else {
        true
    }
}

pub fn dispatch_at_invalid(at_text: &str) -> bool {
    !at_text.trim().is_empty() && epoch_at(at_text).is_none()
}

pub fn dispatch_reason_invalid(reason: &str) -> bool {
    let reason_len = reason.trim().chars().count();
    !reason.trim().is_empty() && !(3..=3000).contains(&reason_len)
}

pub fn dispatch_readback_line(done: &Job) -> String {
    let technician = if done.technician.is_empty() {
        "—"
    } else {
        done.technician.as_str()
    };
    format!(
        "{} · Technician {} · Scheduled {} · version {}",
        done.status,
        technician,
        stamp(&done.scheduled_at),
        done.version
    )
}

pub fn visit_replay_held(
    held: Option<&VisitDraft>,
    job_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == job_id) && error.is_some_and(retryable)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisitSubmit {
    Replay,
    Pending,
    Fresh,
}

pub fn visit_submit_of(
    held: Option<&VisitDraft>,
    job_id: &str,
    error: Option<&ServiceError>,
    in_flight: bool,
) -> VisitSubmit {
    if visit_replay_held(held, job_id, error) {
        return VisitSubmit::Replay;
    }
    if held.is_some_and(|draft| draft.id == job_id) && in_flight {
        return VisitSubmit::Pending;
    }
    VisitSubmit::Fresh
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompleteDraft {
    pub id: String,
    pub expected_version: i64,
    pub labor_minutes: i64,
    pub evidence: String,
    pub customer_confirmation: String,
    pub reason: String,
    pub key: String,
}

pub fn labor_minutes_of(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let value: i64 = trimmed.parse().ok()?;
    if (0..=9_007_199_254_740_991).contains(&value) {
        Some(value)
    } else {
        None
    }
}

pub fn completion_draft_ok(labor: &str, evidence: &str, confirmation: &str, reason: &str) -> bool {
    labor_minutes_of(labor).is_some()
        && (3..=4000).contains(&evidence.trim().chars().count())
        && (3..=4000).contains(&confirmation.trim().chars().count())
        && (3..=3000).contains(&reason.trim().chars().count())
}

pub fn completion_open(job: &Job) -> bool {
    job.status == "in_visit"
}

pub fn complete_replay_held(
    held: Option<&CompleteDraft>,
    job_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == job_id) && error.is_some_and(retryable)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompleteSubmit {
    Replay,
    Pending,
    Fresh,
}

pub fn complete_submit_of(
    held: Option<&CompleteDraft>,
    job_id: &str,
    error: Option<&ServiceError>,
    in_flight: bool,
) -> CompleteSubmit {
    if complete_replay_held(held, job_id, error) {
        return CompleteSubmit::Replay;
    }
    if held.is_some_and(|draft| draft.id == job_id) && in_flight {
        return CompleteSubmit::Pending;
    }
    CompleteSubmit::Fresh
}

pub fn completion_draft_survives_reload(error: &ServiceError) -> bool {
    job_reload(error) || retryable(error)
}

pub fn work_order_draft_survives_reload(
    error: Option<&ServiceError>,
    draft_id: Option<&str>,
    record_id: &str,
) -> bool {
    draft_id.is_some_and(|draft_id| draft_id == record_id)
        && !record_id.is_empty()
        && error.is_some_and(|error| job_reload(error) || retryable(error))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumeDraft {
    pub id: String,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

pub fn resume_draft_ok(reason: &str) -> bool {
    (3..=3000).contains(&reason.trim().chars().count())
}

pub fn resume_open(job: &Job) -> bool {
    job.status == "exception"
}

pub fn resume_replay_held(
    held: Option<&ResumeDraft>,
    job_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == job_id) && error.is_some_and(retryable)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisitExceptionDraft {
    pub id: String,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

pub fn visit_exception_draft_ok(reason: &str) -> bool {
    (3..=3000).contains(&reason.trim().chars().count())
}

pub fn visit_exception_open(job: &Job) -> bool {
    matches!(job.status.as_str(), "dispatched" | "in_visit")
}

pub fn visit_exception_replay_held(
    held: Option<&VisitExceptionDraft>,
    job_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == job_id) && error.is_some_and(retryable)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingReleaseDraft {
    pub id: String,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

pub fn billing_release_draft_ok(reason: &str) -> bool {
    (3..=3000).contains(&reason.trim().chars().count())
}

pub fn billing_release_open(job: &Job) -> bool {
    job.status == "completed"
}

pub fn billing_release_replay_held(
    held: Option<&BillingReleaseDraft>,
    job_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == job_id) && error.is_some_and(retryable)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CancelDraft {
    pub id: String,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

pub fn cancel_draft_ok(reason: &str) -> bool {
    (3..=3000).contains(&reason.trim().chars().count())
}

pub fn cancel_open(job: &Job) -> bool {
    matches!(job.status.as_str(), "open" | "scheduled" | "dispatched" | "exception")
}

pub fn cancel_replay_held(
    held: Option<&CancelDraft>,
    job_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == job_id) && error.is_some_and(retryable)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomerDraft {
    pub expected_version: i64,
    pub context_key: String,
    pub code: String,
    pub name: String,
    pub currency: String,
    pub tax_registration: Option<String>,
    pub payment_terms_days: i64,
    pub credit_limit: String,
    pub key: String,
}

pub fn customer_terms_of(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let value: i64 = trimmed.parse().ok()?;
    if (0..=365).contains(&value) {
        Some(value)
    } else {
        None
    }
}

pub fn customer_draft_ok(
    prep: &CustomerPreparation,
    code: &str,
    name: &str,
    currency: &str,
    tax_registration: &str,
    terms: &str,
    credit_limit: &str,
) -> bool {
    customer_create_open(prep)
        && (1..=64).contains(&code.trim().encode_utf16().count())
        && (1..=200).contains(&name.trim().encode_utf16().count())
        && prep
            .currencies
            .iter()
            .any(|row| row.code == currency.trim())
        && tax_registration.trim().encode_utf16().count() <= 100
        && customer_terms_of(terms).is_some()
        && crate::port::credit_minor_of(credit_limit).is_some()
}

pub fn customer_create_open(prep: &CustomerPreparation) -> bool {
    prep.available
        && prep.can_create
        && prep
            .context_key
            .as_deref()
            .is_some_and(|value| !value.is_empty())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestDraft {
    pub agreement_id: String,
    pub agreement_version: i64,
    pub title: String,
    pub issue: String,
    pub site: String,
    pub technician_id: String,
    pub scheduled_at: Option<i64>,
    pub key: String,
}

pub fn request_open(agreement: &Agreement) -> bool {
    agreement.can_request
}

pub fn request_scheduled_of(text: &str) -> Option<Option<i64>> {
    if text.trim().is_empty() {
        Some(None)
    } else {
        epoch_at(text.trim()).map(Some)
    }
}

pub fn request_draft_ok(
    workspace: &AgreementWorkspace,
    agreement_id: &str,
    technician_id: &str,
    title: &str,
    issue: &str,
    site: &str,
    scheduled: &str,
) -> bool {
    workspace
        .agreements
        .iter()
        .find(|row| row.id == agreement_id.trim())
        .is_some_and(request_open)
        && (1..=400).contains(&technician_id.trim().encode_utf16().count())
        && (3..=160).contains(&title.trim().chars().count())
        && (3..=3000).contains(&issue.trim().chars().count())
        && (3..=300).contains(&site.trim().chars().count())
        && request_scheduled_of(scheduled).is_some()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderDraft {
    pub ticket_id: String,
    pub ticket_version: i64,
    pub customer_id: String,
    pub agreement_id: String,
    pub agreement_version: i64,
    pub asset_id: Option<String>,
    pub issue: String,
    pub site: String,
    pub technician_id: String,
    pub scheduled_at: Option<i64>,
    pub key: String,
}

pub fn order_create_open(source: &OrderCreateSource) -> bool {
    source.can_create_order
}

pub fn order_agreements_for<'a>(
    source: &'a OrderCreateSource,
    ticket: &TicketReference,
) -> Vec<&'a Agreement> {
    source
        .agreements
        .iter()
        .filter(|row| {
            request_open(row)
                && row.customer_id == ticket.customer_id
                && row.branch_id == ticket.branch_id
                && row.department_id == ticket.department_id
        })
        .collect()
}

pub fn order_assets_for<'a>(
    source: &'a OrderCreateSource,
    ticket: &TicketReference,
) -> Vec<&'a AgreementAsset> {
    source
        .assets
        .iter()
        .filter(|row| row.branch_id == ticket.branch_id)
        .collect()
}

pub fn order_asset_of(
    source: &OrderCreateSource,
    agreement: &Agreement,
    chosen: &str,
) -> Option<String> {
    if let Some(id) = &agreement.asset_id {
        return Some(id.clone());
    }
    let chosen = chosen.trim();
    if chosen.is_empty() || !source.can_use_asset_references {
        return None;
    }
    Some(chosen.to_owned())
}

pub fn order_draft_ok(
    source: &OrderCreateSource,
    people: &[Person],
    ticket_id: &str,
    agreement_id: &str,
    asset_pick: &str,
    technician_id: &str,
    issue: &str,
    site: &str,
    scheduled: &str,
) -> bool {
    if !order_create_open(source) {
        return false;
    }
    let Some(ticket) = source
        .tickets
        .iter()
        .find(|row| row.id == ticket_id.trim())
    else {
        return false;
    };
    let Some(agreement) = order_agreements_for(source, ticket)
        .into_iter()
        .find(|row| row.id == agreement_id.trim())
    else {
        return false;
    };
    let asset_ok = match &agreement.asset_id {
        Some(id) => {
            let pick = asset_pick.trim();
            pick.is_empty() || pick == id
        }
        None => {
            let pick = asset_pick.trim();
            pick.is_empty()
                || (source.can_use_asset_references
                    && order_assets_for(source, ticket)
                        .iter()
                        .any(|row| row.id == pick))
        }
    };
    asset_ok
        && people
            .iter()
            .any(|row| row.id == technician_id.trim())
        && (3..=3000).contains(&issue.trim().chars().count())
        && (3..=300).contains(&site.trim().chars().count())
        && request_scheduled_of(scheduled).is_some()
}

pub fn customer_unavailable_text(reason: Option<&str>) -> &'static str {
    match reason {
        Some("purchase-required") => {
            "Service customer preparation needs an active Service and Finance purchase for this company."
        }
        _ => "Ask a current Company Finance preparer to create the customer, then choose it in the service agreement.",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgreementDraft {
    pub branch_id: String,
    pub department_id: Option<String>,
    pub customer_id: String,
    pub asset_id: Option<String>,
    pub title: String,
    pub start_date: String,
    pub end_date: String,
    pub currency: String,
    pub visit_rate_minor: i64,
    pub warranty_discount_bps: i64,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgreementReviewDraft {
    pub id: String,
    pub action: AgreementReviewAction,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

pub fn agreement_review_replay_held(
    held: Option<&AgreementReviewDraft>,
    agreement_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == agreement_id) && error.is_some_and(retryable)
}

pub fn agreement_minor_of(text: &str) -> Option<i64> {
    crate::port::credit_minor_of(text).filter(|value| *value >= 0)
}

pub fn warranty_bps_of(text: &str) -> Option<i64> {
    agreement_minor_of(text).filter(|value| *value <= 10_000)
}

pub fn minor_label(minor: i64) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let value = minor.unsigned_abs();
    format!("{sign}{}.{:02}", value / 100, value % 100)
}

pub fn agreement_currency_of(ws: &AgreementWorkspace, customer_id: &str) -> String {
    ws.customers
        .iter()
        .find(|row| row.id == customer_id.trim())
        .map(|row| row.currency.clone())
        .unwrap_or_default()
}

pub fn agreement_branches(ws: &AgreementWorkspace) -> Vec<crate::port::AgreementNode> {
    ws.nodes
        .iter()
        .filter(|node| node.kind != "department")
        .cloned()
        .collect()
}

pub fn agreement_departments(ws: &AgreementWorkspace, branch_id: &str) -> Vec<crate::port::AgreementNode> {
    ws.nodes
        .iter()
        .filter(|node| node.kind == "department" && node.branch_id == branch_id.trim())
        .cloned()
        .collect()
}

pub fn agreement_assets(ws: &AgreementWorkspace, branch_id: &str) -> Vec<crate::port::AgreementAsset> {
    if !ws.can_use_asset_references {
        return Vec::new();
    }
    ws.assets
        .iter()
        .filter(|asset| asset.branch_id == branch_id.trim())
        .cloned()
        .collect()
}

pub fn agreement_create_open(ws: &AgreementWorkspace) -> bool {
    ws.can_create_agreement && !ws.customers.is_empty() && !agreement_branches(ws).is_empty()
}

#[allow(clippy::too_many_arguments)]
pub fn agreement_draft_ok(
    ws: &AgreementWorkspace,
    branch_id: &str,
    department_id: &str,
    customer_id: &str,
    asset_id: &str,
    title: &str,
    start_date: &str,
    end_date: &str,
    visit_rate: &str,
    warranty_percent: &str,
) -> bool {
    if !agreement_create_open(ws) {
        return false;
    }
    let branch = branch_id.trim();
    if !agreement_branches(ws).iter().any(|node| node.id == branch) {
        return false;
    }
    let department = department_id.trim();
    if ws.scope_department_id.is_some() {
        if department.is_empty()
            || !agreement_departments(ws, branch)
                .iter()
                .any(|node| node.id == department)
        {
            return false;
        }
    } else if !department.is_empty()
        && !agreement_departments(ws, branch)
            .iter()
            .any(|node| node.id == department)
    {
        return false;
    }
    let customer = customer_id.trim();
    if !ws.customers.iter().any(|row| row.id == customer) {
        return false;
    }
    let asset = asset_id.trim();
    if !asset.is_empty() && !agreement_assets(ws, branch).iter().any(|row| row.id == asset) {
        return false;
    }
    if !(3..=160).contains(&title.trim().encode_utf16().count()) {
        return false;
    }
    let start = start_date.trim();
    let end = end_date.trim();
    if !crate::port::count_date_ok(start) || !crate::port::count_date_ok(end) || end < start {
        return false;
    }
    agreement_minor_of(visit_rate).is_some() && warranty_bps_of(warranty_percent).is_some()
}

pub fn agreement_actions(agreement: &Agreement) -> Vec<AgreementReviewAction> {
    let mut out = Vec::new();
    if agreement.status == "draft" {
        if agreement.can_activate {
            out.push(AgreementReviewAction::Activate);
        }
        if agreement.can_reject {
            out.push(AgreementReviewAction::Reject);
        }
    } else if agreement.status == "active" && agreement.can_retire {
        out.push(AgreementReviewAction::Retire);
    }
    out
}

pub fn agreement_review_open(agreement: &Agreement) -> bool {
    !agreement_actions(agreement).is_empty()
}

pub fn agreement_review_draft_ok(reason: &str) -> bool {
    (3..=3000).contains(&reason.trim().chars().count())
}

pub fn agreement_row(agreement: &Agreement) -> Row {
    Row {
        id: agreement.id.clone(),
        title: agreement.title.trim().to_owned(),
        sub: join_bits(&[
            &agreement.customer_name,
            &agreement.start_date,
            &agreement.end_date,
            &agreement.currency,
        ]),
        tag: agreement.status.clone(),
    }
}

pub const PARTS_ROLES: [(&str, &str, &str); 9] = [
    ("Receivables", "asset", "receivable"),
    ("Payables", "liability", "payable"),
    ("Revenue", "revenue", "none"),
    ("Inventory", "asset", "none"),
    ("Receipt clearing", "liability", "none"),
    ("Cost of goods sold", "expense", "none"),
    ("Input tax", "asset", "none"),
    ("Output tax", "liability", "none"),
    ("Bank", "asset", "bank"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupDraft {
    pub expected_version: i64,
    pub context_key: String,
    pub mapping: PartsMapping,
    pub reason: String,
    pub sales_defaults: Option<SalesIdentity>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExistingDraft {
    pub expected_version: i64,
    pub context_key: String,
    pub reason: String,
    pub key: String,
}

pub fn parts_replay_held(
    held: Option<&PartsWant>,
    context_key: &str,
    error: Option<&ServiceError>,
) -> bool {
    let held_key = match held {
        Some(PartsWant::Configure(draft)) => Some(draft.context_key.as_str()),
        Some(PartsWant::Confirm(draft)) => Some(draft.context_key.as_str()),
        None => None,
    };
    held_key.is_some_and(|held| held == context_key) && error.is_some_and(retryable)
}

pub fn account_choices(
    setup: &PartsSetup,
    chart_id: &str,
    currency: &str,
    category: &str,
    control_kind: &str,
) -> Vec<PartsAccount> {
    let wanted = currency.trim().to_uppercase();
    let base = setup
        .charts
        .iter()
        .find(|chart| chart.id == chart_id)
        .map(|chart| chart.base_currency.as_str());
    setup
        .accounts
        .iter()
        .filter(|account| account.chart_id == chart_id)
        .filter(|account| account.category == category)
        .filter(|account| account.control_kind == control_kind)
        .filter(|account| account.currency == wanted || Some(account.currency.as_str()) == base)
        .cloned()
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub fn parts_draft_ok(
    setup: &PartsSetup,
    chart_id: &str,
    currency: &str,
    accounts: &[String],
    reason: &str,
) -> bool {
    if accounts.len() != 9
        || !setup.charts.iter().any(|chart| chart.id == chart_id)
        || !(3..=1000).contains(&reason.trim().encode_utf16().count())
    {
        return false;
    }
    let wanted = currency.trim().to_uppercase();
    if wanted.len() != 3 || !wanted.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return false;
    }
    accounts.iter().enumerate().all(|(index, picked)| {
        let (_, category, control) = PARTS_ROLES[index];
        account_choices(setup, chart_id, &wanted, category, control)
            .iter()
            .any(|account| &account.id == picked)
    })
}

pub fn existing_draft_ok(reason: &str) -> bool {
    (3..=1000).contains(&reason.trim().encode_utf16().count())
}

pub fn parts_configure_open(setup: &PartsSetup) -> bool {
    setup.available
        && setup.can_configure
        && setup.configured == Some(false)
        && setup
            .context_key
            .as_deref()
            .is_some_and(|value| !value.is_empty())
}

pub fn parts_confirm_open(setup: &PartsSetup) -> bool {
    setup.available
        && setup.can_confirm_existing
        && setup.configured == Some(true)
        && !setup.source_ready
        && setup
            .context_key
            .as_deref()
            .is_some_and(|value| !value.is_empty())
}

pub fn parts_account_label(setup: &PartsSetup, id: &str) -> String {
    setup
        .accounts
        .iter()
        .find(|account| account.id == id)
        .map(|account| account.name.clone())
        .unwrap_or_else(|| id.to_owned())
}

pub fn parts_unavailable_text(reason: Option<&str>) -> &'static str {
    match reason {
        Some("schema-required") => {
            "Service parts preparation is not ready. Contact your administrator to finish setup."
        }
        Some("invalid-existing-mapping") => {
            "The existing mapping needs owner review. This page cannot rebind saved accounts."
        }
        Some("history-requires-review") => {
            "Existing history requires owner review before initial mapping."
        }
        Some("sales-defaults-required") => {
            "The current approved Sales defaults need owner review before an initial parts mapping can be created."
        }
        Some("purchase-required") => {
            "Service parts preparation needs an active Service and Finance purchase for this company."
        }
        _ => "Ask a current Company Finance administrator to prepare Service parts.",
    }
}

pub fn prereq_unavailable_text(reason: Option<&str>) -> &'static str {
    match reason {
        Some("authority-required") => {
            "Finance references require current Company Finance authority; rate confirmation uses its original approver. Stock roles continue without reading Finance references."
        }
        _ => parts_unavailable_text(reason),
    }
}

pub fn parts_existing_pending(setup: &PartsSetup) -> bool {
    setup.configured == Some(true) && !setup.source_ready
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrereqChartDraft {
    pub context_key: String,
    pub name: String,
    pub base_currency: String,
    pub accounting_basis: Option<String>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrereqAccountDraft {
    pub context_key: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub parent_id: Option<String>,
    pub currency: Option<String>,
    pub is_control: bool,
    pub control_kind: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrereqPeriodDraft {
    pub context_key: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrereqRateDraft {
    pub context_key: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub note: Option<String>,
    pub key: String,
}

pub fn prereq_chart_open(prereqs: &PartsPrerequisites) -> bool {
    prereqs.available
        && prereqs.can_create_chart
        && prereqs
            .context_key
            .as_deref()
            .is_some_and(|value| !value.is_empty())
}

pub fn prereq_account_open(prereqs: &PartsPrerequisites) -> bool {
    prereqs.available
        && prereqs.can_create_account
        && prereqs
            .context_key
            .as_deref()
            .is_some_and(|value| !value.is_empty())
}

pub fn prereq_period_open(prereqs: &PartsPrerequisites) -> bool {
    prereqs.available
        && prereqs.can_create_period
        && prereqs
            .context_key
            .as_deref()
            .is_some_and(|value| !value.is_empty())
}

pub fn prereq_rate_open(prereqs: &PartsPrerequisites) -> bool {
    prereqs.available
        && prereqs.can_confirm_rate
        && prereqs
            .context_key
            .as_deref()
            .is_some_and(|value| !value.is_empty())
}

pub fn settings_read_only(
    prereqs: &PartsPrerequisites,
    setup: &PartsSetup,
    workspace: &InitialCountWorkspace,
) -> bool {
    !prereq_chart_open(prereqs)
        && !prereq_account_open(prereqs)
        && !prereq_period_open(prereqs)
        && !prereq_rate_open(prereqs)
        && !parts_configure_open(setup)
        && !parts_confirm_open(setup)
        && !stock_warehouse_open(workspace)
        && !stock_product_open(workspace)
}

fn prereq_currency_ok(value: &str) -> bool {
    let upper = value.to_uppercase();
    upper.len() == 3 && upper.bytes().all(|byte| byte.is_ascii_uppercase())
}

pub fn prereq_chart_ok(name: &str, base_currency: &str, accounting_basis: &str) -> bool {
    (1..=160).contains(&name.trim().chars().count())
        && base_currency.encode_utf16().count() == 3
        && prereq_currency_ok(base_currency)
        && accounting_basis.trim().chars().count() <= 40
}

#[allow(clippy::too_many_arguments)]
pub fn prereq_account_ok(
    prereqs: &PartsPrerequisites,
    chart_id: &str,
    code: &str,
    name: &str,
    category: &str,
    parent_id: &str,
    currency: &str,
    control_kind: &str,
) -> bool {
    prereqs.charts.iter().any(|chart| chart.id == chart_id)
        && (1..=40).contains(&code.trim().chars().count())
        && (1..=160).contains(&name.trim().chars().count())
        && matches!(
            category,
            "asset" | "liability" | "equity" | "revenue" | "expense" | "other_income"
                | "other_expense"
        )
        && parent_id.trim().chars().count() <= 128
        && (currency.trim().is_empty()
            || (currency.encode_utf16().count() == 3 && prereq_currency_ok(currency)))
        && matches!(control_kind, "none" | "receivable" | "payable" | "bank")
}

pub fn prereq_account_is_control(control_kind: &str) -> bool {
    control_kind.trim() != "none"
}

pub fn prereq_period_ok(name: &str, start_date: &str, end_date: &str) -> bool {
    (1..=100).contains(&name.trim().chars().count())
        && crate::port::count_date_ok(start_date)
        && crate::port::count_date_ok(end_date)
        && end_date >= start_date
}

fn prereq_rate_value_ok(value: &str) -> bool {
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

pub fn prereq_rate_ok(
    currency: &str,
    effective_date: &str,
    currency_per_usd: &str,
    note: &str,
) -> bool {
    currency.len() == 3
        && currency != "USD"
        && currency.bytes().all(|byte| byte.is_ascii_uppercase())
        && crate::port::count_date_ok(effective_date)
        && prereq_rate_value_ok(currency_per_usd)
        && note.trim().chars().count() <= 500
}

pub fn prereq_chart_replay_held(
    held: Option<&PrereqChartDraft>,
    context_key: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.context_key == context_key) && error.is_some_and(retryable)
}

pub fn prereq_account_replay_held(
    held: Option<&PrereqAccountDraft>,
    context_key: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.context_key == context_key) && error.is_some_and(retryable)
}

pub fn prereq_period_replay_held(
    held: Option<&PrereqPeriodDraft>,
    context_key: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.context_key == context_key) && error.is_some_and(retryable)
}

pub fn prereq_rate_replay_held(
    held: Option<&PrereqRateDraft>,
    context_key: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.context_key == context_key) && error.is_some_and(retryable)
}

pub fn prereq_chart_row(chart: &crate::port::PartsChart) -> Row {
    Row {
        id: chart.id.clone(),
        title: chart.name.clone(),
        sub: chart.base_currency.clone(),
        tag: String::new(),
    }
}

pub fn prereq_account_row(account: &PartsAccount) -> Row {
    Row {
        id: account.id.clone(),
        title: account.name.clone(),
        sub: format!(
            "{} · {} · {} · {}",
            account.code, account.category, account.currency, account.control_kind
        ),
        tag: account.chart_id.clone(),
    }
}

pub fn prereq_period_row(period: &PrereqPeriod) -> Row {
    Row {
        id: period.id.clone(),
        title: period.name.clone(),
        sub: format!("{} to {}", period.start_date, period.end_date),
        tag: format!("{} · v{}", period.state, period.version),
    }
}

pub fn prereq_rate_row(rate: &PrereqRate) -> Row {
    Row {
        id: rate.id.clone(),
        title: rate.currency.clone(),
        sub: format!(
            "{} per USD · {}",
            rate.currency_per_usd, rate.effective_date
        ),
        tag: rate.confirmed_at.to_string(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialPrepareDraft {
    pub expected_version: i64,
    pub context_key: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub count_date: String,
    pub reason: String,
    pub counted_quantity: String,
    pub unit_cost: Option<String>,
    pub allocations: Vec<InitialCountAllocation>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialDecisionDraft {
    pub id: String,
    pub action: InitialCountAction,
    pub expected_version: i64,
    pub reason: Option<String>,
    pub attachment_set_ids: Vec<String>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialAssignDraft {
    pub id: String,
    pub step_key: String,
    pub user_id: String,
    pub expected_version: i64,
    pub record_version: i64,
    pub reason: String,
    pub key: String,
}

pub fn initial_decision_replay_held(
    held: Option<&InitialDecisionDraft>,
    record_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == record_id) && error.is_some_and(retryable)
}

pub fn initial_assign_replay_held(
    held: Option<&InitialAssignDraft>,
    record_id: &str,
    step_key: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == record_id && draft.step_key == step_key)
        && error.is_some_and(retryable)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockWarehouseDraft {
    pub code: String,
    pub name: String,
    pub branch_id: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockProductDraft {
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub tracking_mode: String,
    pub price: String,
    pub tax_bps: i64,
    pub key: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StockMasterFields {
    pub branch_id: String,
    pub warehouse_code: String,
    pub warehouse_name: String,
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub tracking_mode: String,
    pub price: String,
    pub tax_bps: String,
}

pub fn initial_unavailable_text(reason: Option<&str>) -> &'static str {
    match reason {
        Some("purchase-required") => {
            "Service, its parts add-on and included invoicing purchases are required."
        }
        Some("service-posting-required") => {
            "Service parts posting must be configured before an initial count."
        }
        Some("variance-account-required") => {
            "Variance needs a real active expense account 5400 in the same chart and currency."
        }
        Some("period-required") => {
            "An open current posting period is required for this count date."
        }
        Some("prior-stock-history") => {
            "This warehouse and item already have Stock history. Use the original workflow; an initial count cannot replace existing economics."
        }
        Some("schema-required") => {
            "Initial physical-count preparation is not ready. An authorized administrator must finish the reviewed setup first. Existing records are retained."
        }
        Some("selection-required") => {
            "Choose the actual warehouse, stock item and count date, then review those sources."
        }
        Some("selection-unavailable") => {
            "The reviewed warehouse, stock item and date are no longer available. Review the current sources again."
        }
        _ => "Use a current Stock assignment for the actual Company and branch scope.",
    }
}

pub fn initial_notice_text(workspace: &InitialCountWorkspace) -> Option<&'static str> {
    match workspace.unavailable_reason.as_deref() {
        Some(
            reason
            @ ("prior-stock-history"
                | "schema-required"
                | "selection-required"
                | "selection-unavailable"
                | "variance-account-required"
                | "period-required"),
        ) => Some(initial_unavailable_text(Some(reason))),
        _ => None,
    }
}

pub fn initial_selection_reviewed(
    workspace: &InitialCountWorkspace,
    warehouse_id: &str,
    product_id: &str,
    count_date: &str,
) -> bool {
    let picked = |picked: &str, reviewed: &Option<String>| -> bool {
        let trimmed = picked.trim();
        !trimmed.is_empty() && reviewed.as_deref() == Some(trimmed)
    };
    picked(warehouse_id, &workspace.selection.warehouse_id)
        && picked(product_id, &workspace.selection.product_id)
        && picked(count_date, &workspace.selection.count_date)
}

pub fn initial_prepare_open(
    workspace: &InitialCountWorkspace,
    warehouse_id: &str,
    product_id: &str,
    count_date: &str,
) -> bool {
    workspace.available
        && workspace.can_prepare
        && workspace.record.is_none()
        && workspace
            .context_key
            .as_deref()
            .is_some_and(|value| !value.is_empty())
        && initial_selection_reviewed(workspace, warehouse_id, product_id, count_date)
}

fn decimal_milli(value: &str) -> Option<i64> {
    if !crate::port::count_decimal_ok(value, 3) {
        return None;
    }
    let trimmed = value.trim();
    let (whole, frac) = match trimmed.split_once('.') {
        Some((whole, frac)) => (whole, frac),
        None => (trimmed, ""),
    };
    let whole: i64 = whole.parse().ok()?;
    let mut milli = whole.checked_mul(1000)?;
    if !frac.is_empty() {
        let padded = format!("{frac:<03}");
        let part: i64 = padded.parse().ok()?;
        milli = milli.checked_add(part)?;
    }
    Some(milli)
}

pub fn initial_lot_total(allocations: &[InitialCountAllocation]) -> Option<String> {
    let mut total: i64 = 0;
    for allocation in allocations {
        total = total.checked_add(decimal_milli(&allocation.counted_quantity)?)?;
    }
    Some(format!("{}.{:03}", total / 1000, total % 1000))
}

pub fn initial_allocation_ok(
    allocation: &InitialCountAllocation,
    tracking_mode: &str,
) -> bool {
    if allocation.lot_id.is_some() || decimal_milli(&allocation.counted_quantity).is_none() {
        return false;
    }
    if allocation
        .unit_cost
        .as_deref()
        .is_some_and(|cost| !crate::port::count_decimal_ok(cost, 2))
    {
        return false;
    }
    for date in [
        &allocation.manufactured_date,
        &allocation.expiry_date,
    ] {
        if let Some(value) = date.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            if !crate::port::count_date_ok(value) {
                return false;
            }
        }
    }
    match tracking_mode {
        "lot" => allocation
            .lot_code
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty() && value.chars().count() <= 100)
            && allocation.unit_cost.is_some(),
        "serial" => allocation
            .serial_number
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty() && value.chars().count() <= 160)
            && allocation.unit_cost.is_some(),
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn initial_prepare_ok(
    workspace: &InitialCountWorkspace,
    warehouse_id: &str,
    product_id: &str,
    count_date: &str,
    reason: &str,
    counted_quantity: &str,
    unit_cost: &str,
    allocations: &[InitialCountAllocation],
) -> bool {
    if !initial_prepare_open(workspace, warehouse_id, product_id, count_date)
        || !(5..=2000).contains(&reason.trim().chars().count())
    {
        return false;
    }
    let Some(product) = workspace
        .products
        .iter()
        .find(|row| row.id == product_id.trim())
    else {
        return false;
    };
    if workspace
        .warehouses
        .iter()
        .all(|row| row.id != warehouse_id.trim())
    {
        return false;
    }
    match product.tracking_mode.as_str() {
        "none" => {
            allocations.is_empty()
                && decimal_milli(counted_quantity).is_some()
                && crate::port::count_decimal_ok(unit_cost, 2)
        }
        "lot" | "serial" => {
            !allocations.is_empty()
                && allocations.len() <= 500
                && allocations
                    .iter()
                    .all(|row| initial_allocation_ok(row, &product.tracking_mode))
                && decimal_milli(counted_quantity)
                    == allocations.iter().try_fold(0i64, |sum, row| {
                        decimal_milli(&row.counted_quantity)
                            .and_then(|value| sum.checked_add(value))
                    })
        }
        _ => false,
    }
}

pub fn initial_actions(record: &InitialCountRecord) -> Vec<InitialCountAction> {
    InitialCountAction::ALL
        .into_iter()
        .filter(|action| action.allowed_on(record))
        .collect()
}

pub fn initial_attachment_ids(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for value in text.split(',').map(str::trim).filter(|value| !value.is_empty()) {
        if !out.iter().any(|seen| seen == value) {
            out.push(value.to_owned());
        }
    }
    out
}

pub fn initial_action_ok(
    record: &InitialCountRecord,
    action: InitialCountAction,
    reason: &str,
    attachment_set_ids: &[String],
) -> bool {
    if !action.allowed_on(record) {
        return false;
    }
    if action == InitialCountAction::Submit {
        reason.trim().is_empty()
            && attachment_set_ids.len() <= 10
            && attachment_set_ids
                .iter()
                .all(|id| !id.trim().is_empty() && id.trim().chars().count() <= 400)
            && !attachment_set_ids.iter().enumerate().any(|(index, id)| {
                attachment_set_ids[..index]
                    .iter()
                    .any(|seen| seen.trim() == id.trim())
            })
    } else {
        attachment_set_ids.is_empty()
            && (3..=2000).contains(&reason.trim().chars().count())
    }
}

pub fn initial_assign_open(flow: &InitialCountFlow) -> bool {
    flow.can_manage
}

pub fn initial_assign_ok(
    flow: &InitialCountFlow,
    step_key: &str,
    user_id: &str,
    reason: &str,
) -> bool {
    (3..=2000).contains(&reason.trim().chars().count())
        && flow.steps.iter().any(|step| {
            step.key == step_key.trim()
                && step.status != "recorded"
                && step
                    .candidates
                    .iter()
                    .any(|person| person.user_id == user_id.trim())
        })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialUpdateDraft {
    pub id: String,
    pub expected_version: i64,
    pub warehouse_id: String,
    pub product_id: String,
    pub count_date: String,
    pub reason: String,
    pub counted_quantity: String,
    pub unit_cost: Option<String>,
    pub allocations: Vec<InitialCountAllocation>,
    pub key: String,
}

pub fn initial_update_open(record: &InitialCountRecord) -> bool {
    matches!(record.status.as_str(), "draft" | "rejected") && record.can_submit
}

#[allow(clippy::too_many_arguments)]
pub fn initial_update_ok(
    record: &InitialCountRecord,
    count_date: &str,
    reason: &str,
    counted_quantity: &str,
    unit_cost: &str,
    allocations: &[InitialCountAllocation],
) -> bool {
    if !initial_update_open(record)
        || !crate::port::count_date_ok(count_date.trim())
        || !(5..=2000).contains(&reason.trim().chars().count())
    {
        return false;
    }
    match record.tracking_mode.as_str() {
        "none" => {
            allocations.is_empty()
                && decimal_milli(counted_quantity).is_some()
                && crate::port::count_decimal_ok(unit_cost, 2)
        }
        "lot" | "serial" => {
            !allocations.is_empty()
                && allocations.len() <= 500
                && allocations
                    .iter()
                    .all(|row| initial_allocation_ok(row, &record.tracking_mode))
                && decimal_milli(counted_quantity)
                    == allocations.iter().try_fold(0i64, |sum, row| {
                        decimal_milli(&row.counted_quantity)
                            .and_then(|value| sum.checked_add(value))
                    })
        }
        _ => false,
    }
}

pub fn initial_update_replay_held(
    held: Option<&InitialUpdateDraft>,
    record_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == record_id) && error.is_some_and(retryable)
}

pub fn stock_warehouse_open(workspace: &InitialCountWorkspace) -> bool {
    workspace.available
        && workspace.record.is_none()
        && workspace.can_create_warehouse
        && !workspace.branches.is_empty()
}

pub fn stock_product_open(workspace: &InitialCountWorkspace) -> bool {
    workspace.available && workspace.record.is_none() && workspace.can_create_product
}

pub fn stock_branch_preparation_needed(workspace: &InitialCountWorkspace) -> bool {
    workspace.available
        && workspace.can_create_warehouse
        && workspace.branches.is_empty()
}

pub fn stock_warehouse_draft_ok(
    workspace: &InitialCountWorkspace,
    branch_id: &str,
    code: &str,
    name: &str,
) -> bool {
    workspace
        .branches
        .iter()
        .any(|row| row.id == branch_id.trim())
        && (2..=40).contains(&code.trim().encode_utf16().count())
        && (2..=160).contains(&name.trim().encode_utf16().count())
}

pub fn stock_tax_of(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        Some(0)
    } else {
        trimmed
            .parse::<i64>()
            .ok()
            .filter(|value| (0..=10_000).contains(value))
    }
}

pub fn stock_product_draft_ok(
    sku: &str,
    name: &str,
    unit: &str,
    tracking_mode: &str,
    price: &str,
    tax_bps: &str,
) -> bool {
    let unit_ok = unit.trim().is_empty()
        || (1..=30).contains(&unit.trim().encode_utf16().count());
    unit_ok
        && (2..=40).contains(&sku.trim().encode_utf16().count())
        && (2..=160).contains(&name.trim().encode_utf16().count())
        && matches!(tracking_mode.trim(), "none" | "lot" | "serial")
        && crate::port::count_decimal_ok(price, 2)
        && stock_tax_of(tax_bps).is_some()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpareChoice {
    pub warehouse_id: String,
    pub product_id: String,
    pub label: String,
    pub unit: String,
    pub available_milli: i64,
}

pub fn spare_choices(stock: &[Value]) -> Vec<SpareChoice> {
    let mut out = Vec::new();
    for row in stock {
        let Some(warehouse_id) = row.get("warehouse_id").and_then(Value::as_str) else {
            continue;
        };
        let Some(product_id) = row.get("product_id").and_then(Value::as_str) else {
            continue;
        };
        let Some(sku) = row.get("sku").and_then(Value::as_str) else {
            continue;
        };
        let Some(product_name) = row.get("product_name").and_then(Value::as_str) else {
            continue;
        };
        let Some(warehouse_name) = row.get("warehouse_name").and_then(Value::as_str) else {
            continue;
        };
        let Some(unit) = row.get("unit").and_then(Value::as_str) else {
            continue;
        };
        let Some(available_milli) = row.get("available_milli").and_then(Value::as_i64) else {
            continue;
        };
        if warehouse_id.trim().is_empty()
            || product_id.trim().is_empty()
            || available_milli < 1
        {
            continue;
        }
        let label = join_bits(&[product_name, sku, warehouse_name]);
        out.push(SpareChoice {
            warehouse_id: warehouse_id.to_owned(),
            product_id: product_id.to_owned(),
            label,
            unit: unit.to_owned(),
            available_milli,
        });
    }
    out
}

pub fn quantity_milli_of(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (whole, fraction) = match trimmed.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (trimmed, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > 3
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let whole_value: i64 = whole.parse().ok()?;
    let mut scale = 100_i64;
    let mut fraction_value = 0_i64;
    for byte in fraction.bytes() {
        fraction_value += i64::from(byte - b'0') * scale;
        scale /= 10;
    }
    let milli = whole_value.checked_mul(1000)?.checked_add(fraction_value)?;
    if milli < 1 || milli > 9_007_199_254_740_991 {
        return None;
    }
    Some(milli)
}

pub fn milli_label(milli: i64) -> String {
    if milli < 0 {
        return "0".to_owned();
    }
    let whole = milli / 1000;
    let fraction = milli % 1000;
    if fraction == 0 {
        return whole.to_string();
    }
    let mut text = format!("{whole}.{fraction:03}");
    while text.ends_with('0') {
        text.pop();
    }
    text
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReserveDraft {
    pub id: String,
    pub expected_version: i64,
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
    pub expires_at: i64,
    pub reason: String,
    pub key: String,
}

pub fn reserve_draft_ok(
    choice: Option<&SpareChoice>,
    quantity: &str,
    expires: &str,
    reason: &str,
) -> bool {
    let Some(choice) = choice else {
        return false;
    };
    let Some(milli) = quantity_milli_of(quantity) else {
        return false;
    };
    milli <= choice.available_milli
        && epoch_at(expires).is_some_and(|at| at >= 1)
        && (3..=3000).contains(&reason.trim().chars().count())
}

pub fn reserve_open(job: &Job, can_use_parts: bool) -> bool {
    can_use_parts && job.can_work && matches!(job.status.as_str(), "open" | "scheduled")
}

pub fn reserve_replay_held(
    held: Option<&ReserveDraft>,
    job_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == job_id) && error.is_some_and(retryable)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueChoice {
    pub reservation_id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub label: String,
    pub unit: String,
    pub tracking_mode: String,
    pub remaining_milli: i64,
}

pub fn issue_choices(parts: &[Value], stock: &[Value]) -> Vec<IssueChoice> {
    let mut out = Vec::new();
    for row in parts {
        let Some(reservation_id) = row.get("id").and_then(Value::as_str) else {
            continue;
        };
        let Some(warehouse_id) = row.get("warehouse_id").and_then(Value::as_str) else {
            continue;
        };
        let Some(product_id) = row.get("product_id").and_then(Value::as_str) else {
            continue;
        };
        let (Some(quantity), Some(consumed), Some(released)) = (
            row.get("quantity_milli").and_then(Value::as_i64),
            row.get("consumed_milli").and_then(Value::as_i64),
            row.get("released_milli").and_then(Value::as_i64),
        ) else {
            continue;
        };
        let remaining = quantity - consumed - released;
        if reservation_id.trim().is_empty() || remaining < 1 {
            continue;
        }
        let Some(stock_row) = stock.iter().find(|candidate| {
            candidate.get("warehouse_id").and_then(Value::as_str) == Some(warehouse_id)
                && candidate.get("product_id").and_then(Value::as_str) == Some(product_id)
        }) else {
            continue;
        };
        let (Some(sku), Some(product_name), Some(warehouse_name), Some(unit), Some(tracking)) = (
            stock_row.get("sku").and_then(Value::as_str),
            stock_row.get("product_name").and_then(Value::as_str),
            stock_row.get("warehouse_name").and_then(Value::as_str),
            stock_row.get("unit").and_then(Value::as_str),
            stock_row.get("tracking_mode").and_then(Value::as_str),
        ) else {
            continue;
        };
        if warehouse_id.trim().is_empty()
            || product_id.trim().is_empty()
            || tracking.trim().is_empty()
        {
            continue;
        }
        out.push(IssueChoice {
            reservation_id: reservation_id.to_owned(),
            warehouse_id: warehouse_id.to_owned(),
            product_id: product_id.to_owned(),
            label: join_bits(&[product_name, sku, warehouse_name]),
            unit: unit.to_owned(),
            tracking_mode: tracking.to_owned(),
            remaining_milli: remaining,
        });
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueLot {
    pub lot_id: String,
    pub label: String,
    pub quantity_milli: i64,
    pub version: i64,
}

pub fn issue_lots(lots: &[Value], warehouse_id: &str, product_id: &str) -> Vec<IssueLot> {
    let mut out = Vec::new();
    for row in lots {
        if row.get("warehouse_id").and_then(Value::as_str) != Some(warehouse_id)
            || row.get("product_id").and_then(Value::as_str) != Some(product_id)
        {
            continue;
        }
        let Some(lot_id) = row.get("lot_id").and_then(Value::as_str) else {
            continue;
        };
        let (Some(quantity), Some(version)) = (
            row.get("quantity_milli").and_then(Value::as_i64),
            row.get("version").and_then(Value::as_i64),
        ) else {
            continue;
        };
        if lot_id.trim().is_empty() || quantity < 1 || version < 1 {
            continue;
        }
        let label = row
            .get("serial_number")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .or_else(|| {
                row.get("lot_code")
                    .and_then(Value::as_str)
                    .filter(|value| !value.trim().is_empty())
            })
            .unwrap_or(lot_id)
            .to_owned();
        out.push(IssueLot {
            lot_id: lot_id.to_owned(),
            label,
            quantity_milli: quantity,
            version,
        });
    }
    out
}

pub fn issue_lot_quantities_of(text: &str) -> Option<Vec<(String, String)>> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for pair in trimmed.split(',') {
        let (lot_id, quantity) = pair.split_once('=')?;
        let lot_id = lot_id.trim();
        let quantity = quantity.trim();
        if lot_id.is_empty() || quantity.is_empty() {
            return None;
        }
        out.push((lot_id.to_owned(), quantity.to_owned()));
    }
    Some(out)
}

pub fn issue_allocations(
    lots: &[IssueLot],
    quantities: &[(String, String)],
) -> Option<Vec<IssueAllocation>> {
    let mut out: Vec<IssueAllocation> = Vec::new();
    for (lot_id, quantity) in quantities {
        if out.iter().any(|held| held.lot_id == *lot_id) {
            return None;
        }
        let lot = lots.iter().find(|lot| lot.lot_id == *lot_id)?;
        let milli = quantity_milli_of(quantity)?;
        if milli > lot.quantity_milli {
            return None;
        }
        out.push(IssueAllocation {
            lot_id: lot.lot_id.clone(),
            quantity_milli: milli,
            balance_version: lot.version,
        });
    }
    Some(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueDraft {
    pub id: String,
    pub expected_version: i64,
    pub reservation_id: String,
    pub quantity_milli: i64,
    pub entry_date: String,
    pub allocations: Vec<IssueAllocation>,
    pub reason: String,
    pub key: String,
}

pub fn issue_open(job: &Job, can_use_parts: bool) -> bool {
    can_use_parts && job.can_work && job.status == "in_visit"
}

pub fn issue_draft_ok(
    choice: Option<&IssueChoice>,
    quantity: &str,
    entry_date: &str,
    lot_text: &str,
    lots: &[IssueLot],
    reason: &str,
) -> bool {
    let Some(choice) = choice else {
        return false;
    };
    let Some(milli) = quantity_milli_of(quantity) else {
        return false;
    };
    if milli > choice.remaining_milli
        || !crate::port::count_date_ok(entry_date.trim())
        || !(3..=3000).contains(&reason.trim().chars().count())
    {
        return false;
    }
    if choice.tracking_mode == "none" {
        return true;
    }
    if lots.is_empty() {
        return false;
    }
    let Some(pairs) = issue_lot_quantities_of(lot_text) else {
        return false;
    };
    let Some(allocations) = issue_allocations(lots, &pairs) else {
        return false;
    };
    allocations.iter().map(|lot| lot.quantity_milli).sum::<i64>() == milli
}

pub fn issue_replay_held(
    held: Option<&IssueDraft>,
    job_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == job_id) && error.is_some_and(retryable)
}

fn intent_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(nonce)
}

pub fn visit_purpose_of(wire: &str) -> Option<VisitPurpose> {
    VisitPurpose::ALL
        .into_iter()
        .find(|purpose| purpose.wire() == wire)
}

pub fn visit_size_text(bytes: Option<i64>) -> String {
    match bytes {
        Some(value) if value >= 1024 * 1024 => {
            if value < 10 * 1024 * 1024 {
                format!("{:.1} MB", value as f64 / 1048576.0)
            } else {
                format!("{} MB", (value as f64 / 1048576.0).round() as i64)
            }
        }
        Some(value) if value >= 1024 => format!("{} KB", (value + 1023) / 1024),
        Some(value) if value >= 0 => format!("{value} B"),
        _ => "—".to_owned(),
    }
}

pub fn visit_link_state_text(link: &VisitLink) -> String {
    if link.link_state == "bound" {
        "Bound".to_owned()
    } else if link.ready() {
        "Available".to_owned()
    } else if let Some(state) = &link.source_state {
        state.clone()
    } else {
        link.link_state.clone()
    }
}

pub fn visit_link_row(link: &VisitLink) -> Row {
    Row {
        id: link.id.clone(),
        title: link.filename.trim().to_owned(),
        sub: join_bits(&[
            &link.media_type,
            &visit_size_text(link.bytes),
            &visit_link_state_text(link),
        ]),
        tag: link.link_state.clone(),
    }
}

pub fn visit_file_download_ok(link: &VisitLink) -> bool {
    link.ready()
        && !link.id.trim().is_empty()
        && link.source_id.as_deref().is_some_and(|id| !id.trim().is_empty())
        && link.bytes.is_some_and(|size| (1..=crate::port::VISIT_UPLOAD_MAX_BYTES).contains(&size))
}

pub fn visit_current_set(page: &VisitFilesPage, expected_version: i64) -> Option<VisitSet> {
    page.items
        .iter()
        .find(|set| set.state == "draft" && set.expected_target_version == expected_version)
        .or_else(|| {
            page.items
                .iter()
                .find(|set| set.expected_target_version == expected_version)
        })
        .cloned()
}

pub fn visit_history_sets(page: &VisitFilesPage, expected_version: i64) -> Vec<VisitSet> {
    let current_id = visit_current_set(page, expected_version).map(|set| set.id);
    page.items
        .iter()
        .filter(|set| set.state == "bound" && Some(&set.id) != current_id.as_ref())
        .cloned()
        .collect()
}

pub fn visit_add_open(can_edit: bool, status: &str) -> bool {
    can_edit && !matches!(status, "billed" | "cancelled")
}

pub fn visit_caption_ok(text: &str) -> bool {
    text.trim().chars().count() <= 1000
}

pub fn visit_withdraw_ok(reason: &str) -> bool {
    (3..=3000).contains(&reason.trim().chars().count())
}

pub fn visit_bind_open(page: &VisitFilesPage, expected_version: i64) -> bool {
    visit_current_set(page, expected_version)
        .is_some_and(|set| set.expected_target_version == expected_version && set.bindable())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisitAddDraft {
    pub job_id: String,
    pub purpose: VisitPurpose,
    pub expected_version: i64,
    pub file: UploadFile,
    pub caption: Option<String>,
    pub key: String,
}

pub fn visit_add_replay_held(
    held: Option<&VisitAddDraft>,
    job_id: &str,
    purpose: VisitPurpose,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.job_id == job_id && draft.purpose == purpose)
        && error.is_some_and(retryable)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisitBindDraft {
    pub job_id: String,
    pub purpose: VisitPurpose,
    pub expected_version: i64,
    pub set_id: String,
    pub key: String,
}

pub fn visit_bind_replay_held(
    held: Option<&VisitBindDraft>,
    set_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.set_id == set_id) && error.is_some_and(retryable)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisitWithdrawDraft {
    pub job_id: String,
    pub purpose: VisitPurpose,
    pub expected_version: i64,
    pub link_id: String,
    pub reason: String,
    pub key: String,
}

pub fn visit_withdraw_replay_held(
    held: Option<&VisitWithdrawDraft>,
    link_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.link_id == link_id) && error.is_some_and(retryable)
}

pub fn visit_purpose_change_locked(
    locked_add: bool,
    locked_bind: bool,
    locked_withdraw: bool,
    saving_add: bool,
    saving_bind: bool,
    saving_withdraw: bool,
) -> bool {
    locked_add || locked_bind || locked_withdraw || saving_add || saving_bind || saving_withdraw
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExceptionDraft {
    pub id: String,
    pub action: ExceptionAction,
    pub expected_version: i64,
    pub owner_id: Option<String>,
    pub resolution: Option<String>,
    pub priority: Option<String>,
    pub reason: String,
    pub key: String,
}

pub fn exception_replay_held(
    held: Option<&ExceptionDraft>,
    exception_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == exception_id) && error.is_some_and(retryable)
}

pub fn exception_actions(status: &str, can_review: bool) -> Vec<ExceptionAction> {
    exception_actions_for(status, can_review, None, None, None)
}

pub fn exception_actions_for(
    status: &str,
    can_review: bool,
    actor_id: Option<&str>,
    owner_id: Option<&str>,
    resolved_by: Option<&str>,
) -> Vec<ExceptionAction> {
    let actor = actor_id.filter(|value| !value.is_empty());
    let owner = owner_id.filter(|value| !value.is_empty());
    let resolver = resolved_by.filter(|value| !value.is_empty());
    if owner.is_some() && actor.is_none() {
        return Vec::new();
    }
    ExceptionAction::ALL
        .iter()
        .copied()
        .filter(|action| {
            if !action.allows(status) {
                return false;
            }
            if action.manages() {
                if !can_review {
                    return false;
                }
                if matches!(action, ExceptionAction::Approve | ExceptionAction::Reject)
                    && !(actor.is_some()
                        && owner.is_some_and(|known| actor != Some(known))
                        && resolver.is_some_and(|known| actor != Some(known)))
                {
                    return false;
                }
                true
            } else if actor.is_some() && owner.is_some() {
                actor == owner
            } else {
                true
            }
        })
        .collect()
}

pub fn exception_draft_ok(
    action: ExceptionAction,
    owner: &str,
    resolution: &str,
    priority: &str,
    reason: &str,
) -> bool {
    if !(3..=4000).contains(&reason.trim().chars().count()) {
        return false;
    }
    if action.needs_owner() {
        let trimmed = owner.trim();
        if trimmed.is_empty() || trimmed.encode_utf16().count() > 180 {
            return false;
        }
    }
    if action.needs_resolution() && !(3..=4000).contains(&resolution.trim().chars().count()) {
        return false;
    }
    if action.needs_priority() && !matches!(priority.trim(), "normal" | "high" | "critical") {
        return false;
    }
    true
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenDraft {
    pub job_id: String,
    pub source_version: i64,
    pub policy_id: String,
    pub policy_version: i64,
    pub title: String,
    pub issue: String,
    pub priority: String,
    pub owner_id: String,
    pub key: String,
}

pub fn open_draft_ok(
    policy_id: &str,
    owner: &str,
    title: &str,
    issue: &str,
    priority: &str,
) -> bool {
    if policy_id.trim().is_empty() {
        return false;
    }
    let owner = owner.trim();
    if owner.is_empty() || owner.encode_utf16().count() > 180 {
        return false;
    }
    (3..=160).contains(&title.trim().chars().count())
        && (3..=4000).contains(&issue.trim().chars().count())
        && matches!(priority.trim(), "normal" | "high" | "critical")
}

pub fn open_replay_held(
    held: Option<&OpenDraft>,
    job_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.job_id == job_id) && error.is_some_and(retryable)
}

pub fn customer_replay_held(
    held: Option<&CustomerDraft>,
    context_key: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.context_key == context_key) && error.is_some_and(retryable)
}

pub fn request_replay_held(
    held: Option<&RequestDraft>,
    agreement_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.agreement_id == agreement_id) && error.is_some_and(retryable)
}

pub fn order_replay_held(
    held: Option<&OrderDraft>,
    ticket_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.ticket_id == ticket_id) && error.is_some_and(retryable)
}

pub fn agreement_replay_held(
    held: Option<&AgreementDraft>,
    customer_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.customer_id == customer_id) && error.is_some_and(retryable)
}

pub fn initial_prepare_replay_held(
    held: Option<&InitialPrepareDraft>,
    warehouse_id: &str,
    product_id: &str,
    count_date: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| {
        draft.warehouse_id == warehouse_id
            && draft.product_id == product_id
            && draft.count_date == count_date
    }) && error.is_some_and(retryable)
}

pub fn stock_warehouse_replay_held(
    held: Option<&StockWarehouseDraft>,
    branch_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.branch_id == branch_id) && error.is_some_and(retryable)
}

pub fn stock_product_replay_held(
    held: Option<&StockProductDraft>,
    sku: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.sku == sku.trim()) && error.is_some_and(retryable)
}

pub fn link_replay_held(held: Option<&LinkDraft>, error: Option<&ServiceError>) -> bool {
    held.is_some() && error.is_some_and(retryable)
}

pub fn new_card_replay_held(held: Option<&NewCardDraft>, error: Option<&ServiceError>) -> bool {
    held.is_some() && error.is_some_and(retryable)
}

pub fn open_receipt_matches(draft: &OpenDraft, exc: &Exception) -> bool {
    exc.id == format!("operations-exception-{}", draft.key.trim())
        && exc.source_id == draft.job_id
        && exc.title == draft.title
        && exc.issue == draft.issue
        && exc.priority == draft.priority
        && exc.status == "open"
        && exc.version == 1
}

pub fn relation_row(rel: &Relation) -> Row {
    Row {
        id: rel.id.clone(),
        title: join_bits(&[
            &rel.source_type,
            &rel.source_id,
            &rel.relation,
            &rel.target_type,
            &rel.target_id,
        ]),
        sub: join_bits(&[&rel.status, &rel.version.to_string()]),
        tag: rel.relation.clone(),
    }
}

pub fn card_owner_label(card: &Card) -> String {
    match &card.owner_name {
        Some(name) if !name.trim().is_empty() => name.trim().to_owned(),
        _ => card.owner_id.clone(),
    }
}

pub fn card_row(card: &Card) -> Row {
    Row {
        id: card.id.clone(),
        title: card.title.trim().to_owned(),
        sub: join_bits(&[&card.source_title, &card_owner_label(card), &card.status]),
        tag: card.status.clone(),
    }
}

pub fn card_source_href(card: &Card) -> Option<&str> {
    let href = card.source_href.trim();
    let rest = href.strip_prefix("/field-service/")?;
    let mut parts = rest.split('/');
    let id = parts.next()?;
    let valid_id = !id.is_empty() && !id.contains('\\');
    let valid_tail = match parts.next() {
        None => true,
        Some(section) => parts.next().is_none() && job_record_section_supported(section),
    };
    if valid_id && valid_tail {
        Some(href)
    } else {
        None
    }
}

pub fn card_actions(card: &Card, can_write: bool, can_review: bool) -> Vec<CardAct> {
    if !can_write || card.status != "open" {
        return Vec::new();
    }
    let mut out = Vec::new();
    if card.owner_eligible {
        out.push(CardAct::Complete);
    }
    if can_review {
        out.push(CardAct::Reassign);
        out.push(CardAct::Cancel);
    }
    out
}

pub fn inbox_actions(item: &InboxItem, can_write: bool) -> Vec<InboxAct> {
    if !can_write || item.id.trim().is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    if item.read_at.is_none() {
        out.push(InboxAct::MarkRead);
    } else {
        out.push(InboxAct::MarkUnread);
    }
    if item.archived_at.is_none() {
        out.push(InboxAct::Archive);
    } else {
        out.push(InboxAct::Restore);
    }
    out
}

pub fn inbox_draft_ok(act: InboxAct, item: &InboxItem, can_write: bool) -> bool {
    inbox_actions(item, can_write).contains(&act)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboxDraft {
    pub id: String,
    pub act: InboxAct,
    pub key: String,
}

pub fn inbox_replay_held(
    held: Option<&InboxDraft>,
    item_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == item_id) && error.is_some_and(retryable)
}

pub fn inbox_receipt_matches(draft: &InboxDraft, receipt: &InboxReceipt) -> bool {
    if receipt.id != draft.id.trim() || draft.key.trim().is_empty() {
        return false;
    }
    let (read, archived) = draft.act.patch();
    let stamp_ok = |want: Option<bool>, got: Option<i64>| match want {
        None => true,
        Some(true) => got.is_some(),
        Some(false) => got.is_none(),
    };
    stamp_ok(read, receipt.read_at) && stamp_ok(archived, receipt.archived_at)
}

pub fn inbox_row(item: &InboxItem) -> Row {
    let title = if item.preview.trim().is_empty() {
        join_bits(&[&item.category, &item.source_type])
    } else {
        item.preview.trim().to_owned()
    };
    let tag = if item.archived_at.is_some() {
        "archived"
    } else if item.read_at.is_some() {
        "read"
    } else {
        "unread"
    };
    Row {
        id: item.id.clone(),
        title,
        sub: join_bits(&[
            &item.source_type,
            &item.source_id,
            &stamp_at(&Some(item.delivered_at)),
        ]),
        tag: tag.to_owned(),
    }
}

pub fn inbox_rows(page: &InboxPage) -> Vec<Row> {
    page.items.iter().map(inbox_row).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkDraft {
    pub source_type: String,
    pub source_id: String,
    pub target_type: String,
    pub target_id: String,
    pub relation: String,
    pub reason: String,
    pub key: String,
}

pub fn link_draft_ok(
    source_type: &str,
    source_id: &str,
    target_type: &str,
    target_id: &str,
    relation: &str,
    reason: &str,
) -> bool {
    let source_type = source_type.trim();
    let target_type = target_type.trim();
    if !matches!(source_type, "field_service_order" | "support_ticket")
        || !matches!(target_type, "field_service_order" | "support_ticket")
        || !(source_type == "field_service_order" || target_type == "field_service_order")
    {
        return false;
    }
    let source_id = source_id.trim();
    let target_id = target_id.trim();
    if source_id.is_empty()
        || target_id.is_empty()
        || (source_type == target_type && source_id == target_id)
    {
        return false;
    }
    matches!(relation.trim(), "related" | "blocks" | "depends_on" | "duplicates")
        && (3..=3000).contains(&reason.trim().chars().count())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnlinkDraft {
    pub id: String,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

pub fn unlink_replay_held(
    held: Option<&UnlinkDraft>,
    relation_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == relation_id) && error.is_some_and(retryable)
}

pub fn unlink_draft_ok(reason: &str) -> bool {
    (3..=3000).contains(&reason.trim().chars().count())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewCardDraft {
    pub source_id: String,
    pub title: String,
    pub owner_id: String,
    pub due_at: i64,
    pub reason: String,
    pub key: String,
}

pub fn new_card_draft_ok(
    source_id: &str,
    title: &str,
    owner: &str,
    due_text: &str,
    reason: &str,
) -> bool {
    !source_id.trim().is_empty()
        && (3..=160).contains(&title.trim().chars().count())
        && !owner.trim().is_empty()
        && epoch_at(due_text).is_some_and(|at| at >= 1)
        && (3..=3000).contains(&reason.trim().chars().count())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardDraft {
    pub id: String,
    pub action: CardAct,
    pub expected_version: i64,
    pub owner_id: Option<String>,
    pub due_at: Option<i64>,
    pub evidence: Option<String>,
    pub reason: String,
    pub key: String,
}

pub fn card_replay_held(
    held: Option<&CardDraft>,
    card_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == card_id) && error.is_some_and(retryable)
}

pub fn card_draft_ok(
    action: CardAct,
    owner: &str,
    due_text: &str,
    evidence: &str,
    reason: &str,
) -> bool {
    if !(3..=3000).contains(&reason.trim().chars().count()) {
        return false;
    }
    if action.needs_evidence()
        && !(3..=4000).contains(&evidence.trim().chars().count())
    {
        return false;
    }
    if action.needs_owner()
        && (owner.trim().is_empty() || !epoch_at(due_text).is_some_and(|at| at >= 1))
    {
        return false;
    }
    true
}

pub fn part_line_of(row: &Value) -> Option<String> {
    let part = part_row_of(row)?;
    Some(format!(
        "{} · reserved {} · issued {} · released {}",
        part.sku,
        milli_label(part.quantity_milli),
        milli_label(part.consumed_milli),
        milli_label(part.released_milli)
    ))
}

pub fn consumption_line_of(row: &Value) -> Option<String> {
    let cost = consumption_of(row)?;
    Some(format!(
        "{} · {} · {} {} · {}",
        cost.product_name,
        milli_label(cost.quantity_milli),
        cost.currency,
        minor_label(cost.value_minor),
        cost.journal_status
    ))
}

pub fn history_line_of(row: &Value) -> Option<String> {
    let entry = history_entry_of(row)?;
    Some(format!(
        "Version {} · {} · {}",
        entry.version, entry.action, entry.reason
    ))
}

pub fn billing_line_of(row: &Value) -> Option<String> {
    let billing = billing_of(row)?;
    Some(format!(
        "{} {} · {}",
        billing.currency,
        minor_label(billing.amount_minor),
        billing.status
    ))
}

pub fn line_of(row: &Value) -> String {
    let Some(map) = row.as_object() else {
        return "—".to_owned();
    };
    let mut parts: Vec<String> = Vec::new();
    for key in [
        "product_name",
        "name",
        "sku",
        "lot_code",
        "title",
        "operation",
        "invoice_id",
        "available_milli",
        "warehouse_name",
        "status",
        "action",
        "id",
    ] {
        if parts.len() >= 3 {
            break;
        }
        if let Some(text) = scalar_of(map.get(key)) {
            if !text.is_empty() && !parts.contains(&text) {
                parts.push(text);
            }
        }
    }
    if parts.is_empty() {
        for value in map.values() {
            if let Some(text) = scalar_of(Some(value)) {
                if !text.is_empty() {
                    parts.push(text);
                    break;
                }
            }
        }
    }
    if parts.is_empty() {
        "—".to_owned()
    } else {
        parts.join(" · ")
    }
}

fn scalar_of(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Number(number)) => Some(number.to_string()),
        Some(Value::Bool(flag)) => Some(flag.to_string()),
        _ => None,
    }
}

fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn month_days(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn days_from_civil(mut year: i64, month: i64, day: i64) -> i64 {
    if month <= 2 {
        year -= 1;
    }
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let doe = shifted - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    (year, month, day)
}

fn digits(text: &str) -> Option<i64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

pub fn epoch_at(text: &str) -> Option<i64> {
    let (date, time) = text.split_once('T')?;
    let mut date_parts = date.split('-');
    let year = digits(date_parts.next()?)?;
    let month = digits(date_parts.next()?)?;
    let day = digits(date_parts.next()?)?;
    if date_parts.next().is_some() || !(1..=12).contains(&month) {
        return None;
    }
    if day < 1 || day > month_days(year, month) {
        return None;
    }
    let mut time_parts = time.split(':');
    let hour = digits(time_parts.next()?)?;
    let minute = digits(time_parts.next()?)?;
    let second = match time_parts.next() {
        Some(part) => digits(part.split('.').next()?)?,
        None => 0,
    };
    if time_parts.next().is_some() || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let millis = ((days * 86_400 + hour * 3_600 + minute * 60 + second) * 1_000) as i64;
    if millis < 1 {
        None
    } else {
        Some(millis)
    }
}

pub fn stamp_at(at: &Option<i64>) -> String {
    let Some(value) = at.filter(|v| *v >= 1) else {
        return String::new();
    };
    let days = value.div_euclid(86_400_000);
    let rest = value.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    let hour = rest / 3_600_000;
    let minute = (rest % 3_600_000) / 60_000;
    let second = (rest % 60_000) / 1_000;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}")
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> usize) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => (of(page).to_string(), "First page".to_owned()),
    }
}

fn home_failed<'a>(
    jobs: Option<&'a Result<JobPage, ServiceError>>,
    exceptions: Option<&'a Result<ExceptionPage, ServiceError>>,
) -> (Option<&'a ServiceError>, Option<&'a ServiceError>) {
    let jobs_error = match view(jobs) {
        View::Fail(error) => Some(error),
        _ => None,
    };
    let exceptions_error = match view(exceptions) {
        View::Fail(error) => Some(error),
        _ => None,
    };
    (jobs_error, exceptions_error)
}

fn home_queue(jobs: Option<&Result<JobPage, ServiceError>>) -> [(String, String); 3] {
    match view(jobs) {
        View::Ready(page) => {
            let (open, scheduled, dispatched) = queue_counts(page);
            [
                (open.to_string(), "Open jobs".to_owned()),
                (scheduled.to_string(), "Scheduled jobs".to_owned()),
                (dispatched.to_string(), "On the way".to_owned()),
            ]
        }
        View::Fail(error) => {
            let line = error_line(error);
            [
                ("!".to_owned(), line.clone()),
                ("!".to_owned(), line.clone()),
                ("!".to_owned(), line),
            ]
        }
        View::Wait => [
            ("…".to_owned(), "Loading".to_owned()),
            ("…".to_owned(), "Loading".to_owned()),
            ("…".to_owned(), "Loading".to_owned()),
        ],
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "svc-head",
            p { class: "svc-eyebrow", "Service · {slug}" }
            h1 { class: "svc-title", "{title}" }
        }
    }
}

fn fail_block(error: &ServiceError, retry: Callback<()>) -> Element {
    if *error == ServiceError::Forbidden {
        rsx! {
            div { class: "svc-signin", role: "alert",
                p { class: "svc-signin-title", "No permission" }
                p { class: "svc-muted", "{error_line(error)}" }
                button {
                    class: "svc-btn svc-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else if *error == ServiceError::Unauthorized {
        rsx! {
            div { class: "svc-signin", role: "alert",
                p { class: "svc-signin-title", "Sign-in required" }
                p { class: "svc-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "svc-btn svc-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "svc-load-error",
                p { class: "svc-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "svc-btn svc-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn section(title: &str, rows: &[Value], empty: &str) -> Element {
    rsx! {
        div { class: "svc-section",
            h3 { class: "svc-h3", "{title} ({rows.len()})" }
            if rows.is_empty() {
                p { class: "svc-muted", "{empty}" }
            }
            if !rows.is_empty() {
                ul { class: "svc-lines",
                    for row in rows {
                        li { key: "{line_of(row)}-{rows.iter().position(|r| r == row).unwrap_or(0)}", "{line_of(row)}" }
                    }
                }
            }
        }
    }
}

fn parts_section(rows: &[Value]) -> Element {
    rsx! {
        div { class: "svc-section",
            h3 { class: "svc-h3", "Parts ({rows.len()})" }
            if rows.is_empty() {
                p { class: "svc-muted", "No parts recorded yet." }
            }
            if !rows.is_empty() {
                ul { class: "svc-lines",
                    for (index, row) in rows.iter().enumerate() {
                        li { key: "{index}", "{part_line_of(row).unwrap_or_else(|| line_of(row))}" }
                    }
                }
            }
        }
    }
}

fn consumptions_section(rows: &[Value]) -> Element {
    rsx! {
        div { class: "svc-section",
            h3 { class: "svc-h3", "Consumptions ({rows.len()})" }
            if rows.is_empty() {
                p { class: "svc-muted", "No consumptions recorded yet." }
            }
            if !rows.is_empty() {
                ul { class: "svc-lines",
                    for (index, row) in rows.iter().enumerate() {
                        li { key: "{index}",
                            "{consumption_line_of(row).unwrap_or_else(|| line_of(row))}"
                            if let Some(cost) = consumption_of(row) {
                                if let Some(href) = cost.journal_href {
                                    " · "
                                    a { href: "{href}", "Review accounting" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn history_section(rows: &[Value]) -> Element {
    rsx! {
        div { class: "svc-section",
            h3 { class: "svc-h3", "History ({rows.len()})" }
            if rows.is_empty() {
                p { class: "svc-muted", "No history recorded yet." }
            }
            if !rows.is_empty() {
                ul { class: "svc-lines",
                    for (index, row) in rows.iter().enumerate() {
                        li { key: "{index}", "{history_line_of(row).unwrap_or_else(|| line_of(row))}" }
                    }
                }
            }
        }
    }
}

fn billing_section(billing: &Option<Value>) -> Element {
    let typed = billing.as_ref().and_then(billing_of);
    let rows: Vec<Value> = billing.iter().cloned().collect();
    rsx! {
        div { class: "svc-section",
            h3 { class: "svc-h3", "Billing ({rows.len()})" }
            if rows.is_empty() {
                p { class: "svc-muted", "No billing record yet." }
            }
            if !rows.is_empty() {
                ul { class: "svc-lines",
                    for row in &rows {
                        li {
                            "{billing_line_of(row).unwrap_or_else(|| line_of(row))}"
                            if let Some(done) = &typed {
                                if let Some(href) = &done.invoice_href {
                                    " · "
                                    a { href: "{href}", "Review the source invoice" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn job_detail(detail: &JobDetail) -> Element {
    let job = &detail.job;
    rsx! {
        div {
            dl { class: "svc-fields",
                div { class: "svc-field", dt { "Issue" } dd { "{job_title(job)}" } }
                div { class: "svc-field", dt { "Site" } dd { "{job.site}" } }
                div { class: "svc-field", dt { "Status" } dd { "{job.status}" } }
                div { class: "svc-field", dt { "Technician" } dd { "{job.technician}" } }
                div { class: "svc-field", dt { "Scheduled" } dd { "{stamp(&job.scheduled_at)}" } }
                div { class: "svc-field", dt { "Version" } dd { "{job.version}" } }
                div { class: "svc-field", dt { "Exception" } dd { "{job.exception_reason}" } }
                div { class: "svc-field", dt { "Visit files" } dd { if detail.can_edit_visit_files { "Editable" } else { "Not editable" } } }
            }
            {parts_section(&detail.parts)}
            {consumptions_section(&detail.consumptions)}
            {history_section(&detail.history)}
            {section("Spare stock", &detail.stock, "No spare stock listed.")}
            {section("Lots and serials", &detail.lots, "No lots listed.")}
            {billing_section(&detail.billing)}
        }
    }
}

pub struct DispatchHandlers {
    pub pick: Callback<DispatchAction>,
    pub tech: Callback<String>,
    pub at: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn dispatch_view(
    job: &Job,
    roster: View<DispatchRoster>,
    tech: &str,
    at: &str,
    reason: &str,
    action: DispatchAction,
    saving: bool,
    locked: bool,
    saved: Option<&Job>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: DispatchHandlers,
) -> Element {
    let actions = actions_for(job);
    let ready_ok = draft_ok(action, tech, at, reason);
    let at_invalid = dispatch_at_invalid(at);
    let reason_invalid = dispatch_reason_invalid(reason);
    let tech_label = if job.technician.is_empty() {
        "—"
    } else {
        job.technician.as_str()
    };
    rsx! {
        section { class: "svc-card", aria_label: "Dispatch",
            h2 { class: "svc-h2", "Dispatch" }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{dispatch_readback_line(done)}. Refresh to reload parts, history and billing." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match roster {
                View::Wait => rsx! { p { class: "svc-muted", "Loading technicians…" } },
                View::Fail(roster_error) => fail_block(roster_error, h.retry_roster),
                View::Ready(roster) => {
                    if !roster.can_write {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "You do not have write access in this workspace, so this job cannot be dispatched here. You can still view the job." }
                            }
                        }
                    } else if saved.is_none() && !job.can_work {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "Your selected role cannot work on this job, so this job cannot be dispatched here. You can still view the job." }
                            }
                        }
                    } else if actions.is_empty() {
                        rsx! { p { class: "svc-muted", "No dispatch actions are available while this job is {job.status}." } }
                    } else {
                        rsx! {
                            div { class: "svc-chips", role: "group", aria_label: "Dispatch action",
                                for act in actions.clone() {
                                    button {
                                        key: "{act.wire()}",
                                        class: if act == action { "svc-chip svc-chip-on" } else { "svc-chip" },
                                        aria_pressed: if act == action { "true" } else { "false" },
                                        disabled: saving || locked,
                                        onclick: move |_| h.pick.call(act),
                                        "{act.label()}"
                                    }
                                }
                            }
                            if action.needs_schedule() {
                                div { class: "svc-form",
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-technician", "Technician" }
                                        select {
                                            id: "svc-technician",
                                            class: "svc-input",
                                            value: "{tech}",
                                            disabled: saving || locked,
                                            aria_required: "true",
                                            aria_describedby: "svc-technician-hint",
                                            onchange: move |event| h.tech.call(event.value()),
                                            option { value: "", "Choose technician" }
                                            if !job.technician.is_empty() && !roster.people.iter().any(|p| p.id == job.technician) {
                                                option { value: "{job.technician}", "{job.technician} (current technician)" }
                                            }
                                            for person in roster.people.clone() {
                                                option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                                            }
                                        }
                                        p { class: "svc-muted", id: "svc-technician-hint", "Choose a technician for this visit." }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-at", "Scheduled at (UTC)" }
                                        input {
                                            id: "svc-at",
                                            class: "svc-input",
                                            r#type: "datetime-local",
                                            value: "{at}",
                                            disabled: saving || locked,
                                            aria_required: "true",
                                            aria_invalid: if at_invalid { "true" } else { "false" },
                                            aria_describedby: if at_invalid { "svc-at-error" } else { "svc-at-hint" },
                                            oninput: move |event| h.at.call(event.value()),
                                        }
                                        if at_invalid {
                                            p { class: "svc-error", id: "svc-at-error", "Enter a valid scheduled date and time in UTC." }
                                        } else {
                                            p { class: "svc-muted", id: "svc-at-hint", "Enter the scheduled date and time in UTC." }
                                        }
                                    }
                                    if roster.people.is_empty() && job.technician.is_empty() {
                                        p { class: "svc-muted", "No eligible technicians are listed for this workspace." }
                                    }
                                }
                            }
                            if !action.needs_schedule() {
                                p { class: "svc-muted", "Technician: {tech_label}" }
                            }
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-reason", "Reason" }
                                    input {
                                        id: "svc-reason",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Why is this change being made?",
                                        value: "{reason}",
                                        disabled: saving || locked,
                                        aria_required: "true",
                                        aria_invalid: if reason_invalid { "true" } else { "false" },
                                        aria_describedby: if reason_invalid { "svc-reason-error" } else { "svc-reason-hint" },
                                        oninput: move |event| h.reason.call(event.value()),
                                    }
                                    if reason_invalid {
                                        p { class: "svc-error", id: "svc-reason-error", "Use 3 to 3000 characters for the reason." }
                                    } else {
                                        p { class: "svc-muted", id: "svc-reason-hint", "Why is this change being made? Use 3 to 3000 characters." }
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || locked || !ready_ok,
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else if locked { "Try again" } else { "{action.label()}" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

pub struct CompletionHandlers {
    pub labor: Callback<String>,
    pub evidence: Callback<String>,
    pub confirmation: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn completion_view(
    job: &Job,
    roster: View<DispatchRoster>,
    labor: &str,
    evidence: &str,
    confirmation: &str,
    reason: &str,
    saving: bool,
    locked: bool,
    saved: Option<&Job>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: CompletionHandlers,
) -> Element {
    let ready_ok = completion_draft_ok(labor, evidence, confirmation, reason);
    rsx! {
        section { class: "svc-card", aria_label: "Complete visit",
            h2 { class: "svc-h2", "Complete visit" }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · version {done.version}. Refresh to reload parts, history and billing." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match roster {
                View::Wait => rsx! { p { class: "svc-muted", "Loading technicians…" } },
                View::Fail(roster_error) => fail_block(roster_error, h.retry_roster),
                View::Ready(roster) => {
                    if !roster.can_write {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "You do not have write access in this workspace, so this visit cannot be completed here. You can still view the job." }
                            }
                        }
                    } else if saved.is_none() && !job.can_work {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "Your selected role cannot work on this job, so this visit cannot be completed here. You can still view the job." }
                            }
                        }
                    } else if saved.is_some() {
                        rsx! { p { class: "svc-muted", "This visit has been completed. Refresh to reload parts, history and billing." } }
                    } else if !completion_open(job) {
                        rsx! { p { class: "svc-muted", "Completion is available while this visit is in progress." } }
                    } else {
                        rsx! {
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-labor", "Labor minutes" }
                                    input {
                                        id: "svc-labor",
                                        class: "svc-input",
                                        r#type: "number",
                                        min: "0",
                                        step: "1",
                                        inputmode: "numeric",
                                        placeholder: "0",
                                        value: "{labor}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.labor.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-evidence", "Evidence" }
                                    input {
                                        id: "svc-evidence",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "What evidence was captured?",
                                        value: "{evidence}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.evidence.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-confirmation", "Customer confirmation" }
                                    input {
                                        id: "svc-confirmation",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Who confirmed, and how?",
                                        value: "{confirmation}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.confirmation.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-complete-reason", "Reason" }
                                    input {
                                        id: "svc-complete-reason",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Why is this visit being completed?",
                                        value: "{reason}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.reason.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || (!locked && !ready_ok),
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else if locked { "Try again" } else { "Complete visit" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

pub struct ResumeHandlers {
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn resume_view(
    job: &Job,
    roster: View<DispatchRoster>,
    reason: &str,
    saving: bool,
    locked: bool,
    saved: Option<&Job>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: ResumeHandlers,
) -> Element {
    let ready_ok = resume_draft_ok(reason);
    let exception_reason = job.exception_reason.trim().to_owned();
    rsx! {
        section { class: "svc-card", aria_label: "Resume visit",
            h2 { class: "svc-h2", "Resume visit" }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · version {done.version}. Refresh to reload parts, history and billing." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match roster {
                View::Wait => rsx! { p { class: "svc-muted", "Loading technicians…" } },
                View::Fail(roster_error) => fail_block(roster_error, h.retry_roster),
                View::Ready(roster) => {
                    if !roster.can_write {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "You do not have write access in this workspace, so this visit cannot be resumed here. You can still view the job." }
                            }
                        }
                    } else if saved.is_none() && !job.can_work {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "Your selected role cannot work on this job, so this visit cannot be resumed here. You can still view the job." }
                            }
                        }
                    } else if saved.is_some() {
                        rsx! { p { class: "svc-muted", "This visit has been resumed. Refresh to reload parts, history and billing." } }
                    } else if !resume_open(job) {
                        rsx! { p { class: "svc-muted", "Resume is available while this job is in exception." } }
                    } else {
                        rsx! {
                            if !exception_reason.is_empty() {
                                p { class: "svc-muted", "Exception: {exception_reason}" }
                            }
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-resume-reason", "Reason" }
                                    input {
                                        id: "svc-resume-reason",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Why is this visit being resumed?",
                                        value: "{reason}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.reason.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || locked || !ready_ok,
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else if locked { "Try again" } else { "Resume visit" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

pub struct VisitExceptionHandlers {
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn visit_exception_view(
    job: &Job,
    roster: View<DispatchRoster>,
    reason: &str,
    saving: bool,
    locked: bool,
    saved: Option<&Job>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: VisitExceptionHandlers,
) -> Element {
    let ready_ok = visit_exception_draft_ok(reason);
    rsx! {
        section { class: "svc-card", aria_label: "Report visit exception",
            h2 { class: "svc-h2", "Report visit exception" }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · version {done.version}. Refresh to reload parts, history and billing." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match roster {
                View::Wait => rsx! { p { class: "svc-muted", "Loading technicians…" } },
                View::Fail(roster_error) => fail_block(roster_error, h.retry_roster),
                View::Ready(roster) => {
                    if !roster.can_write {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "You do not have write access in this workspace, so this visit cannot be reported as an exception here. You can still view the job." }
                            }
                        }
                    } else if saved.is_none() && !job.can_work {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "Your selected role cannot work on this job, so this visit cannot be reported as an exception here. You can still view the job." }
                            }
                        }
                    } else if saved.is_some() {
                        rsx! { p { class: "svc-muted", "This visit has been reported as an exception. Refresh to reload parts, history and billing." } }
                    } else if !visit_exception_open(job) {
                        rsx! { p { class: "svc-muted", "Reporting an exception is available while a visit is dispatched or in progress." } }
                    } else {
                        rsx! {
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-visit-exception-reason", "Reason" }
                                    input {
                                        id: "svc-visit-exception-reason",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "What prevents this visit from being completed?",
                                        value: "{reason}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.reason.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || locked || !ready_ok,
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else if locked { "Try again" } else { "Report exception" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

pub struct BillingReleaseHandlers {
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn billing_release_view(
    job: &Job,
    roster: View<DispatchRoster>,
    reason: &str,
    saving: bool,
    locked: bool,
    saved: Option<&BillingReleaseReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: BillingReleaseHandlers,
) -> Element {
    let ready_ok = billing_release_draft_ok(reason);
    rsx! {
        section { class: "svc-card", aria_label: "Release billing",
            h2 { class: "svc-h2", "Release billing" }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.job.status} · version {done.job.version}. Refresh to reload parts, history and billing." }
                    if let Some(href) = &done.invoice_href {
                        p { class: "svc-muted",
                            a { href: "{href}", "Review the source invoice" }
                        }
                    }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match roster {
                View::Wait => rsx! { p { class: "svc-muted", "Loading technicians…" } },
                View::Fail(roster_error) => fail_block(roster_error, h.retry_roster),
                View::Ready(roster) => {
                    if !roster.can_write {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "You do not have write access in this workspace, so billing cannot be released here. You can still view the job." }
                            }
                        }
                    } else if saved.is_none() && !job.can_release_billing {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "Billing release needs an independent reviewer, so billing cannot be released here. You can still view the job." }
                            }
                        }
                    } else if saved.is_some() {
                        rsx! { p { class: "svc-muted", "Billing has been released. Refresh to reload parts, history and billing." } }
                    } else if !billing_release_open(job) {
                        rsx! { p { class: "svc-muted", "Billing release is available once this visit is completed." } }
                    } else {
                        rsx! {
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-billing-reason", "Reason" }
                                    input {
                                        id: "svc-billing-reason",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Why is billing being released?",
                                        value: "{reason}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.reason.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || locked || !ready_ok,
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else if locked { "Try again" } else { "Release billing" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

pub struct CancelHandlers {
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn cancel_view(
    job: &Job,
    roster: View<DispatchRoster>,
    reason: &str,
    saving: bool,
    locked: bool,
    saved: Option<&Job>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: CancelHandlers,
) -> Element {
    let ready_ok = cancel_draft_ok(reason);
    rsx! {
        section { class: "svc-card", aria_label: "Cancel service order",
            h2 { class: "svc-h2", "Cancel service order" }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · version {done.version}. Refresh to reload parts, history and billing." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match roster {
                View::Wait => rsx! { p { class: "svc-muted", "Loading technicians…" } },
                View::Fail(roster_error) => fail_block(roster_error, h.retry_roster),
                View::Ready(roster) => {
                    if !roster.can_write {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "You do not have write access in this workspace, so this service order cannot be cancelled here. You can still view the job." }
                            }
                        }
                    } else if saved.is_none() && !job.can_work {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "Your selected role cannot work on this job, so this service order cannot be cancelled here. You can still view the job." }
                            }
                        }
                    } else if saved.is_some() {
                        rsx! { p { class: "svc-muted", "This service order has been cancelled. Refresh to reload parts, history and billing." } }
                    } else if !cancel_open(job) {
                        rsx! { p { class: "svc-muted", "Cancelling is available while this job is open, scheduled, dispatched or in exception." } }
                    } else {
                        rsx! {
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-cancel-reason", "Reason" }
                                    input {
                                        id: "svc-cancel-reason",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Why is this service order being cancelled?",
                                        value: "{reason}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.reason.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || locked || !ready_ok,
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else if locked { "Try again" } else { "Cancel service order" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

pub struct ReserveHandlers {
    pub spare: Callback<String>,
    pub quantity: Callback<String>,
    pub expires: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn reserve_view(
    job: &Job,
    can_use_parts: bool,
    choices: &[SpareChoice],
    spare_pick: &str,
    quantity: &str,
    expires: &str,
    reason: &str,
    roster: View<DispatchRoster>,
    saving: bool,
    locked: bool,
    saved: Option<&Reservation>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: ReserveHandlers,
) -> Element {
    let picked = spare_choice_of(choices, spare_pick).or_else(|| choices.first());
    let ready_ok = reserve_draft_ok(picked, quantity, expires, reason);
    rsx! {
        section { class: "svc-card", aria_label: "Reserve spare parts",
            h2 { class: "svc-h2", "Reserve spare parts" }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "Reservation {done.id} · {milli_label(done.quantity_milli)} reserved. Refresh to reload parts, history and billing." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match roster {
                View::Wait => rsx! { p { class: "svc-muted", "Loading technicians…" } },
                View::Fail(roster_error) => fail_block(roster_error, h.retry_roster),
                View::Ready(roster) => {
                    if !roster.can_write {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "You do not have write access in this workspace, so parts cannot be reserved here. You can still view the job." }
                            }
                        }
                    } else if saved.is_none() && !can_use_parts {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "Your selected role cannot use spare parts, so parts cannot be reserved here. You can still view the job." }
                            }
                        }
                    } else if saved.is_none() && !job.can_work {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "Your selected role cannot work on this job, so parts cannot be reserved here. You can still view the job." }
                            }
                        }
                    } else if saved.is_some() {
                        rsx! { p { class: "svc-muted", "Spare parts have been reserved. Refresh to reload parts, history and billing." } }
                    } else if !matches!(job.status.as_str(), "open" | "scheduled") {
                        rsx! { p { class: "svc-muted", "Parts can be reserved while this job is open or scheduled." } }
                    } else if choices.is_empty() {
                        rsx! { p { class: "svc-muted", "No available spare stock. Receive the required parts before reserving them." } }
                    } else {
                        rsx! {
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-spare", "Spare and warehouse" }
                                    select {
                                        id: "svc-spare",
                                        class: "svc-input",
                                        value: "{spare_pick}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.spare.call(event.value()),
                                        option { value: "", "Choose spare" }
                                        for choice in choices.iter() {
                                            option {
                                                key: "{choice.warehouse_id}:{choice.product_id}",
                                                value: "{choice.warehouse_id}:{choice.product_id}",
                                                "{choice.label} · {milli_label(choice.available_milli)} {choice.unit}"
                                            }
                                        }
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-quantity", if let Some(choice) = picked { "Quantity {choice.unit}" } else { "Quantity" } }
                                    input {
                                        id: "svc-quantity",
                                        class: "svc-input",
                                        r#type: "text",
                                        inputmode: "decimal",
                                        placeholder: if let Some(choice) = picked { "Up to {milli_label(choice.available_milli)} {choice.unit}" } else { "Quantity" },
                                        value: "{quantity}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.quantity.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-expires", "Reservation expires (UTC)" }
                                    input {
                                        id: "svc-expires",
                                        class: "svc-input",
                                        r#type: "datetime-local",
                                        value: "{expires}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.expires.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-reserve-reason", "Reason" }
                                    input {
                                        id: "svc-reserve-reason",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Why is this part being reserved?",
                                        value: "{reason}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.reason.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || locked || !ready_ok,
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else if locked { "Try again" } else { "Reserve parts" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn IssuePanel(
    port: Arc<dyn ServicePort>,
    job: Job,
    can_use_parts: bool,
    choices: Vec<IssueChoice>,
    lot_rows: Vec<Value>,
    roster_wait: bool,
    roster_error: Option<ServiceError>,
    roster_can_write: bool,
    retry_roster: Callback<()>,
    refresh: Callback<()>,
) -> Element {
    let mut pick = use_signal(String::new);
    let mut quantity_text = use_signal(String::new);
    let mut entry_text = use_signal(String::new);
    let mut lots_text = use_signal(String::new);
    let mut reason_text = use_signal(String::new);
    let mut draft = use_signal(|| None::<IssueDraft>);
    let mut key_error = use_signal(|| None::<String>);
    let issue_port = port.clone();
    let issue = use_resource(move || {
        let p = issue_port.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => p
                    .issue_part(
                        &want.id,
                        want.expected_version,
                        &want.reservation_id,
                        want.quantity_milli,
                        Some(&want.entry_date),
                        &want.allocations,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got = issue.read();
    let saved = match view((*got).as_ref()) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let error = match view((*got).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && *issue.state().read() == UseResourceState::Pending;
    let held = draft.read().clone();
    let locked = issue_replay_held(held.as_ref(), &job.id, error.as_ref());
    let picked = choices
        .iter()
        .find(|choice| choice.reservation_id == pick.read().as_str())
        .or_else(|| choices.first());
    let pick_now = picked
        .map(|choice| choice.reservation_id.clone())
        .unwrap_or_default();
    let eligible_lots = picked
        .map(|choice| issue_lots(&lot_rows, &choice.warehouse_id, &choice.product_id))
        .unwrap_or_default();
    let quantity_now = quantity_text.read().clone();
    let entry_now = entry_text.read().clone();
    let lots_now = lots_text.read().clone();
    let reason_now = reason_text.read().clone();
    let ready_ok = issue_draft_ok(
        picked,
        &quantity_now,
        &entry_now,
        &lots_now,
        &eligible_lots,
        &reason_now,
    );
    let tracked = picked.is_some_and(|choice| choice.tracking_mode != "none");
    let job_for_submit = job.clone();
    let choices_for_submit = choices.clone();
    let lots_for_submit = lot_rows.clone();
    let error_for_submit = error.clone();
    let submit = Callback::new(move |_: ()| {
        let held_now = draft.read().clone();
        if held_now.is_some() && issue.pending() {
            return;
        }
        if !issue_open(&job_for_submit, can_use_parts)
            || issue_replay_held(held_now.as_ref(), &job_for_submit.id, error_for_submit.as_ref())
        {
            return;
        }
        let quantity = quantity_text.read().clone();
        let entry = entry_text.read().clone();
        let lots_value = lots_text.read().clone();
        let text = reason_text.read().clone();
        let choice = choices_for_submit
            .iter()
            .find(|candidate| candidate.reservation_id == pick.read().as_str())
            .or_else(|| choices_for_submit.first())
            .cloned();
        let picked_lots = choice
            .as_ref()
            .map(|candidate| {
                issue_lots(&lots_for_submit, &candidate.warehouse_id, &candidate.product_id)
            })
            .unwrap_or_default();
        if !issue_draft_ok(
            choice.as_ref(),
            &quantity,
            &entry,
            &lots_value,
            &picked_lots,
            &text,
        ) {
            return;
        }
        let Some(choice) = choice else {
            return;
        };
        let Some(milli) = quantity_milli_of(&quantity) else {
            return;
        };
        let allocations = if choice.tracking_mode == "none" {
            Vec::new()
        } else {
            let Some(pairs) = issue_lot_quantities_of(&lots_value) else {
                return;
            };
            let Some(allocations) = issue_allocations(&picked_lots, &pairs) else {
                return;
            };
            allocations
        };
        let Some(key) = intent_key() else {
            key_error.set(Some(
                "A secure submission key could not be created. Try again.".to_owned(),
            ));
            return;
        };
        key_error.set(None);
        draft.set(Some(IssueDraft {
            id: job_for_submit.id.clone(),
            expected_version: job_for_submit.version,
            reservation_id: choice.reservation_id.clone(),
            quantity_milli: milli,
            entry_date: entry.trim().to_owned(),
            allocations,
            reason: text.trim().to_owned(),
            key,
        }));
    });
    let retry_issue = Callback::new(move |_: ()| {
        let mut r = issue;
        r.restart();
    });
    let refresh_all = Callback::new(move |_: ()| {
        draft.set(None);
        key_error.set(None);
        refresh.call(());
    });
    let dismiss = Callback::new(move |_: ()| {
        draft.set(None);
        key_error.set(None);
    });
    let key_error_now = key_error.read().clone();
    rsx! {
        section { class: "svc-card", aria_label: "Issue spare parts",
            h2 { class: "svc-h2", "Issue spare parts" }
            if let Some(done) = saved.as_ref() {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "Part issued · {milli_label(done.quantity_milli)} · consumption {done.consumption_id} · journal evidence {done.journal_id} · cost {minor_label(done.cost_minor)}. Refresh to reload parts, consumptions, history and billing." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh_all.call(()), "Refresh job" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error_now.as_deref() {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if roster_wait {
                p { class: "svc-muted", "Loading technicians…" }
            } else if let Some(roster_error) = roster_error.as_ref() {
                {fail_block(roster_error, retry_roster)}
            } else if !roster_can_write {
                div { class: "svc-notice",
                    p { class: "svc-notice-title", "View only" }
                    p { class: "svc-muted", "You do not have write access in this workspace, so parts cannot be issued here. You can still view the job." }
                }
            } else if saved.is_some() {
                p { class: "svc-muted", "Spare parts have been issued. Refresh to reload parts, consumptions, history and billing." }
            } else if !can_use_parts {
                div { class: "svc-notice",
                    p { class: "svc-notice-title", "View only" }
                    p { class: "svc-muted", "Your selected role cannot use spare parts, so parts cannot be issued here. You can still view the job." }
                }
            } else if !job.can_work {
                div { class: "svc-notice",
                    p { class: "svc-notice-title", "View only" }
                    p { class: "svc-muted", "Your selected role cannot work on this job, so parts cannot be issued here. You can still view the job." }
                }
            } else if job.status != "in_visit" {
                p { class: "svc-muted", "Parts can be issued while this visit is in progress." }
            } else if choices.is_empty() {
                p { class: "svc-muted", "No reserved parts with stock remaining. Reserve the required parts before issuing them." }
            } else {
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-issue-reservation", "Reserved spare and warehouse" }
                        select {
                            id: "svc-issue-reservation",
                            class: "svc-input",
                            value: "{pick_now}",
                            disabled: saving || locked,
                            onchange: move |event| pick.set(event.value()),
                            option { value: "", "Choose reserved spare" }
                            for choice in choices.iter() {
                                option {
                                    key: "{choice.reservation_id}",
                                    value: "{choice.reservation_id}",
                                    "{choice.label} · {milli_label(choice.remaining_milli)} {choice.unit} reserved"
                                }
                            }
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-issue-quantity", if let Some(choice) = picked { "Quantity {choice.unit}" } else { "Quantity" } }
                        input {
                            id: "svc-issue-quantity",
                            class: "svc-input",
                            r#type: "text",
                            inputmode: "decimal",
                            placeholder: if let Some(choice) = picked { "Up to {milli_label(choice.remaining_milli)} {choice.unit}" } else { "Quantity" },
                            value: "{quantity_now}",
                            disabled: saving || locked,
                            oninput: move |event| quantity_text.set(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-issue-entry", "Used on" }
                        input {
                            id: "svc-issue-entry",
                            class: "svc-input",
                            r#type: "date",
                            value: "{entry_now}",
                            disabled: saving || locked,
                            oninput: move |event| entry_text.set(event.value()),
                        }
                    }
                    if tracked {
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-issue-lots", "Source lots or serials" }
                            if eligible_lots.is_empty() {
                                p { class: "svc-muted", "No eligible lot or serial is available." }
                            } else {
                                for lot in eligible_lots.iter() {
                                    p { key: "{lot.lot_id}", class: "svc-muted", "{lot.label} ({lot.lot_id}) · up to {milli_label(lot.quantity_milli)}" }
                                }
                            }
                            input {
                                id: "svc-issue-lots",
                                class: "svc-input",
                                r#type: "text",
                                inputmode: "decimal",
                                placeholder: "lot1=1, lot2=0.5",
                                value: "{lots_now}",
                                disabled: saving || locked,
                                oninput: move |event| lots_text.set(event.value()),
                            }
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-issue-reason", "Usage and evidence" }
                        input {
                            id: "svc-issue-reason",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Why is this part being issued?",
                            value: "{reason_now}",
                            disabled: saving || locked,
                            oninput: move |event| reason_text.set(event.value()),
                        }
                    }
                    p { class: "svc-muted", "Finance reviews the spare cost before this work can close." }
                }
                if locked {
                    p { class: "svc-muted", role: "status", "The original request awaits confirmation. Retry the original request before submitting again." }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: saving || locked || !ready_ok,
                        onclick: move |_| submit.call(()),
                        if saving { "Saving…" } else { "Issue parts" }
                    }
                    if saving {
                        span { class: "svc-muted", role: "status", "Saving…" }
                    }
                }
            }
            if let Some(error) = error.as_ref() {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh_all.call(()), "Refresh job" }
                    }
                } else {
                    {fail_block(error, retry_issue)}
                }
            }
        }
    }
}

fn spare_pick_of(choices: &[SpareChoice], held: &str) -> String {
    if choices
        .iter()
        .any(|choice| format!("{}:{}", choice.warehouse_id, choice.product_id) == held)
    {
        return held.to_owned();
    }
    choices
        .first()
        .map(|choice| format!("{}:{}", choice.warehouse_id, choice.product_id))
        .unwrap_or_default()
}

fn spare_choice_of<'a>(choices: &'a [SpareChoice], pick: &str) -> Option<&'a SpareChoice> {
    choices
        .iter()
        .find(|choice| format!("{}:{}", choice.warehouse_id, choice.product_id) == pick)
}

#[component]
fn VisitDownloadButton(port: SvcPort, link: VisitLink, href: String) -> Element {
    let mut pending = use_signal(|| false);
    let mut failed = use_signal(|| false);
    let name = link.filename.clone();
    rsx! {
        button {
            class: "svc-btn svc-btn-ghost",
            disabled: pending(),
            aria_label: "Download {name}",
            onclick: move |_| {
                if pending() {
                    return;
                }
                let port = port.0.clone();
                let link = link.clone();
                let href = href.clone();
                pending.set(true);
                failed.set(false);
                spawn(async move {
                    failed.set(!port.download_visit_file(&link, &href).await);
                    pending.set(false);
                });
            },
            if pending() { "Downloading…" } else { "Download" }
        }
        if failed() {
            span { class: "svc-error", role: "alert", "Download unavailable. Refresh the visit and try again." }
        }
    }
}

#[allow(non_snake_case)]
pub fn VisitFilesPanel(
    port: Arc<dyn ServicePort>,
    job: Job,
    can_edit: bool,
    refresh: Callback<()>,
) -> Element {
    let job_id = job.id.clone();
    let job_version = job.version;
    let mut purpose = use_signal(|| VisitPurpose::SitePhoto);
    let mut picked = use_signal(|| None::<dioxus::html::FileData>);
    let mut caption_text = use_signal(String::new);
    let mut withdraw_reason = use_signal(String::new);
    let mut withdraw_link = use_signal(|| None::<String>);
    let mut add_draft = use_signal(|| None::<VisitAddDraft>);
    let mut bind_draft = use_signal(|| None::<VisitBindDraft>);
    let mut withdraw_draft = use_signal(|| None::<VisitWithdrawDraft>);
    let mut key_error = use_signal(|| None::<String>);
    let files_port = port.clone();
    let files_job = job_id.clone();
    let files = use_resource(move || {
        let p = files_port.clone();
        let want = files_job.clone();
        async move {
            loop {
                let started = *purpose.read();
                let result = p.list_visit_files(&want, started, job_version).await;
                if selection_current(&started, &*purpose.read()) {
                    return result;
                }
            }
        }
    });
    let avail_port = port.clone();
    let upload_ok = use_resource(move || {
        let p = avail_port.clone();
        async move { p.visit_files_upload_available().await }
    });
    let pick_picked = picked;
    let pick_read = use_resource(move || {
        let chosen = pick_picked;
        async move {
            match chosen.read().clone() {
                Some(data) => {
                    let name = data.name();
                    let size = data.size();
                    let invalid = "Select a file between 1 byte and 10 MB.";
                        match visit_media_type(&name, data.content_type().as_deref()) {
                            Some(media_type) if (1..=10_485_760u64).contains(&size) => {
                                match data.read_bytes().await {
                                    Ok(bytes) => {
                                        match UploadFile::new(name, media_type, bytes.to_vec()) {
                                            Some(file) => Ok(Some(file)),
                                            None => Err(invalid.to_owned()),
                                        }
                                    }
                                    Err(_) => Err("The selected file could not be read.".to_owned()),
                                }
                            }
                            _ => Err(invalid.to_owned()),
                        }
                }
                None => Ok(None),
            }
        }
    });
    let add_port = port.clone();
    let add_write = use_resource(move || {
        let p = add_port.clone();
        async move {
            let current = add_draft.read().clone();
            match current {
                Some(want) => {
                    p.add_visit_file(
                        &want.job_id,
                        want.purpose,
                        want.expected_version,
                        &want.file,
                        want.caption.as_deref(),
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let bind_port = port.clone();
    let bind_write = use_resource(move || {
        let p = bind_port.clone();
        async move {
            let current = bind_draft.read().clone();
            match current {
                Some(want) => {
                    p.bind_visit_files(
                        &want.job_id,
                        want.purpose,
                        want.expected_version,
                        &want.set_id,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let withdraw_port = port.clone();
    let withdraw_write = use_resource(move || {
        let p = withdraw_port.clone();
        async move {
            let current = withdraw_draft.read().clone();
            match current {
                Some(want) => {
                    p.withdraw_visit_file(
                        &want.job_id,
                        want.purpose,
                        want.expected_version,
                        &want.link_id,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let purpose_now = *purpose.read();
    let editable = visit_add_open(can_edit, &job.status);
    let got_files = files.read();
    let list_page = match view((*got_files).as_ref()) {
        View::Ready(page) => Some(page.clone()),
        _ => None,
    };
    let hidden = list_page.as_ref().is_some_and(|page| !page.available);
    let waiting_files = (*got_files).is_none();
    let list_error = match view((*got_files).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saved_page = |value: Option<&Result<Option<VisitFilesPage>, ServiceError>>| match value {
        Some(Ok(Some(page))) => Some(page.clone()),
        _ => None,
    };
    let got_add = add_write.read();
    let got_bind = bind_write.read();
    let got_withdraw = withdraw_write.read();
    let saved_add = saved_page((*got_add).as_ref());
    let saved_bind = saved_page((*got_bind).as_ref());
    let saved_withdraw = saved_page((*got_withdraw).as_ref());
    let add_error = match view((*got_add).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let bind_error = match view((*got_bind).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let withdraw_error = match view((*got_withdraw).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let shown_page = saved_bind
        .clone()
        .or_else(|| saved_withdraw.clone())
        .or_else(|| saved_add.clone())
        .or_else(|| list_page.clone());
    let current_set = shown_page
        .as_ref()
        .and_then(|page| visit_current_set(page, job_version));
    let history_sets = shown_page
        .as_ref()
        .map(|page| visit_history_sets(page, job_version))
        .unwrap_or_default();
    let bindable_now = shown_page
        .as_ref()
        .is_some_and(|page| visit_bind_open(page, job_version));
    let current_ready = current_set
        .as_ref()
        .map(|set| set.links.iter().filter(|link| link.ready()).count())
        .unwrap_or(0);
    let current_required_suffix = if current_set
        .as_ref()
        .map(|set| set.required_count)
        == Some(1)
    {
        ""
    } else {
        "s"
    };
    let upload_available = match (*upload_ok.read()).as_ref() {
        Some(Ok(value)) => Some(*value),
        _ => None,
    };
    let ready_file = match &*pick_read.read() {
        Some(Ok(Some(file))) if visit_file_ok(purpose_now, file) => Some(file.clone()),
        _ => None,
    };
    let pick_error = match &*pick_read.read() {
        Some(Err(message)) => Some(message.clone()),
        Some(Ok(None)) => None,
        Some(Ok(Some(file))) if !visit_file_ok(purpose_now, file) => Some(
            if purpose_now.allows_pdf() {
                "Select a PDF or image between 1 byte and 10 MB.".to_owned()
            } else {
                "Site photos must be an image between 1 byte and 10 MB.".to_owned()
            },
        ),
        _ => None,
    };
    let picked_name = match &*pick_read.read() {
        Some(Ok(Some(file))) => Some(format!(
            "{} · {} bytes",
            file.name.trim(),
            file.bytes.len()
        )),
        _ => None,
    };
    let caption_now = caption_text.read().clone();
    let withdraw_reason_now = withdraw_reason.read().clone();
    let withdraw_link_now = withdraw_link.read().clone();
    let held_add_now = add_draft.read().clone();
    let held_bind_now = bind_draft.read().clone();
    let held_withdraw_now = withdraw_draft.read().clone();
    let locked_add = visit_add_replay_held(
        held_add_now.as_ref(),
        &job_id,
        purpose_now,
        add_error.as_ref(),
    );
    let locked_bind = visit_bind_replay_held(
        held_bind_now.as_ref(),
        current_set.as_ref().map(|set| set.id.as_str()).unwrap_or(""),
        bind_error.as_ref(),
    );
    let locked_withdraw = visit_withdraw_replay_held(
        held_withdraw_now.as_ref(),
        withdraw_link_now.as_deref().unwrap_or(""),
        withdraw_error.as_ref(),
    );
    let saving_add =
        add_draft.read().is_some() && *add_write.state().read() == UseResourceState::Pending;
    let saving_bind =
        bind_draft.read().is_some() && *bind_write.state().read() == UseResourceState::Pending;
    let saving_withdraw = withdraw_draft.read().is_some()
        && *withdraw_write.state().read() == UseResourceState::Pending;
    let purpose_locked = visit_purpose_change_locked(
        locked_add,
        locked_bind,
        locked_withdraw,
        saving_add,
        saving_bind,
        saving_withdraw,
    );
    let key_error_now = key_error.read().clone();
    let job_for_actions = job_id.clone();
    let submit_add = {
        let job_for_submit = job_for_actions.clone();
        let ready_for_submit = ready_file.clone();
        Callback::new(move |_: ()| {
            if add_draft.read().is_some() && add_write.pending() {
                return;
            }
            if !editable || locked_add || upload_available != Some(true) {
                return;
            }
            let Some(file) = ready_for_submit.clone() else {
                return;
            };
            let text = caption_text.read().clone();
            if !visit_caption_ok(&text) {
                return;
            }
            let Some(key) = intent_key() else {
                key_error.set(Some(
                    "A secure submission key could not be created. Try again.".to_owned(),
                ));
                return;
            };
            key_error.set(None);
            let caption = text.trim();
            add_draft.set(Some(VisitAddDraft {
                job_id: job_for_submit.clone(),
                purpose: purpose_now,
                expected_version: job_version,
                file,
                caption: (!caption.is_empty()).then(|| caption.to_owned()),
                key,
            }));
        })
    };
    let submit_bind = {
        let set_for_submit = current_set.clone();
        let job_for_bind = job_for_actions.clone();
        Callback::new(move |_: ()| {
            if bind_draft.read().is_some() && bind_write.pending() {
                return;
            }
            if !editable || locked_bind || !bindable_now {
                return;
            }
            let Some(set) = set_for_submit.clone() else {
                return;
            };
            let Some(key) = intent_key() else {
                key_error.set(Some(
                    "A secure submission key could not be created. Try again.".to_owned(),
                ));
                return;
            };
            key_error.set(None);
            bind_draft.set(Some(VisitBindDraft {
                job_id: job_for_bind.clone(),
                purpose: purpose_now,
                expected_version: job_version,
                set_id: set.id.clone(),
                key,
            }));
        })
    };
    let submit_withdraw = {
        let set_for_submit = current_set.clone();
        Callback::new(move |link_id: String| {
            if withdraw_draft.read().is_some() && withdraw_write.pending() {
                return;
            }
            if !editable || locked_withdraw {
                return;
            }
            let text = withdraw_reason.read().clone();
            if !visit_withdraw_ok(&text) {
                return;
            }
            let Some(set) = set_for_submit.clone() else {
                return;
            };
            if !set
                .links
                .iter()
                .any(|link| link.id == link_id && link.link_state == "draft" && link.active())
            {
                return;
            }
            let Some(key) = intent_key() else {
                key_error.set(Some(
                    "A secure submission key could not be created. Try again.".to_owned(),
                ));
                return;
            };
            key_error.set(None);
            withdraw_draft.set(Some(VisitWithdrawDraft {
                job_id: job_for_actions.clone(),
                purpose: purpose_now,
                expected_version: job_version,
                link_id: link_id.clone(),
                reason: text.trim().to_owned(),
                key,
            }));
            withdraw_link.set(Some(link_id));
        })
    };
    let retry_files = Callback::new(move |_: ()| {
        let mut r = files;
        r.restart();
    });
    let retry_add = Callback::new(move |_: ()| {
        let mut r = add_write;
        r.restart();
    });
    let retry_bind = Callback::new(move |_: ()| {
        let mut r = bind_write;
        r.restart();
    });
    let retry_withdraw = Callback::new(move |_: ()| {
        let mut r = withdraw_write;
        r.restart();
    });
    let refresh_files = Callback::new(move |_: ()| {
        if purpose_locked {
            return;
        }
        add_draft.set(None);
        bind_draft.set(None);
        withdraw_draft.set(None);
        withdraw_link.set(None);
        withdraw_reason.set(String::new());
        picked.set(None);
        caption_text.set(String::new());
        key_error.set(None);
        let mut r = files;
        r.restart();
    });
    let refresh_job = Callback::new(move |_: ()| {
        if purpose_locked {
            return;
        }
        add_draft.set(None);
        bind_draft.set(None);
        withdraw_draft.set(None);
        withdraw_link.set(None);
        withdraw_reason.set(String::new());
        key_error.set(None);
        let mut r = files;
        r.restart();
        refresh.call(());
    });
    let purpose_change = Callback::new(move |value: String| {
        if purpose_locked {
            return;
        }
        purpose.set(visit_purpose_of(&value).unwrap_or(VisitPurpose::SitePhoto));
        picked.set(None);
        caption_text.set(String::new());
        withdraw_link.set(None);
        withdraw_reason.set(String::new());
        add_draft.set(None);
        bind_draft.set(None);
        withdraw_draft.set(None);
        key_error.set(None);
    });
    let dismiss_add = Callback::new(move |_: ()| {
        add_draft.set(None);
        key_error.set(None);
    });
    let dismiss_bind = Callback::new(move |_: ()| {
        bind_draft.set(None);
        key_error.set(None);
    });
    let dismiss_withdraw = Callback::new(move |_: ()| {
        withdraw_draft.set(None);
        key_error.set(None);
    });
    rsx! {
        if !hidden {
            section { class: "svc-card", aria_label: "Field visit files",
                h2 { class: "svc-h2", "Field visit files" }
                p { class: "svc-muted", "Files stay private and must pass a security scan before they can be bound to this visit." }
                div { class: "svc-field",
                    label { class: "svc-label", r#for: "svc-visit-purpose", "Document purpose" }
                    select {
                        id: "svc-visit-purpose",
                        class: "svc-input",
                        value: "{purpose_now.wire()}",
                        disabled: purpose_locked,
                        onchange: move |event| purpose_change.call(event.value()),
                        for item in VisitPurpose::ALL {
                            option { key: "{item.wire()}", value: "{item.wire()}", selected: item == purpose_now, "{item.label()}" }
                        }
                    }
                    p { class: "svc-muted", "{purpose_now.description()}" }
                }
                if waiting_files {
                    p { class: "svc-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_files)}
                }
                if !waiting_files && list_error.is_none() {
                    if let Some(set) = &current_set {
                        p { class: "svc-muted",
                            "{purpose_now.label()} · {set.state} · {set.active_links().len()} of {set.max_files} files"
                            if set.required_count > 0 {
                                " · {set.required_count} required"
                            }
                        }
                        if set.links.is_empty() {
                            p { class: "svc-muted", "No {purpose_now.label()} files yet." }
                        }
                        if !set.links.is_empty() {
                            ul { class: "svc-lines",
                                for link in set.links.clone() {
                                    li { key: "{link.id}",
                                        {visit_link_row(&link).title}
                                        " · {visit_link_row(&link).sub}"
                                        if let Some(caption) = &link.caption {
                                            if !caption.trim().is_empty() {
                                                div { class: "svc-muted", "{caption}" }
                                            }
                                        }
                                        if visit_file_download_ok(&link) && port.visit_download_available() {
                                            if let Some(href) = port.visit_file_href(&link.id, false) {
                                                VisitDownloadButton {
                                                    key: "{job_version}:{set.id}:{link.id}:{link.created_at}",
                                                    port: SvcPort(port.clone()),
                                                    link: link.clone(),
                                                    href: href,
                                                }
                                            }
                                        }
                                        if editable && link.link_state == "draft" && link.active() {
                                            if withdraw_link_now.as_deref() == Some(link.id.as_str()) {
                                                div { class: "svc-field",
                                                    label { class: "svc-label", r#for: "svc-withdraw-reason", "Reason" }
                                                    input {
                                                        id: "svc-withdraw-reason",
                                                        class: "svc-input",
                                                        value: "{withdraw_reason_now}",
                                                        disabled: saving_withdraw || locked_withdraw,
                                                        oninput: move |event| withdraw_reason.set(event.value()),
                                                    }
                                                    div { class: "svc-actions",
                                                        button {
                                                            class: "svc-btn svc-btn-ghost",
                                                            disabled: saving_withdraw || locked_withdraw || !visit_withdraw_ok(&withdraw_reason_now),
                                                            onclick: {
                                                                let link_id = link.id.clone();
                                                                move |_| submit_withdraw.call(link_id.clone())
                                                            },
                                                            if saving_withdraw { "Withdrawing…" } else { "Confirm withdrawal" }
                                                        }
                                                        button {
                                                            class: "svc-btn svc-btn-ghost",
                                                            disabled: saving_withdraw || locked_withdraw,
                                                            onclick: move |_| {
                                                                withdraw_link.set(None);
                                                                withdraw_reason.set(String::new());
                                                            },
                                                            "Cancel withdrawal"
                                                        }
                                                    }
                                                }
                                            } else {
                                                div { class: "svc-actions",
                                                    button {
                                                        class: "svc-btn svc-btn-ghost",
                                                        disabled: saving_withdraw || locked_withdraw,
                                                        onclick: {
                                                            let link_id = link.id.clone();
                                                            move |_| withdraw_link.set(Some(link_id.clone()))
                                                        },
                                                        "Withdraw file"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if set.state == "draft" && set.required_count > 0 && (current_ready as i64) < set.required_count {
                            p { class: "svc-muted", "This visit needs {set.required_count} ready {purpose_now.label()} file{current_required_suffix}. {current_ready} ready so far. Add files and wait for each security scan to pass before binding." }
                        } else if set.state == "draft" && !set.active_links().is_empty() && !set.bindable() {
                            p { class: "svc-muted", "Wait for every selected file to pass its security scan." }
                        }
                    } else {
                        p { class: "svc-muted", "No {purpose_now.label()} files yet." }
                    }
                    for set in history_sets.clone() {
                        p { class: "svc-muted", "{purpose_now.label()} · bound · {set.active_links().len()} attached" }
                    }
                }
                if let Some(message) = key_error_now.as_deref() {
                    p { class: "svc-error", role: "alert", "{message}" }
                }
                if saved_add.is_some() && !locked_add {
                    div { class: "svc-notice", role: "status",
                        p { class: "svc-notice-title", "Saved" }
                        p { class: "svc-muted", "File added. Refresh to reload visit files." }
                        div { class: "svc-actions",
                            button { class: "svc-btn svc-btn-ghost", disabled: purpose_locked, onclick: move |_| refresh_files.call(()), "Refresh visit files" }
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| dismiss_add.call(()), "Dismiss" }
                        }
                    }
                }
                if saved_bind.is_some() && !locked_bind {
                    div { class: "svc-notice", role: "status",
                        p { class: "svc-notice-title", "Saved" }
                        p { class: "svc-muted", "Files bound to this visit. Refresh the job to reload its new version." }
                        div { class: "svc-actions",
                            button { class: "svc-btn svc-btn-ghost", disabled: purpose_locked, onclick: move |_| refresh_job.call(()), "Refresh job" }
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| dismiss_bind.call(()), "Dismiss" }
                        }
                    }
                }
                if saved_withdraw.is_some() && !locked_withdraw {
                    div { class: "svc-notice", role: "status",
                        p { class: "svc-notice-title", "Saved" }
                        p { class: "svc-muted", "File withdrawn. Refresh to reload visit files." }
                        div { class: "svc-actions",
                            button { class: "svc-btn svc-btn-ghost", disabled: purpose_locked, onclick: move |_| refresh_files.call(()), "Refresh visit files" }
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| dismiss_withdraw.call(()), "Dismiss" }
                        }
                    }
                }
                if locked_add {
                    div { class: "svc-notice", role: "alert",
                        p { class: "svc-muted", "This file submission was saved but not confirmed. Retry the original submission or dismiss it." }
                        div { class: "svc-actions",
                            button { class: "svc-btn svc-btn-ghost", disabled: saving_add, onclick: move |_| retry_add.call(()), "Retry submitted file" }
                            button { class: "svc-btn svc-btn-ghost", disabled: saving_add, onclick: move |_| dismiss_add.call(()), "Dismiss" }
                        }
                    }
                } else if let Some(error) = &add_error {
                    if job_reload(error) {
                        div { class: "svc-load-error",
                            p { class: "svc-error", role: "alert", "{error_line(error)}" }
                            button { class: "svc-btn svc-btn-ghost", disabled: purpose_locked, onclick: move |_| refresh_job.call(()), "Refresh job" }
                        }
                    } else {
                        {fail_block(error, retry_add)}
                    }
                }
                if locked_bind {
                    div { class: "svc-notice", role: "alert",
                        p { class: "svc-muted", "This binding was saved but not confirmed. Retry the original submission or dismiss it." }
                        div { class: "svc-actions",
                            button { class: "svc-btn svc-btn-ghost", disabled: saving_bind, onclick: move |_| retry_bind.call(()), "Retry submitted binding" }
                            button { class: "svc-btn svc-btn-ghost", disabled: saving_bind, onclick: move |_| dismiss_bind.call(()), "Dismiss" }
                        }
                    }
                } else if let Some(error) = &bind_error {
                    if job_reload(error) {
                        div { class: "svc-load-error",
                            p { class: "svc-error", role: "alert", "{error_line(error)}" }
                            button { class: "svc-btn svc-btn-ghost", disabled: purpose_locked, onclick: move |_| refresh_job.call(()), "Refresh job" }
                        }
                    } else {
                        {fail_block(error, retry_bind)}
                    }
                }
                if locked_withdraw {
                    div { class: "svc-notice", role: "alert",
                        p { class: "svc-muted", "This withdrawal was saved but not confirmed. Retry the original submission or dismiss it." }
                        div { class: "svc-actions",
                            button { class: "svc-btn svc-btn-ghost", disabled: saving_withdraw, onclick: move |_| retry_withdraw.call(()), "Retry submitted withdrawal" }
                            button { class: "svc-btn svc-btn-ghost", disabled: saving_withdraw, onclick: move |_| dismiss_withdraw.call(()), "Dismiss" }
                        }
                    }
                } else if let Some(error) = &withdraw_error {
                    if job_reload(error) {
                        div { class: "svc-load-error",
                            p { class: "svc-error", role: "alert", "{error_line(error)}" }
                            button { class: "svc-btn svc-btn-ghost", disabled: purpose_locked, onclick: move |_| refresh_job.call(()), "Refresh job" }
                        }
                    } else {
                        {fail_block(error, retry_withdraw)}
                    }
                }
                if !editable {
                    p { class: "svc-muted", "You do not have access to change visit files in this workspace. You can still view the job." }
                } else if upload_available == Some(false) {
                    p { class: "svc-muted", "Adding visit files is not available in this workspace." }
                } else if upload_available.is_none() {
                    p { class: "svc-muted", "Loading…" }
                } else {
                    div { class: "svc-field",
                        label { class: "svc-label", r#for: "svc-visit-file", "Visit file" }
                        input {
                            id: "svc-visit-file",
                            class: "svc-input",
                            r#type: "file",
                            accept: if purpose_now.allows_pdf() { ".pdf,.jpg,.jpeg,.png,.webp,.heic,.heif" } else { ".jpg,.jpeg,.png,.webp,.heic,.heif" },
                            disabled: saving_add || locked_add,
                            onchange: move |event| {
                                if let Some(data) = event.files().into_iter().next() {
                                    picked.set(Some(data));
                                }
                            },
                        }
                        if let Some(name) = &picked_name {
                            p { class: "svc-muted", "{name}" }
                        }
                        if let Some(message) = &pick_error {
                            p { class: "svc-error", role: "alert", "{message}" }
                        }
                    }
                    div { class: "svc-field",
                        label { class: "svc-label", r#for: "svc-visit-caption", "Caption for the next file (optional)" }
                        input {
                            id: "svc-visit-caption",
                            class: "svc-input",
                            value: "{caption_now}",
                            disabled: saving_add || locked_add,
                            oninput: move |event| caption_text.set(event.value()),
                        }
                    }
                    div { class: "svc-actions",
                        button {
                            class: "svc-btn",
                            disabled: saving_add || locked_add || ready_file.is_none() || !visit_caption_ok(&caption_now),
                            onclick: move |_| submit_add.call(()),
                            if saving_add { "Adding…" } else { "Add file" }
                        }
                        if bindable_now {
                            button {
                                class: "svc-btn svc-btn-ghost",
                                disabled: saving_bind || locked_bind,
                                onclick: move |_| submit_bind.call(()),
                                if saving_bind { "Binding…" } else { "Bind files" }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub struct OpenHandlers {
    pub policy: Callback<String>,
    pub owner: Callback<String>,
    pub priority: Callback<String>,
    pub title: Callback<String>,
    pub issue: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_context: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn open_view(
    context: View<OpenContext>,
    policy_pick: &str,
    owner_pick: &str,
    priority_pick: &str,
    title: &str,
    issue: &str,
    saving: bool,
    locked: bool,
    saved: Option<&Exception>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: OpenHandlers,
) -> Element {
    let ready_ok = open_draft_ok(policy_pick, owner_pick, title, issue, priority_pick);
    rsx! {
        section { class: "svc-card", aria_label: "Open exception",
            h2 { class: "svc-h2", "Open exception" }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{exception_title(done)} · {done.status} · version {done.version}. Refresh to reload the job, or open the exception from the exceptions list." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match context {
                View::Wait => rsx! { p { class: "svc-muted", "Loading queue policies…" } },
                View::Fail(context_error) => fail_block(context_error, h.retry_context),
                View::Ready(ctx) => {
                    if !ctx.can_write {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "You do not have write access in this workspace, so an exception cannot be opened here. You can still view the job." }
                            }
                        }
                    } else if saved.is_some() {
                        rsx! { p { class: "svc-muted", "This exception has been opened. Refresh to reload the job, or open it from the exceptions list." } }
                    } else if ctx.policies.is_empty() {
                        rsx! { p { class: "svc-muted", "No published queue policy is available for field service orders in this workspace, so an exception cannot be opened here." } }
                    } else {
                        rsx! {
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-open-policy", "Queue policy" }
                                    select {
                                        id: "svc-open-policy",
                                        class: "svc-input",
                                        value: "{policy_pick}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.policy.call(event.value()),
                                        for policy in ctx.policies.clone() {
                                            option { key: "{policy.id}", value: "{policy.id}", "{join_bits(&[&policy.name, &policy.area])}" }
                                        }
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-open-owner", "Owner" }
                                    select {
                                        id: "svc-open-owner",
                                        class: "svc-input",
                                        value: "{owner_pick}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.owner.call(event.value()),
                                        option { value: "", "Choose person" }
                                        for person in ctx.people.clone() {
                                            option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                                        }
                                    }
                                }
                                if ctx.people.is_empty() {
                                    p { class: "svc-muted", "No eligible people are listed for this workspace." }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-open-priority", "Priority" }
                                    select {
                                        id: "svc-open-priority",
                                        class: "svc-input",
                                        value: "{priority_pick}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.priority.call(event.value()),
                                        for (value, label) in [("normal", "Normal"), ("high", "High"), ("critical", "Critical")] {
                                            option { key: "{value}", value: "{value}", "{label}" }
                                        }
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-open-title", "Title" }
                                    input {
                                        id: "svc-open-title",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "What needs attention?",
                                        value: "{title}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.title.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-open-issue", "Issue" }
                                    input {
                                        id: "svc-open-issue",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Describe the issue for the owner",
                                        value: "{issue}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.issue.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || !ready_ok,
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else if locked { "Try again" } else { "Open exception" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

fn source_line(source: &Value, key: &str) -> String {
    match scalar_of(source.get(key)) {
        Some(text) if !text.is_empty() => text,
        _ => "\u{2014}".to_owned(),
    }
}

fn support_detail(detail: &SupportDetail) -> Element {
    let case = &detail.support;
    rsx! {
        div {
            dl { class: "svc-fields",
                div { class: "svc-field", dt { "Title" } dd { "{support_title(case)}" } }
                div { class: "svc-field", dt { "Status" } dd { "{case.status}" } }
                div { class: "svc-field", dt { "Version" } dd { "{case.version}" } }
                div { class: "svc-field", dt { "Source" } dd { "{case.source_kind}" } }
            }
            p {
                class: "svc-muted",
                style: "white-space:pre-wrap;overflow-wrap:anywhere",
                "{case.issue}"
            }
            p { class: "svc-notice", "{support_managed_text(detail.managed_in_field_service)}" }
            {section("History", &detail.history, "No history recorded yet.")}
        }
    }
}

fn exception_detail(detail: &ExceptionDetail) -> Element {
    let exc = &detail.exception;
    let src_kind = source_line(&detail.source, "kind");
    let src_title = source_line(&detail.source, "title");
    let src_status = source_line(&detail.source, "status");
    let src_version = source_line(&detail.source, "version");
    let src_id = source_line(&detail.source, "id");
    let owner = detail
        .owner_id
        .as_deref()
        .filter(|value| !value.is_empty())
        .unwrap_or("\u{2014}");
    rsx! {
        div {
            dl { class: "svc-fields",
                div { class: "svc-field", dt { "Title" } dd { "{exception_title(exc)}" } }
                div { class: "svc-field", dt { "Issue" } dd { "{exc.issue}" } }
                div { class: "svc-field", dt { "Area" } dd { "{exc.area}" } }
                div { class: "svc-field", dt { "Status" } dd { "{exc.status}" } }
                div { class: "svc-field", dt { "Priority" } dd { "{exc.priority}" } }
                div { class: "svc-field", dt { "Source" } dd { "{exc.source_id}" } }
                div { class: "svc-field", dt { "Owner" } dd { "{owner}" } }
                div { class: "svc-field", dt { "Version" } dd { "{exc.version}" } }
                div { class: "svc-field", dt { "Write access" } dd { if detail.can_write { "Allowed" } else { "View only" } } }
                div { class: "svc-field", dt { "Review access" } dd { if detail.can_review { "Allowed" } else { "Not allowed" } } }
            }
            div { class: "svc-section",
                h3 { class: "svc-h3", "Source record" }
                dl { class: "svc-fields",
                    div { class: "svc-field", dt { "Type" } dd { "{src_kind}" } }
                    div { class: "svc-field", dt { "Title" } dd { "{src_title}" } }
                    div { class: "svc-field", dt { "Status" } dd { "{src_status}" } }
                    div { class: "svc-field", dt { "Version" } dd { "{src_version}" } }
                    div { class: "svc-field", dt { "Id" } dd { "{src_id}" } }
                }
            }
            {section("History", &detail.history, "No history recorded yet.")}
        }
    }
}

pub struct ExceptionHandlers {
    pub pick: Callback<ExceptionAction>,
    pub owner: Callback<String>,
    pub resolution: Callback<String>,
    pub priority: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn exception_action_view(
    shown: &Exception,
    can_write: bool,
    can_review: bool,
    actor_id: Option<&str>,
    owner_id: Option<&str>,
    roster: View<DispatchRoster>,
    owner: &str,
    resolution: &str,
    priority: &str,
    reason: &str,
    action: ExceptionAction,
    saving: bool,
    locked: bool,
    saved: Option<&Exception>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: ExceptionHandlers,
) -> Element {
    let actions = exception_actions_for(
        &shown.status,
        can_review,
        actor_id,
        owner_id,
        shown.resolved_by.as_deref(),
    );
    let state_count = ExceptionAction::ALL
        .iter()
        .filter(|act| act.allows(&shown.status))
        .count();
    let ready_ok = exception_draft_ok(action, owner, resolution, priority, reason);
    let people: Vec<Person> = match &roster {
        View::Ready(ready) => ready.people.clone(),
        _ => Vec::new(),
    };
    let roster_wait = matches!(&roster, View::Wait);
    let roster_error = match &roster {
        View::Fail(roster_err) => Some((*roster_err).clone()),
        _ => None,
    };
    let current_owner = owner_id.filter(|value| !value.is_empty());
    let owner_missing =
        current_owner.is_some_and(|cur| !people.iter().any(|person| person.id == cur));
    let owner_label = if action == ExceptionAction::Assign {
        "Owner"
    } else {
        "Escalation owner"
    };
    rsx! {
        section { class: "svc-card", aria_label: "Exception actions",
            h2 { class: "svc-h2", "Exception actions" }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · version {done.version}. Refresh to reload history and the source record." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh exception" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if !can_write {
                div { class: "svc-notice",
                    p { class: "svc-notice-title", "View only" }
                    p { class: "svc-muted", "You do not have write access in this workspace, so this exception cannot be updated here. You can still view it." }
                }
            } else if actions.is_empty() {
                if state_count > 0 {
                    p { class: "svc-muted", "Your selected role cannot perform the actions available for this exception. The assigned owner or an independent reviewer can." }
                } else {
                    p { class: "svc-muted", "No actions are available while this exception is {shown.status}." }
                }
            } else {
                div { class: "svc-chips", role: "group", aria_label: "Exception action",
                    for act in actions.clone() {
                        button {
                            key: "{act.wire()}",
                            class: if act == action { "svc-chip svc-chip-on" } else { "svc-chip" },
                            aria_pressed: if act == action { "true" } else { "false" },
                            disabled: saving || locked,
                            onclick: move |_| h.pick.call(act),
                            "{act.label()}"
                        }
                    }
                }
                if action.needs_owner() {
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-exc-owner", "{owner_label}" }
                            select {
                                id: "svc-exc-owner",
                                class: "svc-input",
                                value: "{owner}",
                                disabled: saving || locked,
                                onchange: move |event| h.owner.call(event.value()),
                                option { value: "", "Choose person" }
                                if owner_missing {
                                    option { value: "{current_owner.unwrap_or_default()}", "{current_owner.unwrap_or_default()} (current owner)" }
                                }
                                for person in people.clone() {
                                    option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                                }
                            }
                        }
                    }
                    if roster_wait {
                        p { class: "svc-muted", "Loading people…" }
                    }
                    if let Some(roster_err) = &roster_error {
                        {fail_block(roster_err, h.retry_roster)}
                    }
                    if !roster_wait && roster_error.is_none() && people.is_empty() && !owner_missing {
                        p { class: "svc-muted", "No eligible people are listed for this workspace." }
                    }
                }
                if action.needs_resolution() {
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-exc-resolution", "Resolution" }
                            input {
                                id: "svc-exc-resolution",
                                class: "svc-input",
                                r#type: "text",
                                placeholder: "How was this resolved?",
                                value: "{resolution}",
                                disabled: saving || locked,
                                oninput: move |event| h.resolution.call(event.value()),
                            }
                        }
                    }
                }
                if action.needs_priority() {
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-exc-priority", "Priority" }
                            select {
                                id: "svc-exc-priority",
                                class: "svc-input",
                                value: "{priority}",
                                disabled: saving || locked,
                                onchange: move |event| h.priority.call(event.value()),
                                for (value, label) in [("normal", "Normal"), ("high", "High"), ("critical", "Critical")] {
                                    option { key: "{value}", value: "{value}", "{label}" }
                                }
                            }
                        }
                    }
                }
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-exc-reason", "Reason" }
                        input {
                            id: "svc-exc-reason",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Why is this change being made?",
                            value: "{reason}",
                            disabled: saving || locked,
                            oninput: move |event| h.reason.call(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: saving || (!locked && !ready_ok),
                        onclick: move |_| h.submit.call(()),
                        if saving { "Saving…" } else if locked { "Try again" } else { "{action.label()}" }
                    }
                    if saving {
                        span { class: "svc-muted", role: "status", "Saving…" }
                    }
                }
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh exception" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
fn relation_detail(rel: &Relation) -> Element {
    rsx! {
        dl { class: "svc-fields",
            div { class: "svc-field", dt { "Source" } dd { "{rel.source_type} {rel.source_id}" } }
            div { class: "svc-field", dt { "Relation" } dd { "{rel.relation}" } }
            div { class: "svc-field", dt { "Target" } dd { "{rel.target_type} {rel.target_id}" } }
            div { class: "svc-field", dt { "Status" } dd { "{rel.status}" } }
            div { class: "svc-field", dt { "Version" } dd { "{rel.version}" } }
        }
    }
}

fn card_detail(card: &Card) -> Element {
    rsx! {
        dl { class: "svc-fields",
            div { class: "svc-field", dt { "Title" } dd { "{card.title}" } }
            div { class: "svc-field", dt { "Source" }
                dd {
                    if let Some(href) = card_source_href(card) {
                        a { href: "{href}", "{card.source_title}" }
                        " · {card.source_id}"
                    } else {
                        "{card.source_title} · {card.source_id}"
                    }
                }
            }
            div { class: "svc-field", dt { "Status" } dd { "{card.status}" } }
            div { class: "svc-field", dt { "Owner" } dd { "{card_owner_label(card)}" } }
            div { class: "svc-field", dt { "Due" } dd { "{stamp(&Some(card.due_at))}" } }
            div { class: "svc-field", dt { "Version" } dd { "{card.version}" } }
            if let Some(evidence) = &card.completion_evidence {
                div { class: "svc-field", dt { "Completion evidence" } dd { "{evidence}" } }
            }
        }
    }
}

fn inbox_detail(item: &InboxItem) -> Element {
    rsx! {
        dl { class: "svc-fields",
            div { class: "svc-field", dt { "Category" } dd { "{item.category}" } }
            div { class: "svc-field", dt { "Message" } dd { "{item.preview}" } }
            div { class: "svc-field", dt { "Source" } dd { "{item.source_type} {item.source_id}" } }
            div { class: "svc-field", dt { "Delivered" } dd { "{stamp_at(&Some(item.delivered_at))}" } }
            div { class: "svc-field", dt { "Read" } dd { "{stamp(&item.read_at)}" } }
            div { class: "svc-field", dt { "Archived" } dd { "{stamp(&item.archived_at)}" } }
            div { class: "svc-field", dt { "Link" }
                dd {
                    a { href: "{item.href}", "{item.href}" }
                }
            }
        }
    }
}

fn inbox_saved(receipt: &InboxReceipt, refresh: Callback<()>, dismiss: Callback<()>) -> Element {
    rsx! {
        div { class: "svc-notice", role: "status",
            p { class: "svc-notice-title", "Saved" }
            p { class: "svc-muted", "{receipt.id} · read {stamp(&receipt.read_at)} · archived {stamp(&receipt.archived_at)}. Refresh to reload the inbox." }
            div { class: "svc-actions",
                button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh inbox" }
                button { class: "svc-btn svc-btn-ghost", onclick: move |_| dismiss.call(()), "Dismiss" }
            }
        }
    }
}

fn collab_saved(receipt: &CollabReceipt, refresh: Callback<()>, dismiss: Callback<()>) -> Element {
    rsx! {
        div { class: "svc-notice", role: "status",
            p { class: "svc-notice-title", "Saved" }
            p { class: "svc-muted", "{receipt.id} · {receipt.status} · version {receipt.version}. Refresh to reload the collaboration list." }
            div { class: "svc-actions",
                button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh list" }
                button { class: "svc-btn svc-btn-ghost", onclick: move |_| dismiss.call(()), "Dismiss" }
            }
        }
    }
}

fn collab_error(error: Option<&ServiceError>, retry: Callback<()>, refresh: Callback<()>) -> Element {
    match error {
        None => rsx! {},
        Some(error) if job_reload(error) => rsx! {
            div { class: "svc-load-error",
                p { class: "svc-error", role: "alert", "{error_line(error)}" }
                button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh list" }
            }
        },
        Some(error) => fail_block(error, retry),
    }
}

fn collab_view_only(text: &str) -> Element {
    rsx! {
        div { class: "svc-notice",
            p { class: "svc-notice-title", "View only" }
            p { class: "svc-muted", "{text}" }
        }
    }
}

pub struct LinkHandlers {
    pub source_type: Callback<String>,
    pub source_id: Callback<String>,
    pub target_type: Callback<String>,
    pub target_id: Callback<String>,
    pub relation: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn link_view(
    can_write: bool,
    source_type: &str,
    source_id: &str,
    target_type: &str,
    target_id: &str,
    relation: &str,
    reason: &str,
    saving: bool,
    locked: bool,
    saved: Option<&CollabReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: LinkHandlers,
) -> Element {
    let ready_ok = link_draft_ok(source_type, source_id, target_type, target_id, relation, reason);
    rsx! {
        section { class: "svc-card", aria_label: "Link records",
            h2 { class: "svc-h2", "Link records" }
            if let Some(done) = saved {
                {collab_saved(done, h.refresh.clone(), h.dismiss.clone())}
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if !can_write {
                {collab_view_only("You do not have write access in this workspace, so records cannot be linked here. You can still view the collaboration list.")}
            } else if saved.is_some() {
                p { class: "svc-muted", "These records have been linked. Refresh to reload the collaboration list." }
            } else {
                p { class: "svc-muted", "Relations must include a Field Service order. Support sources keep their own access rules." }
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-link-source-type", "Source type" }
                        select {
                            id: "svc-link-source-type",
                            class: "svc-input",
                            value: "{source_type}",
                            disabled: saving || locked,
                            onchange: move |event| h.source_type.call(event.value()),
                            option { value: "field_service_order", "Field Service order" }
                            option { value: "support_ticket", "Support ticket" }
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-link-source-id", "Source id" }
                        input {
                            id: "svc-link-source-id",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Service order or ticket id",
                            value: "{source_id}",
                            disabled: saving || locked,
                            oninput: move |event| h.source_id.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-link-target-type", "Target type" }
                        select {
                            id: "svc-link-target-type",
                            class: "svc-input",
                            value: "{target_type}",
                            disabled: saving || locked,
                            onchange: move |event| h.target_type.call(event.value()),
                            option { value: "field_service_order", "Field Service order" }
                            option { value: "support_ticket", "Support ticket" }
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-link-target-id", "Target id" }
                        input {
                            id: "svc-link-target-id",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Service order or ticket id",
                            value: "{target_id}",
                            disabled: saving || locked,
                            oninput: move |event| h.target_id.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-link-relation", "Relation" }
                        select {
                            id: "svc-link-relation",
                            class: "svc-input",
                            value: "{relation}",
                            disabled: saving || locked,
                            onchange: move |event| h.relation.call(event.value()),
                            option { value: "related", "Related" }
                            option { value: "blocks", "Blocks" }
                            option { value: "depends_on", "Depends on" }
                            option { value: "duplicates", "Duplicates" }
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-link-reason", "Reason" }
                        input {
                            id: "svc-link-reason",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Why are these records linked?",
                            value: "{reason}",
                            disabled: saving || locked,
                            oninput: move |event| h.reason.call(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: saving || (!locked && !ready_ok),
                        onclick: move |_| h.submit.call(()),
                        if saving { "Saving…" } else if locked { "Try again" } else { "Create link" }
                    }
                    if saving {
                        span { class: "svc-muted", role: "status", "Saving…" }
                    }
                }
            }
            {collab_error(error, h.retry, h.refresh)}
        }
    }
}

pub struct UnlinkHandlers {
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

fn unlink_view(
    can_write: bool,
    reason: &str,
    saving: bool,
    locked: bool,
    saved: Option<&CollabReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: UnlinkHandlers,
) -> Element {
    let ready_ok = unlink_draft_ok(reason);
    rsx! {
        section { class: "svc-card", aria_label: "Remove link",
            h2 { class: "svc-h2", "Remove link" }
            if let Some(done) = saved {
                {collab_saved(done, h.refresh.clone(), h.dismiss.clone())}
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if !can_write {
                {collab_view_only("You do not have write access in this workspace, so this link cannot be removed here. You can still view the collaboration list.")}
            } else if saved.is_some() {
                p { class: "svc-muted", "This link has been removed. Refresh to reload the collaboration list." }
            } else {
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-unlink-reason", "Removal reason" }
                        input {
                            id: "svc-unlink-reason",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Why is this link being removed?",
                            value: "{reason}",
                            disabled: saving || locked,
                            oninput: move |event| h.reason.call(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: saving || (!locked && !ready_ok),
                        onclick: move |_| h.submit.call(()),
                        if saving { "Saving…" } else if locked { "Try again" } else { "Remove link" }
                    }
                    if saving {
                        span { class: "svc-muted", role: "status", "Saving…" }
                    }
                }
            }
            {collab_error(error, h.retry, h.refresh)}
        }
    }
}

pub struct NewCardHandlers {
    pub source_id: Callback<String>,
    pub title: Callback<String>,
    pub owner: Callback<String>,
    pub due: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn new_card_view(
    can_write: bool,
    people: &[Person],
    source_id: &str,
    title: &str,
    owner: &str,
    due: &str,
    reason: &str,
    saving: bool,
    locked: bool,
    saved: Option<&CollabReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: NewCardHandlers,
) -> Element {
    let ready_ok = new_card_draft_ok(source_id, title, owner, due, reason);
    rsx! {
        section { class: "svc-card", aria_label: "Create action card",
            h2 { class: "svc-h2", "Create action card" }
            if let Some(done) = saved {
                {collab_saved(done, h.refresh.clone(), h.dismiss.clone())}
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if !can_write {
                {collab_view_only("You do not have write access in this workspace, so action cards cannot be created here. You can still view the collaboration list.")}
            } else if saved.is_some() {
                p { class: "svc-muted", "This action card has been created. Refresh to reload the collaboration list." }
            } else if people.is_empty() {
                p { class: "svc-muted", "No eligible owners are listed for this workspace, so an action card cannot be created here." }
            } else {
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-card-source", "Service order id" }
                        input {
                            id: "svc-card-source",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Service order id",
                            value: "{source_id}",
                            disabled: saving || locked,
                            oninput: move |event| h.source_id.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-card-title", "Title" }
                        input {
                            id: "svc-card-title",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "What must be done?",
                            value: "{title}",
                            disabled: saving || locked,
                            oninput: move |event| h.title.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-card-owner", "Owner" }
                        select {
                            id: "svc-card-owner",
                            class: "svc-input",
                            value: "{owner}",
                            disabled: saving || locked,
                            onchange: move |event| h.owner.call(event.value()),
                            option { value: "", "Choose owner" }
                            for person in people.iter().cloned() {
                                option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                            }
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-card-due", "Due (UTC)" }
                        input {
                            id: "svc-card-due",
                            class: "svc-input",
                            r#type: "datetime-local",
                            value: "{due}",
                            disabled: saving || locked,
                            oninput: move |event| h.due.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-card-reason", "Reason" }
                        input {
                            id: "svc-card-reason",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Why is this action needed?",
                            value: "{reason}",
                            disabled: saving || locked,
                            oninput: move |event| h.reason.call(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: saving || (!locked && !ready_ok),
                        onclick: move |_| h.submit.call(()),
                        if saving { "Saving…" } else if locked { "Try again" } else { "Create action card" }
                    }
                    if saving {
                        span { class: "svc-muted", role: "status", "Saving…" }
                    }
                }
            }
            {collab_error(error, h.retry, h.refresh)}
        }
    }
}

pub struct CardHandlers {
    pub pick: Callback<CardAct>,
    pub owner: Callback<String>,
    pub due: Callback<String>,
    pub evidence: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn card_action_view(
    card: &Card,
    people: &[Person],
    can_write: bool,
    can_review: bool,
    action: CardAct,
    owner: &str,
    due: &str,
    evidence: &str,
    reason: &str,
    saving: bool,
    locked: bool,
    saved: Option<&CollabReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: CardHandlers,
) -> Element {
    let actions = card_actions(card, can_write, can_review);
    let ready_ok = card_draft_ok(action, owner, due, evidence, reason);
    rsx! {
        section { class: "svc-card", aria_label: "Action card",
            h2 { class: "svc-h2", "Action card" }
            if let Some(done) = saved {
                {collab_saved(done, h.refresh.clone(), h.dismiss.clone())}
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if !can_write {
                {collab_view_only("You do not have write access in this workspace, so this action card cannot be changed here. You can still view the collaboration list.")}
            } else if saved.is_some() {
                p { class: "svc-muted", "This action card has been updated. Refresh to reload the collaboration list." }
            } else if actions.is_empty() {
                p { class: "svc-muted", "No actions are available for this card. Completion needs an eligible owner, and reassignment or cancellation needs a reviewer." }
            } else {
                div { class: "svc-chips", role: "group", aria_label: "Card action",
                    for act in actions.clone() {
                        button {
                            key: "{act.wire()}",
                            class: if act == action { "svc-chip svc-chip-on" } else { "svc-chip" },
                            aria_pressed: if act == action { "true" } else { "false" },
                            disabled: saving || locked,
                            onclick: move |_| h.pick.call(act),
                            "{act.label()}"
                        }
                    }
                }
                if action.needs_owner() {
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-act-owner", "New owner" }
                            select {
                                id: "svc-act-owner",
                                class: "svc-input",
                                value: "{owner}",
                                disabled: saving || locked,
                                onchange: move |event| h.owner.call(event.value()),
                                option { value: "", "Choose owner" }
                                for person in people.iter().cloned() {
                                    option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                                }
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-act-due", "New due (UTC)" }
                            input {
                                id: "svc-act-due",
                                class: "svc-input",
                                r#type: "datetime-local",
                                value: "{due}",
                                disabled: saving || locked,
                                oninput: move |event| h.due.call(event.value()),
                            }
                        }
                    }
                }
                if action.needs_evidence() {
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-act-evidence", "Completion evidence" }
                            input {
                                id: "svc-act-evidence",
                                class: "svc-input",
                                r#type: "text",
                                placeholder: "What evidence shows this is done?",
                                value: "{evidence}",
                                disabled: saving || locked,
                                oninput: move |event| h.evidence.call(event.value()),
                            }
                        }
                    }
                }
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-act-reason", "Reason" }
                        input {
                            id: "svc-act-reason",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Why is this change being made?",
                            value: "{reason}",
                            disabled: saving || locked,
                            oninput: move |event| h.reason.call(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: saving || (!locked && !ready_ok),
                        onclick: move |_| h.submit.call(()),
                        if saving { "Saving…" } else if locked { "Try again" } else { "{action.label()} card" }
                    }
                    if saving {
                        span { class: "svc-muted", role: "status", "Saving…" }
                    }
                }
            }
            {collab_error(error, h.retry, h.refresh)}
        }
    }
}

#[derive(Clone)]
struct SvcPort(Arc<dyn ServicePort>);

impl PartialEq for SvcPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub fn scope_key(holding_slug: &str, port: &Arc<dyn ServicePort>) -> String {
    let ptr = Arc::as_ptr(port) as *const () as usize;
    format!("{holding_slug}\u{1f}{ptr:x}")
}

pub fn ServiceHome(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}home", scope_key(&holding_slug, &port));
    rsx! {
        ServiceHomeBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn ServiceHomeBodyView(port: SvcPort, holding_slug: String) -> Element {
    service_home_body(port.0, holding_slug)
}

fn service_home_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let jobs = use_resource(move || {
        let p = first.clone();
        async move { p.list_jobs().await }
    });
    let second = port.clone();
    let exceptions = use_resource(move || {
        let p = second.clone();
        async move { p.list_exceptions().await }
    });
    let got_jobs = jobs.read();
    let (job_value, job_caption) = tile(view((*got_jobs).as_ref()), |page: &JobPage| {
        page.items.len()
    });
    let got_exceptions = exceptions.read();
    let (exc_value, exc_caption) =
        tile(view((*got_exceptions).as_ref()), |page: &ExceptionPage| {
            page.items.len()
        });
    let (jobs_error, exceptions_error) =
        home_failed((*got_jobs).as_ref(), (*got_exceptions).as_ref());
    let queue = home_queue((*got_jobs).as_ref());
    let retry_jobs = Callback::new(move |_: ()| {
        let mut r = jobs;
        r.restart();
    });
    let retry_exceptions = Callback::new(move |_: ()| {
        let mut r = exceptions;
        r.restart();
    });
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Service home", &holding_slug)}
            section { class: "svc-tiles", aria_label: "Service summary",
                div { class: "svc-tile",
                    span { class: "svc-tile-label", "Jobs" }
                    span { class: "svc-tile-value", "{job_value}" }
                    span { class: "svc-tile-caption", "{job_caption}" }
                }
                div { class: "svc-tile",
                    span { class: "svc-tile-label", "Exceptions" }
                    span { class: "svc-tile-value", "{exc_value}" }
                    span { class: "svc-tile-caption", "{exc_caption}" }
                }
                div { class: "svc-tile",
                    span { class: "svc-tile-label", "Awaiting scheduling" }
                    span { class: "svc-tile-value", "{queue[0].0}" }
                    span { class: "svc-tile-caption", "{queue[0].1}" }
                }
                div { class: "svc-tile",
                    span { class: "svc-tile-label", "Ready to dispatch" }
                    span { class: "svc-tile-value", "{queue[1].0}" }
                    span { class: "svc-tile-caption", "{queue[1].1}" }
                }
                div { class: "svc-tile",
                    span { class: "svc-tile-label", "Dispatched" }
                    span { class: "svc-tile-value", "{queue[2].0}" }
                    span { class: "svc-tile-caption", "{queue[2].1}" }
                }
            }
            if let Some(error) = jobs_error {
                {fail_block(error, retry_jobs)}
            }
            if let Some(error) = exceptions_error {
                {fail_block(error, retry_exceptions)}
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "svc-empty",
            p { class: "svc-empty-title", "{title}" }
            p { class: "svc-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn JobList(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}jobs", scope_key(&holding_slug, &port));
    rsx! {
        JobListBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn JobListBodyView(port: SvcPort, holding_slug: String) -> Element {
    job_list_body(port.0, holding_slug)
}

fn job_list_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_jobs().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            let result = match want.as_deref() {
                Some(id) => p.get_job_detail(id).await,
                None => Ok(None),
            };
            fresh_or_none(selection_current(&want, &*picked.read()), result)
        }
    });
    let third = port.clone();
    let roster = use_resource(move || {
        let p = third.clone();
        async move { p.dispatch_roster().await }
    });
    let mut queue_pick = use_signal(|| "all".to_owned());
    let mut query = use_signal(String::new);
    let mut tech = use_signal(String::new);
    let mut at_text = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut action_pick = use_signal(|| DispatchAction::Schedule);
    let mut draft = use_signal(|| None::<VisitDraft>);
    let mut visit_key_error = use_signal(|| None::<String>);
    let mut labor_text = use_signal(String::new);
    let mut evidence_text = use_signal(String::new);
    let mut confirmation_text = use_signal(String::new);
    let mut complete_reason = use_signal(String::new);
    let mut complete_draft = use_signal(|| None::<CompleteDraft>);
    let mut complete_key_error = use_signal(|| None::<String>);
    let mut resume_reason = use_signal(String::new);
    let mut resume_draft = use_signal(|| None::<ResumeDraft>);
    let mut resume_key_error = use_signal(|| None::<String>);
    let mut visit_exception_reason = use_signal(String::new);
    let mut visit_exception_draft = use_signal(|| None::<VisitExceptionDraft>);
    let mut visit_exception_key_error = use_signal(|| None::<String>);
    let mut billing_reason = use_signal(String::new);
    let mut billing_draft = use_signal(|| None::<BillingReleaseDraft>);
    let mut billing_key_error = use_signal(|| None::<String>);
    let mut cancel_reason = use_signal(String::new);
    let mut cancel_draft = use_signal(|| None::<CancelDraft>);
    let mut cancel_key_error = use_signal(|| None::<String>);
    let mut spare_pick = use_signal(String::new);
    let mut quantity_text = use_signal(String::new);
    let mut expires_text = use_signal(String::new);
    let mut reserve_reason = use_signal(String::new);
    let mut reserve_draft = use_signal(|| None::<ReserveDraft>);
    let mut reserve_key_error = use_signal(|| None::<String>);
    let fifth = port.clone();
    let complete = use_resource(move || {
        let p = fifth.clone();
        async move {
            let current = complete_draft.read().clone();
            match current {
                Some(want) => p
                    .complete_visit(
                        &want.id,
                        want.expected_version,
                        want.labor_minutes,
                        &want.evidence,
                        &want.customer_confirmation,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let sixth = port.clone();
    let resume = use_resource(move || {
        let p = sixth.clone();
        async move {
            let current = resume_draft.read().clone();
            match current {
                Some(want) => p
                    .resume_visit(&want.id, want.expected_version, &want.reason, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let seventh = port.clone();
    let visit_exception = use_resource(move || {
        let p = seventh.clone();
        async move {
            let current = visit_exception_draft.read().clone();
            match current {
                Some(want) => p
                    .report_visit_exception(
                        &want.id,
                        want.expected_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let eighth = port.clone();
    let billing = use_resource(move || {
        let p = eighth.clone();
        async move {
            let current = billing_draft.read().clone();
            match current {
                Some(want) => p
                    .release_billing(&want.id, want.expected_version, &want.reason, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let twelfth = port.clone();
    let cancel = use_resource(move || {
        let p = twelfth.clone();
        async move {
            let current = cancel_draft.read().clone();
            match current {
                Some(want) => p
                    .cancel_visit(&want.id, want.expected_version, &want.reason, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let eleventh = port.clone();
    let reserve = use_resource(move || {
        let p = eleventh.clone();
        async move {
            let current = reserve_draft.read().clone();
            match current {
                Some(want) => p
                    .reserve_part(
                        &want.id,
                        want.expected_version,
                        &want.warehouse_id,
                        &want.product_id,
                        want.quantity_milli,
                        want.expires_at,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let fourth = port.clone();
    let visit = use_resource(move || {
        let p = fourth.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => p
                    .visit_action(
                        &want.id,
                        want.action,
                        want.expected_version,
                        want.technician_id.as_deref(),
                        want.scheduled_at,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error, total) = match view((*got).as_ref()) {
        View::Ready(page) => (
            filter_jobs(page, &queue_pick.read().clone(), &query.read().clone()),
            None,
            page.items.len(),
        ),
        View::Fail(error) => (Vec::new(), Some(error.clone()), 0),
        View::Wait => (Vec::new(), None, 0),
    };
    let waiting = (*got).is_none();
    let got_billing = billing.read();
    let saved_billing = match view((*got_billing).as_ref()) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let billing_error = match view((*got_billing).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let want = picked.read().clone();
    let got_record = record.read();
    let got_roster = roster.read();
    let got_visit = visit.read();
    let got_complete = complete.read();
    let detail_job = match view((*got_record).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.job.clone()),
        _ => None,
    };
    let saved_job = match view((*got_visit).as_ref()) {
        View::Ready(Some(job)) => Some(job.clone()),
        _ => None,
    };
    let visit_error = match view((*got_visit).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saved_complete = match view((*got_complete).as_ref()) {
        View::Ready(Some(job)) => Some(job.clone()),
        _ => None,
    };
    let complete_error = match view((*got_complete).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_resume = resume.read();
    let saved_resume = match view((*got_resume).as_ref()) {
        View::Ready(Some(job)) => Some(job.clone()),
        _ => None,
    };
    let resume_error = match view((*got_resume).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_visit_exception = visit_exception.read();
    let saved_visit_exception = match view((*got_visit_exception).as_ref()) {
        View::Ready(Some(job)) => Some(job.clone()),
        _ => None,
    };
    let visit_exception_error = match view((*got_visit_exception).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_cancel = cancel.read();
    let saved_cancel = match view((*got_cancel).as_ref()) {
        View::Ready(Some(job)) => Some(job.clone()),
        _ => None,
    };
    let cancel_error = match view((*got_cancel).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_reserve = reserve.read();
    let saved_reserve = match view((*got_reserve).as_ref()) {
        View::Ready(Some(reservation)) => Some(reservation.clone()),
        _ => None,
    };
    let reserve_error = match view((*got_reserve).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let (can_use_parts_now, spare_choices_now) = match view((*got_record).as_ref()) {
        View::Ready(Some(detail)) => (detail.can_use_parts, spare_choices(&detail.stock)),
        _ => (false, Vec::new()),
    };
    let (issue_choices_now, issue_lots_now) = match view((*got_record).as_ref()) {
        View::Ready(Some(detail)) => {
            (issue_choices(&detail.parts, &detail.stock), detail.lots.clone())
        }
        _ => (Vec::new(), Vec::new()),
    };
    let (issue_roster_wait, issue_roster_error, issue_roster_can_write) =
        match view((*got_roster).as_ref()) {
            View::Wait => (true, None, false),
            View::Fail(error) => (false, Some(error.clone()), false),
            View::Ready(roster) => (false, None, roster.can_write),
        };
    let shown_job = saved_cancel
        .clone()
        .or_else(|| saved_billing.as_ref().map(|receipt| receipt.job.clone()))
        .or_else(|| saved_resume.clone())
        .or_else(|| saved_visit_exception.clone())
        .or_else(|| saved_complete.clone())
        .or_else(|| saved_job.clone())
        .or_else(|| detail_job.clone());
    let saving = draft.read().is_some() && *visit.state().read() == UseResourceState::Pending;
    let saving_complete =
        complete_draft.read().is_some() && *complete.state().read() == UseResourceState::Pending;
    let saving_resume =
        resume_draft.read().is_some() && *resume.state().read() == UseResourceState::Pending;
    let saving_visit_exception = visit_exception_draft.read().is_some()
        && *visit_exception.state().read() == UseResourceState::Pending;
    let saving_billing =
        billing_draft.read().is_some() && *billing.state().read() == UseResourceState::Pending;
    let saving_cancel =
        cancel_draft.read().is_some() && *cancel.state().read() == UseResourceState::Pending;
    let saving_reserve =
        reserve_draft.read().is_some() && *reserve.state().read() == UseResourceState::Pending;
    let show_completion =
        shown_job.as_ref().is_some_and(completion_open) || saved_complete.is_some();
    let show_resume = shown_job.as_ref().is_some_and(resume_open) || saved_resume.is_some();
    let show_visit_exception =
        shown_job.as_ref().is_some_and(visit_exception_open) || saved_visit_exception.is_some();
    let show_billing_release =
        shown_job.as_ref().is_some_and(billing_release_open) || saved_billing.is_some();
    let show_cancel = shown_job.as_ref().is_some_and(cancel_open) || saved_cancel.is_some();
    let show_reserve = shown_job
        .as_ref()
        .is_some_and(|job| reserve_open(job, can_use_parts_now))
        || saved_reserve.is_some();
    let visit_key_error_now = visit_key_error.read().clone();
    let complete_key_error_now = complete_key_error.read().clone();
    let resume_key_error_now = resume_key_error.read().clone();
    let visit_exception_key_error_now = visit_exception_key_error.read().clone();
    let billing_key_error_now = billing_key_error.read().clone();
    let cancel_key_error_now = cancel_key_error.read().clone();
    let reserve_key_error_now = reserve_key_error.read().clone();
    let spare_now = spare_pick_of(&spare_choices_now, &spare_pick.read().clone());
    let quantity_now = quantity_text.read().clone();
    let expires_now = expires_text.read().clone();
    let reserve_reason_now = reserve_reason.read().clone();
    let labor_now = labor_text.read().clone();
    let evidence_now = evidence_text.read().clone();
    let confirmation_now = confirmation_text.read().clone();
    let complete_reason_now = complete_reason.read().clone();
    let resume_reason_now = resume_reason.read().clone();
    let visit_exception_reason_now = visit_exception_reason.read().clone();
    let billing_reason_now = billing_reason.read().clone();
    let cancel_reason_now = cancel_reason.read().clone();
    let cancel_replay_held_now = {
        let held = cancel_draft.read().clone();
        let job_id = shown_job
            .as_ref()
            .map(|job| job.id.clone())
            .unwrap_or_default();
        cancel_replay_held(held.as_ref(), &job_id, cancel_error.as_ref())
    };
    let visit_replay_held_now = {
        let held = draft.read().clone();
        let job_id = shown_job
            .as_ref()
            .map(|job| job.id.clone())
            .unwrap_or_default();
        visit_replay_held(held.as_ref(), &job_id, visit_error.as_ref())
    };
    let complete_replay_held_now = {
        let held = complete_draft.read().clone();
        let job_id = shown_job
            .as_ref()
            .map(|job| job.id.clone())
            .unwrap_or_default();
        complete_replay_held(held.as_ref(), &job_id, complete_error.as_ref())
    };
    let resume_replay_held_now = {
        let held = resume_draft.read().clone();
        let job_id = shown_job
            .as_ref()
            .map(|job| job.id.clone())
            .unwrap_or_default();
        resume_replay_held(held.as_ref(), &job_id, resume_error.as_ref())
    };
    let visit_exception_replay_held_now = {
        let held = visit_exception_draft.read().clone();
        let job_id = shown_job
            .as_ref()
            .map(|job| job.id.clone())
            .unwrap_or_default();
        visit_exception_replay_held(held.as_ref(), &job_id, visit_exception_error.as_ref())
    };
    let billing_release_replay_held_now = {
        let held = billing_draft.read().clone();
        let job_id = shown_job
            .as_ref()
            .map(|job| job.id.clone())
            .unwrap_or_default();
        billing_release_replay_held(held.as_ref(), &job_id, billing_error.as_ref())
    };
    let reserve_replay_held_now = {
        let held = reserve_draft.read().clone();
        let job_id = shown_job
            .as_ref()
            .map(|job| job.id.clone())
            .unwrap_or_default();
        reserve_replay_held(held.as_ref(), &job_id, reserve_error.as_ref())
    };
    let show_issue = shown_job
        .as_ref()
        .is_some_and(|job| issue_open(job, can_use_parts_now));
    let (open_n, scheduled_n, dispatched_n, other_n) = {
        let mut counts = (0_usize, 0_usize, 0_usize, 0_usize);
        if let View::Ready(page) = view((*got).as_ref()) {
            let (o, s, d) = queue_counts(page);
            counts = (o, s, d, page.items.len() - o - s - d);
        }
        counts
    };
    let queue_now = queue_pick.read().clone();
    let query_now = query.read().clone();
    let filtered = total > 0 && rows.len() != total;
    let row_list: Vec<Row> = rows.iter().map(job_row).collect();
    let tech_now = {
        let held = tech.read().clone();
        if held.trim().is_empty() {
            shown_job
                .as_ref()
                .map(|job| job.technician.clone())
                .unwrap_or_default()
        } else {
            held
        }
    };
    let at_now = {
        let held = at_text.read().clone();
        if held.trim().is_empty() {
            shown_job
                .as_ref()
                .map(|job| stamp_at(&job.scheduled_at))
                .unwrap_or_default()
        } else {
            held
        }
    };
    let action_now = {
        let held = action_pick.read().clone();
        let allowed = shown_job.as_ref().map(actions_for);
        match allowed {
            Some(list) if list.contains(&held) => held,
            Some(mut list) if !list.is_empty() => list.remove(0),
            _ => held,
        }
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_roster = Callback::new(move |_: ()| {
        let mut r = roster;
        r.restart();
    });
    let retry_visit = Callback::new(move |_: ()| {
        let mut r = visit;
        r.restart();
    });
    let keep_visit_on_refresh = {
        let held = draft.read().clone();
        work_order_draft_survives_reload(
            visit_error.as_ref(),
            held.as_ref().map(|held| held.id.as_str()),
            want.as_deref().unwrap_or_default(),
        )
    };
    let keep_resume_on_refresh = {
        let held = resume_draft.read().clone();
        work_order_draft_survives_reload(
            resume_error.as_ref(),
            held.as_ref().map(|held| held.id.as_str()),
            want.as_deref().unwrap_or_default(),
        )
    };
    let keep_visit_exception_on_refresh = {
        let held = visit_exception_draft.read().clone();
        work_order_draft_survives_reload(
            visit_exception_error.as_ref(),
            held.as_ref().map(|held| held.id.as_str()),
            want.as_deref().unwrap_or_default(),
        )
    };
    let keep_billing_on_refresh = {
        let held = billing_draft.read().clone();
        work_order_draft_survives_reload(
            billing_error.as_ref(),
            held.as_ref().map(|held| held.id.as_str()),
            want.as_deref().unwrap_or_default(),
        )
    };
    let keep_cancel_on_refresh = {
        let held = cancel_draft.read().clone();
        work_order_draft_survives_reload(
            cancel_error.as_ref(),
            held.as_ref().map(|held| held.id.as_str()),
            want.as_deref().unwrap_or_default(),
        )
    };
    let keep_reserve_on_refresh = {
        let held = reserve_draft.read().clone();
        work_order_draft_survives_reload(
            reserve_error.as_ref(),
            held.as_ref().map(|held| held.id.as_str()),
            want.as_deref().unwrap_or_default(),
        )
    };
    let keep_completion_on_refresh = {
        let held = complete_draft.read().clone();
        work_order_draft_survives_reload(
            complete_error.as_ref(),
            held.as_ref().map(|held| held.id.as_str()),
            want.as_deref().unwrap_or_default(),
        )
    };
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut l = list;
        l.restart();
        if !keep_visit_on_refresh {
            draft.set(None);
            tech.set(String::new());
            at_text.set(String::new());
            reason.set(String::new());
        }
        visit_key_error.set(None);
        if !keep_completion_on_refresh {
            labor_text.set(String::new());
            evidence_text.set(String::new());
            confirmation_text.set(String::new());
            complete_reason.set(String::new());
            complete_draft.set(None);
        }
        complete_key_error.set(None);
        if !keep_resume_on_refresh {
            resume_reason.set(String::new());
            resume_draft.set(None);
        }
        resume_key_error.set(None);
        if !keep_visit_exception_on_refresh {
            visit_exception_reason.set(String::new());
            visit_exception_draft.set(None);
        }
        visit_exception_key_error.set(None);
        if !keep_billing_on_refresh {
            billing_reason.set(String::new());
            billing_draft.set(None);
        }
        billing_key_error.set(None);
        if !keep_cancel_on_refresh {
            cancel_reason.set(String::new());
            cancel_draft.set(None);
        }
        cancel_key_error.set(None);
        if !keep_reserve_on_refresh {
            spare_pick.set(String::new());
            quantity_text.set(String::new());
            expires_text.set(String::new());
            reserve_reason.set(String::new());
            reserve_draft.set(None);
        }
        reserve_key_error.set(None);
    });
    let handlers = DispatchHandlers {
        pick: Callback::new(move |act: DispatchAction| action_pick.set(act)),
        tech: Callback::new(move |value: String| tech.set(value)),
        at: Callback::new(move |value: String| at_text.set(value)),
        reason: Callback::new(move |value: String| reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            let tech_for_submit = tech_now.clone();
            let at_for_submit = at_now.clone();
            let visit_for_submit = visit;
            let roster_can_write = match view((*got_roster).as_ref()) {
                View::Ready(roster) => roster.can_write,
                _ => false,
            };
            Callback::new(move |_: ()| {
                let held_now = draft.read().clone();
                let resource_now = (*visit_for_submit.read()).clone();
                let error_now = match &resource_now {
                    Some(Err(error)) => Some(error.clone()),
                    _ => None,
                };
                let job_id_now = job_for_submit
                    .as_ref()
                    .map(|job| job.id.clone())
                    .or_else(|| held_now.as_ref().map(|draft| draft.id.clone()))
                    .unwrap_or_default();
                match visit_submit_of(
                    held_now.as_ref(),
                    &job_id_now,
                    error_now.as_ref(),
                    visit_for_submit.pending(),
                ) {
                    VisitSubmit::Replay => {
                        visit_key_error.set(None);
                        let mut r = visit_for_submit;
                        r.restart();
                        return;
                    }
                    VisitSubmit::Pending => return,
                    VisitSubmit::Fresh => {}
                }
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if !roster_can_write || !job.can_work || !actions_for(&job).contains(&action_now) {
                    return;
                }
                let text = reason.read().clone();
                if !draft_ok(action_now, &tech_for_submit, &at_for_submit, &text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    visit_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                visit_key_error.set(None);
                draft.set(Some(VisitDraft {
                    id: job.id.clone(),
                    action: action_now,
                    expected_version: job.version,
                    technician_id: if action_now.needs_schedule() {
                        Some(tech_for_submit.trim().to_owned())
                    } else {
                        None
                    },
                    scheduled_at: if action_now.needs_schedule() {
                        epoch_at(&at_for_submit)
                    } else {
                        None
                    },
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_visit,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            draft.set(None);
            visit_key_error.set(None);
        }),
    };
    let retry_complete = Callback::new(move |_: ()| {
        let mut r = complete;
        r.restart();
    });
    let completion_handlers = CompletionHandlers {
        labor: Callback::new(move |value: String| labor_text.set(value)),
        evidence: Callback::new(move |value: String| evidence_text.set(value)),
        confirmation: Callback::new(move |value: String| confirmation_text.set(value)),
        reason: Callback::new(move |value: String| complete_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            let roster_can_write = match view((*got_roster).as_ref()) {
                View::Ready(roster) => roster.can_write,
                _ => false,
            };
            let complete_for_submit = complete;
            Callback::new(move |_: ()| {
                let held_now = complete_draft.read().clone();
                let resource_now = (*complete_for_submit.read()).clone();
                let error_now = match &resource_now {
                    Some(Err(error)) => Some(error.clone()),
                    _ => None,
                };
                let job_id_now = job_for_submit
                    .as_ref()
                    .map(|job| job.id.clone())
                    .or_else(|| held_now.as_ref().map(|draft| draft.id.clone()))
                    .unwrap_or_default();
                match complete_submit_of(
                    held_now.as_ref(),
                    &job_id_now,
                    error_now.as_ref(),
                    complete_for_submit.pending(),
                ) {
                    CompleteSubmit::Replay => {
                        complete_key_error.set(None);
                        let mut r = complete_for_submit;
                        r.restart();
                        return;
                    }
                    CompleteSubmit::Pending => return,
                    CompleteSubmit::Fresh => {}
                }
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if !roster_can_write || !job.can_work || !completion_open(&job) {
                    return;
                }
                let labor = labor_text.read().clone();
                let evidence = evidence_text.read().clone();
                let confirmation = confirmation_text.read().clone();
                let text = complete_reason.read().clone();
                if !completion_draft_ok(&labor, &evidence, &confirmation, &text) {
                    return;
                }
                let Some(minutes) = labor_minutes_of(&labor) else {
                    return;
                };
                let Some(key) = intent_key() else {
                    complete_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                complete_key_error.set(None);
                complete_draft.set(Some(CompleteDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    labor_minutes: minutes,
                    evidence: evidence.trim().to_owned(),
                    customer_confirmation: confirmation.trim().to_owned(),
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_complete,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            complete_draft.set(None);
            complete_key_error.set(None);
        }),
    };
    let retry_resume = Callback::new(move |_: ()| {
        let mut r = resume;
        r.restart();
    });
    let resume_handlers = ResumeHandlers {
        reason: Callback::new(move |value: String| resume_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            let roster_can_write = match view((*got_roster).as_ref()) {
                View::Ready(roster) => roster.can_write,
                _ => false,
            };
            let replay_for_submit = resume_replay_held_now;
            let resume_for_submit = resume;
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if resume_draft.read().is_some() && resume_for_submit.pending() {
                    return;
                }
                if !roster_can_write || !job.can_work || !resume_open(&job) || replay_for_submit {
                    return;
                }
                let text = resume_reason.read().clone();
                if !resume_draft_ok(&text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    resume_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                resume_key_error.set(None);
                resume_draft.set(Some(ResumeDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_resume,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            resume_draft.set(None);
            resume_key_error.set(None);
        }),
    };
    let retry_visit_exception = Callback::new(move |_: ()| {
        let mut r = visit_exception;
        r.restart();
    });
    let visit_exception_handlers = VisitExceptionHandlers {
        reason: Callback::new(move |value: String| visit_exception_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            let roster_can_write = match view((*got_roster).as_ref()) {
                View::Ready(roster) => roster.can_write,
                _ => false,
            };
            let replay_for_submit = visit_exception_replay_held_now;
            let visit_exception_for_submit = visit_exception;
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if visit_exception_draft.read().is_some() && visit_exception_for_submit.pending() {
                    return;
                }
                if !roster_can_write || !job.can_work || !visit_exception_open(&job) || replay_for_submit {
                    return;
                }
                let text = visit_exception_reason.read().clone();
                if !visit_exception_draft_ok(&text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    visit_exception_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                visit_exception_key_error.set(None);
                visit_exception_draft.set(Some(VisitExceptionDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_visit_exception,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            visit_exception_draft.set(None);
            visit_exception_key_error.set(None);
        }),
    };
    let retry_billing = Callback::new(move |_: ()| {
        let mut r = billing;
        r.restart();
    });
    let billing_handlers = BillingReleaseHandlers {
        reason: Callback::new(move |value: String| billing_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            let roster_can_write = match view((*got_roster).as_ref()) {
                View::Ready(roster) => roster.can_write,
                _ => false,
            };
            let replay_for_submit = billing_release_replay_held_now;
            let billing_for_submit = billing;
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if billing_draft.read().is_some() && billing_for_submit.pending() {
                    return;
                }
                if !roster_can_write || !billing_release_open(&job) || !job.can_release_billing || replay_for_submit {
                    return;
                }
                let text = billing_reason.read().clone();
                if !billing_release_draft_ok(&text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    billing_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                billing_key_error.set(None);
                billing_draft.set(Some(BillingReleaseDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_billing,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            billing_draft.set(None);
            billing_key_error.set(None);
        }),
    };
    let retry_cancel = Callback::new(move |_: ()| {
        let mut r = cancel;
        r.restart();
    });
    let cancel_handlers = CancelHandlers {
        reason: Callback::new(move |value: String| cancel_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            let replay_for_submit = cancel_replay_held_now;
            let cancel_for_submit = cancel;
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if cancel_draft.read().is_some() && cancel_for_submit.pending() {
                    return;
                }
                if !cancel_open(&job) || !job.can_work || replay_for_submit {
                    return;
                }
                let text = cancel_reason.read().clone();
                if !cancel_draft_ok(&text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    cancel_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                cancel_key_error.set(None);
                cancel_draft.set(Some(CancelDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_cancel,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            cancel_draft.set(None);
            cancel_key_error.set(None);
        }),
    };
    let retry_reserve = Callback::new(move |_: ()| {
        let mut r = reserve;
        r.restart();
    });
    let reserve_handlers = ReserveHandlers {
        spare: Callback::new(move |value: String| spare_pick.set(value)),
        quantity: Callback::new(move |value: String| quantity_text.set(value)),
        expires: Callback::new(move |value: String| expires_text.set(value)),
        reason: Callback::new(move |value: String| reserve_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            let choices_for_submit = spare_choices_now.clone();
            let spare_for_submit = spare_now.clone();
            let roster_can_write = match view((*got_roster).as_ref()) {
                View::Ready(roster) => roster.can_write,
                _ => false,
            };
            let replay_for_submit = reserve_replay_held_now;
            let reserve_for_submit = reserve;
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if reserve_draft.read().is_some() && reserve_for_submit.pending() {
                    return;
                }
                if !roster_can_write || !reserve_open(&job, can_use_parts_now) || replay_for_submit {
                    return;
                }
                let quantity = quantity_text.read().clone();
                let expires = expires_text.read().clone();
                let text = reserve_reason.read().clone();
                let choice = spare_choice_of(&choices_for_submit, &spare_for_submit)
                    .cloned()
                    .or_else(|| choices_for_submit.first().cloned());
                if !reserve_draft_ok(choice.as_ref(), &quantity, &expires, &text) {
                    return;
                }
                let Some(choice) = choice else {
                    return;
                };
                let Some(milli) = quantity_milli_of(&quantity) else {
                    return;
                };
                let Some(at) = epoch_at(&expires) else {
                    return;
                };
                let Some(key) = intent_key() else {
                    reserve_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                reserve_key_error.set(None);
                reserve_draft.set(Some(ReserveDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    warehouse_id: choice.warehouse_id.clone(),
                    product_id: choice.product_id.clone(),
                    quantity_milli: milli,
                    expires_at: at,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_reserve,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            reserve_draft.set(None);
            reserve_key_error.set(None);
        }),
    };
    let clear_filters = Callback::new(move |_: ()| {
        queue_pick.set("all".to_owned());
        query.set(String::new());
    });
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Jobs", &holding_slug)}
            {CustomerPreparationScreen(port.clone(), holding_slug.clone())}
            section { class: "svc-card", aria_label: "Jobs",
                h2 { class: "svc-h2", "Jobs" }
                if waiting {
                    p { class: "svc-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && total > 0 {
                    div { class: "svc-filters", role: "search",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-search", "Search jobs" }
                            input {
                                id: "svc-search",
                                class: "svc-input",
                                r#type: "search",
                                placeholder: "Issue, site, technician or status",
                                value: "{query_now}",
                                oninput: move |event| query.set(event.value()),
                                onkeydown: move |event| {
                                    if event.key() == Key::Named(NamedKey::Escape) {
                                        query.set(String::new());
                                    }
                                },
                            }
                        }
                        div { class: "svc-filter",
                            span { class: "svc-label", "Queue" }
                            div { class: "svc-chips", role: "group", aria_label: "Job queue",
                                for (value, label, count) in [("all", "All", total), ("open", "Open", open_n), ("scheduled", "Scheduled", scheduled_n), ("dispatched", "Dispatched", dispatched_n), ("other", "Other", other_n)] {
                                    button {
                                        key: "{value}",
                                        class: if queue_now == value { "svc-chip svc-chip-on" } else { "svc-chip" },
                                        aria_pressed: if queue_now == value { "true" } else { "false" },
                                        onclick: move |_| queue_pick.set(value.to_owned()),
                                        "{label} ({count})"
                                    }
                                }
                            }
                        }
                    }
                    p { class: "svc-muted svc-count", aria_live: "polite", "{rows.len()} of {total} jobs" }
                }
                if !waiting && list_error.is_none() && total == 0 {
                    div { class: "svc-empty",
                        p { class: "svc-empty-title", "No jobs yet" }
                        p { class: "svc-muted", "New jobs will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 && rows.is_empty() {
                    div { class: "svc-empty",
                        p { class: "svc-empty-title", "No jobs match your search" }
                        p { class: "svc-muted", "Try a different queue or search term." }
                        if filtered {
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| clear_filters.call(()), "Clear search" }
                        }
                    }
                }
                div { class: "svc-rows",
                    for row in row_list.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "svc-row svc-row-active" } else { "svc-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                picked.set(Some(row.id.clone()));
                                draft.set(None);
                                visit_key_error.set(None);
                                tech.set(String::new());
                                at_text.set(String::new());
                                reason.set(String::new());
                                labor_text.set(String::new());
                                evidence_text.set(String::new());
                                confirmation_text.set(String::new());
                                complete_reason.set(String::new());
                                complete_draft.set(None);
                                complete_key_error.set(None);
                                resume_reason.set(String::new());
                                resume_draft.set(None);
                                resume_key_error.set(None);
                                visit_exception_reason.set(String::new());
                                visit_exception_draft.set(None);
                                visit_exception_key_error.set(None);
                                billing_reason.set(String::new());
                                billing_draft.set(None);
                                billing_key_error.set(None);
                                cancel_reason.set(String::new());
                                cancel_draft.set(None);
                                cancel_key_error.set(None);
                                spare_pick.set(String::new());
                                quantity_text.set(String::new());
                                expires_text.set(String::new());
                                reserve_reason.set(String::new());
                                reserve_draft.set(None);
                                reserve_key_error.set(None);
                            },
                            span {
                                span { class: "svc-row-title", "{row.title}" }
                                span { class: "svc-row-sub", "{row.sub}" }
                            }
                            span { class: "svc-row-tag", "{row.tag}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "svc-card", aria_label: "Job record",
                    h2 { class: "svc-h2", "Job {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            div {
                                {job_detail(detail)}
                                if let Some(shown) = &shown_job {
                                    {dispatch_view(shown, view((*got_roster).as_ref()), &tech_now, &at_now, &reason.read().clone(), action_now, saving, visit_replay_held_now, saved_job.as_ref(), visit_error.as_ref(), visit_key_error_now.as_deref(), handlers)}
                                }
                                if show_completion {
                                    if let Some(shown) = &shown_job {
                                        {completion_view(shown, view((*got_roster).as_ref()), &labor_now, &evidence_now, &confirmation_now, &complete_reason_now, saving_complete, complete_replay_held_now, saved_complete.as_ref(), complete_error.as_ref(), complete_key_error_now.as_deref(), completion_handlers)}
                                    }
                                }
                                if show_visit_exception {
                                    if let Some(shown) = &shown_job {
                                        {visit_exception_view(shown, view((*got_roster).as_ref()), &visit_exception_reason_now, saving_visit_exception, visit_exception_replay_held_now, saved_visit_exception.as_ref(), visit_exception_error.as_ref(), visit_exception_key_error_now.as_deref(), visit_exception_handlers)}
                                    }
                                }
                                if show_resume {
                                    if let Some(shown) = &shown_job {
                                        {resume_view(shown, view((*got_roster).as_ref()), &resume_reason_now, saving_resume, resume_replay_held_now, saved_resume.as_ref(), resume_error.as_ref(), resume_key_error_now.as_deref(), resume_handlers)}
                                    }
                                }
                                if show_billing_release {
                                    if let Some(shown) = &shown_job {
                                        {billing_release_view(shown, view((*got_roster).as_ref()), &billing_reason_now, saving_billing, billing_release_replay_held_now, saved_billing.as_ref(), billing_error.as_ref(), billing_key_error_now.as_deref(), billing_handlers)}
                                    }
                                }
                                if show_cancel {
                                    if let Some(shown) = &shown_job {
                                        {cancel_view(shown, view((*got_roster).as_ref()), &cancel_reason_now, saving_cancel, cancel_replay_held_now, saved_cancel.as_ref(), cancel_error.as_ref(), cancel_key_error_now.as_deref(), cancel_handlers)}
                                    }
                                }
                                if show_reserve {
                                    if let Some(shown) = &shown_job {
                                        {reserve_view(shown, can_use_parts_now, &spare_choices_now, &spare_now, &quantity_now, &expires_now, &reserve_reason_now, view((*got_roster).as_ref()), saving_reserve, reserve_replay_held_now, saved_reserve.as_ref(), reserve_error.as_ref(), reserve_key_error_now.as_deref(), reserve_handlers)}
                                    }
                                }
                                if show_issue {
                                    if let Some(shown) = &shown_job {
                                        {IssuePanel(port.clone(), shown.clone(), can_use_parts_now, issue_choices_now.clone(), issue_lots_now.clone(), issue_roster_wait, issue_roster_error.clone(), issue_roster_can_write, retry_roster, refresh)}
                                    }
                                }
                            }
                        },
                        View::Ready(None) => not_found("Job not found"),
                    }
                }
            }
        }
    }
}

pub fn job_record_section_supported(section: &str) -> bool {
    section == "overview"
}

pub fn job_record_section_or_default(section: Option<&str>) -> Option<&'static str> {
    match section {
        None => Some("overview"),
        Some(value) if job_record_section_supported(value) => Some("overview"),
        Some(_) => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordLink {
    Job { id: String, section: &'static str },
    Exception(String),
}

fn link_id_ok(id: &str) -> bool {
    id.trim() == id
        && !id.is_empty()
        && id != "."
        && id != ".."
        && id.chars().count() <= 100
        && !id.contains('%')
        && !id.contains('\\')
        && !id.chars().any(|ch| ch.is_control() || ch.is_whitespace())
}

pub fn customer_timeline_href(slug: &str, customer_id: &str) -> Option<String> {
    let segment_ok = |value: &str| {
        link_id_ok(value) && !value.contains(['/', '?', '#', ':'])
    };
    if !segment_ok(slug) || !segment_ok(customer_id) {
        return None;
    }
    Some(format!(
        "/holdings/{slug}/customers-sales/customers/directory/{customer_id}/history"
    ))
}

pub fn record_link_of(href: &str, slug: &str) -> Option<RecordLink> {
    if slug.is_empty() {
        return None;
    }
    let path = href.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    if parts.first() != Some(&"holdings") || parts.get(1) != Some(&slug) {
        return None;
    }
    let recorded = parts.get(2) == Some(&"@record");
    let start = if recorded { 3 } else { 2 };
    let rest = &parts[start..];
    if rest.first() != Some(&"services") || rest.get(1) != Some(&"field-service") {
        return None;
    }
    let tail = &rest[2..];
    if tail.first() == Some(&"operations") {
        if recorded || tail.len() != 2 || !link_id_ok(tail[1]) {
            return None;
        }
        return Some(RecordLink::Exception(tail[1].to_owned()));
    }
    let (id, section) = match tail.len() {
        1 => (tail[0], None),
        2 => (tail[0], Some(tail[1])),
        _ => return None,
    };
    if id == "settings" || !link_id_ok(id) {
        return None;
    }
    let section = job_record_section_or_default(section)?;
    Some(RecordLink::Job {
        id: id.to_owned(),
        section,
    })
}

#[allow(non_snake_case)]
pub fn JobRecordSection(
    port: Arc<dyn ServicePort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    let scope = format!(
        "{}\u{1f}job-section\u{1f}{id}\u{1f}{section}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        JobRecordSectionBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug, id: id, section: section }
    }
}

#[component]
fn JobRecordSectionBodyView(
    port: SvcPort,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    job_record_section_body(port.0, holding_slug, id, section)
}

fn job_record_section_body(
    port: Arc<dyn ServicePort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if !job_record_section_supported(&section) {
        return rsx! {
            div { class: "svc-root",
                style { "{CSS}" }
                {head("Job", &holding_slug)}
                section { class: "svc-card", aria_label: "Job record",
                    {not_found("Job not found")}
                }
            }
        };
    }
    JobRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn JobRecord(port: Arc<dyn ServicePort>, holding_slug: String, id: String) -> Element {
    let scope = format!("{}\u{1f}job\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        JobRecordBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn JobRecordBodyView(port: SvcPort, holding_slug: String, id: String) -> Element {
    job_record_body(port.0, holding_slug, id)
}

fn job_record_body(port: Arc<dyn ServicePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_job_detail(&want).await }
    });
    let second = port.clone();
    let roster = use_resource(move || {
        let p = second.clone();
        async move { p.dispatch_roster().await }
    });
    let mut tech = use_signal(String::new);
    let mut at_text = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut action_pick = use_signal(|| DispatchAction::Schedule);
    let mut draft = use_signal(|| None::<VisitDraft>);
    let mut visit_key_error = use_signal(|| None::<String>);
    let mut labor_text = use_signal(String::new);
    let mut evidence_text = use_signal(String::new);
    let mut confirmation_text = use_signal(String::new);
    let mut complete_reason = use_signal(String::new);
    let mut complete_draft = use_signal(|| None::<CompleteDraft>);
    let mut complete_key_error = use_signal(|| None::<String>);
    let mut resume_reason = use_signal(String::new);
    let mut resume_draft = use_signal(|| None::<ResumeDraft>);
    let mut resume_key_error = use_signal(|| None::<String>);
    let mut visit_exception_reason = use_signal(String::new);
    let mut visit_exception_draft = use_signal(|| None::<VisitExceptionDraft>);
    let mut visit_exception_key_error = use_signal(|| None::<String>);
    let mut billing_reason = use_signal(String::new);
    let mut billing_draft = use_signal(|| None::<BillingReleaseDraft>);
    let mut billing_key_error = use_signal(|| None::<String>);
    let mut cancel_reason = use_signal(String::new);
    let mut cancel_draft = use_signal(|| None::<CancelDraft>);
    let mut cancel_key_error = use_signal(|| None::<String>);
    let mut spare_pick = use_signal(String::new);
    let mut quantity_text = use_signal(String::new);
    let mut expires_text = use_signal(String::new);
    let mut reserve_reason = use_signal(String::new);
    let mut reserve_draft = use_signal(|| None::<ReserveDraft>);
    let mut reserve_key_error = use_signal(|| None::<String>);
    let mut open_policy_pick = use_signal(String::new);
    let mut open_owner_pick = use_signal(String::new);
    let mut open_priority_pick = use_signal(|| "normal".to_owned());
    let mut open_title = use_signal(String::new);
    let mut open_issue = use_signal(String::new);
    let mut open_draft = use_signal(|| None::<OpenDraft>);
    let mut open_key_error = use_signal(|| None::<String>);
    let fifth = port.clone();
    let complete = use_resource(move || {
        let p = fifth.clone();
        async move {
            let current = complete_draft.read().clone();
            match current {
                Some(want) => p
                    .complete_visit(
                        &want.id,
                        want.expected_version,
                        want.labor_minutes,
                        &want.evidence,
                        &want.customer_confirmation,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let sixth = port.clone();
    let resume = use_resource(move || {
        let p = sixth.clone();
        async move {
            let current = resume_draft.read().clone();
            match current {
                Some(want) => p
                    .resume_visit(&want.id, want.expected_version, &want.reason, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let seventh = port.clone();
    let visit_exception = use_resource(move || {
        let p = seventh.clone();
        async move {
            let current = visit_exception_draft.read().clone();
            match current {
                Some(want) => p
                    .report_visit_exception(
                        &want.id,
                        want.expected_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let visit = use_resource(move || {
        let p = third.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => p
                    .visit_action(
                        &want.id,
                        want.action,
                        want.expected_version,
                        want.technician_id.as_deref(),
                        want.scheduled_at,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let tenth = port.clone();
    let billing = use_resource(move || {
        let p = tenth.clone();
        async move {
            let current = billing_draft.read().clone();
            match current {
                Some(want) => p
                    .release_billing(&want.id, want.expected_version, &want.reason, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let twelfth = port.clone();
    let cancel = use_resource(move || {
        let p = twelfth.clone();
        async move {
            let current = cancel_draft.read().clone();
            match current {
                Some(want) => p
                    .cancel_visit(&want.id, want.expected_version, &want.reason, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let eleventh = port.clone();
    let reserve = use_resource(move || {
        let p = eleventh.clone();
        async move {
            let current = reserve_draft.read().clone();
            match current {
                Some(want) => p
                    .reserve_part(
                        &want.id,
                        want.expected_version,
                        &want.warehouse_id,
                        &want.product_id,
                        want.quantity_milli,
                        want.expires_at,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let eighth = port.clone();
    let open_ctx = use_resource(move || {
        let p = eighth.clone();
        async move { p.open_context().await }
    });
    let ninth = port.clone();
    let opened = use_resource(move || {
        let p = ninth.clone();
        async move {
            let current = open_draft.read().clone();
            match current {
                Some(want) => p
                    .open_exception(
                        &want.job_id,
                        want.source_version,
                        &want.policy_id,
                        want.policy_version,
                        &want.title,
                        &want.issue,
                        &want.priority,
                        &want.owner_id,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got = record.read();
    let got_roster = roster.read();
    let got_visit = visit.read();
    let got_complete = complete.read();
    let got_billing = billing.read();
    let saved_billing = match view((*got_billing).as_ref()) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let billing_error = match view((*got_billing).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let detail_job = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.job.clone()),
        _ => None,
    };
    let saved_job = match view((*got_visit).as_ref()) {
        View::Ready(Some(job)) => Some(job.clone()),
        _ => None,
    };
    let visit_error = match view((*got_visit).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saved_complete = match view((*got_complete).as_ref()) {
        View::Ready(Some(job)) => Some(job.clone()),
        _ => None,
    };
    let complete_error = match view((*got_complete).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_resume = resume.read();
    let saved_resume = match view((*got_resume).as_ref()) {
        View::Ready(Some(job)) => Some(job.clone()),
        _ => None,
    };
    let resume_error = match view((*got_resume).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_visit_exception = visit_exception.read();
    let saved_visit_exception = match view((*got_visit_exception).as_ref()) {
        View::Ready(Some(job)) => Some(job.clone()),
        _ => None,
    };
    let visit_exception_error = match view((*got_visit_exception).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_cancel = cancel.read();
    let saved_cancel = match view((*got_cancel).as_ref()) {
        View::Ready(Some(job)) => Some(job.clone()),
        _ => None,
    };
    let cancel_error = match view((*got_cancel).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let shown_job = saved_cancel
        .clone()
        .or_else(|| saved_billing.as_ref().map(|receipt| receipt.job.clone()))
        .or_else(|| saved_resume.clone())
        .or_else(|| saved_visit_exception.clone())
        .or_else(|| saved_complete.clone())
        .or_else(|| saved_job.clone())
        .or_else(|| detail_job.clone());
    let saving = draft.read().is_some() && *visit.state().read() == UseResourceState::Pending;
    let saving_complete =
        complete_draft.read().is_some() && *complete.state().read() == UseResourceState::Pending;
    let saving_resume =
        resume_draft.read().is_some() && *resume.state().read() == UseResourceState::Pending;
    let saving_visit_exception = visit_exception_draft.read().is_some()
        && *visit_exception.state().read() == UseResourceState::Pending;
    let saving_billing =
        billing_draft.read().is_some() && *billing.state().read() == UseResourceState::Pending;
    let saving_cancel =
        cancel_draft.read().is_some() && *cancel.state().read() == UseResourceState::Pending;
    let got_reserve = reserve.read();
    let saved_reserve = match view((*got_reserve).as_ref()) {
        View::Ready(Some(reservation)) => Some(reservation.clone()),
        _ => None,
    };
    let reserve_error = match view((*got_reserve).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let (can_use_parts_now, spare_choices_now) = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => (detail.can_use_parts, spare_choices(&detail.stock)),
        _ => (false, Vec::new()),
    };
    let (issue_choices_now, issue_lots_now) = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => {
            (issue_choices(&detail.parts, &detail.stock), detail.lots.clone())
        }
        _ => (Vec::new(), Vec::new()),
    };
    let (issue_roster_wait, issue_roster_error, issue_roster_can_write) =
        match view((*got_roster).as_ref()) {
            View::Wait => (true, None, false),
            View::Fail(error) => (false, Some(error.clone()), false),
            View::Ready(roster) => (false, None, roster.can_write),
        };
    let saving_reserve =
        reserve_draft.read().is_some() && *reserve.state().read() == UseResourceState::Pending;
    let got_open_ctx = open_ctx.read();
    let got_opened = opened.read();
    let open_error = match view((*got_opened).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let open_draft_now = open_draft.read().clone();
    let open_replay_held_now =
        open_replay_held(open_draft_now.as_ref(), &id, open_error.as_ref());
    let saved_open = match view((*got_opened).as_ref()) {
        View::Ready(Some(exc))
            if open_draft_now.as_ref().is_some_and(|draft| {
                draft.job_id.as_str() == id.as_str() && open_receipt_matches(draft, exc)
            }) =>
        {
            Some(exc.clone())
        }
        _ => None,
    };
    let saving_open =
        open_draft.read().is_some() && *opened.state().read() == UseResourceState::Pending;
    let open_context_now = match view((*got_open_ctx).as_ref()) {
        View::Ready(ctx) => Some(ctx.clone()),
        _ => None,
    };
    let open_policy_now = {
        let held = open_policy_pick.read().clone();
        match &open_context_now {
            Some(ctx) if ctx.policies.iter().any(|p| p.id == held) => held,
            Some(ctx) => ctx
                .policies
                .first()
                .map(|policy| policy.id.clone())
                .unwrap_or_default(),
            None => held,
        }
    };
    let show_completion =
        shown_job.as_ref().is_some_and(completion_open) || saved_complete.is_some();
    let show_resume = shown_job.as_ref().is_some_and(resume_open) || saved_resume.is_some();
    let show_visit_exception =
        shown_job.as_ref().is_some_and(visit_exception_open) || saved_visit_exception.is_some();
    let show_billing_release =
        shown_job.as_ref().is_some_and(billing_release_open) || saved_billing.is_some();
    let show_cancel = shown_job.as_ref().is_some_and(cancel_open) || saved_cancel.is_some();
    let show_reserve = shown_job
        .as_ref()
        .is_some_and(|job| reserve_open(job, can_use_parts_now))
        || saved_reserve.is_some();
    let visit_key_error_now = visit_key_error.read().clone();
    let complete_key_error_now = complete_key_error.read().clone();
    let resume_key_error_now = resume_key_error.read().clone();
    let visit_exception_key_error_now = visit_exception_key_error.read().clone();
    let billing_key_error_now = billing_key_error.read().clone();
    let cancel_key_error_now = cancel_key_error.read().clone();
    let reserve_key_error_now = reserve_key_error.read().clone();
    let spare_now = spare_pick_of(&spare_choices_now, &spare_pick.read().clone());
    let quantity_now = quantity_text.read().clone();
    let expires_now = expires_text.read().clone();
    let reserve_reason_now = reserve_reason.read().clone();
    let labor_now = labor_text.read().clone();
    let evidence_now = evidence_text.read().clone();
    let confirmation_now = confirmation_text.read().clone();
    let complete_reason_now = complete_reason.read().clone();
    let resume_reason_now = resume_reason.read().clone();
    let visit_exception_reason_now = visit_exception_reason.read().clone();
    let billing_reason_now = billing_reason.read().clone();
    let cancel_reason_now = cancel_reason.read().clone();
    let cancel_replay_held_now = {
        let held = cancel_draft.read().clone();
        let job_id = shown_job
            .as_ref()
            .map(|job| job.id.clone())
            .unwrap_or_default();
        cancel_replay_held(held.as_ref(), &job_id, cancel_error.as_ref())
    };
    let visit_replay_held_now = {
        let held = draft.read().clone();
        let job_id = shown_job
            .as_ref()
            .map(|job| job.id.clone())
            .unwrap_or_default();
        visit_replay_held(held.as_ref(), &job_id, visit_error.as_ref())
    };
    let complete_replay_held_now = {
        let held = complete_draft.read().clone();
        let job_id = shown_job
            .as_ref()
            .map(|job| job.id.clone())
            .unwrap_or_default();
        complete_replay_held(held.as_ref(), &job_id, complete_error.as_ref())
    };
    let resume_replay_held_now = {
        let held = resume_draft.read().clone();
        let job_id = shown_job
            .as_ref()
            .map(|job| job.id.clone())
            .unwrap_or_default();
        resume_replay_held(held.as_ref(), &job_id, resume_error.as_ref())
    };
    let visit_exception_replay_held_now = {
        let held = visit_exception_draft.read().clone();
        let job_id = shown_job
            .as_ref()
            .map(|job| job.id.clone())
            .unwrap_or_default();
        visit_exception_replay_held(held.as_ref(), &job_id, visit_exception_error.as_ref())
    };
    let billing_release_replay_held_now = {
        let held = billing_draft.read().clone();
        let job_id = shown_job
            .as_ref()
            .map(|job| job.id.clone())
            .unwrap_or_default();
        billing_release_replay_held(held.as_ref(), &job_id, billing_error.as_ref())
    };
    let reserve_replay_held_now = {
        let held = reserve_draft.read().clone();
        let job_id = shown_job
            .as_ref()
            .map(|job| job.id.clone())
            .unwrap_or_default();
        reserve_replay_held(held.as_ref(), &job_id, reserve_error.as_ref())
    };
    let show_issue = shown_job
        .as_ref()
        .is_some_and(|job| issue_open(job, can_use_parts_now));
    let open_owner_now = open_owner_pick.read().clone();
    let open_priority_now = open_priority_pick.read().clone();
    let open_title_now = open_title.read().clone();
    let open_issue_now = open_issue.read().clone();
    let open_key_error_now = open_key_error.read().clone();
    let tech_now = {
        let held = tech.read().clone();
        if held.trim().is_empty() {
            shown_job
                .as_ref()
                .map(|job| job.technician.clone())
                .unwrap_or_default()
        } else {
            held
        }
    };
    let at_now = {
        let held = at_text.read().clone();
        if held.trim().is_empty() {
            shown_job
                .as_ref()
                .map(|job| stamp_at(&job.scheduled_at))
                .unwrap_or_default()
        } else {
            held
        }
    };
    let action_now = {
        let held = action_pick.read().clone();
        let allowed = shown_job.as_ref().map(actions_for);
        match allowed {
            Some(list) if list.contains(&held) => held,
            Some(mut list) if !list.is_empty() => list.remove(0),
            _ => held,
        }
    };
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_roster = Callback::new(move |_: ()| {
        let mut r = roster;
        r.restart();
    });
    let retry_visit = Callback::new(move |_: ()| {
        let mut r = visit;
        r.restart();
    });
    let keep_completion_on_refresh = {
        let held = complete_draft.read().clone();
        work_order_draft_survives_reload(
            complete_error.as_ref(),
            held.as_ref().map(|held| held.id.as_str()),
            &id,
        )
    };
    let keep_visit_on_refresh = {
        let held = draft.read().clone();
        work_order_draft_survives_reload(
            visit_error.as_ref(),
            held.as_ref().map(|held| held.id.as_str()),
            &id,
        )
    };
    let keep_resume_on_refresh = {
        let held = resume_draft.read().clone();
        work_order_draft_survives_reload(
            resume_error.as_ref(),
            held.as_ref().map(|held| held.id.as_str()),
            &id,
        )
    };
    let keep_visit_exception_on_refresh = {
        let held = visit_exception_draft.read().clone();
        work_order_draft_survives_reload(
            visit_exception_error.as_ref(),
            held.as_ref().map(|held| held.id.as_str()),
            &id,
        )
    };
    let keep_open_on_refresh = {
        let held = open_draft.read().clone();
        work_order_draft_survives_reload(
            open_error.as_ref(),
            held.as_ref().map(|held| held.job_id.as_str()),
            &id,
        )
    };
    let keep_billing_on_refresh = {
        let held = billing_draft.read().clone();
        work_order_draft_survives_reload(
            billing_error.as_ref(),
            held.as_ref().map(|held| held.id.as_str()),
            &id,
        )
    };
    let keep_cancel_on_refresh = {
        let held = cancel_draft.read().clone();
        work_order_draft_survives_reload(
            cancel_error.as_ref(),
            held.as_ref().map(|held| held.id.as_str()),
            &id,
        )
    };
    let keep_reserve_on_refresh = {
        let held = reserve_draft.read().clone();
        work_order_draft_survives_reload(
            reserve_error.as_ref(),
            held.as_ref().map(|held| held.id.as_str()),
            &id,
        )
    };
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        if !keep_visit_on_refresh {
            draft.set(None);
            tech.set(String::new());
            at_text.set(String::new());
            reason.set(String::new());
        }
        visit_key_error.set(None);
        if !keep_completion_on_refresh {
            labor_text.set(String::new());
            evidence_text.set(String::new());
            confirmation_text.set(String::new());
            complete_reason.set(String::new());
            complete_draft.set(None);
        }
        complete_key_error.set(None);
        if !keep_resume_on_refresh {
            resume_reason.set(String::new());
            resume_draft.set(None);
        }
        resume_key_error.set(None);
        if !keep_visit_exception_on_refresh {
            visit_exception_reason.set(String::new());
            visit_exception_draft.set(None);
        }
        visit_exception_key_error.set(None);
        if !keep_open_on_refresh {
            open_policy_pick.set(String::new());
            open_owner_pick.set(String::new());
            open_priority_pick.set("normal".to_owned());
            open_title.set(String::new());
            open_issue.set(String::new());
            open_draft.set(None);
        }
        open_key_error.set(None);
        if !keep_billing_on_refresh {
            billing_reason.set(String::new());
            billing_draft.set(None);
        }
        billing_key_error.set(None);
        if !keep_cancel_on_refresh {
            cancel_reason.set(String::new());
            cancel_draft.set(None);
        }
        cancel_key_error.set(None);
        if !keep_reserve_on_refresh {
            spare_pick.set(String::new());
            quantity_text.set(String::new());
            expires_text.set(String::new());
            reserve_reason.set(String::new());
            reserve_draft.set(None);
        }
        reserve_key_error.set(None);
        let mut oc = open_ctx;
        oc.restart();
    });
    let handlers = DispatchHandlers {
        pick: Callback::new(move |act: DispatchAction| action_pick.set(act)),
        tech: Callback::new(move |value: String| tech.set(value)),
        at: Callback::new(move |value: String| at_text.set(value)),
        reason: Callback::new(move |value: String| reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            let tech_for_submit = tech_now.clone();
            let at_for_submit = at_now.clone();
            let visit_for_submit = visit;
            let roster_can_write = match view((*got_roster).as_ref()) {
                View::Ready(roster) => roster.can_write,
                _ => false,
            };
            Callback::new(move |_: ()| {
                let held_now = draft.read().clone();
                let resource_now = (*visit_for_submit.read()).clone();
                let error_now = match &resource_now {
                    Some(Err(error)) => Some(error.clone()),
                    _ => None,
                };
                let job_id_now = job_for_submit
                    .as_ref()
                    .map(|job| job.id.clone())
                    .or_else(|| held_now.as_ref().map(|draft| draft.id.clone()))
                    .unwrap_or_default();
                match visit_submit_of(
                    held_now.as_ref(),
                    &job_id_now,
                    error_now.as_ref(),
                    visit_for_submit.pending(),
                ) {
                    VisitSubmit::Replay => {
                        visit_key_error.set(None);
                        let mut r = visit_for_submit;
                        r.restart();
                        return;
                    }
                    VisitSubmit::Pending => return,
                    VisitSubmit::Fresh => {}
                }
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if !roster_can_write || !job.can_work || !actions_for(&job).contains(&action_now) {
                    return;
                }
                let text = reason.read().clone();
                if !draft_ok(action_now, &tech_for_submit, &at_for_submit, &text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    visit_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                visit_key_error.set(None);
                draft.set(Some(VisitDraft {
                    id: job.id.clone(),
                    action: action_now,
                    expected_version: job.version,
                    technician_id: if action_now.needs_schedule() {
                        Some(tech_for_submit.trim().to_owned())
                    } else {
                        None
                    },
                    scheduled_at: if action_now.needs_schedule() {
                        epoch_at(&at_for_submit)
                    } else {
                        None
                    },
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_visit,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            draft.set(None);
            visit_key_error.set(None);
        }),
    };
    let retry_complete = Callback::new(move |_: ()| {
        let mut r = complete;
        r.restart();
    });
    let completion_handlers = CompletionHandlers {
        labor: Callback::new(move |value: String| labor_text.set(value)),
        evidence: Callback::new(move |value: String| evidence_text.set(value)),
        confirmation: Callback::new(move |value: String| confirmation_text.set(value)),
        reason: Callback::new(move |value: String| complete_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            let roster_can_write = match view((*got_roster).as_ref()) {
                View::Ready(roster) => roster.can_write,
                _ => false,
            };
            let complete_for_submit = complete;
            Callback::new(move |_: ()| {
                let held_now = complete_draft.read().clone();
                let resource_now = (*complete_for_submit.read()).clone();
                let error_now = match &resource_now {
                    Some(Err(error)) => Some(error.clone()),
                    _ => None,
                };
                let job_id_now = job_for_submit
                    .as_ref()
                    .map(|job| job.id.clone())
                    .or_else(|| held_now.as_ref().map(|draft| draft.id.clone()))
                    .unwrap_or_default();
                match complete_submit_of(
                    held_now.as_ref(),
                    &job_id_now,
                    error_now.as_ref(),
                    complete_for_submit.pending(),
                ) {
                    CompleteSubmit::Replay => {
                        complete_key_error.set(None);
                        let mut r = complete_for_submit;
                        r.restart();
                        return;
                    }
                    CompleteSubmit::Pending => return,
                    CompleteSubmit::Fresh => {}
                }
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if !roster_can_write || !job.can_work || !completion_open(&job) {
                    return;
                }
                let labor = labor_text.read().clone();
                let evidence = evidence_text.read().clone();
                let confirmation = confirmation_text.read().clone();
                let text = complete_reason.read().clone();
                if !completion_draft_ok(&labor, &evidence, &confirmation, &text) {
                    return;
                }
                let Some(minutes) = labor_minutes_of(&labor) else {
                    return;
                };
                let Some(key) = intent_key() else {
                    complete_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                complete_key_error.set(None);
                complete_draft.set(Some(CompleteDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    labor_minutes: minutes,
                    evidence: evidence.trim().to_owned(),
                    customer_confirmation: confirmation.trim().to_owned(),
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_complete,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            complete_draft.set(None);
            complete_key_error.set(None);
        }),
    };
    let retry_resume = Callback::new(move |_: ()| {
        let mut r = resume;
        r.restart();
    });
    let resume_handlers = ResumeHandlers {
        reason: Callback::new(move |value: String| resume_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            let roster_can_write = match view((*got_roster).as_ref()) {
                View::Ready(roster) => roster.can_write,
                _ => false,
            };
            let replay_for_submit = resume_replay_held_now;
            let resume_for_submit = resume;
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if resume_draft.read().is_some() && resume_for_submit.pending() {
                    return;
                }
                if !roster_can_write || !job.can_work || !resume_open(&job) || replay_for_submit {
                    return;
                }
                let text = resume_reason.read().clone();
                if !resume_draft_ok(&text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    resume_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                resume_key_error.set(None);
                resume_draft.set(Some(ResumeDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_resume,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            resume_draft.set(None);
            resume_key_error.set(None);
        }),
    };
    let retry_visit_exception = Callback::new(move |_: ()| {
        let mut r = visit_exception;
        r.restart();
    });
    let visit_exception_handlers = VisitExceptionHandlers {
        reason: Callback::new(move |value: String| visit_exception_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            let roster_can_write = match view((*got_roster).as_ref()) {
                View::Ready(roster) => roster.can_write,
                _ => false,
            };
            let replay_for_submit = visit_exception_replay_held_now;
            let visit_exception_for_submit = visit_exception;
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if visit_exception_draft.read().is_some() && visit_exception_for_submit.pending() {
                    return;
                }
                if !roster_can_write || !job.can_work || !visit_exception_open(&job) || replay_for_submit {
                    return;
                }
                let text = visit_exception_reason.read().clone();
                if !visit_exception_draft_ok(&text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    visit_exception_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                visit_exception_key_error.set(None);
                visit_exception_draft.set(Some(VisitExceptionDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_visit_exception,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            visit_exception_draft.set(None);
            visit_exception_key_error.set(None);
        }),
    };
    let retry_billing = Callback::new(move |_: ()| {
        let mut r = billing;
        r.restart();
    });
    let billing_handlers = BillingReleaseHandlers {
        reason: Callback::new(move |value: String| billing_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            let roster_can_write = match view((*got_roster).as_ref()) {
                View::Ready(roster) => roster.can_write,
                _ => false,
            };
            let replay_for_submit = billing_release_replay_held_now;
            let billing_for_submit = billing;
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if billing_draft.read().is_some() && billing_for_submit.pending() {
                    return;
                }
                if !roster_can_write || !billing_release_open(&job) || !job.can_release_billing || replay_for_submit {
                    return;
                }
                let text = billing_reason.read().clone();
                if !billing_release_draft_ok(&text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    billing_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                billing_key_error.set(None);
                billing_draft.set(Some(BillingReleaseDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_billing,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            billing_draft.set(None);
            billing_key_error.set(None);
        }),
    };
    let retry_cancel = Callback::new(move |_: ()| {
        let mut r = cancel;
        r.restart();
    });
    let cancel_handlers = CancelHandlers {
        reason: Callback::new(move |value: String| cancel_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            let replay_for_submit = cancel_replay_held_now;
            let cancel_for_submit = cancel;
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if cancel_draft.read().is_some() && cancel_for_submit.pending() {
                    return;
                }
                if !cancel_open(&job) || !job.can_work || replay_for_submit {
                    return;
                }
                let text = cancel_reason.read().clone();
                if !cancel_draft_ok(&text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    cancel_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                cancel_key_error.set(None);
                cancel_draft.set(Some(CancelDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_cancel,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            cancel_draft.set(None);
            cancel_key_error.set(None);
        }),
    };
    let retry_reserve = Callback::new(move |_: ()| {
        let mut r = reserve;
        r.restart();
    });
    let reserve_handlers = ReserveHandlers {
        spare: Callback::new(move |value: String| spare_pick.set(value)),
        quantity: Callback::new(move |value: String| quantity_text.set(value)),
        expires: Callback::new(move |value: String| expires_text.set(value)),
        reason: Callback::new(move |value: String| reserve_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            let choices_for_submit = spare_choices_now.clone();
            let spare_for_submit = spare_now.clone();
            let roster_can_write = match view((*got_roster).as_ref()) {
                View::Ready(roster) => roster.can_write,
                _ => false,
            };
            let replay_for_submit = reserve_replay_held_now;
            let reserve_for_submit = reserve;
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if reserve_draft.read().is_some() && reserve_for_submit.pending() {
                    return;
                }
                if !roster_can_write || !reserve_open(&job, can_use_parts_now) || replay_for_submit {
                    return;
                }
                let quantity = quantity_text.read().clone();
                let expires = expires_text.read().clone();
                let text = reserve_reason.read().clone();
                let choice = spare_choice_of(&choices_for_submit, &spare_for_submit)
                    .cloned()
                    .or_else(|| choices_for_submit.first().cloned());
                if !reserve_draft_ok(choice.as_ref(), &quantity, &expires, &text) {
                    return;
                }
                let Some(choice) = choice else {
                    return;
                };
                let Some(milli) = quantity_milli_of(&quantity) else {
                    return;
                };
                let Some(at) = epoch_at(&expires) else {
                    return;
                };
                let Some(key) = intent_key() else {
                    reserve_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                reserve_key_error.set(None);
                reserve_draft.set(Some(ReserveDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    warehouse_id: choice.warehouse_id.clone(),
                    product_id: choice.product_id.clone(),
                    quantity_milli: milli,
                    expires_at: at,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_reserve,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            reserve_draft.set(None);
            reserve_key_error.set(None);
        }),
    };
    let retry_open_ctx = Callback::new(move |_: ()| {
        let mut r = open_ctx;
        r.restart();
    });
    let retry_opened = Callback::new(move |_: ()| {
        let mut r = opened;
        r.restart();
    });
    let open_handlers = OpenHandlers {
        policy: Callback::new(move |value: String| open_policy_pick.set(value)),
        owner: Callback::new(move |value: String| open_owner_pick.set(value)),
        priority: Callback::new(move |value: String| open_priority_pick.set(value)),
        title: Callback::new(move |value: String| open_title.set(value)),
        issue: Callback::new(move |value: String| open_issue.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            let policy_for_submit = open_policy_now.clone();
            let ctx_for_submit = open_context_now.clone();
            let replay_for_submit = open_replay_held_now;
            let opened_for_submit = opened;
            Callback::new(move |_: ()| {
                if open_draft.read().is_some() && opened_for_submit.pending() {
                    return;
                }
                if replay_for_submit {
                    open_key_error.set(None);
                    let mut r = opened_for_submit;
                    r.restart();
                    return;
                }
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                let Some(ctx) = ctx_for_submit.clone() else {
                    return;
                };
                let Some(policy) = ctx.policies.iter().find(|p| p.id == policy_for_submit) else {
                    return;
                };
                let owner = open_owner_pick.read().clone();
                let priority = open_priority_pick.read().clone();
                let title = open_title.read().clone();
                let issue = open_issue.read().clone();
                if !open_draft_ok(&policy.id, &owner, &title, &issue, &priority) {
                    return;
                }
                let Some(key) = intent_key() else {
                    open_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                open_key_error.set(None);
                open_draft.set(Some(OpenDraft {
                    job_id: job.id.clone(),
                    source_version: job.version,
                    policy_id: policy.id.clone(),
                    policy_version: policy.version,
                    title: title.trim().to_owned(),
                    issue: issue.trim().to_owned(),
                    priority: priority.trim().to_owned(),
                    owner_id: owner.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_opened,
        retry_context: retry_open_ctx,
        dismiss: Callback::new(move |_: ()| {
            open_draft.set(None);
            open_key_error.set(None);
        }),
    };
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Job", &holding_slug)}
            section { class: "svc-card", aria_label: "Job record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        div {
                            {job_detail(detail)}
                            if let Some(shown) = &shown_job {
                                {VisitFilesPanel(port.clone(), shown.clone(), detail.can_edit_visit_files, refresh)}
                            }
                            if let Some(shown) = &shown_job {
                                {dispatch_view(shown, view((*got_roster).as_ref()), &tech_now, &at_now, &reason.read().clone(), action_now, saving, visit_replay_held_now, saved_job.as_ref(), visit_error.as_ref(), visit_key_error_now.as_deref(), handlers)}
                            }
                            if show_completion {
                                if let Some(shown) = &shown_job {
                                    {completion_view(shown, view((*got_roster).as_ref()), &labor_now, &evidence_now, &confirmation_now, &complete_reason_now, saving_complete, complete_replay_held_now, saved_complete.as_ref(), complete_error.as_ref(), complete_key_error_now.as_deref(), completion_handlers)}
                                }
                            }
                            if show_visit_exception {
                                if let Some(shown) = &shown_job {
                                    {visit_exception_view(shown, view((*got_roster).as_ref()), &visit_exception_reason_now, saving_visit_exception, visit_exception_replay_held_now, saved_visit_exception.as_ref(), visit_exception_error.as_ref(), visit_exception_key_error_now.as_deref(), visit_exception_handlers)}
                                }
                            }
                            if show_resume {
                                if let Some(shown) = &shown_job {
                                    {resume_view(shown, view((*got_roster).as_ref()), &resume_reason_now, saving_resume, resume_replay_held_now, saved_resume.as_ref(), resume_error.as_ref(), resume_key_error_now.as_deref(), resume_handlers)}
                                }
                            }
                            if show_billing_release {
                                if let Some(shown) = &shown_job {
                                    {billing_release_view(shown, view((*got_roster).as_ref()), &billing_reason_now, saving_billing, billing_release_replay_held_now, saved_billing.as_ref(), billing_error.as_ref(), billing_key_error_now.as_deref(), billing_handlers)}
                                }
                            }
                            if show_cancel {
                                if let Some(shown) = &shown_job {
                                    {cancel_view(shown, view((*got_roster).as_ref()), &cancel_reason_now, saving_cancel, cancel_replay_held_now, saved_cancel.as_ref(), cancel_error.as_ref(), cancel_key_error_now.as_deref(), cancel_handlers)}
                                }
                            }
                            if show_reserve {
                                if let Some(shown) = &shown_job {
                                    {reserve_view(shown, can_use_parts_now, &spare_choices_now, &spare_now, &quantity_now, &expires_now, &reserve_reason_now, view((*got_roster).as_ref()), saving_reserve, reserve_replay_held_now, saved_reserve.as_ref(), reserve_error.as_ref(), reserve_key_error_now.as_deref(), reserve_handlers)}
                                }
                            }
                            if show_issue {
                                if let Some(shown) = &shown_job {
                                    {IssuePanel(port.clone(), shown.clone(), can_use_parts_now, issue_choices_now.clone(), issue_lots_now.clone(), issue_roster_wait, issue_roster_error.clone(), issue_roster_can_write, retry_roster, refresh)}
                                }
                            }
                            {open_view(view((*got_open_ctx).as_ref()), &open_policy_now, &open_owner_now, &open_priority_now, &open_title_now, &open_issue_now, saving_open, open_replay_held_now, saved_open.as_ref(), open_error.as_ref(), open_key_error_now.as_deref(), open_handlers)}
                        }
                    },
                    View::Ready(None) => not_found("Job not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ExceptionList(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}exceptions", scope_key(&holding_slug, &port));
    rsx! {
        ExceptionListBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn ExceptionListBodyView(port: SvcPort, holding_slug: String) -> Element {
    exception_list_body(port.0, holding_slug)
}

fn exception_list_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_exceptions().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            let result = match want.as_deref() {
                Some(id) => p.get_exception_detail(id).await,
                None => Ok(None),
            };
            fresh_or_none(selection_current(&want, &*picked.read()), result)
        }
    });
    let third = port.clone();
    let roster = use_resource(move || {
        let p = third.clone();
        async move { p.dispatch_roster().await }
    });
    let mut owner_pick = use_signal(String::new);
    let mut resolution = use_signal(String::new);
    let mut priority_pick = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut action_pick = use_signal(|| ExceptionAction::Acknowledge);
    let mut draft = use_signal(|| None::<ExceptionDraft>);
    let mut exc_key_error = use_signal(|| None::<String>);
    let fourth = port.clone();
    let excact = use_resource(move || {
        let p = fourth.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => p
                    .exception_action(
                        &want.id,
                        want.action,
                        want.expected_version,
                        want.owner_id.as_deref(),
                        want.resolution.as_deref(),
                        want.priority.as_deref(),
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error, summary_line) = match view((*got).as_ref()) {
        View::Ready(page) => (
            exception_rows(page),
            None,
            Some(exception_summary_line(page)),
        ),
        View::Fail(error) => (Vec::new(), Some(error.clone()), None),
        View::Wait => (Vec::new(), None, None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let got_roster = roster.read();
    let got_act = excact.read();
    let detail_exc = match view((*got_record).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.exception.clone()),
        _ => None,
    };
    let detail_review = match view((*got_record).as_ref()) {
        View::Ready(Some(detail)) => detail.can_review,
        _ => false,
    };
    let detail_actor = match view((*got_record).as_ref()) {
        View::Ready(Some(detail)) => detail.actor_id.clone(),
        _ => None,
    };
    let detail_owner = match view((*got_record).as_ref()) {
        View::Ready(Some(detail)) => detail.owner_id.clone(),
        _ => None,
    };
    let saved_exc = match view((*got_act).as_ref()) {
        View::Ready(Some(exc)) => Some(exc.clone()),
        _ => None,
    };
    let action_error = match view((*got_act).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let shown_exc = saved_exc.clone().or_else(|| detail_exc.clone());
    let saving = draft.read().is_some() && *excact.state().read() == UseResourceState::Pending;
    let owner_now = owner_pick.read().clone();
    let priority_now = {
        let held = priority_pick.read().clone();
        if held.trim().is_empty() {
            shown_exc
                .as_ref()
                .map(|exc| {
                    if matches!(exc.priority.as_str(), "normal" | "high" | "critical") {
                        exc.priority.clone()
                    } else {
                        "normal".to_owned()
                    }
                })
                .unwrap_or_else(|| "normal".to_owned())
        } else {
            held
        }
    };
    let action_now = {
        let held = action_pick.read().clone();
        let allowed = shown_exc
            .as_ref()
            .map(|exc| {
                exception_actions_for(
                    &exc.status,
                    detail_review,
                    detail_actor.as_deref(),
                    detail_owner.as_deref(),
                    exc.resolved_by.as_deref(),
                )
            });
        match allowed {
            Some(list) if list.contains(&held) => held,
            Some(mut list) if !list.is_empty() => list.remove(0),
            _ => held,
        }
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_roster = Callback::new(move |_: ()| {
        let mut r = roster;
        r.restart();
    });
    let retry_act = Callback::new(move |_: ()| {
        let mut r = excact;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut l = list;
        l.restart();
        draft.set(None);
        exc_key_error.set(None);
        owner_pick.set(String::new());
        resolution.set(String::new());
        priority_pick.set(String::new());
        reason.set(String::new());
    });
    let exc_key_error_now = exc_key_error.read().clone();
    let handlers = ExceptionHandlers {
        pick: Callback::new(move |act: ExceptionAction| action_pick.set(act)),
        owner: Callback::new(move |value: String| owner_pick.set(value)),
        resolution: Callback::new(move |value: String| resolution.set(value)),
        priority: Callback::new(move |value: String| priority_pick.set(value)),
        reason: Callback::new(move |value: String| reason.set(value)),
        submit: {
            let exc_for_submit = shown_exc.clone();
            let owner_for_submit = owner_now.clone();
            let priority_for_submit = priority_now.clone();
            let review_for_submit = detail_review;
            let actor_for_submit = detail_actor.clone();
            let owner_id_for_submit = detail_owner.clone();
            let write_for_submit = match view((*got_record).as_ref()) {
                View::Ready(Some(detail)) => detail.can_write,
                _ => false,
            };
            let replay_for_submit = {
                let held = draft.read().clone();
                let shown_id = exc_for_submit
                    .as_ref()
                    .map(|exc| exc.id.clone())
                    .unwrap_or_default();
                exception_replay_held(held.as_ref(), &shown_id, action_error.as_ref())
            };
            let saved_for_submit = excact;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    exc_key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                if draft.read().is_some() && saved_for_submit.pending() {
                    return;
                }
                let Some(exc) = exc_for_submit.clone() else {
                    return;
                };
                if !write_for_submit
                    || !exception_actions_for(
                        &exc.status,
                        review_for_submit,
                        actor_for_submit.as_deref(),
                        owner_id_for_submit.as_deref(),
                        exc.resolved_by.as_deref(),
                    )
                    .contains(&action_now)
                {
                    return;
                }
                let text = reason.read().clone();
                let res_text = resolution.read().clone();
                if !exception_draft_ok(
                    action_now,
                    &owner_for_submit,
                    &res_text,
                    &priority_for_submit,
                    &text,
                ) {
                    return;
                }
                let Some(key) = intent_key() else {
                    exc_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                exc_key_error.set(None);
                draft.set(Some(ExceptionDraft {
                    id: exc.id.clone(),
                    action: action_now,
                    expected_version: exc.version,
                    owner_id: if action_now.needs_owner() {
                        Some(owner_for_submit.trim().to_owned())
                    } else {
                        None
                    },
                    resolution: if action_now.needs_resolution() {
                        Some(res_text.trim().to_owned())
                    } else {
                        None
                    },
                    priority: if action_now.needs_priority() {
                        Some(priority_for_submit.clone())
                    } else {
                        None
                    },
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_act,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            draft.set(None);
            exc_key_error.set(None);
        }),
    };
    let exc_locked_now = {
        let held = draft.read().clone();
        let shown_id = shown_exc
            .as_ref()
            .map(|exc| exc.id.clone())
            .unwrap_or_default();
        exception_replay_held(held.as_ref(), &shown_id, action_error.as_ref())
    };
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Exceptions", &holding_slug)}
            section { class: "svc-card", aria_label: "Exceptions",
                h2 { class: "svc-h2", "Exceptions" }
                if let Some(line) = &summary_line {
                    p { class: "svc-muted", "{line}" }
                }
                if waiting {
                    p { class: "svc-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "svc-empty",
                        p { class: "svc-empty-title", "No exceptions yet" }
                        p { class: "svc-muted", "New exceptions will appear here as soon as they arrive." }
                    }
                }
                div { class: "svc-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "svc-row svc-row-active" } else { "svc-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                picked.set(Some(row.id.clone()));
                                draft.set(None);
                                exc_key_error.set(None);
                                owner_pick.set(String::new());
                                resolution.set(String::new());
                                priority_pick.set(String::new());
                                reason.set(String::new());
                            },
                            span {
                                span { class: "svc-row-title", "{row.title}" }
                                span { class: "svc-row-sub", "{row.sub}" }
                            }
                            span { class: "svc-row-tag", "{row.tag}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "svc-card", aria_label: "Exception record",
                    h2 { class: "svc-h2", "Exception {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            div {
                                {exception_detail(detail)}
                                if let Some(shown) = &shown_exc {
                                    {exception_action_view(shown, detail.can_write, detail.can_review, detail.actor_id.as_deref(), detail.owner_id.as_deref(), view((*got_roster).as_ref()), &owner_now, &resolution.read().clone(), &priority_now, &reason.read().clone(), action_now, saving, exc_locked_now, saved_exc.as_ref(), action_error.as_ref(), exc_key_error_now.as_deref(), handlers)}
                                }
                            }
                        },
                        View::Ready(None) => not_found("Exception not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ExceptionRecord(port: Arc<dyn ServicePort>, holding_slug: String, id: String) -> Element {
    let scope = format!("{}\u{1f}exception\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        ExceptionRecordBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn ExceptionRecordBodyView(port: SvcPort, holding_slug: String, id: String) -> Element {
    exception_record_body(port.0, holding_slug, id)
}

fn exception_record_body(port: Arc<dyn ServicePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_exception_detail(&want).await }
    });
    let second = port.clone();
    let roster = use_resource(move || {
        let p = second.clone();
        async move { p.dispatch_roster().await }
    });
    let mut owner_pick = use_signal(String::new);
    let mut resolution = use_signal(String::new);
    let mut priority_pick = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut action_pick = use_signal(|| ExceptionAction::Acknowledge);
    let mut draft = use_signal(|| None::<ExceptionDraft>);
    let mut exc_key_error = use_signal(|| None::<String>);
    let third = port.clone();
    let excact = use_resource(move || {
        let p = third.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => p
                    .exception_action(
                        &want.id,
                        want.action,
                        want.expected_version,
                        want.owner_id.as_deref(),
                        want.resolution.as_deref(),
                        want.priority.as_deref(),
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got = record.read();
    let got_roster = roster.read();
    let got_act = excact.read();
    let detail_exc = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.exception.clone()),
        _ => None,
    };
    let detail_review = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => detail.can_review,
        _ => false,
    };
    let detail_actor = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => detail.actor_id.clone(),
        _ => None,
    };
    let detail_owner = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => detail.owner_id.clone(),
        _ => None,
    };
    let saved_exc = match view((*got_act).as_ref()) {
        View::Ready(Some(exc)) => Some(exc.clone()),
        _ => None,
    };
    let action_error = match view((*got_act).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let shown_exc = saved_exc.clone().or_else(|| detail_exc.clone());
    let saving = draft.read().is_some() && *excact.state().read() == UseResourceState::Pending;
    let owner_now = owner_pick.read().clone();
    let priority_now = {
        let held = priority_pick.read().clone();
        if held.trim().is_empty() {
            shown_exc
                .as_ref()
                .map(|exc| {
                    if matches!(exc.priority.as_str(), "normal" | "high" | "critical") {
                        exc.priority.clone()
                    } else {
                        "normal".to_owned()
                    }
                })
                .unwrap_or_else(|| "normal".to_owned())
        } else {
            held
        }
    };
    let action_now = {
        let held = action_pick.read().clone();
        let allowed = shown_exc
            .as_ref()
            .map(|exc| {
                exception_actions_for(
                    &exc.status,
                    detail_review,
                    detail_actor.as_deref(),
                    detail_owner.as_deref(),
                    exc.resolved_by.as_deref(),
                )
            });
        match allowed {
            Some(list) if list.contains(&held) => held,
            Some(mut list) if !list.is_empty() => list.remove(0),
            _ => held,
        }
    };
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_roster = Callback::new(move |_: ()| {
        let mut r = roster;
        r.restart();
    });
    let retry_act = Callback::new(move |_: ()| {
        let mut r = excact;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        draft.set(None);
        exc_key_error.set(None);
        owner_pick.set(String::new());
        resolution.set(String::new());
        priority_pick.set(String::new());
        reason.set(String::new());
    });
    let exc_key_error_now = exc_key_error.read().clone();
    let handlers = ExceptionHandlers {
        pick: Callback::new(move |act: ExceptionAction| action_pick.set(act)),
        owner: Callback::new(move |value: String| owner_pick.set(value)),
        resolution: Callback::new(move |value: String| resolution.set(value)),
        priority: Callback::new(move |value: String| priority_pick.set(value)),
        reason: Callback::new(move |value: String| reason.set(value)),
        submit: {
            let exc_for_submit = shown_exc.clone();
            let owner_for_submit = owner_now.clone();
            let priority_for_submit = priority_now.clone();
            let review_for_submit = detail_review;
            let actor_for_submit = detail_actor.clone();
            let owner_id_for_submit = detail_owner.clone();
            let write_for_submit = match view((*got).as_ref()) {
                View::Ready(Some(detail)) => detail.can_write,
                _ => false,
            };
            let replay_for_submit = {
                let held = draft.read().clone();
                let shown_id = exc_for_submit
                    .as_ref()
                    .map(|exc| exc.id.clone())
                    .unwrap_or_default();
                exception_replay_held(held.as_ref(), &shown_id, action_error.as_ref())
            };
            let saved_for_submit = excact;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    exc_key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                if draft.read().is_some() && saved_for_submit.pending() {
                    return;
                }
                let Some(exc) = exc_for_submit.clone() else {
                    return;
                };
                if !write_for_submit
                    || !exception_actions_for(
                        &exc.status,
                        review_for_submit,
                        actor_for_submit.as_deref(),
                        owner_id_for_submit.as_deref(),
                        exc.resolved_by.as_deref(),
                    )
                    .contains(&action_now)
                {
                    return;
                }
                let text = reason.read().clone();
                let res_text = resolution.read().clone();
                if !exception_draft_ok(
                    action_now,
                    &owner_for_submit,
                    &res_text,
                    &priority_for_submit,
                    &text,
                ) {
                    return;
                }
                let Some(key) = intent_key() else {
                    exc_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                exc_key_error.set(None);
                draft.set(Some(ExceptionDraft {
                    id: exc.id.clone(),
                    action: action_now,
                    expected_version: exc.version,
                    owner_id: if action_now.needs_owner() {
                        Some(owner_for_submit.trim().to_owned())
                    } else {
                        None
                    },
                    resolution: if action_now.needs_resolution() {
                        Some(res_text.trim().to_owned())
                    } else {
                        None
                    },
                    priority: if action_now.needs_priority() {
                        Some(priority_for_submit.clone())
                    } else {
                        None
                    },
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_act,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            draft.set(None);
            exc_key_error.set(None);
        }),
    };
    let exc_locked_now = {
        let held = draft.read().clone();
        let shown_id = shown_exc
            .as_ref()
            .map(|exc| exc.id.clone())
            .unwrap_or_default();
        exception_replay_held(held.as_ref(), &shown_id, action_error.as_ref())
    };
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Exception", &holding_slug)}
            section { class: "svc-card", aria_label: "Exception record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        div {
                            {exception_detail(detail)}
                            if let Some(shown) = &shown_exc {
                                {exception_action_view(shown, detail.can_write, detail.can_review, detail.actor_id.as_deref(), detail.owner_id.as_deref(), view((*got_roster).as_ref()), &owner_now, &resolution.read().clone(), &priority_now, &reason.read().clone(), action_now, saving, exc_locked_now, saved_exc.as_ref(), action_error.as_ref(), exc_key_error_now.as_deref(), handlers)}
                            }
                        }
                    },
                    View::Ready(None) => not_found("Exception not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SupportRecord(port: Arc<dyn ServicePort>, holding_slug: String, ticket_id: String) -> Element {
    let scope = format!("{}\u{1f}support\u{1f}{ticket_id}", scope_key(&holding_slug, &port));
    rsx! {
        SupportRecordBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug, ticket_id: ticket_id }
    }
}

#[component]
fn SupportRecordBodyView(port: SvcPort, holding_slug: String, ticket_id: String) -> Element {
    support_record_body(port.0, holding_slug, ticket_id)
}

fn support_record_body(port: Arc<dyn ServicePort>, holding_slug: String, ticket_id: String) -> Element {
    let first = port.clone();
    let want = ticket_id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_support(&want).await }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let got = record.read();
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Support case", &holding_slug)}
            section { class: "svc-card", aria_label: "Support case record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        div {
                            {support_detail(detail)}
                        }
                    },
                    View::Ready(None) => not_found("Support case not found"),
                }
            }
        }
    }
}

pub struct CustomerHandlers {
    pub code: Callback<String>,
    pub name: Callback<String>,
    pub currency: Callback<String>,
    pub tax: Callback<String>,
    pub terms: Callback<String>,
    pub credit: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_prep: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn customer_preparation_view(
    prep: View<CustomerPreparation>,
    code: &str,
    name: &str,
    currency: &str,
    tax: &str,
    terms: &str,
    credit: &str,
    saving: bool,
    locked: bool,
    saved: Option<&CustomerConfirmation>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: CustomerHandlers,
) -> Element {
    let customers_block = match &prep {
        View::Ready(current) if !current.customers.is_empty() => rsx! {
            div { class: "svc-form",
                for customer in current.customers.clone() {
                    p { key: "{customer.id}", class: "svc-muted", "{customer.code} · {customer.name} · {customer.currency}" }
                }
            }
        },
        _ => rsx! {},
    };
    rsx! {
        section { class: "svc-card", aria_label: "Service customers",
            h2 { class: "svc-h2", "Service customers" }
            p { class: "svc-muted", "Prepare a customer before drafting a service agreement. This uses the original Company Finance permissions." }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.code} · {done.name} · {done.currency}" }
                    if done.status == "blocked" {
                        p { class: "svc-muted", "Blocked; unavailable for a new agreement." }
                    }
                    p { class: "svc-muted", "Choose this customer in the service agreement. Refresh to reload customers." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh customers" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            {customers_block}
            match prep {
                View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                View::Fail(prep_error) => fail_block(prep_error, h.retry_prep),
                View::Ready(prep) => {
                    if !prep.available {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "{customer_unavailable_text(prep.unavailable_reason.as_deref())}" }
                            }
                        }
                    } else if !prep.can_create {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "Ask a current Company Finance preparer to create the customer, then choose it in the service agreement." }
                            }
                        }
                    } else if saved.is_some() {
                        rsx! { p { class: "svc-muted", "This customer has been prepared. Refresh to reload customers." } }
                    } else {
                        rsx! {
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-customer-code", "Customer code" }
                                    input {
                                        id: "svc-customer-code",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Customer code",
                                        value: "{code}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.code.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-customer-name", "Customer name" }
                                    input {
                                        id: "svc-customer-name",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Customer name",
                                        value: "{name}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.name.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-customer-currency", "Currency" }
                                    select {
                                        id: "svc-customer-currency",
                                        class: "svc-input",
                                        value: "{currency}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.currency.call(event.value()),
                                        option { value: "", "Choose a currency" }
                                        for row in prep.currencies.clone() {
                                            option { key: "{row.code}", value: "{row.code}", "{row.code} · {row.name}" }
                                        }
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-customer-tax", "Tax registration" }
                                    input {
                                        id: "svc-customer-tax",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Tax registration (optional)",
                                        value: "{tax}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.tax.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-customer-terms", "Payment terms (days)" }
                                    input {
                                        id: "svc-customer-terms",
                                        class: "svc-input",
                                        r#type: "number",
                                        min: "0",
                                        max: "365",
                                        value: "{terms}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.terms.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-customer-credit", "Credit limit" }
                                    input {
                                        id: "svc-customer-credit",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "0",
                                        value: "{credit}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.credit.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || (!locked && !customer_draft_ok(prep, code, name, currency, tax, terms, credit)),
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else if locked { "Try again" } else { "Prepare customer" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh customers" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CustomerPreparationScreen(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}customer", scope_key(&holding_slug, &port));
    rsx! {
        CustomerPreparationBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn CustomerPreparationBodyView(port: SvcPort, holding_slug: String) -> Element {
    customer_preparation_body(port.0, holding_slug)
}

fn customer_preparation_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let prep = use_resource(move || {
        let p = first.clone();
        async move { p.get_customer_preparation().await }
    });
    let mut code_text = use_signal(String::new);
    let mut name_text = use_signal(String::new);
    let mut currency_pick = use_signal(String::new);
    let mut tax_text = use_signal(String::new);
    let mut terms_text = use_signal(|| "30".to_owned());
    let mut credit_text = use_signal(|| "0".to_owned());
    let mut customer_draft = use_signal(|| None::<CustomerDraft>);
    let mut customer_key_error = use_signal(|| None::<String>);
    let second = port.clone();
    let created = use_resource(move || {
        let p = second.clone();
        async move {
            let current = customer_draft.read().clone();
            match current {
                Some(want) => p
                    .create_customer(
                        want.expected_version,
                        &want.context_key,
                        &want.code,
                        &want.name,
                        &want.currency,
                        want.tax_registration.as_deref(),
                        want.payment_terms_days,
                        &want.credit_limit,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got_prep = prep.read();
    let prep_view = view((*got_prep).as_ref());
    let ready_prep = match &prep_view {
        View::Ready(current) if customer_create_open(current) => Some((*current).clone()),
        _ => None,
    };
    let currency_now = {
        let held = currency_pick.read().clone();
        match &prep_view {
            View::Ready(current)
                if current.currencies.iter().any(|row| row.code == held) =>
            {
                held
            }
            View::Ready(current) => current
                .currencies
                .first()
                .map(|row| row.code.clone())
                .unwrap_or_default(),
            _ => held,
        }
    };
    let retry_prep = Callback::new(move |_: ()| {
        let mut r = prep;
        r.restart();
    });
    let retry_created = Callback::new(move |_: ()| {
        let mut r = created;
        r.restart();
    });
    let customer_replay_held_now = {
        let got = created.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = customer_draft.read().clone();
        let context_key = ready_prep
            .as_ref()
            .and_then(|prep| prep.context_key.clone())
            .unwrap_or_default();
        customer_replay_held(held.as_ref(), &context_key, error.as_ref())
    };
    let refresh = Callback::new(move |_: ()| {
        let mut r = prep;
        r.restart();
        customer_draft.set(None);
        customer_key_error.set(None);
        code_text.set(String::new());
        name_text.set(String::new());
        currency_pick.set(String::new());
        tax_text.set(String::new());
        terms_text.set("30".to_owned());
        credit_text.set("0".to_owned());
    });
    let handlers = CustomerHandlers {
        code: Callback::new(move |value: String| code_text.set(value)),
        name: Callback::new(move |value: String| name_text.set(value)),
        currency: Callback::new(move |value: String| currency_pick.set(value)),
        tax: Callback::new(move |value: String| tax_text.set(value)),
        terms: Callback::new(move |value: String| terms_text.set(value)),
        credit: Callback::new(move |value: String| credit_text.set(value)),
        submit: {
            let current_prep = ready_prep.clone();
            let currency_now = currency_now.clone();
            let replay_for_submit = customer_replay_held_now;
            let created_for_submit = created;
            Callback::new(move |_: ()| {
                if customer_draft.read().is_some() && created_for_submit.pending() {
                    return;
                }
                if replay_for_submit {
                    customer_key_error.set(None);
                    let mut r = created_for_submit;
                    r.restart();
                    return;
                }
                let Some(current) = current_prep.clone() else {
                    return;
                };
                let code = code_text.read().clone();
                let name = name_text.read().clone();
                let tax = tax_text.read().clone();
                let terms = terms_text.read().clone();
                let credit = credit_text.read().clone();
                if !customer_draft_ok(&current, &code, &name, &currency_now, &tax, &terms, &credit)
                {
                    return;
                }
                let Some(context_key) = current.context_key.clone() else {
                    return;
                };
                let Some(days) = customer_terms_of(&terms) else {
                    return;
                };
                let Some(key) = intent_key() else {
                    customer_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                customer_key_error.set(None);
                customer_draft.set(Some(CustomerDraft {
                    expected_version: 0,
                    context_key,
                    code: code.trim().to_owned(),
                    name: name.trim().to_owned(),
                    currency: currency_now.trim().to_owned(),
                    tax_registration: {
                        let trimmed = tax.trim();
                        if trimmed.is_empty() {
                            None
                        } else {
                            Some(trimmed.to_owned())
                        }
                    },
                    payment_terms_days: days,
                    credit_limit: credit.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_created,
        retry_prep,
        dismiss: Callback::new(move |_: ()| {
            customer_draft.set(None);
            customer_key_error.set(None);
        }),
    };
    let got_created = created.read();
    let created_pending = *created.state().read() == UseResourceState::Pending;
    let (saving, saved, create_error) = match (*got_created).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (customer_draft.read().is_some() && created_pending, None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (customer_draft.read().is_some() && created_pending, None, None),
    };
    let _ = holding_slug;
    rsx! {
        {customer_preparation_view(
            prep_view,
            &code_text.read().clone(),
            &name_text.read().clone(),
            &currency_now,
            &tax_text.read().clone(),
            &terms_text.read().clone(),
            &credit_text.read().clone(),
            saving,
            customer_replay_held_now,
            saved.as_ref(),
            create_error.as_ref(),
            customer_key_error.read().as_deref(),
            handlers,
        )}
    }
}

pub struct RequestHandlers {
    pub agreement: Callback<String>,
    pub technician: Callback<String>,
    pub title: Callback<String>,
    pub issue: Callback<String>,
    pub site: Callback<String>,
    pub scheduled: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_workspace: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn request_view(
    workspace: View<AgreementWorkspace>,
    roster: View<DispatchRoster>,
    agreement_pick: &str,
    technician_pick: &str,
    title: &str,
    issue: &str,
    site: &str,
    scheduled: &str,
    saving: bool,
    locked: bool,
    saved: Option<&RequestReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: RequestHandlers,
) -> Element {
    rsx! {
        section { class: "svc-card", aria_label: "Service requests",
            h2 { class: "svc-h2", "Service requests" }
            p { class: "svc-muted", "Open a service request under an active agreement. It creates the intake ticket and the service order together for the chosen technician." }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · {done.id} · {done.ticket_id}" }
                    p { class: "svc-muted", "Refresh to reload agreements." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh agreements" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match workspace {
                View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                View::Fail(ws_error) => fail_block(ws_error, h.retry_workspace),
                View::Ready(current) => match roster {
                    View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                    View::Fail(roster_error) => fail_block(roster_error, h.retry_roster),
                    View::Ready(current_roster) => {
                        let actionable: Vec<Agreement> = current
                            .agreements
                            .iter()
                            .filter(|row| request_open(row))
                            .cloned()
                            .collect();
                        if actionable.is_empty() {
                            rsx! {
                                div { class: "svc-notice",
                                    p { class: "svc-notice-title", "View only" }
                                    p { class: "svc-muted", "No active agreement can take a new request. Activate an agreement covering today, then request service under it." }
                                }
                            }
                        } else if current_roster.people.is_empty() {
                            rsx! {
                                div { class: "svc-notice",
                                    p { class: "svc-notice-title", "View only" }
                                    p { class: "svc-muted", "No eligible technician can be dispatched in this workspace yet." }
                                }
                            }
                        } else if saved.is_some() {
                            rsx! { p { class: "svc-muted", "This service request has been opened. Refresh to reload agreements." } }
                        } else {
                            rsx! {
                                div { class: "svc-form",
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-request-agreement", "Agreement" }
                                        select {
                                            id: "svc-request-agreement",
                                            class: "svc-input",
                                            value: "{agreement_pick}",
                                            disabled: saving || locked,
                                            onchange: move |event| h.agreement.call(event.value()),
                                            for row in actionable.clone() {
                                                option { key: "{row.id}", value: "{row.id}", "{row.title} · {row.customer_name}" }
                                            }
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-request-technician", "Technician" }
                                        select {
                                            id: "svc-request-technician",
                                            class: "svc-input",
                                            value: "{technician_pick}",
                                            disabled: saving || locked,
                                            onchange: move |event| h.technician.call(event.value()),
                                            for row in current_roster.people.clone() {
                                                option { key: "{row.id}", value: "{row.id}", "{row.name}" }
                                            }
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-request-title", "Title" }
                                        input {
                                            id: "svc-request-title",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "Request title",
                                            value: "{title}",
                                            disabled: saving || locked,
                                            oninput: move |event| h.title.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-request-issue", "Issue" }
                                        input {
                                            id: "svc-request-issue",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "What is broken?",
                                            value: "{issue}",
                                            disabled: saving || locked,
                                            oninput: move |event| h.issue.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-request-site", "Site" }
                                        input {
                                            id: "svc-request-site",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "Service site",
                                            value: "{site}",
                                            disabled: saving || locked,
                                            oninput: move |event| h.site.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-request-scheduled", "Scheduled (optional)" }
                                        input {
                                            id: "svc-request-scheduled",
                                            class: "svc-input",
                                            r#type: "datetime-local",
                                            value: "{scheduled}",
                                            disabled: saving || locked,
                                            oninput: move |event| h.scheduled.call(event.value()),
                                        }
                                    }
                                }
                                div { class: "svc-actions",
                                    button {
                                        class: "svc-btn",
                                        disabled: saving || (!locked && !request_draft_ok(current, agreement_pick, technician_pick, title, issue, site, scheduled)),
                                        onclick: move |_| h.submit.call(()),
                                        if saving { "Saving…" } else if locked { "Try again" } else { "Request service" }
                                    }
                                    if saving {
                                        span { class: "svc-muted", role: "status", "Saving…" }
                                    }
                                }
                            }
                        }
                    }
                },
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh agreements" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RequestScreen(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}request", scope_key(&holding_slug, &port));
    rsx! {
        RequestBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn RequestBodyView(port: SvcPort, holding_slug: String) -> Element {
    request_body(port.0, holding_slug)
}

fn request_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move { p.get_agreement_workspace().await }
    });
    let second = port.clone();
    let roster = use_resource(move || {
        let p = second.clone();
        async move { p.dispatch_roster().await }
    });
    let mut agreement_pick = use_signal(String::new);
    let mut technician_pick = use_signal(String::new);
    let mut title_text = use_signal(String::new);
    let mut issue_text = use_signal(String::new);
    let mut site_text = use_signal(String::new);
    let mut scheduled_text = use_signal(String::new);
    let mut request_draft = use_signal(|| None::<RequestDraft>);
    let mut request_key_error = use_signal(|| None::<String>);
    let third = port.clone();
    let created = use_resource(move || {
        let p = third.clone();
        async move {
            let current = request_draft.read().clone();
            match current {
                Some(want) => p
                    .create_request(
                        &want.agreement_id,
                        want.agreement_version,
                        &want.title,
                        &want.issue,
                        &want.site,
                        &want.technician_id,
                        want.scheduled_at,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got_workspace = workspace.read();
    let workspace_view = view((*got_workspace).as_ref());
    let workspace_stale = matches!(&workspace_view, View::Fail(error) if agreement_workspace_stale(error));
    let got_roster = roster.read();
    let roster_view = view((*got_roster).as_ref());
    let agreement_now = {
        let held = agreement_pick.read().clone();
        match &workspace_view {
            View::Ready(current)
                if current
                    .agreements
                    .iter()
                    .any(|row| row.id == held && request_open(row)) =>
            {
                held
            }
            View::Ready(current) => current
                .agreements
                .iter()
                .find(|row| request_open(row))
                .map(|row| row.id.clone())
                .unwrap_or_default(),
            _ => held,
        }
    };
    let technician_now = {
        let held = technician_pick.read().clone();
        match &roster_view {
            View::Ready(current) if current.people.iter().any(|row| row.id == held) => held,
            View::Ready(current) => current
                .people
                .first()
                .map(|row| row.id.clone())
                .unwrap_or_default(),
            _ => held,
        }
    };
    let ready_workspace = match &workspace_view {
        View::Ready(current) => Some((*current).clone()),
        _ => None,
    };
    let request_replay_held_now = {
        let got = created.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = request_draft.read().clone();
        request_replay_held(held.as_ref(), &agreement_now, error.as_ref()) && !workspace_stale
    };
    let refresh = Callback::new(move |_: ()| {
        let mut w = workspace;
        w.restart();
        let mut r = roster;
        r.restart();
        request_draft.set(None);
        request_key_error.set(None);
        agreement_pick.set(String::new());
        technician_pick.set(String::new());
        title_text.set(String::new());
        issue_text.set(String::new());
        site_text.set(String::new());
        scheduled_text.set(String::new());
    });
    let handlers = RequestHandlers {
        agreement: Callback::new(move |value: String| agreement_pick.set(value)),
        technician: Callback::new(move |value: String| technician_pick.set(value)),
        title: Callback::new(move |value: String| title_text.set(value)),
        issue: Callback::new(move |value: String| issue_text.set(value)),
        site: Callback::new(move |value: String| site_text.set(value)),
        scheduled: Callback::new(move |value: String| scheduled_text.set(value)),
        submit: {
            let current_workspace = ready_workspace.clone();
            let agreement_now = agreement_now.clone();
            let technician_now = technician_now.clone();
            let replay_for_submit = request_replay_held_now;
            let created_for_submit = created;
            Callback::new(move |_: ()| {
                if request_draft.read().is_some() && created_for_submit.pending() {
                    return;
                }
                if replay_for_submit {
                    request_key_error.set(None);
                    let mut r = created_for_submit;
                    r.restart();
                    return;
                }
                let Some(current) = current_workspace.clone() else {
                    return;
                };
                let title = title_text.read().clone();
                let issue = issue_text.read().clone();
                let site = site_text.read().clone();
                let scheduled = scheduled_text.read().clone();
                if !request_draft_ok(
                    &current,
                    &agreement_now,
                    &technician_now,
                    &title,
                    &issue,
                    &site,
                    &scheduled,
                ) {
                    return;
                }
                let Some(agreement) = current
                    .agreements
                    .iter()
                    .find(|row| row.id == agreement_now)
                    .cloned()
                else {
                    return;
                };
                let Some(scheduled_at) = request_scheduled_of(&scheduled) else {
                    return;
                };
                let Some(key) = intent_key() else {
                    request_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                request_key_error.set(None);
                request_draft.set(Some(RequestDraft {
                    agreement_id: agreement.id,
                    agreement_version: agreement.version,
                    title: title.trim().to_owned(),
                    issue: issue.trim().to_owned(),
                    site: site.trim().to_owned(),
                    technician_id: technician_now.trim().to_owned(),
                    scheduled_at,
                    key,
                }));
            })
        },
        refresh,
        retry: Callback::new(move |_: ()| {
            let mut r = created;
            r.restart();
        }),
        retry_workspace: {
            let stale = workspace_stale;
            Callback::new(move |_: ()| {
                if stale {
                    request_draft.set(None);
                    request_key_error.set(None);
                    agreement_pick.set(String::new());
                    technician_pick.set(String::new());
                    title_text.set(String::new());
                    issue_text.set(String::new());
                    site_text.set(String::new());
                    scheduled_text.set(String::new());
                }
                let mut w = workspace;
                w.restart();
            })
        },
        retry_roster: Callback::new(move |_: ()| {
            let mut r = roster;
            r.restart();
        }),
        dismiss: Callback::new(move |_: ()| {
            request_draft.set(None);
            request_key_error.set(None);
        }),
    };
    let got_created = created.read();
    let created_pending = *created.state().read() == UseResourceState::Pending;
    let (saving, saved, create_error) = match (*got_created).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (request_draft.read().is_some() && created_pending, None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (request_draft.read().is_some() && created_pending, None, None),
    };
    let saved = if workspace_stale { None } else { saved };
    let create_error = if workspace_stale { None } else { create_error };
    let _ = holding_slug;
    rsx! {
        {request_view(
            workspace_view,
            roster_view,
            &agreement_now,
            &technician_now,
            &title_text.read().clone(),
            &issue_text.read().clone(),
            &site_text.read().clone(),
            &scheduled_text.read().clone(),
            saving,
            request_replay_held_now,
            saved.as_ref(),
            create_error.as_ref(),
            request_key_error.read().as_deref(),
            handlers,
        )}
    }
}

pub struct OrderHandlers {
    pub ticket: Callback<String>,
    pub agreement: Callback<String>,
    pub asset: Callback<String>,
    pub technician: Callback<String>,
    pub issue: Callback<String>,
    pub site: Callback<String>,
    pub scheduled: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_source: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn order_view(
    holding_slug: &str,
    source: View<OrderCreateSource>,
    roster: View<DispatchRoster>,
    ticket_pick: &str,
    agreement_pick: &str,
    asset_pick: &str,
    technician_pick: &str,
    issue: &str,
    site: &str,
    scheduled: &str,
    saving: bool,
    locked: bool,
    saved: Option<&OrderCreateReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: OrderHandlers,
) -> Element {
    rsx! {
        section { class: "svc-card", aria_label: "Create service order",
            h2 { class: "svc-h2", "Create service order" }
            p { class: "svc-muted", "Open a service order from an existing support case under a matching active agreement. The support case itself is not changed." }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · {done.id}" }
                    p { class: "svc-muted", "Refresh to reload support cases." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh support cases" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match source {
                View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                View::Fail(source_error) => fail_block(source_error, h.retry_source),
                View::Ready(current) => match roster {
                    View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                    View::Fail(roster_error) => fail_block(roster_error, h.retry_roster),
                    View::Ready(current_roster) => {
                        let ticket = current.tickets.iter().find(|row| row.id == ticket_pick);
                        let agreements: Vec<Agreement> = ticket
                            .map(|row| {
                                order_agreements_for(&current, row)
                                    .into_iter()
                                    .cloned()
                                    .collect()
                            })
                            .unwrap_or_default();
                        let agreement = agreements.iter().find(|row| row.id == agreement_pick);
                        if !order_create_open(&current) {
                            rsx! {
                                div { class: "svc-notice",
                                    p { class: "svc-notice-title", "View only" }
                                    p { class: "svc-muted", "Your role cannot create service orders from existing support cases." }
                                }
                            }
                        } else if current.tickets.is_empty() {
                            rsx! {
                                div { class: "svc-notice",
                                    p { class: "svc-notice-title", "View only" }
                                    p { class: "svc-muted", "No eligible source case can take a new service order yet." }
                                }
                            }
                        } else if current_roster.people.is_empty() {
                            rsx! {
                                div { class: "svc-notice",
                                    p { class: "svc-notice-title", "View only" }
                                    p { class: "svc-muted", "No eligible technician can be dispatched in this workspace yet." }
                                }
                            }
                        } else if agreement.is_none() {
                            rsx! {
                                div { class: "svc-notice",
                                    p { class: "svc-notice-title", "View only" }
                                    p { class: "svc-muted", "No active agreement matches this support case. Choose a case covered by an active agreement for the same customer, branch and department." }
                                }
                            }
                        } else if saved.is_some() {
                            rsx! { p { class: "svc-muted", "This service order has been created. Refresh to reload support cases." } }
                        } else {
                            let agreement_row = agreement.cloned().unwrap();
                            let assets: Vec<AgreementAsset> = ticket
                                .map(|row| {
                                    order_assets_for(&current, row)
                                        .into_iter()
                                        .cloned()
                                        .collect()
                                })
                                .unwrap_or_default();
                            let show_asset = current.can_use_asset_references
                                && agreement_row.asset_id.is_none();
                            rsx! {
                                div { class: "svc-form",
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-order-ticket", "Support case" }
                                        select {
                                            id: "svc-order-ticket",
                                            class: "svc-input",
                                            value: "{ticket_pick}",
                                            disabled: saving || locked,
                                            onchange: move |event| h.ticket.call(event.value()),
                                            for row in current.tickets.clone() {
                                                option { key: "{row.id}", value: "{row.id}", "{row.title}" }
                                            }
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-order-agreement", "Active agreement" }
                                        select {
                                            id: "svc-order-agreement",
                                            class: "svc-input",
                                            value: "{agreement_pick}",
                                            disabled: saving || locked,
                                            onchange: move |event| h.agreement.call(event.value()),
                                            for row in agreements.clone() {
                                                option { key: "{row.id}", value: "{row.id}", "{row.title} · {row.customer_name}" }
                                            }
                                        }
                                    }
                                    if let Some(href) = customer_timeline_href(holding_slug, &agreement_row.customer_id) {
                                        p { class: "svc-muted",
                                            a { href: "{href}", "Customer timeline" }
                                        }
                                    }
                                    if let Some(asset_code) = &agreement_row.asset_code {
                                        p { class: "svc-muted", "Covered asset: {asset_code}" }
                                    }
                                    if show_asset {
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-order-asset", "Asset" }
                                            select {
                                                id: "svc-order-asset",
                                                class: "svc-input",
                                                value: "{asset_pick}",
                                                disabled: saving || locked,
                                                onchange: move |event| h.asset.call(event.value()),
                                                option { value: "", "No linked asset" }
                                                for row in assets.clone() {
                                                    option { key: "{row.id}", value: "{row.id}", "{row.code} · {row.name}" }
                                                }
                                            }
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-order-technician", "Technician" }
                                        select {
                                            id: "svc-order-technician",
                                            class: "svc-input",
                                            value: "{technician_pick}",
                                            disabled: saving || locked,
                                            onchange: move |event| h.technician.call(event.value()),
                                            for row in current_roster.people.clone() {
                                                option { key: "{row.id}", value: "{row.id}", "{row.name}" }
                                            }
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-order-issue", "Issue" }
                                        input {
                                            id: "svc-order-issue",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "What is broken?",
                                            value: "{issue}",
                                            disabled: saving || locked,
                                            oninput: move |event| h.issue.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-order-site", "Site" }
                                        input {
                                            id: "svc-order-site",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "Service site",
                                            value: "{site}",
                                            disabled: saving || locked,
                                            oninput: move |event| h.site.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-order-scheduled", "Scheduled (optional)" }
                                        input {
                                            id: "svc-order-scheduled",
                                            class: "svc-input",
                                            r#type: "datetime-local",
                                            value: "{scheduled}",
                                            disabled: saving || locked,
                                            oninput: move |event| h.scheduled.call(event.value()),
                                        }
                                    }
                                }
                                div { class: "svc-actions",
                                    button {
                                        class: "svc-btn",
                                        disabled: saving || (!locked && !order_draft_ok(&current, &current_roster.people, ticket_pick, agreement_pick, asset_pick, technician_pick, issue, site, scheduled)),
                                        onclick: move |_| h.submit.call(()),
                                        if saving { "Saving…" } else if locked { "Try again" } else { "Create service order" }
                                    }
                                    if saving {
                                        span { class: "svc-muted", role: "status", "Saving…" }
                                    }
                                }
                            }
                        }
                    }
                },
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh support cases" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn OrderCreateScreen(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}order", scope_key(&holding_slug, &port));
    rsx! {
        OrderCreateBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn OrderCreateBodyView(port: SvcPort, holding_slug: String) -> Element {
    order_create_body(port.0, holding_slug)
}

fn order_create_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let source = use_resource(move || {
        let p = first.clone();
        async move { p.order_create_source().await }
    });
    let second = port.clone();
    let roster = use_resource(move || {
        let p = second.clone();
        async move { p.dispatch_roster().await }
    });
    let mut ticket_pick = use_signal(String::new);
    let mut agreement_pick = use_signal(String::new);
    let mut asset_pick = use_signal(String::new);
    let mut technician_pick = use_signal(String::new);
    let mut issue_text = use_signal(String::new);
    let mut site_text = use_signal(String::new);
    let mut scheduled_text = use_signal(String::new);
    let mut order_draft = use_signal(|| None::<OrderDraft>);
    let mut order_key_error = use_signal(|| None::<String>);
    let third = port.clone();
    let created = use_resource(move || {
        let p = third.clone();
        async move {
            let current = order_draft.read().clone();
            match current {
                Some(want) => p
                    .create_order(
                        &want.ticket_id,
                        want.ticket_version,
                        &want.customer_id,
                        &want.agreement_id,
                        want.agreement_version,
                        want.asset_id.as_deref(),
                        &want.issue,
                        &want.site,
                        &want.technician_id,
                        want.scheduled_at,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got_source = source.read();
    let source_view = view((*got_source).as_ref());
    let got_roster = roster.read();
    let roster_view = view((*got_roster).as_ref());
    let ticket_now = {
        let held = ticket_pick.read().clone();
        match &source_view {
            View::Ready(current) if current.tickets.iter().any(|row| row.id == held) => held,
            View::Ready(current) => current
                .tickets
                .first()
                .map(|row| row.id.clone())
                .unwrap_or_default(),
            _ => held,
        }
    };
    let agreement_now = {
        let held = agreement_pick.read().clone();
        match &source_view {
            View::Ready(current) => {
                let ticket = current.tickets.iter().find(|row| row.id == ticket_now);
                let eligible: Vec<&Agreement> = ticket
                    .map(|row| order_agreements_for(current, row))
                    .unwrap_or_default();
                if eligible.iter().any(|row| row.id == held) {
                    held
                } else {
                    eligible
                        .first()
                        .map(|row| row.id.clone())
                        .unwrap_or_default()
                }
            }
            _ => held,
        }
    };
    let asset_now = {
        let held = asset_pick.read().clone();
        match &source_view {
            View::Ready(current) => {
                let ticket = current.tickets.iter().find(|row| row.id == ticket_now);
                let agreement = current
                    .agreements
                    .iter()
                    .find(|row| row.id == agreement_now);
                let allowed = ticket.is_some()
                    && agreement.is_some_and(|row| row.asset_id.is_none())
                    && current.can_use_asset_references;
                if allowed
                    && ticket.is_some_and(|row| {
                        order_assets_for(current, row)
                            .iter()
                            .any(|asset| asset.id == held)
                    })
                {
                    held
                } else {
                    String::new()
                }
            }
            _ => held,
        }
    };
    let technician_now = {
        let held = technician_pick.read().clone();
        match &roster_view {
            View::Ready(current) if current.people.iter().any(|row| row.id == held) => held,
            View::Ready(current) => current
                .people
                .first()
                .map(|row| row.id.clone())
                .unwrap_or_default(),
            _ => held,
        }
    };
    let ready_source = match &source_view {
        View::Ready(current) => Some((*current).clone()),
        _ => None,
    };
    let ready_people = match &roster_view {
        View::Ready(current) => Some(current.people.clone()),
        _ => None,
    };
    let order_replay_held_now = {
        let got = created.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = order_draft.read().clone();
        order_replay_held(held.as_ref(), &ticket_now, error.as_ref())
    };
    let refresh = Callback::new(move |_: ()| {
        let mut s = source;
        s.restart();
        let mut r = roster;
        r.restart();
        order_draft.set(None);
        order_key_error.set(None);
        ticket_pick.set(String::new());
        agreement_pick.set(String::new());
        asset_pick.set(String::new());
        technician_pick.set(String::new());
        issue_text.set(String::new());
        site_text.set(String::new());
        scheduled_text.set(String::new());
    });
    let handlers = OrderHandlers {
        ticket: Callback::new(move |value: String| ticket_pick.set(value)),
        agreement: Callback::new(move |value: String| agreement_pick.set(value)),
        asset: Callback::new(move |value: String| asset_pick.set(value)),
        technician: Callback::new(move |value: String| technician_pick.set(value)),
        issue: Callback::new(move |value: String| issue_text.set(value)),
        site: Callback::new(move |value: String| site_text.set(value)),
        scheduled: Callback::new(move |value: String| scheduled_text.set(value)),
        submit: {
            let current_source = ready_source.clone();
            let current_people = ready_people.clone();
            let ticket_now = ticket_now.clone();
            let agreement_now = agreement_now.clone();
            let asset_now = asset_now.clone();
            let technician_now = technician_now.clone();
            let replay_for_submit = order_replay_held_now;
            let created_for_submit = created;
            Callback::new(move |_: ()| {
                if order_draft.read().is_some() && created_for_submit.pending() {
                    return;
                }
                if replay_for_submit {
                    order_key_error.set(None);
                    let mut r = created_for_submit;
                    r.restart();
                    return;
                }
                let (Some(current), Some(people)) = (current_source.clone(), current_people.clone())
                else {
                    return;
                };
                let issue = issue_text.read().clone();
                let site = site_text.read().clone();
                let scheduled = scheduled_text.read().clone();
                if !order_draft_ok(
                    &current,
                    &people,
                    &ticket_now,
                    &agreement_now,
                    &asset_now,
                    &technician_now,
                    &issue,
                    &site,
                    &scheduled,
                ) {
                    return;
                }
                let Some(ticket) = current
                    .tickets
                    .iter()
                    .find(|row| row.id == ticket_now)
                    .cloned()
                else {
                    return;
                };
                let Some(agreement) = current
                    .agreements
                    .iter()
                    .find(|row| row.id == agreement_now)
                    .cloned()
                else {
                    return;
                };
                let Some(scheduled_at) = request_scheduled_of(&scheduled) else {
                    return;
                };
                let Some(key) = intent_key() else {
                    order_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                order_key_error.set(None);
                order_draft.set(Some(OrderDraft {
                    ticket_id: ticket.id,
                    ticket_version: ticket.version,
                    customer_id: ticket.customer_id,
                    agreement_id: agreement.id.clone(),
                    agreement_version: agreement.version,
                    asset_id: order_asset_of(&current, &agreement, &asset_now),
                    issue: issue.trim().to_owned(),
                    site: site.trim().to_owned(),
                    technician_id: technician_now.trim().to_owned(),
                    scheduled_at,
                    key,
                }));
            })
        },
        refresh,
        retry: Callback::new(move |_: ()| {
            let mut r = created;
            r.restart();
        }),
        retry_source: Callback::new(move |_: ()| {
            let mut s = source;
            s.restart();
        }),
        retry_roster: Callback::new(move |_: ()| {
            let mut r = roster;
            r.restart();
        }),
        dismiss: Callback::new(move |_: ()| {
            order_draft.set(None);
            order_key_error.set(None);
        }),
    };
    let got_created = created.read();
    let created_pending = *created.state().read() == UseResourceState::Pending;
    let (saving, saved, create_error) = match (*got_created).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (order_draft.read().is_some() && created_pending, None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (order_draft.read().is_some() && created_pending, None, None),
    };
    rsx! {
        {order_view(
            &holding_slug,
            source_view,
            roster_view,
            &ticket_now,
            &agreement_now,
            &asset_now,
            &technician_now,
            &issue_text.read().clone(),
            &site_text.read().clone(),
            &scheduled_text.read().clone(),
            saving,
            order_replay_held_now,
            saved.as_ref(),
            create_error.as_ref(),
            order_key_error.read().as_deref(),
            handlers,
        )}
    }
}

pub struct AgreementHandlers {
    pub branch: Callback<String>,
    pub department: Callback<String>,
    pub customer: Callback<String>,
    pub asset: Callback<String>,
    pub title: Callback<String>,
    pub start: Callback<String>,
    pub end: Callback<String>,
    pub rate: Callback<String>,
    pub warranty: Callback<String>,
    pub review_id: Callback<String>,
    pub review_action: Callback<String>,
    pub review_reason: Callback<String>,
    pub submit_create: Callback<()>,
    pub submit_review: Callback<()>,
    pub refresh: Callback<()>,
    pub retry_create: Callback<()>,
    pub retry_review: Callback<()>,
    pub retry_workspace: Callback<()>,
    pub dismiss_create: Callback<()>,
    pub dismiss_review: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn agreement_view(
    holding_slug: &str,
    workspace: View<AgreementWorkspace>,
    branch: &str,
    department: &str,
    customer: &str,
    asset: &str,
    title: &str,
    start: &str,
    end: &str,
    rate: &str,
    warranty: &str,
    review_id: &str,
    review_action: &str,
    review_reason: &str,
    saving_create: bool,
    create_locked: bool,
    saved_create: Option<&AgreementReceipt>,
    create_error: Option<&ServiceError>,
    create_key_error: Option<&str>,
    saving_review: bool,
    review_locked: bool,
    saved_review: Option<&AgreementReceipt>,
    review_error: Option<&ServiceError>,
    review_key_error: Option<&str>,
    h: AgreementHandlers,
) -> Element {
    let (list_block, create_block, review_block) = match &workspace {
        View::Ready(current) => {
            let list = if current.agreements.is_empty() {
                rsx! { p { class: "svc-muted", "No service agreements yet." } }
            } else {
                rsx! {
                    for agreement in current.agreements.clone() {
                        p { key: "{agreement.id}", class: "svc-muted",
                            "{agreement.title} · {agreement.status} · {agreement.customer_name} · {agreement.start_date} to {agreement.end_date} · {minor_label(agreement.visit_rate_minor)} {agreement.currency}"
                            if let Some(href) = customer_timeline_href(holding_slug, &agreement.customer_id) {
                                " · "
                                a { href: "{href}", "Customer timeline" }
                            }
                        }
                    }
                }
            };
            let create = if !current.can_create_agreement {
                rsx! {
                    div { class: "svc-notice",
                        p { class: "svc-notice-title", "View only" }
                        p { class: "svc-muted", "Ask a current Company Finance administrator to draft service agreements." }
                    }
                }
            } else if current.customers.is_empty() {
                rsx! {
                    div { class: "svc-notice",
                        p { class: "svc-notice-title", "View only" }
                        p { class: "svc-muted", "Prepare a Service customer first, then draft the agreement for that customer." }
                    }
                }
            } else if saved_create.is_some() {
                rsx! { p { class: "svc-muted", "This agreement draft has been saved. Refresh to reload agreements." } }
            } else {
                rsx! {
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-branch", "Branch" }
                            select {
                                id: "svc-agreement-branch",
                                class: "svc-input",
                                value: "{branch}",
                                disabled: saving_create || create_locked,
                                onchange: move |event| h.branch.call(event.value()),
                                for node in agreement_branches(current) {
                                    option { key: "{node.id}", value: "{node.id}", "{node.display_name}" }
                                }
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-department", "Department" }
                            select {
                                id: "svc-agreement-department",
                                class: "svc-input",
                                value: "{department}",
                                disabled: saving_create || create_locked,
                                onchange: move |event| h.department.call(event.value()),
                                if current.scope_department_id.is_none() {
                                    option { value: "", "No department" }
                                }
                                for node in agreement_departments(current, branch) {
                                    option { key: "{node.id}", value: "{node.id}", "{node.display_name}" }
                                }
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-customer", "Customer" }
                            select {
                                id: "svc-agreement-customer",
                                class: "svc-input",
                                value: "{customer}",
                                disabled: saving_create || create_locked,
                                onchange: move |event| h.customer.call(event.value()),
                                for row in current.customers.clone() {
                                    option { key: "{row.id}", value: "{row.id}", "{row.name}" }
                                }
                            }
                        }
                        if current.can_use_asset_references {
                            div { class: "svc-filter",
                                label { class: "svc-label", r#for: "svc-agreement-asset", "Asset" }
                                select {
                                    id: "svc-agreement-asset",
                                    class: "svc-input",
                                    value: "{asset}",
                                    disabled: saving_create || create_locked,
                                    onchange: move |event| h.asset.call(event.value()),
                                    option { value: "", "Any covered asset" }
                                    for row in agreement_assets(current, branch) {
                                        option { key: "{row.id}", value: "{row.id}", "{row.code} · {row.name}" }
                                    }
                                }
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-currency", "Currency" }
                            input {
                                id: "svc-agreement-currency",
                                class: "svc-input",
                                r#type: "text",
                                value: "{agreement_currency_of(current, customer)}",
                                readonly: true,
                                disabled: true,
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-title", "Title" }
                            input {
                                id: "svc-agreement-title",
                                class: "svc-input",
                                r#type: "text",
                                placeholder: "Agreement title",
                                value: "{title}",
                                disabled: saving_create || create_locked,
                                oninput: move |event| h.title.call(event.value()),
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-start", "Start" }
                            input {
                                id: "svc-agreement-start",
                                class: "svc-input",
                                r#type: "date",
                                value: "{start}",
                                disabled: saving_create || create_locked,
                                oninput: move |event| h.start.call(event.value()),
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-end", "End" }
                            input {
                                id: "svc-agreement-end",
                                class: "svc-input",
                                r#type: "date",
                                value: "{end}",
                                disabled: saving_create || create_locked,
                                oninput: move |event| h.end.call(event.value()),
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-rate", "Visit rate" }
                            input {
                                id: "svc-agreement-rate",
                                class: "svc-input",
                                r#type: "text",
                                placeholder: "0.00",
                                value: "{rate}",
                                disabled: saving_create || create_locked,
                                oninput: move |event| h.rate.call(event.value()),
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-warranty", "Warranty discount (%)" }
                            input {
                                id: "svc-agreement-warranty",
                                class: "svc-input",
                                r#type: "text",
                                placeholder: "0",
                                value: "{warranty}",
                                disabled: saving_create || create_locked,
                                oninput: move |event| h.warranty.call(event.value()),
                            }
                            p { class: "svc-muted", "0 = full rate; 100 = free while the linked asset is under warranty." }
                        }
                    }
                    div { class: "svc-actions",
                        button {
                            class: "svc-btn",
                            disabled: saving_create || (!create_locked && !agreement_draft_ok(current, branch, department, customer, asset, title, start, end, rate, warranty)),
                            onclick: move |_| h.submit_create.call(()),
                            if saving_create { "Saving…" } else if create_locked { "Try again" } else { "Draft agreement" }
                        }
                        if saving_create {
                            span { class: "svc-muted", role: "status", "Saving…" }
                        }
                    }
                }
            };
            let actionable: Vec<Agreement> = current
                .agreements
                .iter()
                .filter(|row| agreement_review_open(row))
                .cloned()
                .collect();
            let selected = actionable.iter().find(|row| row.id == review_id).cloned();
            let review = if actionable.is_empty() {
                rsx! { p { class: "svc-muted", "No agreement is waiting for your review." } }
            } else if saved_review.is_some() {
                rsx! { p { class: "svc-muted", "This agreement decision has been saved. Refresh to reload agreements." } }
            } else {
                let selected_actions = selected
                    .as_ref()
                    .map(|row| agreement_actions(row))
                    .unwrap_or_default();
                let can_submit = selected
                    .as_ref()
                    .is_some_and(|row| row.can_review)
                    && selected_actions
                        .iter()
                        .any(|action| action.wire() == review_action)
                    && agreement_review_draft_ok(review_reason);
                rsx! {
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-review-pick", "Agreement" }
                            select {
                                id: "svc-agreement-review-pick",
                                class: "svc-input",
                                value: "{review_id}",
                                disabled: saving_review || review_locked,
                                onchange: move |event| h.review_id.call(event.value()),
                                for row in actionable.clone() {
                                    option { key: "{row.id}", value: "{row.id}", "{row.title} · {row.status}" }
                                }
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-review-action", "Decision" }
                            select {
                                id: "svc-agreement-review-action",
                                class: "svc-input",
                                value: "{review_action}",
                                disabled: saving_review || review_locked,
                                onchange: move |event| h.review_action.call(event.value()),
                                for action in selected_actions.clone() {
                                    option { key: "{action.wire()}", value: "{action.wire()}", "{action.label()}" }
                                }
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-agreement-review-reason", "Reason" }
                            input {
                                id: "svc-agreement-review-reason",
                                class: "svc-input",
                                r#type: "text",
                                placeholder: "Review reason",
                                value: "{review_reason}",
                                disabled: saving_review || review_locked,
                                oninput: move |event| h.review_reason.call(event.value()),
                            }
                        }
                        if selected.as_ref().is_some_and(|row| !row.can_review) {
                            p { class: "svc-muted", "You cannot review this agreement. An independent reviewer must record the decision." }
                        }
                    }
                    div { class: "svc-actions",
                        button {
                            class: "svc-btn",
                            disabled: saving_review || (!review_locked && !can_submit),
                            onclick: move |_| h.submit_review.call(()),
                            if saving_review { "Saving…" } else if review_locked { "Try again" } else { "Record decision" }
                        }
                        if saving_review {
                            span { class: "svc-muted", role: "status", "Saving…" }
                        }
                    }
                }
            };
            (list, create, review)
        }
        _ => (rsx! {}, rsx! {}, rsx! {}),
    };
    rsx! {
        section { class: "svc-card", aria_label: "Service agreements",
            h2 { class: "svc-h2", "Service agreements" }
            p { class: "svc-muted", "Draft a service agreement for independent review, then activate, reject or retire it from here." }
            if let Some(done) = saved_create {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · {done.id}" }
                    p { class: "svc-muted", "Refresh to reload agreements." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh agreements" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss_create.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(done) = saved_review {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · {done.id}" }
                    p { class: "svc-muted", "Refresh to reload agreements." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh agreements" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss_review.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = create_key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if let Some(key_error) = review_key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match workspace {
                View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                View::Fail(ws_error) => fail_block(ws_error, h.retry_workspace),
                View::Ready(current) => rsx! {
                    div { class: "svc-form", {list_block} }
                    h3 { class: "svc-h3", "Draft service agreement" }
                    {create_block}
                    h3 { class: "svc-h3", "Agreement review" }
                    {review_block}
                    p { class: "svc-muted", "{current.agreements.len()} agreements" }
                },
            }
            if let Some(error) = create_error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh agreements" }
                    }
                } else {
                    {fail_block(error, h.retry_create)}
                }
            }
            if let Some(error) = review_error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh agreements" }
                    }
                } else {
                    {fail_block(error, h.retry_review)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AgreementScreen(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}agreement", scope_key(&holding_slug, &port));
    rsx! {
        AgreementBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn AgreementBodyView(port: SvcPort, holding_slug: String) -> Element {
    agreement_body(port.0, holding_slug)
}

fn agreement_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move { p.get_agreement_workspace().await }
    });
    let mut branch_pick = use_signal(String::new);
    let mut department_pick = use_signal(String::new);
    let mut customer_pick = use_signal(String::new);
    let mut asset_pick = use_signal(String::new);
    let mut title_text = use_signal(String::new);
    let mut start_text = use_signal(String::new);
    let mut end_text = use_signal(String::new);
    let mut rate_text = use_signal(|| "0".to_owned());
    let mut warranty_text = use_signal(|| "0".to_owned());
    let mut review_id_pick = use_signal(String::new);
    let mut review_action_pick = use_signal(String::new);
    let mut review_reason_text = use_signal(String::new);
    let mut create_draft = use_signal(|| None::<AgreementDraft>);
    let mut create_key_error = use_signal(|| None::<String>);
    let mut review_draft = use_signal(|| None::<AgreementReviewDraft>);
    let mut review_key_error = use_signal(|| None::<String>);
    let second = port.clone();
    let created = use_resource(move || {
        let p = second.clone();
        async move {
            match create_draft.read().clone() {
                Some(want) => p
                    .create_agreement(
                        &want.branch_id,
                        want.department_id.as_deref(),
                        &want.customer_id,
                        want.asset_id.as_deref(),
                        &want.title,
                        &want.start_date,
                        &want.end_date,
                        &want.currency,
                        want.visit_rate_minor,
                        want.warranty_discount_bps,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let reviewed = use_resource(move || {
        let p = third.clone();
        async move {
            match review_draft.read().clone() {
                Some(want) => p
                    .agreement_review(
                        &want.id,
                        want.action,
                        want.expected_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got_workspace = workspace.read();
    let workspace_view = view((*got_workspace).as_ref());
    let workspace_stale = matches!(&workspace_view, View::Fail(error) if agreement_workspace_stale(error));
    let ready_workspace = match &workspace_view {
        View::Ready(current) => Some((*current).clone()),
        _ => None,
    };
    let branch_now = {
        let held = branch_pick.read().clone();
        match &ready_workspace {
            Some(current) if agreement_branches(current).iter().any(|node| node.id == held) => held,
            Some(current) => current
                .scope_branch_id
                .clone()
                .filter(|id| agreement_branches(current).iter().any(|node| &node.id == id))
                .or_else(|| agreement_branches(current).first().map(|node| node.id.clone()))
                .unwrap_or_default(),
            None => held,
        }
    };
    let department_now = {
        let held = department_pick.read().clone();
        match &ready_workspace {
            Some(current)
                if agreement_departments(current, &branch_now)
                    .iter()
                    .any(|node| node.id == held) =>
            {
                held
            }
            Some(current) => current
                .scope_department_id
                .clone()
                .filter(|id| {
                    agreement_departments(current, &branch_now)
                        .iter()
                        .any(|node| &node.id == id)
                })
                .unwrap_or_default(),
            None => held,
        }
    };
    let customer_now = {
        let held = customer_pick.read().clone();
        match &ready_workspace {
            Some(current) if current.customers.iter().any(|row| row.id == held) => held,
            Some(current) => current
                .customers
                .first()
                .map(|row| row.id.clone())
                .unwrap_or_default(),
            None => held,
        }
    };
    let asset_now = {
        let held = asset_pick.read().clone();
        match &ready_workspace {
            Some(current)
                if agreement_assets(current, &branch_now)
                    .iter()
                    .any(|row| row.id == held) =>
            {
                held
            }
            _ => String::new(),
        }
    };
    let review_now = {
        let held = review_id_pick.read().clone();
        match &ready_workspace {
            Some(current) => current
                .agreements
                .iter()
                .filter(|row| agreement_review_open(row))
                .find(|row| row.id == held)
                .cloned()
                .or_else(|| {
                    current
                        .agreements
                        .iter()
                        .filter(|row| agreement_review_open(row))
                        .next()
                        .cloned()
                }),
            None => None,
        }
    };
    let review_action_now = {
        let held = review_action_pick.read().clone();
        match &review_now {
            Some(row) if agreement_actions(row).iter().any(|a| a.wire() == held) => held,
            Some(row) => agreement_actions(row)
                .first()
                .map(|action| action.wire().to_owned())
                .unwrap_or_default(),
            None => held,
        }
    };
    let agreement_replay_held_now = {
        let got = created.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = create_draft.read().clone();
        agreement_replay_held(held.as_ref(), &customer_now, error.as_ref()) && !workspace_stale
    };
    let agreement_review_locked_now = {
        let got = reviewed.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = review_draft.read().clone();
        let review_id = review_now
            .as_ref()
            .map(|row| row.id.clone())
            .unwrap_or_default();
        agreement_review_replay_held(held.as_ref(), &review_id, error.as_ref())
            && !workspace_stale
    };
    let retry_workspace = {
        let stale = workspace_stale;
        Callback::new(move |_: ()| {
            if stale {
                create_draft.set(None);
                create_key_error.set(None);
                review_draft.set(None);
                review_key_error.set(None);
                review_reason_text.set(String::new());
                branch_pick.set(String::new());
                department_pick.set(String::new());
                customer_pick.set(String::new());
                asset_pick.set(String::new());
                review_id_pick.set(String::new());
                review_action_pick.set(String::new());
            }
            let mut r = workspace;
            r.restart();
        })
    };
    let retry_created = Callback::new(move |_: ()| {
        let mut r = created;
        r.restart();
    });
    let retry_reviewed = Callback::new(move |_: ()| {
        let mut r = reviewed;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
        create_draft.set(None);
        create_key_error.set(None);
        review_draft.set(None);
        review_key_error.set(None);
        review_reason_text.set(String::new());
    });
    let handlers = AgreementHandlers {
        branch: Callback::new(move |value: String| {
            branch_pick.set(value);
            department_pick.set(String::new());
            asset_pick.set(String::new());
        }),
        department: Callback::new(move |value: String| department_pick.set(value)),
        customer: Callback::new(move |value: String| customer_pick.set(value)),
        asset: Callback::new(move |value: String| asset_pick.set(value)),
        title: Callback::new(move |value: String| title_text.set(value)),
        start: Callback::new(move |value: String| start_text.set(value)),
        end: Callback::new(move |value: String| end_text.set(value)),
        rate: Callback::new(move |value: String| rate_text.set(value)),
        warranty: Callback::new(move |value: String| warranty_text.set(value)),
        review_id: Callback::new(move |value: String| {
            review_id_pick.set(value);
            review_action_pick.set(String::new());
        }),
        review_action: Callback::new(move |value: String| review_action_pick.set(value)),
        review_reason: Callback::new(move |value: String| review_reason_text.set(value)),
        submit_create: {
            let current_workspace = ready_workspace.clone();
            let branch_now = branch_now.clone();
            let department_now = department_now.clone();
            let customer_now = customer_now.clone();
            let asset_now = asset_now.clone();
            let replay_for_submit = agreement_replay_held_now;
            let created_for_submit = created;
            Callback::new(move |_: ()| {
                if create_draft.read().is_some() && created_for_submit.pending() {
                    return;
                }
                if replay_for_submit {
                    create_key_error.set(None);
                    let mut r = created_for_submit;
                    r.restart();
                    return;
                }
                let Some(current) = current_workspace.clone() else {
                    return;
                };
                let title = title_text.read().clone();
                let start = start_text.read().clone();
                let end = end_text.read().clone();
                let rate = rate_text.read().clone();
                let warranty = warranty_text.read().clone();
                if !agreement_draft_ok(
                    &current, &branch_now, &department_now, &customer_now, &asset_now, &title,
                    &start, &end, &rate, &warranty,
                ) {
                    return;
                }
                let (Some(minor), Some(bps)) =
                    (agreement_minor_of(&rate), warranty_bps_of(&warranty))
                else {
                    return;
                };
                let Some(key) = intent_key() else {
                    create_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                create_key_error.set(None);
                create_draft.set(Some(AgreementDraft {
                    branch_id: branch_now.trim().to_owned(),
                    department_id: {
                        let trimmed = department_now.trim();
                        if trimmed.is_empty() {
                            None
                        } else {
                            Some(trimmed.to_owned())
                        }
                    },
                    customer_id: customer_now.trim().to_owned(),
                    asset_id: {
                        let trimmed = asset_now.trim();
                        if trimmed.is_empty() {
                            None
                        } else {
                            Some(trimmed.to_owned())
                        }
                    },
                    title: title.trim().to_owned(),
                    start_date: start.trim().to_owned(),
                    end_date: end.trim().to_owned(),
                    currency: agreement_currency_of(&current, &customer_now)
                        .trim()
                        .to_uppercase(),
                    visit_rate_minor: minor,
                    warranty_discount_bps: bps,
                    key,
                }));
            })
        },
        submit_review: {
            let current_review = review_now.clone();
            let action_now = review_action_now.clone();
            let replay_for_submit = agreement_review_locked_now;
            let saved_for_submit = reviewed;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    review_key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                if review_draft.read().is_some() && saved_for_submit.pending() {
                    return;
                }
                let Some(row) = current_review.clone() else {
                    return;
                };
                let reason = review_reason_text.read().clone();
                let Some(action) = agreement_actions(&row)
                    .into_iter()
                    .find(|candidate| candidate.wire() == action_now)
                else {
                    return;
                };
                if !row.can_review || !agreement_review_draft_ok(&reason) {
                    return;
                }
                let Some(key) = intent_key() else {
                    review_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                review_key_error.set(None);
                review_draft.set(Some(AgreementReviewDraft {
                    id: row.id.clone(),
                    action,
                    expected_version: row.version,
                    reason: reason.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry_create: retry_created,
        retry_review: retry_reviewed,
        retry_workspace,
        dismiss_create: Callback::new(move |_: ()| {
            create_draft.set(None);
            create_key_error.set(None);
        }),
        dismiss_review: Callback::new(move |_: ()| {
            review_draft.set(None);
            review_key_error.set(None);
            review_reason_text.set(String::new());
        }),
    };
    let got_created = created.read();
    let created_pending = *created.state().read() == UseResourceState::Pending;
    let (saving_create, saved_create, create_error) = match (*got_created).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (create_draft.read().is_some() && created_pending, None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (create_draft.read().is_some() && created_pending, None, None),
    };
    let got_reviewed = reviewed.read();
    let reviewed_pending = *reviewed.state().read() == UseResourceState::Pending;
    let (saving_review, saved_review, review_error) = match (*got_reviewed).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (review_draft.read().is_some() && reviewed_pending, None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (review_draft.read().is_some() && reviewed_pending, None, None),
    };
    let saved_create = if workspace_stale { None } else { saved_create };
    let create_error = if workspace_stale { None } else { create_error };
    let saved_review = if workspace_stale { None } else { saved_review };
    let review_error = if workspace_stale { None } else { review_error };
    rsx! {
        {agreement_view(
            &holding_slug,
            workspace_view,
            &branch_now,
            &department_now,
            &customer_now,
            &asset_now,
            &title_text.read().clone(),
            &start_text.read().clone(),
            &end_text.read().clone(),
            &rate_text.read().clone(),
            &warranty_text.read().clone(),
            &review_now.as_ref().map(|row| row.id.clone()).unwrap_or_default(),
            &review_action_now,
            &review_reason_text.read().clone(),
            saving_create,
            agreement_replay_held_now,
            saved_create.as_ref(),
            create_error.as_ref(),
            create_key_error.read().as_deref(),
            saving_review,
            agreement_review_locked_now,
            saved_review.as_ref(),
            review_error.as_ref(),
            review_key_error.read().as_deref(),
            handlers,
        )}
    }
}

pub struct PartsHandlers {
    pub chart: Callback<String>,
    pub currency: Callback<String>,
    pub account: Callback<(usize, String)>,
    pub reason: Callback<String>,
    pub existing_reason: Callback<String>,
    pub submit: Callback<()>,
    pub submit_existing: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_setup: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn parts_setup_view(
    setup_view: View<PartsSetup>,
    chart: &str,
    currency: &str,
    accounts: &[String],
    reason: &str,
    existing_reason: &str,
    saving: bool,
    locked: bool,
    saved: Option<&PartsReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: PartsHandlers,
) -> Element {
    let (approved_block, mapping_block, role_choices) = match &setup_view {
        View::Ready(current) => {
            let approved = match &current.approved_sales_defaults {
                Some(defaults) if current.available && current.configured != Some(true) => {
                    let chart_name = current
                        .charts
                        .iter()
                        .find(|row| row.id == defaults.chart_id)
                        .map(|row| row.name.clone())
                        .unwrap_or_else(|| defaults.chart_id.clone());
                    let tax = defaults
                        .tax_account_id
                        .as_deref()
                        .map(|id| parts_account_label(current, id))
                        .unwrap_or_else(|| "No VAT in the approved defaults".to_owned());
                    rsx! {
                        div { class: "svc-notice",
                            p { class: "svc-notice-title", "Independently approved Sales defaults" }
                            p { class: "svc-muted", "{defaults.id} · version {defaults.version}" }
                            p { class: "svc-muted", "{chart_name} · {defaults.currency}" }
                            p { class: "svc-muted", "Receivables: {parts_account_label(current, &defaults.receivable_account_id)}" }
                            p { class: "svc-muted", "Revenue: {parts_account_label(current, &defaults.revenue_account_id)}" }
                            p { class: "svc-muted", "Sales VAT: {tax}" }
                        }
                    }
                }
                _ => rsx! {},
            };
            let mapping = match &current.configuration {
                Some(saved_mapping) if current.available => {
                    let ids = saved_mapping.account_ids();
                    rsx! {
                        div { class: "svc-notice",
                            p { class: "svc-notice-title", "Saved mapping · read-only" }
                            p { class: "svc-muted", "{saved_mapping.currency}" }
                            for (index, role) in PARTS_ROLES.iter().enumerate() {
                                p { key: "{role.0}", class: "svc-muted", "{role.0}: {parts_account_label(current, ids[index])}" }
                            }
                        }
                    }
                }
                _ => rsx! {},
            };
            let choices = PARTS_ROLES
                .iter()
                .enumerate()
                .map(|(index, role)| {
                    (
                        index,
                        role.0,
                        account_choices(current, chart, currency, role.1, role.2),
                    )
                })
                .collect::<Vec<_>>();
            (approved, mapping, choices)
        }
        _ => (rsx! {}, rsx! {}, Vec::new()),
    };
    rsx! {
        section { class: "svc-card", aria_label: "Service parts accounts",
            h2 { class: "svc-h2", "Service parts accounts" }
            p { class: "svc-muted", "Prepare Service parts accounts before the first parts reservation. This uses the original Company Finance permissions." }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · {done.id}" }
                    p { class: "svc-muted", "Refresh to reload the saved mapping." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh parts setup" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            {approved_block}
            {mapping_block}
            match setup_view {
                View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                View::Fail(setup_error) => fail_block(setup_error, h.retry_setup),
                View::Ready(setup) => {
                    if !setup.available {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "{parts_unavailable_text(setup.unavailable_reason.as_deref())}" }
                            }
                        }
                    } else if saved.is_some() {
                        rsx! { p { class: "svc-muted", "This parts setup has been saved. Refresh to reload the saved mapping." } }
                    } else if parts_configure_open(setup) {
                        rsx! {
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-parts-chart", "Actual chart" }
                                    select {
                                        id: "svc-parts-chart",
                                        class: "svc-input",
                                        value: "{chart}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.chart.call(event.value()),
                                        option { value: "", "Choose an actual chart" }
                                        for row in setup.charts.clone() {
                                            option { key: "{row.id}", value: "{row.id}", "{row.name} · {row.base_currency}" }
                                        }
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-parts-currency", "Document currency" }
                                    input {
                                        id: "svc-parts-currency",
                                        class: "svc-input",
                                        r#type: "text",
                                        maxlength: "3",
                                        placeholder: "THB",
                                        value: "{currency}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.currency.call(event.value()),
                                    }
                                }
                                for (index, label, choices) in role_choices.clone() {
                                    div { key: "{label}", class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-parts-account-{index}", "{label}" }
                                        select {
                                            id: "svc-parts-account-{index}",
                                            class: "svc-input",
                                            value: "{accounts.get(index).cloned().unwrap_or_default()}",
                                            disabled: saving || locked,
                                            onchange: move |event| h.account.call((index, event.value())),
                                            option { value: "", "Choose an actual account" }
                                            for account in choices {
                                                option { key: "{account.id}", value: "{account.id}", "{account.code} · {account.name}" }
                                            }
                                        }
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-parts-reason", "Reviewed reason" }
                                    input {
                                        id: "svc-parts-reason",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Reviewed reason",
                                        value: "{reason}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.reason.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || (!locked && !parts_draft_ok(setup, chart, currency, accounts, reason)),
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else if locked { "Try again" } else { "Save parts mapping" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    } else if parts_confirm_open(setup) {
                        rsx! {
                            p { class: "svc-muted", "An existing mapping is present. Review the saved mapping above, then explicitly confirm it for Service parts. No replacement mapping is created." }
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-parts-existing-reason", "Reviewed reason" }
                                    input {
                                        id: "svc-parts-existing-reason",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Reviewed reason",
                                        value: "{existing_reason}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.existing_reason.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || (!locked && !existing_draft_ok(existing_reason)),
                                    onclick: move |_| h.submit_existing.call(()),
                                    if saving { "Saving…" } else if locked { "Try again" } else { "Confirm existing mapping" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    } else if setup.configuration.is_some() {
                        rsx! {
                            if let Some(unavailable) = setup.unavailable_reason.as_deref() {
                                div { class: "svc-notice",
                                    p { class: "svc-muted", "{parts_unavailable_text(Some(unavailable))}" }
                                }
                            }
                            if parts_existing_pending(setup) {
                                div { class: "svc-notice",
                                    p { class: "svc-muted", "An existing mapping is present. Review and explicitly confirm it for Service parts; no replacement mapping is created." }
                                }
                            }
                            p { class: "svc-muted", "This mapping is read-only. Refresh to reload parts setup." }
                        }
                    } else {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "{parts_unavailable_text(setup.unavailable_reason.as_deref())}" }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh parts setup" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PartsWant {
    Configure(SetupDraft),
    Confirm(ExistingDraft),
}

#[allow(non_snake_case)]
pub fn PartsSetupScreen(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}parts-setup", scope_key(&holding_slug, &port));
    rsx! {
        PartsSetupBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn PartsSetupBodyView(port: SvcPort, holding_slug: String) -> Element {
    parts_setup_body(port.0, holding_slug)
}

fn parts_setup_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let setup = use_resource(move || {
        let p = first.clone();
        async move { p.get_parts_setup().await }
    });
    let mut chart_pick = use_signal(String::new);
    let mut currency_text = use_signal(String::new);
    let mut account_picks = use_signal(|| vec![String::new(); 9]);
    let mut reason_text = use_signal(String::new);
    let mut existing_reason_text = use_signal(String::new);
    let mut parts_draft = use_signal(|| None::<PartsWant>);
    let mut parts_key_error = use_signal(|| None::<String>);
    let second = port.clone();
    let saved = use_resource(move || {
        let p = second.clone();
        async move {
            let current = parts_draft.read().clone();
            match current {
                Some(PartsWant::Configure(want)) => p
                    .configure_parts_setup(
                        want.expected_version,
                        &want.context_key,
                        &want.mapping,
                        &want.reason,
                        want.sales_defaults.as_ref(),
                        &want.key,
                    )
                    .await
                    .map(Some),
                Some(PartsWant::Confirm(want)) => p
                    .confirm_parts_setup(
                        want.expected_version,
                        &want.context_key,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got_setup = setup.read();
    let setup_view = view((*got_setup).as_ref());
    let ready_configure = match &setup_view {
        View::Ready(current) if parts_configure_open(current) => Some((*current).clone()),
        _ => None,
    };
    let ready_confirm = match &setup_view {
        View::Ready(current) if parts_confirm_open(current) => Some((*current).clone()),
        _ => None,
    };
    let parts_locked_now = {
        let got = saved.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = parts_draft.read().clone();
        let context_key = match &setup_view {
            View::Ready(current) => current.context_key.clone().unwrap_or_default(),
            _ => String::new(),
        };
        parts_replay_held(held.as_ref(), &context_key, error.as_ref())
    };
    let chart_now = {
        let held = chart_pick.read().clone();
        match &setup_view {
            View::Ready(current) if current.charts.iter().any(|row| row.id == held) => held,
            View::Ready(current) => current
                .charts
                .first()
                .map(|row| row.id.clone())
                .unwrap_or_default(),
            _ => held,
        }
    };
    let retry_setup = Callback::new(move |_: ()| {
        let mut r = setup;
        r.restart();
    });
    let retry_saved = Callback::new(move |_: ()| {
        let mut r = saved;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = setup;
        r.restart();
        parts_draft.set(None);
        parts_key_error.set(None);
        chart_pick.set(String::new());
        currency_text.set(String::new());
        account_picks.set(vec![String::new(); 9]);
        reason_text.set(String::new());
        existing_reason_text.set(String::new());
    });
    let handlers = PartsHandlers {
        chart: Callback::new(move |value: String| {
            chart_pick.set(value);
            account_picks.set(vec![String::new(); 9]);
        }),
        currency: Callback::new(move |value: String| {
            currency_text.set(value.to_uppercase());
        }),
        account: Callback::new(move |(index, value): (usize, String)| {
            let mut next = account_picks.read().clone();
            if index < next.len() {
                next[index] = value;
                account_picks.set(next);
            }
        }),
        reason: Callback::new(move |value: String| reason_text.set(value)),
        existing_reason: Callback::new(move |value: String| {
            existing_reason_text.set(value)
        }),
        submit: {
            let current_setup = ready_configure.clone();
            let chart_now = chart_now.clone();
            let replay_for_submit = parts_locked_now;
            let saved_for_submit = saved;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    parts_key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                if parts_draft.read().is_some() && saved_for_submit.pending() {
                    return;
                }
                let Some(current) = current_setup.clone() else {
                    return;
                };
                let currency = currency_text.read().clone();
                let accounts = account_picks.read().clone();
                let reason = reason_text.read().clone();
                if !parts_draft_ok(&current, &chart_now, &currency, &accounts, &reason) {
                    return;
                }
                let Some(context_key) = current.context_key.clone() else {
                    return;
                };
                let Some(key) = intent_key() else {
                    parts_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                parts_key_error.set(None);
                let mut mapping = PartsMapping {
                    chart_id: chart_now.clone(),
                    currency: currency.trim().to_owned(),
                    receivable_account_id: String::new(),
                    payable_account_id: String::new(),
                    revenue_account_id: String::new(),
                    inventory_account_id: String::new(),
                    clearing_account_id: String::new(),
                    cogs_account_id: String::new(),
                    input_tax_account_id: String::new(),
                    output_tax_account_id: String::new(),
                    cash_account_id: String::new(),
                };
                for (index, picked) in accounts.iter().enumerate() {
                    mapping.set_account(index, picked);
                }
                parts_draft.set(Some(PartsWant::Configure(SetupDraft {
                    expected_version: 0,
                    context_key,
                    mapping,
                    reason: reason.trim().to_owned(),
                    sales_defaults: current.expected_sales_defaults.clone(),
                    key,
                })));
            })
        },
        submit_existing: {
            let current_setup = ready_confirm.clone();
            let replay_for_submit = parts_locked_now;
            let saved_for_submit = saved;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    parts_key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                if parts_draft.read().is_some() && saved_for_submit.pending() {
                    return;
                }
                let Some(current) = current_setup.clone() else {
                    return;
                };
                let reason = existing_reason_text.read().clone();
                if !existing_draft_ok(&reason) {
                    return;
                }
                let Some(context_key) = current.context_key.clone() else {
                    return;
                };
                let Some(key) = intent_key() else {
                    parts_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                parts_key_error.set(None);
                parts_draft.set(Some(PartsWant::Confirm(ExistingDraft {
                    expected_version: 0,
                    context_key,
                    reason: reason.trim().to_owned(),
                    key,
                })));
            })
        },
        refresh,
        retry: retry_saved,
        retry_setup,
        dismiss: Callback::new(move |_: ()| {
            parts_draft.set(None);
            parts_key_error.set(None);
        }),
    };
    let got_saved = saved.read();
    let (saving, done, save_error) = match (*got_saved).as_ref() {
        Some(Ok(Some(receipt))) => (false, Some(receipt.clone()), None),
        Some(Ok(None)) => (parts_draft.read().is_some(), None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (parts_draft.read().is_some(), None, None),
    };
    let _ = holding_slug;
    rsx! {
        {parts_setup_view(
            setup_view,
            &chart_now,
            &currency_text.read().clone(),
            &account_picks.read().clone(),
            &reason_text.read().clone(),
            &existing_reason_text.read().clone(),
            saving,
            parts_locked_now,
            done.as_ref(),
            save_error.as_ref(),
            parts_key_error.read().as_deref(),
            handlers,
        )}
    }
}

pub struct PrereqHandlers {
    pub chart_name: Callback<String>,
    pub chart_currency: Callback<String>,
    pub chart_basis: Callback<String>,
    pub submit_chart: Callback<()>,
    pub acct_chart: Callback<String>,
    pub acct_code: Callback<String>,
    pub acct_name: Callback<String>,
    pub acct_category: Callback<String>,
    pub acct_parent: Callback<String>,
    pub acct_currency: Callback<String>,
    pub acct_control_kind: Callback<String>,
    pub submit_account: Callback<()>,
    pub period_name: Callback<String>,
    pub period_start: Callback<String>,
    pub period_end: Callback<String>,
    pub submit_period: Callback<()>,
    pub rate_currency: Callback<String>,
    pub rate_date: Callback<String>,
    pub rate_value: Callback<String>,
    pub rate_note: Callback<String>,
    pub submit_rate: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_setup: Callback<()>,
    pub dismiss: Callback<()>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PrereqForm {
    chart_name: String,
    chart_currency: String,
    chart_basis: String,
    acct_chart: String,
    acct_code: String,
    acct_name: String,
    acct_category: String,
    acct_parent: String,
    acct_currency: String,
    acct_control_kind: String,
    period_name: String,
    period_start: String,
    period_end: String,
    rate_currency: String,
    rate_date: String,
    rate_value: String,
    rate_note: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PrereqWant {
    Chart(PrereqChartDraft),
    Account(PrereqAccountDraft),
    Period(PrereqPeriodDraft),
    Rate(PrereqRateDraft),
}

pub fn prereq_replay_locks(
    want: Option<&PrereqWant>,
    context_key: &str,
    error: Option<&ServiceError>,
    charts: &[PartsChart],
) -> [bool; 4] {
    let mut locks = [false; 4];
    match want {
        Some(PrereqWant::Chart(draft)) => {
            locks[0] = prereq_chart_replay_held(Some(draft), context_key, error);
        }
        Some(PrereqWant::Account(draft)) => {
            locks[1] = prereq_account_replay_held(Some(draft), context_key, error)
                && charts.iter().any(|chart| chart.id == draft.chart_id);
        }
        Some(PrereqWant::Period(draft)) => {
            locks[2] = prereq_period_replay_held(Some(draft), context_key, error);
        }
        Some(PrereqWant::Rate(draft)) => {
            locks[3] = prereq_rate_replay_held(Some(draft), context_key, error);
        }
        None => {}
    }
    locks
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PrereqSaved {
    Chart(PrereqChartReceipt),
    Account(PrereqAccountReceipt),
    Period(PrereqPeriodReceipt),
    Rate(PrereqRateReceipt),
}

impl PrereqSaved {
    fn line(&self) -> String {
        match self {
            PrereqSaved::Chart(done) => format!(
                "Chart saved · {} · {} · {}",
                done.name, done.base_currency, done.accounting_basis
            ),
            PrereqSaved::Account(done) => format!(
                "Account saved · {} {} · {}",
                done.code, done.name, done.currency
            ),
            PrereqSaved::Period(done) => format!(
                "Period saved · {} · {} to {}",
                done.name, done.start_date, done.end_date
            ),
            PrereqSaved::Rate(done) => format!(
                "Rate confirmed · {} · {} per USD · {}",
                done.currency, done.currency_per_usd, done.effective_date
            ),
        }
    }
}

fn prereq_lists(prereqs: &PartsPrerequisites) -> Element {
    if !prereqs.available {
        return rsx! {};
    }
    rsx! {
        div { class: "svc-notice",
            p { class: "svc-notice-title", "Charts, accounts, periods and rates" }
            if prereqs.charts.is_empty() {
                p { class: "svc-muted", "No chart yet." }
            }
            for chart in prereqs.charts.clone() {
                p { key: "chart-{chart.id}", class: "svc-muted", "{chart.name} · {chart.base_currency}" }
            }
            if prereqs.accounts.is_empty() {
                p { class: "svc-muted", "No account yet." }
            }
            for account in prereqs.accounts.clone() {
                p { key: "account-{account.id}", class: "svc-muted", "{account.code} · {account.name} · {account.category} · {account.currency} · {account.control_kind}" }
            }
            if prereqs.periods.is_empty() {
                p { class: "svc-muted", "No period yet." }
            }
            for period in prereqs.periods.clone() {
                p { key: "period-{period.id}", class: "svc-muted", "{period.name} · {period.start_date} to {period.end_date} · {period.state}" }
            }
            if prereqs.rates.is_empty() {
                p { class: "svc-muted", "No confirmed rate yet." }
            }
            for rate in prereqs.rates.clone() {
                p { key: "rate-{rate.id}", class: "svc-muted", "{rate.currency} · {rate.currency_per_usd} per USD · {rate.effective_date}" }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn prereq_view(
    setup_view: View<PartsPrerequisites>,
    form: &PrereqForm,
    saving: bool,
    locked: [bool; 4],
    saved: Option<&PrereqSaved>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: PrereqHandlers,
) -> Element {
    rsx! {
        section { class: "svc-card", aria_label: "Service parts prerequisites",
            h2 { class: "svc-h2", "Service parts prerequisites" }
            p { class: "svc-muted", "Create the chart, accounts, posting period and exchange rate that Service parts setup needs. This uses the original Company Finance permissions." }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.line()}" }
                    p { class: "svc-muted", "Refresh to reload the saved prerequisites." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh prerequisites" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match setup_view {
                View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                View::Fail(setup_error) => fail_block(setup_error, h.retry_setup),
                View::Ready(prereqs) => {
                    rsx! {
                        {prereq_lists(prereqs)}
                        if !prereqs.available {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "{prereq_unavailable_text(prereqs.unavailable_reason.as_deref())}" }
                            }
                        } else if saved.is_some() {
                            p { class: "svc-muted", "This prerequisite has been saved. Refresh to reload prerequisites." }
                        } else {
                            if prereq_chart_open(prereqs) {
                                div { class: "svc-form",
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-chart-name", "Chart name" }
                                        input {
                                            id: "svc-prereq-chart-name",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "Main Chart",
                                            value: "{form.chart_name}",
                                            disabled: saving || locked[0],
                                            oninput: move |event| h.chart_name.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-chart-currency", "Base currency" }
                                        input {
                                            id: "svc-prereq-chart-currency",
                                            class: "svc-input",
                                            r#type: "text",
                                            maxlength: "3",
                                            placeholder: "THB",
                                            value: "{form.chart_currency}",
                                            disabled: saving || locked[0],
                                            oninput: move |event| h.chart_currency.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-chart-basis", "Accounting basis (optional)" }
                                        input {
                                            id: "svc-prereq-chart-basis",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "IFRS",
                                            value: "{form.chart_basis}",
                                            disabled: saving || locked[0],
                                            oninput: move |event| h.chart_basis.call(event.value()),
                                        }
                                    }
                                }
                                div { class: "svc-actions",
                                    button {
                                        class: "svc-btn",
                                        disabled: saving || (!locked[0] && !prereq_chart_ok(&form.chart_name, &form.chart_currency, &form.chart_basis)),
                                        onclick: move |_| h.submit_chart.call(()),
                                        if saving { "Saving…" } else if locked[0] { "Try again" } else { "Create chart" }
                                    }
                                }
                            }
                            if prereq_account_open(prereqs) {
                                div { class: "svc-form",
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-account-chart", "Chart" }
                                        select {
                                            id: "svc-prereq-account-chart",
                                            class: "svc-input",
                                            value: "{form.acct_chart}",
                                            disabled: saving || locked[1],
                                            onchange: move |event| h.acct_chart.call(event.value()),
                                            option { value: "", "Choose a chart" }
                                            for chart in prereqs.charts.clone() {
                                                option { key: "{chart.id}", value: "{chart.id}", "{chart.name} · {chart.base_currency}" }
                                            }
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-account-code", "Account code" }
                                        input {
                                            id: "svc-prereq-account-code",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "1100",
                                            value: "{form.acct_code}",
                                            disabled: saving || locked[1],
                                            oninput: move |event| h.acct_code.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-account-name", "Account name" }
                                        input {
                                            id: "svc-prereq-account-name",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "Receivables",
                                            value: "{form.acct_name}",
                                            disabled: saving || locked[1],
                                            oninput: move |event| h.acct_name.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-account-category", "Category" }
                                        select {
                                            id: "svc-prereq-account-category",
                                            class: "svc-input",
                                            value: "{form.acct_category}",
                                            disabled: saving || locked[1],
                                            onchange: move |event| h.acct_category.call(event.value()),
                                            option { value: "", "Choose a category" }
                                            for category in ["asset", "liability", "equity", "revenue", "expense", "other_income", "other_expense"] {
                                                option { key: "{category}", value: "{category}", "{category}" }
                                            }
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-account-parent", "Parent account id (optional)" }
                                        input {
                                            id: "svc-prereq-account-parent",
                                            class: "svc-input",
                                            r#type: "text",
                                            value: "{form.acct_parent}",
                                            disabled: saving || locked[1],
                                            oninput: move |event| h.acct_parent.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-account-currency", "Currency (optional)" }
                                        input {
                                            id: "svc-prereq-account-currency",
                                            class: "svc-input",
                                            r#type: "text",
                                            maxlength: "3",
                                            placeholder: "Chart currency",
                                            value: "{form.acct_currency}",
                                            disabled: saving || locked[1],
                                            oninput: move |event| h.acct_currency.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-account-kind", "Control kind" }
                                        select {
                                            id: "svc-prereq-account-kind",
                                            class: "svc-input",
                                            value: "{form.acct_control_kind}",
                                            disabled: saving || locked[1],
                                            onchange: move |event| h.acct_control_kind.call(event.value()),
                                            option { value: "", "Choose a control role" }
                                            for kind in ["none", "receivable", "payable", "bank"] {
                                                option { key: "{kind}", value: "{kind}", "{kind}" }
                                            }
                                        }
                                    }
                                }
                                div { class: "svc-actions",
                                    button {
                                        class: "svc-btn",
                                        disabled: saving || (!locked[1] && !prereq_account_ok(prereqs, &form.acct_chart, &form.acct_code, &form.acct_name, &form.acct_category, &form.acct_parent, &form.acct_currency, &form.acct_control_kind)),
                                        onclick: move |_| h.submit_account.call(()),
                                        if saving { "Saving…" } else if locked[1] { "Try again" } else { "Create account" }
                                    }
                                }
                            }
                            if prereq_period_open(prereqs) {
                                div { class: "svc-form",
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-period-name", "Period name" }
                                        input {
                                            id: "svc-prereq-period-name",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "2026-01",
                                            value: "{form.period_name}",
                                            disabled: saving || locked[2],
                                            oninput: move |event| h.period_name.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-period-start", "Start date" }
                                        input {
                                            id: "svc-prereq-period-start",
                                            class: "svc-input",
                                            r#type: "text",
                                            maxlength: "10",
                                            placeholder: "2026-01-01",
                                            value: "{form.period_start}",
                                            disabled: saving || locked[2],
                                            oninput: move |event| h.period_start.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-period-end", "End date" }
                                        input {
                                            id: "svc-prereq-period-end",
                                            class: "svc-input",
                                            r#type: "text",
                                            maxlength: "10",
                                            placeholder: "2026-01-31",
                                            value: "{form.period_end}",
                                            disabled: saving || locked[2],
                                            oninput: move |event| h.period_end.call(event.value()),
                                        }
                                    }
                                }
                                div { class: "svc-actions",
                                    button {
                                        class: "svc-btn",
                                        disabled: saving || (!locked[2] && !prereq_period_ok(&form.period_name, &form.period_start, &form.period_end)),
                                        onclick: move |_| h.submit_period.call(()),
                                        if saving { "Saving…" } else if locked[2] { "Try again" } else { "Create period" }
                                    }
                                }
                            }
                            if prereq_rate_open(prereqs) {
                                div { class: "svc-form",
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-rate-currency", "Currency" }
                                        input {
                                            id: "svc-prereq-rate-currency",
                                            class: "svc-input",
                                            r#type: "text",
                                            maxlength: "3",
                                            placeholder: "THB",
                                            value: "{form.rate_currency}",
                                            disabled: saving || locked[3],
                                            oninput: move |event| h.rate_currency.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-rate-date", "Effective date" }
                                        input {
                                            id: "svc-prereq-rate-date",
                                            class: "svc-input",
                                            r#type: "text",
                                            maxlength: "10",
                                            placeholder: "2026-01-01",
                                            value: "{form.rate_date}",
                                            disabled: saving || locked[3],
                                            oninput: move |event| h.rate_date.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-rate-value", "Currency per USD" }
                                        input {
                                            id: "svc-prereq-rate-value",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "35.5",
                                            value: "{form.rate_value}",
                                            disabled: saving || locked[3],
                                            oninput: move |event| h.rate_value.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-rate-note", "Note (optional)" }
                                        input {
                                            id: "svc-prereq-rate-note",
                                            class: "svc-input",
                                            r#type: "text",
                                            value: "{form.rate_note}",
                                            disabled: saving || locked[3],
                                            oninput: move |event| h.rate_note.call(event.value()),
                                        }
                                    }
                                }
                                div { class: "svc-actions",
                                    button {
                                        class: "svc-btn",
                                        disabled: saving || (!locked[3] && !prereq_rate_ok(&form.rate_currency, &form.rate_date, &form.rate_value, &form.rate_note)),
                                        onclick: move |_| h.submit_rate.call(()),
                                        if saving { "Saving…" } else if locked[3] { "Try again" } else { "Confirm rate" }
                                    }
                                }
                            }
                            if !prereq_chart_open(prereqs)
                                && !prereq_account_open(prereqs)
                                && !prereq_period_open(prereqs)
                                && !prereq_rate_open(prereqs)
                            {
                                div { class: "svc-notice",
                                    p { class: "svc-notice-title", "View only" }
                                    p { class: "svc-muted", "{prereq_unavailable_text(prereqs.unavailable_reason.as_deref())}" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh prerequisites" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PartsPrerequisitesScreen(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}parts-prereqs", scope_key(&holding_slug, &port));
    rsx! {
        PartsPrerequisitesBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn PartsPrerequisitesBodyView(port: SvcPort, holding_slug: String) -> Element {
    parts_prerequisites_body(port.0, holding_slug)
}

fn parts_prerequisites_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let prereqs = use_resource(move || {
        let p = first.clone();
        async move { p.get_parts_prerequisites().await }
    });
    let mut chart_name = use_signal(String::new);
    let mut chart_currency = use_signal(String::new);
    let mut chart_basis = use_signal(String::new);
    let mut acct_chart_pick = use_signal(String::new);
    let mut acct_code = use_signal(String::new);
    let mut acct_name = use_signal(String::new);
    let mut acct_category = use_signal(String::new);
    let mut acct_parent = use_signal(String::new);
    let mut acct_currency = use_signal(String::new);
    let mut acct_control_kind = use_signal(String::new);
    let mut period_name = use_signal(String::new);
    let mut period_start = use_signal(String::new);
    let mut period_end = use_signal(String::new);
    let mut rate_currency = use_signal(String::new);
    let mut rate_date = use_signal(String::new);
    let mut rate_value = use_signal(String::new);
    let mut rate_note = use_signal(String::new);
    let mut want_draft = use_signal(|| None::<PrereqWant>);
    let mut key_error = use_signal(|| None::<String>);
    let second = port.clone();
    let saved = use_resource(move || {
        let p = second.clone();
        async move {
            match want_draft.read().clone() {
                Some(PrereqWant::Chart(want)) => p
                    .create_parts_chart(
                        &want.context_key,
                        &want.name,
                        &want.base_currency,
                        want.accounting_basis.as_deref(),
                        &want.key,
                    )
                    .await
                    .map(|done| Some(PrereqSaved::Chart(done))),
                Some(PrereqWant::Account(want)) => p
                    .create_parts_account(
                        &want.context_key,
                        &want.chart_id,
                        &want.code,
                        &want.name,
                        &want.category,
                        want.parent_id.as_deref(),
                        want.currency.as_deref(),
                        want.is_control,
                        Some(&want.control_kind),
                        &want.key,
                    )
                    .await
                    .map(|done| Some(PrereqSaved::Account(done))),
                Some(PrereqWant::Period(want)) => p
                    .create_parts_period(
                        &want.context_key,
                        &want.name,
                        &want.start_date,
                        &want.end_date,
                        &want.key,
                    )
                    .await
                    .map(|done| Some(PrereqSaved::Period(done))),
                Some(PrereqWant::Rate(want)) => p
                    .confirm_parts_rate(
                        &want.context_key,
                        &want.currency,
                        &want.effective_date,
                        &want.currency_per_usd,
                        want.note.as_deref(),
                        &want.key,
                    )
                    .await
                    .map(|done| Some(PrereqSaved::Rate(done))),
                None => Ok(None),
            }
        }
    });
    let got_prereqs = prereqs.read();
    let setup_view = view((*got_prereqs).as_ref());
    let ready = match &setup_view {
        View::Ready(current) => Some((*current).clone()),
        _ => None,
    };
    let acct_chart_now = {
        let held = acct_chart_pick.read().clone();
        match &setup_view {
            View::Ready(current) if current.charts.iter().any(|row| row.id == held) => held,
            View::Ready(current) => current
                .charts
                .first()
                .map(|row| row.id.clone())
                .unwrap_or_default(),
            _ => held,
        }
    };
    let prereq_locks = {
        let got = saved.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = want_draft.read().clone();
        let context_key = ready
            .as_ref()
            .and_then(|row| row.context_key.clone())
            .unwrap_or_default();
        let charts = ready
            .as_ref()
            .map(|row| row.charts.clone())
            .unwrap_or_default();
        prereq_replay_locks(held.as_ref(), &context_key, error.as_ref(), &charts)
    };
    let retry_setup = Callback::new(move |_: ()| {
        let mut r = prereqs;
        r.restart();
    });
    let retry_saved = Callback::new(move |_: ()| {
        let mut r = saved;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = prereqs;
        r.restart();
        want_draft.set(None);
        key_error.set(None);
        chart_name.set(String::new());
        chart_currency.set(String::new());
        chart_basis.set(String::new());
        acct_chart_pick.set(String::new());
        acct_code.set(String::new());
        acct_name.set(String::new());
        acct_category.set(String::new());
        acct_parent.set(String::new());
        acct_currency.set(String::new());
        acct_control_kind.set(String::new());
        period_name.set(String::new());
        period_start.set(String::new());
        period_end.set(String::new());
        rate_currency.set(String::new());
        rate_date.set(String::new());
        rate_value.set(String::new());
        rate_note.set(String::new());
    });
    let key_fail = Callback::new(move |_: ()| {
        key_error.set(Some(
            "A secure submission key could not be created. Try again.".to_owned(),
        ));
    });
    let handlers = PrereqHandlers {
        chart_name: Callback::new(move |value: String| chart_name.set(value)),
        chart_currency: Callback::new(move |value: String| {
            chart_currency.set(value.to_uppercase())
        }),
        chart_basis: Callback::new(move |value: String| chart_basis.set(value)),
        submit_chart: {
            let current = ready.clone();
            let replay_for_submit = prereq_locks[0];
            let saved_for_submit = saved;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                let Some(current) = current.clone().filter(|row| prereq_chart_open(row)) else {
                    return;
                };
                let name = chart_name.read().clone();
                let currency = chart_currency.read().clone();
                let basis = chart_basis.read().clone();
                if !prereq_chart_ok(&name, &currency, &basis) {
                    return;
                }
                let Some(context_key) = current.context_key.clone() else {
                    return;
                };
                let Some(key) = intent_key() else {
                    key_fail.call(());
                    return;
                };
                key_error.set(None);
                want_draft.set(Some(PrereqWant::Chart(PrereqChartDraft {
                    context_key,
                    name: name.trim().to_owned(),
                    base_currency: currency.trim().to_uppercase(),
                    accounting_basis: if basis.trim().is_empty() {
                        None
                    } else {
                        Some(basis.trim().to_owned())
                    },
                    key,
                })));
            })
        },
        acct_chart: Callback::new(move |value: String| acct_chart_pick.set(value)),
        acct_code: Callback::new(move |value: String| acct_code.set(value)),
        acct_name: Callback::new(move |value: String| acct_name.set(value)),
        acct_category: Callback::new(move |value: String| acct_category.set(value)),
        acct_parent: Callback::new(move |value: String| acct_parent.set(value)),
        acct_currency: Callback::new(move |value: String| {
            acct_currency.set(value.to_uppercase())
        }),
        acct_control_kind: Callback::new(move |value: String| acct_control_kind.set(value)),
        submit_account: {
            let current = ready.clone();
            let chart_now = acct_chart_now.clone();
            let replay_for_submit = prereq_locks[1];
            let saved_for_submit = saved;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                let Some(current) = current.clone().filter(|row| prereq_account_open(row)) else {
                    return;
                };
                let code = acct_code.read().clone();
                let name = acct_name.read().clone();
                let category = acct_category.read().clone();
                let parent = acct_parent.read().clone();
                let currency = acct_currency.read().clone();
                let kind = acct_control_kind.read().clone();
                if !prereq_account_ok(
                    &current, &chart_now, &code, &name, &category, &parent, &currency, &kind,
                ) {
                    return;
                }
                let Some(context_key) = current.context_key.clone() else {
                    return;
                };
                let Some(key) = intent_key() else {
                    key_fail.call(());
                    return;
                };
                key_error.set(None);
                want_draft.set(Some(PrereqWant::Account(PrereqAccountDraft {
                    context_key,
                    chart_id: chart_now.clone(),
                    code: code.trim().to_owned(),
                    name: name.trim().to_owned(),
                    category,
                    parent_id: if parent.trim().is_empty() {
                        None
                    } else {
                        Some(parent.trim().to_owned())
                    },
                    currency: if currency.trim().is_empty() {
                        None
                    } else {
                        Some(currency.trim().to_uppercase())
                    },
                    is_control: prereq_account_is_control(&kind),
                    control_kind: kind,
                    key,
                })));
            })
        },
        period_name: Callback::new(move |value: String| period_name.set(value)),
        period_start: Callback::new(move |value: String| period_start.set(value)),
        period_end: Callback::new(move |value: String| period_end.set(value)),
        submit_period: {
            let current = ready.clone();
            let replay_for_submit = prereq_locks[2];
            let saved_for_submit = saved;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                let Some(current) = current.clone().filter(|row| prereq_period_open(row)) else {
                    return;
                };
                let name = period_name.read().clone();
                let start = period_start.read().clone();
                let end = period_end.read().clone();
                if !prereq_period_ok(&name, &start, &end) {
                    return;
                }
                let Some(context_key) = current.context_key.clone() else {
                    return;
                };
                let Some(key) = intent_key() else {
                    key_fail.call(());
                    return;
                };
                key_error.set(None);
                want_draft.set(Some(PrereqWant::Period(PrereqPeriodDraft {
                    context_key,
                    name: name.trim().to_owned(),
                    start_date: start,
                    end_date: end,
                    key,
                })));
            })
        },
        rate_currency: Callback::new(move |value: String| {
            rate_currency.set(value.to_uppercase())
        }),
        rate_date: Callback::new(move |value: String| rate_date.set(value)),
        rate_value: Callback::new(move |value: String| rate_value.set(value)),
        rate_note: Callback::new(move |value: String| rate_note.set(value)),
        submit_rate: {
            let current = ready.clone();
            let replay_for_submit = prereq_locks[3];
            let saved_for_submit = saved;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                let Some(current) = current.clone().filter(|row| prereq_rate_open(row)) else {
                    return;
                };
                let currency = rate_currency.read().clone();
                let date = rate_date.read().clone();
                let value = rate_value.read().clone();
                let note = rate_note.read().clone();
                if !prereq_rate_ok(&currency, &date, &value, &note) {
                    return;
                }
                let Some(context_key) = current.context_key.clone() else {
                    return;
                };
                let Some(key) = intent_key() else {
                    key_fail.call(());
                    return;
                };
                key_error.set(None);
                want_draft.set(Some(PrereqWant::Rate(PrereqRateDraft {
                    context_key,
                    currency,
                    effective_date: date,
                    currency_per_usd: value,
                    note: if note.trim().is_empty() {
                        None
                    } else {
                        Some(note.trim().to_owned())
                    },
                    key,
                })));
            })
        },
        refresh,
        retry: retry_saved,
        retry_setup,
        dismiss: Callback::new(move |_: ()| {
            want_draft.set(None);
            key_error.set(None);
        }),
    };
    let got_saved = saved.read();
    let (saving, done, save_error) = match (*got_saved).as_ref() {
        Some(Ok(Some(receipt))) => (false, Some(receipt.clone()), None),
        Some(Ok(None)) => (want_draft.read().is_some(), None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (want_draft.read().is_some(), None, None),
    };
    let _ = holding_slug;
    let form = PrereqForm {
        chart_name: chart_name.read().clone(),
        chart_currency: chart_currency.read().clone(),
        chart_basis: chart_basis.read().clone(),
        acct_chart: acct_chart_now,
        acct_code: acct_code.read().clone(),
        acct_name: acct_name.read().clone(),
        acct_category: acct_category.read().clone(),
        acct_parent: acct_parent.read().clone(),
        acct_currency: acct_currency.read().clone(),
        acct_control_kind: acct_control_kind.read().clone(),
        period_name: period_name.read().clone(),
        period_start: period_start.read().clone(),
        period_end: period_end.read().clone(),
        rate_currency: rate_currency.read().clone(),
        rate_date: rate_date.read().clone(),
        rate_value: rate_value.read().clone(),
        rate_note: rate_note.read().clone(),
    };
    rsx! {
        {prereq_view(
            setup_view,
            &form,
            saving,
            prereq_locks,
            done.as_ref(),
            save_error.as_ref(),
            key_error.read().as_deref(),
            handlers,
        )}
    }
}

#[allow(non_snake_case)]
pub fn ServiceSettingsScreen(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}service-settings", scope_key(&holding_slug, &port));
    rsx! {
        ServiceSettingsBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn ServiceSettingsBodyView(port: SvcPort, holding_slug: String) -> Element {
    rsx! {
        section { class: "svc-card", aria_label: "Service settings",
            h2 { class: "svc-h2", "Service settings" }
            p { class: "svc-muted", "Prepare the Service parts prerequisites, review or save the accounts mapping, then create the actual warehouse and stock item here. Each step keeps its own Company Finance and Stock permissions and drafts; steps without permission stay read-only." }
            PartsPrerequisitesBodyView { port: SvcPort(port.0.clone()), holding_slug: holding_slug.clone() }
            PartsSetupBodyView { port: SvcPort(port.0.clone()), holding_slug: holding_slug.clone() }
            InitialCountBodyView { port: SvcPort(port.0.clone()), holding_slug: holding_slug }
        }
    }
}

pub struct InitialCountHandlers {
    pub warehouse: Callback<String>,
    pub product: Callback<String>,
    pub date: Callback<String>,
    pub review: Callback<()>,
    pub reason: Callback<String>,
    pub quantity: Callback<String>,
    pub unit_cost: Callback<String>,
    pub lot_code: Callback<String>,
    pub serial: Callback<String>,
    pub lot_quantity: Callback<String>,
    pub lot_cost: Callback<String>,
    pub manufactured: Callback<String>,
    pub expiry: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_workspace: Callback<()>,
    pub dismiss: Callback<()>,
    pub stock_branch: Callback<String>,
    pub stock_warehouse_code: Callback<String>,
    pub stock_warehouse_name: Callback<String>,
    pub stock_submit_warehouse: Callback<()>,
    pub stock_sku: Callback<String>,
    pub stock_name: Callback<String>,
    pub stock_unit: Callback<String>,
    pub stock_tracking: Callback<String>,
    pub stock_price: Callback<String>,
    pub stock_tax: Callback<String>,
    pub stock_submit_product: Callback<()>,
    pub stock_retry: Callback<()>,
    pub stock_dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn stock_master_view(
    workspace: &InitialCountWorkspace,
    master_fields: &StockMasterFields,
    master_saving: bool,
    warehouse_locked: bool,
    product_locked: bool,
    master_saved: Option<&StockMasterReceipt>,
    master_error: Option<&ServiceError>,
    master_key_error: Option<&str>,
    stock_branch: Callback<String>,
    stock_warehouse_code: Callback<String>,
    stock_warehouse_name: Callback<String>,
    stock_submit_warehouse: Callback<()>,
    stock_sku: Callback<String>,
    stock_name: Callback<String>,
    stock_unit: Callback<String>,
    stock_tracking: Callback<String>,
    stock_price: Callback<String>,
    stock_tax: Callback<String>,
    stock_submit_product: Callback<()>,
    stock_retry: Callback<()>,
    stock_dismiss: Callback<()>,
    refresh: Callback<()>,
) -> Element {
    rsx! {
        div { class: "svc-notice",
            p { class: "svc-notice-title", "Warehouse or stock item missing?" }
            p { class: "svc-muted", "Create the actual warehouse or stock item with your current Stock assignment. After saving, refresh the count and choose it above." }
            if stock_branch_preparation_needed(workspace) {
                p { class: "svc-muted", "Prepare an actual Branch with original organization authority before creating a warehouse." }
            }
            if let Some(done) = master_saved {
                p { class: "svc-muted", role: "status", "Saved {done.id} · version {done.version}" }
            }
            if let Some(key_error) = master_key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if stock_warehouse_open(workspace) {
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-stock-branch", "Warehouse branch" }
                        select {
                            id: "svc-stock-branch",
                            class: "svc-input",
                            value: "{master_fields.branch_id}",
                            disabled: master_saving || warehouse_locked,
                            onchange: move |event| stock_branch.call(event.value()),
                            option { value: "", "Choose branch" }
                            for row in workspace.branches.clone() {
                                option { key: "{row.id}", value: "{row.id}", "{row.name}" }
                            }
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-stock-wh-code", "Warehouse code" }
                        input {
                            id: "svc-stock-wh-code",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Warehouse code",
                            value: "{master_fields.warehouse_code}",
                            disabled: master_saving || warehouse_locked,
                            oninput: move |event| stock_warehouse_code.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-stock-wh-name", "Warehouse name" }
                        input {
                            id: "svc-stock-wh-name",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Warehouse name",
                            value: "{master_fields.warehouse_name}",
                            disabled: master_saving || warehouse_locked,
                            oninput: move |event| stock_warehouse_name.call(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: master_saving || (!warehouse_locked && !stock_warehouse_draft_ok(workspace, &master_fields.branch_id, &master_fields.warehouse_code, &master_fields.warehouse_name)),
                        onclick: move |_| stock_submit_warehouse.call(()),
                        if master_saving { "Saving…" } else if warehouse_locked { "Try again" } else { "Create warehouse" }
                    }
                }
            }
            if stock_product_open(workspace) {
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-stock-sku", "Stock item code" }
                        input {
                            id: "svc-stock-sku",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Stock item code",
                            value: "{master_fields.sku}",
                            disabled: master_saving || product_locked,
                            oninput: move |event| stock_sku.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-stock-name", "Stock item name" }
                        input {
                            id: "svc-stock-name",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Stock item name",
                            value: "{master_fields.name}",
                            disabled: master_saving || product_locked,
                            oninput: move |event| stock_name.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-stock-unit", "Unit" }
                        input {
                            id: "svc-stock-unit",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "each",
                            value: "{master_fields.unit}",
                            disabled: master_saving || product_locked,
                            oninput: move |event| stock_unit.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-stock-tracking", "Tracking" }
                        select {
                            id: "svc-stock-tracking",
                            class: "svc-input",
                            value: "{master_fields.tracking_mode}",
                            disabled: master_saving || product_locked,
                            onchange: move |event| stock_tracking.call(event.value()),
                            option { value: "", "Choose actual tracking" }
                            option { value: "none", "No tracking" }
                            option { value: "lot", "Lot tracked" }
                            option { value: "serial", "Serial tracked" }
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-stock-price", "Price" }
                        input {
                            id: "svc-stock-price",
                            class: "svc-input",
                            r#type: "text",
                            inputmode: "decimal",
                            placeholder: "0.00",
                            value: "{master_fields.price}",
                            disabled: master_saving || product_locked,
                            oninput: move |event| stock_price.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-stock-tax", "Tax (basis points)" }
                        input {
                            id: "svc-stock-tax",
                            class: "svc-input",
                            r#type: "text",
                            inputmode: "numeric",
                            placeholder: "0",
                            value: "{master_fields.tax_bps}",
                            disabled: master_saving || product_locked,
                            oninput: move |event| stock_tax.call(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: master_saving || (!product_locked && !stock_product_draft_ok(&master_fields.sku, &master_fields.name, &master_fields.unit, &master_fields.tracking_mode, &master_fields.price, &master_fields.tax_bps)),
                        onclick: move |_| stock_submit_product.call(()),
                        if master_saving { "Saving…" } else if product_locked { "Try again" } else { "Create stock item" }
                    }
                }
            }
            if master_saved.is_some() {
                div { class: "svc-actions",
                    button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh initial count" }
                    button { class: "svc-btn svc-btn-ghost", onclick: move |_| stock_dismiss.call(()), "Dismiss" }
                }
            }
            if let Some(error) = master_error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh initial count" }
                    }
                } else {
                    {fail_block(error, stock_retry)}
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn initial_count_view(
    workspace_view: View<InitialCountWorkspace>,
    warehouse: &str,
    product: &str,
    count_date: &str,
    reason: &str,
    quantity: &str,
    unit_cost: &str,
    lot_code: &str,
    serial: &str,
    lot_quantity: &str,
    lot_cost: &str,
    manufactured: &str,
    expiry: &str,
    saving: bool,
    locked: bool,
    saved: Option<&InitialCountReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    master_fields: &StockMasterFields,
    master_saving: bool,
    warehouse_locked: bool,
    product_locked: bool,
    master_saved: Option<&StockMasterReceipt>,
    master_error: Option<&ServiceError>,
    master_key_error: Option<&str>,
    h: InitialCountHandlers,
) -> Element {
    rsx! {
        section { class: "svc-card", aria_label: "Service initial physical stock count",
            h2 { class: "svc-h2", "Service initial physical stock count" }
            p { class: "svc-muted", "Record actual counted quantities and verified costs. An independent Stock reviewer approves and posts current-period variance. This is not a Purchase receipt, opening balance or equity contribution." }
            p { class: "svc-muted", "If the actual warehouse or stock item does not exist yet, create it below, refresh the count, then review it above." }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · {done.id} · version {done.version}" }
                    p { class: "svc-muted", "Refresh to reload the current count." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh initial count" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match workspace_view {
                View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                View::Fail(workspace_error) => fail_block(workspace_error, h.retry_workspace),
                View::Ready(workspace) => {
                    if !workspace.available {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "{initial_unavailable_text(workspace.unavailable_reason.as_deref())}" }
                            }
                        }
                    } else if let Some(record) = &workspace.record {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "{record.number} · {record.status}" }
                                p { class: "svc-muted", "{record.warehouse_name} · {record.sku} · {record.product_name}" }
                                p { class: "svc-muted", "{record.counted_quantity} {record.unit} · {record.count_date} · {record.reason}" }
                            }
                            if let Some(notice) = initial_notice_text(workspace) {
                                div { class: "svc-notice",
                                    p { class: "svc-muted", "{notice}" }
                                }
                            }
                        }
                    } else {
                        let reviewed = initial_selection_reviewed(workspace, warehouse, product, count_date);
                        let selected_product = workspace.products.iter().find(|row| row.id == product);
                        let tracking = selected_product.map(|row| row.tracking_mode.as_str()).unwrap_or("");
                        let allocations = if tracking == "lot" || tracking == "serial" {
                            vec![InitialCountAllocation {
                                lot_id: None,
                                lot_code: if tracking == "lot" { Some(lot_code.to_owned()) } else { None },
                                serial_number: if tracking == "serial" { Some(serial.to_owned()) } else { None },
                                manufactured_date: if manufactured.trim().is_empty() { None } else { Some(manufactured.to_owned()) },
                                expiry_date: if expiry.trim().is_empty() { None } else { Some(expiry.to_owned()) },
                                counted_quantity: lot_quantity.to_owned(),
                                unit_cost: if lot_cost.trim().is_empty() { None } else { Some(lot_cost.to_owned()) },
                            }]
                        } else {
                            Vec::new()
                        };
                        let counted_for_check = if tracking == "lot" || tracking == "serial" {
                            initial_lot_total(&allocations).unwrap_or_default()
                        } else {
                            quantity.to_owned()
                        };
                        let prepare_ok = initial_prepare_ok(workspace, warehouse, product, count_date, reason, &counted_for_check, unit_cost, &allocations);
                        let variance_text = if !reviewed {
                            "Review selected sources first"
                        } else if workspace.readiness.variance_account_available {
                            "Ready"
                        } else {
                            "Not ready"
                        };
                        let period_text = if !reviewed {
                            "Review selected sources first"
                        } else if workspace.readiness.posting_period_available {
                            "Ready"
                        } else {
                            "Not ready"
                        };
                        let posting_text = if workspace.readiness.posting_configured { "Configured" } else { "Not ready" };
                        rsx! {
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-count-warehouse", "Actual warehouse" }
                                    select {
                                        id: "svc-count-warehouse",
                                        class: "svc-input",
                                        value: "{warehouse}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.warehouse.call(event.value()),
                                        option { value: "", "Choose warehouse" }
                                        for row in workspace.warehouses.clone() {
                                            option { key: "{row.id}", value: "{row.id}", "{row.name}" }
                                        }
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-count-product", "Stock item" }
                                    select {
                                        id: "svc-count-product",
                                        class: "svc-input",
                                        value: "{product}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.product.call(event.value()),
                                        option { value: "", "Choose stock item" }
                                        for row in workspace.products.clone() {
                                            option { key: "{row.id}", value: "{row.id}", "{row.sku} · {row.name}" }
                                        }
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-count-date", "Physical count date" }
                                    input {
                                        id: "svc-count-date",
                                        class: "svc-input",
                                        r#type: "date",
                                        value: "{count_date}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.date.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn svc-btn-ghost",
                                    disabled: saving || locked || warehouse.trim().is_empty() || product.trim().is_empty() || count_date.trim().is_empty(),
                                    onclick: move |_| h.review.call(()),
                                    "Review warehouse, item, accounts and current period"
                                }
                            }
                            p { class: "svc-muted", "Service parts posting: {posting_text} · Variance account 5400: {variance_text} · Open period: {period_text}" }
                            if stock_warehouse_open(workspace)
                                || stock_product_open(workspace)
                                || stock_branch_preparation_needed(workspace)
                            {
                                {stock_master_view(
                                    workspace,
                                    master_fields,
                                    master_saving,
                                    warehouse_locked,
                                    product_locked,
                                    master_saved,
                                    master_error,
                                    master_key_error,
                                    h.stock_branch,
                                    h.stock_warehouse_code,
                                    h.stock_warehouse_name,
                                    h.stock_submit_warehouse,
                                    h.stock_sku,
                                    h.stock_name,
                                    h.stock_unit,
                                    h.stock_tracking,
                                    h.stock_price,
                                    h.stock_tax,
                                    h.stock_submit_product,
                                    h.stock_retry,
                                    h.stock_dismiss,
                                    h.refresh,
                                )}
                            }
                            if let Some(notice) = initial_notice_text(workspace) {
                                div { class: "svc-notice",
                                    p { class: "svc-muted", "{notice}" }
                                }
                            }
                            if saved.is_some() {
                                p { class: "svc-muted", "This count has been prepared. Refresh to reload the current count." }
                            } else if initial_prepare_open(workspace, warehouse, product, count_date) {
                                div { class: "svc-form",
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-count-reason", "Physical-count evidence and reason" }
                                        input {
                                            id: "svc-count-reason",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "Physical-count evidence and reason",
                                            value: "{reason}",
                                            disabled: saving || locked,
                                            oninput: move |event| h.reason.call(event.value()),
                                        }
                                    }
                                    if tracking == "serial" {
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-serial", "Serial" }
                                            input {
                                                id: "svc-count-serial",
                                                class: "svc-input",
                                                r#type: "text",
                                                placeholder: "Serial",
                                                value: "{serial}",
                                                disabled: saving || locked,
                                                oninput: move |event| h.serial.call(event.value()),
                                            }
                                        }
                                    } else if tracking == "lot" {
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-lot", "Actual lot code" }
                                            input {
                                                id: "svc-count-lot",
                                                class: "svc-input",
                                                r#type: "text",
                                                placeholder: "Actual lot code",
                                                value: "{lot_code}",
                                                disabled: saving || locked,
                                                oninput: move |event| h.lot_code.call(event.value()),
                                            }
                                        }
                                    }
                                    if tracking == "lot" || tracking == "serial" {
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-lot-qty", "Physical quantity" }
                                            input {
                                                id: "svc-count-lot-qty",
                                                class: "svc-input",
                                                r#type: "text",
                                                placeholder: "0",
                                                value: "{lot_quantity}",
                                                disabled: saving || locked,
                                                oninput: move |event| h.lot_quantity.call(event.value()),
                                            }
                                        }
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-lot-cost", "Verified unit cost" }
                                            input {
                                                id: "svc-count-lot-cost",
                                                class: "svc-input",
                                                r#type: "text",
                                                placeholder: "0",
                                                value: "{lot_cost}",
                                                disabled: saving || locked,
                                                oninput: move |event| h.lot_cost.call(event.value()),
                                            }
                                        }
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-manufactured", "Manufactured date" }
                                            input {
                                                id: "svc-count-manufactured",
                                                class: "svc-input",
                                                r#type: "date",
                                                value: "{manufactured}",
                                                disabled: saving || locked,
                                                onchange: move |event| h.manufactured.call(event.value()),
                                            }
                                        }
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-expiry", "Expiry date" }
                                            input {
                                                id: "svc-count-expiry",
                                                class: "svc-input",
                                                r#type: "date",
                                                value: "{expiry}",
                                                disabled: saving || locked,
                                                onchange: move |event| h.expiry.call(event.value()),
                                            }
                                        }
                                    } else {
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-qty", "Actual counted quantity" }
                                            input {
                                                id: "svc-count-qty",
                                                class: "svc-input",
                                                r#type: "text",
                                                placeholder: "0",
                                                value: "{quantity}",
                                                disabled: saving || locked,
                                                oninput: move |event| h.quantity.call(event.value()),
                                            }
                                        }
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-cost", "Verified unit cost" }
                                            input {
                                                id: "svc-count-cost",
                                                class: "svc-input",
                                                r#type: "text",
                                                placeholder: "0",
                                                value: "{unit_cost}",
                                                disabled: saving || locked,
                                                oninput: move |event| h.unit_cost.call(event.value()),
                                            }
                                        }
                                    }
                                }
                                div { class: "svc-actions",
                                    button {
                                        class: "svc-btn",
                                        disabled: saving || (!locked && !prepare_ok),
                                        onclick: move |_| h.submit.call(()),
                                        if saving { "Saving…" } else if locked { "Try again" } else { "Record counted quantity and verified cost" }
                                    }
                                    if saving {
                                        span { class: "svc-muted", role: "status", "Saving…" }
                                    }
                                }
                            } else {
                                p { class: "svc-muted", "Review the actual warehouse, stock item and count date before recording a count." }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh initial count" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn InitialCountScreen(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}initial-count", scope_key(&holding_slug, &port));
    rsx! {
        InitialCountBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn InitialCountBodyView(port: SvcPort, holding_slug: String) -> Element {
    initial_count_body(port.0, holding_slug)
}

fn initial_count_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let mut review = use_signal(|| None::<(String, String, String)>);
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move {
            loop {
                let picked = review.read().clone();
                let result = match picked.as_ref() {
                    Some((warehouse, product, date)) => {
                        p.get_initial_count(Some(warehouse), Some(product), Some(date))
                            .await
                    }
                    None => p.get_initial_count(None, None, None).await,
                };
                if selection_current(&picked, &*review.read()) {
                    return result;
                }
            }
        }
    });
    let mut warehouse_pick = use_signal(String::new);
    let mut product_pick = use_signal(String::new);
    let mut date_text = use_signal(String::new);
    let mut reason_text = use_signal(String::new);
    let mut quantity_text = use_signal(String::new);
    let mut unit_cost_text = use_signal(String::new);
    let mut lot_code_text = use_signal(String::new);
    let mut serial_text = use_signal(String::new);
    let mut lot_quantity_text = use_signal(String::new);
    let mut lot_cost_text = use_signal(String::new);
    let mut manufactured_text = use_signal(String::new);
    let mut expiry_text = use_signal(String::new);
    let mut prepare_draft = use_signal(|| None::<InitialPrepareDraft>);
    let mut prepare_key_error = use_signal(|| None::<String>);
    let mut stock_branch_pick = use_signal(String::new);
    let mut stock_wh_code_text = use_signal(String::new);
    let mut stock_wh_name_text = use_signal(String::new);
    let mut stock_sku_text = use_signal(String::new);
    let mut stock_name_text = use_signal(String::new);
    let mut stock_unit_text = use_signal(String::new);
    let mut stock_tracking_text = use_signal(String::new);
    let mut stock_price_text = use_signal(String::new);
    let mut stock_tax_text = use_signal(String::new);
    let mut stock_warehouse_want = use_signal(|| None::<StockWarehouseDraft>);
    let mut stock_product_want = use_signal(|| None::<StockProductDraft>);
    let mut stock_key_error = use_signal(|| None::<String>);
    let second = port.clone();
    let created = use_resource(move || {
        let p = second.clone();
        async move {
            let current = prepare_draft.read().clone();
            match current {
                Some(want) => p
                    .create_initial_count(
                        want.expected_version,
                        &want.context_key,
                        &want.warehouse_id,
                        &want.product_id,
                        &want.count_date,
                        &want.reason,
                        &want.counted_quantity,
                        want.unit_cost.as_deref(),
                        &want.allocations,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got_workspace = workspace.read();
    let workspace_view = view((*got_workspace).as_ref());
    let ready_workspace = match &workspace_view {
        View::Ready(current) => Some((*current).clone()),
        _ => None,
    };
    let third = port.clone();
    let warehouse_created = use_resource(move || {
        let p = third.clone();
        async move {
            let current = stock_warehouse_want.read().clone();
            match current {
                Some(want) => p
                    .create_stock_warehouse(
                        &want.code,
                        &want.name,
                        &want.branch_id,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let fourth = port.clone();
    let product_created = use_resource(move || {
        let p = fourth.clone();
        async move {
            let current = stock_product_want.read().clone();
            match current {
                Some(want) => p
                    .create_stock_product(
                        &want.sku,
                        &want.name,
                        &want.unit,
                        &want.tracking_mode,
                        &want.price,
                        want.tax_bps,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let warehouse_now = {
        let held = warehouse_pick.read().clone();
        match &workspace_view {
            View::Ready(current) if current.warehouses.iter().any(|row| row.id == held) => held,
            View::Ready(current) => current
                .selection
                .warehouse_id
                .clone()
                .filter(|value| current.warehouses.iter().any(|row| row.id == *value))
                .or_else(|| current.warehouses.first().map(|row| row.id.clone()))
                .unwrap_or_default(),
            _ => held,
        }
    };
    let product_now = {
        let held = product_pick.read().clone();
        match &workspace_view {
            View::Ready(current) if current.products.iter().any(|row| row.id == held) => held,
            View::Ready(current) => current
                .selection
                .product_id
                .clone()
                .filter(|value| current.products.iter().any(|row| row.id == *value))
                .or_else(|| current.products.first().map(|row| row.id.clone()))
                .unwrap_or_default(),
            _ => held,
        }
    };
    let date_now = {
        let held = date_text.read().clone();
        if !held.trim().is_empty() {
            held
        } else {
            match &workspace_view {
                View::Ready(current) => current.selection.count_date.clone().unwrap_or_default(),
                _ => held,
            }
        }
    };
    let stock_branch_now = {
        let held = stock_branch_pick.read().clone();
        match &workspace_view {
            View::Ready(current) if current.branches.iter().any(|row| row.id == held) => held,
            View::Ready(current) => current
                .branches
                .first()
                .map(|row| row.id.clone())
                .unwrap_or_default(),
            _ => held,
        }
    };
    let master_fields = StockMasterFields {
        branch_id: stock_branch_now.clone(),
        warehouse_code: stock_wh_code_text.read().clone(),
        warehouse_name: stock_wh_name_text.read().clone(),
        sku: stock_sku_text.read().clone(),
        name: stock_name_text.read().clone(),
        unit: stock_unit_text.read().clone(),
        tracking_mode: stock_tracking_text.read().clone(),
        price: stock_price_text.read().clone(),
        tax_bps: stock_tax_text.read().clone(),
    };
    let initial_replay_held_now = {
        let got = created.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = prepare_draft.read().clone();
        initial_prepare_replay_held(
            held.as_ref(),
            warehouse_now.trim(),
            product_now.trim(),
            date_now.trim(),
            error.as_ref(),
        )
    };
    let stock_warehouse_replay_held_now = {
        let got = warehouse_created.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = stock_warehouse_want.read().clone();
        stock_warehouse_replay_held(held.as_ref(), stock_branch_now.trim(), error.as_ref())
    };
    let stock_product_replay_held_now = {
        let got = product_created.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = stock_product_want.read().clone();
        stock_product_replay_held(held.as_ref(), &stock_sku_text.read().clone(), error.as_ref())
    };
    let retry_workspace = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let retry_created = Callback::new(move |_: ()| {
        let mut r = created;
        r.restart();
    });
    let retry_stock = Callback::new(move |_: ()| {
        let mut w = warehouse_created;
        w.restart();
        let mut p = product_created;
        p.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
        review.set(None);
        prepare_draft.set(None);
        prepare_key_error.set(None);
        warehouse_pick.set(String::new());
        product_pick.set(String::new());
        date_text.set(String::new());
        reason_text.set(String::new());
        quantity_text.set(String::new());
        unit_cost_text.set(String::new());
        lot_code_text.set(String::new());
        serial_text.set(String::new());
        lot_quantity_text.set(String::new());
        lot_cost_text.set(String::new());
        manufactured_text.set(String::new());
        expiry_text.set(String::new());
        stock_branch_pick.set(String::new());
        stock_wh_code_text.set(String::new());
        stock_wh_name_text.set(String::new());
        stock_sku_text.set(String::new());
        stock_name_text.set(String::new());
        stock_unit_text.set(String::new());
        stock_tracking_text.set(String::new());
        stock_price_text.set(String::new());
        stock_tax_text.set(String::new());
        stock_warehouse_want.set(None);
        stock_product_want.set(None);
        stock_key_error.set(None);
    });
    let handlers = InitialCountHandlers {
        warehouse: Callback::new(move |value: String| warehouse_pick.set(value)),
        product: Callback::new(move |value: String| product_pick.set(value)),
        date: Callback::new(move |value: String| date_text.set(value)),
        review: {
            let warehouse_now = warehouse_now.clone();
            let product_now = product_now.clone();
            let date_now = date_now.clone();
            Callback::new(move |_: ()| {
                if !warehouse_now.trim().is_empty()
                    && !product_now.trim().is_empty()
                    && !date_now.trim().is_empty()
                {
                    review.set(Some((
                        warehouse_now.trim().to_owned(),
                        product_now.trim().to_owned(),
                        date_now.trim().to_owned(),
                    )));
                }
            })
        },
        reason: Callback::new(move |value: String| reason_text.set(value)),
        quantity: Callback::new(move |value: String| quantity_text.set(value)),
        unit_cost: Callback::new(move |value: String| unit_cost_text.set(value)),
        lot_code: Callback::new(move |value: String| lot_code_text.set(value)),
        serial: Callback::new(move |value: String| serial_text.set(value)),
        lot_quantity: Callback::new(move |value: String| lot_quantity_text.set(value)),
        lot_cost: Callback::new(move |value: String| lot_cost_text.set(value)),
        manufactured: Callback::new(move |value: String| manufactured_text.set(value)),
        expiry: Callback::new(move |value: String| expiry_text.set(value)),
        submit: {
            let current_workspace = ready_workspace.clone();
            let warehouse_now = warehouse_now.clone();
            let product_now = product_now.clone();
            let date_now = date_now.clone();
            let replay_for_submit = initial_replay_held_now;
            let created_for_submit = created;
            Callback::new(move |_: ()| {
                if prepare_draft.read().is_some() && created_for_submit.pending() {
                    return;
                }
                if replay_for_submit {
                    prepare_key_error.set(None);
                    let mut r = created_for_submit;
                    r.restart();
                    return;
                }
                let Some(current) = current_workspace.clone() else {
                    return;
                };
                let reason = reason_text.read().clone();
                let quantity_raw = quantity_text.read().clone();
                let unit_cost_raw = unit_cost_text.read().clone();
                let tracking = current
                    .products
                    .iter()
                    .find(|row| row.id == product_now.trim())
                    .map(|row| row.tracking_mode.clone())
                    .unwrap_or_default();
                let allocations = if tracking == "lot" || tracking == "serial" {
                    vec![InitialCountAllocation {
                        lot_id: None,
                        lot_code: if tracking == "lot" {
                            Some(lot_code_text.read().trim().to_owned())
                        } else {
                            None
                        },
                        serial_number: if tracking == "serial" {
                            Some(serial_text.read().trim().to_owned())
                        } else {
                            None
                        },
                        manufactured_date: {
                            let value = manufactured_text.read().trim().to_owned();
                            if value.is_empty() { None } else { Some(value) }
                        },
                        expiry_date: {
                            let value = expiry_text.read().trim().to_owned();
                            if value.is_empty() { None } else { Some(value) }
                        },
                        counted_quantity: lot_quantity_text.read().trim().to_owned(),
                        unit_cost: {
                            let value = lot_cost_text.read().trim().to_owned();
                            if value.is_empty() { None } else { Some(value) }
                        },
                    }]
                } else {
                    Vec::new()
                };
                let counted = if tracking == "lot" || tracking == "serial" {
                    initial_lot_total(&allocations).unwrap_or_default()
                } else {
                    quantity_raw.trim().to_owned()
                };
                if !initial_prepare_ok(
                    &current, &warehouse_now, &product_now, &date_now, &reason, &counted,
                    &unit_cost_raw, &allocations,
                ) {
                    return;
                }
                let Some(context_key) = current.context_key.clone() else {
                    return;
                };
                let Some(key) = intent_key() else {
                    prepare_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                prepare_key_error.set(None);
                prepare_draft.set(Some(InitialPrepareDraft {
                    expected_version: 0,
                    context_key,
                    warehouse_id: warehouse_now.trim().to_owned(),
                    product_id: product_now.trim().to_owned(),
                    count_date: date_now.trim().to_owned(),
                    reason: reason.trim().to_owned(),
                    counted_quantity: counted,
                    unit_cost: if tracking == "none" {
                        Some(unit_cost_raw.trim().to_owned())
                    } else {
                        None
                    },
                    allocations,
                    key,
                }));
            })
        },
        refresh,
        retry: retry_created,
        retry_workspace,
        dismiss: Callback::new(move |_: ()| {
            prepare_draft.set(None);
            prepare_key_error.set(None);
        }),
        stock_branch: Callback::new(move |value: String| stock_branch_pick.set(value)),
        stock_warehouse_code: Callback::new(move |value: String| stock_wh_code_text.set(value)),
        stock_warehouse_name: Callback::new(move |value: String| stock_wh_name_text.set(value)),
        stock_submit_warehouse: {
            let current_workspace = ready_workspace.clone();
            let branch_now = stock_branch_now.clone();
            let replay_for_submit = stock_warehouse_replay_held_now;
            let created_for_submit = warehouse_created;
            Callback::new(move |_: ()| {
                if stock_warehouse_want.read().is_some() && created_for_submit.pending() {
                    return;
                }
                if replay_for_submit {
                    stock_key_error.set(None);
                    let mut r = created_for_submit;
                    r.restart();
                    return;
                }
                let Some(current) = current_workspace.clone() else {
                    return;
                };
                let code = stock_wh_code_text.read().clone();
                let name = stock_wh_name_text.read().clone();
                if !stock_warehouse_open(&current)
                    || !stock_warehouse_draft_ok(&current, &branch_now, &code, &name)
                {
                    return;
                }
                let Some(key) = intent_key() else {
                    stock_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                stock_key_error.set(None);
                stock_warehouse_want.set(Some(StockWarehouseDraft {
                    code: code.trim().to_owned(),
                    name: name.trim().to_owned(),
                    branch_id: branch_now.trim().to_owned(),
                    key,
                }));
            })
        },
        stock_sku: Callback::new(move |value: String| stock_sku_text.set(value)),
        stock_name: Callback::new(move |value: String| stock_name_text.set(value)),
        stock_unit: Callback::new(move |value: String| stock_unit_text.set(value)),
        stock_tracking: Callback::new(move |value: String| stock_tracking_text.set(value)),
        stock_price: Callback::new(move |value: String| stock_price_text.set(value)),
        stock_tax: Callback::new(move |value: String| stock_tax_text.set(value)),
        stock_submit_product: {
            let current_workspace = ready_workspace.clone();
            let replay_for_submit = stock_product_replay_held_now;
            let created_for_submit = product_created;
            Callback::new(move |_: ()| {
                if stock_product_want.read().is_some() && created_for_submit.pending() {
                    return;
                }
                if replay_for_submit {
                    stock_key_error.set(None);
                    let mut r = created_for_submit;
                    r.restart();
                    return;
                }
                let Some(current) = current_workspace.clone() else {
                    return;
                };
                let sku = stock_sku_text.read().clone();
                let name = stock_name_text.read().clone();
                let unit = stock_unit_text.read().clone();
                let tracking_mode = stock_tracking_text.read().clone();
                let price = stock_price_text.read().clone();
                let tax_text = stock_tax_text.read().clone();
                if !stock_product_open(&current)
                    || !stock_product_draft_ok(
                        &sku,
                        &name,
                        &unit,
                        &tracking_mode,
                        &price,
                        &tax_text,
                    )
                {
                    return;
                }
                let Some(tax_bps) = stock_tax_of(&tax_text) else {
                    return;
                };
                let Some(key) = intent_key() else {
                    stock_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                stock_key_error.set(None);
                stock_product_want.set(Some(StockProductDraft {
                    sku: sku.trim().to_owned(),
                    name: name.trim().to_owned(),
                    unit: unit.trim().to_owned(),
                    tracking_mode: tracking_mode.trim().to_owned(),
                    price: price.trim().to_owned(),
                    tax_bps,
                    key,
                }));
            })
        },
        stock_retry: retry_stock,
        stock_dismiss: Callback::new(move |_: ()| {
            stock_warehouse_want.set(None);
            stock_product_want.set(None);
            stock_key_error.set(None);
        }),
    };
    let got_created = created.read();
    let created_pending = *created.state().read() == UseResourceState::Pending;
    let (saving, saved, create_error) = match (*got_created).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (prepare_draft.read().is_some() && created_pending, None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (prepare_draft.read().is_some() && created_pending, None, None),
    };
    let got_warehouse = warehouse_created.read();
    let warehouse_pending = *warehouse_created.state().read() == UseResourceState::Pending;
    let (warehouse_saving, warehouse_saved, warehouse_error) = match (*got_warehouse).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (
            stock_warehouse_want.read().is_some() && warehouse_pending,
            None,
            None,
        ),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (stock_warehouse_want.read().is_some() && warehouse_pending, None, None),
    };
    let got_product = product_created.read();
    let product_pending = *product_created.state().read() == UseResourceState::Pending;
    let (product_saving, product_saved, product_error) = match (*got_product).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (stock_product_want.read().is_some() && product_pending, None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (stock_product_want.read().is_some() && product_pending, None, None),
    };
    let master_saving = warehouse_saving || product_saving;
    let master_saved = warehouse_saved.or(product_saved);
    let master_error = warehouse_error.or(product_error);
    let _ = holding_slug;
    rsx! {
        {initial_count_view(
            workspace_view,
            &warehouse_now,
            &product_now,
            &date_now,
            &reason_text.read().clone(),
            &quantity_text.read().clone(),
            &unit_cost_text.read().clone(),
            &lot_code_text.read().clone(),
            &serial_text.read().clone(),
            &lot_quantity_text.read().clone(),
            &lot_cost_text.read().clone(),
            &manufactured_text.read().clone(),
            &expiry_text.read().clone(),
            saving,
            initial_replay_held_now,
            saved.as_ref(),
            create_error.as_ref(),
            prepare_key_error.read().as_deref(),
            &master_fields,
            master_saving,
            stock_warehouse_replay_held_now,
            stock_product_replay_held_now,
            master_saved.as_ref(),
            master_error.as_ref(),
            stock_key_error.read().as_deref(),
            handlers,
        )}
    }
}

fn initial_record_block(
    record: &InitialCountRecord,
    currency: Option<&str>,
) -> Element {
    let currency = currency.unwrap_or_default();
    rsx! {
        div {
            h2 { class: "svc-h2", "{record.number} · {record.status}" }
            dl { class: "svc-fields",
                div { class: "svc-field",
                    dt { "Warehouse and item" }
                    dd { "{record.warehouse_name} · {record.sku} · {record.product_name}" }
                }
                div { class: "svc-field",
                    dt { "Physical quantity / value" }
                    dd { "{record.counted_quantity} {record.unit} · {currency} {record.counted_value}" }
                }
                div { class: "svc-field",
                    dt { "Count date and evidence" }
                    dd { "{record.count_date} · {record.reason}" }
                }
            }
            p { class: "svc-muted", "Current-period variance only: debit Inventory and credit variance expense 5400. Review the verified physical costs before posting." }
            for lot in record.lots.clone() {
                p { key: "{lot.lot_code.as_deref().unwrap_or_default()}{lot.serial_number.as_deref().unwrap_or_default()}", class: "svc-muted", "{lot.lot_code.as_deref().unwrap_or(lot.serial_number.as_deref().unwrap_or(\"—\"))} · {lot.counted_quantity} · {lot.unit_cost.as_deref().unwrap_or_default()}" }
            }
            if let Some(journal) = &record.journal_id {
                p { class: "svc-muted", "Posted journal evidence: {journal}" }
            }
            for decision in record.decisions.clone() {
                p { key: "{decision.action}{decision.actor_name}{decision.created_at}", class: "svc-muted", "{decision.action} · {decision.actor_name} · {decision.reason.as_deref().unwrap_or_default()}" }
            }
        }
    }
}

fn initial_flow_block(flow: &InitialCountFlow) -> Element {
    rsx! {
        div {
            h3 { class: "svc-h3", "Original workflow responsibility" }
            for step in flow.steps.clone() {
                p { key: "{step.key}", class: "svc-muted", "{step.action} · {step.primary.as_ref().map(|p| p.name.as_str()).unwrap_or(\"Unassigned\")} · {step.blocker.as_deref().unwrap_or_default()}" }
            }
            for entry in flow.history.clone() {
                p { key: "{entry.action}{entry.actor_name}{entry.at}", class: "svc-muted", "{entry.action} · {entry.actor_name} · {entry.reason}" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn InitialCountRecordScreen(
    port: Arc<dyn ServicePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = format!("{}\u{1f}initial-count-record\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        InitialCountRecordBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn InitialCountRecordBodyView(port: SvcPort, holding_slug: String, id: String) -> Element {
    initial_count_record_body(port.0, holding_slug, id)
}

fn initial_count_record_body(port: Arc<dyn ServicePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record_ws = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_initial_count_record(&want).await }
    });
    let second = port.clone();
    let want_flow = id.clone();
    let flow = use_resource(move || {
        let p = second.clone();
        let want = want_flow.clone();
        async move { p.get_initial_count_flow(&want).await }
    });
    let mut action_pick = use_signal(|| InitialCountAction::Submit);
    let mut decision_reason = use_signal(String::new);
    let mut attachments_text = use_signal(String::new);
    let mut decision_draft = use_signal(|| None::<InitialDecisionDraft>);
    let mut decision_key_error = use_signal(|| None::<String>);
    let third = port.clone();
    let acted = use_resource(move || {
        let p = third.clone();
        async move {
            let current = decision_draft.read().clone();
            match current {
                Some(want) => p
                    .initial_count_action(
                        &want.id,
                        want.action,
                        want.expected_version,
                        want.reason.as_deref(),
                        &want.attachment_set_ids,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let mut step_pick = use_signal(String::new);
    let mut user_pick = use_signal(String::new);
    let mut assign_reason = use_signal(String::new);
    let mut assign_draft = use_signal(|| None::<InitialAssignDraft>);
    let mut assign_key_error = use_signal(|| None::<String>);
    let fourth = port.clone();
    let assigned = use_resource(move || {
        let p = fourth.clone();
        async move {
            let current = assign_draft.read().clone();
            match current {
                Some(want) => p
                    .assign_initial_count(
                        &want.id,
                        &want.step_key,
                        &want.user_id,
                        want.expected_version,
                        want.record_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let mut update_date = use_signal(String::new);
    let mut update_reason = use_signal(String::new);
    let mut update_quantity = use_signal(String::new);
    let mut update_unit_cost = use_signal(String::new);
    let mut update_lot_code = use_signal(String::new);
    let mut update_serial = use_signal(String::new);
    let mut update_lot_quantity = use_signal(String::new);
    let mut update_lot_cost = use_signal(String::new);
    let mut update_manufactured = use_signal(String::new);
    let mut update_expiry = use_signal(String::new);
    let mut update_draft = use_signal(|| None::<InitialUpdateDraft>);
    let mut update_key_error = use_signal(|| None::<String>);
    let fifth = port.clone();
    let updated = use_resource(move || {
        let p = fifth.clone();
        async move {
            let current = update_draft.read().clone();
            match current {
                Some(want) => {
                    p.update_initial_count(
                        &want.id,
                        want.expected_version,
                        &want.warehouse_id,
                        &want.product_id,
                        &want.count_date,
                        &want.reason,
                        &want.counted_quantity,
                        want.unit_cost.as_deref(),
                        &want.allocations,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let got_ws = record_ws.read();
    let ws_view = view((*got_ws).as_ref());
    let ready_record = match &ws_view {
        View::Ready(current) => current.record.clone(),
        _ => None,
    };
    let ready_currency = match &ws_view {
        View::Ready(current) => current.currency.clone(),
        _ => None,
    };
    let ready_available = match &ws_view {
        View::Ready(current) => current.available,
        _ => false,
    };
    let unavailable_reason = match &ws_view {
        View::Ready(current) => current.unavailable_reason.clone(),
        _ => None,
    };
    let got_flow = flow.read();
    let flow_view = view((*got_flow).as_ref());
    let ready_flow = match (&flow_view, &ready_record) {
        (View::Ready(current), Some(record))
            if current.record_id == record.id
                && current.record_version == record.version =>
        {
            Some((*current).clone())
        }
        _ => None,
    };
    let allowed_actions = ready_record
        .as_ref()
        .map(|record| initial_actions(record))
        .unwrap_or_default();
    let action_now = {
        let held = action_pick.read().clone();
        if allowed_actions.contains(&held) {
            held
        } else {
            allowed_actions.first().copied().unwrap_or(held)
        }
    };
    let step_now = {
        let held = step_pick.read().clone();
        match &ready_flow {
            Some(current)
                if current.steps.iter().any(|step| {
                    step.key == held && step.status != "recorded" && !step.candidates.is_empty()
                }) =>
            {
                held
            }
            Some(current) => current
                .steps
                .iter()
                .find(|step| step.status != "recorded" && !step.candidates.is_empty())
                .map(|step| step.key.clone())
                .unwrap_or_default(),
            _ => held,
        }
    };
    let user_now = {
        let held = user_pick.read().clone();
        match &ready_flow {
            Some(current) => {
                let step = current.steps.iter().find(|step| step.key == step_now);
                match step {
                    Some(step) if step.candidates.iter().any(|p| p.user_id == held) => held,
                    Some(step) => step
                        .candidates
                        .first()
                        .map(|p| p.user_id.clone())
                        .unwrap_or_default(),
                    None => held,
                }
            }
            _ => held,
        }
    };
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record_ws;
        r.restart();
    });
    let retry_flow = Callback::new(move |_: ()| {
        let mut r = flow;
        r.restart();
    });
    let retry_acted = Callback::new(move |_: ()| {
        let mut r = acted;
        r.restart();
    });
    let retry_assigned = Callback::new(move |_: ()| {
        let mut r = assigned;
        r.restart();
    });
    let retry_updated = Callback::new(move |_: ()| {
        let mut r = updated;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record_ws;
        r.restart();
        let mut f = flow;
        f.restart();
        decision_draft.set(None);
        decision_key_error.set(None);
        decision_reason.set(String::new());
        attachments_text.set(String::new());
        assign_draft.set(None);
        assign_key_error.set(None);
        step_pick.set(String::new());
        user_pick.set(String::new());
        assign_reason.set(String::new());
        update_draft.set(None);
        update_key_error.set(None);
        update_date.set(String::new());
        update_reason.set(String::new());
        update_quantity.set(String::new());
        update_unit_cost.set(String::new());
        update_lot_code.set(String::new());
        update_serial.set(String::new());
        update_lot_quantity.set(String::new());
        update_lot_cost.set(String::new());
        update_manufactured.set(String::new());
        update_expiry.set(String::new());
    });
    let decision_locked_now = {
        let got = acted.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = decision_draft.read().clone();
        initial_decision_replay_held(held.as_ref(), &id, error.as_ref())
    };
    let assign_locked_now = {
        let got = assigned.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = assign_draft.read().clone();
        initial_assign_replay_held(held.as_ref(), &id, &step_now, error.as_ref())
    };
    let submit_decision = {
        let current_record = ready_record.clone();
        let action_now = action_now;
        let replay_for_submit = decision_locked_now;
        let saved_for_submit = acted;
        Callback::new(move |_: ()| {
            if replay_for_submit {
                decision_key_error.set(None);
                let mut r = saved_for_submit;
                r.restart();
                return;
            }
            if decision_draft.read().is_some() && saved_for_submit.pending() {
                return;
            }
            let Some(record) = current_record.clone() else {
                return;
            };
            let reason = decision_reason.read().clone();
            let ids = initial_attachment_ids(&attachments_text.read().clone());
            if !initial_action_ok(&record, action_now, &reason, &ids) {
                return;
            }
            let Some(key) = intent_key() else {
                decision_key_error.set(Some(
                    "A secure submission key could not be created. Try again.".to_owned(),
                ));
                return;
            };
            decision_key_error.set(None);
            decision_draft.set(Some(InitialDecisionDraft {
                id: record.id.clone(),
                action: action_now,
                expected_version: record.version,
                reason: if action_now == InitialCountAction::Submit {
                    None
                } else {
                    Some(reason.trim().to_owned())
                },
                attachment_set_ids: ids,
                key,
            }));
        })
    };
    let submit_assign = {
        let current_flow = ready_flow.clone();
        let current_record = ready_record.clone();
        let step_now = step_now.clone();
        let user_now = user_now.clone();
        let replay_for_submit = assign_locked_now;
        let saved_for_submit = assigned;
        Callback::new(move |_: ()| {
            if replay_for_submit {
                assign_key_error.set(None);
                let mut r = saved_for_submit;
                r.restart();
                return;
            }
            if assign_draft.read().is_some() && saved_for_submit.pending() {
                return;
            }
            let (Some(current_flow), Some(record)) = (current_flow.clone(), current_record.clone())
            else {
                return;
            };
            let reason = assign_reason.read().clone();
            if !initial_assign_ok(&current_flow, &step_now, &user_now, &reason) {
                return;
            }
            let Some(key) = intent_key() else {
                assign_key_error.set(Some(
                    "A secure submission key could not be created. Try again.".to_owned(),
                ));
                return;
            };
            assign_key_error.set(None);
            assign_draft.set(Some(InitialAssignDraft {
                id: record.id.clone(),
                step_key: step_now.trim().to_owned(),
                user_id: user_now.trim().to_owned(),
                expected_version: current_flow.version,
                record_version: current_flow.record_version,
                reason: reason.trim().to_owned(),
                key,
            }));
        })
    };
    let got_acted = acted.read();
    let (decision_saving, decision_saved, decision_error) = match (*got_acted).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (decision_draft.read().is_some(), None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (decision_draft.read().is_some(), None, None),
    };
    let got_assigned = assigned.read();
    let (assign_saving, assign_saved, assign_error) = match (*got_assigned).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (assign_draft.read().is_some(), None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (assign_draft.read().is_some(), None, None),
    };
    let got_updated = updated.read();
    let (update_saving, update_saved, update_error) = match (*got_updated).as_ref() {
        Some(Ok(Some(done))) => (false, Some(done.clone()), None),
        Some(Ok(None)) => (update_draft.read().is_some(), None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (update_draft.read().is_some(), None, None),
    };
    let update_replay_held_now = initial_update_replay_held(
        update_draft.read().as_ref(),
        &id,
        update_error.as_ref(),
    );
    let submit_update = {
        let current_record = ready_record.clone();
        let replay_for_submit = update_replay_held_now;
        Callback::new(move |_: ()| {
            if replay_for_submit {
                update_key_error.set(None);
                let mut r = updated;
                r.restart();
                return;
            }
            let Some(record) = current_record.clone() else {
                return;
            };
            let tracking = record.tracking_mode.clone();
            let allocations = if tracking == "lot" || tracking == "serial" {
                vec![InitialCountAllocation {
                    lot_id: None,
                    lot_code: if tracking == "lot" {
                        Some(update_lot_code.read().trim().to_owned())
                    } else {
                        None
                    },
                    serial_number: if tracking == "serial" {
                        Some(update_serial.read().trim().to_owned())
                    } else {
                        None
                    },
                    manufactured_date: {
                        let value = update_manufactured.read().trim().to_owned();
                        if value.is_empty() { None } else { Some(value) }
                    },
                    expiry_date: {
                        let value = update_expiry.read().trim().to_owned();
                        if value.is_empty() { None } else { Some(value) }
                    },
                    counted_quantity: update_lot_quantity.read().trim().to_owned(),
                    unit_cost: {
                        let value = update_lot_cost.read().trim().to_owned();
                        if value.is_empty() { None } else { Some(value) }
                    },
                }]
            } else {
                Vec::new()
            };
            let counted = if tracking == "lot" || tracking == "serial" {
                initial_lot_total(&allocations).unwrap_or_default()
            } else {
                update_quantity.read().trim().to_owned()
            };
            if !initial_update_ok(
                &record,
                &update_date.read().clone(),
                &update_reason.read().clone(),
                &counted,
                &update_unit_cost.read().clone(),
                &allocations,
            ) {
                return;
            }
            let Some(key) = intent_key() else {
                update_key_error.set(Some(
                    "A secure submission key could not be created. Try again.".to_owned(),
                ));
                return;
            };
            update_key_error.set(None);
            update_draft.set(Some(InitialUpdateDraft {
                id: record.id.clone(),
                expected_version: record.version,
                warehouse_id: record.warehouse_id.clone(),
                product_id: record.product_id.clone(),
                count_date: update_date.read().trim().to_owned(),
                reason: update_reason.read().trim().to_owned(),
                counted_quantity: counted,
                unit_cost: if tracking == "none" {
                    Some(update_unit_cost.read().trim().to_owned())
                } else {
                    None
                },
                allocations,
                key,
            }));
        })
    };
    let record_block = match &ready_record {
        Some(record) => initial_record_block(record, ready_currency.as_deref()),
        None => rsx! {},
    };
    let flow_block = match (&flow_view, &ready_flow) {
        (_, Some(current)) => initial_flow_block(current),
        (View::Wait, _) => rsx! { p { class: "svc-muted", "Loading count flow…" } },
        (View::Fail(error), _) => fail_block(error, retry_flow),
        (View::Ready(_), _) => rsx! { p { class: "svc-muted", "Count flow does not belong to this record version." } },
    };
    let decision_ids = initial_attachment_ids(&attachments_text.read().clone());
    let decision_reason_now = decision_reason.read().clone();
    let assign_reason_now = assign_reason.read().clone();
    let update_date_now = update_date.read().clone();
    let update_reason_now = update_reason.read().clone();
    let update_quantity_now = update_quantity.read().clone();
    let update_unit_cost_now = update_unit_cost.read().clone();
    let update_lot_code_now = update_lot_code.read().clone();
    let update_serial_now = update_serial.read().clone();
    let update_lot_quantity_now = update_lot_quantity.read().clone();
    let update_lot_cost_now = update_lot_cost.read().clone();
    let update_manufactured_now = update_manufactured.read().clone();
    let update_expiry_now = update_expiry.read().clone();
    let update_tracking_now = ready_record
        .as_ref()
        .map(|record| record.tracking_mode.clone())
        .unwrap_or_default();
    let update_allocations_now = if update_tracking_now == "lot"
        || update_tracking_now == "serial"
    {
        vec![InitialCountAllocation {
            lot_id: None,
            lot_code: if update_tracking_now == "lot" {
                Some(update_lot_code_now.trim().to_owned())
            } else {
                None
            },
            serial_number: if update_tracking_now == "serial" {
                Some(update_serial_now.trim().to_owned())
            } else {
                None
            },
            manufactured_date: {
                let value = update_manufactured_now.trim().to_owned();
                if value.is_empty() { None } else { Some(value) }
            },
            expiry_date: {
                let value = update_expiry_now.trim().to_owned();
                if value.is_empty() { None } else { Some(value) }
            },
            counted_quantity: update_lot_quantity_now.trim().to_owned(),
            unit_cost: {
                let value = update_lot_cost_now.trim().to_owned();
                if value.is_empty() { None } else { Some(value) }
            },
        }]
    } else {
        Vec::new()
    };
    let update_counted_now = if update_tracking_now == "lot"
        || update_tracking_now == "serial"
    {
        initial_lot_total(&update_allocations_now).unwrap_or_default()
    } else {
        update_quantity_now.trim().to_owned()
    };
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Service initial physical stock count", &holding_slug)}
            section { class: "svc-card", aria_label: "Initial physical stock count record",
                if let Some(done) = &decision_saved {
                    div { class: "svc-notice", role: "status",
                        p { class: "svc-notice-title", "Saved" }
                        p { class: "svc-muted", "{done.status} · {done.id} · version {done.version}" }
                        if let Some(journal) = &done.journal_id {
                            p { class: "svc-muted", "Posted journal evidence: {journal}" }
                        }
                        div { class: "svc-actions",
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh initial count" }
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| { decision_draft.set(None); decision_key_error.set(None); }, "Dismiss" }
                        }
                    }
                }
                if let Some(done) = &assign_saved {
                    div { class: "svc-notice", role: "status",
                        p { class: "svc-notice-title", "Saved" }
                        p { class: "svc-muted", "Assigned · {done.id} · version {done.version}" }
                        div { class: "svc-actions",
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh initial count" }
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| { assign_draft.set(None); assign_key_error.set(None); }, "Dismiss" }
                        }
                    }
                }
                if let Some(done) = &update_saved {
                    div { class: "svc-notice", role: "status",
                        p { class: "svc-notice-title", "Saved" }
                        p { class: "svc-muted", "{done.status} · {done.id} · version {done.version}" }
                        div { class: "svc-actions",
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh initial count" }
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| { update_draft.set(None); update_key_error.set(None); }, "Dismiss" }
                        }
                    }
                }
                if let Some(key_error) = decision_key_error.read().as_deref() {
                    p { class: "svc-error", role: "alert", "{key_error}" }
                }
                if let Some(key_error) = assign_key_error.read().as_deref() {
                    p { class: "svc-error", role: "alert", "{key_error}" }
                }
                if let Some(key_error) = update_key_error.read().as_deref() {
                    p { class: "svc-error", role: "alert", "{key_error}" }
                }
                match ws_view {
                    View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                    View::Fail(record_error) => fail_block(record_error, retry_record),
                    View::Ready(_) => {
                        if !ready_available {
                            rsx! {
                                div { class: "svc-notice",
                                    p { class: "svc-notice-title", "View only" }
                                    p { class: "svc-muted", "{initial_unavailable_text(unavailable_reason.as_deref())}" }
                                }
                            }
                        } else if let Some(record) = &ready_record {
                            rsx! {
                                {record_block}
                                if initial_update_open(record) && update_saved.is_none() {
                                    div { class: "svc-form",
                                        p { class: "svc-muted", "Correct this count before review. The warehouse and stock item stay the same, and the count returns to draft at the next version." }
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-edit-date", "Count date" }
                                            input {
                                                id: "svc-count-edit-date",
                                                class: "svc-input",
                                                r#type: "date",
                                                value: "{update_date_now}",
                                                disabled: update_saving,
                                                onchange: move |event| update_date.set(event.value()),
                                            }
                                        }
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-edit-reason", "Physical-count evidence and reason" }
                                            input {
                                                id: "svc-count-edit-reason",
                                                class: "svc-input",
                                                r#type: "text",
                                                placeholder: "Physical-count evidence and reason",
                                                value: "{update_reason_now}",
                                                disabled: update_saving,
                                                oninput: move |event| update_reason.set(event.value()),
                                            }
                                        }
                                        if record.tracking_mode == "serial" {
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-edit-serial", "Serial" }
                                                input {
                                                    id: "svc-count-edit-serial",
                                                    class: "svc-input",
                                                    r#type: "text",
                                                    placeholder: "Serial",
                                                    value: "{update_serial_now}",
                                                    disabled: update_saving,
                                                    oninput: move |event| update_serial.set(event.value()),
                                                }
                                            }
                                        } else if record.tracking_mode == "lot" {
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-edit-lot", "Actual lot code" }
                                                input {
                                                    id: "svc-count-edit-lot",
                                                    class: "svc-input",
                                                    r#type: "text",
                                                    placeholder: "Actual lot code",
                                                    value: "{update_lot_code_now}",
                                                    disabled: update_saving,
                                                    oninput: move |event| update_lot_code.set(event.value()),
                                                }
                                            }
                                        }
                                        if record.tracking_mode == "lot" || record.tracking_mode == "serial" {
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-edit-lot-qty", "Physical quantity" }
                                                input {
                                                    id: "svc-count-edit-lot-qty",
                                                    class: "svc-input",
                                                    r#type: "text",
                                                    placeholder: "0",
                                                    value: "{update_lot_quantity_now}",
                                                    disabled: update_saving,
                                                    oninput: move |event| update_lot_quantity.set(event.value()),
                                                }
                                            }
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-edit-lot-cost", "Verified unit cost" }
                                                input {
                                                    id: "svc-count-edit-lot-cost",
                                                    class: "svc-input",
                                                    r#type: "text",
                                                    placeholder: "0",
                                                    value: "{update_lot_cost_now}",
                                                    disabled: update_saving,
                                                    oninput: move |event| update_lot_cost.set(event.value()),
                                                }
                                            }
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-edit-manufactured", "Manufactured date" }
                                                input {
                                                    id: "svc-count-edit-manufactured",
                                                    class: "svc-input",
                                                    r#type: "date",
                                                    value: "{update_manufactured_now}",
                                                    disabled: update_saving,
                                                    onchange: move |event| update_manufactured.set(event.value()),
                                                }
                                            }
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-edit-expiry", "Expiry date" }
                                                input {
                                                    id: "svc-count-edit-expiry",
                                                    class: "svc-input",
                                                    r#type: "date",
                                                    value: "{update_expiry_now}",
                                                    disabled: update_saving,
                                                    onchange: move |event| update_expiry.set(event.value()),
                                                }
                                            }
                                        } else {
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-edit-qty", "Actual counted quantity" }
                                                input {
                                                    id: "svc-count-edit-qty",
                                                    class: "svc-input",
                                                    r#type: "text",
                                                    placeholder: "0",
                                                    value: "{update_quantity_now}",
                                                    disabled: update_saving,
                                                    oninput: move |event| update_quantity.set(event.value()),
                                                }
                                            }
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-edit-cost", "Verified unit cost" }
                                                input {
                                                    id: "svc-count-edit-cost",
                                                    class: "svc-input",
                                                    r#type: "text",
                                                    placeholder: "0",
                                                    value: "{update_unit_cost_now}",
                                                    disabled: update_saving,
                                                    oninput: move |event| update_unit_cost.set(event.value()),
                                                }
                                            }
                                        }
                                    }
                                    div { class: "svc-actions",
                                        button {
                                            class: "svc-btn",
                                            disabled: update_saving || !initial_update_ok(record, &update_date_now, &update_reason_now, &update_counted_now, &update_unit_cost_now, &update_allocations_now),
                                            onclick: move |_| submit_update.call(()),
                                            if update_saving { "Saving…" } else if update_replay_held_now { "Retry save" } else { "Save corrected count" }
                                        }
                                        if update_saving {
                                            span { class: "svc-muted", role: "status", "Saving…" }
                                        }
                                    }
                                }
                                if allowed_actions.is_empty() {
                                    p { class: "svc-muted", "No further step is available for this count in your role." }
                                } else if decision_saved.is_none() {
                                    div { class: "svc-form",
                                        div { class: "svc-filter",
                                            label { class: "svc-label", r#for: "svc-count-action", "Original step" }
                                            select {
                                                id: "svc-count-action",
                                                class: "svc-input",
                                                value: "{action_now.wire()}",
                                                disabled: decision_saving || decision_locked_now,
                                                onchange: move |event| {
                                                    let picked = event.value();
                                                    for act in InitialCountAction::ALL {
                                                        if act.wire() == picked {
                                                            action_pick.set(act);
                                                        }
                                                    }
                                                },
                                                for act in allowed_actions.clone() {
                                                    option { key: "{act.wire()}", value: "{act.wire()}", "{act.label()}" }
                                                }
                                            }
                                        }
                                        if action_now == InitialCountAction::Submit {
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-attachments", "Attached evidence set ids" }
                                                input {
                                                    id: "svc-count-attachments",
                                                    class: "svc-input",
                                                    r#type: "text",
                                                    placeholder: "Evidence set ids, comma separated (optional)",
                                                    value: "{attachments_text.read().clone()}",
                                                    disabled: decision_saving || decision_locked_now,
                                                    oninput: move |event| attachments_text.set(event.value()),
                                                }
                                            }
                                        } else {
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-decision-reason", "Reviewed reason" }
                                                input {
                                                    id: "svc-count-decision-reason",
                                                    class: "svc-input",
                                                    r#type: "text",
                                                    placeholder: "Reviewed reason",
                                                    value: "{decision_reason_now}",
                                                    disabled: decision_saving || decision_locked_now,
                                                    oninput: move |event| decision_reason.set(event.value()),
                                                }
                                            }
                                        }
                                    }
                                    div { class: "svc-actions",
                                        button {
                                            class: "svc-btn",
                                            disabled: decision_saving || (!decision_locked_now && !initial_action_ok(record, action_now, &decision_reason_now, &decision_ids)),
                                            onclick: move |_| submit_decision.call(()),
                                            if decision_saving { "Saving…" } else if decision_locked_now { "Try again" } else { "{action_now.label()}" }
                                        }
                                        if decision_saving {
                                            span { class: "svc-muted", role: "status", "Saving…" }
                                        }
                                    }
                                    p { class: "svc-muted", "Debit Inventory and credit variance expense 5400 in the current period. Review the verified physical costs before posting." }
                                }
                                {flow_block}
                                if let Some(current_flow) = &ready_flow {
                                    if initial_assign_open(current_flow) && assign_saved.is_none() {
                                        div { class: "svc-form",
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-step", "Step" }
                                                select {
                                                    id: "svc-count-step",
                                                    class: "svc-input",
                                                    value: "{step_now}",
                                                    disabled: assign_saving || assign_locked_now,
                                                    onchange: move |event| { step_pick.set(event.value()); user_pick.set(String::new()); },
                                                    option { value: "", "Choose step" }
                                                    for step in current_flow.steps.clone().into_iter().filter(|s| s.status != "recorded" && !s.candidates.is_empty()) {
                                                        option { key: "{step.key}", value: "{step.key}", "{step.action}" }
                                                    }
                                                }
                                            }
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-user", "Original eligible responsible person" }
                                                select {
                                                    id: "svc-count-user",
                                                    class: "svc-input",
                                                    value: "{user_now}",
                                                    disabled: assign_saving || assign_locked_now,
                                                    onchange: move |event| user_pick.set(event.value()),
                                                    option { value: "", "Choose actual eligible person" }
                                                    if let Some(step) = current_flow.steps.iter().find(|s| s.key == step_now) {
                                                        for person in step.candidates.clone() {
                                                            option { key: "{person.user_id}", value: "{person.user_id}", "{person.name} · {person.team_name}" }
                                                        }
                                                    }
                                                }
                                            }
                                            div { class: "svc-filter",
                                                label { class: "svc-label", r#for: "svc-count-assign-reason", "Assignment reason" }
                                                input {
                                                    id: "svc-count-assign-reason",
                                                    class: "svc-input",
                                                    r#type: "text",
                                                    placeholder: "Assignment reason",
                                                    value: "{assign_reason_now}",
                                                    disabled: assign_saving || assign_locked_now,
                                                    oninput: move |event| assign_reason.set(event.value()),
                                                }
                                            }
                                        }
                                        div { class: "svc-actions",
                                            button {
                                                class: "svc-btn",
                                                disabled: assign_saving || (!assign_locked_now && !initial_assign_ok(current_flow, &step_now, &user_now, &assign_reason_now)),
                                                onclick: move |_| submit_assign.call(()),
                                                if assign_saving { "Saving…" } else if assign_locked_now { "Try again" } else { "Assign this count only" }
                                            }
                                            if assign_saving {
                                                span { class: "svc-muted", role: "status", "Saving…" }
                                            }
                                        }
                                    }
                                }
                                div { class: "svc-actions",
                                    button { class: "svc-btn svc-btn-ghost", disabled: decision_saving || assign_saving || update_saving, onclick: move |_| refresh.call(()), "Reload current count" }
                                }
                            }
                        } else {
                            not_found("Initial count not found")
                        }
                    }
                }
                if let Some(error) = &assign_error {
                    if job_reload(error) {
                        div { class: "svc-load-error",
                            p { class: "svc-error", role: "alert", "{error_line(error)}" }
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh initial count" }
                        }
                    } else {
                        {fail_block(error, retry_assigned)}
                    }
                }
                if let Some(error) = &decision_error {
                    if job_reload(error) {
                        div { class: "svc-load-error",
                            p { class: "svc-error", role: "alert", "{error_line(error)}" }
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh initial count" }
                        }
                    } else {
                        {fail_block(error, retry_acted)}
                    }
                }
                if let Some(error) = &update_error {
                    if job_reload(error) {
                        div { class: "svc-load-error",
                            p { class: "svc-error", role: "alert", "{error_line(error)}" }
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh initial count" }
                        }
                    } else {
                        {fail_block(error, retry_updated)}
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CollaborationList(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}collaboration", scope_key(&holding_slug, &port));
    rsx! {
        CollaborationListBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn CollaborationListBodyView(port: SvcPort, holding_slug: String) -> Element {
    collaboration_list_body(port.0, holding_slug)
}

fn collaboration_list_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_collaboration().await }
    });
    let mut picked_rel = use_signal(|| None::<String>);
    let mut picked_card = use_signal(|| None::<String>);
    let mut link_source_type = use_signal(|| "field_service_order".to_owned());
    let mut link_source_id = use_signal(String::new);
    let mut link_target_type = use_signal(|| "support_ticket".to_owned());
    let mut link_target_id = use_signal(String::new);
    let mut link_relation = use_signal(|| "related".to_owned());
    let mut link_reason = use_signal(String::new);
    let mut link_draft = use_signal(|| None::<LinkDraft>);
    let mut link_key_error = use_signal(|| None::<String>);
    let mut unlink_reason = use_signal(String::new);
    let mut unlink_draft = use_signal(|| None::<UnlinkDraft>);
    let mut unlink_key_error = use_signal(|| None::<String>);
    let mut new_source_id = use_signal(String::new);
    let mut new_title = use_signal(String::new);
    let mut new_owner = use_signal(String::new);
    let mut new_due = use_signal(String::new);
    let mut new_reason = use_signal(String::new);
    let mut new_card_draft = use_signal(|| None::<NewCardDraft>);
    let mut new_card_key_error = use_signal(|| None::<String>);
    let mut act_pick = use_signal(|| CardAct::Complete);
    let mut act_owner = use_signal(String::new);
    let mut act_due = use_signal(String::new);
    let mut act_evidence = use_signal(String::new);
    let mut act_reason = use_signal(String::new);
    let mut card_draft = use_signal(|| None::<CardDraft>);
    let mut card_key_error = use_signal(|| None::<String>);
    let second = port.clone();
    let linked = use_resource(move || {
        let p = second.clone();
        async move {
            let current = link_draft.read().clone();
            match current {
                Some(want) => p
                    .create_relation(
                        &want.source_type,
                        &want.source_id,
                        &want.target_type,
                        &want.target_id,
                        &want.relation,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let unlinked = use_resource(move || {
        let p = third.clone();
        async move {
            let current = unlink_draft.read().clone();
            match current {
                Some(want) => p
                    .remove_relation(&want.id, want.expected_version, &want.reason, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let fourth = port.clone();
    let created = use_resource(move || {
        let p = fourth.clone();
        async move {
            let current = new_card_draft.read().clone();
            match current {
                Some(want) => p
                    .create_card(
                        &want.source_id,
                        &want.title,
                        &want.owner_id,
                        want.due_at,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let fifth = port.clone();
    let changed = use_resource(move || {
        let p = fifth.clone();
        async move {
            let current = card_draft.read().clone();
            match current {
                Some(want) => p
                    .change_card(
                        &want.id,
                        want.action,
                        want.expected_version,
                        want.owner_id.as_deref(),
                        want.due_at,
                        want.evidence.as_deref(),
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let page = match view((*got).as_ref()) {
        View::Ready(page) => Some(page.clone()),
        _ => None,
    };
    let list_error = match view((*got).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let waiting = (*got).is_none();
    let can_write = page.as_ref().is_some_and(|page| page.can_write);
    let can_review = page.as_ref().is_some_and(|page| page.can_review);
    let people_now: Vec<Person> = page
        .as_ref()
        .map(|page| page.people.clone())
        .unwrap_or_default();
    let rel_rows: Vec<Row> = page
        .as_ref()
        .map(|page| page.relations.iter().map(relation_row).collect())
        .unwrap_or_default();
    let card_rows: Vec<Row> = page
        .as_ref()
        .map(|page| page.cards.iter().map(card_row).collect())
        .unwrap_or_default();
    let shown_rel = page.as_ref().and_then(|page| {
        picked_rel
            .read()
            .as_ref()
            .and_then(|id| page.relations.iter().find(|rel| &rel.id == id).cloned())
    });
    let shown_card = page.as_ref().and_then(|page| {
        picked_card
            .read()
            .as_ref()
            .and_then(|id| page.cards.iter().find(|card| &card.id == id).cloned())
    });
    let got_linked = linked.read();
    let saved_link = match view((*got_linked).as_ref()) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let link_error = match view((*got_linked).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving_link =
        link_draft.read().is_some() && *linked.state().read() == UseResourceState::Pending;
    let got_unlinked = unlinked.read();
    let saved_unlink = match view((*got_unlinked).as_ref()) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let unlink_error = match view((*got_unlinked).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving_unlink =
        unlink_draft.read().is_some() && *unlinked.state().read() == UseResourceState::Pending;
    let got_created = created.read();
    let saved_card = match view((*got_created).as_ref()) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let new_card_error = match view((*got_created).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving_new_card =
        new_card_draft.read().is_some() && *created.state().read() == UseResourceState::Pending;
    let got_changed = changed.read();
    let saved_change = match view((*got_changed).as_ref()) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let change_error = match view((*got_changed).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving_change =
        card_draft.read().is_some() && *changed.state().read() == UseResourceState::Pending;
    let link_replay_held_now = {
        let held = link_draft.read().clone();
        link_replay_held(held.as_ref(), link_error.as_ref())
    };
    let new_card_replay_held_now = {
        let held = new_card_draft.read().clone();
        new_card_replay_held(held.as_ref(), new_card_error.as_ref())
    };
    let unlink_replay_held_now = {
        let held = unlink_draft.read().clone();
        let shown_id = shown_rel
            .as_ref()
            .map(|rel| rel.id.clone())
            .unwrap_or_default();
        unlink_replay_held(held.as_ref(), &shown_id, unlink_error.as_ref())
    };
    let card_replay_held_now = {
        let held = card_draft.read().clone();
        let shown_id = shown_card
            .as_ref()
            .map(|card| card.id.clone())
            .unwrap_or_default();
        card_replay_held(held.as_ref(), &shown_id, change_error.as_ref())
    };
    let action_now = {
        let held = act_pick.read().clone();
        let allowed = shown_card
            .as_ref()
            .map(|card| card_actions(card, can_write, can_review));
        match allowed {
            Some(list) if list.contains(&held) => held,
            Some(mut list) if !list.is_empty() => list.remove(0),
            _ => held,
        }
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_link = Callback::new(move |_: ()| {
        let mut r = linked;
        r.restart();
    });
    let retry_unlink = Callback::new(move |_: ()| {
        let mut r = unlinked;
        r.restart();
    });
    let retry_created = Callback::new(move |_: ()| {
        let mut r = created;
        r.restart();
    });
    let retry_changed = Callback::new(move |_: ()| {
        let mut r = changed;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
        link_draft.set(None);
        link_key_error.set(None);
        link_source_id.set(String::new());
        link_target_id.set(String::new());
        link_reason.set(String::new());
        unlink_draft.set(None);
        unlink_key_error.set(None);
        unlink_reason.set(String::new());
        new_card_draft.set(None);
        new_card_key_error.set(None);
        new_source_id.set(String::new());
        new_title.set(String::new());
        new_owner.set(String::new());
        new_due.set(String::new());
        new_reason.set(String::new());
        card_draft.set(None);
        card_key_error.set(None);
        act_owner.set(String::new());
        act_due.set(String::new());
        act_evidence.set(String::new());
        act_reason.set(String::new());
    });
    let link_key_error_now = link_key_error.read().clone();
    let unlink_key_error_now = unlink_key_error.read().clone();
    let new_card_key_error_now = new_card_key_error.read().clone();
    let card_key_error_now = card_key_error.read().clone();
    let want_rel = picked_rel.read().clone();
    let want_card = picked_card.read().clone();
    let link_handlers = LinkHandlers {
        source_type: Callback::new(move |value: String| link_source_type.set(value)),
        source_id: Callback::new(move |value: String| link_source_id.set(value)),
        target_type: Callback::new(move |value: String| link_target_type.set(value)),
        target_id: Callback::new(move |value: String| link_target_id.set(value)),
        relation: Callback::new(move |value: String| link_relation.set(value)),
        reason: Callback::new(move |value: String| link_reason.set(value)),
        submit: {
            let replay_for_submit = link_replay_held_now;
            let linked_for_submit = linked;
            Callback::new(move |_: ()| {
                if link_draft.read().is_some() && linked_for_submit.pending() {
                    return;
                }
                if replay_for_submit {
                    link_key_error.set(None);
                    let mut r = linked_for_submit;
                    r.restart();
                    return;
                }
                let source_type = link_source_type.read().clone();
            let source_id = link_source_id.read().clone();
            let target_type = link_target_type.read().clone();
            let target_id = link_target_id.read().clone();
            let relation = link_relation.read().clone();
            let text = link_reason.read().clone();
            if !link_draft_ok(
                &source_type,
                &source_id,
                &target_type,
                &target_id,
                &relation,
                &text,
            ) {
                return;
            }
            let Some(key) = intent_key() else {
                link_key_error.set(Some(
                    "A secure submission key could not be created. Try again.".to_owned(),
                ));
                return;
            };
            link_key_error.set(None);
            link_draft.set(Some(LinkDraft {
                source_type: source_type.trim().to_owned(),
                source_id: source_id.trim().to_owned(),
                target_type: target_type.trim().to_owned(),
                target_id: target_id.trim().to_owned(),
                relation: relation.trim().to_owned(),
                reason: text.trim().to_owned(),
                key,
            }));
            })
        },
        refresh,
        retry: retry_link,
        dismiss: Callback::new(move |_: ()| {
            link_draft.set(None);
            link_key_error.set(None);
        }),
    };
    let unlink_handlers = UnlinkHandlers {
        reason: Callback::new(move |value: String| unlink_reason.set(value)),
        submit: {
            let rel_for_submit = shown_rel.clone();
            let replay_for_submit = unlink_replay_held_now;
            let saved_for_submit = unlinked;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    unlink_key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                if unlink_draft.read().is_some() && saved_for_submit.pending() {
                    return;
                }
                let Some(rel) = rel_for_submit.clone() else {
                    return;
                };
                let text = unlink_reason.read().clone();
                if !unlink_draft_ok(&text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    unlink_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                unlink_key_error.set(None);
                unlink_draft.set(Some(UnlinkDraft {
                    id: rel.id.clone(),
                    expected_version: rel.version,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_unlink,
        dismiss: Callback::new(move |_: ()| {
            unlink_draft.set(None);
            unlink_key_error.set(None);
        }),
    };
    let new_card_handlers = NewCardHandlers {
        source_id: Callback::new(move |value: String| new_source_id.set(value)),
        title: Callback::new(move |value: String| new_title.set(value)),
        owner: Callback::new(move |value: String| new_owner.set(value)),
        due: Callback::new(move |value: String| new_due.set(value)),
        reason: Callback::new(move |value: String| new_reason.set(value)),
        submit: {
            let replay_for_submit = new_card_replay_held_now;
            let created_for_submit = created;
            Callback::new(move |_: ()| {
                if new_card_draft.read().is_some() && created_for_submit.pending() {
                    return;
                }
                if replay_for_submit {
                    new_card_key_error.set(None);
                    let mut r = created_for_submit;
                    r.restart();
                    return;
                }
                let source_id = new_source_id.read().clone();
            let title = new_title.read().clone();
            let owner = new_owner.read().clone();
            let due = new_due.read().clone();
            let text = new_reason.read().clone();
            if !new_card_draft_ok(&source_id, &title, &owner, &due, &text) {
                return;
            }
            let Some(at) = epoch_at(&due) else {
                return;
            };
            let Some(key) = intent_key() else {
                new_card_key_error.set(Some(
                    "A secure submission key could not be created. Try again.".to_owned(),
                ));
                return;
            };
            new_card_key_error.set(None);
            new_card_draft.set(Some(NewCardDraft {
                source_id: source_id.trim().to_owned(),
                title: title.trim().to_owned(),
                owner_id: owner.trim().to_owned(),
                due_at: at,
                reason: text.trim().to_owned(),
                key,
            }));
            })
        },
        refresh,
        retry: retry_created,
        dismiss: Callback::new(move |_: ()| {
            new_card_draft.set(None);
            new_card_key_error.set(None);
        }),
    };
    let card_handlers = CardHandlers {
        pick: Callback::new(move |act: CardAct| act_pick.set(act)),
        owner: Callback::new(move |value: String| act_owner.set(value)),
        due: Callback::new(move |value: String| act_due.set(value)),
        evidence: Callback::new(move |value: String| act_evidence.set(value)),
        reason: Callback::new(move |value: String| act_reason.set(value)),
        submit: {
            let card_for_submit = shown_card.clone();
            let replay_for_submit = card_replay_held_now;
            let saved_for_submit = changed;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    card_key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                if card_draft.read().is_some() && saved_for_submit.pending() {
                    return;
                }
                let Some(card) = card_for_submit.clone() else {
                    return;
                };
                if !card_actions(&card, can_write, can_review).contains(&action_now) {
                    return;
                }
                let owner = act_owner.read().clone();
                let due = act_due.read().clone();
                let evidence = act_evidence.read().clone();
                let text = act_reason.read().clone();
                if !card_draft_ok(action_now, &owner, &due, &evidence, &text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    card_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                card_key_error.set(None);
                card_draft.set(Some(CardDraft {
                    id: card.id.clone(),
                    action: action_now,
                    expected_version: card.version,
                    owner_id: if action_now.needs_owner() {
                        Some(owner.trim().to_owned())
                    } else {
                        None
                    },
                    due_at: if action_now.needs_owner() {
                        epoch_at(&due)
                    } else {
                        None
                    },
                    evidence: if action_now.needs_evidence() {
                        Some(evidence.trim().to_owned())
                    } else {
                        None
                    },
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_changed,
        dismiss: Callback::new(move |_: ()| {
            card_draft.set(None);
            card_key_error.set(None);
        }),
    };
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Collaboration", &holding_slug)}
            section { class: "svc-card", aria_label: "Collaboration",
                h2 { class: "svc-h2", "Collaboration" }
                p { class: "svc-muted", "Link Service orders and route accountable actions with their authorized source records." }
                if waiting {
                    p { class: "svc-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if page.is_some() && rel_rows.is_empty() {
                    div { class: "svc-empty",
                        p { class: "svc-empty-title", "No links yet" }
                        p { class: "svc-muted", "Linked Service orders and support tickets will appear here." }
                    }
                }
                div { class: "svc-rows",
                    for row in rel_rows.clone() {
                        button {
                            key: "rel-{row.id}",
                            class: if want_rel.as_ref() == Some(&row.id) { "svc-row svc-row-active" } else { "svc-row" },
                            aria_pressed: if want_rel.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                picked_rel.set(Some(row.id.clone()));
                                unlink_draft.set(None);
                                unlink_key_error.set(None);
                                unlink_reason.set(String::new());
                            },
                            span {
                                span { class: "svc-row-title", "{row.title}" }
                                span { class: "svc-row-sub", "{row.sub}" }
                            }
                            span { class: "svc-row-tag", "{row.tag}" }
                        }
                    }
                }
                if page.is_some() && card_rows.is_empty() {
                    div { class: "svc-empty",
                        p { class: "svc-empty-title", "No action cards yet" }
                        p { class: "svc-muted", "Accountable actions for Service orders will appear here." }
                    }
                }
                div { class: "svc-rows",
                    for row in card_rows.clone() {
                        button {
                            key: "card-{row.id}",
                            class: if want_card.as_ref() == Some(&row.id) { "svc-row svc-row-active" } else { "svc-row" },
                            aria_pressed: if want_card.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                picked_card.set(Some(row.id.clone()));
                                card_draft.set(None);
                                card_key_error.set(None);
                                act_owner.set(String::new());
                                act_due.set(String::new());
                                act_evidence.set(String::new());
                                act_reason.set(String::new());
                            },
                            span {
                                span { class: "svc-row-title", "{row.title}" }
                                span { class: "svc-row-sub", "{row.sub}" }
                            }
                            span { class: "svc-row-tag", "{row.tag}" }
                        }
                    }
                }
            }
            if page.is_some() {
                {link_view(can_write, &link_source_type.read().clone(), &link_source_id.read().clone(), &link_target_type.read().clone(), &link_target_id.read().clone(), &link_relation.read().clone(), &link_reason.read().clone(), saving_link, link_replay_held_now, saved_link.as_ref(), link_error.as_ref(), link_key_error_now.as_deref(), link_handlers)}
                {new_card_view(can_write, &people_now, &new_source_id.read().clone(), &new_title.read().clone(), &new_owner.read().clone(), &new_due.read().clone(), &new_reason.read().clone(), saving_new_card, new_card_replay_held_now, saved_card.as_ref(), new_card_error.as_ref(), new_card_key_error_now.as_deref(), new_card_handlers)}
            }
            if let Some(rel) = &shown_rel {
                section { class: "svc-card", aria_label: "Linked records",
                    h2 { class: "svc-h2", "Linked records" }
                    {relation_detail(rel)}
                }
                {unlink_view(can_write, &unlink_reason.read().clone(), saving_unlink, unlink_replay_held_now, saved_unlink.as_ref(), unlink_error.as_ref(), unlink_key_error_now.as_deref(), unlink_handlers)}
            }
            if let Some(card) = &shown_card {
                section { class: "svc-card", aria_label: "Action card record",
                    h2 { class: "svc-h2", "Action card" }
                    {card_detail(card)}
                }
                {card_action_view(card, &people_now, can_write, can_review, action_now, &act_owner.read().clone(), &act_due.read().clone(), &act_evidence.read().clone(), &act_reason.read().clone(), saving_change, card_replay_held_now, saved_change.as_ref(), change_error.as_ref(), card_key_error_now.as_deref(), card_handlers)}
            }
        }
    }
}

pub fn InboxList(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}inbox", scope_key(&holding_slug, &port));
    rsx! {
        InboxListBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn InboxListBodyView(port: SvcPort, holding_slug: String) -> Element {
    inbox_list_body(port.0, holding_slug)
}

fn inbox_list_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_inbox().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut picked_act = use_signal(|| None::<InboxAct>);
    let mut draft = use_signal(|| None::<InboxDraft>);
    let mut key_error = use_signal(|| None::<String>);
    let second = port.clone();
    let saved = use_resource(move || {
        let p = second.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => {
                    let (read, archived) = want.act.patch();
                    p.set_inbox_state(&want.id, read, archived, &want.key)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let page = match view((*got).as_ref()) {
        View::Ready(page) => Some(page.clone()),
        _ => None,
    };
    let list_error = match view((*got).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let waiting = (*got).is_none();
    let can_write = page.as_ref().is_some_and(|page| page.can_write);
    let rows: Vec<Row> = page
        .as_ref()
        .map(|page| page.items.iter().map(inbox_row).collect())
        .unwrap_or_default();
    let shown = page.as_ref().and_then(|page| {
        picked
            .read()
            .as_ref()
            .and_then(|id| page.items.iter().find(|item| &item.id == id).cloned())
    });
    let got_saved = saved.read();
    let saved_receipt = match view((*got_saved).as_ref()) {
        View::Ready(Some(receipt))
            if draft
                .read()
                .as_ref()
                .is_some_and(|want| inbox_receipt_matches(want, receipt)) =>
        {
            Some(receipt.clone())
        }
        _ => None,
    };
    let save_error = match view((*got_saved).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && *saved.state().read() == UseResourceState::Pending;
    let inbox_locked_now = {
        let held = draft.read().clone();
        let shown_id = shown
            .as_ref()
            .map(|item| item.id.clone())
            .unwrap_or_default();
        inbox_replay_held(held.as_ref(), &shown_id, save_error.as_ref())
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_saved = Callback::new(move |_: ()| {
        let mut r = saved;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
        draft.set(None);
        key_error.set(None);
        picked_act.set(None);
    });
    let dismiss = Callback::new(move |_: ()| {
        draft.set(None);
        key_error.set(None);
        picked_act.set(None);
    });
    let submit = {
        let shown_for_submit = shown.clone();
        let replay_for_submit = inbox_locked_now;
        let saved_for_submit = saved;
        Callback::new(move |_: ()| {
            if replay_for_submit {
                key_error.set(None);
                let mut r = saved_for_submit;
                r.restart();
                return;
            }
            if draft.read().is_some() && saved_for_submit.pending() {
                return;
            }
            let Some(item) = shown_for_submit.clone() else {
                return;
            };
            let Some(act) = picked_act.read().clone() else {
                return;
            };
            if !inbox_draft_ok(act, &item, can_write) {
                return;
            }
            let Some(key) = intent_key() else {
                key_error.set(Some(
                    "A secure submission key could not be created. Try again.".to_owned(),
                ));
                return;
            };
            key_error.set(None);
            draft.set(Some(InboxDraft {
                id: item.id.clone(),
                act,
                key,
            }));
        })
    };
    let key_error_now = key_error.read().clone();
    let want_id = picked.read().clone();
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Inbox", &holding_slug)}
            section { class: "svc-card", aria_label: "Inbox",
                h2 { class: "svc-h2", "Inbox" }
                p { class: "svc-muted", "Notifications for your Field Service work. Mark an item read or archive it when you are done." }
                if waiting {
                    p { class: "svc-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if page.is_some() && rows.is_empty() {
                    div { class: "svc-empty",
                        p { class: "svc-empty-title", "No notifications" }
                        p { class: "svc-muted", "New Field Service notifications will appear here." }
                    }
                }
                if page.is_some() && !can_write {
                    {collab_view_only("You do not have permission to change inbox notifications in this workspace, so read and archive actions are unavailable here.")}
                }
                div { class: "svc-rows",
                    for row in rows.clone() {
                        button {
                            key: "inbox-{row.id}",
                            class: if want_id.as_ref() == Some(&row.id) { "svc-row svc-row-active" } else { "svc-row" },
                            aria_pressed: if want_id.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                picked.set(Some(row.id.clone()));
                                picked_act.set(None);
                                draft.set(None);
                                key_error.set(None);
                            },
                            span {
                                span { class: "svc-row-title", "{row.title}" }
                                span { class: "svc-row-sub", "{row.sub}" }
                            }
                            span { class: "svc-row-tag", "{row.tag}" }
                        }
                    }
                }
            }
            if let Some(item) = &shown {
                section { class: "svc-card", aria_label: "Notification",
                    h2 { class: "svc-h2", "Notification" }
                    {inbox_detail(item)}
                    if let Some(done) = saved_receipt.clone() {
                        {inbox_saved(&done, refresh.clone(), dismiss.clone())}
                    }
                    if let Some(key_error) = key_error_now.clone() {
                        p { class: "svc-error", role: "alert", "{key_error}" }
                    }
                    if saving {
                        p { class: "svc-muted", role: "status", "Saving…" }
                    } else if inbox_locked_now {
                        div { class: "svc-actions",
                            button {
                                class: "svc-btn",
                                onclick: move |_| submit.call(()),
                                "Try again"
                            }
                        }
                    } else if can_write && saved_receipt.is_none() {
                        div { class: "svc-actions",
                            for act in inbox_actions(item, can_write) {
                                button {
                                    key: "inbox-act-{act.label()}",
                                    class: "svc-btn",
                                    disabled: saving,
                                    onclick: move |_| {
                                        picked_act.set(Some(act));
                                        submit.call(());
                                    },
                                    "{act.label()}"
                                }
                            }
                        }
                    }
                    {collab_error(save_error.as_ref(), retry_saved, refresh)}
                }
            }
        }
    }
}

pub fn executive_metric_of(wire: &str) -> Option<ExecutiveMetric> {
    ExecutiveMetric::ALL
        .into_iter()
        .find(|metric| metric.wire() == wire)
}

pub fn executive_breakdown_of(wire: &str) -> Option<ExecutiveBreakdown> {
    ExecutiveBreakdown::ALL
        .into_iter()
        .find(|breakdown| breakdown.wire() == wire)
}

pub fn executive_day_millis(text: &str) -> Option<i64> {
    let text = text.trim();
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year = digits(&text[0..4])?;
    let month = digits(&text[5..7])?;
    let day = digits(&text[8..10])?;
    if !(1..=12).contains(&month) || day < 1 || day > month_days(year, month) {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400_000)
}

pub fn executive_query_of(
    metric: ExecutiveMetric,
    breakdown: ExecutiveBreakdown,
    from_text: &str,
    to_text: &str,
    search: &str,
) -> Option<ExecutiveQuery> {
    let query = ExecutiveQuery {
        access_only: false,
        metric,
        breakdown,
        from_at: executive_day_millis(from_text)?,
        to_at: executive_day_millis(to_text)?,
        search: search.trim().to_owned(),
        before: None,
        evidence_limit: None,
    };
    query.validate().ok().map(|()| query)
}

pub fn executive_row(row: &ExecutiveRow) -> Row {
    let sub = match (&row.numerator, &row.denominator) {
        (Some(done), Some(total)) => format!("{done} of {total} completed"),
        _ => row.value.clone().unwrap_or_default(),
    };
    Row {
        id: row.label.clone(),
        title: row.label.clone(),
        sub,
        tag: String::new(),
    }
}

pub fn executive_source_row(source: &ExecutiveSource) -> Row {
    Row {
        id: source.id.clone(),
        title: source.id.clone(),
        sub: join_bits(&[&source.label, &source.status]),
        tag: source.version.to_string(),
    }
}

pub fn executive_evidence_row(row: &ExecutiveEvidenceRow) -> Row {
    Row {
        id: row.id.clone(),
        title: row.id.clone(),
        sub: join_bits(&[
            &row.status,
            &stamp_at(&row.scheduled_at),
            &stamp_at(&row.visit_completed_at),
        ]),
        tag: row.version.to_string(),
    }
}

pub fn executive_next_cursor(
    rows: &[ExecutiveEvidenceRow],
    limit: usize,
) -> Option<(i64, String)> {
    if limit == 0 || rows.len() <= limit {
        return None;
    }
    let last = &rows[limit - 1];
    last.scheduled_at.map(|at| (at, last.id.clone()))
}

pub fn executive_evidence_query_of(
    from_text: &str,
    to_text: &str,
    currency: &str,
    search: &str,
) -> Option<ExecutiveEvidenceQuery> {
    let query = ExecutiveEvidenceQuery {
        from: from_text.trim().to_owned(),
        to: to_text.trim().to_owned(),
        currency: currency.trim().to_owned(),
        search: search.trim().to_owned(),
        cursor: None,
        limit: 25,
    };
    query.validate().ok().map(|()| query)
}

pub fn executive_evidence_open_ok(record_id: &str) -> bool {
    let id = record_id.trim();
    !id.is_empty() && id.chars().count() <= 200 && !id.chars().any(char::is_control)
}

pub fn executive_evidence_open_want(
    submitted: &ExecutiveEvidenceQuery,
    record_id: &str,
) -> Option<(ExecutiveEvidenceQuery, String)> {
    let id = record_id.trim();
    if !executive_evidence_open_ok(id) {
        return None;
    }
    let mut query = submitted.clone();
    query.cursor = None;
    Some((query, id.to_owned()))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveEvidenceSearchDraft {
    pub query: ExecutiveEvidenceQuery,
    pub key: String,
}

pub fn executive_evidence_search_draft(
    query: ExecutiveEvidenceQuery,
    held: Option<&ExecutiveEvidenceSearchDraft>,
    minted: Option<String>,
) -> Option<ExecutiveEvidenceSearchDraft> {
    if let Some(held) = held {
        if held.query == query {
            return Some(held.clone());
        }
    }
    let key = minted?;
    if key.trim().is_empty() {
        return None;
    }
    Some(ExecutiveEvidenceSearchDraft { query, key })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveEvidenceOpenDraft {
    pub query: ExecutiveEvidenceQuery,
    pub id: String,
    pub key: String,
}

pub fn executive_evidence_open_draft(
    submitted: &ExecutiveEvidenceQuery,
    record_id: &str,
    held: Option<&ExecutiveEvidenceOpenDraft>,
    minted: Option<String>,
) -> Option<ExecutiveEvidenceOpenDraft> {
    let (query, id) = executive_evidence_open_want(submitted, record_id)?;
    if let Some(held) = held {
        if held.query == query && held.id == id {
            return Some(held.clone());
        }
    }
    let key = minted?;
    if key.trim().is_empty() {
        return None;
    }
    Some(ExecutiveEvidenceOpenDraft { query, id, key })
}

pub fn executive_evidence_item_row(item: &ExecutiveEvidenceItem) -> Row {
    Row {
        id: item.id.clone(),
        title: item.label.clone(),
        sub: join_bits(&[&item.status, &item.summary]),
        tag: item.version.to_string(),
    }
}

pub fn executive_evidence_record_row(record: &ExecutiveEvidenceRecord) -> Row {
    Row {
        id: record.id.clone(),
        title: record.id.clone(),
        sub: join_bits(&[
            &record.status,
            &stamp_at(&Some(record.scheduled_at)),
            &stamp_at(&record.visit_completed_at),
        ]),
        tag: record.version.to_string(),
    }
}

#[allow(non_snake_case)]
pub fn ExecutiveScreen(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}executive", scope_key(&holding_slug, &port));
    rsx! {
        ExecutiveBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn ExecutiveBodyView(port: SvcPort, holding_slug: String) -> Element {
    executive_body(port.0, holding_slug)
}

fn executive_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let mut metric_pick = use_signal(|| ExecutiveMetric::Open);
    let mut breakdown_pick = use_signal(|| ExecutiveBreakdown::Default);
    let mut from_text = use_signal(String::new);
    let mut to_text = use_signal(String::new);
    let mut search_text = use_signal(String::new);
    let mut submitted = use_signal(|| None::<ExecutiveQuery>);
    let mut evidence_pages = use_signal(|| 0_usize);
    let first = port.clone();
    let probe = use_resource(move || {
        let p = first.clone();
        async move { p.executive_report(&ExecutiveQuery::probe()).await }
    });
    let second = port.clone();
    let report = use_resource(move || {
        let p = second.clone();
        async move {
            let want = submitted.read().clone();
            let result = match want.as_ref() {
                Some(query) => p.executive_report(query).await.map(Some),
                None => Ok(None),
            };
            fresh_or_none(selection_current(&want, &*submitted.read()), result)
        }
    });
    let third = port.clone();
    let evidence = use_resource(move || {
        let p = third.clone();
        async move {
            let base = submitted.read().clone();
            let pages = *evidence_pages.read();
            let Some(base) = base else {
                return Ok(None);
            };
            if pages == 0 || base.metric != ExecutiveMetric::Completion {
                return Ok(None);
            }
            let limit = 25_usize;
            let mut cursor: Option<(i64, String)> = None;
            let mut rows: Vec<ExecutiveEvidenceRow> = Vec::new();
            let mut more = false;
            for _ in 0..pages {
                let mut query = base.clone();
                query.evidence_limit = Some(limit);
                query.before = cursor.take();
                let page_result = p.executive_report(&query).await;
                let now = (submitted.read().clone(), *evidence_pages.read());
                if !selection_current(&(Some(base.clone()), pages), &now) {
                    return Ok(None);
                }
                match page_result? {
                    ExecutiveReport::Evidence(page) => {
                        cursor = executive_next_cursor(&page, limit);
                        more = cursor.is_some();
                        rows.extend(page.into_iter().take(limit));
                        if !more {
                            break;
                        }
                    }
                    _ => {
                        return Err(ServiceError::Unavailable(
                            "Unexpected Field report response.".into(),
                        ))
                    }
                }
            }
            Ok(Some((rows, more)))
        }
    });
    let retry_probe = Callback::new(move |_: ()| {
        let mut r = probe;
        r.restart();
    });
    let retry_report = Callback::new(move |_: ()| {
        let mut r = report;
        r.restart();
    });
    let retry_evidence = Callback::new(move |_: ()| {
        let mut r = evidence;
        r.restart();
    });
    let got_probe = probe.read();
    let probe_denied = matches!(
        view((*got_probe).as_ref()),
        View::Ready(ExecutiveReport::Probe(false))
    );
    let metric_now = *metric_pick.read();
    let breakdown_now = *breakdown_pick.read();
    let from_now = from_text.read().clone();
    let to_now = to_text.read().clone();
    let search_now = search_text.read().clone();
    let draft = executive_query_of(metric_now, breakdown_now, &from_now, &to_now, &search_now);
    let submitted_now = submitted.read().clone();
    let pages_now = *evidence_pages.read();
    let got_report = report.read();
    let got_evidence = evidence.read();
    let evidence_more = match view((*got_evidence).as_ref()) {
        View::Ready(Some((_, more))) => *more,
        _ => false,
    };
    let evidence_loading = matches!(view((*got_evidence).as_ref()), View::Wait);
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Field reports", &holding_slug)}
            section { class: "svc-card", aria_label: "Report access",
                match view((*got_probe).as_ref()) {
                    View::Wait => rsx! { p { class: "svc-muted", "Checking report access…" } },
                    View::Fail(error) => fail_block(error, retry_probe),
                    View::Ready(ExecutiveReport::Probe(true)) => rsx! {
                        p { class: "svc-muted", "Field reports are included in this workspace." }
                    },
                    View::Ready(ExecutiveReport::Probe(false)) => rsx! {
                        p { class: "svc-muted", "Field reports are not included in this workspace package. Ask an administrator if you need access." }
                    },
                    View::Ready(_) => rsx! {
                        p { class: "svc-muted", "Unexpected Field report response." }
                    },
                }
            }
            section { class: "svc-card", aria_label: "Report filters",
                div { class: "svc-filter",
                    label { class: "svc-label", r#for: "svc-exec-metric", "Report" }
                    select {
                        id: "svc-exec-metric",
                        class: "svc-input",
                        value: "{metric_now.wire()}",
                        disabled: probe_denied,
                        onchange: move |event| {
                            if let Some(metric) = executive_metric_of(&event.value()) {
                                metric_pick.set(metric);
                                if !metric.breakdowns().contains(&breakdown_pick.read().clone()) {
                                    breakdown_pick.set(ExecutiveBreakdown::Default);
                                }
                            }
                        },
                        for metric in ExecutiveMetric::ALL {
                            option { key: "{metric.wire()}", value: "{metric.wire()}", "{metric.label()}" }
                        }
                    }
                }
                div { class: "svc-filter",
                    label { class: "svc-label", r#for: "svc-exec-breakdown", "Breakdown" }
                    select {
                        id: "svc-exec-breakdown",
                        class: "svc-input",
                        value: "{breakdown_now.wire()}",
                        disabled: probe_denied,
                        onchange: move |event| {
                            if let Some(breakdown) = executive_breakdown_of(&event.value()) {
                                breakdown_pick.set(breakdown);
                            }
                        },
                        for breakdown in metric_now.breakdowns() {
                            option { key: "{breakdown.wire()}", value: "{breakdown.wire()}", "{breakdown.label()}" }
                        }
                    }
                }
                div { class: "svc-filter",
                    label { class: "svc-label", r#for: "svc-exec-from", "From date" }
                    input {
                        id: "svc-exec-from",
                        class: "svc-input",
                        r#type: "date",
                        value: "{from_now}",
                        disabled: probe_denied,
                        oninput: move |event| from_text.set(event.value()),
                    }
                }
                div { class: "svc-filter",
                    label { class: "svc-label", r#for: "svc-exec-to", "To date" }
                    input {
                        id: "svc-exec-to",
                        class: "svc-input",
                        r#type: "date",
                        value: "{to_now}",
                        disabled: probe_denied,
                        oninput: move |event| to_text.set(event.value()),
                    }
                }
                if metric_now == ExecutiveMetric::Completion {
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-exec-search", "Search orders" }
                        input {
                            id: "svc-exec-search",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Order id or status (optional)",
                            value: "{search_now}",
                            disabled: probe_denied,
                            oninput: move |event| search_text.set(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: probe_denied || draft.is_none(),
                        onclick: move |_| {
                            submitted.set(draft.clone());
                            evidence_pages.set(0);
                        },
                        "Run report"
                    }
                }
            }
            section { class: "svc-card", aria_label: "Report results",
                if submitted_now.is_none() {
                    p { class: "svc-muted", "Choose a report and date interval, then run the report." }
                } else {
                    match view((*got_report).as_ref()) {
                        View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_report),
                        View::Ready(Some(ExecutiveReport::Aggregate { rows, sources })) => rsx! {
                            if rows.is_empty() {
                                div { class: "svc-empty",
                                    p { class: "svc-empty-title", "No orders in this report" }
                                    p { class: "svc-muted", "No orders match this report and date interval." }
                                }
                            } else {
                                div { class: "svc-rows",
                                    for row in rows.iter().map(executive_row) {
                                        div { key: "exec-row-{row.id}", class: "svc-row",
                                            span { class: "svc-row-main",
                                                span { class: "svc-row-title", "{row.title}" }
                                                span { class: "svc-row-sub", "{row.sub}" }
                                            }
                                        }
                                    }
                                }
                            }
                            if !sources.is_empty() {
                                p { class: "svc-muted", "Orders in this report" }
                                div { class: "svc-rows",
                                    for row in sources.iter().map(executive_source_row) {
                                        div { key: "exec-source-{row.id}", class: "svc-row",
                                            span { class: "svc-row-main",
                                                span { class: "svc-row-title", "{row.title}" }
                                                span { class: "svc-row-sub", "{row.sub}" }
                                            }
                                            span { class: "svc-row-tag", "{row.tag}" }
                                        }
                                    }
                                }
                            }
                        },
                        View::Ready(Some(_)) => rsx! {
                            p { class: "svc-muted", "Unexpected Field report response." }
                        },
                        View::Ready(None) => rsx! {
                            p { class: "svc-muted", "Choose a report and date interval, then run the report." }
                        },
                    }
                }
            }
            if submitted_now.as_ref().is_some_and(|query| query.metric == ExecutiveMetric::Completion) {
                section { class: "svc-card", aria_label: "Visit evidence",
                    p { class: "svc-muted", "Evidence orders behind the completion report." }
                    match view((*got_evidence).as_ref()) {
                        View::Wait if pages_now > 0 => rsx! { p { class: "svc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_evidence),
                        View::Ready(Some((rows, _))) => rsx! {
                            if rows.is_empty() {
                                div { class: "svc-empty",
                                    p { class: "svc-empty-title", "No evidence orders" }
                                    p { class: "svc-muted", "No scheduled visits match this report." }
                                }
                            } else {
                                div { class: "svc-rows",
                                    for row in rows.iter().map(executive_evidence_row) {
                                        div { key: "exec-evidence-{row.id}", class: "svc-row",
                                            span { class: "svc-row-main",
                                                span { class: "svc-row-title", "{row.title}" }
                                                span { class: "svc-row-sub", "{row.sub}" }
                                            }
                                            span { class: "svc-row-tag", "{row.tag}" }
                                        }
                                    }
                                }
                            }
                        },
                        View::Ready(None) => rsx! { p { class: "svc-muted", "Evidence is not loaded yet." } },
                        View::Wait => rsx! { p { class: "svc-muted", "Evidence is not loaded yet." } },
                    }
                    div { class: "svc-actions",
                        button {
                            class: "svc-btn",
                            disabled: probe_denied || evidence_loading || (pages_now > 0 && !evidence_more),
                            onclick: move |_| {
                                let mut pages = evidence_pages;
                                pages.set(pages_now + 1);
                            },
                            if pages_now == 0 { "Show evidence" } else { "Load more evidence" }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ExecutiveEvidenceScreen(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}executive-evidence", scope_key(&holding_slug, &port));
    rsx! {
        ExecutiveEvidenceBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn ExecutiveEvidenceBodyView(port: SvcPort, holding_slug: String) -> Element {
    executive_evidence_body(port.0, holding_slug)
}

fn executive_evidence_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let mut from_text = use_signal(String::new);
    let mut to_text = use_signal(String::new);
    let mut currency_text = use_signal(|| "THB".to_owned());
    let mut search_text = use_signal(String::new);
    let mut submitted = use_signal(|| None::<ExecutiveEvidenceSearchDraft>);
    let mut pages = use_signal(|| 0_usize);
    let mut record_text = use_signal(String::new);
    let mut open_draft = use_signal(|| None::<ExecutiveEvidenceOpenDraft>);
    let mut search_key_error = use_signal(|| None::<String>);
    let mut open_key_error = use_signal(|| None::<String>);
    let first = port.clone();
    let found = use_resource(move || {
        let p = first.clone();
        async move {
            let base = submitted.read().clone();
            let page_count = *pages.read();
            let Some(base) = base else {
                return Ok(None);
            };
            if page_count == 0 {
                return Ok(None);
            }
            let started = (Some(base.clone()), page_count);
            let mut cursor: Option<String> = None;
            let mut items: Vec<ExecutiveEvidenceItem> = Vec::new();
            let mut more = false;
            for _ in 0..page_count {
                let mut query = base.query.clone();
                query.cursor = cursor.take();
                let page_result = p.executive_evidence_search(&query, &base.key).await;
                let now = (submitted.read().clone(), *pages.read());
                if !selection_current(&started, &now) {
                    return Ok(None);
                }
                let page = page_result?;
                cursor = page.next_cursor.clone();
                more = page.has_more;
                items.extend(page.items);
                if !more {
                    break;
                }
            }
            Ok(Some((items, more)))
        }
    });
    let second = port.clone();
    let opened = use_resource(move || {
        let p = second.clone();
        async move {
            let want = open_draft.read().clone();
            let result = match want.as_ref() {
                Some(draft) => p
                    .executive_evidence_open(&draft.query, &draft.id, &draft.key)
                    .await
                    .map(Some),
                None => Ok(None),
            };
            fresh_or_none(selection_current(&want, &*open_draft.read()), result)
        }
    });
    let retry_found = Callback::new(move |_: ()| {
        let mut r = found;
        r.restart();
    });
    let retry_opened = Callback::new(move |_: ()| {
        let mut r = opened;
        r.restart();
    });
    let from_now = from_text.read().clone();
    let to_now = to_text.read().clone();
    let currency_now = currency_text.read().clone();
    let search_now = search_text.read().clone();
    let draft =
        executive_evidence_query_of(&from_now, &to_now, &currency_now, &search_now);
    let submitted_now = submitted.read().clone();
    let pages_now = *pages.read();
    let record_now = record_text.read().clone();
    let open_draft_now = open_draft.read().clone();
    let open_want_now = open_draft_now
        .as_ref()
        .map(|draft| (draft.query.clone(), draft.id.clone()));
    let search_key_error_now = search_key_error.read().clone();
    let open_key_error_now = open_key_error.read().clone();
    let got_found = found.read();
    let got_opened = opened.read();
    let evidence_rows: Vec<(Row, Option<(ExecutiveEvidenceQuery, String)>)> =
        match view((*got_found).as_ref()) {
            View::Ready(Some((items, _))) => items
                .iter()
                .map(|item| {
                    (
                        executive_evidence_item_row(item),
                        submitted_now.as_ref().and_then(|draft| {
                            executive_evidence_open_want(&draft.query, &item.id)
                        }),
                    )
                })
                .collect(),
            _ => Vec::new(),
        };
    let found_more = match view((*got_found).as_ref()) {
        View::Ready(Some((_, more))) => *more,
        _ => false,
    };
    let found_loading = matches!(view((*got_found).as_ref()), View::Wait);
    let open_ok = executive_evidence_open_ok(&record_now);
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Field visit evidence", &holding_slug)}
            section { class: "svc-card", aria_label: "Evidence filters",
                p { class: "svc-muted", "Audited evidence orders behind the Field visit completion report. Opening a record is recorded for this workspace." }
                div { class: "svc-filter",
                    label { class: "svc-label", r#for: "svc-evidence-from", "From date" }
                    input {
                        id: "svc-evidence-from",
                        class: "svc-input",
                        r#type: "date",
                        value: "{from_now}",
                        oninput: move |event| from_text.set(event.value()),
                    }
                }
                div { class: "svc-filter",
                    label { class: "svc-label", r#for: "svc-evidence-to", "To date" }
                    input {
                        id: "svc-evidence-to",
                        class: "svc-input",
                        r#type: "date",
                        value: "{to_now}",
                        oninput: move |event| to_text.set(event.value()),
                    }
                }
                div { class: "svc-filter",
                    label { class: "svc-label", r#for: "svc-evidence-currency", "Currency" }
                    input {
                        id: "svc-evidence-currency",
                        class: "svc-input",
                        r#type: "text",
                        maxlength: "3",
                        placeholder: "THB",
                        value: "{currency_now}",
                        oninput: move |event| currency_text.set(event.value()),
                    }
                }
                div { class: "svc-filter",
                    label { class: "svc-label", r#for: "svc-evidence-search", "Search orders" }
                    input {
                        id: "svc-evidence-search",
                        class: "svc-input",
                        r#type: "text",
                        placeholder: "Order id or status (optional)",
                        value: "{search_now}",
                        oninput: move |event| search_text.set(event.value()),
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: draft.is_none(),
                        onclick: move |_| {
                            let Some(query) = draft.clone() else {
                                return;
                            };
                            let held = submitted.read().clone();
                            match executive_evidence_search_draft(
                                query,
                                held.as_ref(),
                                intent_key(),
                            ) {
                                Some(next) => {
                                    search_key_error.set(None);
                                    submitted.set(Some(next));
                                    pages.set(1);
                                    open_draft.set(None);
                                    open_key_error.set(None);
                                }
                                None => {
                                    search_key_error.set(Some(
                                        "A secure submission key could not be created. Try again.".to_owned(),
                                    ));
                                }
                            }
                        },
                        "Search evidence"
                    }
                }
                if let Some(key_error) = search_key_error_now.as_deref() {
                    p { class: "svc-error", role: "alert", "{key_error}" }
                }
            }
            section { class: "svc-card", aria_label: "Evidence results",
                if submitted_now.is_none() {
                    p { class: "svc-muted", "Choose a date interval and currency, then search the evidence." }
                } else {
                    match view((*got_found).as_ref()) {
                        View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_found),
                        View::Ready(Some((items, _))) => rsx! {
                            if items.is_empty() {
                                div { class: "svc-empty",
                                    p { class: "svc-empty-title", "No evidence orders" }
                                    p { class: "svc-muted", "No scheduled visits match these filters." }
                                }
                            } else {
                                div { class: "svc-rows",
                                    for (row, want) in evidence_rows.clone() {
                                        button {
                                            key: "evidence-row-{row.id}",
                                            class: if open_want_now.is_some() && open_want_now == want { "svc-row svc-row-active" } else { "svc-row" },
                                            aria_pressed: if open_want_now.is_some() && open_want_now == want { "true" } else { "false" },
                                            disabled: want.is_none(),
                                            onclick: move |_| {
                                                let Some((query, id)) = want.clone() else {
                                                    return;
                                                };
                                                let held = open_draft.read().clone();
                                                match executive_evidence_open_draft(
                                                    &query,
                                                    &id,
                                                    held.as_ref(),
                                                    intent_key(),
                                                ) {
                                                    Some(next) => {
                                                        record_text.set(next.id.clone());
                                                        open_key_error.set(None);
                                                        open_draft.set(Some(next));
                                                    }
                                                    None => {
                                                        open_key_error.set(Some(
                                                            "A secure submission key could not be created. Try again.".to_owned(),
                                                        ));
                                                    }
                                                }
                                            },
                                            span { class: "svc-row-main",
                                                span { class: "svc-row-title", "{row.title}" }
                                                span { class: "svc-row-sub", "{row.sub}" }
                                            }
                                            span { class: "svc-row-tag", "{row.tag}" }
                                        }
                                    }
                                }
                            }
                        },
                        View::Ready(None) => rsx! { p { class: "svc-muted", "Evidence is not loaded yet." } },
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: submitted_now.is_none() || found_loading || !found_more,
                        onclick: move |_| {
                            let mut count = pages;
                            count.set(pages_now + 1);
                        },
                        "Load more evidence"
                    }
                }
            }
            section { class: "svc-card", aria_label: "Open evidence record",
                div { class: "svc-filter",
                    label { class: "svc-label", r#for: "svc-evidence-record", "Evidence order id" }
                    input {
                        id: "svc-evidence-record",
                        class: "svc-input",
                        r#type: "text",
                        placeholder: "Order id from the evidence list",
                        value: "{record_now}",
                        oninput: move |event| record_text.set(event.value()),
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: submitted_now.is_none() || !open_ok,
                        onclick: move |_| {
                            let Some(draft) = submitted_now.clone() else {
                                return;
                            };
                            let held = open_draft.read().clone();
                            match executive_evidence_open_draft(
                                &draft.query,
                                &record_now,
                                held.as_ref(),
                                intent_key(),
                            ) {
                                Some(next) => {
                                    record_text.set(next.id.clone());
                                    open_key_error.set(None);
                                    open_draft.set(Some(next));
                                }
                                None => {
                                    open_key_error.set(Some(
                                        "A secure submission key could not be created. Try again.".to_owned(),
                                    ));
                                }
                            }
                        },
                        "Open evidence"
                    }
                }
                if let Some(key_error) = open_key_error_now.as_deref() {
                    p { class: "svc-error", role: "alert", "{key_error}" }
                }
                if open_want_now.is_none() {
                    p { class: "svc-muted", "Open an evidence order to audit and view its record." }
                } else {
                    match view((*got_opened).as_ref()) {
                        View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_opened),
                        View::Ready(Some(opened_record)) => rsx! {
                            {
                                let row = executive_evidence_record_row(&opened_record.record);
                                rsx! {
                                    div { class: "svc-rows",
                                        div { class: "svc-row",
                                            span { class: "svc-row-main",
                                                span { class: "svc-row-title", "{row.title}" }
                                                span { class: "svc-row-sub", "{row.sub}" }
                                            }
                                            span { class: "svc-row-tag", "{row.tag}" }
                                        }
                                    }
                                    p { class: "svc-muted",
                                        a { href: "{opened_record.record.href}", "{opened_record.record.href}" }
                                    }
                                }
                            }
                        },
                        View::Ready(None) => rsx! { p { class: "svc-muted", "Evidence is not loaded yet." } },
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn job(id: &str, status: &str) -> Job {
        Job {
            id: id.to_owned(),
            issue: "Compressor fault".to_owned(),
            site: "Plant 2".to_owned(),
            status: status.to_owned(),
            technician: "tech1".to_owned(),
            scheduled_at: Some(1_700_003_600_000),
            version: 3,
            exception_reason: String::new(),
            can_work: true,
            can_release_billing: false,
        }
    }

    #[test]
    fn stale_selection_completion_rejected_for_data_and_error() {
        let started = Some("job-a".to_owned());
        let newer = Some("job-b".to_owned());
        assert!(selection_current(&started, &started.clone()));
        assert!(!selection_current(&started, &newer));
        let data: Result<Option<String>, ServiceError> = Ok(Some("prior".to_owned()));
        assert!(matches!(
            fresh_or_none(true, data.clone()),
            Ok(Some(value)) if value == "prior"
        ));
        assert!(matches!(fresh_or_none(false, data), Ok(None)));
        let failure: Result<Option<String>, ServiceError> =
            Err(ServiceError::Unavailable("prior".to_owned()));
        assert!(matches!(
            fresh_or_none(true, failure.clone()),
            Err(ServiceError::Unavailable(message)) if message == "prior"
        ));
        assert!(matches!(fresh_or_none(false, failure), Ok(None)));
        let review_started = Some((
            "w1".to_owned(),
            "p1".to_owned(),
            "2026-01-01".to_owned(),
        ));
        assert!(selection_current(&review_started, &review_started.clone()));
        assert!(!selection_current(&review_started, &None));
        assert!(selection_current(
            &VisitPurpose::SitePhoto,
            &VisitPurpose::SitePhoto
        ));
        assert!(!selection_current(
            &VisitPurpose::SitePhoto,
            &VisitPurpose::TechnicianReport
        ));
        let source = include_str!("screens.rs");
        assert!(source.contains(
            "fresh_or_none(selection_current(&want, &*picked.read()), result)"
        ));
        assert!(source.contains(
            "fresh_or_none(selection_current(&want, &*submitted.read()), result)"
        ));
        assert!(source.contains("selection_current(&(Some(base.clone()), pages), &now)"));
        assert!(source.contains("selection_current(&started, &now)"));
        assert!(source.contains("if selection_current(&started, &*purpose.read())"));
        assert!(source.contains("if selection_current(&picked, &*review.read())"));
        assert!(source.contains(
            "fresh_or_none(selection_current(&want, &*open_draft.read()), result)"
        ));
    }

    #[test]
    fn actions_follow_status() {
        assert_eq!(
            actions_for(&job("j1", "open")),
            vec![DispatchAction::Schedule]
        );
        assert_eq!(
            actions_for(&job("j1", "scheduled")),
            vec![DispatchAction::Schedule, DispatchAction::Dispatch]
        );
        assert_eq!(
            actions_for(&job("j1", "dispatched")),
            vec![DispatchAction::Start]
        );
        assert!(actions_for(&job("j1", "in_visit")).is_empty());
        assert!(actions_for(&job("j1", "completed")).is_empty());
    }

    #[test]
    fn queue_counts_split_statuses() {
        let page = JobPage {
            items: vec![
                job("a", "open"),
                job("b", "scheduled"),
                job("c", "scheduled"),
                job("d", "dispatched"),
                job("e", "completed"),
            ],
        };
        assert_eq!(queue_counts(&page), (1, 2, 1));
    }

    #[test]
    fn detail_lines_format_real_amounts_and_reject_partial_rows() {
        assert_eq!(
            part_line_of(&json!({
                "sku": "VLV-1", "quantity_milli": 2000, "consumed_milli": 500, "released_milli": 250
            }))
            .as_deref(),
            Some("VLV-1 · reserved 2 · issued 0.5 · released 0.25")
        );
        assert_eq!(
            consumption_line_of(&json!({
                "product_name": "Gasket", "quantity_milli": 2000, "currency": "THB",
                "value_minor": 1250, "journal_status": "posted", "journal_id": "jrnl-1"
            }))
            .as_deref(),
            Some("Gasket · 2 · THB 12.50 · posted")
        );
        assert_eq!(
            history_line_of(&json!({"version": 3, "action": "schedule", "reason": "Booked"}))
                .as_deref(),
            Some("Version 3 · schedule · Booked")
        );
        assert_eq!(
            billing_line_of(&json!({
                "currency": "THB", "amount_minor": 1500, "status": "released", "invoice_id": "inv-1"
            }))
            .as_deref(),
            Some("THB 15.00 · released")
        );
        assert_eq!(part_line_of(&json!({"sku": "VLV-1"})), None);
        assert_eq!(consumption_line_of(&json!({"id": "cons1", "invoice_id": "inv1"})), None);
        assert_eq!(history_line_of(&json!({"id": "hist1", "action": "schedule", "version": 2})), None);
        assert_eq!(billing_line_of(&json!({"id": "bill1", "status": "open"})), None);
    }

    #[test]
    fn filter_jobs_matches_queue_and_text() {
        let mut other = job("c", "completed");
        other.issue = "Pump leak".to_owned();
        let page = JobPage {
            items: vec![job("a", "open"), job("b", "scheduled"), other],
        };
        assert_eq!(filter_jobs(&page, "scheduled", "").len(), 1);
        assert_eq!(filter_jobs(&page, "other", "").len(), 1);
        assert_eq!(filter_jobs(&page, "all", "pump").len(), 1);
        assert_eq!(filter_jobs(&page, "all", "TECH1").len(), 3);
        assert!(filter_jobs(&page, "open", "pump").is_empty());
    }

    #[test]
    fn epoch_and_stamp_round_trip_utc() {
        assert_eq!(epoch_at("2023-11-14T22:00:00"), Some(1_699_999_200_000));
        assert_eq!(stamp_at(&Some(1_699_999_200_000)), "2023-11-14T22:00:00");
        assert_eq!(
            epoch_at(&stamp_at(&Some(1_700_003_600_000))),
            Some(1_700_003_600_000)
        );
        assert_eq!(stamp_at(&None), "");
        assert_eq!(stamp_at(&Some(0)), "");
    }

    #[test]
    fn epoch_rejects_invalid_dates() {
        assert_eq!(epoch_at("2023-02-29T10:00:00"), None);
        assert_eq!(epoch_at("2024-02-29T10:00:00"), Some(1_709_200_800_000));
        assert_eq!(epoch_at("2024-13-01T10:00:00"), None);
        assert_eq!(epoch_at("2024-01-01T24:00:00"), None);
        assert_eq!(epoch_at("not-a-date"), None);
        assert_eq!(epoch_at(""), None);
    }

    #[test]
    fn draft_ok_mirrors_wire_rules() {
        assert!(draft_ok(
            DispatchAction::Schedule,
            "tech1",
            "2024-03-01T09:00:00",
            "Book it"
        ));
        assert!(!draft_ok(
            DispatchAction::Schedule,
            "",
            "2024-03-01T09:00:00",
            "Book it"
        ));
        assert!(!draft_ok(DispatchAction::Schedule, "tech1", "", "Book it"));
        assert!(!draft_ok(DispatchAction::Dispatch, "", "", "no"));
        assert!(draft_ok(DispatchAction::Dispatch, "", "", "Ready now"));
        assert!(draft_ok(DispatchAction::Start, "", "", "Begin work"));
    }

    #[test]
    fn dispatch_field_invalid_only_when_entered_value_is_wrong() {
        assert!(!dispatch_at_invalid(""));
        assert!(!dispatch_at_invalid("   "));
        assert!(!dispatch_at_invalid("2024-03-01T09:00:00"));
        assert!(dispatch_at_invalid("2024-13-01T09:00:00"));
        assert!(dispatch_at_invalid("not-a-date"));
        assert!(!dispatch_reason_invalid(""));
        assert!(!dispatch_reason_invalid("   "));
        assert!(!dispatch_reason_invalid("Book it"));
        assert!(dispatch_reason_invalid("no"));
        assert!(dispatch_reason_invalid(&"x".repeat(3001)));
    }

    #[test]
    fn dispatch_readback_line_confirms_saved_assignment() {
        let mut done = job("j1", "scheduled");
        done.version = 4;
        assert_eq!(
            dispatch_readback_line(&done),
            "scheduled · Technician tech1 · Scheduled 2023-11-14T23:13:20 · version 4"
        );
        done.technician = String::new();
        done.scheduled_at = None;
        assert_eq!(
            dispatch_readback_line(&done),
            "scheduled · Technician — · Scheduled — · version 4"
        );
    }

    #[test]
    fn line_of_prefers_named_scalars() {
        let row = json!({"sku": "S1", "product_name": "Valve", "available_milli": 42, "warehouse_name": "Main"});
        assert_eq!(line_of(&row), "Valve · S1 · 42");
        assert_eq!(line_of(&json!({"id": "x1"})), "x1");
        assert_eq!(line_of(&json!([1, 2])), "—");
        assert_eq!(line_of(&json!({})), "—");
    }

    fn exc(status: &str) -> Exception {
        Exception {
            id: "e1".to_owned(),
            title: "Missed visit".to_owned(),
            issue: "No answer".to_owned(),
            status: status.to_owned(),
            priority: "high".to_owned(),
            area: "field".to_owned(),
            source_id: "job1".to_owned(),
            version: 3,
            resolved_by: None,
        }
    }

    #[test]
    fn exception_actions_follow_status_and_review() {
        assert_eq!(
            exception_actions("open", false),
            vec![ExceptionAction::Acknowledge, ExceptionAction::Escalate]
        );
        assert_eq!(
            exception_actions("open", true),
            vec![
                ExceptionAction::Acknowledge,
                ExceptionAction::Assign,
                ExceptionAction::Prioritize,
                ExceptionAction::Escalate,
                ExceptionAction::Cancel,
            ]
        );
        assert_eq!(
            exception_actions("acknowledged", false),
            vec![ExceptionAction::Start, ExceptionAction::Escalate]
        );
        assert_eq!(
            exception_actions("in_progress", false),
            vec![ExceptionAction::Resolve, ExceptionAction::Escalate]
        );
        assert_eq!(
            exception_actions("awaiting_review", true),
            vec![ExceptionAction::Assign, ExceptionAction::Cancel]
        );
        assert!(exception_actions("awaiting_review", false).is_empty());
        assert_eq!(
            exception_actions("resolved", true),
            vec![ExceptionAction::Close]
        );
        assert_eq!(
            exception_actions("closed", true),
            vec![ExceptionAction::Reopen]
        );
        assert!(exception_actions("cancelled", true).is_empty());
        assert_eq!(exc("open").status, "open");
    }

    #[test]
    fn exception_actions_for_owner_and_independent_review() {
        assert_eq!(
            exception_actions_for("open", false, Some("user1"), Some("user1"), None),
            vec![ExceptionAction::Acknowledge, ExceptionAction::Escalate]
        );
        assert!(
            exception_actions_for("open", false, Some("user2"), Some("user1"), None).is_empty()
        );
        assert_eq!(
            exception_actions_for(
                "awaiting_review",
                true,
                Some("user2"),
                Some("user1"),
                Some("user3")
            ),
            vec![
                ExceptionAction::Approve,
                ExceptionAction::Reject,
                ExceptionAction::Assign,
                ExceptionAction::Cancel
            ]
        );
        assert_eq!(
            exception_actions_for("awaiting_review", true, Some("user1"), Some("user1"), None),
            vec![ExceptionAction::Assign, ExceptionAction::Cancel]
        );
        assert_eq!(
            exception_actions_for(
                "awaiting_review",
                true,
                Some("user2"),
                Some("user1"),
                Some("user2")
            ),
            vec![ExceptionAction::Assign, ExceptionAction::Cancel]
        );
        assert_eq!(
            exception_actions_for("resolved", true, Some("user1"), Some("user1"), None),
            vec![ExceptionAction::Close]
        );
        assert!(
            exception_actions_for("resolved", true, Some("user2"), Some("user1"), None).is_empty()
        );
        assert_eq!(
            exception_actions_for("open", true, Some("user2"), Some("user1"), None),
            vec![
                ExceptionAction::Assign,
                ExceptionAction::Prioritize,
                ExceptionAction::Cancel
            ]
        );
    }

    #[test]
    fn exception_actions_fail_closed_when_actor_unknown() {
        assert!(exception_actions_for("open", false, None, Some("user1"), None).is_empty());
        assert!(exception_actions_for("open", false, Some(""), Some("user1"), None).is_empty());
        assert!(exception_actions_for("acknowledged", false, None, Some("user1"), None).is_empty());
        assert!(
            exception_actions_for("awaiting_review", true, None, Some("user1"), Some("user3"))
                .is_empty()
        );
        assert!(exception_actions_for("resolved", true, None, Some("user1"), None).is_empty());
        assert!(exception_actions_for("closed", true, None, Some("user1"), None).is_empty());
    }

    #[test]
    fn exception_review_requires_proven_independence() {
        let unknown_owner =
            exception_actions_for("awaiting_review", true, Some("user2"), None, Some("user3"));
        assert!(!unknown_owner.contains(&ExceptionAction::Approve));
        assert!(!unknown_owner.contains(&ExceptionAction::Reject));
        assert!(unknown_owner.contains(&ExceptionAction::Assign));
        let unknown_resolver =
            exception_actions_for("awaiting_review", true, Some("user2"), Some("user1"), None);
        assert!(!unknown_resolver.contains(&ExceptionAction::Approve));
        assert!(!unknown_resolver.contains(&ExceptionAction::Reject));
        assert!(unknown_resolver.contains(&ExceptionAction::Cancel));
        let proven = exception_actions_for(
            "awaiting_review",
            true,
            Some("user2"),
            Some("user1"),
            Some("user3"),
        );
        assert!(proven.contains(&ExceptionAction::Approve));
        assert!(proven.contains(&ExceptionAction::Reject));
    }

    #[test]
    fn intent_key_mints_fresh_hex_nonce() {
        let first = intent_key().expect("intent key");
        let second = intent_key().expect("intent key");
        assert_eq!(first.len(), 32);
        assert!(first.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_ne!(first, second);
    }

    #[test]
    fn stamp_formats_utc_datetime() {
        assert_eq!(stamp(&Some(1_700_003_600_000)), "2023-11-14T23:13:20");
        assert_eq!(stamp(&None), "—");
        assert_eq!(stamp(&Some(0)), "—");
    }

    #[test]
    fn exception_draft_ok_mirrors_decode() {
        assert!(exception_draft_ok(
            ExceptionAction::Assign,
            "user2",
            "",
            "",
            "Taking this one"
        ));
        assert!(!exception_draft_ok(
            ExceptionAction::Assign,
            "",
            "",
            "",
            "Taking this one"
        ));
        assert!(exception_draft_ok(
            ExceptionAction::Escalate,
            "user9",
            "",
            "",
            "Needs backup"
        ));
        assert!(!exception_draft_ok(
            ExceptionAction::Resolve,
            "",
            "no",
            "",
            "Work finished"
        ));
        assert!(exception_draft_ok(
            ExceptionAction::Resolve,
            "",
            "Site fixed",
            "",
            "Work finished"
        ));
        assert!(exception_draft_ok(
            ExceptionAction::Prioritize,
            "",
            "",
            "critical",
            "Raise it now"
        ));
        assert!(!exception_draft_ok(
            ExceptionAction::Prioritize,
            "",
            "",
            "urgent",
            "Raise it now"
        ));
        assert!(!exception_draft_ok(
            ExceptionAction::Acknowledge,
            "",
            "",
            "",
            "no"
        ));
        assert!(exception_draft_ok(
            ExceptionAction::Acknowledge,
            "",
            "",
            "",
            "Seen now"
        ));
    }

    #[test]
    fn completion_open_only_in_visit() {
        assert!(completion_open(&job("j1", "in_visit")));
        assert!(!completion_open(&job("j1", "dispatched")));
        assert!(!completion_open(&job("j1", "completed")));
        assert!(!completion_open(&job("j1", "open")));
    }

    #[test]
    fn completion_draft_ok_mirrors_wire_rules() {
        assert!(completion_draft_ok(
            "90",
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested"
        ));
        assert!(completion_draft_ok(
            "0",
            "Evidence noted",
            "Confirmed on site",
            "No labor booked"
        ));
        assert!(!completion_draft_ok(
            "",
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested"
        ));
        assert!(!completion_draft_ok(
            "-1",
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested"
        ));
        assert!(!completion_draft_ok(
            "1.5",
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested"
        ));
        assert!(!completion_draft_ok(
            "90",
            "no",
            "Site manager confirmed by phone",
            "Work finished and tested"
        ));
        assert!(!completion_draft_ok(
            "90",
            "Photo of repaired compressor",
            "no",
            "Work finished and tested"
        ));
        assert!(!completion_draft_ok(
            "90",
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "no"
        ));
        assert_eq!(labor_minutes_of(" 45 "), Some(45));
        assert_eq!(
            labor_minutes_of("9007199254740991"),
            Some(9_007_199_254_740_991)
        );
        assert_eq!(labor_minutes_of("9007199254740992"), None);
        assert_eq!(labor_minutes_of("abc"), None);
    }

    #[test]
    fn create_replay_held_predicates_match_scope_and_retryable() {
        let err = ServiceError::Unavailable("lost response".to_owned());
        let order = OrderDraft {
            ticket_id: "t1".to_owned(),
            ticket_version: 2,
            customer_id: "c1".to_owned(),
            agreement_id: "a1".to_owned(),
            agreement_version: 3,
            asset_id: None,
            issue: "Compressor fault".to_owned(),
            site: "Plant 2".to_owned(),
            technician_id: "tech1".to_owned(),
            scheduled_at: None,
            key: "k1".to_owned(),
        };
        assert!(order_replay_held(Some(&order), "t1", Some(&err)));
        assert!(!order_replay_held(Some(&order), "t2", Some(&err)));
        assert!(!order_replay_held(None, "t1", Some(&err)));
        assert!(!order_replay_held(
            Some(&order),
            "t1",
            Some(&ServiceError::Forbidden)
        ));
        assert!(!order_replay_held(Some(&order), "t1", None));
        let request = RequestDraft {
            agreement_id: "a1".to_owned(),
            agreement_version: 3,
            title: "Repair".to_owned(),
            issue: "Compressor fault".to_owned(),
            site: "Plant 2".to_owned(),
            technician_id: "tech1".to_owned(),
            scheduled_at: None,
            key: "k2".to_owned(),
        };
        assert!(request_replay_held(Some(&request), "a1", Some(&err)));
        assert!(!request_replay_held(Some(&request), "a2", Some(&err)));
        let customer = CustomerDraft {
            expected_version: 0,
            context_key: "ctx1".to_owned(),
            code: "CUST-1".to_owned(),
            name: "New Co".to_owned(),
            currency: "THB".to_owned(),
            tax_registration: None,
            payment_terms_days: 30,
            credit_limit: "0".to_owned(),
            key: "k3".to_owned(),
        };
        assert!(customer_replay_held(Some(&customer), "ctx1", Some(&err)));
        assert!(!customer_replay_held(Some(&customer), "ctx2", Some(&err)));
        let agreement = AgreementDraft {
            branch_id: "br1".to_owned(),
            department_id: None,
            customer_id: "c1".to_owned(),
            asset_id: None,
            title: "Annual cover".to_owned(),
            start_date: "2026-01-01".to_owned(),
            end_date: "2026-12-31".to_owned(),
            currency: "THB".to_owned(),
            visit_rate_minor: 100,
            warranty_discount_bps: 0,
            key: "k4".to_owned(),
        };
        assert!(agreement_replay_held(Some(&agreement), "c1", Some(&err)));
        assert!(!agreement_replay_held(Some(&agreement), "c2", Some(&err)));
        let prepare = InitialPrepareDraft {
            expected_version: 0,
            context_key: "ctx1".to_owned(),
            warehouse_id: "wh1".to_owned(),
            product_id: "p1".to_owned(),
            count_date: "2026-01-15".to_owned(),
            reason: "First count".to_owned(),
            counted_quantity: "12.500".to_owned(),
            unit_cost: Some("10.00".to_owned()),
            allocations: Vec::new(),
            key: "k5".to_owned(),
        };
        assert!(initial_prepare_replay_held(
            Some(&prepare),
            "wh1",
            "p1",
            "2026-01-15",
            Some(&err)
        ));
        assert!(!initial_prepare_replay_held(
            Some(&prepare),
            "wh1",
            "p1",
            "2026-01-16",
            Some(&err)
        ));
        let warehouse = StockWarehouseDraft {
            code: "MAIN".to_owned(),
            name: "Main".to_owned(),
            branch_id: "br1".to_owned(),
            key: "k6".to_owned(),
        };
        assert!(stock_warehouse_replay_held(
            Some(&warehouse),
            "br1",
            Some(&err)
        ));
        assert!(!stock_warehouse_replay_held(
            Some(&warehouse),
            "br2",
            Some(&err)
        ));
        let product = StockProductDraft {
            sku: "VLV-1".to_owned(),
            name: "Valve".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "none".to_owned(),
            price: "10.00".to_owned(),
            tax_bps: 0,
            key: "k7".to_owned(),
        };
        assert!(stock_product_replay_held(
            Some(&product),
            " VLV-1 ",
            Some(&err)
        ));
        assert!(!stock_product_replay_held(
            Some(&product),
            "VLV-2",
            Some(&err)
        ));
        let link = LinkDraft {
            source_type: "field_service_order".to_owned(),
            source_id: "job1".to_owned(),
            target_type: "support_ticket".to_owned(),
            target_id: "t1".to_owned(),
            relation: "related".to_owned(),
            reason: "Same fault".to_owned(),
            key: "k8".to_owned(),
        };
        assert!(link_replay_held(Some(&link), Some(&err)));
        assert!(!link_replay_held(None, Some(&err)));
        let card = NewCardDraft {
            source_id: "job1".to_owned(),
            title: "Call site".to_owned(),
            owner_id: "user1".to_owned(),
            due_at: 1_700_003_600_000,
            reason: "Follow up".to_owned(),
            key: "k9".to_owned(),
        };
        assert!(new_card_replay_held(Some(&card), Some(&err)));
        assert!(!new_card_replay_held(
            Some(&card),
            Some(&ServiceError::Forbidden)
        ));
    }

    #[test]
    fn initial_attachment_ids_dedupe_and_action_rejects_duplicates() {
        assert_eq!(
            initial_attachment_ids(" set-1, set-2, set-1 ,, set-2 "),
            vec!["set-1".to_owned(), "set-2".to_owned()]
        );
        let record = crate::port::InitialCountRecord {
            id: "count-1".to_owned(),
            number: "CNT-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            count_date: "2026-01-15".to_owned(),
            reason: "First count".to_owned(),
            warehouse_id: "wh1".to_owned(),
            warehouse_name: "Main".to_owned(),
            product_id: "p1".to_owned(),
            sku: "VLV-1".to_owned(),
            product_name: "Valve".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "none".to_owned(),
            counted_quantity: "12.500".to_owned(),
            counted_value: "12500".to_owned(),
            unit_cost: Some("10.00".to_owned()),
            lots: Vec::new(),
            journal_id: None,
            can_submit: true,
            can_approve: false,
            can_post: false,
            can_reject: false,
            can_cancel: true,
            decisions: Vec::new(),
        };
        assert!(initial_action_ok(
            &record,
            crate::port::InitialCountAction::Submit,
            "",
            &["set-1".to_owned(), "set-2".to_owned()]
        ));
        assert!(!initial_action_ok(
            &record,
            crate::port::InitialCountAction::Submit,
            "",
            &["set-1".to_owned(), " set-1 ".to_owned()]
        ));
    }

    #[test]
    fn initial_update_gates_match_server_preparer_rules() {
        let record = crate::port::InitialCountRecord {
            id: "count-1".to_owned(),
            number: "CNT-1".to_owned(),
            status: "draft".to_owned(),
            version: 2,
            count_date: "2026-01-15".to_owned(),
            reason: "First count evidence".to_owned(),
            warehouse_id: "wh1".to_owned(),
            warehouse_name: "Main".to_owned(),
            product_id: "p1".to_owned(),
            sku: "VLV-1".to_owned(),
            product_name: "Valve".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "none".to_owned(),
            counted_quantity: "3.500".to_owned(),
            counted_value: "35.00".to_owned(),
            unit_cost: Some("10.00".to_owned()),
            lots: Vec::new(),
            journal_id: None,
            can_submit: true,
            can_approve: false,
            can_post: false,
            can_reject: false,
            can_cancel: true,
            decisions: Vec::new(),
        };
        assert!(initial_update_open(&record));
        assert!(initial_update_ok(
            &record,
            "2026-01-16",
            "Corrected count evidence",
            "4.250",
            "10.00",
            &[]
        ));
        assert!(!initial_update_ok(
            &record,
            "2026-02-30",
            "Corrected count evidence",
            "4.25",
            "10.00",
            &[]
        ));
        assert!(!initial_update_ok(
            &record,
            "2026-01-16",
            "four",
            "4.25",
            "10.00",
            &[]
        ));
        assert!(!initial_update_ok(
            &record,
            "2026-01-16",
            "Corrected count evidence",
            "4.2345",
            "10.00",
            &[]
        ));
        assert!(!initial_update_ok(
            &record,
            "2026-01-16",
            "Corrected count evidence",
            "4.25",
            "",
            &[]
        ));
        let allocation = crate::port::InitialCountAllocation {
            lot_id: None,
            lot_code: Some("Lot A".to_owned()),
            serial_number: None,
            manufactured_date: None,
            expiry_date: None,
            counted_quantity: "4.250".to_owned(),
            unit_cost: Some("10.00".to_owned()),
        };
        assert!(!initial_update_ok(
            &record,
            "2026-01-16",
            "Corrected count evidence",
            "4.25",
            "10.00",
            &[allocation.clone()]
        ));

        let mut rejected = record.clone();
        rejected.status = "rejected".to_owned();
        assert!(initial_update_open(&rejected));

        let mut submitted = record.clone();
        submitted.status = "submitted".to_owned();
        assert!(!initial_update_open(&submitted));
        assert!(!initial_update_ok(
            &submitted,
            "2026-01-16",
            "Corrected count evidence",
            "4.25",
            "10.00",
            &[]
        ));

        let mut not_preparer = record.clone();
        not_preparer.can_submit = false;
        assert!(!initial_update_open(&not_preparer));

        let mut lot_record = record.clone();
        lot_record.tracking_mode = "lot".to_owned();
        assert!(initial_update_ok(
            &lot_record,
            "2026-01-16",
            "Corrected count evidence",
            "4.250",
            "",
            &[allocation.clone()]
        ));
        assert!(!initial_update_ok(
            &lot_record,
            "2026-01-16",
            "Corrected count evidence",
            "5.000",
            "",
            &[allocation.clone()]
        ));
        let mut no_cost = allocation.clone();
        no_cost.unit_cost = None;
        assert!(!initial_update_ok(
            &lot_record,
            "2026-01-16",
            "Corrected count evidence",
            "4.250",
            "",
            &[no_cost]
        ));

        let draft = InitialUpdateDraft {
            id: "count-1".to_owned(),
            expected_version: 2,
            warehouse_id: "wh1".to_owned(),
            product_id: "p1".to_owned(),
            count_date: "2026-01-16".to_owned(),
            reason: "Corrected count evidence".to_owned(),
            counted_quantity: "4.25".to_owned(),
            unit_cost: Some("10.00".to_owned()),
            allocations: Vec::new(),
            key: "k1".to_owned(),
        };
        let err = ServiceError::Unavailable("saved but unconfirmed".to_owned());
        assert!(initial_update_replay_held(Some(&draft), "count-1", Some(&err)));
        assert!(!initial_update_replay_held(
            Some(&draft),
            "count-2",
            Some(&err)
        ));
        assert!(!initial_update_replay_held(
            Some(&draft),
            "count-1",
            Some(&ServiceError::Forbidden)
        ));
        assert!(!initial_update_replay_held(None, "count-1", Some(&err)));
    }

    #[test]
    fn customer_and_agreement_draft_ok_require_permission_flags() {
        let prep = crate::port::CustomerPreparation {
            company_id: "co1".to_owned(),
            available: true,
            context_key: Some("ctx1".to_owned()),
            can_create: true,
            currencies: vec![crate::port::CustomerCurrency {
                code: "THB".to_owned(),
                name: "Thai baht".to_owned(),
            }],
            customers: Vec::new(),
            unavailable_reason: None,
        };
        assert!(customer_draft_ok(&prep, "CUST-9", "New Co", "THB", "", "30", "0"));
        let mut denied = prep.clone();
        denied.can_create = false;
        assert!(!customer_draft_ok(
            &denied, "CUST-9", "New Co", "THB", "", "30", "0"
        ));
        let mut unavailable = prep.clone();
        unavailable.available = false;
        unavailable.context_key = None;
        assert!(!customer_draft_ok(
            &unavailable, "CUST-9", "New Co", "THB", "", "30", "0"
        ));
        let workspace = crate::port::AgreementWorkspace {
            workspace_key: "wk1".to_owned(),
            can_create_agreement: true,
            can_use_asset_references: false,
            scope_branch_id: Some("br1".to_owned()),
            scope_department_id: None,
            agreements: Vec::new(),
            customers: vec![crate::port::CustomerReference {
                id: "party-1".to_owned(),
                code: String::new(),
                name: "Existing Co".to_owned(),
                currency: "THB".to_owned(),
            }],
            nodes: vec![crate::port::AgreementNode {
                id: "br1".to_owned(),
                kind: "branch".to_owned(),
                display_name: "Bangkok".to_owned(),
                branch_id: "br1".to_owned(),
            }],
            assets: Vec::new(),
        };
        assert!(agreement_draft_ok(
            &workspace,
            "br1",
            "",
            "party-1",
            "",
            "Annual cover",
            "2026-01-01",
            "2026-12-31",
            "1500.00",
            "5"
        ));
        let mut denied_workspace = workspace.clone();
        denied_workspace.can_create_agreement = false;
        assert!(!agreement_draft_ok(
            &denied_workspace,
            "br1",
            "",
            "party-1",
            "",
            "Annual cover",
            "2026-01-01",
            "2026-12-31",
            "1500.00",
            "5"
        ));
        assert!(!retryable(&ServiceError::Forbidden));
        assert!(retryable(&ServiceError::Unauthorized));
    }

    #[test]
    fn job_reload_only_on_denied_or_conflict() {
        assert!(job_reload(&ServiceError::Forbidden));
        assert!(job_reload(&ServiceError::Conflict("stale".into(), None)));
        assert!(!job_reload(&ServiceError::Unauthorized));
        assert!(!job_reload(&ServiceError::Unavailable("lost".into())));
        assert!(!job_reload(&ServiceError::NotFound));
        assert!(!job_reload(&ServiceError::Invalid("bad".into())));
    }

    #[test]
    fn completion_draft_survives_reload_after_failed_close() {
        assert!(completion_draft_survives_reload(&ServiceError::Forbidden));
        assert!(completion_draft_survives_reload(&ServiceError::Conflict(
            "stale".into(),
            None
        )));
        assert!(completion_draft_survives_reload(&ServiceError::Unavailable(
            "saved but unread".into()
        )));
        assert!(completion_draft_survives_reload(&ServiceError::Unauthorized));
        assert!(!completion_draft_survives_reload(&ServiceError::NotFound));
        assert!(!completion_draft_survives_reload(&ServiceError::Invalid(
            "bad".into()
        )));
    }

    #[test]
    fn work_order_draft_survives_reload_only_same_record_after_survivable_error() {
        let conflict = ServiceError::Conflict("stale".into(), None);
        let resume = ResumeDraft {
            id: "j1".to_owned(),
            expected_version: 3,
            reason: "Access restored".to_owned(),
            key: "k1".to_owned(),
        };
        let open = OpenDraft {
            job_id: "j1".to_owned(),
            source_version: 3,
            policy_id: "pol1".to_owned(),
            policy_version: 1,
            title: "Gate locked".to_owned(),
            issue: "No access to plant room".to_owned(),
            priority: "normal".to_owned(),
            owner_id: "user1".to_owned(),
            key: "k2".to_owned(),
        };
        assert!(work_order_draft_survives_reload(
            Some(&conflict),
            Some(resume.id.as_str()),
            "j1"
        ));
        assert!(work_order_draft_survives_reload(
            Some(&conflict),
            Some(open.job_id.as_str()),
            "j1"
        ));
        assert!(work_order_draft_survives_reload(
            Some(&ServiceError::Forbidden),
            Some("j1"),
            "j1"
        ));
        assert!(work_order_draft_survives_reload(
            Some(&ServiceError::Unavailable("lost".into())),
            Some("j1"),
            "j1"
        ));
        assert!(work_order_draft_survives_reload(
            Some(&ServiceError::Unauthorized),
            Some("j1"),
            "j1"
        ));
        assert!(!work_order_draft_survives_reload(
            Some(&conflict),
            Some("j1"),
            "j2"
        ));
        assert!(!work_order_draft_survives_reload(
            Some(&conflict),
            Some("j1"),
            ""
        ));
        assert!(!work_order_draft_survives_reload(
            Some(&conflict),
            None,
            "j1"
        ));
        assert!(!work_order_draft_survives_reload(None, Some("j1"), "j1"));
        assert!(!work_order_draft_survives_reload(
            Some(&ServiceError::NotFound),
            Some("j1"),
            "j1"
        ));
        assert!(!work_order_draft_survives_reload(
            Some(&ServiceError::Invalid("bad".into())),
            Some("j1"),
            "j1"
        ));
    }

    #[test]
    fn agreement_workspace_stale_invalidates_replay_but_generic_loss_preserves_it() {
        let stale = ServiceError::Unavailable("malformed agreement workspace".to_owned());
        assert!(agreement_workspace_stale(&stale));
        assert!(!agreement_workspace_stale(&ServiceError::Unavailable(
            "lost response".to_owned()
        )));
        assert!(!agreement_workspace_stale(&ServiceError::Unavailable(
            "malformed agreement workspace ".to_owned()
        )));
        assert!(!agreement_workspace_stale(&ServiceError::Forbidden));
        assert!(!agreement_workspace_stale(&ServiceError::Conflict(
            "malformed agreement workspace".to_owned(),
            None
        )));
        assert!(!agreement_workspace_stale(&ServiceError::Unauthorized));
        let request = RequestDraft {
            agreement_id: "a1".to_owned(),
            agreement_version: 3,
            title: "Repair".to_owned(),
            issue: "Compressor fault".to_owned(),
            site: "Plant 2".to_owned(),
            technician_id: "tech1".to_owned(),
            scheduled_at: None,
            key: "k1".to_owned(),
        };
        let lost = ServiceError::Unavailable("lost response".to_owned());
        let mut held = Some(request.clone());
        let created: Option<Result<String, ServiceError>> = Some(Err(lost.clone()));
        let workspace: Option<Result<String, ServiceError>> = Some(Ok("ready".to_owned()));
        let workspace_view = view(workspace.as_ref());
        let workspace_stale =
            matches!(&workspace_view, View::Fail(error) if agreement_workspace_stale(error));
        let error = match view(created.as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        assert!(request_replay_held(held.as_ref(), "a1", error.as_ref()) && !workspace_stale);
        assert!(held.as_ref().is_some_and(|draft| draft.key == "k1"));
        let stale_workspace: Option<Result<String, ServiceError>> = Some(Err(stale.clone()));
        let stale_view = view(stale_workspace.as_ref());
        let stale_now =
            matches!(&stale_view, View::Fail(error) if agreement_workspace_stale(error));
        assert!(stale_now);
        assert!(!(request_replay_held(held.as_ref(), "a1", error.as_ref()) && !stale_now));
        if stale_now {
            held = None;
        }
        assert!(!request_replay_held(held.as_ref(), "a1", error.as_ref()));
        assert!(!request_replay_held(Some(&request), "a2", Some(&lost)));
    }

    #[test]
    fn resume_open_only_in_exception() {
        assert!(resume_open(&job("j1", "exception")));
        assert!(!resume_open(&job("j1", "in_visit")));
        assert!(!resume_open(&job("j1", "dispatched")));
        assert!(!resume_open(&job("j1", "completed")));
        assert!(!resume_open(&job("j1", "open")));
    }

    #[test]
    fn resume_draft_ok_mirrors_wire_rules() {
        assert!(resume_draft_ok("Access restored"));
        assert!(resume_draft_ok("  Access restored  "));
        assert!(!resume_draft_ok(""));
        assert!(!resume_draft_ok("no"));
        assert!(!resume_draft_ok("  no  "));
        assert!(resume_draft_ok(&"x".repeat(3000)));
        assert!(!resume_draft_ok(&"x".repeat(3001)));
    }

    #[test]
    fn visit_exception_open_only_dispatched_or_in_visit() {
        assert!(visit_exception_open(&job("j1", "dispatched")));
        assert!(visit_exception_open(&job("j1", "in_visit")));
        assert!(!visit_exception_open(&job("j1", "exception")));
        assert!(!visit_exception_open(&job("j1", "scheduled")));
        assert!(!visit_exception_open(&job("j1", "completed")));
        assert!(!visit_exception_open(&job("j1", "open")));
        assert!(!visit_exception_open(&job("j1", "cancelled")));
    }

    #[test]
    fn visit_exception_draft_ok_mirrors_wire_rules() {
        assert!(visit_exception_draft_ok("No access to plant room"));
        assert!(visit_exception_draft_ok("  No access to plant room  "));
        assert!(!visit_exception_draft_ok(""));
        assert!(!visit_exception_draft_ok("no"));
        assert!(!visit_exception_draft_ok("  no  "));
        assert!(visit_exception_draft_ok(&"x".repeat(3000)));
        assert!(!visit_exception_draft_ok(&"x".repeat(3001)));
    }

    #[test]
    fn billing_release_open_only_completed() {
        assert!(billing_release_open(&job("j1", "completed")));
        assert!(!billing_release_open(&job("j1", "billed")));
        assert!(!billing_release_open(&job("j1", "in_visit")));
        assert!(!billing_release_open(&job("j1", "dispatched")));
        assert!(!billing_release_open(&job("j1", "exception")));
        assert!(!billing_release_open(&job("j1", "open")));
        assert!(!billing_release_open(&job("j1", "cancelled")));
    }

    #[test]
    fn billing_release_draft_ok_mirrors_wire_rules() {
        assert!(billing_release_draft_ok("Evidence reviewed and priced"));
        assert!(billing_release_draft_ok("  Evidence reviewed and priced  "));
        assert!(!billing_release_draft_ok(""));
        assert!(!billing_release_draft_ok("no"));
        assert!(!billing_release_draft_ok("  no  "));
        assert!(billing_release_draft_ok(&"x".repeat(3000)));
        assert!(!billing_release_draft_ok(&"x".repeat(3001)));
    }

    #[test]
    fn cancel_open_only_open_scheduled_dispatched_exception() {
        assert!(cancel_open(&job("j1", "open")));
        assert!(cancel_open(&job("j1", "scheduled")));
        assert!(cancel_open(&job("j1", "dispatched")));
        assert!(cancel_open(&job("j1", "exception")));
        assert!(!cancel_open(&job("j1", "in_visit")));
        assert!(!cancel_open(&job("j1", "completed")));
        assert!(!cancel_open(&job("j1", "billed")));
        assert!(!cancel_open(&job("j1", "cancelled")));
    }

    #[test]
    fn cancel_draft_ok_mirrors_wire_rules() {
        assert!(cancel_draft_ok("Customer no longer needs the visit"));
        assert!(cancel_draft_ok("  Customer no longer needs the visit  "));
        assert!(!cancel_draft_ok(""));
        assert!(!cancel_draft_ok("no"));
        assert!(!cancel_draft_ok("  no  "));
        assert!(cancel_draft_ok(&"x".repeat(3000)));
        assert!(!cancel_draft_ok(&"x".repeat(3001)));
    }

    #[test]
    fn unlocked_mutations_replay_held_lock_only_retryable_same_scope() {
        let lost = ServiceError::Unavailable("lost response".into());
        let conflict = ServiceError::Conflict("Refresh".into(), None);
        let exc = ExceptionDraft {
            id: "e1".to_owned(),
            action: ExceptionAction::Acknowledge,
            expected_version: 1,
            owner_id: None,
            resolution: None,
            priority: None,
            reason: "Triaging now".to_owned(),
            key: "k1".to_owned(),
        };
        assert!(exception_replay_held(Some(&exc), "e1", Some(&lost)));
        assert!(exception_replay_held(
            Some(&exc),
            "e1",
            Some(&ServiceError::Unauthorized)
        ));
        assert!(!exception_replay_held(Some(&exc), "e2", Some(&lost)));
        assert!(!exception_replay_held(Some(&exc), "e1", Some(&conflict)));
        assert!(!exception_replay_held(Some(&exc), "e1", None));
        assert!(!exception_replay_held(None, "e1", Some(&lost)));
        let parts = PartsWant::Confirm(ExistingDraft {
            expected_version: 0,
            context_key: "ctx-1".to_owned(),
            reason: "Reviewed mapping".to_owned(),
            key: "k1".to_owned(),
        });
        assert!(parts_replay_held(Some(&parts), "ctx-1", Some(&lost)));
        assert!(!parts_replay_held(Some(&parts), "ctx-2", Some(&lost)));
        assert!(!parts_replay_held(Some(&parts), "ctx-1", Some(&conflict)));
        assert!(!parts_replay_held(None, "ctx-1", Some(&lost)));
        let review = AgreementReviewDraft {
            id: "a1".to_owned(),
            action: AgreementReviewAction::Activate,
            expected_version: 1,
            reason: "Approved".to_owned(),
            key: "k1".to_owned(),
        };
        assert!(agreement_review_replay_held(Some(&review), "a1", Some(&lost)));
        assert!(!agreement_review_replay_held(Some(&review), "a2", Some(&lost)));
        assert!(!agreement_review_replay_held(
            Some(&review),
            "a1",
            Some(&ServiceError::Forbidden)
        ));
        assert!(!agreement_review_replay_held(None, "a1", Some(&lost)));
        let card = CardDraft {
            id: "c1".to_owned(),
            action: CardAct::Complete,
            expected_version: 1,
            owner_id: None,
            due_at: None,
            evidence: None,
            reason: "Evidence attached".to_owned(),
            key: "k1".to_owned(),
        };
        assert!(card_replay_held(Some(&card), "c1", Some(&lost)));
        assert!(!card_replay_held(Some(&card), "c2", Some(&lost)));
        assert!(!card_replay_held(Some(&card), "c1", Some(&conflict)));
        assert!(!card_replay_held(None, "c1", Some(&lost)));
        let unlink = UnlinkDraft {
            id: "r1".to_owned(),
            expected_version: 1,
            reason: "Duplicate link".to_owned(),
            key: "k1".to_owned(),
        };
        assert!(unlink_replay_held(Some(&unlink), "r1", Some(&lost)));
        assert!(!unlink_replay_held(Some(&unlink), "r2", Some(&lost)));
        assert!(!unlink_replay_held(Some(&unlink), "r1", None));
        assert!(!unlink_replay_held(None, "r1", Some(&lost)));
        let inbox = InboxDraft {
            id: "i1".to_owned(),
            act: InboxAct::MarkRead,
            key: "k1".to_owned(),
        };
        assert!(inbox_replay_held(Some(&inbox), "i1", Some(&lost)));
        assert!(!inbox_replay_held(Some(&inbox), "i2", Some(&lost)));
        assert!(!inbox_replay_held(Some(&inbox), "i1", Some(&conflict)));
        assert!(!inbox_replay_held(None, "i1", Some(&lost)));
        let decision = InitialDecisionDraft {
            id: "count-1".to_owned(),
            action: InitialCountAction::Submit,
            expected_version: 1,
            reason: None,
            attachment_set_ids: vec![],
            key: "k1".to_owned(),
        };
        assert!(initial_decision_replay_held(
            Some(&decision),
            "count-1",
            Some(&lost)
        ));
        assert!(!initial_decision_replay_held(
            Some(&decision),
            "count-2",
            Some(&lost)
        ));
        assert!(!initial_decision_replay_held(
            Some(&decision),
            "count-1",
            Some(&conflict)
        ));
        assert!(!initial_decision_replay_held(None, "count-1", Some(&lost)));
        let assign = InitialAssignDraft {
            id: "count-1".to_owned(),
            step_key: "step-1".to_owned(),
            user_id: "u1".to_owned(),
            expected_version: 1,
            record_version: 1,
            reason: "Reassign step".to_owned(),
            key: "k1".to_owned(),
        };
        assert!(initial_assign_replay_held(
            Some(&assign),
            "count-1",
            "step-1",
            Some(&lost)
        ));
        assert!(!initial_assign_replay_held(
            Some(&assign),
            "count-1",
            "step-2",
            Some(&lost)
        ));
        assert!(!initial_assign_replay_held(
            Some(&assign),
            "count-2",
            "step-1",
            Some(&lost)
        ));
        assert!(!initial_assign_replay_held(
            Some(&assign),
            "count-1",
            "step-1",
            Some(&conflict)
        ));
        assert!(!initial_assign_replay_held(
            None,
            "count-1",
            "step-1",
            Some(&lost)
        ));
    }

    #[test]
    fn cancel_replay_held_locks_only_retryable_same_job() {
        let draft = CancelDraft {
            id: "j1".to_owned(),
            expected_version: 3,
            reason: "Customer no longer needs the visit".to_owned(),
            key: "k1".to_owned(),
        };
        let lost =
            ServiceError::Unavailable("Saved, but the updated job could not be re-read.".into());
        assert!(cancel_replay_held(Some(&draft), "j1", Some(&lost)));
        assert!(!cancel_replay_held(Some(&draft), "j2", Some(&lost)));
        assert!(!cancel_replay_held(
            Some(&draft),
            "j1",
            Some(&ServiceError::Conflict("Refresh".into(), None))
        ));
        assert!(!cancel_replay_held(None, "j1", Some(&lost)));
    }

    #[test]
    fn visit_lifecycle_replay_held_locks_only_retryable_same_job() {
        let lost =
            ServiceError::Unavailable("Saved, but the updated job could not be re-read.".into());
        let conflict = ServiceError::Conflict("Refresh".into(), None);
        let visit = VisitDraft {
            id: "j1".to_owned(),
            action: DispatchAction::Schedule,
            expected_version: 3,
            technician_id: Some("t1".to_owned()),
            scheduled_at: Some(1_700_000_000_000),
            reason: "Customer confirmed the visit window".to_owned(),
            key: "k1".to_owned(),
        };
        assert!(visit_replay_held(Some(&visit), "j1", Some(&lost)));
        assert!(visit_replay_held(
            Some(&visit),
            "j1",
            Some(&ServiceError::Unauthorized)
        ));
        assert!(!visit_replay_held(Some(&visit), "j2", Some(&lost)));
        assert!(!visit_replay_held(Some(&visit), "j1", Some(&conflict)));
        assert!(!visit_replay_held(Some(&visit), "j1", None));
        assert!(!visit_replay_held(None, "j1", Some(&lost)));
        let complete = CompleteDraft {
            id: "j1".to_owned(),
            expected_version: 4,
            labor_minutes: 45,
            evidence: "Meter reading photo captured".to_owned(),
            customer_confirmation: "Site manager signed the visit note".to_owned(),
            reason: "Work finished on site".to_owned(),
            key: "k2".to_owned(),
        };
        assert!(complete_replay_held(Some(&complete), "j1", Some(&lost)));
        assert!(!complete_replay_held(Some(&complete), "j2", Some(&lost)));
        assert!(!complete_replay_held(None, "j1", Some(&lost)));
        let resume = ResumeDraft {
            id: "j1".to_owned(),
            expected_version: 5,
            reason: "Access is available again".to_owned(),
            key: "k3".to_owned(),
        };
        assert!(resume_replay_held(Some(&resume), "j1", Some(&lost)));
        assert!(!resume_replay_held(Some(&resume), "j1", Some(&conflict)));
        let exception = VisitExceptionDraft {
            id: "j1".to_owned(),
            expected_version: 6,
            reason: "Site is closed today".to_owned(),
            key: "k4".to_owned(),
        };
        assert!(visit_exception_replay_held(
            Some(&exception),
            "j1",
            Some(&lost)
        ));
        assert!(!visit_exception_replay_held(Some(&exception), "j2", Some(&lost)));
        let billing = BillingReleaseDraft {
            id: "j1".to_owned(),
            expected_version: 7,
            reason: "Reviewed evidence supports release".to_owned(),
            key: "k5".to_owned(),
        };
        assert!(billing_release_replay_held(Some(&billing), "j1", Some(&lost)));
        assert!(!billing_release_replay_held(Some(&billing), "j1", None));
        let reserve = ReserveDraft {
            id: "j1".to_owned(),
            expected_version: 8,
            warehouse_id: "w1".to_owned(),
            product_id: "p1".to_owned(),
            quantity_milli: 1000,
            expires_at: 1_700_000_000_000,
            reason: "Spare needed for the visit".to_owned(),
            key: "k6".to_owned(),
        };
        assert!(reserve_replay_held(Some(&reserve), "j1", Some(&lost)));
        assert!(!reserve_replay_held(Some(&reserve), "j2", Some(&lost)));
        assert!(!reserve_replay_held(None, "j1", Some(&lost)));
    }

    #[test]
    fn complete_submit_replays_same_job_only_and_blocks_in_flight_overwrite() {
        let lost =
            ServiceError::Unavailable("Saved, but the updated job could not be re-read.".into());
        let conflict = ServiceError::Conflict("Refresh".into(), None);
        let complete = CompleteDraft {
            id: "j1".to_owned(),
            expected_version: 4,
            labor_minutes: 45,
            evidence: "Meter reading photo captured".to_owned(),
            customer_confirmation: "Site manager signed the visit note".to_owned(),
            reason: "Work finished on site".to_owned(),
            key: "k2".to_owned(),
        };
        assert_eq!(
            complete_submit_of(Some(&complete), "j1", Some(&lost), false),
            CompleteSubmit::Replay
        );
        assert_eq!(
            complete_submit_of(
                Some(&complete),
                "j1",
                Some(&ServiceError::Unauthorized),
                false
            ),
            CompleteSubmit::Replay
        );
        assert_eq!(
            complete_submit_of(Some(&complete), "j1", Some(&lost), true),
            CompleteSubmit::Replay
        );
        assert_eq!(
            complete_submit_of(Some(&complete), "j2", Some(&lost), false),
            CompleteSubmit::Fresh
        );
        assert_eq!(
            complete_submit_of(Some(&complete), "j1", Some(&conflict), false),
            CompleteSubmit::Fresh
        );
        assert_eq!(
            complete_submit_of(Some(&complete), "j1", None, true),
            CompleteSubmit::Pending
        );
        assert_eq!(
            complete_submit_of(Some(&complete), "j2", None, true),
            CompleteSubmit::Fresh
        );
        assert_eq!(
            complete_submit_of(Some(&complete), "j1", None, false),
            CompleteSubmit::Fresh
        );
        assert_eq!(
            complete_submit_of(None, "j1", Some(&lost), false),
            CompleteSubmit::Fresh
        );
        assert_eq!(
            complete_submit_of(None, "j1", None, false),
            CompleteSubmit::Fresh
        );
    }

    #[test]
    fn visit_submit_replays_same_job_only_and_blocks_in_flight_overwrite() {
        let lost =
            ServiceError::Unavailable("Saved, but the updated job could not be re-read.".into());
        let conflict = ServiceError::Conflict("Refresh".into(), None);
        let visit = VisitDraft {
            id: "j1".to_owned(),
            action: DispatchAction::Schedule,
            expected_version: 3,
            technician_id: Some("t1".to_owned()),
            scheduled_at: Some(1_700_000_000_000),
            reason: "Customer confirmed the visit window".to_owned(),
            key: "k1".to_owned(),
        };
        assert_eq!(
            visit_submit_of(Some(&visit), "j1", Some(&lost), false),
            VisitSubmit::Replay
        );
        assert_eq!(
            visit_submit_of(
                Some(&visit),
                "j1",
                Some(&ServiceError::Unauthorized),
                false
            ),
            VisitSubmit::Replay
        );
        assert_eq!(
            visit_submit_of(Some(&visit), "j1", Some(&lost), true),
            VisitSubmit::Replay
        );
        assert_eq!(
            visit_submit_of(Some(&visit), "j2", Some(&lost), false),
            VisitSubmit::Fresh
        );
        assert_eq!(
            visit_submit_of(Some(&visit), "j1", Some(&conflict), false),
            VisitSubmit::Fresh
        );
        assert_eq!(
            visit_submit_of(Some(&visit), "j1", None, true),
            VisitSubmit::Pending
        );
        assert_eq!(
            visit_submit_of(Some(&visit), "j2", None, true),
            VisitSubmit::Fresh
        );
        assert_eq!(
            visit_submit_of(Some(&visit), "j1", None, false),
            VisitSubmit::Fresh
        );
        assert_eq!(
            visit_submit_of(None, "j1", Some(&lost), false),
            VisitSubmit::Fresh
        );
        assert_eq!(
            visit_submit_of(None, "j1", None, false),
            VisitSubmit::Fresh
        );
    }

    #[test]
    fn reserve_open_needs_parts_role_and_open_states() {
        assert!(reserve_open(&job("j1", "open"), true));
        assert!(reserve_open(&job("j1", "scheduled"), true));
        assert!(!reserve_open(&job("j1", "open"), false));
        assert!(!reserve_open(&job("j1", "dispatched"), true));
        assert!(!reserve_open(&job("j1", "in_visit"), true));
        assert!(!reserve_open(&job("j1", "completed"), true));
        assert!(!reserve_open(&job("j1", "cancelled"), true));
        let mut quiet = job("j1", "open");
        quiet.can_work = false;
        assert!(!reserve_open(&quiet, true));
    }

    #[test]
    fn spare_choices_skip_unavailable_and_malformed_rows() {
        let rows = vec![
            json!({"warehouse_id":"wh1","warehouse_name":"Main","product_id":"p1","sku":"VLV-1","product_name":"Valve","unit":"pcs","tracking_mode":"none","available_milli":2500}),
            json!({"warehouse_id":"wh1","warehouse_name":"Main","product_id":"p2","sku":"OLD-1","product_name":"Gasket","unit":"pcs","tracking_mode":"none","available_milli":0}),
            json!({"warehouse_id":"wh2","product_id":"p3","sku":"X","available_milli":5}),
            json!({"warehouse_id":"","warehouse_name":"Main","product_id":"p4","sku":"Y","product_name":"Bolt","unit":"pcs","tracking_mode":"none","available_milli":5}),
            json!({"warehouse_id":"wh3","warehouse_name":"Port","product_id":"p5","sku":"FLT-9","product_name":"Filter","unit":"pcs","tracking_mode":"lot","available_milli":"many"}),
        ];
        let choices = spare_choices(&rows);
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].warehouse_id, "wh1");
        assert_eq!(choices[0].product_id, "p1");
        assert_eq!(choices[0].label, "Valve · VLV-1 · Main");
        assert_eq!(choices[0].available_milli, 2500);
        assert!(spare_choices(&[]).is_empty());
    }

    #[test]
    fn quantity_milli_parses_decimal_to_milli() {
        assert_eq!(quantity_milli_of("1"), Some(1000));
        assert_eq!(quantity_milli_of("0.001"), Some(1));
        assert_eq!(quantity_milli_of("1.5"), Some(1500));
        assert_eq!(quantity_milli_of("2.250"), Some(2250));
        assert_eq!(quantity_milli_of(" 3 "), Some(3000));
        assert_eq!(quantity_milli_of("0"), None);
        assert_eq!(quantity_milli_of("0.000"), None);
        assert_eq!(quantity_milli_of("1.2345"), None);
        assert_eq!(quantity_milli_of("-1"), None);
        assert_eq!(quantity_milli_of("1e3"), None);
        assert_eq!(quantity_milli_of("abc"), None);
        assert_eq!(quantity_milli_of(""), None);
        assert_eq!(quantity_milli_of(".5"), None);
        assert_eq!(quantity_milli_of("9007199254740992"), None);
        assert_eq!(milli_label(0), "0");
        assert_eq!(milli_label(1), "0.001");
        assert_eq!(milli_label(1500), "1.5");
        assert_eq!(milli_label(2000), "2");
        assert_eq!(milli_label(-5), "0");
    }

    #[test]
    fn reserve_draft_ok_mirrors_wire_rules() {
        let choice = SpareChoice {
            warehouse_id: "wh1".to_owned(),
            product_id: "p1".to_owned(),
            label: "Valve".to_owned(),
            unit: "pcs".to_owned(),
            available_milli: 2500,
        };
        assert!(reserve_draft_ok(
            Some(&choice),
            "2.5",
            "2030-01-01T09:00:00",
            "Needed for repair"
        ));
        assert!(!reserve_draft_ok(
            Some(&choice),
            "2.501",
            "2030-01-01T09:00:00",
            "Needed for repair"
        ));
        assert!(!reserve_draft_ok(
            Some(&choice),
            "0",
            "2030-01-01T09:00:00",
            "Needed for repair"
        ));
        assert!(!reserve_draft_ok(Some(&choice), "1", "", "Needed for repair"));
        assert!(!reserve_draft_ok(
            Some(&choice),
            "1",
            "2030-01-01T09:00:00",
            "no"
        ));
        assert!(!reserve_draft_ok(
            None,
            "1",
            "2030-01-01T09:00:00",
            "Needed for repair"
        ));
    }

    #[test]
    fn issue_open_needs_parts_role_and_in_visit() {
        assert!(issue_open(&job("j1", "in_visit"), true));
        assert!(!issue_open(&job("j1", "in_visit"), false));
        assert!(!issue_open(&job("j1", "open"), true));
        assert!(!issue_open(&job("j1", "dispatched"), true));
        assert!(!issue_open(&job("j1", "exception"), true));
        assert!(!issue_open(&job("j1", "completed"), true));
        let mut quiet = job("j1", "in_visit");
        quiet.can_work = false;
        assert!(!issue_open(&quiet, true));
    }

    #[test]
    fn issue_choices_join_reservations_to_stock_and_skip_spent() {
        let parts = vec![
            json!({"id":"res1","warehouse_id":"wh1","product_id":"p1","quantity_milli":2500,"consumed_milli":1000,"released_milli":500,"expires_at":1800000000000_i64}),
            json!({"id":"res2","warehouse_id":"wh1","product_id":"p1","quantity_milli":1000,"consumed_milli":1000,"released_milli":0,"expires_at":1800000000000_i64}),
            json!({"id":"res3","warehouse_id":"wh9","product_id":"p9","quantity_milli":1000,"consumed_milli":0,"released_milli":0,"expires_at":1800000000000_i64}),
            json!({"id":"res4","warehouse_id":"wh1","product_id":"p2","quantity_milli":1000,"expires_at":1800000000000_i64}),
        ];
        let stock = vec![
            json!({"warehouse_id":"wh1","warehouse_name":"Main","product_id":"p1","sku":"VLV-1","product_name":"Valve","unit":"pcs","tracking_mode":"lot","available_milli":9000}),
            json!({"warehouse_id":"wh1","warehouse_name":"Main","product_id":"p2","sku":"GSK-1","product_name":"Gasket","unit":"pcs","tracking_mode":"none","available_milli":9000}),
        ];
        let choices = issue_choices(&parts, &stock);
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].reservation_id, "res1");
        assert_eq!(choices[0].warehouse_id, "wh1");
        assert_eq!(choices[0].product_id, "p1");
        assert_eq!(choices[0].label, "Valve · VLV-1 · Main");
        assert_eq!(choices[0].tracking_mode, "lot");
        assert_eq!(choices[0].remaining_milli, 1000);
        assert!(issue_choices(&[], &stock).is_empty());
    }

    #[test]
    fn issue_lots_filter_by_warehouse_product_and_label() {
        let rows = vec![
            json!({"lot_id":"lot1","warehouse_id":"wh1","product_id":"p1","lot_code":"L7","serial_number":null,"quantity_milli":800,"version":2,"expiry_date":null}),
            json!({"lot_id":"ser1","warehouse_id":"wh1","product_id":"p1","lot_code":null,"serial_number":"SN-9","quantity_milli":1000,"version":1,"expiry_date":null}),
            json!({"lot_id":"lot2","warehouse_id":"wh2","product_id":"p1","lot_code":"L8","serial_number":null,"quantity_milli":800,"version":1,"expiry_date":null}),
            json!({"lot_id":"lot3","warehouse_id":"wh1","product_id":"p1","lot_code":"L9","serial_number":null,"quantity_milli":0,"version":1,"expiry_date":null}),
            json!({"lot_id":"lot4","warehouse_id":"wh1","product_id":"p1","lot_code":"L10","serial_number":null,"quantity_milli":800,"version":0,"expiry_date":null}),
        ];
        let lots = issue_lots(&rows, "wh1", "p1");
        assert_eq!(lots.len(), 2);
        assert_eq!(lots[0].lot_id, "lot1");
        assert_eq!(lots[0].label, "L7");
        assert_eq!(lots[0].quantity_milli, 800);
        assert_eq!(lots[0].version, 2);
        assert_eq!(lots[1].label, "SN-9");
        assert!(issue_lots(&rows, "wh9", "p1").is_empty());
    }

    #[test]
    fn issue_draft_ok_mirrors_wire_rules() {
        let plain = IssueChoice {
            reservation_id: "res1".to_owned(),
            warehouse_id: "wh1".to_owned(),
            product_id: "p1".to_owned(),
            label: "Valve".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "none".to_owned(),
            remaining_milli: 2500,
        };
        assert!(issue_draft_ok(
            Some(&plain),
            "2.5",
            "2026-01-15",
            "",
            &[],
            "Fitted valve"
        ));
        assert!(!issue_draft_ok(
            Some(&plain),
            "2.501",
            "2026-01-15",
            "",
            &[],
            "Fitted valve"
        ));
        assert!(!issue_draft_ok(
            Some(&plain),
            "1",
            "2026-02-30",
            "",
            &[],
            "Fitted valve"
        ));
        assert!(!issue_draft_ok(
            Some(&plain),
            "1",
            "2026-01-15",
            "",
            &[],
            "no"
        ));
        assert!(!issue_draft_ok(None, "1", "2026-01-15", "", &[], "Fitted valve"));
        let tracked = IssueChoice {
            tracking_mode: "lot".to_owned(),
            ..plain.clone()
        };
        let lots = vec![
            IssueLot {
                lot_id: "lot1".to_owned(),
                label: "L7".to_owned(),
                quantity_milli: 600,
                version: 2,
            },
            IssueLot {
                lot_id: "lot2".to_owned(),
                label: "L8".to_owned(),
                quantity_milli: 500,
                version: 1,
            },
        ];
        assert!(issue_draft_ok(
            Some(&tracked),
            "1",
            "2026-01-15",
            "lot1=0.6, lot2=0.4",
            &lots,
            "Fitted valve"
        ));
        assert!(!issue_draft_ok(
            Some(&tracked),
            "1",
            "2026-01-15",
            "lot1=0.6",
            &lots,
            "Fitted valve"
        ));
        assert!(!issue_draft_ok(
            Some(&tracked),
            "1.2",
            "2026-01-15",
            "lot1=1.2",
            &lots,
            "Fitted valve"
        ));
        assert!(!issue_draft_ok(
            Some(&tracked),
            "1",
            "2026-01-15",
            "lot9=1",
            &lots,
            "Fitted valve"
        ));
        assert!(!issue_draft_ok(
            Some(&tracked),
            "1",
            "2026-01-15",
            "lot1=0.5, lot1=0.5",
            &lots,
            "Fitted valve"
        ));
        assert!(!issue_draft_ok(
            Some(&tracked),
            "1",
            "2026-01-15",
            "lot1=1",
            &[],
            "Fitted valve"
        ));
    }

    #[test]
    fn issue_allocations_bind_lot_versions_and_reject_gaps() {
        let lots = vec![
            IssueLot {
                lot_id: "lot1".to_owned(),
                label: "L7".to_owned(),
                quantity_milli: 600,
                version: 2,
            },
            IssueLot {
                lot_id: "lot2".to_owned(),
                label: "L8".to_owned(),
                quantity_milli: 500,
                version: 1,
            },
        ];
        let pairs = issue_lot_quantities_of("lot1=0.6, lot2 = 0.4").expect("pairs");
        let allocations = issue_allocations(&lots, &pairs).expect("allocations");
        assert_eq!(allocations.len(), 2);
        assert_eq!(allocations[0].lot_id, "lot1");
        assert_eq!(allocations[0].quantity_milli, 600);
        assert_eq!(allocations[0].balance_version, 2);
        assert_eq!(allocations[1].balance_version, 1);
        assert_eq!(issue_lot_quantities_of("").expect("empty"), Vec::new());
        assert!(issue_lot_quantities_of("lot1").is_none());
        assert!(issue_lot_quantities_of("=1").is_none());
        assert!(issue_lot_quantities_of("lot1=").is_none());
        assert!(issue_allocations(&lots, &issue_lot_quantities_of("lot1=0.7").expect("pairs")).is_none());
        assert!(issue_allocations(
            &lots,
            &issue_lot_quantities_of("lot1=0.3, lot1=0.3").expect("pairs")
        )
        .is_none());
    }

    #[test]
    fn issue_replay_held_locks_only_retryable_same_job() {
        let draft = IssueDraft {
            id: "j1".to_owned(),
            expected_version: 3,
            reservation_id: "res1".to_owned(),
            quantity_milli: 1000,
            entry_date: "2026-01-15".to_owned(),
            allocations: Vec::new(),
            reason: "Fitted valve".to_owned(),
            key: "k1".to_owned(),
        };
        let lost =
            ServiceError::Unavailable("Saved, but the updated job could not be re-read.".into());
        assert!(issue_replay_held(Some(&draft), "j1", Some(&lost)));
        assert!(!issue_replay_held(Some(&draft), "j2", Some(&lost)));
        assert!(!issue_replay_held(
            Some(&draft),
            "j1",
            Some(&ServiceError::Conflict("Refresh".into(), None))
        ));
        assert!(!issue_replay_held(None, "j1", Some(&lost)));
    }

    #[test]
    fn conflict_error_line_and_retry() {
        let err = ServiceError::Conflict(
            "Refresh the service order before continuing.".to_owned(),
            None,
        );
        assert_eq!(
            error_line(&err),
            "Refresh the service order before continuing."
        );
        assert!(!retryable(&err));
    }

    #[test]
    fn open_draft_ok_mirrors_wire_rules() {
        assert!(open_draft_ok(
            "pol1",
            "user1",
            "Site locked",
            "Gate locked",
            "normal"
        ));
        assert!(open_draft_ok(
            "pol1",
            "user1",
            "  Site locked  ",
            "Gate locked",
            "critical"
        ));
        assert!(!open_draft_ok(
            "",
            "user1",
            "Site locked",
            "Gate locked",
            "normal"
        ));
        assert!(!open_draft_ok(
            "pol1",
            "",
            "Site locked",
            "Gate locked",
            "normal"
        ));
        assert!(!open_draft_ok(
            "pol1",
            "user1",
            "no",
            "Gate locked",
            "normal"
        ));
        assert!(open_draft_ok(
            "pol1",
            "user1",
            &"x".repeat(160),
            "Gate locked",
            "high"
        ));
        assert!(!open_draft_ok(
            "pol1",
            "user1",
            &"x".repeat(161),
            "Gate locked",
            "high"
        ));
        assert!(!open_draft_ok(
            "pol1",
            "user1",
            "Site locked",
            "no",
            "normal"
        ));
        assert!(!open_draft_ok(
            "pol1",
            "user1",
            "Site locked",
            "Gate locked",
            "urgent"
        ));
        assert!(!open_draft_ok(
            "pol1",
            &"x".repeat(181),
            "Site locked",
            "Gate locked",
            "normal"
        ));
    }

    #[test]
    fn open_replay_held_and_receipt_matching() {
        let draft = OpenDraft {
            job_id: "job1".to_owned(),
            source_version: 3,
            policy_id: "pol1".to_owned(),
            policy_version: 2,
            title: "Site locked".to_owned(),
            issue: "Gate locked on arrival".to_owned(),
            priority: "high".to_owned(),
            owner_id: "user1".to_owned(),
            key: "k1".to_owned(),
        };
        let err = ServiceError::Unavailable("lost response".to_owned());
        assert!(open_replay_held(Some(&draft), "job1", Some(&err)));
        assert!(open_replay_held(
            Some(&draft),
            "job1",
            Some(&ServiceError::Unauthorized)
        ));
        assert!(!open_replay_held(Some(&draft), "job2", Some(&err)));
        assert!(!open_replay_held(None, "job1", Some(&err)));
        assert!(!open_replay_held(
            Some(&draft),
            "job1",
            Some(&ServiceError::Conflict("changed".to_owned(), None))
        ));
        assert!(!open_replay_held(Some(&draft), "job1", None));
        let mut good = exc("open");
        good.id = "operations-exception-k1".to_owned();
        good.title = "Site locked".to_owned();
        good.issue = "Gate locked on arrival".to_owned();
        good.version = 1;
        assert!(open_receipt_matches(&draft, &good));
        let mut wrong_id = good.clone();
        wrong_id.id = "operations-exception-k2".to_owned();
        assert!(!open_receipt_matches(&draft, &wrong_id));
        let mut wrong_title = good.clone();
        wrong_title.title = "Other".to_owned();
        assert!(!open_receipt_matches(&draft, &wrong_title));
        let mut wrong_source = good.clone();
        wrong_source.source_id = "job9".to_owned();
        assert!(!open_receipt_matches(&draft, &wrong_source));
    }

    #[test]
    fn support_helpers_trim_title_and_route_text() {
        let case = Support {
            id: "t1".to_owned(),
            title: "  Gate locked  ".to_owned(),
            issue: "Gate locked on arrival".to_owned(),
            status: "open".to_owned(),
            source_kind: "field_service".to_owned(),
            version: 2,
        };
        assert_eq!(support_title(&case), "Gate locked");
        assert_eq!(
            support_managed_text(true),
            "This case is managed in Field Service. Continue its service order to change its state."
        );
        assert_eq!(
            support_managed_text(false),
            "Support case readback. Continue in the Support workspace to manage this case."
        );
    }

    fn card(status: &str, eligible: bool) -> Card {
        Card {
            id: "card1".to_owned(),
            title: "Confirm site access".to_owned(),
            status: status.to_owned(),
            source_id: "job1".to_owned(),
            source_title: "Compressor fault".to_owned(),
            source_href: "/field-service/job1".to_owned(),
            owner_id: "user1".to_owned(),
            owner_name: Some("User One".to_owned()),
            owner_eligible: eligible,
            due_at: 1_800_000_000_000,
            version: 2,
            completion_evidence: None,
        }
    }

    #[test]
    fn card_actions_follow_status_and_rights() {
        assert_eq!(
            card_actions(&card("open", true), true, false),
            vec![CardAct::Complete]
        );
        assert_eq!(
            card_actions(&card("open", true), true, true),
            vec![CardAct::Complete, CardAct::Reassign, CardAct::Cancel]
        );
        assert_eq!(
            card_actions(&card("open", false), true, true),
            vec![CardAct::Reassign, CardAct::Cancel]
        );
        assert!(card_actions(&card("open", true), false, true).is_empty());
        assert!(card_actions(&card("completed", true), true, true).is_empty());
        assert!(card_actions(&card("cancelled", true), true, true).is_empty());
    }

    #[test]
    fn card_source_href_only_accepts_field_service_relative_path() {
        assert_eq!(
            card_source_href(&card("open", true)),
            Some("/field-service/job1")
        );
        let mut absolute = card("open", true);
        absolute.source_href = "https://example.com/field-service/job1".to_owned();
        assert_eq!(card_source_href(&absolute), None);
        let mut other_path = card("open", true);
        other_path.source_href = "/finance/invoices/inv1".to_owned();
        assert_eq!(card_source_href(&other_path), None);
        let mut nested = card("open", true);
        nested.source_href = "/field-service/job1/extra".to_owned();
        assert_eq!(card_source_href(&nested), None);
        let mut blank = card("open", true);
        blank.source_href = "/field-service/".to_owned();
        assert_eq!(card_source_href(&blank), None);
        let mut overview = card("open", true);
        overview.source_href = "/field-service/job1/overview".to_owned();
        assert_eq!(
            card_source_href(&overview),
            Some("/field-service/job1/overview")
        );
        let mut deep = card("open", true);
        deep.source_href = "/field-service/job1/overview/extra".to_owned();
        assert_eq!(card_source_href(&deep), None);
    }

    #[test]
    fn collab_drafts_mirror_wire_rules() {
        assert!(link_draft_ok(
            "field_service_order",
            "job1",
            "support_ticket",
            "t1",
            "related",
            "Linked for follow-up"
        ));
        assert!(!link_draft_ok(
            "support_ticket",
            "t1",
            "support_ticket",
            "t2",
            "related",
            "Linked for follow-up"
        ));
        assert!(!link_draft_ok(
            "field_service_order",
            "job1",
            "field_service_order",
            "job1",
            "related",
            "Linked for follow-up"
        ));
        assert!(!link_draft_ok(
            "field_service_order",
            "job1",
            "support_ticket",
            "t1",
            "related",
            "no"
        ));
        assert!(unlink_draft_ok("Duplicate link"));
        assert!(!unlink_draft_ok("no"));
        assert!(new_card_draft_ok(
            "job1",
            "Confirm access",
            "user1",
            "2030-01-01T09:00:00",
            "Site contact needed"
        ));
        assert!(!new_card_draft_ok(
            "job1",
            "Confirm access",
            "user1",
            "",
            "Site contact needed"
        ));
        assert!(!new_card_draft_ok(
            "",
            "Confirm access",
            "user1",
            "2030-01-01T09:00:00",
            "Site contact needed"
        ));
        assert!(card_draft_ok(
            CardAct::Complete,
            "",
            "",
            "Gate code shared",
            "Access confirmed"
        ));
        assert!(!card_draft_ok(
            CardAct::Complete,
            "",
            "",
            "no",
            "Access confirmed"
        ));
        assert!(card_draft_ok(
            CardAct::Reassign,
            "user2",
            "2030-01-01T09:00:00",
            "",
            "Owner away"
        ));
        assert!(!card_draft_ok(
            CardAct::Reassign,
            "",
            "2030-01-01T09:00:00",
            "",
            "Owner away"
        ));
        assert!(card_draft_ok(CardAct::Cancel, "", "", "", "No longer needed"));
    }

    #[test]
    fn collab_rows_join_source_and_owner() {
        let rel = Relation {
            id: "rel1".to_owned(),
            source_type: "field_service_order".to_owned(),
            source_id: "job1".to_owned(),
            target_type: "support_ticket".to_owned(),
            target_id: "t1".to_owned(),
            relation: "related".to_owned(),
            status: "active".to_owned(),
            version: 1,
        };
        let row = relation_row(&rel);
        assert_eq!(
            row.title,
            "field_service_order · job1 · related · support_ticket · t1"
        );
        assert_eq!(row.sub, "active · 1");
        assert_eq!(row.tag, "related");
        let row = card_row(&card("open", true));
        assert_eq!(row.title, "Confirm site access");
        assert_eq!(row.sub, "Compressor fault · User One · open");
        assert_eq!(row.tag, "open");
        assert_eq!(card_owner_label(&card("open", true)), "User One");
        let mut unnamed = card("open", true);
        unnamed.owner_name = None;
        assert_eq!(card_owner_label(&unnamed), "user1");
        assert_eq!(card_row(&unnamed).sub, "Compressor fault · user1 · open");
    }

    use crate::port::{InitialCountBranch, InitialCountReadiness, InitialCountSelection};

    fn count_workspace() -> InitialCountWorkspace {
        InitialCountWorkspace {
            company_id: "co1".to_owned(),
            available: true,
            currency: None,
            document_currency: Some("THB".to_owned()),
            context_key: None,
            unavailable_reason: Some("selection-required".to_owned()),
            can_prepare: false,
            can_create_warehouse: true,
            can_create_product: true,
            selection: InitialCountSelection {
                warehouse_id: None,
                product_id: None,
                count_date: None,
            },
            readiness: InitialCountReadiness {
                schema_available: true,
                posting_configured: true,
                variance_account_available: false,
                posting_period_available: false,
            },
            branches: vec![InitialCountBranch {
                id: "br1".to_owned(),
                name: "Bangkok".to_owned(),
            }],
            warehouses: Vec::new(),
            products: Vec::new(),
            record: None,
        }
    }

    #[test]
    fn stock_master_open_follows_server_flags() {
        let mut ws = count_workspace();
        assert!(stock_warehouse_open(&ws));
        assert!(stock_product_open(&ws));
        ws.can_create_warehouse = false;
        ws.can_create_product = false;
        assert!(!stock_warehouse_open(&ws));
        assert!(!stock_product_open(&ws));
        ws.can_create_warehouse = true;
        ws.branches.clear();
        assert!(!stock_warehouse_open(&ws));
        ws.available = false;
        ws.can_create_product = true;
        assert!(!stock_product_open(&ws));
        ws.available = true;
        ws.can_create_warehouse = true;
        ws.can_create_product = true;
        ws.branches = vec![InitialCountBranch {
            id: "br1".to_owned(),
            name: "Bangkok".to_owned(),
        }];
        ws.record = Some(InitialCountRecord {
            id: "count-1".to_owned(),
            number: "CNT-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            count_date: "2026-01-15".to_owned(),
            reason: "First count".to_owned(),
            warehouse_id: "wh1".to_owned(),
            warehouse_name: "Main".to_owned(),
            product_id: "p1".to_owned(),
            sku: "VLV-1".to_owned(),
            product_name: "Valve".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "none".to_owned(),
            counted_quantity: "12.500".to_owned(),
            counted_value: "12500".to_owned(),
            unit_cost: Some("10.00".to_owned()),
            lots: Vec::new(),
            journal_id: None,
            can_submit: true,
            can_approve: false,
            can_post: false,
            can_reject: false,
            can_cancel: true,
            decisions: Vec::new(),
        });
        assert!(!stock_warehouse_open(&ws));
        assert!(!stock_product_open(&ws));
    }

    #[test]
    fn stock_branch_preparation_needed_when_no_branch() {
        let mut ws = count_workspace();
        assert!(!stock_branch_preparation_needed(&ws));
        ws.branches.clear();
        assert!(stock_branch_preparation_needed(&ws));
        assert!(!stock_warehouse_open(&ws));
        ws.can_create_warehouse = false;
        assert!(!stock_branch_preparation_needed(&ws));
        ws.can_create_warehouse = true;
        ws.available = false;
        assert!(!stock_branch_preparation_needed(&ws));
    }

    #[test]
    fn stock_warehouse_draft_gates_branch_code_name() {
        let ws = count_workspace();
        assert!(stock_warehouse_draft_ok(&ws, "br1", "WH1", "Main warehouse"));
        assert!(stock_warehouse_draft_ok(
            &ws,
            " br1 ",
            " WH1 ",
            " Main warehouse "
        ));
        assert!(!stock_warehouse_draft_ok(&ws, "br2", "WH1", "Main warehouse"));
        assert!(!stock_warehouse_draft_ok(&ws, "br1", "W", "Main warehouse"));
        assert!(!stock_warehouse_draft_ok(&ws, "br1", "WH1", "x"));
        assert!(!stock_warehouse_draft_ok(&ws, "", "WH1", "Main warehouse"));
    }

    #[test]
    fn stock_product_draft_gates_fields() {
        assert!(stock_product_draft_ok("SKU1", "Filter", "", "none", "12.50", ""));
        assert!(stock_product_draft_ok(
            "SKU1",
            "Filter",
            "each",
            "lot",
            "12.50",
            "700"
        ));
        assert!(stock_product_draft_ok(
            "SKU1",
            "Filter",
            "each",
            "serial",
            "12.50",
            "700"
        ));
        assert!(!stock_product_draft_ok("SKU1", "Filter", "each", "", "12.50", "0"));
        assert!(!stock_product_draft_ok("S", "Filter", "each", "none", "12.50", "0"));
        assert!(!stock_product_draft_ok(
            "SKU1",
            "x",
            "each",
            "none",
            "12.50",
            "0"
        ));
        assert!(!stock_product_draft_ok(
            "SKU1",
            "Filter",
            "each",
            "batch",
            "12.50",
            "0"
        ));
        assert!(!stock_product_draft_ok(
            "SKU1",
            "Filter",
            "each",
            "none",
            "12.500",
            "0"
        ));
        assert!(!stock_product_draft_ok(
            "SKU1",
            "Filter",
            "each",
            "none",
            "12.50",
            "10001"
        ));
        assert!(!stock_product_draft_ok("SKU1", "Filter", "each", "none", "12.50", "-1"));
        assert_eq!(stock_tax_of(""), Some(0));
        assert_eq!(stock_tax_of(" 700 "), Some(700));
        assert_eq!(stock_tax_of("7.5"), None);
    }

    fn inbox_item(read_at: Option<i64>, archived_at: Option<i64>) -> InboxItem {
        InboxItem {
            id: "d1".to_owned(),
            event_id: "evt-1".to_owned(),
            delivered_at: 1_700_000_000_000,
            read_at,
            archived_at,
            source_type: "field_service_order".to_owned(),
            source_id: "job1".to_owned(),
            source_version: 3,
            category: "work".to_owned(),
            preview: "Visit scheduled".to_owned(),
            href: "/field-service/job1".to_owned(),
        }
    }

    #[test]
    fn inbox_actions_follow_state_and_write_right() {
        assert_eq!(
            inbox_actions(&inbox_item(None, None), true),
            vec![InboxAct::MarkRead, InboxAct::Archive]
        );
        assert_eq!(
            inbox_actions(&inbox_item(Some(1_700_000_100_000), None), true),
            vec![InboxAct::MarkUnread, InboxAct::Archive]
        );
        assert_eq!(
            inbox_actions(&inbox_item(Some(1_700_000_100_000), Some(1_700_000_200_000)), true),
            vec![InboxAct::MarkUnread, InboxAct::Restore]
        );
        assert!(inbox_actions(&inbox_item(None, None), false).is_empty());
        let mut unnamed = inbox_item(None, None);
        unnamed.id = "  ".to_owned();
        assert!(inbox_actions(&unnamed, true).is_empty());
        assert!(inbox_draft_ok(
            InboxAct::Archive,
            &inbox_item(None, None),
            true
        ));
        assert!(!inbox_draft_ok(
            InboxAct::Restore,
            &inbox_item(None, None),
            true
        ));
        assert!(!inbox_draft_ok(
            InboxAct::MarkRead,
            &inbox_item(None, None),
            false
        ));
    }

    #[test]
    fn inbox_row_joins_preview_source_and_state() {
        let row = inbox_row(&inbox_item(None, None));
        assert_eq!(row.id, "d1");
        assert_eq!(row.title, "Visit scheduled");
        assert_eq!(row.tag, "unread");
        assert!(row.sub.contains("field_service_order"));
        assert!(row.sub.contains("job1"));
        assert_eq!(
            inbox_row(&inbox_item(Some(1_700_000_100_000), None)).tag,
            "read"
        );
        assert_eq!(
            inbox_row(&inbox_item(None, Some(1_700_000_200_000))).tag,
            "archived"
        );
        let mut blank = inbox_item(None, None);
        blank.preview = "  ".to_owned();
        assert_eq!(inbox_row(&blank).title, "work · field_service_order");
    }

    #[test]
    fn inbox_receipt_matches_draft_action() {
        let draft = InboxDraft {
            id: "d1".to_owned(),
            act: InboxAct::MarkRead,
            key: "key-1".to_owned(),
        };
        let read = InboxReceipt {
            id: "d1".to_owned(),
            read_at: Some(1_700_000_100_000),
            archived_at: None,
        };
        assert!(inbox_receipt_matches(&draft, &read));
        assert!(!inbox_receipt_matches(
            &draft,
            &InboxReceipt {
                id: "d1".to_owned(),
                read_at: None,
                archived_at: None,
            }
        ));
        assert!(!inbox_receipt_matches(
            &draft,
            &InboxReceipt {
                id: "d2".to_owned(),
                read_at: Some(1_700_000_100_000),
                archived_at: None,
            }
        ));
        let archive = InboxDraft {
            act: InboxAct::Archive,
            ..draft.clone()
        };
        assert!(inbox_receipt_matches(
            &archive,
            &InboxReceipt {
                id: "d1".to_owned(),
                read_at: None,
                archived_at: Some(1_700_000_200_000),
            }
        ));
        let restore = InboxDraft {
            act: InboxAct::Restore,
            ..draft
        };
        assert!(inbox_receipt_matches(
            &restore,
            &InboxReceipt {
                id: "d1".to_owned(),
                read_at: None,
                archived_at: None,
            }
        ));
        assert!(!inbox_receipt_matches(
            &restore,
            &InboxReceipt {
                id: "d1".to_owned(),
                read_at: None,
                archived_at: Some(1_700_000_200_000),
            }
        ));
    }

    fn order_agreement(id: &str, customer: &str, branch: &str, dept: Option<&str>) -> Agreement {
        Agreement {
            id: id.to_owned(),
            title: "Annual cover".to_owned(),
            status: "active".to_owned(),
            version: 2,
            customer_id: customer.to_owned(),
            customer_name: "Existing Co".to_owned(),
            branch_id: branch.to_owned(),
            department_id: dept.map(str::to_owned),
            asset_id: None,
            asset_code: None,
            start_date: "2026-01-01".to_owned(),
            end_date: "2026-12-31".to_owned(),
            currency: "THB".to_owned(),
            visit_rate_minor: 150_000,
            warranty_discount_bps: 500,
            can_review: false,
            can_activate: false,
            can_reject: false,
            can_retire: false,
            can_request: true,
        }
    }

    fn order_source_sample() -> OrderCreateSource {
        OrderCreateSource {
            can_create_order: true,
            can_use_asset_references: true,
            tickets: vec![TicketReference {
                id: "ticket1".to_owned(),
                title: "Compressor down".to_owned(),
                version: 2,
                customer_id: "party1".to_owned(),
                branch_id: "br1".to_owned(),
                department_id: Some("dept1".to_owned()),
            }],
            agreements: vec![
                order_agreement("agr1", "party1", "br1", Some("dept1")),
                order_agreement("agr-other-customer", "party2", "br1", Some("dept1")),
                order_agreement("agr-other-branch", "party1", "br2", Some("dept1")),
                order_agreement("agr-no-dept", "party1", "br1", None),
            ],
            assets: vec![AgreementAsset {
                id: "asset1".to_owned(),
                code: "CMP-1".to_owned(),
                name: "Compressor".to_owned(),
                version: 3,
                branch_id: "br1".to_owned(),
                department_id: Some("dept1".to_owned()),
            }],
        }
    }

    #[test]
    fn order_draft_gates_on_role_ticket_and_agreement_match() {
        let source = order_source_sample();
        let people = vec![Person {
            id: "tech1".to_owned(),
            name: "Tech One".to_owned(),
        }];
        assert!(order_create_open(&source));
        assert!(order_draft_ok(
            &source, &people, "ticket1", "agr1", "", "tech1", "Compressor fault", "Plant 2", ""
        ));
        assert!(order_draft_ok(
            &source,
            &people,
            "ticket1",
            "agr1",
            "asset1",
            "tech1",
            "Compressor fault",
            "Plant 2",
            "2024-03-01T09:00:00"
        ));
        assert!(!order_draft_ok(
            &source,
            &people,
            "ticket1",
            "agr-other-customer",
            "",
            "tech1",
            "Compressor fault",
            "Plant 2",
            ""
        ));
        assert!(!order_draft_ok(
            &source,
            &people,
            "ticket1",
            "agr-other-branch",
            "",
            "tech1",
            "Compressor fault",
            "Plant 2",
            ""
        ));
        assert!(!order_draft_ok(
            &source,
            &people,
            "ticket1",
            "agr-no-dept",
            "",
            "tech1",
            "Compressor fault",
            "Plant 2",
            ""
        ));
        assert!(!order_draft_ok(
            &source,
            &people,
            "ticket-missing",
            "agr1",
            "",
            "tech1",
            "Compressor fault",
            "Plant 2",
            ""
        ));
        assert!(!order_draft_ok(
            &source,
            &people,
            "ticket1",
            "agr1",
            "",
            "tech-other",
            "Compressor fault",
            "Plant 2",
            ""
        ));
        assert!(!order_draft_ok(
            &source,
            &people,
            "ticket1",
            "agr1",
            "asset-other-branch",
            "tech1",
            "Compressor fault",
            "Plant 2",
            ""
        ));
        assert!(!order_draft_ok(
            &source, &people, "ticket1", "agr1", "", "tech1", "no", "Plant 2", ""
        ));
        assert!(!order_draft_ok(
            &source, &people, "ticket1", "agr1", "", "tech1", "Compressor fault", "no", ""
        ));
        assert!(!order_draft_ok(
            &source,
            &people,
            "ticket1",
            "agr1",
            "",
            "tech1",
            "Compressor fault",
            "Plant 2",
            "not-a-date"
        ));

        let mut denied = order_source_sample();
        denied.can_create_order = false;
        assert!(!order_create_open(&denied));
        assert!(!order_draft_ok(
            &denied, &people, "ticket1", "agr1", "", "tech1", "Compressor fault", "Plant 2", ""
        ));

        let mut no_assets = order_source_sample();
        no_assets.can_use_asset_references = false;
        assert!(!order_draft_ok(
            &no_assets,
            &people,
            "ticket1",
            "agr1",
            "asset1",
            "tech1",
            "Compressor fault",
            "Plant 2",
            ""
        ));
        assert!(order_draft_ok(
            &no_assets, &people, "ticket1", "agr1", "", "tech1", "Compressor fault", "Plant 2", ""
        ));
    }

    #[test]
    fn order_agreements_and_asset_resolution_match_ticket() {
        let source = order_source_sample();
        let ticket = &source.tickets[0];
        let eligible = order_agreements_for(&source, ticket);
        assert_eq!(eligible.len(), 1);
        assert_eq!(eligible[0].id, "agr1");
        let assets = order_assets_for(&source, ticket);
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0].id, "asset1");

        let mut covered = order_agreement("agr-covered", "party1", "br1", Some("dept1"));
        covered.asset_id = Some("asset-covered".to_owned());
        covered.asset_code = Some("CMP-9".to_owned());
        assert_eq!(
            order_asset_of(&source, &covered, ""),
            Some("asset-covered".to_owned())
        );
        assert_eq!(
            order_asset_of(&source, &covered, "asset1"),
            Some("asset-covered".to_owned())
        );

        let plain = order_agreement("agr1", "party1", "br1", Some("dept1"));
        assert_eq!(order_asset_of(&source, &plain, ""), None);
        assert_eq!(
            order_asset_of(&source, &plain, " asset1 "),
            Some("asset1".to_owned())
        );
        let mut no_refs = order_source_sample();
        no_refs.can_use_asset_references = false;
        assert_eq!(order_asset_of(&no_refs, &plain, "asset1"), None);

        let mut draft_source = order_source_sample();
        draft_source.agreements[0].asset_id = Some("asset-covered".to_owned());
        let people = vec![Person {
            id: "tech1".to_owned(),
            name: "Tech One".to_owned(),
        }];
        assert!(order_draft_ok(
            &draft_source,
            &people,
            "ticket1",
            "agr1",
            "",
            "tech1",
            "Compressor fault",
            "Plant 2",
            ""
        ));
        assert!(!order_draft_ok(
            &draft_source,
            &people,
            "ticket1",
            "agr1",
            "asset1",
            "tech1",
            "Compressor fault",
            "Plant 2",
            ""
        ));
    }

    #[test]
    fn executive_breakdowns_match_server_gates() {
        assert_eq!(
            ExecutiveMetric::Open.breakdowns(),
            vec![
                ExecutiveBreakdown::Default,
                ExecutiveBreakdown::Status,
                ExecutiveBreakdown::Branch,
                ExecutiveBreakdown::Department,
            ]
        );
        assert_eq!(
            ExecutiveMetric::Billing.breakdowns(),
            vec![
                ExecutiveBreakdown::Default,
                ExecutiveBreakdown::Month,
                ExecutiveBreakdown::Branch,
                ExecutiveBreakdown::Department,
            ]
        );
        assert_eq!(
            ExecutiveMetric::Completion.breakdowns(),
            ExecutiveBreakdown::ALL.to_vec()
        );
        assert_eq!(
            executive_metric_of("field-visit-completion"),
            Some(ExecutiveMetric::Completion)
        );
        assert_eq!(executive_metric_of("nope"), None);
        assert_eq!(
            executive_breakdown_of("technician"),
            Some(ExecutiveBreakdown::Technician)
        );
        assert_eq!(executive_breakdown_of("nope"), None);
    }

    #[test]
    fn executive_day_millis_parses_strict_dates() {
        assert_eq!(executive_day_millis("2026-01-01"), Some(1_767_225_600_000));
        assert_eq!(executive_day_millis("2024-02-29"), Some(1_709_164_800_000));
        assert_eq!(executive_day_millis(" 2026-01-01 "), Some(1_767_225_600_000));
        assert_eq!(executive_day_millis("2023-02-29"), None);
        assert_eq!(executive_day_millis("2026-13-01"), None);
        assert_eq!(executive_day_millis("2026-00-10"), None);
        assert_eq!(executive_day_millis("2026-01-00"), None);
        assert_eq!(executive_day_millis("2026/01/01"), None);
        assert_eq!(executive_day_millis("2026-1-01"), None);
        assert_eq!(executive_day_millis("2026-01-01T00:00:00"), None);
        assert_eq!(executive_day_millis(""), None);
    }

    #[test]
    fn executive_query_of_gates_metric_combinations() {
        let open = executive_query_of(
            ExecutiveMetric::Open,
            ExecutiveBreakdown::Status,
            "2026-01-01",
            "2026-01-31",
            "",
        )
        .expect("open by status");
        assert_eq!(open.from_at, 1_767_225_600_000);
        assert_eq!(open.to_at, 1_767_225_600_000 + 30 * 86_400_000);
        assert!(executive_query_of(
            ExecutiveMetric::Open,
            ExecutiveBreakdown::Status,
            "2026-01-01",
            "2026-01-31",
            "scheduled",
        )
        .is_none());
        assert!(executive_query_of(
            ExecutiveMetric::Billing,
            ExecutiveBreakdown::Status,
            "2026-01-01",
            "2026-01-31",
            "",
        )
        .is_none());
        let completion = executive_query_of(
            ExecutiveMetric::Completion,
            ExecutiveBreakdown::Technician,
            "2026-01-01",
            "2026-01-31",
            " scheduled ",
        )
        .expect("completion search");
        assert_eq!(completion.search, "scheduled");
        assert!(executive_query_of(
            ExecutiveMetric::Open,
            ExecutiveBreakdown::Default,
            "2026-02-01",
            "2026-01-01",
            "",
        )
        .is_none());
        assert!(executive_query_of(
            ExecutiveMetric::Open,
            ExecutiveBreakdown::Default,
            "not-a-date",
            "2026-01-01",
            "",
        )
        .is_none());
    }

    #[test]
    fn executive_rows_render_report_facts() {
        let counted = executive_row(&ExecutiveRow {
            label: "open".to_owned(),
            value: Some("2".to_owned()),
            numerator: None,
            denominator: None,
        });
        assert_eq!(counted.title, "open");
        assert_eq!(counted.sub, "2");
        let completion = executive_row(&ExecutiveRow {
            label: "Field visits".to_owned(),
            value: None,
            numerator: Some("3".to_owned()),
            denominator: Some("10".to_owned()),
        });
        assert_eq!(completion.sub, "3 of 10 completed");
        let source = executive_source_row(&ExecutiveSource {
            label: "open".to_owned(),
            id: "job1".to_owned(),
            status: "open".to_owned(),
            version: 4,
        });
        assert_eq!(source.title, "job1");
        assert_eq!(source.sub, "open · open");
        assert_eq!(source.tag, "4");
        let evidence = executive_evidence_row(&ExecutiveEvidenceRow {
            id: "job9".to_owned(),
            status: "completed".to_owned(),
            scheduled_at: Some(1_767_225_600_000),
            visit_completed_at: None,
            version: 7,
        });
        assert_eq!(evidence.title, "job9");
        assert!(evidence.sub.contains("completed"));
        assert!(evidence.sub.contains("2026-01-01T00:00:00"));
        assert_eq!(evidence.tag, "7");
    }

    #[test]
    fn executive_next_cursor_pages_past_the_limit() {
        let row = |id: &str, at: Option<i64>| ExecutiveEvidenceRow {
            id: id.to_owned(),
            status: "scheduled".to_owned(),
            scheduled_at: at,
            visit_completed_at: None,
            version: 1,
        };
        let page = vec![row("job1", Some(300)), row("job2", Some(200)), row("job3", Some(100))];
        assert_eq!(executive_next_cursor(&page, 3), None);
        assert_eq!(executive_next_cursor(&page, 5), None);
        assert_eq!(executive_next_cursor(&page, 0), None);
        assert_eq!(
            executive_next_cursor(&page, 2),
            Some((200, "job2".to_owned()))
        );
        let unscheduled = vec![row("job1", Some(300)), row("job2", None), row("job3", Some(100))];
        assert_eq!(executive_next_cursor(&unscheduled, 2), None);
    }

    #[test]
    fn executive_evidence_query_of_gates_server_bounds() {
        let query = executive_evidence_query_of("2026-01-01", "2026-01-31", "THB", " scheduled ")
            .expect("valid evidence query");
        assert_eq!(query.search, "scheduled");
        assert_eq!(query.limit, 25);
        assert_eq!(query.cursor, None);
        assert!(executive_evidence_query_of("2026-01-01", "2026-01-31", "thb", "").is_none());
        assert!(executive_evidence_query_of("2026-01-01", "2026-01-31", "THBX", "").is_none());
        assert!(executive_evidence_query_of("2026-02-29", "2026-03-01", "THB", "").is_none());
        assert!(executive_evidence_query_of("2026-01-01", "2027-02-01", "THB", "").is_none());
        assert!(executive_evidence_query_of("2026-01-31", "2026-01-01", "THB", "").is_none());
        assert!(executive_evidence_query_of("", "2026-01-31", "THB", "").is_none());
        assert!(executive_evidence_open_ok(" job1 "));
        assert!(!executive_evidence_open_ok(""));
        assert!(!executive_evidence_open_ok("   "));
        assert!(!executive_evidence_open_ok("job\t1"));
        assert!(!executive_evidence_open_ok(&"x".repeat(201)));
    }

    #[test]
    fn executive_evidence_open_want_clears_cursor_and_gates_id() {
        let mut query = executive_evidence_query_of("2026-01-01", "2026-01-31", "THB", "")
            .expect("valid evidence query");
        query.cursor = Some("page-2".to_owned());
        let (opened, id) = executive_evidence_open_want(&query, " job9 ").expect("open want");
        assert_eq!(id, "job9");
        assert_eq!(opened.cursor, None);
        assert_eq!(opened.from, "2026-01-01");
        assert_eq!(query.cursor.as_deref(), Some("page-2"));
        assert!(executive_evidence_open_want(&query, "").is_none());
        assert!(executive_evidence_open_want(&query, "  ").is_none());
        assert!(executive_evidence_open_want(&query, "job\t9").is_none());
        assert!(executive_evidence_open_want(&query, &"x".repeat(201)).is_none());
    }

    #[test]
    fn executive_evidence_drafts_hold_key_per_intent() {
        let query = executive_evidence_query_of("2026-01-01", "2026-01-31", "THB", "")
            .expect("valid evidence query");
        let search = executive_evidence_search_draft(
            query.clone(),
            None,
            Some("search-key-1".to_owned()),
        )
        .expect("search draft");
        assert_eq!(search.key, "search-key-1");
        let replay = executive_evidence_search_draft(query.clone(), Some(&search), None)
            .expect("search replay reuses held key");
        assert_eq!(replay, search);
        let mut changed = query.clone();
        changed.search = "pump".to_owned();
        assert!(executive_evidence_search_draft(changed.clone(), Some(&search), None).is_none());
        let researched = executive_evidence_search_draft(
            changed,
            Some(&search),
            Some("search-key-2".to_owned()),
        )
        .expect("changed query mints fresh key");
        assert_eq!(researched.key, "search-key-2");
        assert!(executive_evidence_search_draft(query.clone(), None, None).is_none());
        assert!(
            executive_evidence_search_draft(query.clone(), None, Some("  ".to_owned())).is_none()
        );
        let opened = executive_evidence_open_draft(&query, " job9 ", None, Some("open-key-1".to_owned()))
            .expect("open draft");
        assert_eq!(opened.id, "job9");
        assert_eq!(opened.query.cursor, None);
        let replay = executive_evidence_open_draft(&query, "job9", Some(&opened), None)
            .expect("open replay reuses held key");
        assert_eq!(replay, opened);
        let other = executive_evidence_open_draft(
            &query,
            "job10",
            Some(&opened),
            Some("open-key-2".to_owned()),
        )
        .expect("changed record mints fresh key");
        assert_eq!(other.key, "open-key-2");
        assert!(executive_evidence_open_draft(&query, "job10", Some(&opened), None).is_none());
        assert!(executive_evidence_open_draft(&query, "  ", None, Some("open-key-3".to_owned())).is_none());
    }

    #[test]
    fn executive_evidence_rows_render_evidence_facts() {
        let item = executive_evidence_item_row(&ExecutiveEvidenceItem {
            id: "job9".to_owned(),
            label: "job9".to_owned(),
            summary: "completed · 2026-01-01T00:00:00.000 UTC".to_owned(),
            status: "completed".to_owned(),
            version: 7,
            href: "/field-service/job9".to_owned(),
        });
        assert_eq!(item.title, "job9");
        assert!(item.sub.contains("completed"));
        assert_eq!(item.tag, "7");
        let record = executive_evidence_record_row(&ExecutiveEvidenceRecord {
            id: "job9".to_owned(),
            status: "completed".to_owned(),
            scheduled_at: 1_767_225_600_000,
            visit_completed_at: Some(1_767_312_000_000),
            version: 7,
            href: "/field-service/job9".to_owned(),
        });
        assert_eq!(record.title, "job9");
        assert!(record.sub.contains("completed"));
        assert!(record.sub.contains("2026-01-01T00:00:00"));
        assert_eq!(record.tag, "7");
    }

    fn prereq_sample() -> PartsPrerequisites {
        PartsPrerequisites {
            company_id: "co1".to_owned(),
            available: true,
            configured: Some(false),
            context_key: Some(
                "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_owned(),
            ),
            can_create_chart: true,
            can_create_account: true,
            can_create_period: true,
            can_confirm_rate: true,
            charts: vec![crate::port::PartsChart {
                id: "chart-1".to_owned(),
                name: "Main Chart".to_owned(),
                base_currency: "THB".to_owned(),
            }],
            accounts: vec![PartsAccount {
                id: "acct-1".to_owned(),
                chart_id: "chart-1".to_owned(),
                code: "1100".to_owned(),
                name: "Receivables".to_owned(),
                category: "asset".to_owned(),
                currency: "THB".to_owned(),
                control_kind: "receivable".to_owned(),
            }],
            periods: vec![PrereqPeriod {
                id: "period-1".to_owned(),
                name: "2026-01".to_owned(),
                start_date: "2026-01-01".to_owned(),
                end_date: "2026-01-31".to_owned(),
                state: "open".to_owned(),
                version: 0,
            }],
            rates: vec![PrereqRate {
                id: "fx-1".to_owned(),
                currency: "THB".to_owned(),
                effective_date: "2026-01-01".to_owned(),
                currency_per_usd: "35.5".to_owned(),
                confirmed_at: 1_700_000_000_000,
            }],
            unavailable_reason: None,
        }
    }

    #[test]
    fn prereq_open_gates_follow_server_flags() {
        let prereqs = prereq_sample();
        assert!(prereq_chart_open(&prereqs));
        assert!(prereq_account_open(&prereqs));
        assert!(prereq_period_open(&prereqs));
        assert!(prereq_rate_open(&prereqs));
        let mut denied = prereq_sample();
        denied.available = false;
        denied.context_key = None;
        denied.can_create_chart = false;
        denied.can_create_account = false;
        denied.can_create_period = false;
        denied.can_confirm_rate = false;
        denied.unavailable_reason = Some("authority-required".to_owned());
        assert!(!prereq_chart_open(&denied));
        assert!(!prereq_account_open(&denied));
        assert!(!prereq_period_open(&denied));
        assert!(!prereq_rate_open(&denied));
        let mut rated_only = prereq_sample();
        rated_only.can_create_chart = false;
        rated_only.can_create_account = false;
        rated_only.can_create_period = false;
        assert!(!prereq_chart_open(&rated_only));
        assert!(prereq_rate_open(&rated_only));
    }

    #[test]
    fn settings_read_only_when_every_panel_closed() {
        let mut prereqs = prereq_sample();
        prereqs.available = false;
        prereqs.can_create_chart = false;
        prereqs.can_create_account = false;
        prereqs.can_create_period = false;
        prereqs.can_confirm_rate = false;
        let mut setup = PartsSetup {
            company_id: "co1".to_owned(),
            available: false,
            schema_available: false,
            configured: Some(true),
            source_ready: true,
            version: Some(1),
            can_configure: false,
            can_confirm_existing: false,
            context_key: None,
            configuration: None,
            charts: Vec::new(),
            accounts: Vec::new(),
            expected_sales_defaults: None,
            approved_sales_defaults: None,
            unavailable_reason: Some("authority-required".to_owned()),
        };
        let mut ws = count_workspace();
        ws.available = false;
        assert!(settings_read_only(&prereqs, &setup, &ws));
        prereqs.available = true;
        prereqs.can_confirm_rate = true;
        assert!(!settings_read_only(&prereqs, &setup, &ws));
        prereqs.available = false;
        prereqs.can_confirm_rate = false;
        setup.available = true;
        setup.can_configure = true;
        setup.configured = Some(false);
        setup.context_key = Some("ctx-1".to_owned());
        assert!(!settings_read_only(&prereqs, &setup, &ws));
        setup.available = false;
        ws.available = true;
        assert!(!settings_read_only(&prereqs, &setup, &ws));
    }

    #[test]
    fn settings_notices_surface_denied_reasons() {
        assert_eq!(
            prereq_unavailable_text(Some("authority-required")),
            "Finance references require current Company Finance authority; rate confirmation uses its original approver. Stock roles continue without reading Finance references."
        );
        assert_eq!(
            prereq_unavailable_text(Some("purchase-required")),
            parts_unavailable_text(Some("purchase-required"))
        );
        let mut ws = count_workspace();
        assert_eq!(
            initial_notice_text(&ws),
            Some(initial_unavailable_text(Some("selection-required")))
        );
        ws.unavailable_reason = Some("schema-required".to_owned());
        assert!(initial_notice_text(&ws).is_some());
        ws.unavailable_reason = Some("stock-authority-required".to_owned());
        assert_eq!(initial_notice_text(&ws), None);
        ws.unavailable_reason = None;
        assert_eq!(initial_notice_text(&ws), None);
        let mut setup = PartsSetup {
            company_id: "co1".to_owned(),
            available: true,
            schema_available: true,
            configured: Some(true),
            source_ready: false,
            version: Some(1),
            can_configure: false,
            can_confirm_existing: false,
            context_key: None,
            configuration: None,
            charts: Vec::new(),
            accounts: Vec::new(),
            expected_sales_defaults: None,
            approved_sales_defaults: None,
            unavailable_reason: Some("sales-defaults-required".to_owned()),
        };
        assert!(parts_existing_pending(&setup));
        setup.source_ready = true;
        assert!(!parts_existing_pending(&setup));
        setup.configured = Some(false);
        setup.source_ready = false;
        assert!(!parts_existing_pending(&setup));
    }

    #[test]
    fn prereq_draft_rules_mirror_server_validation() {
        let prereqs = prereq_sample();
        assert!(prereq_chart_ok("Main Chart", "thb", ""));
        assert!(prereq_chart_ok("Main Chart", "THB", "GAAP"));
        assert!(!prereq_chart_ok("", "THB", ""));
        assert!(!prereq_chart_ok("Main Chart", "TH", ""));
        assert!(!prereq_chart_ok("Main Chart", "T1B", ""));
        assert!(!prereq_chart_ok("Main Chart", "THB", &"x".repeat(41)));
        assert!(prereq_account_ok(
            &prereqs, "chart-1", "1100", "Receivables", "asset", "", "", "receivable"
        ));
        assert!(prereq_account_ok(
            &prereqs, "chart-1", "1100", "Receivables", "asset", "acct-0", "usd", "none"
        ));
        assert!(!prereq_account_ok(
            &prereqs, "chart-x", "1100", "Receivables", "asset", "", "", "none"
        ));
        assert!(!prereq_account_ok(
            &prereqs, "chart-1", "", "Receivables", "asset", "", "", "none"
        ));
        assert!(!prereq_account_ok(
            &prereqs, "chart-1", "1100", "Receivables", "bogus", "", "", "none"
        ));
        assert!(!prereq_account_ok(
            &prereqs, "chart-1", "1100", "Receivables", "asset", "", "", "bogus"
        ));
        assert!(!prereq_account_ok(
            &prereqs, "chart-1", "1100", "Receivables", "", "", "", "none"
        ));
        assert!(!prereq_account_ok(
            &prereqs, "chart-1", "1100", "Receivables", "asset", "", "", ""
        ));
        assert!(prereq_period_ok("2026-01", "2026-01-01", "2026-01-31"));
        assert!(!prereq_period_ok("2026-01", "2026-02-01", "2026-01-01"));
        assert!(!prereq_period_ok("2026-02", "2023-02-29", "2023-03-01"));
        assert!(prereq_rate_ok("THB", "2026-01-01", "35.5", ""));
        assert!(prereq_rate_ok("THB", "2026-01-01", "0.0000001", "note"));
        assert!(!prereq_rate_ok("USD", "2026-01-01", "1", ""));
        assert!(!prereq_rate_ok("thb", "2026-01-01", "35", ""));
        assert!(!prereq_rate_ok("THB", "2026-01-01", "0", ""));
        assert!(!prereq_rate_ok("THB", "2026-13-01", "35", ""));
    }

    #[test]
    fn prereq_account_control_flag_derives_from_kind() {
        assert!(prereq_account_is_control("receivable"));
        assert!(prereq_account_is_control("payable"));
        assert!(prereq_account_is_control("bank"));
        assert!(!prereq_account_is_control("none"));
        assert!(!prereq_account_is_control(" none "));
    }

    #[test]
    fn prereq_rows_and_replay_held_follow_context() {
        let prereqs = prereq_sample();
        let chart = prereq_chart_row(&prereqs.charts[0]);
        assert_eq!(chart.title, "Main Chart");
        assert_eq!(chart.sub, "THB");
        let account = prereq_account_row(&prereqs.accounts[0]);
        assert!(account.sub.contains("1100"));
        assert!(account.sub.contains("receivable"));
        assert_eq!(account.tag, "chart-1");
        let period = prereq_period_row(&prereqs.periods[0]);
        assert!(period.sub.contains("2026-01-01"));
        assert_eq!(period.tag, "open · v0");
        let rate = prereq_rate_row(&prereqs.rates[0]);
        assert_eq!(rate.title, "THB");
        assert!(rate.sub.contains("35.5 per USD"));
        let err = ServiceError::Unavailable("down".to_owned());
        let chart_draft = PrereqChartDraft {
            context_key: "ctx-1".to_owned(),
            name: "Main Chart".to_owned(),
            base_currency: "THB".to_owned(),
            accounting_basis: None,
            key: "k1".to_owned(),
        };
        assert!(prereq_chart_replay_held(Some(&chart_draft), "ctx-1", Some(&err)));
        assert!(!prereq_chart_replay_held(Some(&chart_draft), "ctx-2", Some(&err)));
        assert!(!prereq_chart_replay_held(
            Some(&chart_draft),
            "ctx-1",
            Some(&ServiceError::Forbidden)
        ));
        let account_draft = PrereqAccountDraft {
            context_key: "ctx-1".to_owned(),
            chart_id: "chart-1".to_owned(),
            code: "1100".to_owned(),
            name: "Receivables".to_owned(),
            category: "asset".to_owned(),
            parent_id: None,
            currency: None,
            is_control: false,
            control_kind: "none".to_owned(),
            key: "k2".to_owned(),
        };
        assert!(prereq_account_replay_held(
            Some(&account_draft),
            "ctx-1",
            Some(&err)
        ));
        let period_draft = PrereqPeriodDraft {
            context_key: "ctx-1".to_owned(),
            name: "2026-01".to_owned(),
            start_date: "2026-01-01".to_owned(),
            end_date: "2026-01-31".to_owned(),
            key: "k3".to_owned(),
        };
        assert!(prereq_period_replay_held(
            Some(&period_draft),
            "ctx-1",
            Some(&err)
        ));
        let rate_draft = PrereqRateDraft {
            context_key: "ctx-1".to_owned(),
            currency: "THB".to_owned(),
            effective_date: "2026-01-01".to_owned(),
            currency_per_usd: "35.5".to_owned(),
            note: None,
            key: "k4".to_owned(),
        };
        assert!(!prereq_rate_replay_held(None, "ctx-1", Some(&err)));
        assert!(prereq_rate_replay_held(
            Some(&rate_draft),
            "ctx-1",
            Some(&err)
        ));
    }

    #[test]
    fn prereq_replay_locks_block_duplicates_and_stale_chart_selection() {
        let prereqs = prereq_sample();
        let err = ServiceError::Unavailable("down".to_owned());
        let chart_want = PrereqWant::Chart(PrereqChartDraft {
            context_key: "ctx-1".to_owned(),
            name: "Main Chart".to_owned(),
            base_currency: "THB".to_owned(),
            accounting_basis: None,
            key: "k1".to_owned(),
        });
        assert_eq!(
            prereq_replay_locks(Some(&chart_want), "ctx-1", Some(&err), &prereqs.charts),
            [true, false, false, false]
        );
        assert_eq!(
            prereq_replay_locks(Some(&chart_want), "ctx-2", Some(&err), &prereqs.charts),
            [false; 4]
        );
        assert_eq!(
            prereq_replay_locks(
                Some(&chart_want),
                "ctx-1",
                Some(&ServiceError::Forbidden),
                &prereqs.charts
            ),
            [false; 4]
        );
        let account_want = PrereqWant::Account(PrereqAccountDraft {
            context_key: "ctx-1".to_owned(),
            chart_id: "chart-1".to_owned(),
            code: "1100".to_owned(),
            name: "Receivables".to_owned(),
            category: "asset".to_owned(),
            parent_id: None,
            currency: None,
            is_control: false,
            control_kind: "none".to_owned(),
            key: "k2".to_owned(),
        });
        assert_eq!(
            prereq_replay_locks(Some(&account_want), "ctx-1", Some(&err), &prereqs.charts),
            [false, true, false, false]
        );
        assert_eq!(
            prereq_replay_locks(Some(&account_want), "ctx-1", Some(&err), &[]),
            [false; 4]
        );
        assert_eq!(
            prereq_replay_locks(None, "ctx-1", Some(&err), &prereqs.charts),
            [false; 4]
        );
    }

    fn visit_link(link_state: &str, source_state: Option<&str>) -> VisitLink {
        VisitLink {
            id: "link-1".to_owned(),
            source_id: Some("src-1".to_owned()),
            filename: "site.jpg".to_owned(),
            media_type: "image/jpeg".to_owned(),
            bytes: Some(12),
            source_state: source_state.map(str::to_owned),
            link_state: link_state.to_owned(),
            caption: None,
            preview_available: true,
            created_at: 1_700_000_000_000,
            expires_at: 1_700_001_000_000,
            bound_at: None,
        }
    }

    fn visit_set(id: &str, state: &str, version: i64, links: Vec<VisitLink>) -> VisitSet {
        VisitSet {
            id: id.to_owned(),
            target_id: "job1".to_owned(),
            purpose_key: "site_photo".to_owned(),
            expected_target_version: version,
            required_count: 0,
            max_files: 10,
            state: state.to_owned(),
            links,
        }
    }

    #[test]
    fn visit_purpose_wire_labels_and_pdf_rules() {
        for purpose in VisitPurpose::ALL {
            assert_eq!(visit_purpose_of(purpose.wire()), Some(purpose));
            assert!(!purpose.label().is_empty());
            assert!(!purpose.description().is_empty());
        }
        assert_eq!(visit_purpose_of("unknown"), None);
        assert!(!VisitPurpose::SitePhoto.allows_pdf());
        assert!(VisitPurpose::ExceptionEvidence.allows_pdf());
    }

    #[test]
    fn visit_current_set_prefers_draft_at_version_and_history_is_bound() {
        let page = VisitFilesPage {
            available: true,
            items: vec![
                visit_set("set-old", "bound", 2, vec![visit_link("bound", Some("available"))]),
                visit_set("set-draft", "draft", 3, vec![]),
                visit_set("set-bound3", "bound", 3, vec![visit_link("bound", Some("available"))]),
            ],
        };
        assert_eq!(
            visit_current_set(&page, 3).map(|set| set.id),
            Some("set-draft".to_owned())
        );
        let history = visit_history_sets(&page, 3);
        assert_eq!(
            history.iter().map(|set| set.id.as_str()).collect::<Vec<_>>(),
            vec!["set-old", "set-bound3"]
        );
        let bound_only = VisitFilesPage {
            available: true,
            items: vec![visit_set("set-b", "bound", 3, vec![])],
        };
        assert_eq!(
            visit_current_set(&bound_only, 3).map(|set| set.id),
            Some("set-b".to_owned())
        );
        assert_eq!(visit_current_set(&bound_only, 9), None);
    }

    #[test]
    fn visit_bind_open_requires_ready_draft_links() {
        let ready = VisitFilesPage {
            available: true,
            items: vec![visit_set(
                "set-1",
                "draft",
                3,
                vec![visit_link("draft", Some("available"))],
            )],
        };
        assert!(visit_bind_open(&ready, 3));
        assert!(!visit_bind_open(&ready, 4));
        let scanning = VisitFilesPage {
            available: true,
            items: vec![visit_set(
                "set-1",
                "draft",
                3,
                vec![visit_link("draft", Some("scanning"))],
            )],
        };
        assert!(!visit_bind_open(&scanning, 3));
        let bound = VisitFilesPage {
            available: true,
            items: vec![visit_set(
                "set-1",
                "bound",
                3,
                vec![visit_link("bound", Some("available"))],
            )],
        };
        assert!(!visit_bind_open(&bound, 3));
        let mut required = ready.clone();
        required.items[0].required_count = 2;
        assert!(!visit_bind_open(&required, 3));
    }

    #[test]
    fn visit_add_caption_and_withdraw_gates_match_server() {
        assert!(visit_add_open(true, "in_visit"));
        assert!(visit_add_open(true, "open"));
        assert!(!visit_add_open(true, "billed"));
        assert!(!visit_add_open(true, "cancelled"));
        assert!(!visit_add_open(false, "in_visit"));
        assert!(visit_caption_ok(""));
        assert!(visit_caption_ok(&"a".repeat(1000)));
        assert!(!visit_caption_ok(&"a".repeat(1001)));
        assert!(!visit_withdraw_ok("ab"));
        assert!(visit_withdraw_ok("  abc  "));
        assert!(!visit_withdraw_ok(&"a".repeat(3001)));
    }

    #[test]
    fn visit_link_row_and_size_text() {
        let link = visit_link("draft", Some("available"));
        assert_eq!(visit_link_state_text(&link), "Available");
        let row = visit_link_row(&link);
        assert_eq!(row.title, "site.jpg");
        assert_eq!(row.tag, "draft");
        assert!(row.sub.contains("image/jpeg"));
        assert!(row.sub.contains("12 B"));
        assert_eq!(visit_link_state_text(&visit_link("bound", Some("available"))), "Bound");
        assert_eq!(visit_link_state_text(&visit_link("draft", Some("scanning"))), "scanning");
        assert_eq!(visit_size_text(None), "—");
        assert_eq!(visit_size_text(Some(512)), "512 B");
        assert_eq!(visit_size_text(Some(2048)), "2 KB");
        assert_eq!(visit_size_text(Some(2 * 1024 * 1024)), "2.0 MB");
    }

    #[test]
    fn visit_file_download_gate_covers_ready_states() {
        assert!(visit_file_download_ok(&visit_link("draft", Some("available"))));
        assert!(visit_file_download_ok(&visit_link("bound", Some("available"))));
        assert!(!visit_file_download_ok(&visit_link("draft", Some("scanning"))));
        assert!(!visit_file_download_ok(&visit_link("draft", Some("quarantined"))));
        assert!(!visit_file_download_ok(&visit_link("withdrawn", Some("available"))));
        assert!(!visit_file_download_ok(&visit_link("expired", Some("available"))));
        assert!(!visit_file_download_ok(&visit_link("draft", None)));
        let mut blank = visit_link("draft", Some("available"));
        blank.id = "  ".to_owned();
        assert!(!visit_file_download_ok(&blank));
        let mut missing = visit_link("bound", Some("available"));
        missing.bytes = None;
        assert!(!visit_file_download_ok(&missing));
        missing.bytes = Some(12);
        missing.source_id = None;
        assert!(!visit_file_download_ok(&missing));
        let source = include_str!("screens.rs");
        assert!(source.contains("port.visit_file_href(&link.id, false)"));
    }

    #[test]
    fn visit_replay_held_only_for_retryable_same_action() {
        let err = ServiceError::Unavailable("saved but unconfirmed".to_owned());
        let file = UploadFile::new("site.jpg".to_owned(), "image/jpeg".to_owned(), b"bytes".to_vec())
            .expect("visit file");
        let add = VisitAddDraft {
            job_id: "job1".to_owned(),
            purpose: VisitPurpose::SitePhoto,
            expected_version: 3,
            file,
            caption: None,
            key: "k1".to_owned(),
        };
        assert!(visit_add_replay_held(Some(&add), "job1", VisitPurpose::SitePhoto, Some(&err)));
        assert!(!visit_add_replay_held(
            Some(&add),
            "job1",
            VisitPurpose::TechnicianReport,
            Some(&err)
        ));
        assert!(!visit_add_replay_held(
            Some(&add),
            "job1",
            VisitPurpose::SitePhoto,
            Some(&ServiceError::Forbidden)
        ));
        let bind = VisitBindDraft {
            job_id: "job1".to_owned(),
            purpose: VisitPurpose::SitePhoto,
            expected_version: 3,
            set_id: "set-1".to_owned(),
            key: "k2".to_owned(),
        };
        assert!(visit_bind_replay_held(Some(&bind), "set-1", Some(&err)));
        assert!(!visit_bind_replay_held(Some(&bind), "set-2", Some(&err)));
        let withdraw = VisitWithdrawDraft {
            job_id: "job1".to_owned(),
            purpose: VisitPurpose::SitePhoto,
            expected_version: 3,
            link_id: "link-1".to_owned(),
            reason: "Wrong site photo".to_owned(),
            key: "k3".to_owned(),
        };
        assert!(visit_withdraw_replay_held(Some(&withdraw), "link-1", Some(&err)));
        assert!(!visit_withdraw_replay_held(None, "link-1", Some(&err)));
    }

    #[test]
    fn visit_purpose_change_blocked_while_any_file_write_awaits_confirmation() {
        let err = ServiceError::Unavailable(
            "Saved, but the visit files could not be re-read. Refresh the job.".to_owned(),
        );
        let file = UploadFile::new("site.jpg".to_owned(), "image/jpeg".to_owned(), b"bytes".to_vec())
            .expect("visit file");
        let add = VisitAddDraft {
            job_id: "job1".to_owned(),
            purpose: VisitPurpose::SitePhoto,
            expected_version: 3,
            file,
            caption: None,
            key: "k1".to_owned(),
        };
        let locked_add =
            visit_add_replay_held(Some(&add), "job1", VisitPurpose::SitePhoto, Some(&err));
        assert!(locked_add);
        assert!(visit_purpose_change_locked(
            locked_add, false, false, false, false, false
        ));
        assert!(visit_purpose_change_locked(
            false, true, false, false, false, false
        ));
        assert!(visit_purpose_change_locked(
            false, false, true, false, false, false
        ));
        assert!(visit_purpose_change_locked(
            false, false, false, true, false, false
        ));
        assert!(visit_purpose_change_locked(
            false, false, false, false, true, false
        ));
        assert!(visit_purpose_change_locked(
            false, false, false, false, false, true
        ));
        assert!(!visit_purpose_change_locked(
            false, false, false, false, false, false
        ));
        let rejected_add = visit_add_replay_held(
            Some(&add),
            "job1",
            VisitPurpose::SitePhoto,
            Some(&ServiceError::Forbidden),
        );
        assert!(!rejected_add);
        assert!(!visit_purpose_change_locked(
            rejected_add, false, false, false, false, false
        ));
        let source = include_str!("screens.rs");
        assert_eq!(
            source.matches(concat!("disabled: purpose_", "locked,")).count(),
            7
        );
        assert_eq!(
            source.matches(concat!("if purpose_", "locked {")).count(),
            3
        );
        assert_eq!(
            source
                .matches(concat!(
                    "disabled: saving_withdraw || locked_",
                    "withdraw,"
                ))
                .count(),
            3
        );
        assert!(source.contains(
            "    let purpose_locked = visit_purpose_change_locked(\n        locked_add,\n        locked_bind,\n        locked_withdraw,\n        saving_add,\n        saving_bind,\n        saving_withdraw,\n    );"
        ));
    }

    use crate::port::{CollabPage, Fut};
    use dioxus::prelude::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Denied(Arc<AtomicUsize>);

    impl Denied {
        fn hit(&self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    impl ServicePort for Denied {
        fn list_jobs<'a>(&'a self) -> Fut<'a, JobPage> {
            self.hit();
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_job<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Job>> {
            self.hit();
            Box::pin(async move { Err(denied_err()) })
        }

        fn list_exceptions<'a>(&'a self) -> Fut<'a, ExceptionPage> {
            self.hit();
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_exception<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Exception>> {
            self.hit();
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_job_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<JobDetail>> {
            self.hit();
            Box::pin(async move { Err(denied_err()) })
        }

        fn dispatch_roster<'a>(&'a self) -> Fut<'a, DispatchRoster> {
            self.hit();
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_exception_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> Fut<'a, Option<ExceptionDetail>> {
            self.hit();
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_support<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SupportDetail>> {
            self.hit();
            Box::pin(async move { Err(denied_err()) })
        }

        fn open_context<'a>(&'a self) -> Fut<'a, OpenContext> {
            self.hit();
            Box::pin(async move { Err(denied_err()) })
        }

        fn list_collaboration<'a>(&'a self) -> Fut<'a, CollabPage> {
            self.hit();
            Box::pin(async move { Err(denied_err()) })
        }
    }

    fn denied_err() -> ServiceError {
        ServiceError::Unavailable("denied".to_owned())
    }

    #[derive(Clone, PartialEq, Props)]
    struct DeniedProps {
        port: SvcPort,
        holding_slug: String,
        id: String,
        section: String,
    }

    fn denied_root(props: DeniedProps) -> Element {
        JobRecordSection(props.port.0, props.holding_slug, props.id, props.section)
    }

    #[test]
    fn job_record_section_selection_and_denied_state() {
        use dioxus::dioxus_vdom::Mutation;

        assert!(job_record_section_supported("overview"));
        assert!(!job_record_section_supported("parts"));
        assert!(!job_record_section_supported("history"));
        assert!(!job_record_section_supported(""));
        assert!(!job_record_section_supported("Overview"));
        assert_eq!(job_record_section_or_default(None), Some("overview"));
        assert_eq!(
            job_record_section_or_default(Some("overview")),
            Some("overview")
        );
        assert_eq!(job_record_section_or_default(Some("parts")), None);
        assert_eq!(job_record_section_or_default(Some("")), None);
        let calls = Arc::new(AtomicUsize::new(0));
        for section in ["parts", "history", ""] {
            let port: Arc<dyn ServicePort> = Arc::new(Denied(calls.clone()));
            let props = DeniedProps {
                port: SvcPort(port),
                holding_slug: "acme".to_owned(),
                id: "job1".to_owned(),
                section: section.to_owned(),
            };
            let mut dom = VirtualDom::new_with_props(denied_root, props);
            let mutations = dom.rebuild_to_vec();
            let texts: Vec<String> = mutations
                .edits
                .iter()
                .filter_map(|edit| match edit {
                    Mutation::CreateText { value } | Mutation::SetText { value } => {
                        Some(value.clone())
                    }
                    _ => None,
                })
                .collect();
            assert!(
                texts.iter().any(|text| text.contains("Job not found")),
                "denied section {section:?} rendered {texts:?}"
            );
        }
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn record_link_of_resolves_job_detail_and_exception_links() {
        let job = Some(RecordLink::Job {
            id: "job1".to_owned(),
            section: "overview",
        });
        assert_eq!(
            record_link_of("/holdings/acme/services/field-service/job1", "acme"),
            job
        );
        assert_eq!(
            record_link_of(
                "/holdings/acme/@record/services/field-service/job1/overview",
                "acme"
            ),
            job
        );
        assert_eq!(
            record_link_of(
                "/holdings/acme/services/field-service/job1/overview?tab=visits#top",
                "acme"
            ),
            job
        );
        assert_eq!(
            record_link_of(
                "/holdings/acme/services/field-service/operations/exc1",
                "acme"
            ),
            Some(RecordLink::Exception("exc1".to_owned()))
        );
        assert_eq!(
            record_link_of(
                "/holdings/acme/@record/services/field-service/operations/exc1",
                "acme"
            ),
            None
        );
        assert_eq!(
            record_link_of("/holdings/other/services/field-service/job1", "acme"),
            None
        );
        assert_eq!(
            record_link_of("/holdings/acme/services/field-service/job1/parts", "acme"),
            None
        );
        assert_eq!(
            record_link_of("/holdings/acme/services/field-service/settings", "acme"),
            None
        );
        assert_eq!(
            record_link_of(
                "/holdings/acme/services/field-service/job%31",
                "acme"
            ),
            None
        );
        assert_eq!(
            record_link_of(
                "/holdings/acme/services/field-service/operations",
                "acme"
            ),
            None
        );
        assert_eq!(record_link_of("/field-service/job1", "acme"), None);
        assert_eq!(
            record_link_of("/holdings/acme/services/field-service/job1", ""),
            None
        );
    }

    #[test]
    fn customer_timeline_href_links_only_scoped_customer_ids() {
        assert_eq!(
            customer_timeline_href("acme", "party1").as_deref(),
            Some("/holdings/acme/customers-sales/customers/directory/party1/history")
        );
        for bad in ["", " party1", "party1 ", "a/b", "a?b", "a#b", "a:b", ".", ".."] {
            assert_eq!(customer_timeline_href("acme", bad), None, "{bad:?}");
        }
        for bad_slug in ["", " acme", "a/b", "a?b"] {
            assert_eq!(
                customer_timeline_href(bad_slug, "party1"),
                None,
                "{bad_slug:?}"
            );
        }
    }

    #[test]
    fn job_record_section_overview_fetches_detail() {
        use dioxus::dioxus_vdom::Mutation;
        let calls = Arc::new(AtomicUsize::new(0));
        let port: Arc<dyn ServicePort> = Arc::new(Denied(calls.clone()));
        let props = DeniedProps {
            port: SvcPort(port),
            holding_slug: "acme".to_owned(),
            id: "job1".to_owned(),
            section: "overview".to_owned(),
        };
        let mut dom = VirtualDom::new_with_props(denied_root, props);
        let mut texts: Vec<String> = Vec::new();
        let mut mutations = dom.rebuild_to_vec();
        for _ in 0..48 {
            texts.extend(mutations.edits.iter().filter_map(|edit| match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    Some(value.clone())
                }
                _ => None,
            }));
            dom.process_events();
            mutations = dom.render_immediate_to_vec();
            if mutations.edits.is_empty() {
                break;
            }
        }
        assert!(
            texts.iter().any(|text| text.contains("denied")),
            "overview section without fetch rendered {texts:?}"
        );
        assert!(calls.load(Ordering::SeqCst) > 0);
    }

    #[derive(Clone, PartialEq, Props)]
    struct HomeProps {
        port: SvcPort,
        holding_slug: String,
    }

    fn home_root(props: HomeProps) -> Element {
        ServiceHome(props.port.0, props.holding_slug)
    }

    #[test]
    fn service_home_failed_loads_offer_retry_without_false_zeroes() {
        use dioxus::dioxus_vdom::Mutation;
        let empty_jobs = JobPage {
            items: Vec::new(),
        };
        assert_eq!(
            home_queue(Some(&Ok(empty_jobs)))[0],
            ("0".to_owned(), "Open jobs".to_owned())
        );
        assert_eq!(home_queue(Some(&Err(ServiceError::Forbidden)))[0].0, "!");
        assert_eq!(home_queue(None)[0].0, "…");
        let jobs_error = Err(denied_err());
        let (jobs_failed, exceptions_failed) = home_failed(Some(&jobs_error), None);
        assert_eq!(jobs_failed, Some(&ServiceError::Unavailable("denied".to_owned())));
        assert_eq!(exceptions_failed, None);
        let port: Arc<dyn ServicePort> = Arc::new(Denied(Arc::new(AtomicUsize::new(0))));
        let mut dom = VirtualDom::new_with_props(
            home_root,
            HomeProps {
                port: SvcPort(port),
                holding_slug: "acme".to_owned(),
            },
        );
        let mut texts: Vec<String> = Vec::new();
        let mut mutations = dom.rebuild_to_vec();
        for _ in 0..48 {
            texts.extend(mutations.edits.iter().filter_map(|edit| match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    Some(value.clone())
                }
                _ => None,
            }));
            dom.process_events();
            mutations = dom.render_immediate_to_vec();
            if mutations.edits.is_empty() {
                break;
            }
        }
        assert!(
            texts.iter().any(|text| text.contains("Try again")),
            "home without retry rendered {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("denied")),
            "home without error rendered {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text == "First page"),
            "home claimed a loaded page {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text == "0"),
            "home showed false zeroes {texts:?}"
        );
    }

    #[test]
    fn exception_summary_counts_active_and_awaiting_review() {
        fn exc(status: &str) -> Exception {
            Exception {
                id: format!("exc-{status}"),
                title: "Missed visit".to_owned(),
                issue: "No answer".to_owned(),
                status: status.to_owned(),
                priority: "normal".to_owned(),
                area: "field".to_owned(),
                source_id: "job1".to_owned(),
                version: 1,
                resolved_by: None,
            }
        }
        let page = ExceptionPage {
            items: vec![
                exc("open"),
                exc("awaiting_review"),
                exc("escalated"),
                exc("closed"),
                exc("cancelled"),
            ],
        };
        assert_eq!(exception_summary(&page), (3, 1));
        assert_eq!(
            exception_summary_line(&page),
            "3 active · 1 awaiting independent review"
        );
        assert_eq!(
            exception_summary_line(&ExceptionPage { items: Vec::new() }),
            "0 active · 0 awaiting independent review"
        );
    }

    #[derive(Clone, PartialEq, Props)]
    struct ExceptionsProps {
        port: SvcPort,
        holding_slug: String,
    }

    fn exceptions_root(props: ExceptionsProps) -> Element {
        ExceptionList(props.port.0, props.holding_slug)
    }

    #[test]
    fn exception_list_denied_shows_error_without_rows_or_summary() {
        use dioxus::dioxus_vdom::Mutation;
        let port: Arc<dyn ServicePort> = Arc::new(Denied(Arc::new(AtomicUsize::new(0))));
        let mut dom = VirtualDom::new_with_props(
            exceptions_root,
            ExceptionsProps {
                port: SvcPort(port),
                holding_slug: "acme".to_owned(),
            },
        );
        let mut texts: Vec<String> = Vec::new();
        let mut mutations = dom.rebuild_to_vec();
        for _ in 0..48 {
            texts.extend(mutations.edits.iter().filter_map(|edit| match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    Some(value.clone())
                }
                _ => None,
            }));
            dom.process_events();
            mutations = dom.render_immediate_to_vec();
            if mutations.edits.is_empty() {
                break;
            }
        }
        assert!(
            texts.iter().any(|text| text.contains("denied")),
            "exceptions without error rendered {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("Try again")),
            "exceptions without retry rendered {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text.contains("awaiting independent review")),
            "exceptions showed a summary while denied {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text.contains("No exceptions yet")),
            "exceptions claimed an empty loaded page while denied {texts:?}"
        );
    }

    struct SettingsDenied(Arc<AtomicUsize>);

    impl ServicePort for SettingsDenied {
        fn list_jobs<'a>(&'a self) -> Fut<'a, JobPage> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn get_job<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Job>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn list_exceptions<'a>(&'a self) -> Fut<'a, ExceptionPage> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn get_exception<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Exception>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn get_job_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<JobDetail>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn dispatch_roster<'a>(&'a self) -> Fut<'a, DispatchRoster> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn get_exception_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> Fut<'a, Option<ExceptionDetail>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn get_support<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SupportDetail>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn open_context<'a>(&'a self) -> Fut<'a, OpenContext> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn list_collaboration<'a>(&'a self) -> Fut<'a, CollabPage> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn get_parts_setup<'a>(&'a self) -> Fut<'a, PartsSetup> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn get_parts_prerequisites<'a>(&'a self) -> Fut<'a, PartsPrerequisites> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }

        fn get_initial_count<'a>(
            &'a self,
            _warehouse_id: Option<&'a str>,
            _product_id: Option<&'a str>,
            _count_date: Option<&'a str>,
        ) -> Fut<'a, InitialCountWorkspace> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Err(ServiceError::Forbidden) })
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct SettingsProps {
        port: SvcPort,
        holding_slug: String,
    }

    fn settings_root(props: SettingsProps) -> Element {
        ServiceSettingsScreen(props.port.0, props.holding_slug)
    }

    #[test]
    fn service_settings_denied_shows_error_without_settings_values() {
        use dioxus::dioxus_vdom::Mutation;
        let calls = Arc::new(AtomicUsize::new(0));
        let port: Arc<dyn ServicePort> = Arc::new(SettingsDenied(calls.clone()));
        let mut dom = VirtualDom::new_with_props(
            settings_root,
            SettingsProps {
                port: SvcPort(port),
                holding_slug: "acme".to_owned(),
            },
        );
        let mut texts: Vec<String> = Vec::new();
        let mut mutations = dom.rebuild_to_vec();
        for _ in 0..48 {
            texts.extend(mutations.edits.iter().filter_map(|edit| match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    Some(value.clone())
                }
                _ => None,
            }));
            dom.process_events();
            mutations = dom.render_immediate_to_vec();
            if mutations.edits.is_empty() {
                break;
            }
        }
        assert!(
            calls.load(Ordering::SeqCst) >= 3,
            "settings loads not attempted, calls {}",
            calls.load(Ordering::SeqCst)
        );
        assert!(
            texts.iter().any(|text| text.contains("No permission")),
            "settings without permission notice rendered {texts:?}"
        );
        assert!(
            texts
                .iter()
                .any(|text| text.contains("don't have permission")),
            "settings without denial rendered {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("Try again")),
            "settings without retry rendered {texts:?}"
        );
        for leaked in [
            "Saved mapping",
            "Independently approved Sales defaults",
            "Create chart",
            "Create account",
            "Create period",
            "Confirm rate",
            "Save parts mapping",
            "Confirm existing mapping",
            "Record counted quantity",
            "Create warehouse",
            "Create stock item",
            "View only",
        ] {
            assert!(
                !texts.iter().any(|text| text.contains(leaked)),
                "settings leaked {leaked:?} while denied {texts:?}"
            );
        }
    }

    struct SettingsPopulated {
        setup: PartsSetup,
        prereqs: PartsPrerequisites,
        ws: InitialCountWorkspace,
    }

    impl ServicePort for SettingsPopulated {
        fn list_jobs<'a>(&'a self) -> Fut<'a, JobPage> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_job<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Job>> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn list_exceptions<'a>(&'a self) -> Fut<'a, ExceptionPage> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_exception<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Exception>> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_job_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<JobDetail>> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn dispatch_roster<'a>(&'a self) -> Fut<'a, DispatchRoster> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_exception_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> Fut<'a, Option<ExceptionDetail>> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_support<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SupportDetail>> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn open_context<'a>(&'a self) -> Fut<'a, OpenContext> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn list_collaboration<'a>(&'a self) -> Fut<'a, CollabPage> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_parts_setup<'a>(&'a self) -> Fut<'a, PartsSetup> {
            Box::pin(async move { Ok(self.setup.clone()) })
        }

        fn get_parts_prerequisites<'a>(&'a self) -> Fut<'a, PartsPrerequisites> {
            Box::pin(async move { Ok(self.prereqs.clone()) })
        }

        fn get_initial_count<'a>(
            &'a self,
            _warehouse_id: Option<&'a str>,
            _product_id: Option<&'a str>,
            _count_date: Option<&'a str>,
        ) -> Fut<'a, InitialCountWorkspace> {
            Box::pin(async move { Ok(self.ws.clone()) })
        }
    }

    fn settings_texts(port: Arc<dyn ServicePort>) -> Vec<String> {
        use dioxus::dioxus_vdom::Mutation;
        let mut dom = VirtualDom::new_with_props(
            settings_root,
            SettingsProps {
                port: SvcPort(port),
                holding_slug: "acme".to_owned(),
            },
        );
        let mut texts: Vec<String> = Vec::new();
        let mut mutations = dom.rebuild_to_vec();
        for _ in 0..48 {
            texts.extend(mutations.edits.iter().filter_map(|edit| match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    Some(value.clone())
                }
                _ => None,
            }));
            dom.process_events();
            mutations = dom.render_immediate_to_vec();
            if mutations.edits.is_empty() {
                break;
            }
        }
        texts
    }

    #[test]
    fn service_settings_unavailable_hides_populated_values() {
        use crate::port::{ApprovedDefaults, SalesIdentity};
        let account = PartsAccount {
            id: "acct-1".to_owned(),
            chart_id: "chart-1".to_owned(),
            code: "1100".to_owned(),
            name: "Hidden Receivables".to_owned(),
            category: "asset".to_owned(),
            currency: "THB".to_owned(),
            control_kind: "receivable".to_owned(),
        };
        let mapping = PartsMapping {
            chart_id: "chart-1".to_owned(),
            currency: "THB".to_owned(),
            receivable_account_id: "acct-1".to_owned(),
            payable_account_id: "acct-1".to_owned(),
            revenue_account_id: "acct-1".to_owned(),
            inventory_account_id: "acct-1".to_owned(),
            clearing_account_id: "acct-1".to_owned(),
            cogs_account_id: "acct-1".to_owned(),
            input_tax_account_id: "acct-1".to_owned(),
            output_tax_account_id: "acct-1".to_owned(),
            cash_account_id: "acct-1".to_owned(),
        };
        let setup = PartsSetup {
            company_id: "co1".to_owned(),
            available: true,
            schema_available: true,
            configured: Some(true),
            source_ready: true,
            version: Some(1),
            can_configure: false,
            can_confirm_existing: false,
            context_key: None,
            configuration: Some(mapping),
            charts: vec![crate::port::PartsChart {
                id: "chart-1".to_owned(),
                name: "Hidden Chart".to_owned(),
                base_currency: "THB".to_owned(),
            }],
            accounts: vec![account],
            expected_sales_defaults: Some(SalesIdentity {
                id: "sales-hidden-1".to_owned(),
                version: 1,
            }),
            approved_sales_defaults: Some(ApprovedDefaults {
                id: "sales-hidden-1".to_owned(),
                version: 1,
                chart_id: "chart-1".to_owned(),
                currency: "THB".to_owned(),
                receivable_account_id: "acct-1".to_owned(),
                revenue_account_id: "acct-1".to_owned(),
                tax_account_id: Some("acct-1".to_owned()),
            }),
            unavailable_reason: None,
        };
        let mut prereqs = prereq_sample();
        prereqs.charts[0].name = "Hidden Chart".to_owned();
        prereqs.accounts[0].name = "Hidden Account".to_owned();
        prereqs.periods[0].name = "Hidden Period".to_owned();
        let ws = count_workspace();
        let shown: Arc<dyn ServicePort> = Arc::new(SettingsPopulated {
            setup: setup.clone(),
            prereqs: prereqs.clone(),
            ws: ws.clone(),
        });
        let texts = settings_texts(shown);
        for wanted in ["Saved mapping", "Hidden Receivables", "Hidden Chart"] {
            assert!(
                texts.iter().any(|text| text.contains(wanted)),
                "settings hid {wanted:?} while available {texts:?}"
            );
        }
        let mut denied_setup = setup;
        denied_setup.available = false;
        denied_setup.unavailable_reason = Some("authority-required".to_owned());
        let mut denied_prereqs = prereqs;
        denied_prereqs.available = false;
        denied_prereqs.can_create_chart = false;
        denied_prereqs.can_create_account = false;
        denied_prereqs.can_create_period = false;
        denied_prereqs.can_confirm_rate = false;
        denied_prereqs.context_key = None;
        denied_prereqs.unavailable_reason = Some("authority-required".to_owned());
        let denied: Arc<dyn ServicePort> = Arc::new(SettingsPopulated {
            setup: denied_setup,
            prereqs: denied_prereqs,
            ws,
        });
        let texts = settings_texts(denied);
        assert!(
            texts.iter().any(|text| text.contains("View only")),
            "settings without view-only notice rendered {texts:?}"
        );
        for leaked in [
            "Saved mapping",
            "Independently approved Sales defaults",
            "Hidden Chart",
            "Hidden Receivables",
            "Hidden Account",
            "Hidden Period",
            "sales-hidden-1",
        ] {
            assert!(
                !texts.iter().any(|text| text.contains(leaked)),
                "settings leaked {leaked:?} while unavailable {texts:?}"
            );
        }
    }

    #[test]
    fn initial_record_hides_stock_master_creation() {
        let mut ws = count_workspace();
        ws.can_create_warehouse = true;
        ws.can_create_product = true;
        ws.record = Some(InitialCountRecord {
            id: "count-1".to_owned(),
            number: "CNT-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            count_date: "2026-01-15".to_owned(),
            reason: "First count".to_owned(),
            warehouse_id: "wh1".to_owned(),
            warehouse_name: "Main".to_owned(),
            product_id: "p1".to_owned(),
            sku: "VLV-1".to_owned(),
            product_name: "Valve".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "none".to_owned(),
            counted_quantity: "12.500".to_owned(),
            counted_value: "12500".to_owned(),
            unit_cost: Some("10.00".to_owned()),
            lots: Vec::new(),
            journal_id: None,
            can_submit: true,
            can_approve: false,
            can_post: false,
            can_reject: false,
            can_cancel: true,
            decisions: Vec::new(),
        });
        let setup = PartsSetup {
            company_id: "co1".to_owned(),
            available: false,
            schema_available: false,
            configured: None,
            source_ready: false,
            version: None,
            can_configure: false,
            can_confirm_existing: false,
            context_key: None,
            configuration: None,
            charts: Vec::new(),
            accounts: Vec::new(),
            expected_sales_defaults: None,
            approved_sales_defaults: None,
            unavailable_reason: Some("authority-required".to_owned()),
        };
        let port: Arc<dyn ServicePort> = Arc::new(SettingsPopulated {
            setup,
            prereqs: prereq_sample(),
            ws,
        });
        let texts = settings_texts(port);
        assert!(
            texts.iter().any(|text| text.contains("CNT-1")),
            "settings hid the existing count record {texts:?}"
        );
        for leaked in [
            "Create warehouse",
            "Create stock item",
            "Warehouse or stock item missing?",
            "Record counted quantity",
        ] {
            assert!(
                !texts.iter().any(|text| text.contains(leaked)),
                "settings offered {leaked:?} for an existing count {texts:?}"
            );
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct JobsProps {
        port: SvcPort,
        holding_slug: String,
    }

    fn jobs_root(props: JobsProps) -> Element {
        JobList(props.port.0, props.holding_slug)
    }

    #[test]
    fn job_list_denied_shows_error_without_rows_or_empty_state() {
        use dioxus::dioxus_vdom::Mutation;
        let calls = Arc::new(AtomicUsize::new(0));
        let port: Arc<dyn ServicePort> = Arc::new(Denied(calls.clone()));
        let mut dom = VirtualDom::new_with_props(
            jobs_root,
            JobsProps {
                port: SvcPort(port),
                holding_slug: "acme".to_owned(),
            },
        );
        let mut texts: Vec<String> = Vec::new();
        let mut mutations = dom.rebuild_to_vec();
        for _ in 0..48 {
            texts.extend(mutations.edits.iter().filter_map(|edit| match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    Some(value.clone())
                }
                _ => None,
            }));
            dom.process_events();
            mutations = dom.render_immediate_to_vec();
            if mutations.edits.is_empty() {
                break;
            }
        }
        assert!(
            calls.load(Ordering::SeqCst) > 0,
            "jobs loads not attempted, calls {}",
            calls.load(Ordering::SeqCst)
        );
        assert!(
            texts.iter().any(|text| text.contains("denied")),
            "jobs without error rendered {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("Try again")),
            "jobs without retry rendered {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text.contains("No jobs yet")),
            "jobs claimed an empty loaded page while denied {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text.contains("No jobs match your search")),
            "jobs claimed a filtered page while denied {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text.contains("of 0 jobs")),
            "jobs showed a count while denied {texts:?}"
        );
    }

    #[derive(Clone, PartialEq, Props)]
    struct CollabProps {
        port: SvcPort,
        holding_slug: String,
    }

    fn collab_root(props: CollabProps) -> Element {
        CollaborationList(props.port.0, props.holding_slug)
    }

    fn collab_texts(port: Arc<dyn ServicePort>) -> Vec<String> {
        use dioxus::dioxus_vdom::Mutation;
        let mut dom = VirtualDom::new_with_props(
            collab_root,
            CollabProps {
                port: SvcPort(port),
                holding_slug: "acme".to_owned(),
            },
        );
        let mut texts: Vec<String> = Vec::new();
        let mut mutations = dom.rebuild_to_vec();
        for _ in 0..48 {
            texts.extend(mutations.edits.iter().filter_map(|edit| match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    Some(value.clone())
                }
                _ => None,
            }));
            dom.process_events();
            mutations = dom.render_immediate_to_vec();
            if mutations.edits.is_empty() {
                break;
            }
        }
        texts
    }

    #[test]
    fn collaboration_list_denied_shows_error_without_forms_or_empty_states() {
        let calls = Arc::new(AtomicUsize::new(0));
        let port: Arc<dyn ServicePort> = Arc::new(Denied(calls.clone()));
        let texts = collab_texts(port);
        assert!(
            calls.load(Ordering::SeqCst) > 0,
            "collaboration loads not attempted, calls {}",
            calls.load(Ordering::SeqCst)
        );
        assert!(
            texts.iter().any(|text| text.contains("denied")),
            "collaboration without error rendered {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("Try again")),
            "collaboration without retry rendered {texts:?}"
        );
        for leaked in [
            "No links yet",
            "No action cards yet",
            "Link records",
            "Create link",
            "Create action card",
            "View only",
        ] {
            assert!(
                !texts.iter().any(|text| text.contains(leaked)),
                "collaboration leaked {leaked:?} while denied {texts:?}"
            );
        }
    }

    struct CollabReadOnly;

    impl ServicePort for CollabReadOnly {
        fn list_jobs<'a>(&'a self) -> Fut<'a, JobPage> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_job<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Job>> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn list_exceptions<'a>(&'a self) -> Fut<'a, ExceptionPage> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_exception<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Exception>> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_job_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<JobDetail>> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn dispatch_roster<'a>(&'a self) -> Fut<'a, DispatchRoster> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_exception_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> Fut<'a, Option<ExceptionDetail>> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn get_support<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SupportDetail>> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn open_context<'a>(&'a self) -> Fut<'a, OpenContext> {
            Box::pin(async move { Err(denied_err()) })
        }

        fn list_collaboration<'a>(&'a self) -> Fut<'a, CollabPage> {
            Box::pin(async move {
                Ok(CollabPage {
                    relations: vec![Relation {
                        id: "rel1".to_owned(),
                        source_type: "field_service_order".to_owned(),
                        source_id: "job1".to_owned(),
                        target_type: "support_ticket".to_owned(),
                        target_id: "t1".to_owned(),
                        relation: "related".to_owned(),
                        status: "active".to_owned(),
                        version: 1,
                    }],
                    cards: vec![card("open", true)],
                    people: vec![Person {
                        id: "tech1".to_owned(),
                        name: "Tech One".to_owned(),
                    }],
                    can_write: false,
                    can_review: false,
                })
            })
        }
    }

    #[test]
    fn collaboration_list_read_only_shows_view_only_without_submit_forms() {
        let port: Arc<dyn ServicePort> = Arc::new(CollabReadOnly);
        let texts = collab_texts(port);
        assert!(
            texts.iter().any(|text| text.contains(
                "field_service_order · job1 · related · support_ticket · t1"
            )),
            "collaboration hid loaded relations while read-only {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("View only")),
            "collaboration without view-only notice rendered {texts:?}"
        );
        assert!(
            texts
                .iter()
                .any(|text| text.contains("You do not have write access")),
            "collaboration without denial reason rendered {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text.contains("Create link")),
            "collaboration offered a write submit while read-only {texts:?}"
        );
    }
}
